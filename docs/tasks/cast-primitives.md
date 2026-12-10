# Dynamic cast target and cast-target rule

Opened 2026-12-10 (picked by Claude; Fi3w0 delegated the choice, "add more features while we wait"). Status: done on branch worktree-agent-a0cbed6ef758e09c7 (2 feat commits plus docs), native check pending.

Switch a live screencast to another window or monitor without restarting the stream (tidectl + bind actions), and a rule matcher for windows that are being cast so configs and shells can restyle them.

## Result

- `screencast-target <id> window <id>|focused` / `output <name>|focused` (bind, `tidectl screencast target`). Same PipeWire node; renegotiates on a size change; auto-renegotiates on window resize and modeset instead of ending the stream. `screencast-changed` event.
- `rule { is_cast_target }`: window casts only (like niri), re-evaluated on start, stop and retarget. No built-in badge.
- Not done (follow-up): clear target, Dynamic portal source, updating the D-Bus RecordedStream source, stream rate and portal Start size after retarget.
- Nested: MemFd and DMA-BUF probes, window to window, to output (1274x735 to 1375x900), toggle-fullscreen resize, block_capture blank. agy was out of quota, so Claude wrote the code.
