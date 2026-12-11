use super::*;

/// Largest `cursor { size }` accepted. XCursor themes ship a handful of
/// pixel sizes well below this; anything larger is a typo, not a request.
const MAX_CURSOR_SIZE: u32 = 512;

/// Longest `cursor { theme }` accepted, matching a file name component.
const MAX_THEME_LEN: usize = 255;

/// `cursor { theme = "...", size = N }`: the pointer theme and size, as a
/// shorthand for `XCURSOR_THEME` and `XCURSOR_SIZE` in `env { }`. Unset
/// fields fall back to `env { }`, then the process environment, then
/// TideWM's first-run default (`session_defaults`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct CursorConfig {
    pub theme: Option<String>,
    pub size: Option<u32>,
}

impl CursorConfig {
    /// The `env { }` entries this block stands for. They replace an
    /// explicit `XCURSOR_*` entry in `env { }`, so TideWM itself and
    /// every spawned client see the same theme and size, and the reload
    /// path that watches `XCURSOR_*` needs no second code path.
    pub(super) fn env_entries(&self) -> Vec<(&'static str, String)> {
        let mut entries = Vec::new();
        if let Some(theme) = &self.theme {
            entries.push(("XCURSOR_THEME", theme.clone()));
        }
        if let Some(size) = self.size {
            entries.push(("XCURSOR_SIZE", size.to_string()));
        }
        entries
    }
}

fn parse_theme(value: &str) -> Option<String> {
    let theme = value.trim();
    let valid =
        !theme.is_empty() && theme.len() <= MAX_THEME_LEN && !theme.contains(['/', '\0', '=']);
    valid.then(|| theme.to_string())
}

fn parse_size(value: &str) -> Option<u32> {
    value
        .trim()
        .parse::<u32>()
        .ok()
        .filter(|size| (1..=MAX_CURSOR_SIZE).contains(size))
}

pub(super) fn apply_cursor_block(cursor: &mut CursorConfig, body: &[waves::Entry]) {
    for (entry, _source) in warnings::located(body) {
        let waves::Entry::Assign(key, value) = entry else {
            warnings::unexpected_entry(entry, "cursor", &[]);
            continue;
        };
        warnings::match_names!(key.as_str(), "key", "cursor", {
            "theme" => match parse_theme(value) {
                Some(theme) => cursor.theme = Some(theme),
                None => tracing::warn!(
                    key,
                    value,
                    "Expected a cursor theme name (no slashes), ignoring"
                ),
            },
            "size" => match parse_size(value) {
                Some(size) => cursor.size = Some(size),
                None => tracing::warn!(
                    key,
                    value,
                    "Expected a cursor size from 1 to {MAX_CURSOR_SIZE}, ignoring"
                ),
            },
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn theme_rejects_empty_paths_and_nul() {
        assert_eq!(parse_theme(" Adwaita "), Some("Adwaita".to_string()));
        assert_eq!(parse_theme(""), None);
        assert_eq!(parse_theme("../etc"), None);
        assert_eq!(parse_theme("a\0b"), None);
        assert_eq!(parse_theme(&"x".repeat(MAX_THEME_LEN + 1)), None);
    }

    #[test]
    fn size_is_bounded() {
        assert_eq!(parse_size("32"), Some(32));
        assert_eq!(parse_size("0"), None);
        assert_eq!(parse_size("-4"), None);
        assert_eq!(parse_size("513"), None);
        assert_eq!(parse_size("big"), None);
    }

    #[test]
    fn unset_block_contributes_no_env() {
        assert!(CursorConfig::default().env_entries().is_empty());
        let both = CursorConfig {
            theme: Some("Bibata".into()),
            size: Some(28),
        };
        assert_eq!(
            both.env_entries(),
            vec![
                ("XCURSOR_THEME", "Bibata".to_string()),
                ("XCURSOR_SIZE", "28".to_string())
            ]
        );
    }
}
