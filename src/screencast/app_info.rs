//! An app's display name and icon for the picker, from its desktop entry.
//!
//! The portal and each window give an app id. Its desktop entry is
//! `<app_id>.desktop` under `applications/` in the XDG data directories
//! (also tried in lower case), or the entry whose `StartupWMClass` is the
//! app id, as docks match windows to apps. `Name=` and `Icon=` come from
//! its `[Desktop Entry]` group; the icon is found in the user's icon theme
//! (`icon_theme`). Everything here is best effort: anything missing or
//! unreadable leaves the picker's fallback (the app id, an initials tile).

use std::{
    collections::HashMap,
    fs,
    io::Read,
    path::{Path, PathBuf},
    sync::Arc,
};

use super::icon_theme::IconTheme;
use crate::source_picker::icon::AppIcon;

/// Largest desktop entry read.
const MAX_ENTRY: u64 = 64 * 1024;
/// Most entries one `StartupWMClass` scan reads.
const MAX_SCANNED: usize = 4096;
/// Longest name kept.
const MAX_NAME: usize = 256;

/// What the picker shows for one app.
#[derive(Clone, Default)]
pub(crate) struct AppInfo {
    pub(crate) name: Option<String>,
    pub(crate) icon: Option<Arc<AppIcon>>,
}

#[derive(Clone, Default)]
struct DesktopEntry {
    name: Option<String>,
    icon: Option<String>,
    wm_class: Option<String>,
}

/// Looks apps up for one picker, caching each answer.
pub(crate) struct AppDirectory {
    data_dirs: Vec<PathBuf>,
    theme: IconTheme,
    /// Icon size wanted, in pixels.
    size: u32,
    cache: HashMap<String, AppInfo>,
    by_wm_class: Option<HashMap<String, DesktopEntry>>,
}

impl AppDirectory {
    /// `size` is the largest the icons are drawn, in physical pixels.
    pub(crate) fn new(size: u32) -> Self {
        let data_dirs = data_dirs();
        Self {
            theme: IconTheme::new(&data_dirs),
            data_dirs,
            size,
            cache: HashMap::new(),
            by_wm_class: None,
        }
    }

    pub(crate) fn lookup(&mut self, app_id: &str) -> AppInfo {
        let app_id = app_id.trim();
        if app_id.is_empty() || app_id.len() > MAX_NAME || app_id.contains(['/', '\0']) {
            return AppInfo::default();
        }
        if let Some(found) = self.cache.get(app_id) {
            return found.clone();
        }
        let entry = self.desktop_entry(app_id).unwrap_or_default();
        let icon_name = entry.icon.as_deref().unwrap_or(app_id);
        let icon = self.theme.find(icon_name, self.size).map(Arc::new);
        let info = AppInfo {
            name: entry.name,
            icon,
        };
        self.cache.insert(app_id.to_string(), info.clone());
        info
    }

    /// The app's name from its desktop entry, without loading its icon.
    pub(crate) fn name_of(&mut self, app_id: &str) -> Option<String> {
        let app_id = app_id.trim();
        if app_id.is_empty() || app_id.len() > MAX_NAME || app_id.contains(['/', '\0']) {
            return None;
        }
        if let Some(found) = self.cache.get(app_id) {
            return found.name.clone();
        }
        self.desktop_entry(app_id)?.name
    }

    fn desktop_entry(&mut self, app_id: &str) -> Option<DesktopEntry> {
        let lower = app_id.to_lowercase();
        for id in [app_id, lower.as_str()] {
            for dir in &self.data_dirs {
                let path = dir.join("applications").join(format!("{id}.desktop"));
                if let Some(entry) = read_entry(&path) {
                    return Some(entry);
                }
            }
        }
        let dirs = &self.data_dirs;
        let index = self.by_wm_class.get_or_insert_with(|| wm_class_index(dirs));
        index.get(&lower).cloned()
    }
}

