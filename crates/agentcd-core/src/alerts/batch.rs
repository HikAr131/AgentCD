use super::{track::threshold_value, Kind, Notice, Track};
use crate::analytics::SeriesKey;
use std::collections::{HashMap, VecDeque};

const MERGE_MS: i64 = 3_000;

struct Batch {
    start: i64,
    events: Vec<(SeriesKey, Kind)>,
}

#[derive(Default)]
pub(super) struct Queue(VecDeque<Batch>);

impl Queue {
    pub fn push(&mut self, now: i64, key: &SeriesKey, kind: Kind) {
        if self.0.back().is_none_or(|b| now - b.start >= MERGE_MS) {
            self.0.push_back(Batch {
                start: now,
                events: Vec::new(),
            });
        }
        let batch = self.0.back_mut().unwrap();
        if let Some((_, old)) = batch
            .events
            .iter_mut()
            .find(|(id, e)| id == key && std::mem::discriminant(e) == std::mem::discriminant(&kind))
        {
            *old = (*old).min(kind);
        } else {
            batch.events.push((key.clone(), kind));
        }
    }

    pub fn cancel(&mut self, key: &SeriesKey) {
        self.cancel_if(key, |_| true);
    }

    pub fn cancel_if(&mut self, key: &SeriesKey, mut drop: impl FnMut(Kind) -> bool) {
        self.0.retain_mut(|b| {
            b.events.retain(|(id, kind)| id != key || !drop(*kind));
            !b.events.is_empty()
        });
    }

    pub fn take(&mut self, now: i64, tracks: &HashMap<SeriesKey, Track>) -> Vec<Notice> {
        let mut out = Vec::new();
        while self.0.front().is_some_and(|b| now - b.start >= MERGE_MS) && out.is_empty() {
            let batch = self.0.pop_front().unwrap();
            for (id, kind) in batch.events {
                let Some(track) = tracks.get(&id).filter(|t| t.valid(now)) else {
                    continue;
                };
                if let Kind::Low(at) = kind {
                    if threshold_value(&track.window) > f64::from(at) {
                        continue;
                    }
                }
                out.push(Notice {
                    source: id.source,
                    window: track.window.clone(),
                    kind,
                });
            }
        }
        out.sort_by_key(|n| (n.kind, n.source, n.window.name.clone(), n.window.minutes));
        out
    }
}
