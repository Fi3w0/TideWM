use super::*;

fn parsed(input: &str) -> Option<String> {
    parse_action(input).map(|action| format!("{action:?}"))
}

#[test]
fn parse_action_accepts_every_simple_name() {
    let cases: &[(&str, &str)] = &[
        ("center-column", "Column(Center)"),
        ("consume-into-column", "Column(ConsumeInto)"),
        (
            "consume-or-expel-left",
            "Column(ConsumeOrExpel { forward: false })",
        ),
        (
            "consume-or-expel-right",
            "Column(ConsumeOrExpel { forward: true })",
        ),
        ("cycle-focus", "CycleFocus"),
        ("cycle-tab-next", "CycleTabForward"),
        ("cycle-tab-prev", "CycleTabBackward"),
        ("depth-cancel", "DepthCancel"),
        ("depth-down", "DepthDown"),
        ("depth-next", "DepthNext"),
        ("depth-prev", "DepthPrevious"),
        ("depth-select", "DepthSelect"),
        ("depth-up", "DepthUp"),
        ("dive", "Dive"),
        ("expand-column", "Column(Expand)"),
        ("expel-from-column", "Column(Expel)"),
        ("focus-column-first", "Column(FocusEnd { last: false })"),
        ("focus-column-last", "Column(FocusEnd { last: true })"),
        (
            "focus-column-left-or-last",
            "Column(FocusWrap { forward: false })",
        ),
        (
            "focus-column-right-or-first",
            "Column(FocusWrap { forward: true })",
        ),
        ("focus-down", "FocusDirection(Down)"),
        ("focus-left", "FocusDirection(Left)"),
        ("focus-right", "FocusDirection(Right)"),
        ("focus-up", "FocusDirection(Up)"),
        ("focus-urgent", "FocusUrgent"),
        ("focus-window-bottom", "Column(FocusRowEnd { last: true })"),
        ("focus-window-top", "Column(FocusRowEnd { last: false })"),
        ("group-down", "GroupDirection(Down)"),
        ("group-left", "GroupDirection(Left)"),
        ("group-right", "GroupDirection(Right)"),
        ("group-up", "GroupDirection(Up)"),
        ("lower-window", "LowerWindow"),
        ("master-grow", "GrowMaster"),
        ("master-shrink", "ShrinkMaster"),
        ("maximize-column", "Column(Maximize)"),
        ("move-column-first", "Column(MoveToEnd { last: false })"),
        ("move-column-last", "Column(MoveToEnd { last: true })"),
        ("move-to-scratchpad", "MoveToScratchpad(None)"),
        ("ocean-center-focused", "OceanCenterFocused"),
        ("ocean-dredge-window", "OceanDredgeWindow"),
        ("ocean-overview", "OceanOverview"),
        ("ocean-fit-all", "OceanFitAll"),
        ("ocean-frame-window", "OceanFrameWindow"),
        ("ocean-pan-down", "OceanPan(Down)"),
        ("ocean-pan-left", "OceanPan(Left)"),
        ("ocean-pan-right", "OceanPan(Right)"),
        ("ocean-pan-up", "OceanPan(Up)"),
        ("ocean-surface-window", "OceanSurfaceWindow"),
        ("ocean-zoom-in", "OceanZoomIn"),
        ("ocean-zoom-out", "OceanZoomOut"),
        ("ocean-zoom-reset", "OceanZoomReset"),
        ("quit", "Quit"),
        ("raise-window", "RaiseWindow"),
        ("resize-down", "Resize(Down)"),
        ("resize-left", "Resize(Left)"),
        ("resize-right", "Resize(Right)"),
        ("resize-to-monitor", "ResizeToMonitor"),
        ("resize-up", "Resize(Up)"),
        ("sink-window", "SinkWindow"),
        ("spawn-terminal", "SpawnTerminal"),
        ("swap-down", "SwapDirection(Down)"),
        ("swap-left", "SwapDirection(Left)"),
        ("swap-right", "SwapDirection(Right)"),
        ("swap-up", "SwapDirection(Up)"),
        ("switch-preset-height", "Column(SwitchPresetHeight)"),
        ("switch-preset-width", "Column(SwitchPresetWidth)"),
        ("switch-preset-width-back", "Column(SwitchPresetWidthBack)"),
        ("toggle-dpms", "ToggleDpms"),
        ("toggle-float-ambient", "ToggleFloatAmbient"),
        ("toggle-float-anchor", "ToggleFloatAnchor"),
        ("toggle-pseudo-tile", "TogglePseudoTile"),
        ("ungroup", "Ungroup"),
    ];

    for (input, expected) in cases {
        assert_eq!(
            parsed(input).as_deref(),
            Some(*expected),
            "parse_action({input:?})"
        );
    }
}

