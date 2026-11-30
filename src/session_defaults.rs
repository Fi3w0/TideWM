//! Environment values TideWM offers its children when nothing else sets
//! them: neither the login environment nor `env { }`. They never touch the
//! process environment; [`crate::session_env`] layers them under everything
//! else for each spawned child and for TideWM's own cursor.
//!
//! Cursor theme and size come from the desktop settings files people
//! already have, the way KWin reads `kcminputrc` (`src/cursor.cpp`,
//! `Cursor::loadThemeSettings` and `loadThemeFromKConfig`) and Hyprland follows the GTK theme
//! (`cursor:sync_gsettings_theme`). The size is always exported, the theme
//! only when one was found, as sway's `seat_configure_xcursor`
//! (`sway/input/seat.c`) does.

use std::path::{Path, PathBuf};

/// Cursor size when no settings file names one: what niri, sway and GNOME
/// use.
pub const DEFAULT_CURSOR_SIZE: u32 = 24;

/// Toolkit fallbacks, offered only when unset. Java AWT draws blank
/// windows on non-reparenting window managers without the first (labwc
/// `docs/environment`, mango `src/main.c` `setup()`, Plasma
/// `startplasma.cpp` `setupWorkarounds()` set it);
/// the second lets Qt apps use Wayland and fall back to X11 (driftwm
/// `src/config/mod.rs` `TOOLKIT_DEFAULTS`, Hyprland's wiki). `GDK_BACKEND`,
/// `MOZ_ENABLE_WAYLAND` and `ELECTRON_OZONE_PLATFORM_HINT` are left alone:
/// a global `GDK_BACKEND` breaks the screencast portal (niri's wiki,
/// Important Software), and current Firefox and Electron pick Wayland on
/// their own.
pub const TOOLKIT_FALLBACKS: &[(&str, &str)] = &[
    ("_JAVA_AWT_WM_NONREPARENTING", "1"),
    ("QT_QPA_PLATFORM", "wayland;xcb"),
];

/// Upper bound for a size read from a settings file; xcursor themes top
/// out far below this.
const MAX_CURSOR_SIZE: u32 = 512;

/// Theme names are directory names under the icon paths.
const MAX_THEME_NAME_BYTES: usize = 255;

/// Cursor settings read from one file. Either field may be missing.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct CursorSettings {
    pub theme: Option<String>,
    pub size: Option<u32>,
}

impl CursorSettings {
    /// Fills each missing field from `other`.
    fn or(self, other: CursorSettings) -> CursorSettings {
        CursorSettings {
            theme: self.theme.or(other.theme),
            size: self.size.or(other.size),
        }
    }
}

/// `key=value` lines of one `[section]` of an INI-style file. Keys lose a
/// KDE `[$e]`-style suffix; values lose surrounding quotes.
fn ini_section<'a>(text: &'a str, section: &'a str) -> impl Iterator<Item = (&'a str, &'a str)> {
    let mut inside = false;
    text.lines().filter_map(move |line| {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
            return None;
        }
        if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            inside = name.trim() == section;
            return None;
        }
        if !inside {
            return None;
        }
        let (key, value) = line.split_once('=')?;
        let key = key.trim();
        let key = key.split_once('[').map_or(key, |(base, _)| base).trim_end();
        let value = value.trim();
        let value = value
            .strip_prefix('"')
            .and_then(|v| v.strip_suffix('"'))
            .unwrap_or(value);
        Some((key, value))
    })
}

fn valid_theme(value: &str) -> Option<String> {
    let ok = !value.is_empty()
        && value.len() <= MAX_THEME_NAME_BYTES
        && !value.contains('/')
        && !value.chars().any(char::is_control);
    ok.then(|| value.to_string())
}

fn valid_size(value: &str) -> Option<u32> {
    value
        .parse::<u32>()
        .ok()
        .filter(|size| (1..=MAX_CURSOR_SIZE).contains(size))
}

fn parse_section(text: &str, section: &str, theme_key: &str, size_key: &str) -> CursorSettings {
    let mut settings = CursorSettings::default();
    for (key, value) in ini_section(text, section) {
        if key == theme_key {
            settings.theme = valid_theme(value);
        } else if key == size_key {
            settings.size = valid_size(value);
        }
    }
    settings
}

/// `gtk-3.0/settings.ini`: `[Settings] gtk-cursor-theme-name`,
/// `gtk-cursor-theme-size` (0 there means "default", so it is ignored).
pub fn parse_gtk_settings(text: &str) -> CursorSettings {
    parse_section(
        text,
        "Settings",
        "gtk-cursor-theme-name",
        "gtk-cursor-theme-size",
    )
}

/// KDE `kcminputrc`: `[Mouse] cursorTheme`, `cursorSize`.
pub fn parse_kcminputrc(text: &str) -> CursorSettings {
    parse_section(text, "Mouse", "cursorTheme", "cursorSize")
}

