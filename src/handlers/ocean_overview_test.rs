//! The Ocean overview over real clients: opening zoomed out to every window,
//! typing to find one, the arrow keys, Enter and Escape, the refusal outside
//! Ocean, modal key capture, and closing when the world it shows goes away.

use super::{action, query, OUTPUT};
use crate::handlers::pointer_fixture::{
    run_isolated, string, Fixture, TestButton, TestKey, TestMotion, TestMouse, BTN_LEFT, NEXT_ID,
};
use crate::placement::CardEmphasis;
use smithay::{
    backend::input::{ButtonState, InputEvent, KeyState},
    input::keyboard::Keysym,
    reexports::wayland_server::protocol::wl_surface::WlSurface,
    utils::{Logical, Point, Rectangle, SERIAL_COUNTER},
};

const CONFIG: &str = "engine = ocean\nwelcome_hint = false\nwater_effects = false\ngaps = 0\n\
animations {\n enabled = false\n}\nocean {\n camera_animation_ms = 0\n placement = reef\n}\n\
bind Super+F9 { ocean-overview }\nbind Super+F10 { ocean-pan-left }\n";

const KEY_A: u32 = 30;
const KEY_ESCAPE: u32 = 1;
const KEY_SUPER: u32 = 125;
const KEY_F9: u32 = 67;
const KEY_F10: u32 = 68;
/// The first object id free after the four titled windows.
const KEYBOARD: u32 = NEXT_ID + 20;
const WL_KEYBOARD_KEY: u16 = 3;

fn isolated(child: &str, name: &str) -> bool {
    run_isolated(child, &format!("{}::{name}", module_path!()), CONFIG)
}

/// Maps a window with a title and an app id, index `index` of the test's own.
fn add_titled(f: &mut Fixture, index: u32, title: &str, app_id: &str) -> WlSurface {
    let surface = NEXT_ID + 5 * index;
    f.request(3, 0, &[surface], &[]);
    f.request(4, 2, &[surface + 1, surface], &[]);
    f.request(surface + 1, 1, &[surface + 2], &[]);
    f.request(surface + 2, 2, &[], &string(title)); // set_title
    f.request(surface + 2, 3, &[], &string(app_id)); // set_app_id
    f.request(6, 1, &[surface + 3, surface], &[]);
    f.request(surface, 6, &[], &[]);
    let serial = f
        .dispatch()
        .into_iter()
        .find_map(|(object, opcode, body)| {
            (object == surface + 1 && opcode == 0)
                .then(|| u32::from_ne_bytes(body[..4].try_into().unwrap()))
        })
        .unwrap();
    f.request(surface + 1, 4, &[serial], &[]);
    f.request(surface + 3, 2, &[400, 300], &[]);
    f.request(5, 1, &[surface + 4, u32::MAX, 0, 0, u32::MAX], &[]);
    f.request(surface, 1, &[surface + 4, 0, 0], &[]);
    f.request(surface, 6, &[], &[]);
    f.dispatch();
    f.state
        .foreign_toplevel_numeric_ids
        .keys()
        .find(|candidate| {
            use smithay::reexports::wayland_server::Resource;
            candidate.id().protocol_id() == surface
        })
        .cloned()
        .expect("mapped toplevel surface exists")
}

fn float_at(f: &mut Fixture, surface: &WlSurface, x: i32, y: i32) {
    let gap = f.state.config.gaps;
    let bias = f.state.config.bsp_split_bias;
    let ocean = &mut f.state.spatial.ocean;
    assert!(ocean.make_floating(surface, gap, bias));
    assert!(ocean.set_floating_rect(
        surface,
        Rectangle::new(Point::from((x, y)), (400, 300).into())
    ));
}

/// The fixture's own window plus four titled ones spread over a world far
/// larger than the 1000x600 output:
///
/// ```text
/// terminal (0,0)        browser (2400,0)
///               fixture (1200,900)
/// editor (0,1800)       mail (2400,1800)
/// ```
struct World {
    terminal: WlSurface,
    browser: WlSurface,
    editor: WlSurface,
    mail: WlSurface,
}

