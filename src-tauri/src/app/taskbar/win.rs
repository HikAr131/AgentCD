//! The widget's native side, on its own thread with its own message loop: a message-only
//! controller window receives updates and a 2-second safety tick; the widget itself is a layered
//! child of the taskbar (`Shell_TrayWnd`), or a topmost window over it when embedding fails.
use super::{
    layout::widget_rect,
    render::{Frame, Renderer},
    Event, Model,
};
use crate::app::placement::Rect;
use std::{
    cell::RefCell,
    sync::{
        atomic::{AtomicIsize, Ordering},
        Arc, Mutex,
    },
    time::{Duration, Instant},
};
use windows::{
    core::{w, BOOL, HSTRING, PCWSTR},
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
        Graphics::Gdi::ScreenToClient,
        System::LibraryLoader::GetModuleHandleW,
        UI::{
            HiDpi::GetDpiForWindow,
            Input::KeyboardAndMouse::{TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT},
            Shell::{
                SHQueryUserNotificationState, QUNS_PRESENTATION_MODE, QUNS_RUNNING_D3D_FULL_SCREEN,
            },
            WindowsAndMessaging::{
                CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, EnumChildWindows,
                FindWindowExW, FindWindowW, GetMessageW, GetWindowRect, GetWindowThreadProcessId,
                IsWindow, IsWindowVisible, KillTimer, LoadCursorW, PostMessageW, PostQuitMessage,
                RegisterClassExW, SetTimer, SetWindowPos, SetWindowTextW, ShowWindow,
                TranslateMessage, HWND_MESSAGE, HWND_TOP, HWND_TOPMOST, IDC_ARROW, MA_NOACTIVATE,
                MSG, SWP_NOACTIVATE, SWP_SHOWWINDOW, SW_HIDE, WINDOW_EX_STYLE, WM_APP, WM_CLOSE,
                WM_LBUTTONUP, WM_MOUSEACTIVATE, WM_MOUSEMOVE, WM_RBUTTONUP, WM_TIMER, WNDCLASSEXW,
                WS_CHILD, WS_CLIPSIBLINGS, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_NOPARENTNOTIFY,
                WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP, WS_VISIBLE,
            },
        },
    },
};

const CONTROLLER_CLASS: PCWSTR = w!("AgentCD.TaskbarController");
const WIDGET_CLASS: PCWSTR = w!("AgentCD.TaskbarWidget");
const WM_UPDATE: u32 = WM_APP + 1;
const WM_MOUSELEAVE: u32 = 0x02A3;
const SAFETY_TIMER: usize = 1;
const SAFETY_MS: u32 = 2000;
/// After a failed embedding, wait before trying again (the shell may still be starting).
const EMBED_RETRY: Duration = Duration::from_secs(30);

struct Shared {
    model: Mutex<Model>,
    rect: Mutex<Option<Rect>>,
    on_event: Box<dyn Fn(Event) + Send + Sync>,
}

pub struct Host {
    shared: Arc<Shared>,
    controller: Arc<AtomicIsize>,
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

impl Host {
    pub fn start(on_event: Box<dyn Fn(Event) + Send + Sync>) -> Host {
        let shared = Arc::new(Shared {
            model: Mutex::new(Model::default()),
            rect: Mutex::new(None),
            on_event,
        });
        let controller = Arc::new(AtomicIsize::new(0));
        let (thread_shared, thread_controller) = (shared.clone(), controller.clone());
        let spawned = std::thread::Builder::new()
            .name("agentcd-taskbar".into())
            .spawn(move || run(thread_shared, thread_controller));
        if spawned.is_err() {
            crate::log_warn!("taskbar thread could not start");
        }
        Host { shared, controller }
    }

    fn post(&self, message: u32) {
        let hwnd = self.controller.load(Ordering::Acquire);
        if hwnd != 0 {
            unsafe {
                let _ = PostMessageW(Some(HWND(hwnd as _)), message, WPARAM(0), LPARAM(0));
            }
        }
    }

    pub fn update(&self, model: Model) {
        let changed = {
            let mut current = lock(&self.shared.model);
            let changed = *current != model;
            *current = model;
            changed
        };
        if changed {
            self.post(WM_UPDATE);
        }
    }

    pub fn rect(&self) -> Option<Rect> {
        *lock(&self.shared.rect)
    }

