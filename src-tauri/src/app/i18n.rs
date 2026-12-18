//! Strings the native side shows itself: tray menu, tray tooltip and notifications.
use crate::app::settings::{Language, ResetStyle};
use agentcd_core::{QuotaWindow, SourceId, WindowKind};
use chrono::{Datelike, Local, TimeZone};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lang {
    ZhCn,
    En,
}

pub fn resolve(setting: Language) -> Lang {
    match setting {
        Language::ZhCn => Lang::ZhCn,
        Language::En => Lang::En,
        Language::System => match sys_locale::get_locale() {
            Some(locale) if locale.to_ascii_lowercase().starts_with("zh") => Lang::ZhCn,
            Some(_) => Lang::En,
            None => Lang::ZhCn,
        },
    }
}

pub fn source_name(source: SourceId) -> &'static str {
    match source {
        SourceId::Codex => "Codex",
        SourceId::Claude => "Claude",
        SourceId::Antigravity => "Antigravity",
    }
}

pub struct Menu {
    pub open_panel: &'static str,
    pub show_orb: &'static str,
    pub hide_orb: &'static str,
    pub disable_edge_hide: &'static str,
    pub overview: &'static str,
    pub history: &'static str,
    pub habits: &'static str,
    pub notifications: &'static str,
    pub settings: &'static str,
    pub quit: &'static str,
}

pub fn menu(lang: Lang) -> Menu {
    match lang {
        Lang::ZhCn => Menu {
            open_panel: "打开面板",
            show_orb: "显示悬浮窗",
            hide_orb: "隐藏悬浮窗",
            disable_edge_hide: "关闭贴边自动收起",
            overview: "额度总览",
            history: "历史趋势",
            habits: "使用习惯",
            notifications: "通知",
            settings: "设置…",
            quit: "退出 AgentCD",
        },
        Lang::En => Menu {
            open_panel: "Open Panel",
            show_orb: "Show Floating Gauge",
            hide_orb: "Hide Floating Gauge",
            disable_edge_hide: "Turn Off Edge Auto-Hide",
            overview: "Overview",
            history: "History",
            habits: "Usage patterns",
            notifications: "Notifications",
            settings: "Settings…",
            quit: "Quit AgentCD",
        },
    }
}

pub fn first_run_notice(lang: Lang) -> &'static str {
    match lang {
        Lang::ZhCn => "AgentCD 在托盘里运行。点一下托盘图标查看额度，右键可以退出。",
        Lang::En => "AgentCD is running in the notification area. Click its icon to see your quotas; right-click to quit.",
    }
}

/// After the new version took over from the old one.
pub fn update_done(lang: Lang, version: &str) -> String {
    match lang {
        Lang::ZhCn => format!("AgentCD 已更新到 v{version}"),
        Lang::En => format!("AgentCD was updated to v{version}"),
    }
}

/// The old version started again because the new one did not get ready.
pub fn update_failed(lang: Lang) -> &'static str {
    match lang {
        Lang::ZhCn => "更新没成功，已恢复旧版",
        Lang::En => "The update didn't finish; AgentCD went back to the previous version.",
    }
}

/// A start from a copy an update left behind (`.new.exe` / `.old.exe`) that could not be put
/// back under the original name. `running`: another AgentCD holds the files.
pub fn update_startup_failed(lang: Lang, running: bool) -> &'static str {
    match (lang, running) {
        (Lang::ZhCn, true) => {
            "AgentCD 正在运行，旧版没有恢复。请先退出 AgentCD，再打开这个文件。"
        }
        (Lang::ZhCn, false) => {
            "这是更新时留下的副本，没能改回原来的名字。请打开同一文件夹里名字不带 .new 或 .old 的 AgentCD。"
        }
        (Lang::En, true) => {
            "AgentCD is already running, so the previous version wasn't restored. Quit AgentCD, then open this file again."
        }
        (Lang::En, false) => {
            "This copy was left behind by an update and couldn't get its original name back. Open the AgentCD in the same folder whose name has no .new or .old."
        }
    }
}

