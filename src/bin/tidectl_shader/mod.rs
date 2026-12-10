//! `tidectl shader new|list`: starter files for custom window shaders
//! (experimental). Works without a running compositor, never edits
//! `config.wave` and never overwrites a file.
//!
//! The embedded files and the config blocks come from the compositor's own
//! `shader_presets.rs`, included by path, so what this prints is what the
//! compositor accepts.

use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

#[path = "../../tide_core/shader_presets.rs"]
mod shader_presets;

use shader_presets::{Preset, PRESETS, TEMPLATE};

const USAGE: &str = "usage: tidectl shader new <name> [--from <preset>] [--config <path>] [--json]\n       tidectl shader list [--json]";
/// Longest definition name `new` accepts, so the file name stays reasonable.
const MAX_NAME_BYTES: usize = 48;

/// What `new` wrote and the blocks to paste into the config.
#[derive(Debug)]
pub struct Created {
    pub file: PathBuf,
    pub definition: String,
    pub rule: String,
}

/// A definition name: starts with a letter, then letters, digits, `-` or
/// `_`, at most [`MAX_NAME_BYTES`] bytes, and not `none`. Lowercased, since
/// the config reads names case-insensitively.
pub fn valid_name(name: &str) -> Result<String, String> {
    let name = name.trim().to_ascii_lowercase();
    let mut chars = name.chars();
    let plain = chars.next().is_some_and(|c| c.is_ascii_lowercase())
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
    if !plain || name.len() > MAX_NAME_BYTES || name == "none" {
        return Err(format!(
            "`{name}` is not a usable shader name: start with a letter, then letters, digits, `-` or `_`, at most {MAX_NAME_BYTES} bytes, and not `none`"
        ));
    }
    Ok(name)
}

/// Writes `<config dir>/shaders/<name>.frag` from `preset`'s last stage and
/// returns the blocks that use it.
pub fn create(config: &Path, name: &str, preset: &Preset) -> Result<Created, String> {
    let name = valid_name(name)?;
    let stage = preset.stages.last().ok_or("preset has no stages")?;
    let source = shader_presets::file_source(stage.file).ok_or("preset file is not embedded")?;
    let dir = config
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or(Path::new("."))
        .join("shaders");
    fs::create_dir_all(&dir)
        .map_err(|error| format!("cannot create {}: {error}", dir.display()))?;
    let file = dir.join(format!("{name}.frag"));
    let mut out = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&file)
        .map_err(|error| match error.kind() {
            io::ErrorKind::AlreadyExists => {
                format!("{} already exists; pick another name", file.display())
            }
            _ => format!("cannot write {}: {error}", file.display()),
        })?;
    out.write_all(source.as_bytes())
        .and_then(|()| out.sync_all())
        .map_err(|error| format!("cannot write {}: {error}", file.display()))?;
    let relative = format!("shaders/{name}.frag");
    Ok(Created {
        file,
        definition: shader_presets::definition_block(&name, preset, Some(&relative)),
        rule: shader_presets::rule_block(&name),
    })
}

/// Whether `arg` is the JSON output flag, which the subcommands accept after
/// their own name as well as before `shader`.
fn is_json_flag(arg: &str) -> bool {
    matches!(arg, "--json" | "-j")
}

/// Runs `tidectl shader ...` and returns what to print.
pub fn run(args: &[String], json: bool) -> Result<String, String> {
    match args.first().map(String::as_str) {
        Some("list") if args[1..].iter().all(|arg| is_json_flag(arg)) => {
            Ok(list(json || args.len() > 1))
        }
        Some("new") => new(&args[1..], json),
        _ => Err(USAGE.to_string()),
    }
}

fn list(json: bool) -> String {
    if json {
        let presets: Vec<_> = PRESETS
            .iter()
            .map(|preset| serde_json::json!({"name": preset.name, "summary": preset.summary}))
            .collect();
        return serde_json::json!({"ok": true, "data": {"presets": presets}}).to_string();
    }
    let mut text = String::from(
        "Shader presets (experimental), for `tidectl shader new <name> --from <preset>`:\n",
    );
    for preset in PRESETS {
        text.push_str(&format!("  {:<14} {}\n", preset.name, preset.summary));
    }
    text.push_str("Without --from, `new` writes a one-stage starter to edit.");
    text
}