fn world(f: &mut Fixture) -> World {
    let fixture_window = f.state.focused_window_surface().expect("fixture window");
    float_at(f, &fixture_window, 1200, 900);
    let place = |f: &mut Fixture, index, title: &str, app: &str, x, y| {
        let surface = add_titled(f, index, title, app);
        float_at(f, &surface, x, y);
        surface
    };
    let terminal = place(f, 0, "~/src: fish", "kitty", 0, 0);
    let browser = place(f, 1, "Rust Programming Language", "firefox", 2400, 0);
    let editor = place(f, 2, "notes.md - Kate", "org.kde.kate", 0, 1800);
    let mail = place(f, 3, "Inbox - Thunderbird", "thunderbird", 2400, 1800);
    f.state.activate_toplevel(&terminal);
    World {
        terminal,
        browser,
        editor,
        mail,
    }
}

fn type_text(f: &mut Fixture, text: &str) {
    for ch in text.chars() {
        let keysym = smithay::input::keyboard::xkb::utf32_to_keysym(ch as u32);
        assert!(f.state.handle_ocean_overview_key(keysym));
    }
}

fn key(f: &mut Fixture, keysym: Keysym) {
    assert!(f.state.handle_ocean_overview_key(keysym));
}

fn selected(f: &Fixture) -> Option<WlSurface> {
    f.state
        .ocean_overview
        .as_ref()
        .and_then(|overview| overview.selected.clone())
}

fn id(f: &Fixture, surface: &WlSurface) -> u64 {
    f.state.foreign_toplevel_numeric_ids[surface]
}

fn camera(f: &Fixture) -> crate::ocean::OceanCamera {
    f.state.spatial.ocean.camera(OUTPUT)
}

fn open(f: &mut Fixture) {
    assert_eq!(action(f, "ocean-overview")["ok"], true);
    assert!(f.state.ocean_overview.is_some());
}

fn placements(f: &Fixture) -> Vec<crate::placement::PlacedWindow> {
    let output = f.state.space.outputs().next().unwrap().clone();
    f.state.render_placements(&output).unwrap()
}

fn placement_of(f: &Fixture, surface: &WlSurface) -> crate::placement::PlacedWindow {
    placements(f)
        .into_iter()
        .find(|placement| placement.surface() == Some(surface))
        .expect("window is placed")
}

fn press(f: &mut Fixture, code: u32, state: KeyState) {
    f.state
        .process_input_event(InputEvent::<TestMouse>::Keyboard {
            event: TestKey(code, state),
        });
}

fn centre(rect: Rectangle<i32, Logical>) -> Point<f64, Logical> {
    Point::from((
        f64::from(rect.loc.x) + f64::from(rect.size.w) / 2.0,
        f64::from(rect.loc.y) + f64::from(rect.size.h) / 2.0,
    ))
}

#[test]
fn the_action_is_refused_outside_ocean_with_a_reason() {
    if run_isolated(
        "TIDEWM_OCEAN_OV_REFUSE_CHILD",
        &format!(
            "{}::the_action_is_refused_outside_ocean_with_a_reason",
            module_path!()
        ),
        "engine = classic\nwelcome_hint = false\nwater_effects = false\n",
    ) {
        return;
    }
    let (mut f, _) = Fixture::with_window();
    let reply = action(&mut f, "ocean-overview");
    assert_eq!(reply["ok"], false);
    assert!(
        reply["error"].as_str().unwrap().contains("Ocean"),
        "{reply}"
    );
    assert!(f.state.ocean_overview.is_none());
    assert_eq!(query(&mut f)["open"], false);
}

