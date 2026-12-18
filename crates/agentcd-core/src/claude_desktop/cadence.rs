//! Claude's account-wide weekly reset when Desktop's plan history gives none (PLAN 4.1).
//!
//! The weekly limit resets at the same moment every week. A reset time read from a real
//! response stays exact until it passes; after that the next one is projected in whole weeks
//! and marked as estimated. A projection is offered only when Desktop's usage history agrees:
//! every fall in weekly usage lies on a projected reset, usage does fall at a projected reset
//! the history watched closely, and, beyond the week right after the reading's own reset, at
//! least one fall pins the weekly moment to within a day.

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};

use crate::model::{QuotaWindow, Snapshot, WindowKind};
use crate::time::plausible_ms;

pub const WEEK_MS: i64 = 7 * 24 * 3_600_000;
/// Weekly usage only rises within a week: a fall larger than rounding is a reset.
const FALL: f64 = 0.5;
/// A sample may describe usage up to this long before it was written.
const LAG_MS: i64 = 20 * 60_000;
/// A projected reset between two samples this close must show as a fall once at least
/// `WATCHED_USED` percent had been used.
const WATCHED_GAP_MS: i64 = 2 * 3_600_000;
const WATCHED_USED: f64 = 10.0;
/// A fall between two samples this close pins the weekly moment.
const PINNED_GAP_MS: i64 = 24 * 3_600_000;
/// The reading's reset may sit this much more than a week after the reading.
const SLACK_MS: i64 = 60_000;

/// An organization id reduced to a hash: compared in memory, never kept or shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OrgTag(u64);

impl OrgTag {
    pub(crate) fn of(id: &str) -> Option<OrgTag> {
        let id = id.trim();
        if id.is_empty() {
            return None;
        }
        let mut hasher = DefaultHasher::new();
        id.to_ascii_lowercase().hash(&mut hasher);
        Some(OrgTag(hasher.finish()))
    }
}

/// The weekly reset time of a real usage response and when that response was produced.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WeeklyAnchor {
    pub resets_at_ms: i64,
    pub observed_ms: i64,
    pub org: Option<OrgTag>,
}

impl WeeklyAnchor {
    /// The account-wide weekly window of a snapshot read from a response, if it has a real reset.
    pub(crate) fn from_snapshot(snapshot: &Snapshot, org: Option<OrgTag>) -> Option<WeeklyAnchor> {
        WeeklyAnchor::from_windows(&snapshot.windows, snapshot.observed_ms, org)
    }

    pub(crate) fn from_windows(
        windows: &[QuotaWindow],
        observed_ms: i64,
        org: Option<OrgTag>,
    ) -> Option<WeeklyAnchor> {
        let window = weekly_window(windows)?;
        if window.reset_estimated {
            return None;
        }
        let anchor = WeeklyAnchor {
            resets_at_ms: window.resets_at_ms?,
            observed_ms,
            org,
        };
        anchor.valid().then_some(anchor)
    }

    fn valid(&self) -> bool {
        plausible_ms(self.observed_ms)
            && plausible_ms(self.resets_at_ms)
            && self.resets_at_ms > self.observed_ms
            && self.resets_at_ms - self.observed_ms <= WEEK_MS + SLACK_MS
    }
}

/// Weekly usage of one organization from Desktop's plan history.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct UsagePoint {
    pub at_ms: i64,
    pub used_percent: f64,
}

/// Ascending by time, one point per time.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct WeeklySeries {
    pub org: Option<OrgTag>,
    pub points: Vec<UsagePoint>,
}

fn weekly_window(windows: &[QuotaWindow]) -> Option<&QuotaWindow> {
    windows
        .iter()
        .find(|w| w.kind == WindowKind::SevenDay && w.name.is_none())
}

/// Whether a reset of the weekly phase of `reset` falls in `(from, to]`.
fn reset_within(reset: i64, from: i64, to: i64) -> bool {
    if to <= from {
        return false;
    }
    let first = reset + ((from - reset).div_euclid(WEEK_MS) + 1) * WEEK_MS;
    first <= to
}

