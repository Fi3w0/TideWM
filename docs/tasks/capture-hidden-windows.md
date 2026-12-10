# Window casts keep updating when the window is hidden

Opened 2026-12-10 (picked by Claude from Pre-1.0 parity, Fi3w0 delegated the choice). Status: queued
after the cursor metadata branch (same module).

A window cast of a window on a hidden workspace, off-strip in Scroll, or off-camera in Ocean keeps
updating (video playing) instead of freezing. block_capture still honoured. Verify first whether it
freezes today (hidden windows get no frame callbacks).
