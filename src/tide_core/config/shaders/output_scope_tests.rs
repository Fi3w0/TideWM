//! `scope = output` definitions: parsing, validation, the clock check and
//! the action string.

use super::scope::source_reads_clock;
use super::*;

fn config_from(text: &str) -> (Config, Vec<String>) {
    let entries = crate::wave::evaluate(text, std::path::Path::new("test.wave"))
        .expect("config should evaluate");
    Config::from_raw(lower_entries(&entries))
}

const STAGE: &str = "stage {\n file = \"gray.frag\"\n }\n";

#[test]
fn output_scope_defaults_to_every_output_and_starts_on() {
    let (config, warnings) = config_from(&format!("shader gray {{\n scope = output\n {STAGE}}}\n"));
    assert!(warnings.is_empty(), "{warnings:?}");
    let scope = config.shader_definitions["gray"]
        .scope
        .output_settings()
        .expect("an output definition");
    assert_eq!(scope.output, None);
    assert!(scope.enabled);
}

#[test]
fn output_scope_reads_matcher_and_start_state() {
    let (config, warnings) = config_from(&format!(
        "shader crt {{\n scope = output\n output = \"Dell Inc. DELL U2720Q Unknown\"\n enabled = false\n {STAGE}}}\n"
    ));
    assert!(warnings.is_empty(), "{warnings:?}");
    let scope = config.shader_definitions["crt"]
        .scope
        .output_settings()
        .expect("an output definition");
    assert_eq!(
        scope.output.as_deref(),
        Some("Dell Inc. DELL U2720Q Unknown")
    );
    assert!(!scope.enabled);
}

#[test]
fn a_window_definition_stays_a_window_definition() {
    let (config, warnings) = config_from(&format!("shader tint {{\n {STAGE}}}\n"));
    assert!(warnings.is_empty(), "{warnings:?}");
    assert_eq!(config.shader_definitions["tint"].scope, ShaderScope::Window);
}

#[test]
fn output_only_keys_and_render_scale_are_rejected_visibly() {
    for (body, reason) in [
        ("output = DP-1\n", "need scope = output"),
        ("enabled = false\n", "need scope = output"),
        ("scope = output\nenabled = maybe\n", "true or false"),
        ("scope = output\noutput = \"\"\n", "output must name"),
        (
            "scope = output\nrender_scale = 2\n",
            "render_scale does not apply",
        ),
        ("scope = screen\n", "scope = screen"),
    ] {
        let (config, warnings) = config_from(&format!("shader broken {{\n{body}{STAGE}}}\n"));
        assert!(config.shader_definitions.is_empty(), "{body}");
        assert!(
            warnings.iter().any(|warning| warning.contains(reason)),
            "{body}: {warnings:?}"
        );
    }
}

#[test]
fn an_output_definition_is_never_a_window_effect() {
    let (mut config, _) = config_from(&format!(
        "shaders {{\n enabled = true\n}}\nshader gray {{\n scope = output\n {STAGE}}}\nshader tint {{\n {STAGE}}}\n"
    ));
    let named = ShaderAssignment::Named("gray".into());
    assert!(config.shader_for(Some(&named), None).is_none());
    let named = ShaderAssignment::Named("tint".into());
    assert!(config.shader_for(Some(&named), None).is_some());
    config.shaders_enabled = false;
    assert!(config.shader_for(Some(&named), None).is_none());
}

#[test]
fn sources_may_not_cross_scopes() {
    let (mut config, _) = config_from(&format!(
        "shader base {{\n scope = output\n {STAGE}}}\n\
         shader over {{\n source = \"shader:base\"\n {STAGE}}}\n\
         shader pair {{\n scope = output\n source = \"shader:base\"\n {STAGE}}}\n"
    ));
    let warnings = expand_shader_sources(&mut config.shader_definitions);
    assert!(
        warnings
            .iter()
            .any(|warning| warning.contains("over") && warning.contains("both be window or both")),
        "{warnings:?}"
    );
    assert!(!config.shader_definitions.contains_key("over"));
    assert_eq!(config.shader_definitions["pair"].stages.len(), 2);
}

fn wrapped(user: &str) -> String {
    crate::shader_effect::wrap_texture_fragment(user, &[], &[])
}

#[test]
fn the_clock_check_reads_only_the_users_file() {
    // The host header declares both uniforms for every file.
    assert!(!source_reads_clock(&wrapped(
        "vec4 tide_effect(vec2 uv) { return texture2D(tex, uv); }"
    )));
    assert!(source_reads_clock(&wrapped(
        "vec4 tide_effect(vec2 uv) { return texture2D(tex, uv) * sin(u_time); }"
    )));
    assert!(source_reads_clock(&wrapped(
        "vec4 tide_effect(vec2 uv) { return texture2D(tex, uv) * u_delta; }"
    )));
    // A longer identifier is a different name, and comments are stripped.
    assert!(!source_reads_clock(&wrapped(
        "// u_time\nfloat u_time_scale = 1.0;\nvec4 tide_effect(vec2 uv) { return texture2D(tex, uv); }"
    )));
}