#[test]
fn opening_zooms_out_to_every_window_and_reports_it() {
    if isolated(
        "TIDEWM_OCEAN_OV_OPEN_CHILD",
        "opening_zooms_out_to_every_window_and_reports_it",
    ) {
        return;
    }
    let (mut f, _) = Fixture::with_window();
    let w = world(&mut f);
    let before = camera(&f);
    assert_eq!(before.zoom, 1.0);
    assert_eq!(query(&mut f)["open"], false);

    open(&mut f);
    let view = camera(&f);
    assert!(
        view.zoom < 0.25,
        "zoomed out below the usual minimum: {view:?}"
    );
    let report = query(&mut f);
    assert_eq!(report["open"], true);
    assert_eq!(report["mode"], "ocean");
    assert_eq!(report["phase"], "open");
    assert_eq!(report["output"], OUTPUT);
    assert_eq!(report["query"], "");
    assert_eq!(report["matches"].as_array().unwrap().len(), 5);
    // The focused window starts out selected.
    assert_eq!(selected(&f), Some(w.terminal.clone()));
    assert_eq!(report["selected"], id(&f, &w.terminal));

    // Every window is drawn, whole, inside the output, and still live
    // (an ordinary placement of its own surface, not a thumbnail).
    let placed = placements(&f);
    assert_eq!(placed.len(), 5);
    for placement in &placed {
        let rect = placement.rect;
        assert!(
            rect.loc.x >= 0
                && rect.loc.y >= 0
                && rect.loc.x + rect.size.w <= 1000
                && rect.loc.y + rect.size.h <= 600,
            "{rect:?} is outside the output"
        );
        assert!(!placement.fits_content_to_placement() || placement.view_scale > 0.0);
    }
    assert_eq!(
        placement_of(&f, &w.terminal).emphasis,
        Some(CardEmphasis::Selected)
    );
    assert_eq!(
        placement_of(&f, &w.mail).emphasis,
        Some(CardEmphasis::Plain)
    );
    // Nothing typed, nothing dimmed.
    assert!(placed.iter().all(|placement| placement.dim == 0.0));

    // Toggling again closes it and puts the camera back.
    assert_eq!(action(&mut f, "ocean-overview")["ok"], true);
    assert!(f.state.ocean_overview.is_none());
    assert_eq!(camera(&f), before);
    assert_eq!(query(&mut f)["open"], false);
}

#[test]
fn typing_dims_what_does_not_match_and_selects_the_best_match() {
    if isolated(
        "TIDEWM_OCEAN_OV_TYPE_CHILD",
        "typing_dims_what_does_not_match_and_selects_the_best_match",
    ) {
        return;
    }
    let (mut f, _) = Fixture::with_window();
    let w = world(&mut f);
    open(&mut f);

    // The app id matches too: `fire` finds the browser through "firefox".
    type_text(&mut f, "FIRE");
    assert_eq!(selected(&f), Some(w.browser.clone()));
    let report = query(&mut f);
    assert_eq!(report["query"], "FIRE");
    assert_eq!(report["matches"], serde_json::json!([id(&f, &w.browser)]));
    assert_eq!(report["selected"], id(&f, &w.browser));
    let dim = f.state.config.ocean.overview.dim;
    assert_eq!(placement_of(&f, &w.browser).dim, 0.0);
    assert_eq!(
        placement_of(&f, &w.browser).emphasis,
        Some(CardEmphasis::Selected)
    );
    for other in [&w.terminal, &w.editor, &w.mail] {
        assert_eq!(placement_of(&f, other).dim, dim, "a miss is dimmed");
    }

    // The title matches as well, and two matches are both highlighted.
    key(&mut f, Keysym::BackSpace);
    key(&mut f, Keysym::BackSpace);
    key(&mut f, Keysym::BackSpace);
    key(&mut f, Keysym::BackSpace);
    type_text(&mut f, "in");
    // "Inbox - Thunderbird" starts with it, "Rust Programming" only has it in
    // the middle: the mail wins.
    assert_eq!(selected(&f), Some(w.mail.clone()));
    assert_eq!(
        placement_of(&f, &w.browser).emphasis,
        Some(CardEmphasis::Hovered),
        "a match that is not selected wears the faint border"
    );

    // Nothing matches: no selection, everything dimmed, Enter does nothing.
    type_text(&mut f, "zzz");
    assert_eq!(selected(&f), None);
    assert!(f.state.ocean_overview.as_ref().unwrap().matching.is_empty());
    key(&mut f, Keysym::Return);
    assert!(
        f.state.ocean_overview.is_some(),
        "Enter with no match keeps it open"
    );

    // Backspace back to nothing: no dim again.
    for _ in 0..5 {
        key(&mut f, Keysym::BackSpace);
    }
    assert_eq!(f.state.ocean_overview.as_ref().unwrap().query, "");
    assert!(placements(&f).iter().all(|placement| placement.dim == 0.0));
    assert!(selected(&f).is_some());
}

