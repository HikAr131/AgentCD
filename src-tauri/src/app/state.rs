use crate::app::{monitor::Monitor, placement::Rect, settings::Settings};
use std::{
    path::PathBuf,
    sync::{Mutex, MutexGuard},
    time::Instant,
};

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Anchor {
    Tray(Rect),
    Orb(Rect),
}

#[derive(Default)]
pub struct UiState {
    pub tray_rect: Option<Rect>,
    pub panel_anchor: Option<Anchor>,
    pub panel_hidden_at: Option<Instant>,
    pub main_normal: Option<super::window_state::Main>,
    pub last_diagnostics: Option<PathBuf>,
}

pub struct Shared {
    pub data: PathBuf,
    pub settings: Mutex<Settings>,
    pub ui: Mutex<UiState>,
    pub monitor: Monitor,
    pub notifier: Mutex<crate::app::notify::Notifier>,
}

pub fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

impl Shared {
    pub fn settings(&self) -> Settings {
        lock(&self.settings).clone()
    }
}
