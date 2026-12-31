//! The floating window's transient desktop state. Nothing here changes the user's preferences.
use super::{
    foreground::{self, Front},
    placement::{self, Display, Rect},
    settings::{OrbMode, SourceToggles},
    state::{lock, Shared},
    window_state, windows,
};
use agentcd_core::{
    placement::{Edge, Orb, Pair},
    SourceId,
};
use serde::Serialize;
use std::{
    sync::{mpsc, Mutex},
    time::{Duration, Instant},
};
use tauri::{AppHandle, Emitter, Manager, WebviewWindow};

const FOLD_AFTER: Duration = Duration::from_millis(500);
const SCREEN_CHECK: Duration = Duration::from_secs(1);

#[derive(Clone, Copy, PartialEq, Serialize)]
struct View {
    source: Option<SourceId>,
    edge: Option<Edge>,
    collapsed: bool,
}

#[derive(Clone, Copy)]
struct Press {
    offset: Pair,
    screen: Display,
    dragging: bool,
}

struct State {
    screens: Vec<Display>,
    // Session-only names distinguish monitors even when their desktop coordinates swap.
    screen_names: Vec<Option<String>>,
    last_screen_check: Option<Instant>,
    anchor: Option<Orb>,
    pending: Option<Orb>,
    size: Pair,
    press: Option<Press>,
    focus: bool,
    menu: bool,
    sharing: bool,
    ready: bool,
    view: Option<View>,
    rect: Option<Rect>,
    last_active: Instant,
}

impl State {
    fn new(anchor: Option<Orb>) -> Self {
        Self {
            screens: Vec::new(),
            screen_names: Vec::new(),
            last_screen_check: None,
            anchor,
            pending: None,
            size: (220., 108.),
            press: None,
            focus: false,
            menu: false,
            sharing: false,
            ready: false,
            view: None,
            rect: None,
            last_active: Instant::now(),
        }
    }

    fn screen(&self) -> Option<Display> {
        self.anchor
            .and_then(|p| Display::nearest(&self.screens, p.origin()))
    }

    fn replace_screens(&mut self, monitors: Vec<Display>, names: Vec<Option<String>>) {
        if monitors.is_empty() {
            return;
        }
        if let (Some(old), Some(mut anchor)) = (self.screen(), self.anchor) {
            let same_name = self
                .screens
                .iter()
                .position(|m| *m == old)
                .and_then(|i| self.screen_names.get(i)?.as_deref())
                .filter(|name| !name.is_empty())
                .filter(|name| {
                    self.screen_names
                        .iter()
                        .flatten()
                        .filter(|n| n.as_str() == *name)
                        .count()
                        == 1
                })
                .and_then(|name| {
                    let mut matches = monitors
                        .iter()
                        .zip(&names)
                        .filter(|(_, n)| n.as_deref() == Some(name));
                    let (first, _) = matches.next()?;
                    matches.next().is_none().then_some(*first)
                });
            let target = same_name
                .or_else(|| {
                    monitors
                        .iter()
                        .copied()
                        .find(|m| m.bounds.origin() == old.bounds.origin())
                })
                .or_else(|| {
                    Display::nearest(
                        &monitors,
                        (
                            old.bounds.x + old.bounds.width / 2.,
                            old.bounds.y + old.bounds.height / 2.,
                        ),
                    )
                });
            if let Some(screen) = target.filter(|m| *m != old) {
                if anchor.dock.is_none() {
                    anchor.x = screen.work.x + (anchor.x - old.work.x) * screen.scale / old.scale;
                    anchor.y = screen.work.y + (anchor.y - old.work.y) * screen.scale / old.scale;
                }
                (anchor.x, anchor.y) = anchor.rect(screen, self.size, false).origin();
                self.anchor = Some(anchor);
                self.pending = Some(anchor);
                if let Some(press) = self.press.as_mut().filter(|p| p.screen == old) {
                    press.screen = screen;
                }
            }
        }
        self.screens = monitors;
        self.screen_names = names;
    }

