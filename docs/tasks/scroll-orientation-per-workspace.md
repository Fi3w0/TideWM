# Scroll orientation per workspace

Branch `worktree-agent-ad2d5307f5de1605e` off `test/integration-2026-12-02` (0.92.42). No version bump.

## Goal

`workspace_rule { workspace = N  orientation = horizontal|vertical }` overrides the global
`scroll { orientation }` for workspace N on every output. Effective orientation is
rule value, else global.

## Decisions

- Resolution is one pure function in `src/tide_core/scroll.rs` (`resolve_orientation`).
  `Config::scroll_orientation(workspace)` and `Layouts::scroll_orientation(workspace)` both use it.
- `scroll { workspaces = sections }` lays all of a monitor's workspaces in one strip, so one axis
  must serve them all: rules are ignored there (global orientation) and a config warning says so.
  Scratchpad workspaces stay separate and honour their rule.
- Moving windows between workspaces needs no conversion: a strip is an ordered list of columns, the
  axis is only applied when laying out.
- Anchored strip floaters moved across workspaces with different axes drop their strip shift.
- IPC: `outputs[].scroll.orientation` reports the active workspace's effective value
  (`configured_orientation` keeps the global one); `workspaces[].scroll_orientation` is new
  (Scroll engine only).

## Checks

Unit tests for precedence, mixed workspaces on one and two outputs, window moves between
orientations, reload changes; gates; nested run with ws 2 vertical.
