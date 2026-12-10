use super::Action;

pub(crate) fn is_depth_action(action: &Action) -> bool {
    matches!(
        action,
        Action::SinkWindow
            | Action::Dive
            | Action::DepthNext
            | Action::DepthPrevious
            | Action::DepthSelect
            | Action::DepthCancel
            | Action::DepthDown
            | Action::DepthUp
            | Action::OceanDredgeWindow
            | Action::OceanSurfaceWindow
    )
}

pub(crate) fn depth_action_enabled(
    action: &Action,
    ocean_selected: bool,
    classic_enabled: bool,
    ocean_enabled: bool,
) -> bool {
    if !is_depth_action(action) {
        return true;
    }
    if ocean_selected {
        ocean_enabled
            && matches!(
                action,
                Action::SinkWindow
                    | Action::DepthDown
                    | Action::DepthUp
                    | Action::OceanDredgeWindow
                    | Action::OceanSurfaceWindow
            )
    } else {
        classic_enabled
    }
}

pub(crate) fn is_ocean_action(action: &Action) -> bool {
    matches!(
        action,
        Action::OceanPan(_)
            | Action::OceanZoomIn
            | Action::OceanZoomOut
            | Action::OceanZoomReset
            | Action::OceanCenterFocused
            | Action::OceanOverview
            | Action::OceanFitAll
            | Action::OceanFrameWindow
            | Action::OceanDredgeWindow
            | Action::OceanSurfaceWindow
            | Action::OceanBookmark(_)
            | Action::OceanSaveBookmark(_)
    )
}
