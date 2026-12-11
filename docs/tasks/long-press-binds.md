# Long-press binds

Opened 2026-12-10 (Fi3w0 picked from Pre-1.0 parity Tier 1). Status: merged 0.92.43, native test owed.

A bind fires only after its key combo is held N ms, separate from a tap on the same combo.
Syntax follows the existing bind flag style; default threshold configurable with a sane
default. Tap and hold on one combo: tap fires on release before N ms, hold fires at N ms and
the tap is cancelled. Works from tidectl `binds` listing. Keyboard binds first; mouse buttons
out of scope. Verify: unit tests for the press/release/timer state machine, nested with a
real keyboard via the winit window, native by Fi3w0.

## Result (0.92.43)

Syntax: `input { hold_delay = 400 }` (100..=5000), `bind $mod+Q:hold { ... }`,
`bind $mod+P:hold=800 { ... }`; a plain bind on the same combo is the tap. Early modifier
release cancels both. Gates green on the branch (1900+112+19+9). Nested: `tidectl binds` only
(no safe key injection). Owed natively: tap vs hold on one combo, hold-only short press does
not leak, VT switch / inhibitor / focus loss mid-hold.
