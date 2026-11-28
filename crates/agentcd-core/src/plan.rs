//! Display names for the plan identifiers the agents write.

use crate::model::SourceId;

/// Codex `plan_type` → display name; an unknown value is title-cased (`pro_max` → `Pro Max`).
pub fn codex_plan_name(raw: &str) -> Option<String> {
    let raw = raw.trim();
    let known = match raw.to_ascii_lowercase().as_str() {
        "" => return None,
        "free" => "Free",
        "go" => "Go",
        "plus" => "Plus",
        "pro" => "Pro",
        // The $100 Pro tier with five times Plus's Codex usage (April 2026).
        "prolite" => "Pro 5x",
        "promax" => "Pro Max",
        "team" => "Team",
        "business" => "Business",
        "enterprise" => "Enterprise",
        "edu" => "Edu",
        _ => return title_case(raw),
    };
    Some(known.to_owned())
}

/// Claude `organizationType[/organizationRateLimitTier]` → display name; unknown values have none.
/// Anthropic renamed Max 20x to Ultra (October 2026): its accounts still say `claude_max` with
/// the `default_claude_max_20x` tier.
pub fn claude_plan_name(raw: &str) -> Option<String> {
    let (kind, tier) = raw.trim().split_once('/').unwrap_or((raw.trim(), ""));
    let name = match kind {
        "claude_max" if tier.ends_with("max_20x") => "Ultra",
        "claude_max" => "Max",
        "claude_ultra" => "Ultra",
        "claude_pro" => "Pro",
        "claude_team" => "Team",
        "claude_enterprise" => "Enterprise",
        _ => return None,
    };
    Some(name.to_owned())
}

/// Antigravity's `userTier.name` ("Google AI Pro") is already a display name: kept when it is a
/// short single line.
pub fn antigravity_plan_name(raw: &str) -> Option<String> {
    let name = raw.trim();
    (!name.is_empty() && name.chars().count() <= 40 && !name.chars().any(char::is_control))
        .then(|| name.to_owned())
}

/// The display name of a snapshot's raw plan for its source.
pub fn display_plan(source: SourceId, raw: &str) -> Option<String> {
    match source {
        SourceId::Codex => codex_plan_name(raw),
        SourceId::Claude => claude_plan_name(raw),
        SourceId::Antigravity => antigravity_plan_name(raw),
    }
}

fn title_case(raw: &str) -> Option<String> {
    let words: Vec<String> = raw
        .split(|c: char| c == '_' || c == '-' || c.is_whitespace())
        .filter(|w| !w.is_empty())
        .filter(|w| w.chars().all(|c| c.is_ascii_alphanumeric()))
        .map(|w| {
            let lower = w.to_ascii_lowercase();
            let mut chars = lower.chars();
            match chars.next() {
                Some(first) => first.to_ascii_uppercase().to_string() + chars.as_str(),
                None => String::new(),
            }
        })
        .collect();
    if words.is_empty() || words.iter().map(String::len).sum::<usize>() > 40 {
        return None;
    }
    Some(words.join(" "))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codex_names() {
        assert_eq!(codex_plan_name("prolite").as_deref(), Some("Pro 5x"));
        assert_eq!(codex_plan_name("pro").as_deref(), Some("Pro"));
        assert_eq!(codex_plan_name("promax").as_deref(), Some("Pro Max"));
        assert_eq!(codex_plan_name("PLUS").as_deref(), Some("Plus"));
        assert_eq!(codex_plan_name("edu").as_deref(), Some("Edu"));
        assert_eq!(codex_plan_name("ultra_team").as_deref(), Some("Ultra Team"));
        assert_eq!(codex_plan_name("").as_deref(), None);
        assert_eq!(codex_plan_name("<script>").as_deref(), None);
    }

    #[test]
    fn claude_names() {
        assert_eq!(claude_plan_name("claude_max").as_deref(), Some("Max"));
        assert_eq!(
            claude_plan_name("claude_max/default_claude_max_20x").as_deref(),
            Some("Ultra")
        );
        assert_eq!(
            claude_plan_name("claude_max/default_claude_max_5x").as_deref(),
            Some("Max")
        );
        assert_eq!(claude_plan_name("claude_ultra").as_deref(), Some("Ultra"));
        assert_eq!(
            claude_plan_name("claude_pro/default_claude_ai").as_deref(),
            Some("Pro")
        );
        assert_eq!(claude_plan_name("claude_pro").as_deref(), Some("Pro"));
        assert_eq!(claude_plan_name("claude_team").as_deref(), Some("Team"));
        assert_eq!(
            claude_plan_name("claude_enterprise").as_deref(),
            Some("Enterprise")
        );
        assert_eq!(claude_plan_name("claude_free").as_deref(), None);
        assert_eq!(
            display_plan(SourceId::Antigravity, "Google AI Pro").as_deref(),
            Some("Google AI Pro")
        );
        assert_eq!(display_plan(SourceId::Antigravity, " "), None);
    }
}