    fn drag(&self, pointer: Pair) -> Option<(Display, Pair, Press)> {
        let press = self.press.filter(|press| press.dragging)?;
        let screen = Display::nearest(&self.screens, pointer)?;
        let origin = (
            pointer.0 - press.offset.0 * screen.scale,
            pointer.1 - press.offset.1 * screen.scale,
        );
        Some((screen, origin, press))
    }

    fn release(&mut self, pointer: Pair) -> Option<Orb> {
        let (screen, origin, press) = self.drag(pointer)?;
        let old = self
            .anchor
            .and_then(|p| p.dock)
            .filter(|_| press.screen == screen)
            .map(|dock| dock.edge);
        let anchor = Orb::release(screen, self.size, origin, old);
        self.anchor = Some(anchor);
        self.pending = Some(anchor);
        Some(anchor)
    }

    fn visible(
        &self,
        mode: OrbMode,
        front: Front,
        sources: &SourceToggles,
        interacting: bool,
    ) -> Option<View> {
        let source = match mode {
            OrbMode::Always => None,
            OrbMode::Foreground => {
                let id = match front {
                    Front::Source(id) => id,
                    Front::Own if interacting => self.view?.source?,
                    _ => return None,
                };
                if !sources.enabled(id) {
                    return None;
                }
                Some(id)
            }
        };
        Some(View {
            source,
            edge: self.anchor.and_then(|p| p.dock.map(|d| d.edge)),
            collapsed: false,
        })
    }

    fn place(
        &mut self,
        view: &mut View,
        mouse: Option<Pair>,
        interacting: bool,
        auto_hide: bool,
        now: Instant,
    ) -> Option<Rect> {
        let anchor = self.anchor?;
        if let Some((screen, origin, _)) = mouse.and_then(|p| self.drag(p)) {
            view.edge = None;
            self.last_active = now;
            return Some(screen.fit(origin, screen.pixels(self.size)));
        }
        let screen = self.screen()?;
        let hover = mouse.is_some_and(|point| {
            self.rect
                .is_some_and(|rect| rect.near(point, 4. * screen.scale))
        });
        if self.view.is_none() || interacting || hover || !auto_hide || view.edge.is_none() {
            self.last_active = now;
        }
        view.collapsed =
            auto_hide && view.edge.is_some() && now.duration_since(self.last_active) >= FOLD_AFTER;
        Some(anchor.rect(screen, self.size, view.collapsed))
    }
}

struct Controller {
    state: Mutex<State>,
    wake: mpsc::SyncSender<()>,
}

/// At most one main-thread reconciliation is queued, including while a native menu is tracking.
pub fn start(app: &AppHandle) {
    let saved = window_state::load(&app.state::<Shared>().data);
    let (wake, receiver) = mpsc::sync_channel(1);
    app.manage(Controller {
        state: Mutex::new(State::new(saved.orb)),
        wake,
    });
    let handle = app.clone();
    std::thread::Builder::new()
        .name("agentcd-orb".into())
        .spawn(move || {
            let (done, ack) = mpsc::sync_channel(1);
            loop {
                let app = handle.clone();
                let sender = done.clone();
                if handle
                    .run_on_main_thread(move || {
                        let delay = tick(&app);
                        let _ = sender.send(delay);
                    })
                    .is_err()
                {
                    break;
                }
                let Ok(delay) = ack.recv() else {
                    break;
                };
                if let Err(mpsc::RecvTimeoutError::Disconnected) = receiver.recv_timeout(delay) {
                    break;
                }
            }
        })
        .expect("spawn floating window controller");
}

pub fn refresh_layout(app: &AppHandle) {
    if let Some(controller) = app.try_state::<Controller>() {
        let mut state = lock(&controller.state);
        state.last_screen_check = None;
        state.rect = None;
        let _ = controller.wake.try_send(());
    }
}

pub(super) fn measure(app: &AppHandle, size: Pair) {
    let controller = app.state::<Controller>();
    lock(&controller.state).size = size;
    let _ = controller.wake.try_send(());
}

pub struct MenuGuard(AppHandle);

pub fn share_preview(app: &AppHandle, open: bool) {
    if let Some(controller) = app.try_state::<Controller>() {
        lock(&controller.state).sharing = open;
        let _ = controller.wake.try_send(());
    }
}

