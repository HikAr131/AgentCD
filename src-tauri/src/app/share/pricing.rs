//! Offline API-equivalent estimates. Only catalog names may reach the share image.
use super::Tokens;
use serde::Deserialize;
use std::{collections::HashMap, sync::LazyLock};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Rates {
    #[serde(default)]
    above: u64,
    input: f64,
    output: f64,
    cached_input: Option<f64>,
    cache_write: Option<f64>,
    cache_write1h: Option<f64>,
}

#[derive(Deserialize)]
struct Plan {
    prices: Rates,
    #[serde(default)]
    tiers: Vec<Rates>,
}

#[derive(Deserialize)]
struct Period {
    #[serde(default)]
    from: String,
    to: Option<String>,
    #[serde(flatten)]
    plan: Plan,
}

#[derive(Deserialize)]
struct Model {
    id: String,
    name: String,
    #[serde(default)]
    aliases: Vec<String>,
    #[serde(flatten)]
    standard: Plan,
    fast: Option<Plan>,
    #[serde(default)]
    periods: Vec<Period>,
}

static MODELS: LazyLock<Vec<Model>> = LazyLock::new(|| {
    serde_json::from_str(include_str!("prices.json")).expect("bundled agent-speed prices")
});
static LOOKUP: LazyLock<HashMap<String, &'static Model>> = LazyLock::new(|| {
    let mut map = HashMap::new();
    for model in MODELS.iter() {
        for key in model.aliases.iter().chain([&model.id, &model.name]) {
            map.insert(key.to_ascii_lowercase(), model);
        }
    }
    map
});

fn lookup(raw: &str) -> Option<&'static Model> {
    let key = raw.trim().to_ascii_lowercase();
    if let Some(model) = LOOKUP.get(&key) {
        return Some(model);
    }
    if key.starts_with("claude-") {
        let key = key.trim_end_matches("[1m]");
        let key = key
            .rsplit_once('-')
            .filter(|(_, s)| s.len() == 8 && s.bytes().all(|b| b.is_ascii_digit()))
            .map_or(key, |(prefix, _)| prefix);
        return LOOKUP.get(&key.replace('.', "-")).copied();
    }
    None
}

pub(super) fn display_name(raw: &str) -> Option<&'static str> {
    lookup(raw).map(|m| m.name.as_str())
}

pub fn quote(raw: &str, tier: &str, day: &str, t: &Tokens) -> (Option<&'static str>, Option<f64>) {
    let Some(model) = lookup(raw) else {
        return (None, None);
    };
    let name = Some(model.name.as_str());
    let timed = model
        .periods
        .iter()
        .find(|p| p.from.as_str() <= day && p.to.as_deref().is_none_or(|end| day < end));
    let plan = match tier {
        "" | "standard" | "default" | "normal" | "auto" => {
            timed.map_or(&model.standard, |p| &p.plan)
        }
        "fast" | "priority" if timed.is_none() && model.fast.is_some() => {
            model.fast.as_ref().unwrap()
        }
        _ => return (name, None),
    };
    let rate = plan
        .tiers
        .iter()
        .filter(|r| t.input > r.above)
        .max_by_key(|r| r.above)
        .unwrap_or(&plan.prices);
    let amount = || -> Option<f64> {
        let part = |n: u64, price: Option<f64>| {
            if n == 0 {
                Some(0.0)
            } else {
                price.map(|p| n as f64 * p)
            }
        };
        let fresh = t.input.checked_sub(t.cached)?.checked_sub(t.write)?;
        let cost = fresh as f64 * rate.input
            + t.output as f64 * rate.output
            + part(t.cached, rate.cached_input)?
            + part(t.write.checked_sub(t.hour)?, rate.cache_write)?
            + part(t.hour, rate.cache_write1h)?;
        Some(cost / 1_000_000.0)
    };
    (name, amount())
}