    pub fn stop(&self) {
        self.post(WM_CLOSE);
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Presence {
    Embedded,
    Floating,
}

struct State {
    shared: Arc<Shared>,
    renderer: Option<Renderer>,
    widget: HWND,
    parent: HWND,
    presence: Option<Presence>,
    embed_failed_at: Option<Instant>,
    screen: RECT,
    scale: f32,
    hover: bool,
    tracking: bool,
    accessible: String,
    /// The taskbar theme seen on the last tick, to notice a switch within two seconds.
    dark: Option<bool>,
}

thread_local! {
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
}

fn with_state<R>(f: impl FnOnce(&mut State) -> R) -> Option<R> {
    STATE.with(|cell| {
        cell.try_borrow_mut()
            .ok()
            .and_then(|mut state| state.as_mut().map(f))
    })
}

fn run(shared: Arc<Shared>, controller: Arc<AtomicIsize>) {
    unsafe {
        let Ok(module) = GetModuleHandleW(None) else {
            return;
        };
        let instance = module.into();
        let cursor = LoadCursorW(None, IDC_ARROW).ok();
        for (class, procedure) in [
            (
                CONTROLLER_CLASS,
                controller_proc as unsafe extern "system" fn(_, _, _, _) -> _,
            ),
            (
                WIDGET_CLASS,
                widget_proc as unsafe extern "system" fn(_, _, _, _) -> _,
            ),
        ] {
            let class_info = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(procedure),
                hInstance: instance,
                hCursor: cursor.unwrap_or_default(),
                lpszClassName: class,
                ..Default::default()
            };
            RegisterClassExW(&class_info);
        }
        STATE.with(|cell| {
            *cell.borrow_mut() = Some(State {
                shared,
                renderer: Renderer::new().ok(),
                widget: HWND::default(),
                parent: HWND::default(),
                presence: None,
                embed_failed_at: None,
                screen: RECT::default(),
                scale: 1.0,
                hover: false,
                tracking: false,
                accessible: String::new(),
                dark: None,
            })
        });
        let Ok(hwnd) = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            CONTROLLER_CLASS,
            w!("AgentCD"),
            Default::default(),
            0,
            0,
            0,
            0,
            Some(HWND_MESSAGE),
            None,
            Some(instance),
            None,
        ) else {
            crate::log_warn!("taskbar controller window could not be created");
            return;
        };
        controller.store(hwnd.0 as isize, Ordering::Release);
        SetTimer(Some(hwnd), SAFETY_TIMER, SAFETY_MS, None);
        let mut message = MSG::default();
        while GetMessageW(&mut message, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&message);
            DispatchMessageW(&message);
        }
        controller.store(0, Ordering::Release);
    }
}

unsafe extern "system" fn controller_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match message {
        WM_UPDATE => {
            with_state(ensure);
            LRESULT(0)
        }
        WM_TIMER => {
            // Call out after releasing the state: the handler posts an update back here.
            let switched = with_state(|state| {
                let dark = crate::app::tray::dark_taskbar();
                let switched = state.dark.is_some_and(|seen| seen != dark);
                state.dark = Some(dark);
                ensure(state);
                switched.then(|| state.shared.clone())
            })
            .flatten();
            if let Some(shared) = switched {
                (shared.on_event)(Event::ThemeChanged);
            }
            LRESULT(0)
        }
        WM_CLOSE => {
            with_state(teardown);
            let _ = KillTimer(Some(hwnd), SAFETY_TIMER);
            let _ = DestroyWindow(hwnd);
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, message, wparam, lparam),
    }
}

unsafe extern "system" fn widget_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match message {
        // Left to the default, the taskbar would take the focus on button-down and close the
        // panel before the click arrives, so a click held a moment would reopen it.
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_MOUSEMOVE => {
            with_state(|state| {
                if !state.tracking {
                    let mut track = TRACKMOUSEEVENT {
                        cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_LEAVE,
                        hwndTrack: hwnd,
                        dwHoverTime: 0,
                    };
                    state.tracking = TrackMouseEvent(&mut track).is_ok();
                }
                if !state.hover {
                    state.hover = true;
                    present(state);
                }
            });
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            with_state(|state| {
                state.tracking = false;
                state.hover = false;
                present(state);
            });
            LRESULT(0)
        }
        WM_LBUTTONUP | WM_RBUTTONUP => {
            // Call out after releasing the state: the handler may post back to this thread.
            let event = with_state(|state| {
                if message == WM_RBUTTONUP {
                    Some(Event::Menu)
                } else {
                    (*lock(&state.shared.rect)).map(Event::Clicked)
                }
            })
            .flatten();
            let shared = with_state(|state| state.shared.clone());
            if let (Some(event), Some(shared)) = (event, shared) {
                (shared.on_event)(event);
            }
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, message, wparam, lparam),
    }
}

fn to_rect(rect: RECT) -> Rect {
    Rect {
        x: f64::from(rect.left),
        y: f64::from(rect.top),
        width: f64::from(rect.right - rect.left),
        height: f64::from(rect.bottom - rect.top),
    }
}