pub fn window_label(lang: Lang, window: &QuotaWindow) -> String {
    let span = match (window.kind, window.minutes) {
        (WindowKind::FiveHour, _) => match lang {
            Lang::ZhCn => "5 小时".to_string(),
            Lang::En => "5-hour".to_string(),
        },
        (WindowKind::SevenDay | WindowKind::ModelWeek, _) => match lang {
            Lang::ZhCn => "每周".to_string(),
            Lang::En => "weekly".to_string(),
        },
        (WindowKind::Other, Some(minutes)) if minutes % 1440 == 0 => match lang {
            Lang::ZhCn => format!("{} 天", minutes / 1440),
            Lang::En => format!("{}-day", minutes / 1440),
        },
        (WindowKind::Other, Some(minutes)) if minutes % 60 == 0 => match lang {
            Lang::ZhCn => format!("{} 小时", minutes / 60),
            Lang::En => format!("{}-hour", minutes / 60),
        },
        (WindowKind::Other, Some(minutes)) => match lang {
            Lang::ZhCn => format!("{minutes} 分钟"),
            Lang::En => format!("{minutes}-minute"),
        },
        (WindowKind::Other, None) => String::new(),
    };
    match (&window.name, lang) {
        (Some(name), Lang::ZhCn) => format!("{name} {span}"),
        (Some(name), Lang::En) => format!("{name} {span}"),
        (None, Lang::En) => capitalize(&span),
        (None, Lang::ZhCn) => span,
    }
}

fn capitalize(text: &str) -> String {
    let mut chars = text.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

const WEEKDAYS_ZH: [&str; 7] = ["周一", "周二", "周三", "周四", "周五", "周六", "周日"];
const WEEKDAYS_EN: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];

const MONTHS_EN: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

/// `1月10日` / `Jan 10`.
fn date_text(lang: Lang, month: u32, day: u32) -> String {
    match lang {
        Lang::ZhCn => format!("{month}月{day}日"),
        Lang::En => format!("{} {day}", MONTHS_EN[(month as usize).clamp(1, 12) - 1]),
    }
}

/// `42m`, `3h`; further out by style: the weekday (`周五`) within the next six calendar days,
/// else the date (`12月4日`); or always the date. Same rules as the panel (`src/logic/time.ts`).
pub fn reset_short(lang: Lang, style: ResetStyle, resets_at_ms: i64, now_ms: i64) -> String {
    let left = resets_at_ms - now_ms;
    if left < 3_600_000 {
        return format!("{}m", (left.max(0) / 60_000).max(1));
    }
    if left < 86_400_000 {
        return format!("{}h", left / 3_600_000);
    }
    let (Some(at), Some(now)) = (
        Local.timestamp_millis_opt(resets_at_ms).single(),
        Local.timestamp_millis_opt(now_ms).single(),
    ) else {
        return String::new();
    };
    let days_ahead = (at.date_naive() - now.date_naive()).num_days();
    if style == ResetStyle::Date || days_ahead > 6 {
        return date_text(lang, at.month(), at.day());
    }
    let index = at.weekday().num_days_from_monday() as usize;
    match lang {
        Lang::ZhCn => WEEKDAYS_ZH[index].to_string(),
        Lang::En => WEEKDAYS_EN[index].to_string(),
    }
}

/// `42 分钟后重置`, `3 小时 12 分钟后重置`, then `周五 09:00 重置` or `12月4日 09:00 重置` by
/// style.
pub fn reset_long(lang: Lang, style: ResetStyle, resets_at_ms: i64, now_ms: i64) -> String {
    let left = (resets_at_ms - now_ms).max(0);
    let hours = left / 3_600_000;
    let minutes = (left % 3_600_000) / 60_000;
    if left < 3_600_000 {
        let minutes = minutes.max(1);
        return match lang {
            Lang::ZhCn => format!("{minutes} 分钟后重置"),
            Lang::En => format!("resets in {minutes} min"),
        };
    }
    if left < 86_400_000 {
        return match (lang, minutes) {
            (Lang::ZhCn, 0) => format!("{hours} 小时后重置"),
            (Lang::ZhCn, _) => format!("{hours} 小时 {minutes} 分钟后重置"),
            (Lang::En, 0) => format!("resets in {hours} h"),
            (Lang::En, _) => format!("resets in {hours} h {minutes} min"),
        };
    }
    let Some(at) = Local.timestamp_millis_opt(resets_at_ms).single() else {
        return String::new();
    };
    let day = reset_short(lang, style, resets_at_ms, now_ms);
    // Clock style as in the panel: 24-hour in Chinese, 12-hour in English.
    match lang {
        Lang::ZhCn => format!("{day} {} 重置", at.format("%H:%M")),
        Lang::En => format!("resets {day} {}", at.format("%-I:%M %p")),
    }
}

