//! The `env { }` block, kept live across config reloads.
//!
//! The process environment is written once at startup, before any helper
//! thread exists. After that, `set_var` would race other threads' `getenv`,
//! so later changes are tracked here and applied to each spawned child
//! instead. TideWM's own readers (the cursor theme) go through [`get`].
//! Values TideWM learns only after threads exist (`DISPLAY` from
//! xwayland-satellite, `TIDEWM_SOCKET` from IPC) live here too, through
//! [`set_runtime`] and [`clear_runtime`]. Below everything sit TideWM's own
//! defaults ([`crate::session_defaults`]): a child gets one only when
//! neither the process environment nor the config has that key.

use std::{
    collections::{HashMap, HashSet},
    ffi::{OsStr, OsString},
    process::Command,
    sync::{Mutex, MutexGuard},
};

static CHILD_ENV: Mutex<Option<ChildEnv>> = Mutex::new(None);

fn lock() -> MutexGuard<'static, Option<ChildEnv>> {
    CHILD_ENV
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// What a reload changed, for exporting to the session manager.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct EnvChange {
    pub set: Vec<(String, String)>,
    pub unset: Vec<String>,
}

impl EnvChange {
    pub fn is_empty(&self) -> bool {
        self.set.is_empty() && self.unset.is_empty()
    }

    pub fn touches(&self, key: &str) -> bool {
        self.set.iter().any(|(k, _)| k == key) || self.unset.iter().any(|k| k == key)
    }
}

#[derive(Debug, Default)]
struct ChildEnv {
    /// Each key's value before `env { }` first touched it (`None` = unset),
    /// restored when the key is removed from the config again.
    baseline: HashMap<String, Option<String>>,
    /// Values from the current config.
    set: HashMap<String, String>,
    /// Pre-config values restored after a key left the config. Kept apart
    /// from `set` because the process environment may still hold the
    /// startup config value.
    restored: HashMap<String, String>,
    /// Keys children must not inherit from the process environment.
    unset: HashSet<String>,
    /// Values TideWM itself owns and changes after threads exist
    /// (`DISPLAY`, `TIDEWM_SOCKET`). `None` means removed for children.
    runtime: HashMap<String, Option<OsString>>,
    /// TideWM's fallbacks, used only where nothing above sets the key. An
    /// empty `env { }` value for one of these keys removes it instead.
    defaults: HashMap<String, String>,
}

impl ChildEnv {
    fn update(
        &mut self,
        config: &HashMap<String, String>,
        process: impl Fn(&str) -> Option<String>,
    ) -> EnvChange {
        let mut change = EnvChange::default();
        for (key, value) in config {
            self.baseline
                .entry(key.clone())
                .or_insert_with(|| process(key));
            let previous = self.visible(key, &process);
            if self.removes_default(key, value) {
                if previous.is_some() {
                    change.unset.push(key.clone());
                }
            } else if previous.as_deref() != Some(value.as_str()) {
                change.set.push((key.clone(), value.clone()));
            }
            self.unset.remove(key);
            self.restored.remove(key);
            self.set.insert(key.clone(), value.clone());
        }

        let removed: Vec<String> = self
            .set
            .keys()
            .filter(|key| !config.contains_key(*key))
            .cloned()
            .collect();
        for key in removed {
            let previous = self.visible(&key, &process);
            self.set.remove(&key);
            match self.baseline.get(&key).cloned().flatten() {
                Some(original) => {
                    if previous.as_deref() != Some(original.as_str()) {
                        change.set.push((key.clone(), original.clone()));
                    }
                    self.restored.insert(key, original);
                }
                None => {
                    // Back to TideWM's own default, if it has one.
                    match self.defaults.get(&key) {
                        Some(default) => {
                            if previous.as_deref() != Some(default.as_str()) {
                                change.set.push((key.clone(), default.clone()));
                            }
                        }
                        None => {
                            if previous.is_some() {
                                change.unset.push(key.clone());
                            }
                        }
                    }
                    self.unset.insert(key);
                }
            }
        }

        change.set.sort();
        change.unset.sort();
        change
    }

    fn effective(&self, key: &str, process: impl Fn(&str) -> Option<String>) -> Option<String> {
        if let Some(value) = self.set.get(key).or_else(|| self.restored.get(key)) {
            return Some(value.clone());
        }
        if self.unset.contains(key) {
            return None;
        }
        process(key)
    }

