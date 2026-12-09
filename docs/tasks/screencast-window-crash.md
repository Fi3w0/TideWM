# Task: sharing a window kills TideWM (native 0.92.37)

Branch: `worktree-agent-a18a125e663e2abb3` (based on `test/integration-2026-12-02`, 0.92.38).

## Report

Sharing a kitty window from Discord (Vesktop) through the built-in picker dropped Fi3w0 to the
login screen, twice (2026-12-09 07:47:02 and 07:47:38).

## Cause

A window cast that negotiated DMA-BUF hit `unreachable!()` in `finish_capture_readback`
(`src/capture.rs:1115` in 0.92.37). `render_one_capture` handles a direct DMA-BUF completion for
output casts (render fence, then `done.send(true)`), but its window branch rendered into the
DMA-BUF and then always called the shared-memory readback, which has `unreachable!()` arms for
`PipewireDmabuf` and `WlrDmabuf`. The panic is on the main thread, so the process exits with 101.
Monitor casts take the other branch, which is why they were not affected.

## Evidence

- journald: `plasmalogin: Auth: plasmalogin-helper exited with 101` at 07:47:02 and 07:47:38
  (101 is Rust's panic exit code; the 07:45:21 exit 0 was the normal relog after the emerge).
  No coredump (a panic unwinds and exits, it does not abort). The session log was overwritten by
  the next login.
- Nested reproduction with the installed `/usr/bin/TideWM` 0.92.37: Mutter ScreenCast
  `RecordWindow` on a kitty window plus a scratch PipeWire consumer that negotiates DMA-BUF
  (NVIDIA block-linear modifier). TideWM died with
  `panicked at src/capture.rs:1115:57: internal error: entered unreachable code`, exit 101.
  Same cast with a shared-memory consumer works; monitor DMA-BUF works.

## Fix

- `src/capture/direct.rs` (new): `submit_direct_completion` (fence handling moved out of the output
  path, shared by output and window casts), `is_direct_dmabuf_completion`, `complete_dmabuf_capture`,
  `run_guarded`.
- Window branch submits direct DMA-BUF completions through the fence path.
- `finish_capture_readback` fails the capture with a warning instead of `unreachable!()` for DMA-BUF
  completions.
- Capture rendering runs under `run_guarded` (`catch_unwind`): a panic in one capture is logged and
  that capture dropped; the session survives.
- `screencast { dmabuf = true }` (default on, hot reload, next cast): off offers MemFd only. A
  failed allocation or 10 failed renders already fall back to MemFd (unchanged).
- `src/crash_log.rs`: panic hook appends time, version, thread, location, message and backtrace to
  `$XDG_STATE_HOME/tidewm/crash.log` (default `~/.local/state/tidewm/crash.log`, mode 0600, rotates
  to `crash.log.1` past 256 KiB). Release builds are stripped: frames are addresses, but the panic
  location and message are exact.

## Verified

- Nested, debug build of this branch: window DMA-BUF cast delivers 421/421 non-empty DmaBuf buffers
  and TideWM stays alive; monitor DMA-BUF 434/434; window MemFd works; with `dmabuf = false` the
  stream offers only the shared-memory format.
- Unit tests: config parse and default of `dmabuf`, `dmabuf_caps::offer` truth table,
  `run_guarded` and `panic_message`, crash-log path, report format, append and rotation.
- Gates: archcheck, fmt, test, clippy, release build (see the session report).

## Owed natively (Fi3w0)

1. Install, relog, share a kitty window from Vesktop; confirm no crash and that the stream is
   DMA-BUF (`tidectl screencasts`).
2. Resize the shared window mid-cast, close it mid-cast.
3. Monitor share through Discord and OBS still fine.
4. If a panic ever happens again: read `~/.local/state/tidewm/crash.log`.
5. Not tested anywhere: AMD/Intel, a real panic written by the hook end to end (unit-tested only).
