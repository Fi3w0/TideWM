# Wave timers

Opened 2026-12-10 (Fi3w0 picked from Pre-1.0 parity Tier 1). Status: merged 0.92.45, native test owed.

`after(ms, fn)` and `every(ms, fn)` for Wave/Lua on the calloop, plus cancel. Bounded count
and minimum interval, cleared on config reload, callback errors logged and never fatal,
covered by the Lua memory/instruction limits. Verify: unit tests, nested session with a
config that runs a timer action, native by Fi3w0.

## Result (0.92.45)

`tide.after(ms|duration, fn)`, `tide.every(ms|duration, fn)` (>= 16 ms), `tide.cancel(id)`;
max 64 live, 24 h cap, 25 ms per wake, `every` stops after 3 consecutive errors, reload drops
all timers. Nested: fire, cancel, reload and error paths verified. Known limits: `2s` literal
not accepted inside raw Lua (use ms or `@var = 2s`), multi-line anonymous function as a call
argument inside an `on` body fails to parse, timers run while locked, error positions show Lua
chunk lines. Stray branch `stray/agy-orientation-edits-in-timers-worktree` is safe to delete.
