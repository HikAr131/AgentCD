//! Feed completed reads only. The one-second host clock owns delivery and never polls a reader.
use super::{
    i18n::{self, Lang},
    monitor::SourceState,
    settings::Settings,
    state::{lock, Shared},
    toast,
};
use agentcd_core::{
    alerts::{Engine, Kind, Notice},
    QuotaWindow, SourceId,
};
use tauri::{AppHandle, Manager};

const TIMER_GAP_MS: i64 = 5_000;
const MAX_BODY: usize = 255;

/// Whole remaining percent, following the panel's rule for partly used quotas near 0% or 100%.
pub fn remaining_percent(window: &QuotaWindow) -> u32 {
    let remaining = (100.0 - window.used_percent).clamp(0.0, 100.0);
    if remaining > 0.0 && remaining < 1.0 {
        return 1;
    }
    if remaining > 99.0 && remaining < 100.0 {
        return 99;
    }
    remaining.round() as u32
}

#[derive(Default)]
pub struct Notifier {
    engine: Engine,
    last_call: Option<i64>,
}

impl Notifier {
    pub fn configure(&mut self, settings: &Settings, now: i64) {
        if let Some(previous) = self.last_call.replace(now) {
            if !(0..=TIMER_GAP_MS).contains(&now.saturating_sub(previous)) {
                self.engine.suspend(now);
            }
        }
        for source in SourceId::ALL {
            if !settings.sources.enabled(source) {
                self.engine.disable(source);
            }
        }
        self.engine
            .configure(&settings.alerts, &settings.pause, now);
    }

    pub fn observe(&mut self, state: &SourceState, settings: &Settings, now: i64) {
        self.configure(settings, now);
        if !settings.sources.enabled(state.id) || !state.enabled {
            self.engine.disable(state.id);
            return;
        }
        match (state.origin, state.observed_ms) {
            (Some(origin), Some(observed)) if state.is_fresh(now) && !state.refreshing => {
                self.engine.observe(
                    state.id,
                    origin,
                    state.plan.as_deref(),
                    observed,
                    &state.windows,
                    now,
                );
            }
            _ => self.engine.interrupt(state.id),
        }
    }

    fn ready(&mut self, settings: &Settings, now: i64) -> Option<(String, String)> {
        self.configure(settings, now);
        format_batch(&self.engine.tick(now), settings, now)
    }
}

pub fn tick(app: &AppHandle) {
    let host = app.clone();
    let _ = app.run_on_main_thread(move || {
        let shared = host.state::<Shared>();
        // Serialize the last eligibility check and OS delivery against settings changes.
        let settings = lock(&shared.settings);
        let message =
            lock(&shared.notifier).ready(&settings, chrono::Utc::now().timestamp_millis());
        if let Some((title, body)) = message {
            if !toast::show(&host, &title, &body) {
                crate::log_warn!("system notification rejected");
            }
        }
    });
}

fn line(item: &Notice, lang: Lang, settings: &Settings, now: i64) -> String {
    let label = i18n::window_label(lang, &item.window);
    let label = format!("{} · {label}", i18n::source_name(item.source));
    let text = match item.kind {
        Kind::Low(at) => {
            let percent = remaining_percent(&item.window);
            let mut text = match lang {
                Lang::ZhCn => format!("剩余 {percent}%（{at}% 提醒）"),
                Lang::En => format!("{percent}% left ({at}% alert)"),
            };
            if let Some(reset) =
                i18n::window_reset_long(lang, settings.reset_style, &item.window, now)
            {
                text.push_str(" · ");
                text.push_str(&reset);
            }
            text
        }
        Kind::Before(_) => {
            let left = item.window.resets_at_ms.unwrap_or(now).saturating_sub(now);
            let mins = (left + 59_999) / 60_000;
            let text = match lang {
                Lang::ZhCn => format!("{mins} 分钟后重置"),
                Lang::En => format!("Resets in {mins} min"),
            };
            if item.window.reset_estimated {
                i18n::estimated_long(lang, &text)
            } else {
                text
            }
        }
        Kind::Reset => match lang {
            Lang::ZhCn => "额度已重置".into(),
            Lang::En => "Quota reset".into(),
        },
    };
    format!("{label} — {text}")
}

fn format_batch(notices: &[Notice], settings: &Settings, now: i64) -> Option<(String, String)> {
    let first = notices.first()?;
    let lang = i18n::resolve(settings.language);
    let title = match (first.kind, lang) {
        (Kind::Low(_), Lang::ZhCn) => "额度不多了",
        (Kind::Low(_), Lang::En) => "Running Low on Quota",
        (Kind::Before(_), Lang::ZhCn) => "额度即将重置",
        (Kind::Before(_), Lang::En) => "Quota Resets Soon",
        (Kind::Reset, Lang::ZhCn) => "额度已恢复",
        (Kind::Reset, Lang::En) => "Quota Reset",
    };
    let mut body = String::new();
    for (index, item) in notices.iter().enumerate() {
        let mut row = line(item, lang, settings, now);
        if index > 0 {
            row.insert(0, '\n');
        }
        let rest = notices.len() - index;
        let more = match lang {
            Lang::ZhCn => format!("\n另有 {rest} 项"),
            Lang::En => format!("\nAnd {rest} more"),
        };
        let reserved = if rest > 1 {
            more.encode_utf16().count()
        } else {
            0
        };
        if index >= 3
            || body.encode_utf16().count() + row.encode_utf16().count() + reserved > MAX_BODY
        {
            body.push_str(&more);
            break;
        }
        body.push_str(&row);
    }
    Some((title.into(), body))
}

#[cfg(test)]
mod tests;