#[test]
fn output_matchers_are_bounded_text() {
    assert_eq!(valid_output_matcher("  DP-1 ").as_deref(), Some("DP-1"));
    assert_eq!(valid_output_matcher(""), None);
    assert_eq!(valid_output_matcher("   "), None);
    assert_eq!(valid_output_matcher("a\nb"), None);
    assert!(valid_output_matcher(&"x".repeat(MAX_OUTPUT_MATCHER_BYTES)).is_some());
    assert_eq!(
        valid_output_matcher(&"x".repeat(MAX_OUTPUT_MATCHER_BYTES + 1)),
        None
    );
}

#[test]
fn the_toggle_action_parses_with_and_without_a_name() {
    assert!(matches!(
        parse_action("toggle-output-shader"),
        Some(Action::ToggleOutputShader(None))
    ));
    for text in ["toggle-output-shader:Gray", "toggle-output-shader gray"] {
        assert!(
            matches!(parse_action(text), Some(Action::ToggleOutputShader(Some(name))) if name == "gray"),
            "{text}"
        );
    }
    for text in [
        "toggle-output-shader:",
        "toggle-output-shader:none",
        "toggle-output-shader:a b",
        "toggle-output-shader:../x",
        "toggle-output-shaders",
    ] {
        assert!(parse_action(text).is_none(), "{text}");
    }
}

fn pick(config: &Config, overrides: &[(&str, bool)], connector: &str) -> Option<String> {
    let overrides: HashMap<String, bool> = overrides
        .iter()
        .map(|(name, on)| (name.to_string(), *on))
        .collect();
    config
        .pick_output_shader(
            &overrides,
            |selector| output_selector_matches(selector, connector, "Dell", "U2720Q", None),
            |_, _| true,
        )
        .map(str::to_string)
}

fn picks(text: &str) -> Config {
    let (config, warnings) = config_from(&format!("shaders {{\n enabled = true\n}}\n{text}"));
    assert!(warnings.is_empty(), "{warnings:?}");
    config
}

fn def(name: &str, keys: &str) -> String {
    format!("shader {name} {{\n scope = output\n {keys}\n {STAGE}}}\n")
}

#[test]
fn an_unmatched_definition_draws_on_every_output() {
    let config = picks(&def("gray", ""));
    assert_eq!(pick(&config, &[], "DP-1").as_deref(), Some("gray"));
    assert_eq!(pick(&config, &[], "HDMI-A-2").as_deref(), Some("gray"));
}

#[test]
fn window_definitions_and_a_disabled_master_never_draw_on_an_output() {
    let config = picks(&format!("shader tint {{\n {STAGE}}}\n"));
    assert_eq!(pick(&config, &[], "DP-1"), None);
    let mut config = picks(&def("gray", ""));
    config.shaders_enabled = false;
    assert_eq!(pick(&config, &[], "DP-1"), None);
}

#[test]
fn a_connector_matcher_limits_the_definition_to_that_output() {
    let config = picks(&def("crt", "output = DP-1"));
    assert_eq!(pick(&config, &[], "DP-1").as_deref(), Some("crt"));
    assert_eq!(pick(&config, &[], "DP-2"), None);
}

#[test]
fn a_monitor_description_matches_across_connectors() {
    let config = picks(&def("crt", "output = \"Dell U2720Q Unknown\""));
    assert_eq!(pick(&config, &[], "DP-1").as_deref(), Some("crt"));
    assert_eq!(pick(&config, &[], "HDMI-A-2").as_deref(), Some("crt"));
    let config = picks(&def("crt", "output = \"Dell OTHER Unknown\""));
    assert_eq!(pick(&config, &[], "DP-1"), None);
}

#[test]
fn the_output_specific_definition_wins_then_the_first_name() {
    let config = picks(&format!(
        "{}{}{}",
        def("b-all", ""),
        def("a-all", ""),
        def("z-dp1", "output = DP-1")
    ));
    assert_eq!(pick(&config, &[], "DP-1").as_deref(), Some("z-dp1"));
    assert_eq!(pick(&config, &[], "DP-2").as_deref(), Some("a-all"));
}

#[test]
fn a_session_toggle_overrides_the_configured_start_state() {
    let config = picks(&def("gray", "enabled = false"));
    assert_eq!(pick(&config, &[], "DP-1"), None);
    assert_eq!(
        pick(&config, &[("gray", true)], "DP-1").as_deref(),
        Some("gray")
    );
    let config = picks(&def("gray", ""));
    assert_eq!(pick(&config, &[("gray", false)], "DP-1"), None);
}

#[test]
fn a_definition_that_cannot_draw_falls_through_to_the_next() {
    let config = picks(&format!("{}{}", def("a-broken", ""), def("b-ok", "")));
    let picked = config.pick_output_shader(&HashMap::new(), |_| true, |name, _| name != "a-broken");
    assert_eq!(picked, Some("b-ok"));
}
