//! `hide-layer`, `show-layer` and `toggle-layer` with a real layer-shell
//! client: the surface leaves the map and gives its exclusive zone back,
//! comes back on show, starts hidden when its namespace is already hidden,
//! and loses and regains the keyboard.

use crate::{
    handlers::pointer_fixture::{run_isolated, string, Fixture, NEXT_ID},
    ipc::test_response,
};
use smithay::{
    desktop::layer_map_for_output,
    reexports::wayland_server::{protocol::wl_surface::WlSurface, Resource},
};

const KEYBOARD: u32 = NEXT_ID;
const REGISTRY: u32 = NEXT_ID + 1;
const SHELL: u32 = NEXT_ID + 2;
/// First id of the first layer surface; each one uses four.
const FIRST_LAYER: u32 = NEXT_ID + 3;
const OUTPUT: &str = "pointer-output";
const TOP: u32 = 2;
const NO_KEYBOARD: u32 = 0;
const EXCLUSIVE_KEYBOARD: u32 = 1;
const BAR_HEIGHT: u32 = 30;
const CONFIG: &str = "engine = classic\nwelcome_hint = false\nwater_effects = false\n\
gaps = 0\nanimations {\n enabled = false\n}\n";

fn setup() -> Fixture {
    let (mut f, _) = Fixture::with_window();
    f.request(7, 1, &[KEYBOARD], &[]); // wl_seat.get_keyboard
    f.dispatch();
    let globals = f.registry_globals(REGISTRY);
    f.bind_global(REGISTRY, &globals, "zwlr_layer_shell_v1", SHELL, 4);
    f.dispatch();
    f
}

fn action(f: &mut Fixture, action: &str) -> serde_json::Value {
    test_response(
        &mut f.state,
        &serde_json::json!({ "request": "action", "action": action }).to_string(),
    )
}

fn query(f: &mut Fixture, request: &str) -> serde_json::Value {
    test_response(
        &mut f.state,
        &serde_json::json!({ "request": request }).to_string(),
    )["data"]
        .clone()
}

/// Maps layer `slot` as a top bar with `namespace`, claiming `BAR_HEIGHT`
/// pixels, and returns its `wl_surface` id plus the size it was configured to.
fn map_bar(f: &mut Fixture, slot: u32, namespace: &str, keyboard: u32) -> (u32, (u32, u32)) {
    let surface = FIRST_LAYER + slot * 4;
    let (layer_surface, viewport, buffer) = (surface + 1, surface + 2, surface + 3);
    f.request(3, 0, &[surface], &[]); // wl_compositor.create_surface
    f.request(
        SHELL,
        0,
        &[layer_surface, surface, 0, TOP],
        &string(namespace),
    ); // get_layer_surface
    f.request(layer_surface, 1, &[1 | 4 | 8], &[]); // anchor top, left, right
    f.request(layer_surface, 0, &[0, BAR_HEIGHT], &[]); // set_size
    f.request(layer_surface, 2, &[BAR_HEIGHT], &[]); // set_exclusive_zone
    f.request(layer_surface, 4, &[keyboard], &[]); // set_keyboard_interactivity
    f.request(surface, 6, &[], &[]); // initial commit
    let (serial, size) = f
        .dispatch()
        .into_iter()
        .find_map(|(object, opcode, body)| {
            (object == layer_surface && opcode == 0).then(|| {
                let word = |at: usize| u32::from_ne_bytes(body[at..at + 4].try_into().unwrap());
                (word(0), (word(4), word(8)))
            })
        })
        .expect("the layer surface is configured, hidden or not");
    f.request(layer_surface, 6, &[serial], &[]); // ack_configure
    f.request(6, 1, &[viewport, surface], &[]); // wp_viewporter.get_viewport
    f.request(viewport, 2, &[1000, BAR_HEIGHT], &[]); // set_destination
    f.request(5, 1, &[buffer, 0, u32::MAX, 0, u32::MAX], &[]); // one-pixel buffer
    f.request(surface, 1, &[buffer, 0, 0], &[]); // attach
    f.request(surface, 6, &[], &[]); // commit
    f.dispatch();
    (surface, size)
}

fn destroy_bar(f: &mut Fixture, slot: u32) {
    let surface = FIRST_LAYER + slot * 4;
    f.request(surface + 1, 7, &[], &[]); // zwlr_layer_surface_v1.destroy
    f.request(surface, 0, &[], &[]); // wl_surface.destroy
    f.dispatch();
}

