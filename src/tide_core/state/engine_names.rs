//! Engine names as the IPC reports them and the workspace value Tide shows.

pub(super) fn engine_name(engine: crate::config::SpatialEngine) -> &'static str {
    match engine {
        crate::config::SpatialEngine::Classic => "classic",
        crate::config::SpatialEngine::Ocean => "ocean",
        crate::config::SpatialEngine::Scroll => "scroll",
    }
}

pub(super) fn tide_workspace_value(
    engine: crate::config::SpatialEngine,
    first_workspace: Option<u32>,
) -> i64 {
    match (engine.ownership(), first_workspace) {
        (crate::config::SpatialOwnership::Workspaces, Some(workspace)) => i64::from(workspace),
        _ => 0,
    }
}