/// `$XDG_DATA_HOME` (or `~/.local/share`), then `$XDG_DATA_DIRS` (or
/// `/usr/local/share:/usr/share`), most specific first.
pub(super) fn data_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    match crate::session_env::get("XDG_DATA_HOME").filter(|dir| dir.starts_with('/')) {
        Some(dir) => dirs.push(PathBuf::from(dir)),
        None => {
            if let Some(home) = crate::session_env::get("HOME").filter(|home| home.starts_with('/'))
            {
                dirs.push(Path::new(&home).join(".local/share"));
            }
        }
    }
    let system = crate::session_env::get("XDG_DATA_DIRS")
        .filter(|dirs| !dirs.trim().is_empty())
        .unwrap_or_else(|| "/usr/local/share:/usr/share".to_string());
    dirs.extend(
        system
            .split(':')
            .filter(|dir| dir.starts_with('/'))
            .map(PathBuf::from),
    );
    dirs.dedup();
    dirs
}

/// Every entry under `applications/` by lower-case `StartupWMClass`, the
/// first data directory winning.
fn wm_class_index(dirs: &[PathBuf]) -> HashMap<String, DesktopEntry> {
    let mut index = HashMap::new();
    let mut read = 0;
    for dir in dirs {
        let Ok(files) = fs::read_dir(dir.join("applications")) else {
            continue;
        };
        for file in files.flatten() {
            if read >= MAX_SCANNED {
                return index;
            }
            let path = file.path();
            if path.extension().is_none_or(|ext| ext != "desktop") {
                continue;
            }
            read += 1;
            let Some(entry) = read_entry(&path) else {
                continue;
            };
            if let Some(class) = entry.wm_class.as_deref() {
                index.entry(class.to_lowercase()).or_insert(entry);
            }
        }
    }
    index
}

fn read_entry(path: &Path) -> Option<DesktopEntry> {
    let file = fs::File::open(path).ok()?;
    let mut text = String::new();
    file.take(MAX_ENTRY).read_to_string(&mut text).ok()?;
    Some(parse_entry(&text))
}

/// The unlocalized `Name`, `Icon` and `StartupWMClass` of the
/// `[Desktop Entry]` group.
fn parse_entry(text: &str) -> DesktopEntry {
    let mut entry = DesktopEntry::default();
    let mut in_main = false;
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_main = line == "[Desktop Entry]";
            continue;
        }
        if !in_main {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let value = value.trim();
        if value.is_empty() {
            continue;
        }
        let slot = match key.trim() {
            "Name" => &mut entry.name,
            "Icon" => &mut entry.icon,
            "StartupWMClass" => &mut entry.wm_class,
            _ => continue,
        };
        *slot = Some(crate::text::bounded_text(value, MAX_NAME));
    }
    entry
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_main_group_only() {
        let entry = parse_entry(
            "[Desktop Entry]\nName=OBS Studio\nName[de]=OBS\nIcon=com.obsproject.Studio\n\
             StartupWMClass=obs\n[Desktop Action New]\nName=New window\nIcon=other\n",
        );
        assert_eq!(entry.name.as_deref(), Some("OBS Studio"));
        assert_eq!(entry.icon.as_deref(), Some("com.obsproject.Studio"));
        assert_eq!(entry.wm_class.as_deref(), Some("obs"));
    }

    #[test]
    fn finds_entries_by_id_and_by_wm_class() {
        let root = std::env::temp_dir().join(format!("tidewm-app-info-{}", std::process::id()));
        let apps = root.join("applications");
        fs::create_dir_all(&apps).unwrap();
        fs::write(
            apps.join("Exact.App.desktop"),
            "[Desktop Entry]\nName=Exact\n",
        )
        .unwrap();
        fs::write(
            apps.join("vendor-browser.desktop"),
            "[Desktop Entry]\nName=Browser\nStartupWMClass=Browser\n",
        )
        .unwrap();
        let mut directory = AppDirectory {
            data_dirs: vec![root.clone()],
            theme: IconTheme::new(&[]),
            size: 44,
            cache: HashMap::new(),
            by_wm_class: None,
        };
        assert_eq!(directory.lookup("Exact.App").name.as_deref(), Some("Exact"));
        assert_eq!(directory.lookup("browser").name.as_deref(), Some("Browser"));
        assert!(directory.lookup("missing").name.is_none());
        assert!(directory.lookup("../escape").name.is_none());
        fs::remove_dir_all(root).unwrap();
    }
}
