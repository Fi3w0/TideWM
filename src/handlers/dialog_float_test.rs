//! Real-protocol dialogs: a toplevel parented through an imported
//! `zxdg_foreign_v2` handle or marked modal by `xdg_dialog_v1` floats and
//! centers over its parent in every engine, while stale, unknown, revoked
//! and cyclic parents stay inert. Browser Picture-in-Picture floats too.
use super::engine_transition_test::{run_isolated_in, two_output_fixture};
use super::floating_placement_test::{string, Fixture};
use smithay::{
    reexports::wayland_server::{protocol::wl_surface::WlSurface, Resource},
    utils::{Logical, Rectangle},
    wayland::{
        compositor::with_states,
        shell::xdg::{dialog::ToplevelDialogHint, XdgToplevelSurfaceData},
    },
};

const ZXDG_EXPORTER_EXPORT_TOPLEVEL: u16 = 1;
const ZXDG_EXPORTED_DESTROY: u16 = 0;
const ZXDG_EXPORTED_HANDLE: u16 = 0;
const ZXDG_IMPORTER_IMPORT_TOPLEVEL: u16 = 1;
const ZXDG_IMPORTED_SET_PARENT_OF: u16 = 1;
const ZXDG_IMPORTED_DESTROYED: u16 = 0;
const XDG_WM_DIALOG_GET_XDG_DIALOG: u16 = 1;
const XDG_DIALOG_SET_MODAL: u16 = 1;
const XDG_TOPLEVEL_SET_TITLE: u16 = 2;

struct Globals {
    exporter: u32,
    importer: u32,
    wm_dialog: u32,
}

fn alloc(f: &mut Fixture) -> u32 {
    let id = f.next_id;
    f.next_id += 1;
    id
}

fn wire_string(body: &[u8]) -> String {
    let len = u32::from_ne_bytes(body[..4].try_into().unwrap()) as usize;
    String::from_utf8(body[4..4 + len - 1].to_vec()).unwrap()
}

/// Binds the exporter, importer and dialog globals through a fresh
/// registry, the way a toolkit does at startup.
fn bind_dialog_globals(f: &mut Fixture) -> Globals {
    let registry = alloc(f);
    f.request(1, 1, &[registry], &[]);
    let events = f.dispatch();
    let bind = |f: &mut Fixture, interface: &str| {
        let name = events
            .iter()
            .find_map(|(object, op, body)| {
                ((*object, *op) == (registry, 0) && wire_string(&body[4..]) == interface)
                    .then(|| u32::from_ne_bytes(body[..4].try_into().unwrap()))
            })
            .unwrap_or_else(|| panic!("{interface} is not advertised"));
        let id = alloc(f);
        let mut tail = string(interface);
        tail.extend_from_slice(&1u32.to_ne_bytes());
        tail.extend_from_slice(&id.to_ne_bytes());
        f.request(registry, 0, &[name], &tail);
        id
    };
    let globals = Globals {
        exporter: bind(f, "zxdg_exporter_v2"),
        importer: bind(f, "zxdg_importer_v2"),
        wm_dialog: bind(f, "xdg_wm_dialog_v1"),
    };
    f.dispatch();
    globals
}

/// Exports toplevel `surface_id`; returns the `zxdg_exported_v2` id and the
/// handle string the compositor sent for it.
fn export(f: &mut Fixture, g: &Globals, surface_id: u32) -> (u32, String) {
    let exported = alloc(f);
    f.request(
        g.exporter,
        ZXDG_EXPORTER_EXPORT_TOPLEVEL,
        &[exported, surface_id],
        &[],
    );
    let handle = f
        .dispatch()
        .into_iter()
        .find(|(object, op, _)| (*object, *op) == (exported, ZXDG_EXPORTED_HANDLE))
        .map(|(_, _, body)| wire_string(&body))
        .expect("export sends a handle");
    assert_eq!(handle.len(), 32);
    (exported, handle)
}