#[test]
fn parse_action_keeps_named_action_aliases_equal() {
    for (alias, canonical) in [
        ("depth-previous", "depth-prev"),
        ("toggle-maximize", "toggle-border-fullscreen"),
        ("dredge-window", "ocean-dredge-window"),
        ("surface-window", "ocean-surface-window"),
        ("focus-workspace-up", "workspace-up"),
        ("focus-workspace-down", "workspace-down"),
        ("switch-layout:previous", "switch-layout:prev"),
    ] {
        let expected = parsed(canonical)
            .unwrap_or_else(|| panic!("parse_action({canonical:?}) returned None"));
        assert_eq!(
            parsed(alias).as_deref(),
            Some(expected.as_str()),
            "parse_action({alias:?}) should equal parse_action({canonical:?})"
        );
    }
}

#[test]
fn parse_action_parses_workspace_argument_forms() {
    assert_eq!(
        parsed("workspace:3").as_deref(),
        Some("SwitchWorkspace(Number(3))")
    );
    assert_eq!(
        parsed("workspace:web").as_deref(),
        Some("SwitchWorkspace(Name(\"web\"))")
    );
    assert_eq!(
        parsed("workspace-on:DP-1:2").as_deref(),
        Some("SwitchWorkspaceOn(\"DP-1\", Number(2))")
    );
    assert_eq!(parsed("workspace-on:DP-1"), None);
    assert_eq!(parsed("workspace-on::2"), None);
    assert_eq!(
        parsed("move-to-workspace:5").as_deref(),
        Some("MoveToWorkspace(Number(5))")
    );
    assert_eq!(
        parsed("move-column-to-workspace:5").as_deref(),
        Some("MoveColumnToWorkspace(Number(5))")
    );
    assert_eq!(
        parsed("swap-workspaces:DP-2").as_deref(),
        Some("SwapWorkspacesWithOutput(\"DP-2\")")
    );
}

#[test]
fn parse_action_parses_layout_engine_and_snap_names() {
    for (input, expected) in [
        ("layout:bsp", "SetLayout(Bsp)"),
        ("layout:master", "SetLayout(Master)"),
        ("layout:cascade", "SetLayout(Cascade)"),
        ("layout:floating", "SetLayout(Floating)"),
        ("engine:classic", "SetEngine(Classic)"),
        ("engine:ocean", "SetEngine(Ocean)"),
        ("engine:scroll", "SetEngine(Scroll)"),
        ("snap:left", "Snap(Left)"),
        ("snap:top-left", "Snap(TopLeft)"),
    ] {
        assert_eq!(
            parsed(input).as_deref(),
            Some(expected),
            "parse_action({input:?})"
        );
    }
    assert_eq!(parsed("layout:nonsense"), None);
    assert_eq!(parsed("engine:other"), None);
    assert_eq!(parsed("snap:nope"), None);
}

#[test]
fn parse_action_parses_named_app_and_tag_actions() {
    assert_eq!(parsed("mode:nav").as_deref(), Some("EnterMode(\"nav\")"));
    assert_eq!(
        parsed("ocean-bookmark:home").as_deref(),
        Some("OceanBookmark(\"home\")")
    );
    assert_eq!(parsed("ocean-bookmark:"), None);
    assert_eq!(parsed("ocean-bookmark:  "), None);
    assert_eq!(
        parsed("focus-app:firefox").as_deref(),
        Some("FocusApp(\"firefox\")")
    );
    assert_eq!(parsed("focus-app:"), None);
    for (input, expected) in [
        ("close-app:x", "CloseApp(\"x\")"),
        ("tag-window:x", "TagWindow(\"x\")"),
        ("untag-window:x", "UntagWindow(\"x\")"),
        ("toggle-tag:x", "ToggleTag(\"x\")"),
    ] {
        assert_eq!(
            parsed(input).as_deref(),
            Some(expected),
            "parse_action({input:?})"
        );
    }
    for input in ["close-app:", "tag-window:", "untag-window:", "toggle-tag:"] {
        assert_eq!(parsed(input), None, "parse_action({input:?})");
    }
}

