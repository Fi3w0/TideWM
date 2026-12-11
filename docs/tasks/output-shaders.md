# Full-screen post-processing shaders

Opened 2026-12-10 (picked by Claude; Fi3w0 delegated the choice, "add more features while we wait"). Status: in progress (subagent).

Custom shaders gain an output scope (grayscale, colour grading, CRT) through the existing shader pipeline. Opt-in; direct scanout falls back to composition only while an output shader is active.
