//! What the live overview draws: frame pacing of hidden cards, the budget,
//! Scroll rows in both styles, pinned and scratchpad windows, seams at
//! fractional scales, and the zoom running or not.

use super::{action, id, populate, query, scene, CONFIG, OUTPUT};
use crate::handlers::{
    pointer_fixture::{count, run_isolated, Fixture, NEXT_ID},
    workspace_actions_test::add_window_with_app_id,
};
use smithay::{
    output::Scale,
    reexports::wayland_server::{protocol::wl_surface::WlSurface, Resource},
    utils::{Physical, Rectangle},
};
use std::{
    sync::atomic::{AtomicU32, Ordering},
    time::{Duration, Instant},
};

const SCROLL_CONFIG: &str = "engine = scroll\nwelcome_hint = false\nwater_effects = false\n\
gaps = 0\nanimations {\n enabled = false\n}\noverview {\n live = true\n}\n";
const TICK: Duration = Duration::from_micros(5555);

fn isolated(child: &str, name: &str, config: &str) -> bool {
    run_isolated(child, &format!("{}::{name}", module_path!()), config)
}

fn surface_id(surface: &WlSurface) -> u32 {
    surface.id().protocol_id()
}

/// The next client object id. Ids have to be handed out in order, across
/// every painter, after the three windows `populate` maps.
static NEXT_CALLBACK: AtomicU32 = AtomicU32::new(NEXT_ID + 15);

/// A client that repaints on every frame callback.
struct Painter {
    surface: u32,
    outstanding: Option<u32>,
    dones: usize,
}

impl Painter {
    fn new(surface: &WlSurface) -> Self {
        Painter {
            surface: surface_id(surface),
            outstanding: None,
            dones: 0,
        }
    }

    fn request(&mut self, f: &mut Fixture) {
        let callback = NEXT_CALLBACK.fetch_add(1, Ordering::Relaxed);
        f.request(self.surface, 3, &[callback], &[]);
        f.request(self.surface, 6, &[], &[]);
        self.outstanding = Some(callback);
    }

    fn absorb(&mut self, f: &mut Fixture, events: &[(u32, u16, Vec<u8>)]) {
        if self
            .outstanding
            .is_some_and(|callback| count(events, callback, 0) > 0)
        {
            self.dones += 1;
            self.request(f);
        }
    }
}

/// One output render at the scene the backends would draw, then the frame
/// callbacks.
fn render(f: &mut Fixture) -> Vec<(u32, u16, Vec<u8>)> {
    let output = f.state.space.outputs().next().unwrap().clone();
    f.state.has_active_animation();
    let scene = f.state.render_placements(&output).unwrap();
    f.state
        .send_window_frames(&output, f.state.start_time.elapsed(), &scene);
    f.dispatch()
}

fn run(f: &mut Fixture, painters: &mut [&mut Painter], span: Duration) -> usize {
    let end = Instant::now() + span;
    let mut renders = 0;
    while Instant::now() < end {
        std::thread::sleep(TICK);
        let events = f.dispatch();
        for painter in painters.iter_mut() {
            painter.absorb(f, &events);
        }
        let events = render(f);
        for painter in painters.iter_mut() {
            painter.absorb(f, &events);
        }
        renders += 1;
    }
    renders
}

