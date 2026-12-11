//! Finds an application icon in the user's icon theme, freedesktop style.
//!
//! The theme is the one the desktop settings name (GTK's
//! `gtk-icon-theme-name`, else KDE's `[Icons] Theme`), followed by the
//! themes it inherits, then `hicolor`, then `/usr/share/pixmaps`. Each
//! theme's `index.theme` lists its directories and their sizes; of the
//! application directories holding the icon, the smallest at least as big
//! as wanted wins, else the biggest. Only PNG icons load: SVG would need a
//! renderer TideWM does not ship, so an app with only an SVG icon falls
//! back to its initials.

use std::{
    fs,
    io::Read,
    path::{Path, PathBuf},
};

use crate::source_picker::icon::{self, AppIcon};

/// How many inherited themes are followed.
const MAX_THEMES: usize = 8;
/// Largest `index.theme` or settings file read.
const MAX_INDEX: u64 = 512 * 1024;

pub(crate) struct IconTheme {
    /// `<data>/icons` bases, plus `~/.icons`.
    bases: Vec<PathBuf>,
    /// Theme names in search order, `hicolor` last.
    themes: Vec<String>,
    /// Each theme's directories in every base that has it, read once.
    indexes: Vec<Vec<(PathBuf, Index)>>,
}

impl IconTheme {
    pub(crate) fn new(data_dirs: &[PathBuf]) -> Self {
        let mut bases = Vec::new();
        if let Some(home) = crate::session_env::get("HOME").filter(|home| home.starts_with('/')) {
            bases.push(Path::new(&home).join(".icons"));
        }
        bases.extend(data_dirs.iter().map(|dir| dir.join("icons")));
        let mut theme = Self {
            bases,
            themes: Vec::new(),
            indexes: Vec::new(),
        };
        let mut pending = vec![configured_theme().unwrap_or_else(|| "hicolor".to_string())];
        while let Some(name) = pending.pop() {
            if theme.themes.len() >= MAX_THEMES || theme.themes.contains(&name) || !valid(&name) {
                continue;
            }
            let inherits = theme
                .index(&name)
                .map(|index| index.inherits)
                .unwrap_or_default();
            theme.themes.push(name);
            pending.extend(inherits.into_iter().rev());
        }
        if !theme.themes.iter().any(|name| name == "hicolor") {
            theme.themes.push("hicolor".to_string());
        }
        theme.indexes = theme
            .themes
            .iter()
            .map(|name| {
                theme
                    .bases
                    .iter()
                    .filter_map(|base| {
                        let root = base.join(name);
                        read_index(&root.join("index.theme")).map(|index| (root, index))
                    })
                    .collect()
            })
            .collect();
        theme
    }

    /// The icon `name` (or an absolute PNG path) for drawing at `size`
    /// pixels.
    pub(crate) fn find(&self, name: &str, size: u32) -> Option<AppIcon> {
        let name = name.trim();
        if name.starts_with('/') {
            return Path::new(name)
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("png"))
                .then(|| load(Path::new(name)))
                .flatten();
        }
        let name = name.strip_suffix(".png").unwrap_or(name);
        if !valid(name) {
            return None;
        }
        let file = format!("{name}.png");
        for theme in &self.indexes {
            let mut best: Option<(u32, PathBuf)> = None;
            for (root, index) in theme {
                for dir in &index.dirs {
                    let path = root.join(&dir.path).join(&file);
                    if !path.is_file() {
                        continue;
                    }
                    let better = best.as_ref().is_none_or(|(held, _)| {
                        let (now, was) = (dir.size >= size, *held >= size);
                        match (now, was) {
                            (true, false) => true,
                            (true, true) => dir.size < *held,
                            (false, false) => dir.size > *held,
                            (false, true) => false,
                        }
                    });
                    if better {
                        best = Some((dir.size, path));
                    }
                }
            }
            if let Some(icon) = best.and_then(|(_, path)| load(&path)) {
                return Some(icon);
            }
        }
        load(&Path::new("/usr/share/pixmaps").join(&file))
    }

    fn index(&self, theme: &str) -> Option<Index> {
        self.bases
            .iter()
            .find_map(|base| read_index(&base.join(theme).join("index.theme")))
    }
}

struct Dir {
    path: String,
    /// Pixels: the nominal size times the scale.
    size: u32,
}

#[derive(Default)]
struct Index {
    inherits: Vec<String>,
    dirs: Vec<Dir>,
}

/// A theme or icon name: a plain file name, nothing that walks the tree.
fn valid(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 255
        && !name.contains(['/', '\\', '\0'])
        && name != "."
        && name != ".."
}

fn read_text(path: &Path) -> Option<String> {
    let file = fs::File::open(path).ok()?;
    let mut text = String::new();
    file.take(MAX_INDEX).read_to_string(&mut text).ok()?;
    Some(text)
}

fn read_index(path: &Path) -> Option<Index> {
    read_text(path).map(|text| parse_index(&text))
}