/// Imports `handle`; returns the `zxdg_imported_v2` id and whether the
/// compositor immediately declared it `destroyed` (an inert import).
fn import(f: &mut Fixture, g: &Globals, handle: &str) -> (u32, bool) {
    let imported = alloc(f);
    f.request(
        g.importer,
        ZXDG_IMPORTER_IMPORT_TOPLEVEL,
        &[imported],
        &string(handle),
    );
    let destroyed = f
        .dispatch()
        .iter()
        .any(|(object, op, _)| (*object, *op) == (imported, ZXDG_IMPORTED_DESTROYED));
    (imported, destroyed)
}

/// Every mapped toplevel is announced to the foreign-toplevel registry,
/// including Ocean windows outside the camera.
fn surface_of(f: &Fixture, id: u32) -> WlSurface {
    f.state
        .foreign_toplevels
        .keys()
        .find(|s| s.id().protocol_id() == id)
        .cloned()
        .unwrap()
}

fn floating_rect(f: &Fixture, surface: &WlSurface) -> Option<Rectangle<i32, Logical>> {
    f.state.spatial.ocean.floating_rect(surface).or_else(|| {
        f.state
            .spatial
            .workspaces
            .floating_workspace
            .get(surface)
            .map(|tag| tag.rect)
    })
}

fn is_tiled(f: &Fixture, surface: &WlSurface) -> bool {
    f.state.spatial.workspaces.layout.contains(surface) || f.state.spatial.ocean.is_tiled(surface)
}

/// The parent's on-screen rect, read independently of the placement code:
/// Ocean's canvas rect, or the Space geometry Classic and Scroll project.
fn parent_rect(f: &Fixture, surface: &WlSurface) -> Rectangle<i32, Logical> {
    if f.state.spatial.engine == crate::config::SpatialEngine::Ocean {
        f.state
            .spatial
            .ocean
            .world_rect(surface, f.state.config.gaps, f.state.config.bsp_split_bias)
            .unwrap()
    } else {
        let window = f
            .state
            .spatial
            .workspaces
            .layout
            .window_of(surface)
            .unwrap();
        f.state.space.element_geometry(&window).unwrap()
    }
}

/// Doubled center, so odd sizes compare exactly.
fn center2(rect: Rectangle<i32, Logical>) -> (i32, i32) {
    (2 * rect.loc.x + rect.size.w, 2 * rect.loc.y + rect.size.h)
}

fn assert_centered_over(dialog: Rectangle<i32, Logical>, parent: Rectangle<i32, Logical>) {
    let (dx, dy) = center2(dialog);
    let (px, py) = center2(parent);
    assert!(
        (dx - px).abs() <= 1 && (dy - py).abs() <= 1,
        "dialog {dialog:?} is not centered over parent {parent:?}"
    );
}

fn dialog_hint(surface: &WlSurface) -> ToplevelDialogHint {
    with_states(surface, |states| {
        states
            .data_map
            .get::<XdgToplevelSurfaceData>()
            .unwrap()
            .lock()
            .unwrap()
            .dialog_hint
    })
}

/// Shared by every engine: a portal-style child parented through an
/// imported handle floats centered over its parent on the parent's output,
/// and a Firefox Picture-in-Picture player floats.
fn imported_parent_and_pip(f: &mut Fixture, g: &Globals) -> (WlSurface, WlSurface) {
    let left = f.window("left", None, (400, 300));
    let parent_id = f.window("parent", None, (400, 300));
    let parent = surface_of(f, parent_id);
    assert!(is_tiled(f, &surface_of(f, left)));
    assert!(is_tiled(f, &parent));

    let (_, handle) = export(f, g, parent_id);
    let (imported, inert) = import(f, g, &handle);
    assert!(!inert, "a live export must import");
    // A portal parents its chooser before the first commit.
    let child_id = f.window_with("portal", None, (400, 300), |f, id| {
        f.request(imported, ZXDG_IMPORTED_SET_PARENT_OF, &[id], &[]);
    });
    let child = surface_of(f, child_id);
    assert_eq!(f.state.dialog_parent(&child), Some(parent.clone()));
    let rect = floating_rect(f, &child).expect("an imported-parent dialog floats");
    assert_centered_over(rect, parent_rect(f, &parent));
    assert_eq!(
        f.state.preferred_output_for_toplevel(&child),
        f.state.preferred_output_for_toplevel(&parent),
        "the dialog opens on its parent's output"
    );

    let pip = f.window_with("firefox", None, (480, 270), |f, id| {
        f.request(
            id + 2,
            XDG_TOPLEVEL_SET_TITLE,
            &[],
            &string("Picture-in-Picture"),
        );
    });
    assert!(
        floating_rect(f, &surface_of(f, pip)).is_some(),
        "Firefox Picture-in-Picture floats without a rule"
    );
    (parent, child)
}