struct Occupants {
    shell: u32,
    own: u32,
    found: Vec<Rect>,
}

unsafe extern "system" fn occupant_proc(hwnd: HWND, data: LPARAM) -> BOOL {
    let search = &mut *(data.0 as *mut Occupants);
    let mut process = 0u32;
    GetWindowThreadProcessId(hwnd, Some(&mut process));
    if process != 0
        && process != search.shell
        && process != search.own
        && IsWindowVisible(hwnd).as_bool()
    {
        let mut rect = RECT::default();
        if GetWindowRect(hwnd, &mut rect).is_ok() && rect.right > rect.left {
            search.found.push(to_rect(rect));
        }
    }
    BOOL(1)
}

struct Taskbar {
    hwnd: HWND,
    bar: Rect,
    tray: Option<Rect>,
    scale: f32,
    occupied: Vec<Rect>,
}

fn locate() -> Option<Taskbar> {
    unsafe {
        let hwnd = FindWindowW(w!("Shell_TrayWnd"), None).ok()?;
        let mut bar = RECT::default();
        GetWindowRect(hwnd, &mut bar).ok()?;
        let tray = FindWindowExW(Some(hwnd), None, w!("TrayNotifyWnd"), None)
            .ok()
            .and_then(|tray| {
                let mut rect = RECT::default();
                GetWindowRect(tray, &mut rect).ok().map(|_| to_rect(rect))
            });
        let dpi = GetDpiForWindow(hwnd);
        let mut shell = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut shell));
        let mut search = Occupants {
            shell,
            own: std::process::id(),
            found: Vec::new(),
        };
        let _ = EnumChildWindows(
            Some(hwnd),
            Some(occupant_proc),
            LPARAM(&mut search as *mut _ as isize),
        );
        Some(Taskbar {
            hwnd,
            bar: to_rect(bar),
            tray,
            scale: if dpi == 0 { 1.0 } else { dpi as f32 / 96.0 },
            occupied: search.found,
        })
    }
}

fn teardown(state: &mut State) {
    if !state.widget.is_invalid() {
        unsafe {
            let _ = DestroyWindow(state.widget);
        }
    }
    state.widget = HWND::default();
    state.parent = HWND::default();
    state.presence = None;
    state.hover = false;
    state.tracking = false;
    *lock(&state.shared.rect) = None;
}

fn fullscreen_app_running() -> bool {
    unsafe {
        SHQueryUserNotificationState()
            .map(|state| state == QUNS_RUNNING_D3D_FULL_SCREEN || state == QUNS_PRESENTATION_MODE)
            .unwrap_or(false)
    }
}

fn create(state: &mut State, taskbar: &Taskbar, screen: RECT, presence: Presence) -> bool {
    unsafe {
        let Ok(module) = GetModuleHandleW(None) else {
            return false;
        };
        let (width, height) = (screen.right - screen.left, screen.bottom - screen.top);
        let created = match presence {
            Presence::Embedded => {
                let mut origin = POINT {
                    x: screen.left,
                    y: screen.top,
                };
                let _ = ScreenToClient(taskbar.hwnd, &mut origin);
                CreateWindowExW(
                    WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_NOPARENTNOTIFY,
                    WIDGET_CLASS,
                    w!("AgentCD"),
                    WS_CHILD | WS_VISIBLE | WS_CLIPSIBLINGS,
                    origin.x,
                    origin.y,
                    width,
                    height,
                    Some(taskbar.hwnd),
                    None,
                    Some(module.into()),
                    None,
                )
            }
            Presence::Floating => CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST,
                WIDGET_CLASS,
                w!("AgentCD"),
                WS_POPUP,
                screen.left,
                screen.top,
                width,
                height,
                None,
                None,
                Some(module.into()),
                None,
            ),
        };
        let Ok(hwnd) = created else { return false };
        state.widget = hwnd;
        state.parent = if presence == Presence::Embedded {
            taskbar.hwnd
        } else {
            HWND::default()
        };
        state.presence = Some(presence);
        state.screen = screen;
        state.accessible.clear();
        if !present(state) {
            teardown(state);
            return false;
        }
        if presence == Presence::Embedded
            && !IsWindowVisible(hwnd).as_bool()
            && IsWindowVisible(taskbar.hwnd).as_bool()
        {
            teardown(state);
            return false;
        }
        crate::log_info!(
            "taskbar readout {}",
            if presence == Presence::Embedded {
                "embedded"
            } else {
                "floating over the taskbar"
            }
        );
        true
    }
}