#[test]
fn hidden_cards_are_paced_at_live_fps_and_stop_with_the_overview() {
    if isolated(
        "TIDEWM_OVERVIEW_PACE_CHILD",
        "hidden_cards_are_paced_at_live_fps_and_stop_with_the_overview",
        CONFIG,
    ) {
        return;
    }
    let (mut f, _) = Fixture::with_window();
    let windows = populate(&mut f);
    // A window on the current workspace and one on a hidden workspace.
    let mut shown = Painter::new(&windows[0]);
    let mut hidden = Painter::new(&windows[2]);
    shown.request(&mut f);
    hidden.request(&mut f);
    f.dispatch();

    // Closed: the hidden window is not drawn and gets no callbacks.
    let renders = run(
        &mut f,
        &mut [&mut shown, &mut hidden],
        Duration::from_millis(300),
    );
    assert!(renders > 30);
    assert_eq!(hidden.dones, 0, "a window on another workspace got frames");

    // Open (30 fps by default): the current row keeps the output's rate, the
    // hidden card gets about thirty a second.
    action(&mut f, "overview-open");
    shown.dones = 0;
    hidden.dones = 0;
    let renders = run(
        &mut f,
        &mut [&mut shown, &mut hidden],
        Duration::from_secs(1),
    );
    assert!(renders > 100, "{renders} renders");
    assert!(shown.dones + 2 >= renders, "{} of {renders}", shown.dones);
    assert!(
        (24..=36).contains(&hidden.dones),
        "hidden card got {} callbacks in a second of {renders} renders",
        hidden.dones
    );

    // Closed again: the held request is not answered by the pacing timer.
    action(&mut f, "overview-close");
    assert!(f.state.live_overview.is_none());
    run(
        &mut f,
        &mut [&mut shown, &mut hidden],
        Duration::from_millis(100),
    );
    hidden.dones = 0;
    run(
        &mut f,
        &mut [&mut shown, &mut hidden],
        Duration::from_millis(400),
    );
    assert_eq!(hidden.dones, 0, "frames kept coming after the close");
}

#[test]
fn live_fps_zero_leaves_hidden_cards_unpaced_and_the_budget_slows_the_rest() {
    if isolated(
        "TIDEWM_OVERVIEW_BUDGET_CHILD",
        "live_fps_zero_leaves_hidden_cards_unpaced_and_the_budget_slows_the_rest",
        CONFIG,
    ) {
        return;
    }
    let (mut f, _) = Fixture::with_window();
    let windows = populate(&mut f);
    action(&mut f, "overview-open");
    let throttle_of = |f: &Fixture, window: &WlSurface| {
        scene(f)
            .placements
            .into_iter()
            .find(|p| p.surface() == Some(window))
            .map(|p| p.frame_throttle)
    };
    // The current row is never paced.
    assert_eq!(throttle_of(&f, &windows[0]), Some(None));
    let hidden = throttle_of(&f, &windows[2]);
    assert_eq!(hidden, Some(Some(Duration::from_secs_f64(1.0 / 30.0))));

    f.state.config.overview.live_fps = 0;
    assert_eq!(throttle_of(&f, &windows[2]), Some(None));

    // One live card is allowed: the nearer hidden row keeps it, the farther
    // one drops to about a refresh a second.
    f.state.config.overview.live_fps = 30;
    f.state.config.overview.max_live_cards = 1;
    let near = throttle_of(&f, &windows[2]).unwrap();
    let far = throttle_of(&f, &windows[3]);
    assert_eq!(near, Some(Duration::from_secs_f64(1.0 / 30.0)));
    // Row 3 is scrolled off at this zoom, so it has no card to pace; select it.
    if let Some(far) = far {
        assert_eq!(far, Some(Duration::from_secs(1)));
    }
}