fn mapped_namespaces(f: &Fixture) -> Vec<String> {
    let mut names: Vec<String> = f
        .state
        .space
        .outputs()
        .flat_map(|output| {
            layer_map_for_output(output)
                .layers()
                .map(|layer| layer.namespace().to_string())
                .collect::<Vec<_>>()
        })
        .collect();
    names.sort();
    names
}

/// The top of the area windows tile in, which an exclusive zone pushes down.
fn usable_top(f: &Fixture) -> i32 {
    let output = f.state.space.outputs().next().unwrap();
    let top = layer_map_for_output(output).non_exclusive_zone().loc.y;
    top
}

fn window_top(f: &Fixture) -> i32 {
    let window = f.state.space.elements().next().unwrap();
    f.state.space.element_location(window).unwrap().y
}

fn seat_focus(f: &Fixture) -> Option<WlSurface> {
    f.state.seat.get_keyboard().unwrap().current_focus()
}

fn isolated(child: &str, name: &str) -> bool {
    run_isolated(child, &format!("{}::{name}", module_path!()), CONFIG)
}

#[test]
fn hiding_a_namespace_releases_its_zone_and_showing_it_restores_everything() {
    if isolated(
        "TIDEWM_LAYER_HIDE_CHILD",
        "hiding_a_namespace_releases_its_zone_and_showing_it_restores_everything",
    ) {
        return;
    }
    let mut f = setup();
    map_bar(&mut f, 0, "test-bar", NO_KEYBOARD);
    assert_eq!(mapped_namespaces(&f), ["test-bar"]);
    assert_eq!(usable_top(&f), BAR_HEIGHT as i32);
    assert_eq!(window_top(&f), BAR_HEIGHT as i32);

    assert_eq!(action(&mut f, "hide-layer test-bar")["ok"], true);
    assert!(mapped_namespaces(&f).is_empty());
    assert_eq!(usable_top(&f), 0, "the exclusive zone is released");
    assert_eq!(window_top(&f), 0, "windows reclaim the space");
    let layers = query(&mut f, "layers");
    assert_eq!(layers[0]["namespace"], "test-bar");
    assert_eq!(layers[0]["hidden"], true);
    let hidden = query(&mut f, "hidden-layers");
    assert_eq!(hidden[0]["namespace"], "test-bar");
    assert_eq!(hidden[0]["output"], serde_json::Value::Null);
    assert_eq!(hidden[0]["surfaces"], 1);

    // Hiding twice changes nothing.
    assert_eq!(action(&mut f, "hide-layer test-bar")["ok"], true);
    assert_eq!(query(&mut f, "hidden-layers").as_array().unwrap().len(), 1);

    assert_eq!(action(&mut f, "show-layer test-bar")["ok"], true);
    assert_eq!(mapped_namespaces(&f), ["test-bar"]);
    assert_eq!(usable_top(&f), BAR_HEIGHT as i32);
    assert_eq!(window_top(&f), BAR_HEIGHT as i32);
    assert_eq!(query(&mut f, "layers")[0]["hidden"], false);
    assert!(query(&mut f, "hidden-layers")
        .as_array()
        .unwrap()
        .is_empty());

    // Toggle hides, then shows.
    assert_eq!(action(&mut f, "toggle-layer test-bar")["ok"], true);
    assert!(mapped_namespaces(&f).is_empty());
    assert_eq!(action(&mut f, "toggle-layer:test-bar")["ok"], true);
    assert_eq!(mapped_namespaces(&f), ["test-bar"]);
    println!("layer hide, show and toggle checked");
}