    /// [`Self::effective`] with TideWM's default underneath.
    fn visible(&self, key: &str, process: impl Fn(&str) -> Option<String>) -> Option<String> {
        if let Some(value) = self.set.get(key) {
            return (!self.removes_default(key, value)).then(|| value.clone());
        }
        self.effective(key, process)
            .or_else(|| self.defaults.get(key).cloned())
    }

    /// An empty config value for a key TideWM has a default for means
    /// "leave it unset" (`env { QT_QPA_PLATFORM = "" }`).
    fn removes_default(&self, key: &str, value: &str) -> bool {
        value.is_empty() && self.defaults.contains_key(key)
    }
}

impl ChildEnv {
    /// What a child spawned now sees for `key`. The current config wins,
    /// then TideWM's runtime values, then what the config left behind, then
    /// the process environment. Same order as niri's `spawn_sync`
    /// (src/utils/spawning.rs): `CHILD_DISPLAY` first, the user's
    /// `environment {}` applied over it.
    fn lookup(&self, key: &str, process: impl Fn(&str) -> Option<String>) -> Option<String> {
        if let Some(value) = self.set.get(key) {
            return (!self.removes_default(key, value)).then(|| value.clone());
        }
        match self.runtime.get(key) {
            Some(value) => value.clone().and_then(|value| value.into_string().ok()),
            None => self.visible(key, process),
        }
    }
}

fn process_var(key: &str) -> Option<String> {
    std::env::var(key).ok()
}

fn valid_entries(env: &HashMap<String, String>) -> HashMap<String, String> {
    env.iter()
        .filter(
            |(key, value)| match crate::config::validate_env_entry(key, value) {
                Ok(()) => true,
                Err(reason) => {
                    // Config lowering already filters these with a user-facing
                    // warning; this guards programmatically built configs.
                    tracing::error!(key = ?key, reason, "Skipping invalid environment entry");
                    false
                }
            },
        )
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect()
}

/// Startup: records the pre-config values, then writes `env` into this
/// process so the backend (cursor theme, GL drivers) and every child see
/// it. `defaults` are TideWM's fallbacks ([`crate::session_defaults`]);
/// they stay out of the process environment and reach children through
/// [`apply_to`]. Must run before TideWM starts any thread.
pub fn apply_startup(env: &HashMap<String, String>, defaults: Vec<(String, String)>) {
    let env = valid_entries(env);
    let mut state = ChildEnv {
        defaults: defaults.into_iter().collect(),
        ..ChildEnv::default()
    };
    state.update(&env, process_var);
    for (key, value) in &env {
        if state.removes_default(key, value) {
            std::env::remove_var(key);
        } else {
            std::env::set_var(key, value);
        }
    }
    let mut current = lock();
    if let Some(previous) = current.take() {
        state.runtime = previous.runtime;
    }
    *current = Some(state);
}

/// Reload: makes `env` the environment for children spawned from now on and
/// returns what changed. Never touches the process environment.
pub fn update(env: &HashMap<String, String>) -> EnvChange {
    let env = valid_entries(env);
    lock()
        .get_or_insert_with(ChildEnv::default)
        .update(&env, process_var)
}

/// A variable's current value as configured, falling back to the process
/// environment.
pub fn get(key: &str) -> Option<String> {
    match lock().as_ref() {
        Some(state) => state.lookup(key, process_var),
        None => process_var(key),
    }
}

/// Sets a value TideWM owns at runtime (`DISPLAY`, `TIDEWM_SOCKET`) for
/// every child spawned from now on.
pub fn set_runtime(key: &str, value: impl AsRef<OsStr>) {
    lock()
        .get_or_insert_with(ChildEnv::default)
        .runtime
        .insert(key.to_string(), Some(value.as_ref().to_os_string()));
}

/// Removes a runtime value: children spawned from now on do not inherit
/// `key` at all, not even from the process environment.
pub fn clear_runtime(key: &str) {
    lock()
        .get_or_insert_with(ChildEnv::default)
        .runtime
        .insert(key.to_string(), None);
}

/// Applies reload-time changes and runtime values to a child before it is
/// spawned, in [`ChildEnv::lookup`] order (later writes win).
pub fn apply_to(command: &mut Command) {
    if let Some(state) = lock().as_ref() {
        for (key, value) in &state.defaults {
            if state.unset.contains(key) || process_var(key).is_none() {
                command.env(key, value);
            }
        }
        command.envs(&state.restored);
        for key in &state.unset {
            if !state.defaults.contains_key(key) {
                command.env_remove(key);
            }
        }
        for (key, value) in &state.runtime {
            match value {
                Some(value) => command.env(key, value),
                None => command.env_remove(key),
            };
        }
        for (key, value) in &state.set {
            if state.removes_default(key, value) {
                command.env_remove(key);
            } else {
                command.env(key, value);
            }
        }
    }
}

