# Raise the open-file limit

Branch `wip/nofile` from the test line at 4270b61 (0.92.73).

## Goal

Native bug (2026-12-10, 0.92.73): with about 100 kitty clients TideWM hit
EMFILE ("Too many open files (os error 24)"). Its soft `RLIMIT_NOFILE` was
1024 (hard 524288) and nothing in `src/` raised it. Results in
`wayland-session.log` around 20:14:49Z: failed explicit-sync acquire fence
blockers, failed IPC accepts, `eglCreateImageKHR` dmabuf failures, 19 clients
disconnected with "file descriptor expected", and the shell and mpvpaper lost
their Wayland connections.

## Findings

- References: niri raises the soft limit to the hard limit at startup and
  restores the original in children (`store_and_increase_nofile_rlimit` and
  the pre-exec restore in `src/utils/spawning.rs`, called from `main.rs`).
  Hyprland and KWin also raise the soft limit to the hard limit at startup
  (Hyprland in `main.cpp`, KWin through systemd's `LimitNOFILE` and its own
  startup code); sway leaves it to the session. Restoring in children is
  niri's reason: `select()`-based programs break with a huge soft limit.
- Every program TideWM spawns already goes through `child_command` in
  `src/main.rs` (config `spawn`, `Action::Spawn`, xwayland-satellite,
  `chooser_cmd`, the X11 overlay observer, the X11 settings helper, the
  session environment tasks). The one exception was `fc-match` in
  `visual/font_fallback.rs`, which used `Command::new` directly; it now uses
  `child_command` too. `tidectl` is a separate process and not a TideWM
  child; the chooser it launches inherits tidectl's own limit.
- A hard limit of infinity or 2^30 (some container runtimes) would make the
  raised soft limit expensive for children and per-process tables, so the
  target is capped at 1048576 (the kernel default `fs.nr_open`).

## What changed

- New `src/fd_limit.rs`: `raise_and_log` at startup (after tracing, before
  the event loop and any thread), fail soft with a warning. The original
  limits live in atomics; `restore_on_exec` adds a second `pre_exec` hook to
  `child_command` that calls `setrlimit` with them (atomic loads and one
  syscall, async-signal-safe). Pure helpers: `raise_target`,
  `usage_percent`, `is_fd_exhaustion`, `WarnLimiter`.
- EMFILE/ENFILE on the IPC accept, on `insert_client` for a new Wayland
  client, and on explicit-sync fence creation now logs one warning per 10
  seconds with the open count, soft and hard limit, and a count of failures
  since the last line. Other errors keep their old messages.
- `AcceptGuard` (`tide_core/state/accept_guard.rs`) wraps Smithay's
  `ListeningSocketSource`. Found in the nested test with a hard limit of 150:
  the source returns the `accept` error from its callback and calloop then
  ends the event loop, so EMFILE on a new client can take the compositor
  down. The guard turns EMFILE/ENFILE into the rate-limited warning and
  keeps the loop running (the connection stays queued and is retried).
- `tidectl perf`: `fds {open, soft_limit, hard_limit}` in `--json` and an
  `open fds` line in the summary.
- `tidectl doctor`: `file descriptors` check
  (`src/bin/tidectl_diagnostics/fd_check.rs`), reading
  `/proc/<pid>/fd` and `/proc/<pid>/limits` so it still works when the
  compositor can no longer accept IPC. Warns at 80% usage or a soft limit
  under 4096.
- Docs: DOCUMENTATION.md (perf and doctor paragraphs), TECHNICAL_REPORT.md.

## How verified

- Unit tests: limit target, cap, usage percent, error classification, warning
  limiter, fd counting, `/proc/<pid>/limits` parsing, doctor assessment.
- Spawn test `spawned_children_get_the_original_limit_back`: lowers the soft
  limit to 512, raises it like startup, spawns `sh -c 'cat /proc/self/limits'`
  through `child_command`, and checks the child sees 512 and the unchanged
  hard limit while the process keeps the raised limit.
- Nested (login soft limit forced to 1024 with `ulimit -Sn`): the compositor
  showed soft 524288 in `/proc/<pid>/limits`, logged the raise, and a script
  started with `tidectl spawn` printed soft 1024 and hard 524288. The
  xwayland-satellite and X11 helper children also showed 1024. With hard
  limit 150 and 300 raw connections to the Wayland socket, the compositor
  logged one `Out of file descriptors` warning and stayed alive; `tidectl
  perf` printed `open fds`, `tidectl doctor` printed the `file descriptors`
  check. Before `AcceptGuard`, the same run ended the compositor with
  `Too many open files`. `AcceptGuard` itself has no unit test (it needs a
  socket at the limit).
- Not verified: a native session with about 100 clients (the original
  repro). Needs `emerge` and a relog by Fi3w0.

## Open questions for Fi3w0

- None blocking. Cap of 1048576 and the 80% / 4096 doctor thresholds are my
  picks; say if you want different numbers.

## Changelog draft

CHANGELOG.md: TideWM no longer runs out of file descriptors with around a
hundred clients open: it raises its open-file limit at startup, and
`tidectl perf` and `tidectl doctor` now show descriptor usage.

DEV_CHANGELOG.md: New `fd_limit` module raises the soft `RLIMIT_NOFILE` to
the hard limit (capped at 1048576) before the event loop starts and stores
the original limits in atomics. `child_command` gets a second `pre_exec` hook
that restores them, so spawned programs keep the usual limit; `fc-match` now
goes through `child_command` too. EMFILE/ENFILE on IPC accept, Wayland client
insertion and explicit-sync fences logs one rate-limited warning with usage.
`tidectl perf` reports `fds`, and `tidectl doctor` has a `file descriptors`
check read from procfs.