const CONFIG: &str = r#"welcome_hint = false
water_effects = false
gaps = 8
animations {
 enabled = false
}
ocean {
 camera_animation_ms = 0
 placement = reef
}
rule {
 app_id = left
 output = A
}
rule {
 app_id = parent
 output = A
}
rule {
 app_id = forced-tile
 tile = true
}
rule {
 app_id = google-chrome
 tile = true
}
"#;

fn config(engine: &str) -> String {
    format!("engine = {engine}\n{CONFIG}")
}

#[test]
fn classic_dialogs_float_over_their_parent_and_bad_parents_stay_inert() {
    if run_isolated_in(
        module_path!(),
        "classic_dialogs_float_over_their_parent_and_bad_parents_stay_inert",
        &config("classic"),
        "classic dialogs checked",
    ) {
        return;
    }
    let mut f = two_output_fixture();
    let g = bind_dialog_globals(&mut f);
    let (parent, child) = imported_parent_and_pip(&mut f, &g);
    let parent_id = parent.id().protocol_id();

    // The parent sits in the right half of A, so centering over it differs
    // from centering on the output.
    let parent_geo = parent_rect(&f, &parent);
    assert!(parent_geo.loc.x > 300, "{parent_geo:?}");

    // xdg_dialog_v1 modal without a parent: floats, centered on the output.
    let modal_id = f.window_with("modal-tool", None, (300, 200), |f, id| {
        let dialog = alloc(f);
        f.request(
            g.wm_dialog,
            XDG_WM_DIALOG_GET_XDG_DIALOG,
            &[dialog, id + 2],
            &[],
        );
        f.request(dialog, XDG_DIALOG_SET_MODAL, &[], &[]);
    });
    let modal = surface_of(&f, modal_id);
    assert_eq!(dialog_hint(&modal), ToplevelDialogHint::Modal);
    assert_eq!(f.state.dialog_parent(&modal), None);
    let rect = floating_rect(&f, &modal).expect("a modal dialog floats");
    assert_eq!(center2(rect), (1200, 900), "{rect:?}");

    // A tile rule still wins over a real parent.
    let (_, handle) = export(&mut f, &g, parent_id);
    let (imported, _) = import(&mut f, &g, &handle);
    let forced = f.window_with("forced-tile", None, (400, 300), |f, id| {
        f.request(imported, ZXDG_IMPORTED_SET_PARENT_OF, &[id], &[]);
    });
    let forced = surface_of(&f, forced);
    assert_eq!(f.state.dialog_parent(&forced), Some(parent.clone()));
    assert!(is_tiled(&f, &forced));

    // Destroying the exported handle before the child maps revokes the
    // relationship: the child is an ordinary tiled window.
    let (exported, handle) = export(&mut f, &g, parent_id);
    let (imported, _) = import(&mut f, &g, &handle);
    let revoked = f.window_with("revoked", None, (400, 300), |f, id| {
        f.request(imported, ZXDG_IMPORTED_SET_PARENT_OF, &[id], &[]);
        f.request(exported, ZXDG_EXPORTED_DESTROY, &[], &[]);
    });
    let revoked = surface_of(&f, revoked);
    assert_eq!(f.state.dialog_parent(&revoked), None);
    assert!(is_tiled(&f, &revoked));

    // Unknown and oversized handles import as inert objects.
    let (unknown, inert) = import(&mut f, &g, "not-a-real-handle");
    assert!(inert);
    let (oversized, inert) = import(&mut f, &g, &format!("{handle}{}", "x".repeat(2000)));
    assert!(inert);
    let stray = f.window_with("stray", None, (400, 300), |f, id| {
        f.request(unknown, ZXDG_IMPORTED_SET_PARENT_OF, &[id], &[]);
        f.request(oversized, ZXDG_IMPORTED_SET_PARENT_OF, &[id], &[]);
    });
    let stray = surface_of(&f, stray);
    assert_eq!(f.state.dialog_parent(&stray), None);
    assert!(is_tiled(&f, &stray));

    // A handle whose toplevel was destroyed while the export object lived
    // on still imports, but the dead parent is ignored.
    let gone = f.window("gone", None, (300, 200));
    let (_, handle) = export(&mut f, &g, gone);
    f.request(gone + 2, 0, &[], &[]); // xdg_toplevel.destroy
    f.request(gone + 1, 0, &[], &[]); // xdg_surface.destroy
    f.request(gone, 0, &[], &[]); // wl_surface.destroy
    f.dispatch();
    let (imported, _) = import(&mut f, &g, &handle);
    let orphan = f.window_with("orphan", None, (400, 300), |f, id| {
        f.request(imported, ZXDG_IMPORTED_SET_PARENT_OF, &[id], &[]);
    });
    let orphan = surface_of(&f, orphan);
    assert_eq!(f.state.dialog_parent(&orphan), None);
    assert!(is_tiled(&f, &orphan));

    // Chromium's player floats too; a tile rule for the app wins.
    let chromium = f.window_with("org.chromium.Chromium", None, (480, 270), |f, id| {
        f.request(
            id + 2,
            XDG_TOPLEVEL_SET_TITLE,
            &[],
            &string("Picture in picture"),
        );
    });
    assert!(floating_rect(&f, &surface_of(&f, chromium)).is_some());
    let chrome = f.window_with("google-chrome", None, (480, 270), |f, id| {
        f.request(
            id + 2,
            XDG_TOPLEVEL_SET_TITLE,
            &[],
            &string("Picture in picture"),
        );
    });
    assert!(is_tiled(&f, &surface_of(&f, chrome)));

    // Parent cycles are refused: making the parent a child of its own
    // dialog is a protocol error and leaves the parent unparented.
    let (_, handle) = export(&mut f, &g, child.id().protocol_id());
    let (imported, _) = import(&mut f, &g, &handle);
    f.request(imported, ZXDG_IMPORTED_SET_PARENT_OF, &[parent_id], &[]);
    let events = f.dispatch_raw();
    assert!(
        events
            .iter()
            .any(|(object, op, _)| (*object, *op) == (1, 0)),
        "a parent cycle must be rejected"
    );
    assert_eq!(f.state.dialog_parent(&parent), None);
    println!("classic dialogs checked");
}

#[test]
fn scroll_dialogs_float_over_their_parent() {
    if run_isolated_in(
        module_path!(),
        "scroll_dialogs_float_over_their_parent",
        &config("scroll"),
        "scroll dialogs checked",
    ) {
        return;
    }
    let mut f = two_output_fixture();
    let g = bind_dialog_globals(&mut f);
    imported_parent_and_pip(&mut f, &g);
    println!("scroll dialogs checked");
}

#[test]
fn ocean_dialogs_float_over_their_parent() {
    if run_isolated_in(
        module_path!(),
        "ocean_dialogs_float_over_their_parent",
        &config("ocean"),
        "ocean dialogs checked",
    ) {
        return;
    }
    let mut f = two_output_fixture();
    let g = bind_dialog_globals(&mut f);
    imported_parent_and_pip(&mut f, &g);
    println!("ocean dialogs checked");
}