fn new(args: &[String], mut json: bool) -> Result<String, String> {
    let mut name = None;
    let mut from = None;
    let mut config = None;
    let mut index = 0;
    while index < args.len() {
        match args[index].as_str() {
            flag if is_json_flag(flag) => json = true,
            "--from" | "--config" => {
                let flag = args[index].as_str();
                index += 1;
                let value = args
                    .get(index)
                    .ok_or_else(|| format!("{flag} needs a value"))?;
                if flag == "--from" {
                    from = Some(value.as_str());
                } else {
                    config = Some(PathBuf::from(value));
                }
            }
            flag if flag.starts_with('-') => return Err(format!("unknown flag {flag}\n{USAGE}")),
            positional if name.is_none() => name = Some(positional),
            _ => return Err(USAGE.to_string()),
        }
        index += 1;
    }
    let name = name.ok_or_else(|| USAGE.to_string())?;
    let preset = match from {
        None => &TEMPLATE,
        Some(from) => shader_presets::preset(from).ok_or_else(|| {
            let known: Vec<&str> = PRESETS.iter().map(|preset| preset.name).collect();
            format!("no preset {from:?}; choose one of: {}", known.join(", "))
        })?,
    };
    let config = match config {
        Some(path) => path,
        None => crate::tidectl_ebb::default_config_path().map_err(|error| error.to_string())?,
    };
    let created = create(&config, name, preset)?;
    if json {
        return Ok(serde_json::json!({"ok": true, "data": {
            "file": created.file,
            "definition": created.definition,
            "rule": created.rule,
        }})
        .to_string());
    }
    Ok(format!(
        "Wrote {}\n\nShaders are experimental and off by default. Paste this into config.wave (it was not edited), turn on `shaders {{ enabled = true }}` if it is not yet, and change app_id to the app you want:\n\n{}\n{}",
        created.file.display(),
        created.definition,
        created.rule
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_config(label: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("tide-shader-new-{label}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir.join("config.wave")
    }

    #[test]
    fn names_are_checked_and_lowercased() {
        assert_eq!(valid_name(" Glassy_2 ").as_deref(), Ok("glassy_2"));
        for bad in [
            "",
            "none",
            "2fast",
            "a b",
            "a/b",
            "../x",
            "é",
            &"x".repeat(49),
        ] {
            assert!(valid_name(bad).is_err(), "{bad:?}");
        }
        assert!(valid_name(&"x".repeat(48)).is_ok());
    }

    #[test]
    fn new_copies_the_preset_file_and_prints_matching_blocks() {
        let config = temp_config("copy");
        let created = create(&config, "mine", shader_presets::preset("acrylic").unwrap()).unwrap();
        let written =
            fs::read_to_string(config.parent().unwrap().join("shaders/mine.frag")).unwrap();
        assert_eq!(
            Some(written.as_str()),
            shader_presets::file_source("acrylic")
        );
        assert!(created.definition.contains("shader mine {"));
        assert!(created.definition.contains("preset:gauss-h.frag"));
        assert!(created.definition.contains("file = \"shaders/mine.frag\""));
        assert!(created.rule.contains("shader = mine"));
        assert!(!config.exists(), "the config is never created or edited");
    }

    #[test]
    fn new_refuses_to_overwrite() {
        let config = temp_config("overwrite");
        create(&config, "mine", &TEMPLATE).unwrap();
        let again = create(&config, "mine", &TEMPLATE).unwrap_err();
        assert!(again.contains("already exists"), "{again}");
    }

    #[test]
    fn run_parses_flags_and_rejects_unknown_input() {
        let config = temp_config("run");
        let args = |parts: &[&str]| parts.iter().map(|p| p.to_string()).collect::<Vec<_>>();
        let config_arg = config.to_string_lossy().to_string();
        let out = run(
            &args(&["new", "cool", "--from", "prism", "--config", &config_arg]),
            false,
        )
        .unwrap();
        assert!(
            out.contains("shader cool {") && out.contains("shaders/cool.frag"),
            "{out}"
        );
        assert!(run(
            &args(&["new", "x", "--from", "nope", "--config", &config_arg]),
            false
        )
        .unwrap_err()
        .contains("acrylic"));
        assert!(run(&args(&["new"]), false).is_err());
        assert!(run(&args(&["new", "x", "--bogus"]), false).is_err());
        assert!(run(&args(&["frobnicate"]), false).is_err());
        assert!(run(&args(&["list"]), false)
            .unwrap()
            .contains("tinted-frost"));
    }

    #[test]
    fn json_flag_is_accepted_after_the_subcommand() {
        let args = |parts: &[&str]| parts.iter().map(|p| p.to_string()).collect::<Vec<_>>();
        let listed = run(&args(&["list", "--json"]), false).unwrap();
        assert!(
            listed.starts_with('{') && listed.contains("\"presets\""),
            "{listed}"
        );
        assert_eq!(listed, run(&args(&["list"]), true).unwrap());
        assert_eq!(listed, run(&args(&["list", "-j"]), false).unwrap());
        assert!(run(&args(&["list", "extra"]), false).is_err());

        let config = temp_config("json");
        let config_arg = config.to_string_lossy().to_string();
        let created = run(
            &args(&["new", "x", "--config", &config_arg, "--json"]),
            false,
        )
        .unwrap();
        assert!(
            created.starts_with('{') && created.contains("\"file\""),
            "{created}"
        );
    }
}