fn preview_bounds(app: &AppHandle) -> Option<Rect> {
    let window = app.get_webview_window(windows::SETTINGS)?;
    if !window.is_focused().ok()? || !window.is_visible().ok()? {
        return None;
    }
    let origin = window.inner_position().ok()?;
    let size = window.inner_size().ok()?;
    let scale = window.scale_factor().ok()?;
    let width = (838.0 * scale).min(f64::from(size.width));
    let height = (680.0 * scale).min(f64::from(size.height));
    Some(Rect {
        x: f64::from(origin.x) + (f64::from(size.width) - width) / 2.0,
        y: f64::from(origin.y) + (f64::from(size.height) - height) / 2.0,
        width,
        height,
    })
}

fn overlaps(a: Rect, b: Rect) -> bool {
    a.x < b.right() && b.x < a.right() && a.y < b.bottom() && b.y < a.bottom()
}

pub fn hold_menu(app: &AppHandle) -> MenuGuard {
    let controller = app.state::<Controller>();
    lock(&controller.state).menu = true;
    let _ = controller.wake.try_send(());
    MenuGuard(app.clone())
}
impl Drop for MenuGuard {
    fn drop(&mut self) {
        let controller = self.0.state::<Controller>();
        lock(&controller.state).menu = false;
        let _ = controller.wake.try_send(());
    }
}

fn cursor(app: &AppHandle) -> Option<Pair> {
    app.cursor_position().ok().map(|p| (p.x, p.y))
}