/// Marks a reset that was projected rather than read (PLAN 4.1): `预计周四 13:00 重置`,
/// `预计 3 小时后重置`, `resets Thu 1:00 PM (est.)`.
pub fn estimated_long(lang: Lang, text: &str) -> String {
    match lang {
        Lang::ZhCn if text.starts_with(|c: char| c.is_ascii_digit()) => format!("预计 {text}"),
        Lang::ZhCn => format!("预计{text}"),
        Lang::En => format!("{text} (est.)"),
    }
}

/// [`reset_long`] of a window, marked when estimated; `None` without a reset. Compact readouts
/// ([`reset_short`]: tray tooltip, taskbar) stay unmarked, as in the panel.
pub fn window_reset_long(
    lang: Lang,
    style: ResetStyle,
    window: &QuotaWindow,
    now_ms: i64,
) -> Option<String> {
    let text = reset_long(lang, style, window.resets_at_ms?, now_ms);
    Some(if window.reset_estimated {
        estimated_long(lang, &text)
    } else {
        text
    })
}

pub fn tooltip_line(
    lang: Lang,
    source: SourceId,
    remaining: Option<(u32, Option<String>)>,
) -> String {
    let name = source_name(source);
    match (remaining, lang) {
        (Some((percent, Some(reset))), Lang::ZhCn) => format!("{name} 剩 {percent}% · {reset}"),
        (Some((percent, None)), Lang::ZhCn) => format!("{name} 剩 {percent}%"),
        (Some((percent, Some(reset))), Lang::En) => format!("{name} {percent}% left · {reset}"),
        (Some((percent, None)), Lang::En) => format!("{name} {percent}% left"),
        (None, _) => format!("{name} —"),
    }
}

pub fn reset_notice(lang: Lang, source: SourceId, label: &str) -> (String, String) {
    let name = source_name(source);
    match lang {
        Lang::ZhCn => (
            format!("{name} 额度已恢复"),
            format!("{label}额度已经重置，可以继续使用。"),
        ),
        Lang::En => (
            format!("{name} quota is back"),
            format!("The {label} limit has reset."),
        ),
    }
}