#[test]
fn parse_action_parses_numeric_window_and_index_arguments() {
    assert_eq!(parsed("focus-window:0"), None);
    assert_eq!(parsed("focus-window:-1"), None);
    assert_eq!(parsed("focus-window:abc"), None);
    assert_eq!(
        parsed("focus-window:18446744073709551615").as_deref(),
        Some("FocusWindow(18446744073709551615)")
    );
    assert_eq!(parsed("focus-window:18446744073709551616"), None);

    assert_eq!(parsed("move-column-to-index:0"), None);
    assert_eq!(
        parsed("move-column-to-index:1").as_deref(),
        Some("Column(MoveToIndex(1))")
    );
    assert_eq!(parsed("move-column-to-index:abc"), None);
}

#[test]
fn parse_action_parses_column_width_changes() {
    for (input, expected) in [
        (
            "set-column-width:50%",
            "Column(SetWidth(Percent { hundredths: 5000, relative: false }))",
        ),
        (
            "set-column-width:+10%",
            "Column(SetWidth(Percent { hundredths: 1000, relative: true }))",
        ),
        (
            "set-column-width:-5%",
            "Column(SetWidth(Percent { hundredths: -500, relative: true }))",
        ),
        (
            "set-column-width:800",
            "Column(SetWidth(Pixels { pixels: 800, relative: false }))",
        ),
        (
            "set-column-width:-0",
            "Column(SetWidth(Pixels { pixels: 0, relative: true }))",
        ),
    ] {
        assert_eq!(
            parsed(input).as_deref(),
            Some(expected),
            "parse_action({input:?})"
        );
    }
    for input in [
        "set-column-width:0%",
        "set-column-width:0",
        "set-column-width:1e3",
        "set-column-width:",
    ] {
        assert_eq!(parsed(input), None, "parse_action({input:?})");
    }
}

#[test]
fn parse_action_parses_window_height_changes() {
    for (input, expected) in [
        (
            "set-window-height:50%",
            "Column(SetHeight(Percent { hundredths: 5000, relative: false }))",
        ),
        (
            "set-window-height:+10%",
            "Column(SetHeight(Percent { hundredths: 1000, relative: true }))",
        ),
        (
            "set-window-height:-5%",
            "Column(SetHeight(Percent { hundredths: -500, relative: true }))",
        ),
        (
            "set-window-height:800",
            "Column(SetHeight(Pixels { pixels: 800, relative: false }))",
        ),
        (
            "set-window-height:-0",
            "Column(SetHeight(Pixels { pixels: 0, relative: true }))",
        ),
    ] {
        assert_eq!(
            parsed(input).as_deref(),
            Some(expected),
            "parse_action({input:?})"
        );
    }
    for input in [
        "set-window-height:0%",
        "set-window-height:0",
        "set-window-height:1e3",
        "set-window-height:",
    ] {
        assert_eq!(parsed(input), None, "parse_action({input:?})");
    }
}

#[test]
fn parse_action_bounds_scratchpad_names() {
    assert_eq!(
        parsed("toggle-scratchpad").as_deref(),
        Some("ToggleScratchpad(None)")
    );
    assert_eq!(
        parsed("toggle-scratchpad:").as_deref(),
        Some("ToggleScratchpad(None)")
    );
    assert_eq!(
        parsed("move-to-scratchpad").as_deref(),
        Some("MoveToScratchpad(None)")
    );
    assert_eq!(
        parsed("move-to-scratchpad:").as_deref(),
        Some("MoveToScratchpad(None)")
    );

    let longest = "a".repeat(64);
    assert_eq!(
        parsed(&format!("toggle-scratchpad:{longest}")),
        Some(format!("ToggleScratchpad(Some({longest:?}))"))
    );
    assert_eq!(
        parsed(&format!("move-to-scratchpad:{longest}")),
        Some(format!("MoveToScratchpad(Some({longest:?}))"))
    );

    let too_long = "a".repeat(65);
    assert_eq!(parsed(&format!("toggle-scratchpad:{too_long}")), None);
    assert_eq!(parsed(&format!("move-to-scratchpad:{too_long}")), None);
    assert_eq!(parsed("toggle-scratchpad:bad\nname"), None);
    assert_eq!(parsed("move-to-scratchpad:bad\nname"), None);
}