#[cfg(windows)]
fn native_menu_open() -> bool {
    use ::windows::Win32::{
        System::Threading::GetCurrentThreadId,
        UI::WindowsAndMessaging::{GetGUIThreadInfo, GUITHREADINFO, GUI_INMENUMODE},
    };
    let mut info = GUITHREADINFO {
        cbSize: std::mem::size_of::<GUITHREADINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: query only our own UI thread, including the tray's system-managed context menu.
    (unsafe { GetGUIThreadInfo(GetCurrentThreadId(), &mut info).is_ok() })
        && info.flags.contains(GUI_INMENUMODE)
}

#[cfg(not(windows))]
fn native_menu_open() -> bool {
    false
}

pub fn interact(app: &AppHandle, action: &str) -> bool {
    let controller = app.state::<Controller>();
    let pointer = matches!(action, "press" | "release")
        .then(|| cursor(app))
        .flatten();
    let mut state = lock(&controller.state);
    let mut saved = None;
    match action {
        "ready" => {
            state.ready = true;
            state.view = None;
        }
        "press" => {
            state.press =
                pointer
                    .zip(state.anchor)
                    .zip(state.screen())
                    .map(|((p, anchor), screen)| {
                        let r = anchor.rect(screen, state.size, false);
                        Press {
                            offset: ((p.0 - r.x) / screen.scale, (p.1 - r.y) / screen.scale),
                            screen,
                            dragging: false,
                        }
                    });
        }
        "drag" => {
            if let Some(press) = &mut state.press {
                press.dragging = true;
            }
        }
        "release" => {
            saved = pointer.and_then(|p| state.release(p));
            state.press = None;
        }
        "cancel" => state.press = None,
        "focus" => state.focus = true,
        "blur" => state.focus = false,
        _ => return false,
    }
    state.last_active = Instant::now();
    drop(state);
    let _ = controller.wake.try_send(());
    if saved.is_some() {
        save_pending(app);
    }
    true
}

pub(super) fn save_pending(app: &AppHandle) {
    let Some(controller) = app.try_state::<Controller>() else {
        return;
    };
    let mut state = lock(&controller.state);
    let Some(saved) = state.pending else {
        return;
    };
    let shared = app.state::<Shared>();
    if window_state::update(&shared.data, |s| s.orb = Some(saved)).is_ok() {
        state.pending = None;
    }
}

fn screens(app: &AppHandle, controller: &Controller) {
    if lock(&controller.state)
        .last_screen_check
        .is_some_and(|at| at.elapsed() < SCREEN_CHECK)
    {
        return;
    }
    let (monitors, names) = windows::displays(app);
    let mut state = lock(&controller.state);
    state.last_screen_check = Some(Instant::now());
    if monitors.is_empty() || (monitors == state.screens && names == state.screen_names) {
        return;
    }
    let changed = !state.screens.is_empty();
    state.replace_screens(monitors, names);
    let needs_anchor = state.anchor.is_none();
    drop(state);
    if needs_anchor {
        if let Some(screen) = windows::primary(app) {
            let mut state = lock(&controller.state);
            let origin = placement::corner_origin(
                screen.pixels(state.size),
                screen.work,
                24. * screen.scale,
            );
            state.anchor = Some(Orb::free(origin));
        }
    }
    if changed {
        save_pending(app);
        windows::keep_main_visible(app);
    }
}

fn tick(app: &AppHandle) -> Duration {
    let controller = app.state::<Controller>();
    screens(app, &controller);
    let Some(window) = app.get_webview_window(windows::ORB) else {
        return SCREEN_CHECK;
    };
    let shared = app.state::<Shared>();
    let (enabled, mode, sources, auto_hide) = {
        let prefs = lock(&shared.settings);
        (
            prefs.orb_visible,
            prefs.orb_mode,
            prefs.sources.clone(),
            prefs.edge_auto_hide,
        )
    };
    let tracking = enabled && mode == OrbMode::Foreground;
    let front = if tracking {
        foreground::current(&shared.monitor.pid_registry())
    } else {
        Front::Other
    };
    let panel = enabled
        && (tracking || auto_hide)
        && app
            .get_webview_window(windows::PANEL)
            .is_some_and(|window| window.is_visible().unwrap_or(false));
    let needs_pointer = {
        let state = lock(&controller.state);
        state.press.is_some() || (auto_hide && state.anchor.is_some_and(|p| p.dock.is_some()))
    };
    let mouse = (enabled && needs_pointer).then(|| cursor(app)).flatten();
    let sharing = lock(&controller.state).sharing;
    let preview = sharing.then(|| preview_bounds(app)).flatten();
    let mut state = lock(&controller.state);
    let interacting = state.press.is_some()
        || state.focus
        || state.menu
        || panel
        || (enabled && (tracking || auto_hide) && native_menu_open());
    let obstructs = preview.is_some_and(|bounds| {
        state
            .anchor
            .zip(state.screen())
            .is_some_and(|(anchor, screen)| {
                overlaps(bounds, anchor.rect(screen, state.size, false))
            })
    });
    let visible = (enabled && state.ready && !obstructs)
        .then(|| state.visible(mode, front, &sources, interacting))
        .flatten();
    let Some(mut view) = visible else {
        let hide = state.view.take().is_some();
        state.rect = None;
        state.focus = false;
        state.press = None;
        drop(state);
        if hide {
            set_visible(&window, false);
        }
        return if tracking {
            Duration::from_millis(120)
        } else {
            SCREEN_CHECK
        };
    };
    let Some(rect) = state.place(&mut view, mouse, interacting, auto_hide, Instant::now()) else {
        return SCREEN_CHECK;
    };
    let changed = state.view != Some(view);
    let show = state.view.is_none();
    let moved = state.rect != Some(rect);
    let delay = if state.press.is_some_and(|p| p.dragging) {
        Duration::from_millis(16)
    } else if auto_hide && view.edge.is_some() {
        Duration::from_millis(65)
    } else if tracking {
        Duration::from_millis(120)
    } else {
        SCREEN_CHECK
    };
    state.view = Some(view);
    state.rect = Some(rect);
    drop(state);
    if changed {
        let _ = app.emit_to(windows::ORB, "agentcd://orb", view);
    }
    if moved {
        set_rect(&window, rect);
    }
    if show {
        set_visible(&window, true);
    }
    delay
}

#[cfg(windows)]
fn set_rect(window: &WebviewWindow, rect: Rect) {
    use ::windows::Win32::UI::WindowsAndMessaging::{SetWindowPos, SWP_NOACTIVATE, SWP_NOZORDER};
    if let Ok(hwnd) = window.hwnd() {
        // SAFETY: the main thread owns this window; size and origin change in a single operation.
        unsafe {
            let _ = SetWindowPos(
                ::windows::Win32::Foundation::HWND(hwnd.0),
                None,
                rect.x as i32,
                rect.y as i32,
                rect.width as i32,
                rect.height as i32,
                SWP_NOACTIVATE | SWP_NOZORDER,
            );
        }
    }
}

#[cfg(not(windows))]
fn set_rect(window: &WebviewWindow, rect: Rect) {
    let _ = window.set_position(tauri::PhysicalPosition::new(rect.x as i32, rect.y as i32));
    let _ = window.set_size(tauri::PhysicalSize::new(
        rect.width as u32,
        rect.height as u32,
    ));
}

#[cfg(windows)]
fn set_visible(window: &WebviewWindow, visible: bool) {
    use ::windows::Win32::UI::WindowsAndMessaging::{ShowWindow, SW_HIDE, SW_SHOWNOACTIVATE};
    if let Ok(hwnd) = window.hwnd() {
        // SAFETY: the main thread owns the handle. Showing an orb must never activate it.
        unsafe {
            let _ = ShowWindow(
                ::windows::Win32::Foundation::HWND(hwnd.0),
                if visible { SW_SHOWNOACTIVATE } else { SW_HIDE },
            );
        }
    }
}

#[cfg(target_os = "macos")]
fn set_visible(window: &WebviewWindow, visible: bool) {
    if let Ok(ptr) = window.ns_window() {
        // SAFETY: Tauri lends its live NSWindow for this synchronous main-thread call.
        let native = unsafe { &*ptr.cast::<objc2_app_kit::NSWindow>() };
        if visible {
            native.orderFront(None)
        } else {
            native.orderOut(None)
        }
    }
}

#[cfg(not(any(target_os = "macos", windows)))]
fn set_visible(window: &WebviewWindow, visible: bool) {
    let _ = if visible {
        window.show()
    } else {
        window.hide()
    };
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preview_only_covers_intersecting_gauges() {
        let preview = Rect {
            x: 101.,
            y: 53.,
            width: 838.,
            height: 616.,
        };
        let orb = Rect {
            x: 784.,
            y: 593.,
            width: 96.,
            height: 56.,
        };
        assert!(overlaps(preview, orb));
        assert!(!overlaps(preview, Rect { x: 939., ..orb }));
        assert!(!overlaps(preview, Rect { y: 700., ..orb }));
    }
    const WORK: Rect = Rect {
        x: 0.,
        y: 0.,
        width: 1600.,
        height: 960.,
    };
    const MONITOR: Display = Display {
        work: WORK,
        bounds: WORK,
        scale: 1.,
    };

    fn display(x: f64, width: f64) -> Display {
        let bounds = Rect { x, width, ..WORK };
        Display {
            bounds,
            work: bounds,
            scale: 1.,
        }
    }

    #[test]
    fn shrinking_screen_keeps_its_right_edge_when_a_neighbor_takes_the_old_coordinates() {
        let wide = display(0., 1920.);
        let original = Orb::release(wide, (220., 108.), (1700., 300.), None);
        let mut state = State::new(Some(original));
        state.screens = vec![wide, display(1920., 1600.)];
        state.replace_screens(vec![display(1600., 1600.), MONITOR], vec![None, None]);
        assert_eq!(state.screen(), Some(MONITOR));
        let anchor = state.anchor.unwrap();
        assert_eq!(anchor.origin(), (1380., 300.));
        assert_eq!(anchor.dock, original.dock);
        assert_eq!(state.pending, Some(anchor));
        assert_eq!(anchor.rect(MONITOR, state.size, true).right(), 1600.);
    }

    #[test]
    fn named_screen_keeps_its_dock_across_a_swap_and_detach() {
        let neighbor = display(1600., 1600.);
        let mut state = docked();
        state.screens.push(neighbor);
        state.screen_names = vec![Some("A".into()), Some("B".into())];
        let original = state.anchor.unwrap();
        state.replace_screens(
            vec![MONITOR, neighbor],
            vec![Some("B".into()), Some("A".into())],
        );
        assert_eq!(state.screen(), Some(neighbor));
        assert_eq!(state.anchor.unwrap().origin(), (1600., 220.));
        state.replace_screens(vec![MONITOR], vec![Some("B".into())]);
        assert_eq!(state.screen(), Some(MONITOR));
        assert_eq!(state.anchor, Some(original));
    }

    fn docked() -> State {
        let mut state = State::new(Some(Orb::release(MONITOR, (220., 108.), (0., 220.), None)));
        state.screens.push(MONITOR);
        state.view = Some(View {
            source: Some(SourceId::Codex),
            edge: Some(Edge::Left),
            collapsed: false,
        });
        state
    }

    #[test]
    fn own_interactions_keep_the_previous_match_but_never_invent_one() {
        let mut state = docked();
        let mut enabled = SourceToggles::default();
        let mode = OrbMode::Foreground;
        assert!(state.visible(mode, Front::Own, &enabled, false).is_none());
        assert!(state.visible(mode, Front::Other, &enabled, true).is_none());
        assert_eq!(
            state
                .visible(mode, Front::Own, &enabled, true)
                .unwrap()
                .source,
            Some(SourceId::Codex)
        );
        assert_eq!(
            state
                .visible(mode, Front::Source(SourceId::Claude), &enabled, false)
                .unwrap()
                .source,
            Some(SourceId::Claude)
        );
        assert_eq!(
            state
                .visible(OrbMode::Always, Front::Other, &enabled, false)
                .unwrap()
                .source,
            None
        );
        enabled.codex = false;
        assert!(state
            .visible(mode, Front::Source(SourceId::Codex), &enabled, false)
            .is_none());
        assert!(state.visible(mode, Front::Own, &enabled, true).is_none());
        state.view = None;
        assert!(state
            .visible(mode, Front::Own, &SourceToggles::default(), true)
            .is_none());
    }

    #[test]
    fn collapse_is_interruptible_and_only_leaves_a_small_hit_target() {
        let mut state = docked();
        let mut view = state.view.unwrap();
        let t = state.last_active;
        let full = state
            .place(&mut view, None, false, true, t + Duration::from_millis(499))
            .unwrap();
        assert!(!view.collapsed);
        let handle = state
            .place(&mut view, None, false, true, t + FOLD_AFTER)
            .unwrap();
        assert!(view.collapsed);
        assert_eq!(handle.size(), (16., 68.));
        assert_eq!(handle.x, 0.);
        state.rect = Some(handle);
        let reopened = state
            .place(
                &mut view,
                Some((18., handle.y + 3.)),
                false,
                true,
                t + FOLD_AFTER,
            )
            .unwrap();
        assert_eq!(reopened, full);
        assert!(!view.collapsed);
        assert_eq!(
            state
                .place(&mut view, None, true, true, t + Duration::from_secs(1))
                .unwrap(),
            full
        );
        assert_eq!(
            state
                .place(&mut view, None, false, false, t + Duration::from_secs(2))
                .unwrap(),
            full
        );
    }

    #[test]
    fn cancelled_drag_never_changes_the_saved_anchor() {
        let mut state = docked();
        let mut view = state.view.unwrap();
        let old = state.anchor;
        state.press = Some(Press {
            offset: (55., 20.),
            screen: MONITOR,
            dragging: true,
        });
        let preview = state
            .place(&mut view, Some((700., 180.)), true, true, Instant::now())
            .unwrap();
        assert_eq!(preview.origin(), (645., 160.));
        state.press = None;
        assert_eq!(state.release((700., 180.)), None);
        assert_eq!(state.anchor, old);
        assert_eq!(state.pending, None);
        state.press = Some(Press {
            offset: (55., 20.),
            screen: MONITOR,
            dragging: true,
        });
        let end = state.release((700., 31.)).unwrap();
        assert_eq!(end.dock.unwrap().edge, Edge::Top);
        assert_eq!(end.origin(), (645., 0.));
        assert_eq!(state.pending, Some(end));
    }
}