/// TideWM's defaults that children actually receive right now (nothing in
/// the process environment or the config overrides them), for publishing
/// to systemd and D-Bus alongside the session environment.
pub fn active_defaults() -> Vec<(String, String)> {
    let guard = lock();
    let Some(state) = guard.as_ref() else {
        return Vec::new();
    };
    let mut out: Vec<(String, String)> = state
        .defaults
        .iter()
        .filter(|(key, value)| {
            !state.runtime.contains_key(*key)
                && state.lookup(key, process_var).as_deref() == Some(value.as_str())
                && (state.unset.contains(*key) || process_var(key).is_none())
        })
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect();
    out.sort();
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env(pairs: &[(&str, &str)]) -> HashMap<String, String> {
        pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    }

    fn process(key: &str) -> Option<String> {
        match key {
            "XCURSOR_SIZE" => Some("24".into()),
            "LANG" => Some("en_US.UTF-8".into()),
            _ => None,
        }
    }

    #[test]
    fn reload_reports_only_real_changes() {
        let mut state = ChildEnv::default();
        let first = state.update(
            &env(&[("XCURSOR_THEME", "Adwaita"), ("XCURSOR_SIZE", "24")]),
            process,
        );
        // XCURSOR_SIZE already had that value in the process environment.
        assert_eq!(first.set, vec![("XCURSOR_THEME".into(), "Adwaita".into())]);

        let same = state.update(
            &env(&[("XCURSOR_THEME", "Adwaita"), ("XCURSOR_SIZE", "24")]),
            process,
        );
        assert!(same.is_empty());

        let changed = state.update(
            &env(&[("XCURSOR_THEME", "breeze_cursors"), ("XCURSOR_SIZE", "24")]),
            process,
        );
        assert_eq!(
            changed.set,
            vec![("XCURSOR_THEME".into(), "breeze_cursors".into())]
        );
        assert!(changed.touches("XCURSOR_THEME") && !changed.touches("XCURSOR_SIZE"));
        assert_eq!(
            state.effective("XCURSOR_THEME", process).as_deref(),
            Some("breeze_cursors")
        );
    }

    #[test]
    fn removed_keys_return_to_their_value_from_before_the_config() {
        let mut state = ChildEnv::default();
        state.update(
            &env(&[("XCURSOR_THEME", "breeze_cursors"), ("XCURSOR_SIZE", "32")]),
            process,
        );

        let removed = state.update(&HashMap::new(), process);
        // XCURSOR_SIZE existed before TideWM touched it; XCURSOR_THEME didn't.
        assert_eq!(removed.set, vec![("XCURSOR_SIZE".into(), "24".into())]);
        assert_eq!(removed.unset, vec!["XCURSOR_THEME".to_string()]);
        assert_eq!(state.effective("XCURSOR_THEME", process), None);
        assert_eq!(
            state.effective("XCURSOR_SIZE", process).as_deref(),
            Some("24")
        );
        assert_eq!(
            state.effective("LANG", process).as_deref(),
            Some("en_US.UTF-8")
        );

        assert!(state.update(&HashMap::new(), process).is_empty());

        let readded = state.update(&env(&[("XCURSOR_THEME", "Adwaita")]), process);
        assert_eq!(
            readded.set,
            vec![("XCURSOR_THEME".into(), "Adwaita".into())]
        );
        assert_eq!(
            state.effective("XCURSOR_THEME", process).as_deref(),
            Some("Adwaita")
        );
    }

    #[test]
    fn runtime_values_sit_between_the_config_and_the_process() {
        // A nested session starts with the host's DISPLAY.
        let host = |key: &str| (key == "DISPLAY").then(|| ":0".to_string());
        let mut state = ChildEnv::default();
        state.runtime.insert("DISPLAY".into(), Some(":1".into()));
        assert_eq!(state.lookup("DISPLAY", host).as_deref(), Some(":1"));

        // An explicit `env { DISPLAY = ... }` still wins, as in niri.
        state.update(&env(&[("DISPLAY", ":9")]), host);
        assert_eq!(state.lookup("DISPLAY", host).as_deref(), Some(":9"));

        // Dropping it from the config restores the host value as baseline,
        // but TideWM's own display still wins over that.
        state.update(&HashMap::new(), host);
        assert_eq!(state.lookup("DISPLAY", host).as_deref(), Some(":1"));

        // Once TideWM's value is gone, children must not fall back to the
        // host's DISPLAY.
        state.runtime.insert("DISPLAY".into(), None);
        assert_eq!(state.lookup("DISPLAY", host), None);
    }

    #[test]
    fn runtime_values_reach_children_without_touching_the_process() {
        const KEY: &str = "TIDEWM_TEST_RUNTIME_SOCKET";
        let key = std::ffi::OsStr::new(KEY);
        let child_value = || {
            let mut command = Command::new("true");
            apply_to(&mut command);
            command
                .get_envs()
                .find(|(k, _)| *k == key)
                .map(|(_, v)| v.map(|v| v.to_string_lossy().into_owned()))
        };

        set_runtime(KEY, "/run/user/1000/tidewm-test.sock");
        assert_eq!(
            child_value(),
            Some(Some("/run/user/1000/tidewm-test.sock".into()))
        );
        assert_eq!(get(KEY).as_deref(), Some("/run/user/1000/tidewm-test.sock"));
        assert!(std::env::var_os(KEY).is_none());

        clear_runtime(KEY);
        assert_eq!(child_value(), Some(None));
        assert_eq!(get(KEY), None);
        assert!(std::env::var_os(KEY).is_none());
    }

    #[test]
    fn defaults_sit_under_the_process_and_the_config() {
        let host = |key: &str| (key == "XCURSOR_SIZE").then(|| "32".to_string());
        let mut state = ChildEnv {
            defaults: env(&[
                ("XCURSOR_SIZE", "24"),
                ("XCURSOR_THEME", "breeze_cursors"),
                ("QT_QPA_PLATFORM", "wayland;xcb"),
            ]),
            ..ChildEnv::default()
        };
        state.update(&HashMap::new(), host);
        // A toolkit fallback the login environment already sets is left
        // alone, for TideWM's own lookups and for children.
        let qt_host = |key: &str| (key == "QT_QPA_PLATFORM").then(|| "xcb".to_string());
        assert_eq!(
            state.lookup("QT_QPA_PLATFORM", qt_host).as_deref(),
            Some("xcb")
        );
        // The login environment wins over a default.
        assert_eq!(state.lookup("XCURSOR_SIZE", host).as_deref(), Some("32"));
        // Nothing else set: the default.
        assert_eq!(
            state.lookup("XCURSOR_THEME", host).as_deref(),
            Some("breeze_cursors")
        );

        // The config wins over both, and an empty value removes a default
        // (reported as an unset, not an empty export).
        let change = state.update(
            &env(&[("XCURSOR_THEME", "Adwaita"), ("QT_QPA_PLATFORM", "")]),
            host,
        );
        assert_eq!(
            change.set,
            vec![("XCURSOR_THEME".to_string(), "Adwaita".to_string())]
        );
        assert_eq!(change.unset, vec!["QT_QPA_PLATFORM".to_string()]);
        assert_eq!(
            state.lookup("XCURSOR_THEME", host).as_deref(),
            Some("Adwaita")
        );
        assert_eq!(state.lookup("QT_QPA_PLATFORM", host), None);

        // Reloading the same empty override reports no further change.
        assert!(state
            .update(
                &env(&[("XCURSOR_THEME", "Adwaita"), ("QT_QPA_PLATFORM", "")]),
                host,
            )
            .is_empty());

        // Dropping the config key returns to the default, and the reload
        // reports that value instead of an unset.
        let change = state.update(&HashMap::new(), host);
        assert_eq!(
            change.set,
            vec![
                ("QT_QPA_PLATFORM".to_string(), "wayland;xcb".to_string()),
                ("XCURSOR_THEME".to_string(), "breeze_cursors".to_string()),
            ]
        );
        assert!(change.unset.is_empty());
        assert_eq!(
            state.lookup("XCURSOR_THEME", host).as_deref(),
            Some("breeze_cursors")
        );
        assert_eq!(
            state.lookup("QT_QPA_PLATFORM", host).as_deref(),
            Some("wayland;xcb")
        );
    }

    #[test]
    fn children_receive_overrides_and_removals() {
        let mut state = ChildEnv::default();
        state.update(&env(&[("TIDEWM_TEST_ENV", "on")]), |_| None);
        state.update(&HashMap::new(), |_| None);
        assert!(state.unset.contains("TIDEWM_TEST_ENV"));
        assert!(!state.set.contains_key("TIDEWM_TEST_ENV"));
    }
}