#[test]
fn arrow_keys_move_among_the_matches_by_position() {
    if isolated(
        "TIDEWM_OCEAN_OV_ARROW_CHILD",
        "arrow_keys_move_among_the_matches_by_position",
    ) {
        return;
    }
    let (mut f, _) = Fixture::with_window();
    let w = world(&mut f);
    open(&mut f);
    assert_eq!(selected(&f), Some(w.terminal.clone()));
    key(&mut f, Keysym::Right);
    assert_eq!(selected(&f), Some(w.browser.clone()));
    key(&mut f, Keysym::Down);
    assert_eq!(selected(&f), Some(w.mail.clone()));
    key(&mut f, Keysym::Left);
    assert_eq!(selected(&f), Some(w.editor.clone()));
    key(&mut f, Keysym::Up);
    assert_eq!(selected(&f), Some(w.terminal.clone()));
    key(&mut f, Keysym::Up);
    assert_eq!(selected(&f), Some(w.terminal.clone()), "nowhere to go");

    // With a query, only matches are reachable. "kitty" and "thunderbird"
    // match in two corners; the arrows jump between them and skip the rest.
    type_text(&mut f, "t");
    let matching = f.state.ocean_overview.as_ref().unwrap().matching.clone();
    assert!(!matching.contains(&w.editor) || matching.len() < 5);
    for _ in 0..4 {
        key(&mut f, Keysym::Right);
        key(&mut f, Keysym::Down);
        let at = selected(&f).unwrap();
        assert!(matching.contains(&at), "the selection stays on a match");
    }

    // Tab cycles the matches and wraps.
    let first = selected(&f);
    let mut seen = vec![first.clone()];
    for _ in 0..matching.len() {
        key(&mut f, Keysym::Tab);
        seen.push(selected(&f));
    }
    assert_eq!(seen.first(), seen.last(), "a full lap comes back");
}

#[test]
fn enter_focuses_the_window_closes_and_frames_it() {
    if isolated(
        "TIDEWM_OCEAN_OV_ENTER_CHILD",
        "enter_focuses_the_window_closes_and_frames_it",
    ) {
        return;
    }
    let (mut f, _) = Fixture::with_window();
    let w = world(&mut f);
    let before = camera(&f);
    open(&mut f);
    type_text(&mut f, "thunder");
    assert_eq!(selected(&f), Some(w.mail.clone()));
    key(&mut f, Keysym::Return);

    assert!(f.state.ocean_overview.is_none());
    assert_eq!(f.state.focused_window_surface(), Some(w.mail.clone()));
    let view = camera(&f);
    assert_eq!(view.zoom, before.zoom, "the zoom it had before");
    // The window is in the middle of the screen.
    let rect = f.state.spatial.ocean.floating_rect(&w.mail).unwrap();
    let middle = centre(rect);
    let on_screen = (
        (middle.x - view.origin.x) * view.zoom,
        (middle.y - view.origin.y) * view.zoom,
    );
    assert!((on_screen.0 - 500.0).abs() < 1.0 && (on_screen.1 - 300.0).abs() < 1.0);
    assert_eq!(query(&mut f)["open"], false);
}

#[test]
fn escape_returns_the_camera_to_where_it_was() {
    if isolated(
        "TIDEWM_OCEAN_OV_ESC_CHILD",
        "escape_returns_the_camera_to_where_it_was",
    ) {
        return;
    }
    let (mut f, _) = Fixture::with_window();
    let w = world(&mut f);
    f.state.spatial.ocean.pan(OUTPUT, 150.0, -40.0);
    f.state.spatial.ocean.zoom_at(
        OUTPUT,
        Point::from((500.0, 300.0)),
        0.8,
        std::time::Duration::ZERO,
    );
    let before = camera(&f);
    open(&mut f);
    assert_ne!(camera(&f), before);
    type_text(&mut f, "kate");
    key(&mut f, Keysym::Escape);
    assert!(f.state.ocean_overview.is_none());
    assert_eq!(camera(&f), before);
    // Escape does not focus what it found.
    assert_eq!(f.state.focused_window_surface(), Some(w.terminal.clone()));
}