fn place(state: &mut State, taskbar: &Taskbar, screen: RECT) {
    unsafe {
        let (width, height) = (screen.right - screen.left, screen.bottom - screen.top);
        match state.presence {
            Some(Presence::Embedded) => {
                let mut origin = POINT {
                    x: screen.left,
                    y: screen.top,
                };
                let _ = ScreenToClient(taskbar.hwnd, &mut origin);
                let _ = SetWindowPos(
                    state.widget,
                    Some(HWND_TOP),
                    origin.x,
                    origin.y,
                    width,
                    height,
                    SWP_NOACTIVATE | SWP_SHOWWINDOW,
                );
            }
            Some(Presence::Floating) => {
                if fullscreen_app_running() || !IsWindowVisible(taskbar.hwnd).as_bool() {
                    let _ = ShowWindow(state.widget, SW_HIDE);
                    return;
                }
                let _ = SetWindowPos(
                    state.widget,
                    Some(HWND_TOPMOST),
                    screen.left,
                    screen.top,
                    width,
                    height,
                    SWP_NOACTIVATE | SWP_SHOWWINDOW,
                );
            }
            None => return,
        }
        state.screen = screen;
        present(state);
    }
}

/// Draws the current model at the current size. `false` when the window could not be updated.
fn present(state: &mut State) -> bool {
    let Some(renderer) = state.renderer.as_ref() else {
        return false;
    };
    if state.widget.is_invalid() {
        return false;
    }
    let model = lock(&state.shared.model).clone();
    let (width, height) = (
        state.screen.right - state.screen.left,
        state.screen.bottom - state.screen.top,
    );
    let dump = cfg!(debug_assertions)
        .then(|| std::env::var_os("AGENTCD_TASKBAR_DUMP"))
        .flatten();
    let frame = Frame {
        scale: state.scale,
        width_px: width,
        height_px: height,
        hover: state.hover,
        keep: dump.is_some(),
    };
    match renderer.present(state.widget, &model, frame) {
        Ok(pixels) => {
            if let (Some(path), Some(pixels)) = (dump, pixels) {
                let mut bytes = format!("{width} {height}\n").into_bytes();
                bytes.extend_from_slice(&pixels);
                let _ = std::fs::write(path, bytes);
            }
            if state.accessible != model.accessible {
                unsafe {
                    let _ = SetWindowTextW(state.widget, &HSTRING::from(model.accessible.as_str()));
                }
                state.accessible = model.accessible.clone();
            }
            true
        }
        Err(error) => {
            crate::log_warn!("taskbar readout could not be drawn: {:?}", error.code());
            false
        }
    }
}

/// Creates, moves, redraws or removes the widget to match the model and the taskbar.
fn ensure(state: &mut State) {
    let model = lock(&state.shared.model).clone();
    if !model.enabled || state.renderer.is_none() {
        teardown(state);
        return;
    }
    let Some(taskbar) = locate() else {
        teardown(state);
        return;
    };
    let length = state
        .renderer
        .as_ref()
        .map_or(0.0, |renderer| renderer.measure(&model))
        * taskbar.scale;
    let gap = (4.0 * taskbar.scale).round();
    let Some(rect) = widget_rect(
        taskbar.bar,
        taskbar.tray,
        f64::from(length.ceil()),
        f64::from(gap),
        f64::from(taskbar.scale),
        &taskbar.occupied,
    ) else {
        teardown(state);
        return;
    };
    let screen = RECT {
        left: rect.x as i32,
        top: rect.y as i32,
        right: rect.right() as i32,
        bottom: rect.bottom() as i32,
    };
    let stale = unsafe { !state.widget.is_invalid() && !IsWindow(Some(state.widget)).as_bool() }
        || (state.presence == Some(Presence::Embedded) && state.parent != taskbar.hwnd)
        || (state.scale - taskbar.scale).abs() > 0.001;
    if stale {
        teardown(state);
    }
    state.scale = taskbar.scale;
    // Retry embedding a while after a failure; until then float over the taskbar.
    let may_embed = state
        .embed_failed_at
        .is_none_or(|at| at.elapsed() >= EMBED_RETRY);
    if state.presence == Some(Presence::Floating) && may_embed {
        teardown(state);
    }
    if state.widget.is_invalid() {
        let embedded = may_embed && create(state, &taskbar, screen, Presence::Embedded);
        if embedded {
            state.embed_failed_at = None;
        } else {
            if may_embed {
                state.embed_failed_at = Some(Instant::now());
            }
            if !create(state, &taskbar, screen, Presence::Floating) {
                return;
            }
        }
    }
    place(state, &taskbar, screen);
    *lock(&state.shared.rect) = Some(rect);
}