/// The reset of the weekly window observed at `at_ms` and whether it was projected.
pub(crate) fn weekly_reset(
    anchor: &WeeklyAnchor,
    series: &WeeklySeries,
    at_ms: i64,
) -> Option<(i64, bool)> {
    if !anchor.valid() || !plausible_ms(at_ms) {
        return None;
    }
    if let (Some(a), Some(b)) = (anchor.org, series.org) {
        if a != b {
            return None;
        }
    }
    let reset = anchor.resets_at_ms;
    let mut pinned = false;
    if reset > at_ms {
        // The reading's own period: exact, unless usage fell since it was taken.
        if at_ms <= reset - WEEK_MS {
            return None;
        }
        let (from, to) = (anchor.observed_ms.min(at_ms), anchor.observed_ms.max(at_ms));
        for pair in series.points.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            if b.at_ms <= from || a.at_ms >= to {
                continue;
            }
            if b.used_percent < a.used_percent - FALL
                && !reset_within(reset, a.at_ms - LAG_MS, b.at_ms)
            {
                return None;
            }
        }
        return Some((reset, false));
    }
    for pair in series.points.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        if a.at_ms >= at_ms {
            break;
        }
        // Before the reading's own week the account may have kept another weekly moment.
        if b.at_ms <= reset - WEEK_MS {
            continue;
        }
        let gap = b.at_ms - a.at_ms;
        if b.used_percent < a.used_percent - FALL {
            if !reset_within(reset, a.at_ms - LAG_MS, b.at_ms) {
                return None;
            }
            pinned |= gap <= PINNED_GAP_MS;
        } else if gap <= WATCHED_GAP_MS
            && a.used_percent >= WATCHED_USED
            && reset_within(reset, a.at_ms, b.at_ms - LAG_MS)
        {
            return None;
        }
    }
    let next = reset + ((at_ms - reset) / WEEK_MS + 1) * WEEK_MS;
    // The week right after the reading's own reset rests on the reading itself; further weeks
    // need the history to have seen the weekly moment.
    if !pinned && next - WEEK_MS != reset {
        return None;
    }
    Some((next, true))
}

fn conflicting(a: Option<OrgTag>, b: Option<OrgTag>) -> bool {
    matches!((a, b), (Some(a), Some(b)) if a != b)
}