#[test]
fn a_click_on_a_window_picks_it_and_a_click_elsewhere_closes() {
    if isolated(
        "TIDEWM_OCEAN_OV_CLICK_CHILD",
        "a_click_on_a_window_picks_it_and_a_click_elsewhere_closes",
    ) {
        return;
    }
    let (mut f, _) = Fixture::with_window();
    let w = world(&mut f);
    let before = camera(&f);
    open(&mut f);
    let rect = placement_of(&f, &w.editor).rect;
    f.state.ocean_overview_pointer_motion(
        centre(rect),
        smithay::backend::input::InputTime::from_millis(1),
    );
    assert_eq!(
        f.state.ocean_overview.as_ref().unwrap().hovered,
        Some(w.editor.clone())
    );
    f.state.ocean_overview_button(BTN_LEFT, centre(rect));
    assert!(f.state.ocean_overview.is_none());
    assert_eq!(f.state.focused_window_surface(), Some(w.editor.clone()));

    // A click on empty canvas closes it and the camera goes back.
    f.state
        .spatial
        .ocean
        .set_view(OUTPUT, before, std::time::Duration::ZERO);
    open(&mut f);
    f.state
        .ocean_overview_button(BTN_LEFT, Point::from((2.0, 598.0)));
    assert!(f.state.ocean_overview.is_none());
    assert_eq!(camera(&f), before);
}

#[test]
fn the_overview_takes_every_key_and_pointer_event_and_lets_only_its_own_toggle_through() {
    if isolated(
        "TIDEWM_OCEAN_OV_MODAL_CHILD",
        "the_overview_takes_every_key_and_pointer_event_and_lets_only_its_own_toggle_through",
    ) {
        return;
    }
    let (mut f, _) = Fixture::with_window();
    let w = world(&mut f);
    let before = camera(&f);
    f.request(7, 1, &[KEYBOARD], &[]); // wl_seat.get_keyboard
    f.dispatch();
    f.state.activate_toplevel(&w.terminal);
    f.state
        .focus_window(Some(w.terminal.clone()), SERIAL_COUNTER.next_serial());
    f.dispatch();
    open(&mut f);
    f.dispatch();
    let zoomed = camera(&f);
    assert!(zoomed.zoom < 0.5);

    // A plain key types into the query and the client never sees it.
    press(&mut f, KEY_A, KeyState::Pressed);
    press(&mut f, KEY_A, KeyState::Released);
    assert_eq!(f.state.ocean_overview.as_ref().unwrap().query, "a");
    let keys = f
        .dispatch()
        .into_iter()
        .filter(|(object, opcode, _)| (*object, *opcode) == (KEYBOARD, WL_KEYBOARD_KEY))
        .count();
    assert_eq!(keys, 0, "no key reached the client");

    // A chord that is not the overview's toggle is swallowed too.
    press(&mut f, KEY_SUPER, KeyState::Pressed);
    press(&mut f, KEY_F10, KeyState::Pressed);
    press(&mut f, KEY_F10, KeyState::Released);
    assert!(f.state.ocean_overview.is_some());
    assert_eq!(camera(&f), zoomed, "ocean-pan-left did not run");

    // Its own toggle closes it, through the keybind table.
    press(&mut f, KEY_F9, KeyState::Pressed);
    press(&mut f, KEY_F9, KeyState::Released);
    press(&mut f, KEY_SUPER, KeyState::Released);
    assert!(f.state.ocean_overview.is_none());
    assert_eq!(camera(&f), before);

    // Open again: pointer motion and a button never reach the client.
    open(&mut f);
    f.dispatch();
    f.state
        .process_input_event(InputEvent::<TestMouse>::PointerMotion {
            event: TestMotion(5.0, 3.0),
        });
    f.state
        .process_input_event(InputEvent::<TestMouse>::PointerButton {
            event: TestButton(BTN_LEFT, ButtonState::Pressed),
        });
    f.state
        .process_input_event(InputEvent::<TestMouse>::PointerButton {
            event: TestButton(BTN_LEFT, ButtonState::Released),
        });
    let events = f.dispatch();
    assert_eq!(
        crate::handlers::pointer_fixture::count(
            &events,
            crate::handlers::pointer_fixture::WL_POINTER,
            crate::handlers::pointer_fixture::WL_POINTER_BUTTON
        ),
        0,
        "{events:?}"
    );
    // The click landed on empty canvas or a window; either way it ended it.
    assert!(f.state.ocean_overview.is_none());

    // Escape through real input ends an open one and is not the client's.
    open(&mut f);
    press(&mut f, KEY_ESCAPE, KeyState::Pressed);
    press(&mut f, KEY_ESCAPE, KeyState::Released);
    assert!(f.state.ocean_overview.is_none());
    let keys = f
        .dispatch()
        .into_iter()
        .filter(|(object, opcode, _)| (*object, *opcode) == (KEYBOARD, WL_KEYBOARD_KEY))
        .count();
    assert_eq!(keys, 0);
}