pub fn low_notice(
    lang: Lang,
    source: SourceId,
    label: &str,
    percent: u32,
    reset: Option<&str>,
) -> (String, String) {
    let name = source_name(source);
    match (lang, reset) {
        (Lang::ZhCn, Some(reset)) => (
            format!("{name} 额度不多了"),
            format!("{label}只剩 {percent}%，{reset}。"),
        ),
        (Lang::ZhCn, None) => (
            format!("{name} 额度不多了"),
            format!("{label}只剩 {percent}%。"),
        ),
        (Lang::En, Some(reset)) => (
            format!("{name} is running low"),
            format!("{percent}% of the {label} limit left; {reset}."),
        ),
        (Lang::En, None) => (
            format!("{name} is running low"),
            format!("{percent}% of the {label} limit left."),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn window(kind: WindowKind, name: Option<&str>, minutes: Option<u32>) -> QuotaWindow {
        QuotaWindow {
            kind,
            name: name.map(str::to_string),
            minutes,
            used_percent: 0.0,
            resets_at_ms: None,
            reset_estimated: false,
        }
    }

    #[test]
    fn update_notices() {
        assert_eq!(update_done(Lang::ZhCn, "0.0.2"), "AgentCD 已更新到 v0.0.2");
        assert_eq!(
            update_done(Lang::En, "0.0.2"),
            "AgentCD was updated to v0.0.2"
        );
        assert_eq!(update_failed(Lang::ZhCn), "更新没成功，已恢复旧版");
        assert!(update_failed(Lang::En).contains("previous version"));
        for lang in [Lang::ZhCn, Lang::En] {
            assert_ne!(
                update_startup_failed(lang, true),
                update_startup_failed(lang, false)
            );
        }
    }

    #[test]
    fn labels() {
        assert_eq!(
            window_label(Lang::ZhCn, &window(WindowKind::FiveHour, None, Some(300))),
            "5 小时"
        );
        assert_eq!(
            window_label(
                Lang::ZhCn,
                &window(WindowKind::ModelWeek, Some("Fable"), Some(10080))
            ),
            "Fable 每周"
        );
        assert_eq!(
            window_label(Lang::En, &window(WindowKind::SevenDay, None, Some(10080))),
            "Weekly"
        );
        assert_eq!(
            window_label(Lang::ZhCn, &window(WindowKind::Other, None, Some(1440))),
            "1 天"
        );
        assert_eq!(
            window_label(Lang::ZhCn, &window(WindowKind::Other, None, Some(1500))),
            "25 小时"
        );
    }

    #[test]
    fn estimated_resets_are_marked() {
        let now = 1_800_000_000_000;
        let w = ResetStyle::Weekday;
        let mut weekly = window(WindowKind::SevenDay, None, Some(10080));
        assert_eq!(window_reset_long(Lang::ZhCn, w, &weekly, now), None);
        weekly.resets_at_ms = Some(now + 3 * 3_600_000);
        assert_eq!(
            window_reset_long(Lang::ZhCn, w, &weekly, now).as_deref(),
            Some("3 小时后重置")
        );
        weekly.reset_estimated = true;
        assert_eq!(
            window_reset_long(Lang::ZhCn, w, &weekly, now).as_deref(),
            Some("预计 3 小时后重置")
        );
        assert_eq!(
            window_reset_long(Lang::En, w, &weekly, now).as_deref(),
            Some("resets in 3 h (est.)")
        );
        assert_eq!(
            estimated_long(Lang::ZhCn, "周四 13:00 重置"),
            "预计周四 13:00 重置"
        );
    }

    #[test]
    fn reset_texts() {
        let now = 1_800_000_000_000;
        let w = ResetStyle::Weekday;
        assert_eq!(reset_short(Lang::ZhCn, w, now + 42 * 60_000, now), "42m");
        assert_eq!(
            reset_short(Lang::ZhCn, w, now + 3 * 3_600_000 + 5, now),
            "3h"
        );
        assert_eq!(
            reset_long(Lang::ZhCn, w, now + 3 * 3_600_000 + 12 * 60_000, now),
            "3 小时 12 分钟后重置"
        );
        assert_eq!(
            reset_long(Lang::ZhCn, w, now + 2 * 3_600_000, now),
            "2 小时后重置"
        );
        assert_eq!(reset_long(Lang::ZhCn, w, now + 30_000, now), "1 分钟后重置");
        let later = now + 3 * 86_400_000 + 5 * 3_600_000;
        let at = Local.timestamp_millis_opt(later).single().unwrap();
        assert_eq!(
            reset_short(Lang::ZhCn, ResetStyle::Date, later, now),
            format!("{}月{}日", at.month(), at.day())
        );
        assert!(reset_long(Lang::ZhCn, ResetStyle::Date, later, now).ends_with(" 重置"));
        assert_eq!(date_text(Lang::En, 1, 10), "Jan 10");
        assert_eq!(date_text(Lang::En, 12, 4), "Dec 4");
        assert_eq!(date_text(Lang::ZhCn, 1, 10), "1月10日");
        let english = reset_long(Lang::En, ResetStyle::Date, later, now);
        let clock = at.format("%-I:%M %p").to_string();
        assert!(
            english.ends_with(&clock) && (clock.ends_with("AM") || clock.ends_with("PM")),
            "{english}"
        );
        let date = |ms: i64| {
            Local
                .timestamp_millis_opt(ms)
                .single()
                .unwrap()
                .date_naive()
        };
        for days in [2, 6, 7, 8, 12] {
            let at = now + days * 86_400_000;
            let text = reset_short(Lang::ZhCn, w, at, now);
            let ahead = (date(at) - date(now)).num_days();
            assert_eq!(text.contains('月'), ahead > 6, "{days} days: {text}");
        }
    }
}