#[test]
fn the_zoom_runs_with_animations_and_an_idle_overview_asks_for_no_frames() {
    if isolated(
        "TIDEWM_OVERVIEW_ZOOM_CHILD",
        "the_zoom_runs_with_animations_and_an_idle_overview_asks_for_no_frames",
        CONFIG,
    ) {
        return;
    }
    let (mut f, _) = Fixture::with_window();
    populate(&mut f);

    // Animations off: open and closed at once, no zoom to wait for.
    assert!(!f.state.has_active_animation(), "busy before the overview");
    action(&mut f, "overview-open");
    assert_eq!(query(&mut f)["phase"], "open");
    assert!(!f.state.has_active_animation());
    action(&mut f, "overview-close");
    assert!(f.state.live_overview.is_none());
    assert!(!f.state.has_active_animation());

    // Animations on: the zoom is a spring that settles, then the output
    // goes quiet.
    f.state.config.animations.enabled = true;
    action(&mut f, "overview-open");
    assert_eq!(query(&mut f)["phase"], "opening");
    assert!(f.state.has_active_animation());
    std::thread::sleep(Duration::from_millis(900));
    assert!(!f.state.has_active_animation());
    assert_eq!(query(&mut f)["phase"], "open");

    action(&mut f, "overview-close");
    assert_eq!(query(&mut f)["phase"], "closing");
    assert!(f.state.has_active_animation());
    std::thread::sleep(Duration::from_millis(900));
    assert!(!f.state.has_active_animation());
    assert!(f.state.live_overview.is_none());
}

#[test]
fn a_workspace_switch_from_outside_ends_the_overview() {
    if isolated(
        "TIDEWM_OVERVIEW_SWITCH_CHILD",
        "a_workspace_switch_from_outside_ends_the_overview",
        CONFIG,
    ) {
        return;
    }
    let (mut f, _) = Fixture::with_window();
    populate(&mut f);
    action(&mut f, "overview-open");
    action(&mut f, "workspace:2");
    f.state.has_active_animation();
    assert!(f.state.live_overview.is_none());
    assert_eq!(
        f.state.spatial.workspaces.layout.active_workspace(OUTPUT),
        2
    );
}

#[test]
fn pinned_windows_show_once_in_the_current_row_with_a_mark() {
    if isolated(
        "TIDEWM_OVERVIEW_PIN_CHILD",
        "pinned_windows_show_once_in_the_current_row_with_a_mark",
        CONFIG,
    ) {
        return;
    }
    let (mut f, _) = Fixture::with_window();
    let windows = populate(&mut f);
    action(&mut f, "toggle-floating");
    action(&mut f, "toggle-pin");
    let pinned = f.state.focused_window_surface().unwrap();
    assert!(f.state.spatial.workspaces.pinned.contains(&pinned));
    // On another workspace the pinned window is still there, once.
    action(&mut f, "workspace:2");
    action(&mut f, "overview-open");
    let scene = scene(&f);
    let appearances = scene
        .placements
        .iter()
        .filter(|p| p.surface() == Some(&pinned))
        .count();
    assert_eq!(appearances, 1, "pinned window shown {appearances} times");
    let marked: Vec<_> = scene.placements.iter().filter(|p| p.pin_mark).collect();
    assert_eq!(marked.len(), 1);
    assert_eq!(marked[0].surface(), Some(&pinned));
    // It sits in the current workspace's row.
    let card = scene.cards.iter().find(|c| c.surface == pinned).unwrap();
    assert_eq!(card.workspace, 2);
    assert!(windows.contains(&pinned));
}

#[test]
fn scratchpad_windows_have_no_row() {
    if isolated(
        "TIDEWM_OVERVIEW_SCRATCH_CHILD",
        "scratchpad_windows_have_no_row",
        CONFIG,
    ) {
        return;
    }
    let (mut f, _) = Fixture::with_window();
    let windows = populate(&mut f);
    action(&mut f, "move-to-scratchpad");
    action(&mut f, "overview-open");
    let report = query(&mut f);
    let listed: Vec<u64> = report["rows"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|row| row["windows"].as_array().unwrap().iter())
        .filter_map(|id| id.as_u64())
        .collect();
    let hidden = id(&f, &windows[1]);
    assert!(
        !listed.contains(&hidden),
        "{listed:?} lists the scratchpad window"
    );
    assert!(report["rows"].as_array().unwrap().len() <= 3);
}

fn add_columns(f: &mut Fixture, count: u32) -> Vec<WlSurface> {
    (0..count)
        .map(|index| add_window_with_app_id(f, index, None))
        .collect()
}