#[test]
fn a_lock_beats_the_overview_and_the_overview_gives_way_to_a_region_pick() {
    if isolated(
        "TIDEWM_OCEAN_OV_LOCK_CHILD",
        "a_lock_beats_the_overview_and_the_overview_gives_way_to_a_region_pick",
    ) {
        return;
    }
    let (mut f, _) = Fixture::with_window();
    let _w = world(&mut f);
    let before = camera(&f);

    // A locked session refuses to open it.
    f.state.session_lock = crate::state::SessionLock::Locked;
    let reply = action(&mut f, "ocean-overview");
    assert_eq!(reply["ok"], false);
    assert!(reply["error"].as_str().unwrap().contains("locked"));
    f.state.session_lock = crate::state::SessionLock::Unlocked;

    // Locking an open one ends it on the next tick and puts the camera back.
    open(&mut f);
    f.state.session_lock = crate::state::SessionLock::Locked;
    press(&mut f, KEY_A, KeyState::Pressed);
    press(&mut f, KEY_A, KeyState::Released);
    assert_eq!(
        f.state.ocean_overview.as_ref().unwrap().query,
        "",
        "a locked key is the lock's, not the overview's"
    );
    f.state.tick_ocean_overview();
    assert!(f.state.ocean_overview.is_none());
    f.state.session_lock = crate::state::SessionLock::Unlocked;
    assert_eq!(camera(&f), before);

    // A running region pick keeps it from opening.
    assert!(f.state.begin_action_region_pick().is_ok());
    let reply = action(&mut f, "ocean-overview");
    assert_eq!(reply["ok"], false, "{reply}");
    assert!(f.state.ocean_overview.is_none());
}

#[test]
fn it_closes_cleanly_when_its_output_goes_or_the_engine_changes() {
    if isolated(
        "TIDEWM_OCEAN_OV_GONE_CHILD",
        "it_closes_cleanly_when_its_output_goes_or_the_engine_changes",
    ) {
        return;
    }
    let (mut f, _) = Fixture::with_window();
    let _w = world(&mut f);
    let before = camera(&f);

    // An engine switch puts the camera back first, so the migration reads
    // the camera the user left, not the zoomed-out one.
    open(&mut f);
    assert_eq!(action(&mut f, "engine:classic")["ok"], true);
    assert!(f.state.ocean_overview.is_none());
    assert_eq!(query(&mut f)["open"], false);
    assert_eq!(action(&mut f, "engine:ocean")["ok"], true);
    assert_eq!(
        f.state.spatial.ocean.camera_target(OUTPUT).zoom,
        1.0,
        "{before:?}"
    );

    // The output going away ends it without a camera to move.
    open(&mut f);
    let output = f.state.space.outputs().next().unwrap().clone();
    f.state.space.unmap_output(&output);
    f.state.tick_ocean_overview();
    assert!(f.state.ocean_overview.is_none());
}

#[test]
fn a_window_that_closes_while_open_hands_the_selection_on() {
    if isolated(
        "TIDEWM_OCEAN_OV_CLOSEWIN_CHILD",
        "a_window_that_closes_while_open_hands_the_selection_on",
    ) {
        return;
    }
    let (mut f, _) = Fixture::with_window();
    let w = world(&mut f);
    open(&mut f);
    assert_eq!(selected(&f), Some(w.terminal.clone()));
    f.state.spatial.ocean.remove(&w.terminal);
    f.state.tick_ocean_overview();
    let now = selected(&f).expect("another window is selected");
    assert_ne!(now, w.terminal);
    assert!(f.state.spatial.ocean.contains(&now));
}

#[test]
fn the_overview_block_has_documented_defaults() {
    let config = crate::config::OceanConfig::default();
    assert_eq!(config.overview.dim, 0.6);
    assert_eq!(config.overview.padding, 64);
}