/// `Inherits` and the application directories of an `index.theme`.
fn parse_index(text: &str) -> Index {
    let mut index = Index::default();
    let mut listed = Vec::new();
    let mut sections: Vec<(String, Vec<(String, String)>)> = Vec::new();
    for line in text.lines().map(str::trim) {
        if let Some(name) = line
            .strip_prefix('[')
            .and_then(|line| line.strip_suffix(']'))
        {
            sections.push((name.to_string(), Vec::new()));
        } else if let (Some((key, value)), Some(section)) =
            (line.split_once('='), sections.last_mut())
        {
            section
                .1
                .push((key.trim().to_string(), value.trim().to_string()));
        }
    }
    let split = |value: &str| -> Vec<String> {
        value
            .split(',')
            .map(str::trim)
            .filter(|item| !item.is_empty())
            .map(String::from)
            .collect()
    };
    for (name, keys) in &sections {
        if name != "Icon Theme" {
            continue;
        }
        for (key, value) in keys {
            match key.as_str() {
                "Inherits" => index.inherits = split(value),
                "Directories" | "ScaledDirectories" => listed.extend(split(value)),
                _ => {}
            }
        }
    }
    for (name, keys) in &sections {
        if !listed.contains(name) || name.split('/').any(|part| !valid(part)) {
            continue;
        }
        let get = |wanted: &str| {
            keys.iter()
                .find(|(key, _)| key == wanted)
                .map(|(_, value)| value.as_str())
        };
        let context = get("Context").unwrap_or("Applications");
        if !matches!(context, "Applications" | "Apps") {
            continue;
        }
        let size: u32 = get("Size").and_then(|size| size.parse().ok()).unwrap_or(0);
        let scale: u32 = get("Scale")
            .and_then(|scale| scale.parse().ok())
            .unwrap_or(1);
        // Scalable directories hold SVGs; a PNG there counts as big.
        let size = if get("Type") == Some("Scalable") {
            get("MaxSize")
                .and_then(|max| max.parse().ok())
                .unwrap_or(256)
        } else {
            size.saturating_mul(scale.max(1))
        };
        index.dirs.push(Dir {
            path: name.clone(),
            size,
        });
    }
    index
}

/// The icon theme the desktop settings name.
fn configured_theme() -> Option<String> {
    let config = crate::session_env::get("XDG_CONFIG_HOME")
        .filter(|dir| dir.starts_with('/'))
        .map(PathBuf::from)
        .or_else(|| {
            crate::session_env::get("HOME")
                .filter(|home| home.starts_with('/'))
                .map(|home| Path::new(&home).join(".config"))
        })?;
    let lookups = [
        ("gtk-4.0/settings.ini", "gtk-icon-theme-name"),
        ("gtk-3.0/settings.ini", "gtk-icon-theme-name"),
        ("kdeglobals", "Theme"),
    ];
    lookups.iter().find_map(|(file, key)| {
        let text = read_text(&config.join(file))?;
        let mut in_icons = !file.ends_with("kdeglobals");
        text.lines().map(str::trim).find_map(|line| {
            if line.starts_with('[') {
                in_icons = !file.ends_with("kdeglobals") || line == "[Icons]";
                return None;
            }
            let (k, value) = line.split_once('=')?;
            let value = value.trim().trim_matches('"');
            (in_icons && k.trim() == *key && valid(value)).then(|| value.to_string())
        })
    })
}

fn load(path: &Path) -> Option<AppIcon> {
    let file = fs::File::open(path).ok()?;
    if file.metadata().ok()?.len() > icon::MAX_FILE {
        return None;
    }
    let mut bytes = Vec::new();
    file.take(icon::MAX_FILE).read_to_end(&mut bytes).ok()?;
    AppIcon::from_png(&bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn index_lists_application_directories_with_their_pixel_sizes() {
        let index = parse_index(
            "[Icon Theme]\nName=Test\nInherits=breeze,hicolor\nDirectories=48x48/apps,48x48@2/apps,scalable/apps,16x16/actions,../bad\n\
             [48x48/apps]\nSize=48\nContext=Applications\nType=Fixed\n\
             [48x48@2/apps]\nSize=48\nScale=2\nContext=Applications\n\
             [scalable/apps]\nSize=128\nType=Scalable\nMaxSize=512\nContext=Applications\n\
             [16x16/actions]\nSize=16\nContext=Actions\n[../bad]\nSize=1\n",
        );
        assert_eq!(index.inherits, ["breeze", "hicolor"]);
        let dirs: Vec<(&str, u32)> = index
            .dirs
            .iter()
            .map(|dir| (dir.path.as_str(), dir.size))
            .collect();
        assert_eq!(
            dirs,
            [
                ("48x48/apps", 48),
                ("48x48@2/apps", 96),
                ("scalable/apps", 512)
            ]
        );
    }

    #[test]
    fn names_that_walk_the_tree_are_refused() {
        for name in ["", ".", "..", "a/b", "a\\b", "a\0b"] {
            assert!(!valid(name), "{name:?}");
        }
        assert!(valid("org.gnome.Nautilus"));
    }
}