#[test]
fn parse_action_parses_monitor_actions_and_trims_names() {
    assert_eq!(
        parsed("focus-monitor-left").as_deref(),
        Some("FocusMonitor(Left)")
    );
    assert_eq!(
        parsed("focus-monitor:DP-1").as_deref(),
        Some("FocusMonitorNamed(\"DP-1\")")
    );
    assert_eq!(
        parsed("focus-monitor: DP-1 ").as_deref(),
        Some("FocusMonitorNamed(\"DP-1\")")
    );
    assert_eq!(parsed("focus-monitor:"), None);
    assert_eq!(
        parsed("move-window-to-monitor:DP-1").as_deref(),
        Some("MoveWindowToMonitorNamed(\"DP-1\")")
    );
    assert_eq!(
        parsed("move-column-to-monitor:DP-1").as_deref(),
        Some("MoveColumnToMonitorNamed(\"DP-1\")")
    );
    assert_eq!(
        parsed("move-workspace-to-monitor:DP-1").as_deref(),
        Some("MoveWorkspaceToMonitorNamed(\"DP-1\")")
    );
}

#[test]
fn parse_action_parses_virtual_output_actions() {
    assert_eq!(
        parsed("create-virtual-output:1920x1080").as_deref(),
        Some("CreateVirtualOutput { name: None, width: 1920, height: 1080, refresh_mhz: None }")
    );
    assert_eq!(
        parsed("create-virtual-output:TV:1920x1080@59.94").as_deref(),
        Some(
            "CreateVirtualOutput { name: Some(\"TV\"), width: 1920, height: 1080, \
             refresh_mhz: Some(59940) }"
        )
    );
    assert_eq!(parsed("create-virtual-output:TV:0x1080"), None);
    assert_eq!(parsed("create-virtual-output:bad name:1920x1080"), None);
    assert_eq!(
        parsed("remove-virtual-output:TV").as_deref(),
        Some("RemoveVirtualOutput(\"TV\")")
    );
    assert_eq!(parsed("remove-virtual-output:"), None);
}

#[test]
fn parse_action_parses_mirror_actions() {
    assert_eq!(
        parsed("mirror-output:HDMI-A-2:DP-4").as_deref(),
        Some("MirrorOutput { target: \"HDMI-A-2\", source: \"DP-4\" }")
    );
    assert_eq!(
        parsed("mirror-output: HDMI-A-2 : Acme Panel SN1 ").as_deref(),
        Some("MirrorOutput { target: \"HDMI-A-2\", source: \"Acme Panel SN1\" }")
    );
    assert_eq!(parsed("mirror-output:HDMI-A-2"), None);
    assert_eq!(parsed("mirror-output::DP-4"), None);
    assert_eq!(parsed("mirror-output:HDMI-A-2:"), None);
    assert_eq!(parsed("mirror-output:HDMI-A-2:DP\n4"), None);
    let long = "x".repeat(129);
    assert_eq!(parsed(&format!("mirror-output:{long}:DP-4")), None);
    assert_eq!(
        parsed("unmirror-output:HDMI-A-2").as_deref(),
        Some("UnmirrorOutput(\"HDMI-A-2\")")
    );
    assert_eq!(parsed("unmirror-output:"), None);
}

#[test]
fn parse_action_parses_config_and_layout_switches() {
    assert_eq!(
        parsed("load-config-file:/tmp/x.wave").as_deref(),
        Some("LoadConfigFile(\"/tmp/x.wave\")")
    );
    assert_eq!(
        parsed("load-config-file: /tmp/x.wave ").as_deref(),
        Some("LoadConfigFile(\"/tmp/x.wave\")")
    );
    assert_eq!(parsed("load-config-file:"), None);

    for (input, expected) in [
        ("switch-layout", "SwitchLayout(Next)"),
        ("switch-layout:next", "SwitchLayout(Next)"),
        ("switch-layout:prev", "SwitchLayout(Previous)"),
        ("switch-layout:previous", "SwitchLayout(Previous)"),
        ("switch-layout:2", "SwitchLayout(Index(2))"),
        ("switch-layout:ru", "SwitchLayout(Name(\"ru\"))"),
    ] {
        assert_eq!(
            parsed(input).as_deref(),
            Some(expected),
            "parse_action({input:?})"
        );
    }
    assert_eq!(parsed("switch-layout:"), None);
}

#[test]
fn parse_action_rejects_invalid_input_forms() {
    for input in ["", " ", "unknown-action", "CLOSE-WINDOW"] {
        assert_eq!(parsed(input), None, "parse_action({input:?})");
    }
}
