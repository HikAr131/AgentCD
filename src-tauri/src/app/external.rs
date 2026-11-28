//! Links the UI may open, by id. Any other id is refused; the UI never passes a URL.

pub const LINKS: &[(&str, &str)] = &[
    (
        "douyin",
        "https://www.douyin.com/user/MS4wLjABAAAAE1GMl_LBdFUJywgN__Kv1vB9PcgKgwjZ0VbyBSFidfI",
    ),
    ("bilibili", "https://space.bilibili.com/3690980263856410"),
    (
        "xiaohongshu",
        "https://www.xiaohongshu.com/user/profile/67f9175a000000000a03e7b9",
    ),
    ("issues", "https://github.com/HikAr131/AgentCD/issues"),
    ("repo", "https://github.com/HikAr131/AgentCD"),
    (
        "releases",
        "https://github.com/HikAr131/AgentCD/releases/latest",
    ),
    ("agent-speed", "https://github.com/zoefix/agent-speed"),
];

pub fn url(id: &str) -> Option<&'static str> {
    LINKS
        .iter()
        .find(|(key, _)| *key == id)
        .map(|(_, url)| *url)
}

pub fn open(id: &str) -> Result<(), &'static str> {
    let url = url(id).ok_or("unknownLink")?;
    open::that_detached(url).map_err(|_| "openFailed")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_known_ids_resolve_and_all_are_https() {
        assert_eq!(
            url("issues"),
            Some("https://github.com/HikAr131/AgentCD/issues")
        );
        assert_eq!(url("https://example.com"), None);
        assert_eq!(url(""), None);
        assert!(LINKS.iter().all(|(_, url)| url.starts_with("https://")));
    }
}
