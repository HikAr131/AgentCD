use crate::{
    analytics::{known_model, SeriesKey},
    SourceId, WindowKind,
};
use serde::{Deserialize, Deserializer, Serialize};
use std::collections::HashSet;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, tag = "mode", rename_all = "camelCase")]
pub enum Pause {
    #[default]
    Off,
    Manual,
    Until {
        #[serde(rename = "untilMs")]
        until_ms: i64,
    },
}

impl Pause {
    pub fn active(&self, now: i64) -> bool {
        match self {
            Self::Off => false,
            Self::Manual => true,
            Self::Until { until_ms } => now < *until_ms,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rule {
    pub low: Vec<u8>,
    pub before: Vec<u8>,
    pub reset: bool,
}

impl Default for Rule {
    fn default() -> Self {
        Self {
            low: vec![30, 20, 10, 5],
            before: Vec::new(),
            reset: true,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Period {
    pub kind: WindowKind,
    pub minutes: u32,
}

// A missing field means inheritance. Explicit nulls are not part of the contract.
fn present<'de, T: Deserialize<'de>, D: Deserializer<'de>>(d: D) -> Result<Option<T>, D::Error> {
    T::deserialize(d).map(Some)
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Scope {
    pub source: SourceId,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub model_key: Option<String>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub period: Option<Period>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Fields {
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub low: Option<Vec<u8>>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub before: Option<Vec<u8>>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub reset: Option<bool>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Override {
    pub scope: Scope,
    pub rule: Fields,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rules {
    pub defaults: Rule,
    pub overrides: Vec<Override>,
}

fn normalize(levels: &mut Vec<u8>, before: bool) -> bool {
    let valid = levels.len() <= if before { 3 } else { 99 }
        && levels.iter().all(|level| {
            if before {
                matches!(level, 5 | 15 | 30)
            } else {
                (1..=99).contains(level)
            }
        });
    if valid {
        levels.sort_unstable_by(|a, b| b.cmp(a));
        levels.dedup();
    }
    valid
}

impl Rules {
    pub fn validate(&mut self) -> bool {
        let mut seen = HashSet::new();
        self.overrides.len() <= 128
            && normalize(&mut self.defaults.low, false)
            && normalize(&mut self.defaults.before, true)
            && self.overrides.iter_mut().all(|entry| {
                let scope = &entry.scope;
                let fields = &mut entry.rule;
                let model = scope.model_key.as_deref();
                seen.insert(scope.clone())
                    && model.is_none_or(|m| {
                        (scope.source != SourceId::Antigravity || !m.is_empty())
                            && known_model(scope.source, m) == Some(m)
                    })
                    && scope.period.is_none_or(|p| {
                        model.is_some_and(|m| {
                            SeriesKey {
                                source: scope.source,
                                model_key: m.to_owned(),
                                kind: p.kind,
                                minutes: p.minutes,
                            }
                            .valid()
                        })
                    })
                    && fields != &Fields::default()
                    && fields.low.as_mut().is_none_or(|v| normalize(v, false))
                    && fields.before.as_mut().is_none_or(|v| normalize(v, true))
            })
    }

    pub fn resolve(&self, source: SourceId, model: &str, period: Period) -> Rule {
        let mut resolved = self.defaults.clone();
        for (name, span) in [
            (None, None),
            (Some(model), None),
            (Some(model), Some(period)),
        ] {
            if let Some(entry) = self.overrides.iter().find(|entry| {
                let scope = &entry.scope;
                scope.source == source && scope.model_key.as_deref() == name && scope.period == span
            }) {
                let fields = &entry.rule;
                if let Some(low) = &fields.low {
                    resolved.low.clone_from(low);
                }
                if let Some(before) = &fields.before {
                    resolved.before.clone_from(before);
                }
                if let Some(reset) = fields.reset {
                    resolved.reset = reset;
                }
            }
        }
        resolved
    }
}