/// `$XDG_CONFIG_HOME`, or `~/.config`.
fn config_home() -> Option<PathBuf> {
    std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .or_else(|| {
            std::env::var_os("HOME")
                .map(PathBuf::from)
                .filter(|path| path.is_absolute())
                .map(|home| home.join(".config"))
        })
}

/// GTK first, then KDE, field by field.
pub fn discover_cursor(config_home: &Path) -> CursorSettings {
    let read = |name: &str| std::fs::read_to_string(config_home.join(name)).unwrap_or_default();
    parse_gtk_settings(&read("gtk-3.0/settings.ini")).or(parse_kcminputrc(&read("kcminputrc")))
}

/// The defaults offered to children: `XCURSOR_SIZE` always, and
/// `XCURSOR_THEME` when a settings file names one.
pub fn cursor_defaults(found: CursorSettings) -> Vec<(String, String)> {
    let mut out = vec![(
        "XCURSOR_SIZE".to_string(),
        found.size.unwrap_or(DEFAULT_CURSOR_SIZE).to_string(),
    )];
    if let Some(theme) = found.theme {
        out.push(("XCURSOR_THEME".to_string(), theme));
    }
    out
}

/// Everything TideWM offers by default, read once at startup.
pub fn startup_defaults() -> Vec<(String, String)> {
    let found = config_home()
        .map(|home| discover_cursor(&home))
        .unwrap_or_default();
    let mut out = cursor_defaults(found);
    out.extend(
        TOOLKIT_FALLBACKS
            .iter()
            .map(|(key, value)| (key.to_string(), value.to_string())),
    );
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gtk_settings_name_theme_and_size() {
        let text = "# comment\n[Settings]\ngtk-theme-name=Adwaita\n\
                    gtk-cursor-theme-name = breeze_cursors\ngtk-cursor-theme-size=32\n";
        assert_eq!(
            parse_gtk_settings(text),
            CursorSettings {
                theme: Some("breeze_cursors".into()),
                size: Some(32),
            }
        );
        // 0 is GTK's "use the default"; other sections do not count.
        let text = "[Other]\ngtk-cursor-theme-name=Wrong\n[Settings]\n\
                    gtk-cursor-theme-name=\"Bibata-Modern-Ice\"\ngtk-cursor-theme-size=0\n";
        assert_eq!(
            parse_gtk_settings(text),
            CursorSettings {
                theme: Some("Bibata-Modern-Ice".into()),
                size: None,
            }
        );
    }

    #[test]
    fn kcminputrc_names_theme_and_size() {
        let text =
            "[Keyboard]\nNumLock=2\n\n[Mouse]\ncursorSize=48\ncursorTheme[$e]=Breeze_Light\n";
        assert_eq!(
            parse_kcminputrc(text),
            CursorSettings {
                theme: Some("Breeze_Light".into()),
                size: Some(48),
            }
        );
    }

    #[test]
    fn toolkit_fallbacks_stay_narrow() {
        let defaults = startup_defaults();
        for (key, value) in TOOLKIT_FALLBACKS {
            assert!(defaults.contains(&(key.to_string(), value.to_string())));
        }
        for key in [
            "GDK_BACKEND",
            "MOZ_ENABLE_WAYLAND",
            "ELECTRON_OZONE_PLATFORM_HINT",
        ] {
            assert!(defaults.iter().all(|(k, _)| k != key), "{key}");
        }
    }

    #[test]
    fn bad_values_are_ignored() {
        let text = "[Mouse]\ncursorTheme=../../etc\ncursorSize=99999\n";
        assert_eq!(parse_kcminputrc(text), CursorSettings::default());
        assert_eq!(parse_gtk_settings(""), CursorSettings::default());
    }

    #[test]
    fn gtk_wins_then_kde_then_the_default() {
        let dir = std::env::temp_dir().join(format!(
            "tidewm-cursor-discovery-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("gtk-3.0")).unwrap();

        // Nothing at all: size 24, no theme exported.
        assert_eq!(
            cursor_defaults(discover_cursor(&dir)),
            vec![("XCURSOR_SIZE".to_string(), "24".to_string())]
        );

        // KDE alone.
        std::fs::write(
            dir.join("kcminputrc"),
            "[Mouse]\ncursorTheme=breeze_cursors\ncursorSize=30\n",
        )
        .unwrap();
        assert_eq!(
            discover_cursor(&dir),
            CursorSettings {
                theme: Some("breeze_cursors".into()),
                size: Some(30),
            }
        );

        // GTK names a theme but no size: theme from GTK, size from KDE.
        std::fs::write(
            dir.join("gtk-3.0/settings.ini"),
            "[Settings]\ngtk-cursor-theme-name=Adwaita\n",
        )
        .unwrap();
        assert_eq!(
            cursor_defaults(discover_cursor(&dir)),
            vec![
                ("XCURSOR_SIZE".to_string(), "30".to_string()),
                ("XCURSOR_THEME".to_string(), "Adwaita".to_string()),
            ]
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