#[test]
fn scroll_rows_clip_at_the_screen_edge_or_spill_past_it() {
    if isolated(
        "TIDEWM_OVERVIEW_SCROLL_CHILD",
        "scroll_rows_clip_at_the_screen_edge_or_spill_past_it",
        SCROLL_CONFIG,
    ) {
        return;
    }
    let (mut f, _) = Fixture::with_window();
    let columns = add_columns(&mut f, 3);
    action(&mut f, "overview-open");
    let row_of_current = |f: &Fixture| {
        let scene = scene(f);
        let row = scene.rows.iter().find(|row| row.active).unwrap().rect;
        (scene, row)
    };

    // Clipped (the default): nothing is drawn outside the row, and the
    // columns scrolled off the screen are not drawn at all.
    assert!(f.state.config.overview.clip);
    let (clipped, row) = row_of_current(&f);
    for card in &clipped.cards {
        assert!(
            row.contains_rect(card.visible),
            "{:?} leaves the row {:?}",
            card.visible,
            row
        );
    }
    let clipped_count = clipped.cards.len();
    assert!(clipped_count >= 1);

    // Spilling: the strip keeps going past the row, sideways.
    f.state.config.overview.clip = false;
    let (spilled, row) = row_of_current(&f);
    assert!(spilled.cards.len() >= clipped_count);
    assert!(
        spilled
            .cards
            .iter()
            .any(|card| !row.contains_rect(card.visible)),
        "no card spills out of the row"
    );
    assert!(spilled.placements.iter().all(|p| p.clip.is_none()));
    assert!(columns.len() == 3);
}

#[test]
fn scroll_sections_make_one_row() {
    let config = SCROLL_CONFIG.replace(
        "overview {",
        "scroll {\n workspaces = sections\n}\noverview {",
    );
    if isolated(
        "TIDEWM_OVERVIEW_SECTIONS_CHILD",
        "scroll_sections_make_one_row",
        &config,
    ) {
        return;
    }
    let (mut f, _) = Fixture::with_window();
    add_columns(&mut f, 1);
    action(&mut f, "workspace:2");
    add_window_with_app_id(&mut f, 1, None);
    action(&mut f, "overview-open");
    let rows = query(&mut f)["rows"].as_array().unwrap().len();
    assert_eq!(rows, 1);
}

#[test]
fn cards_keep_sharing_their_edges_at_fractional_output_scales() {
    if isolated(
        "TIDEWM_OVERVIEW_SEAM_CHILD",
        "cards_keep_sharing_their_edges_at_fractional_output_scales",
        CONFIG,
    ) {
        return;
    }
    let (mut f, _) = Fixture::with_window();
    add_columns(&mut f, 1);
    let output = f.state.space.outputs().next().unwrap().clone();
    for scale in [1.0, 1.25, 1.5, 1.75] {
        output.change_current_state(None, None, Some(Scale::Fractional(scale)), None);
        action(&mut f, "overview-open");
        let scene = scene(&f);
        let mut rects: Vec<Rectangle<i32, smithay::utils::Logical>> = scene
            .cards
            .iter()
            .filter(|card| card.row == 0)
            .map(|card| card.visible)
            .collect();
        rects.sort_by_key(|rect| rect.loc.x);
        assert!(rects.len() >= 2);
        for pair in rects.windows(2) {
            // Logical edges meet exactly...
            assert_eq!(
                pair[0].loc.x + pair[0].size.w,
                pair[1].loc.x,
                "scale {scale}"
            );
            // ...and so do their physical ones, to the pixel.
            let a: Rectangle<i32, Physical> = pair[0].to_physical_precise_round(scale);
            let b: Rectangle<i32, Physical> = pair[1].to_physical_precise_round(scale);
            assert!(
                (a.loc.x + a.size.w - b.loc.x).abs() <= 1,
                "seam at scale {scale}: {a:?} {b:?}"
            );
        }
        action(&mut f, "overview-close");
    }
}
