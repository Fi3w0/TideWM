# Small fixes 2026-12-09

Branch `worktree-agent-a4ce9de1546dceda0` off `test/integration-2026-12-02` (0.92.37). No version bump.

## Goal

Two TODO items ("Found 2026-12-09", "Small follow-ups from the 2026-12-02 run").

## Items

1. Live Classic to Ocean switch left `OceanSpace::app_order` empty. Fixed in `ocean.rs`
   (`push_migrated_reef`, `push_migrated_floating` record each window). Tests in
   `ocean_migration_tests.rs`.
2. `set-workspace-name` with a control character answering "unknown action": already fixed by
   `7fb74e6` (0.92.x, in the base). Test `workspace_actions_test.rs` covers it. The TODO line is stale.

## Verification

Gates and a nested Classic to Ocean check, see the commit and the run report.