#[test]
fn one_output_rules_validation_and_unrelated_namespaces() {
    if isolated(
        "TIDEWM_LAYER_HIDE_OUTPUT_CHILD",
        "one_output_rules_validation_and_unrelated_namespaces",
    ) {
        return;
    }
    let mut f = setup();
    map_bar(&mut f, 0, "test-bar", NO_KEYBOARD);

    let unknown = action(&mut f, "hide-layer test-bar no-such-output");
    assert_eq!(unknown["ok"], false);
    assert_eq!(unknown["error"], "unknown output: no-such-output");
    let malformed = action(&mut f, "hide-layer test-bar\nx");
    assert_eq!(malformed["ok"], false);
    assert!(malformed["error"].as_str().unwrap().starts_with("usage:"));
    assert_eq!(action(&mut f, "hide-layer other-bar")["ok"], true);
    assert_eq!(
        mapped_namespaces(&f),
        ["test-bar"],
        "only the namespace asked"
    );
    assert_eq!(action(&mut f, "show-layer other-bar")["ok"], true);

    let on_output = format!("hide-layer test-bar {OUTPUT}");
    assert_eq!(action(&mut f, &on_output)["ok"], true);
    assert!(mapped_namespaces(&f).is_empty());
    assert_eq!(query(&mut f, "hidden-layers")[0]["output"], OUTPUT);
    // `show-layer` without an output clears the rule whatever its output.
    assert_eq!(action(&mut f, "show-layer test-bar")["ok"], true);
    assert_eq!(mapped_namespaces(&f), ["test-bar"]);

    // A rule for every output cannot be undone for one output alone.
    assert_eq!(action(&mut f, "hide-layer test-bar")["ok"], true);
    let partial = action(&mut f, &format!("show-layer test-bar {OUTPUT}"));
    assert_eq!(partial["ok"], false);
    assert!(mapped_namespaces(&f).is_empty());
    assert_eq!(action(&mut f, "show-layer test-bar")["ok"], true);
    assert_eq!(mapped_namespaces(&f), ["test-bar"]);
    println!("layer hide per-output rules checked");
}

#[test]
fn a_new_surface_with_a_hidden_namespace_starts_hidden_and_dies_cleanly() {
    if isolated(
        "TIDEWM_LAYER_HIDE_NEW_CHILD",
        "a_new_surface_with_a_hidden_namespace_starts_hidden_and_dies_cleanly",
    ) {
        return;
    }
    let mut f = setup();
    assert_eq!(action(&mut f, "hide-layer late-bar")["ok"], true);
    let (_, size) = map_bar(&mut f, 0, "late-bar", NO_KEYBOARD);
    assert_eq!(
        size,
        (1000, BAR_HEIGHT),
        "a hidden layer still gets a configure"
    );
    assert!(mapped_namespaces(&f).is_empty());
    assert_eq!(usable_top(&f), 0);
    assert_eq!(query(&mut f, "hidden-layers")[0]["surfaces"], 1);
    assert_eq!(query(&mut f, "layers")[0]["hidden"], true);

    assert_eq!(action(&mut f, "show-layer late-bar")["ok"], true);
    assert_eq!(mapped_namespaces(&f), ["late-bar"]);
    assert_eq!(
        usable_top(&f),
        BAR_HEIGHT as i32,
        "it kept its content and zone"
    );

    // Destroyed while hidden: nothing is left to hold.
    assert_eq!(action(&mut f, "hide-layer late-bar")["ok"], true);
    destroy_bar(&mut f, 0);
    assert_eq!(query(&mut f, "hidden-layers")[0]["surfaces"], 0);
    assert!(query(&mut f, "layers").as_array().unwrap().is_empty());
    println!("layer hidden at creation and destroy checked");
}

#[test]
fn a_hidden_exclusive_layer_gives_up_the_keyboard_and_regains_it() {
    if isolated(
        "TIDEWM_LAYER_HIDE_KEYBOARD_CHILD",
        "a_hidden_exclusive_layer_gives_up_the_keyboard_and_regains_it",
    ) {
        return;
    }
    let mut f = setup();
    let (surface, _) = map_bar(&mut f, 0, "kbd-bar", EXCLUSIVE_KEYBOARD);
    let focus = seat_focus(&f).expect("the exclusive layer holds the keyboard");
    assert_eq!(focus.id().protocol_id(), surface);

    assert_eq!(action(&mut f, "hide-layer kbd-bar")["ok"], true);
    assert_ne!(
        seat_focus(&f).map(|s| s.id().protocol_id()),
        Some(surface),
        "a hidden layer takes no focus"
    );

    assert_eq!(action(&mut f, "show-layer kbd-bar")["ok"], true);
    assert_eq!(
        seat_focus(&f).map(|s| s.id().protocol_id()),
        Some(surface),
        "showing it restores the exclusive grab"
    );
    println!("layer hide keyboard handoff checked");
}