/// Gives the account-wide weekly window a reset when it has none. `org` is the snapshot's own
/// organization when known: history of another organization is no evidence for it. Only the
/// newest anchor of that organization is tried: an older one may name another weekly moment.
pub(crate) fn fill_weekly_reset(
    snapshot: &mut Snapshot,
    org: Option<OrgTag>,
    anchors: &[Option<WeeklyAnchor>],
    series: &WeeklySeries,
) {
    let at_ms = snapshot.observed_ms;
    let Some(window) = snapshot
        .windows
        .iter_mut()
        .find(|w| w.kind == WindowKind::SevenDay && w.name.is_none())
    else {
        return;
    };
    if window.resets_at_ms.is_some() {
        return;
    }
    let scoped = WeeklySeries {
        org: org.or(series.org),
        points: if conflicting(org, series.org) {
            Vec::new()
        } else {
            series.points.clone()
        },
    };
    let anchor = anchors
        .iter()
        .flatten()
        .filter(|a| a.valid() && !conflicting(a.org, scoped.org))
        .max_by_key(|a| a.observed_ms);
    if let Some((reset, estimated)) = anchor.and_then(|a| weekly_reset(a, &scoped, at_ms)) {
        window.resets_at_ms = Some(reset);
        window.reset_estimated = estimated;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Origin, SourceId};

    const H: i64 = 3_600_000;
    // Thursday 2026-10-01 21:00:00.319 UTC, as Claude Code cached it.
    const RESET: i64 = 1_790_888_400_319;
    const OBSERVED: i64 = RESET - 5 * 24 * H;

    fn anchor(org: Option<&str>) -> WeeklyAnchor {
        WeeklyAnchor {
            resets_at_ms: RESET,
            observed_ms: OBSERVED,
            org: org.and_then(OrgTag::of),
        }
    }

    fn series(points: &[(i64, f64)]) -> WeeklySeries {
        WeeklySeries {
            org: OrgTag::of("org-a"),
            points: points
                .iter()
                .map(|&(at_ms, used_percent)| UsagePoint {
                    at_ms,
                    used_percent,
                })
                .collect(),
        }
    }

    /// A reset `weeks` after the anchor's, seen between samples `before` and `after` hours
    /// around it.
    fn reset_seen(weeks: i64, before: i64, after: i64, used: f64) -> [(i64, f64); 2] {
        let at = RESET + weeks * WEEK_MS;
        [(at - before * H, used), (at + after * H, 1.0)]
    }

    #[test]
    fn projects_whole_weeks_when_history_agrees() {
        let mut points = Vec::new();
        points.extend(reset_seen(7, 2, 10, 95.0));
        points.extend(reset_seen(8, 5, 9, 99.0));
        points.extend(reset_seen(10, 40, 18, 100.0));
        points.extend(reset_seen(11, 2, 8, 99.0));
        let at = RESET + 11 * WEEK_MS + 10 * H;
        points.push((at, 2.0));
        let s = series(&points);
        assert_eq!(
            weekly_reset(&anchor(Some("org-a")), &s, at),
            Some((RESET + 12 * WEEK_MS, true))
        );
        assert_eq!(
            weekly_reset(&anchor(None), &s, at),
            Some((RESET + 12 * WEEK_MS, true)),
            "an unknown organization relies on the history alone"
        );
        assert_eq!(weekly_reset(&anchor(Some("org-b")), &s, at), None);
    }

    #[test]
    fn the_week_after_the_readings_own_reset_needs_no_other_evidence() {
        let at = RESET + 5 * 60_000;
        assert_eq!(
            weekly_reset(&anchor(None), &WeeklySeries::default(), at),
            Some((RESET + WEEK_MS, true))
        );
        let fell = series(&[(RESET - 10 * 60_000, 60.0), (at, 0.0)]);
        assert_eq!(
            weekly_reset(&anchor(None), &fell, at),
            Some((RESET + WEEK_MS, true))
        );
        // Usage watched across the reset without falling contradicts the reading.
        let held = series(&[(RESET - 30 * 60_000, 60.0), (RESET + 40 * 60_000, 61.0)]);
        assert_eq!(
            weekly_reset(&anchor(None), &held, RESET + 40 * 60_000),
            None
        );
        // A week on, the history must have seen the weekly moment.
        assert_eq!(
            weekly_reset(&anchor(None), &WeeklySeries::default(), RESET + WEEK_MS + H),
            None
        );
    }

    #[test]
    fn fill_uses_the_newest_anchor_of_the_snapshots_organization() {
        let mut points = Vec::from(reset_seen(7, 2, 10, 95.0));
        let at = RESET + 7 * WEEK_MS + 12 * H;
        points.push((at, 3.0));
        let history = series(&points);
        let weekly = |org: Option<&str>, anchors: &[Option<WeeklyAnchor>]| {
            let mut snapshot = Snapshot::new(
                SourceId::Claude,
                Origin::ClaudeDesktopCache,
                at,
                None,
                vec![QuotaWindow {
                    kind: WindowKind::SevenDay,
                    name: None,
                    minutes: Some(10_080),
                    used_percent: 3.0,
                    resets_at_ms: None,
                    reset_estimated: false,
                }],
            );
            fill_weekly_reset(&mut snapshot, org.and_then(OrgTag::of), anchors, &history);
            snapshot.windows[0].resets_at_ms
        };
        let a = anchor(Some("org-a"));
        assert_eq!(weekly(Some("org-a"), &[Some(a)]), Some(RESET + 8 * WEEK_MS));
        assert_eq!(weekly(None, &[Some(a)]), Some(RESET + 8 * WEEK_MS));
        // A reading of another organization gets nothing from this history or this anchor.
        assert_eq!(weekly(Some("org-b"), &[Some(a)]), None);
        assert_eq!(weekly(Some("org-b"), &[Some(anchor(None))]), None);
        // A newer anchor the history rejects is not replaced by an older one.
        let newer = WeeklyAnchor {
            resets_at_ms: RESET + 6 * WEEK_MS + 15 * H,
            observed_ms: RESET + 6 * WEEK_MS + 10 * H,
            org: OrgTag::of("org-a"),
        };
        assert_eq!(weekly(Some("org-a"), &[Some(a), Some(newer)]), None);
        // An anchor of another organization is set aside before the newest is chosen.
        let other = WeeklyAnchor {
            org: OrgTag::of("org-b"),
            ..newer
        };
        assert_eq!(
            weekly(Some("org-a"), &[Some(a), Some(other)]),
            Some(RESET + 8 * WEEK_MS)
        );
    }

    #[test]
    fn a_fall_off_the_weekly_moment_stops_the_projection() {
        let mut points = Vec::from(reset_seen(7, 2, 10, 95.0));
        let shifted = RESET + 8 * WEEK_MS + 6 * H;
        points.extend([(shifted - H, 90.0), (shifted, 0.0)]);
        let at = shifted + 2 * H;
        points.push((at, 3.0));
        assert_eq!(weekly_reset(&anchor(None), &series(&points), at), None);
        // A different moment before the reading's own week is no evidence against it.
        let earlier = RESET - WEEK_MS - 2 * 24 * H;
        let mut points = vec![(earlier - H, 90.0), (earlier, 0.0)];
        points.extend(reset_seen(1, 2, 10, 95.0));
        let at = RESET + WEEK_MS + 12 * H;
        points.push((at, 3.0));
        assert_eq!(
            weekly_reset(&anchor(None), &series(&points), at),
            Some((RESET + 2 * WEEK_MS, true))
        );
    }

    #[test]
    fn a_watched_moment_without_a_fall_stops_the_projection() {
        let mut points = Vec::from(reset_seen(7, 2, 10, 95.0));
        let moment = RESET + 8 * WEEK_MS;
        points.extend([(moment - 30 * 60_000, 40.0), (moment + 40 * 60_000, 41.0)]);
        let at = moment + 2 * H;
        points.push((at, 42.0));
        assert_eq!(weekly_reset(&anchor(None), &series(&points), at), None);
        // Low usage cannot show a reset: no contradiction.
        let mut quiet = Vec::from(reset_seen(7, 2, 10, 95.0));
        quiet.extend([(moment - 30 * 60_000, 4.0), (moment + 40 * 60_000, 4.0)]);
        quiet.push((at, 5.0));
        assert_eq!(
            weekly_reset(&anchor(None), &series(&quiet), at),
            Some((RESET + 9 * WEEK_MS, true))
        );
        // A sample written within the lag may still show the old week.
        let mut lagging = Vec::from(reset_seen(7, 2, 10, 95.0));
        lagging.extend([
            (moment - 10 * 60_000, 40.0),
            (moment + 5 * 60_000, 40.0),
            (moment + 20 * 60_000, 0.0),
        ]);
        lagging.push((at, 1.0));
        assert_eq!(
            weekly_reset(&anchor(None), &series(&lagging), at),
            Some((RESET + 9 * WEEK_MS, true))
        );
    }

    #[test]
    fn a_projection_needs_a_fall_pinned_within_a_day() {
        let wide = reset_seen(7, 20, 30, 95.0);
        let at = RESET + 7 * WEEK_MS + 40 * H;
        let mut points = Vec::from(wide);
        points.push((at, 4.0));
        assert_eq!(weekly_reset(&anchor(None), &series(&points), at), None);
        assert_eq!(
            weekly_reset(&anchor(None), &WeeklySeries::default(), at),
            None
        );
    }

    #[test]
    fn a_real_reset_holds_until_usage_falls() {
        let at = OBSERVED + 3 * H;
        let quiet = series(&[(OBSERVED - H, 30.0), (OBSERVED + H, 31.0), (at, 33.0)]);
        assert_eq!(
            weekly_reset(&anchor(None), &quiet, at),
            Some((RESET, false))
        );
        assert_eq!(
            weekly_reset(&anchor(None), &WeeklySeries::default(), at),
            Some((RESET, false))
        );
        let fell = series(&[(OBSERVED + H, 31.0), (OBSERVED + 2 * H, 0.0), (at, 1.0)]);
        assert_eq!(weekly_reset(&anchor(None), &fell, at), None);
        // The fall that began the reading's own week is explained by it.
        let began = series(&[
            (RESET - WEEK_MS - H, 80.0),
            (RESET - WEEK_MS + H, 0.0),
            (at, 33.0),
        ]);
        let early = WeeklyAnchor {
            observed_ms: RESET - WEEK_MS + 30 * 60_000,
            ..anchor(None)
        };
        assert_eq!(weekly_reset(&early, &began, at), Some((RESET, false)));
        assert_eq!(
            weekly_reset(&anchor(None), &quiet, RESET - WEEK_MS - H),
            None,
            "a sample from an earlier week"
        );
    }

    #[test]
    fn implausible_anchors_are_ignored() {
        let at = OBSERVED + H;
        for bad in [
            WeeklyAnchor {
                resets_at_ms: OBSERVED,
                ..anchor(None)
            },
            WeeklyAnchor {
                resets_at_ms: OBSERVED + WEEK_MS + 2 * SLACK_MS,
                ..anchor(None)
            },
            WeeklyAnchor {
                observed_ms: 1000,
                ..anchor(None)
            },
        ] {
            assert_eq!(weekly_reset(&bad, &WeeklySeries::default(), at), None);
        }
    }

    #[test]
    fn fill_only_touches_a_weekly_window_without_a_reset() {
        let window = |kind, name: Option<&str>, reset| QuotaWindow {
            kind,
            name: name.map(str::to_owned),
            minutes: Some(10_080),
            used_percent: 2.0,
            resets_at_ms: reset,
            reset_estimated: false,
        };
        let at = OBSERVED + H;
        let mut snapshot = Snapshot::new(
            SourceId::Claude,
            Origin::ClaudeDesktopCache,
            at,
            None,
            vec![
                window(WindowKind::SevenDay, None, None),
                window(WindowKind::ModelWeek, Some("Fable"), None),
            ],
        );
        let older = WeeklyAnchor {
            observed_ms: OBSERVED - 24 * H,
            resets_at_ms: RESET - 3 * H,
            org: None,
        };
        fill_weekly_reset(
            &mut snapshot,
            None,
            &[Some(older), None, Some(anchor(None))],
            &WeeklySeries::default(),
        );
        assert_eq!(
            snapshot.windows[0].resets_at_ms,
            Some(RESET),
            "newest anchor first"
        );
        assert!(!snapshot.windows[0].reset_estimated);
        assert_eq!(snapshot.windows[1].resets_at_ms, None);
        assert_eq!(
            WeeklyAnchor::from_snapshot(&snapshot, None),
            Some(WeeklyAnchor {
                resets_at_ms: RESET,
                observed_ms: at,
                org: None
            })
        );
        snapshot.windows[0].reset_estimated = true;
        assert_eq!(WeeklyAnchor::from_snapshot(&snapshot, None), None);
    }

    #[test]
    fn reset_moments_between_samples() {
        assert!(reset_within(RESET, RESET - 1, RESET));
        assert!(!reset_within(RESET, RESET, RESET + H));
        assert!(reset_within(
            RESET,
            RESET - 3 * WEEK_MS - 1,
            RESET - 3 * WEEK_MS
        ));
        assert!(reset_within(
            RESET,
            RESET + 2 * WEEK_MS - H,
            RESET + 2 * WEEK_MS + H
        ));
        assert!(!reset_within(RESET, RESET + H, RESET + 2 * H));
        assert!(!reset_within(RESET, RESET + H, RESET - H));
    }
}
