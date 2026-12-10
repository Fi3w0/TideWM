//! A reload that fails keeps the previous config and says so over IPC:
//! `reload` answers with the parse error, `diagnostics` carries
//! `config_error` until a reload succeeds, and the `config-reloaded` event
//! reports the outcome.
use super::pointer_fixture::{run_isolated, Fixture};
use crate::ipc::{test_response, IpcEvent};

const CONFIG: &str = "engine = classic\nwelcome_hint = false\nwater_effects = false\n\
animations {\n enabled = false\n}\n";
const BROKEN: &str = "engine = classic\nwelcome_hint = false\n\
stage { file = \"x\" params { radius = 3 } }\n";

fn request(fixture: &mut Fixture, body: serde_json::Value) -> serde_json::Value {
    test_response(&mut fixture.state, &body.to_string())
}

fn action(fixture: &mut Fixture, action: &str) -> serde_json::Value {
    request(
        fixture,
        serde_json::json!({ "request": "action", "action": action }),
    )
}

fn config_error(fixture: &mut Fixture) -> serde_json::Value {
    request(fixture, serde_json::json!({ "request": "diagnostics" }))["data"]["config_error"]
        .clone()
}

fn reload_event(fixture: &Fixture) -> serde_json::Value {
    let line = IpcEvent::ConfigReloaded.to_json_line(&fixture.state);
    let event: serde_json::Value = serde_json::from_slice(&line).unwrap();
    assert_eq!(event["event"], "config-reloaded");
    event["data"].clone()
}

#[test]
fn failed_reload_is_an_ipc_error_until_a_reload_succeeds() {
    if run_isolated(
        "TIDEWM_CONFIG_RELOAD_ERROR_CHILD",
        concat!(
            module_path!(),
            "::failed_reload_is_an_ipc_error_until_a_reload_succeeds"
        ),
        CONFIG,
    ) {
        return;
    }
    let (mut fixture, _) = Fixture::with_window();
    let path = crate::config::Config::path();
    assert_eq!(config_error(&mut fixture), serde_json::Value::Null);

    let reply = action(&mut fixture, "reload-config");
    assert_eq!(reply["ok"], true, "{reply}");
    assert_eq!(
        reload_event(&fixture),
        serde_json::json!({ "ok": true, "error": null })
    );

    std::fs::write(&path, BROKEN).unwrap();
    let reply = action(&mut fixture, "reload-config");
    assert_eq!(reply["ok"], false, "{reply}");
    let error = reply["error"].as_str().unwrap();
    assert!(
        error.starts_with(&format!("in file {} at line 3: ", path.display())),
        "{error}"
    );
    let report = config_error(&mut fixture);
    assert_eq!(report["file"], path.display().to_string());
    assert_eq!(report["line"], 3);
    assert!(
        error.ends_with(report["message"].as_str().unwrap()),
        "{error} vs {report}"
    );
    assert_eq!(reload_event(&fixture)["ok"], false);
    assert_eq!(reload_event(&fixture)["error"], report);
    assert!(
        fixture.state.config_error_overlay.is_some(),
        "the on-screen panel still shows"
    );

    // A later fix clears the error.
    std::fs::write(&path, CONFIG).unwrap();
    let reply = action(&mut fixture, "reload-config");
    assert_eq!(reply["ok"], true, "{reply}");
    assert_eq!(config_error(&mut fixture), serde_json::Value::Null);
    assert_eq!(
        reload_event(&fixture),
        serde_json::json!({ "ok": true, "error": null })
    );
    println!("reload error surfaced and cleared");
}

#[test]
fn failed_load_config_file_is_an_ipc_error() {
    if run_isolated(
        "TIDEWM_CONFIG_RELOAD_ERROR_CHILD",
        concat!(module_path!(), "::failed_load_config_file_is_an_ipc_error"),
        CONFIG,
    ) {
        return;
    }
    let (mut fixture, _) = Fixture::with_window();
    let broken = crate::config::Config::path().with_file_name("broken.wave");
    std::fs::write(&broken, BROKEN).unwrap();

    let reply = action(
        &mut fixture,
        &format!("load-config-file:{}", broken.display()),
    );
    assert_eq!(reply["ok"], false, "{reply}");
    assert!(
        reply["error"].as_str().unwrap().contains("at line 3"),
        "{reply}"
    );
    assert_eq!(config_error(&mut fixture)["line"], 3);

    let reply = action(&mut fixture, "load-config-file:/nonexistent/none.wave");
    assert_eq!(reply["ok"], false, "{reply}");
    assert!(
        reply["error"].as_str().unwrap().contains("no such file"),
        "{reply}"
    );
    println!("load-config-file errors surfaced");
}
