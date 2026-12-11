use super::*;

/// Parses every raw `"<N|name> <pixels>"` `workspace_gaps` line into a
/// `workspace number -> gap` map. A name resolves through the already-parsed
/// `workspace_name` aliases; malformed entries warn and are skipped, same
/// convention as `parse_workspace_names`. `sources` carries each entry's
/// config position so its warning points at the right line.
pub(super) fn parse_workspace_gaps_at(
    raw: &[String],
    names: &HashMap<String, u32>,
    sources: &[Option<waves::SourcePosition>],
) -> HashMap<u32, i32> {
    let mut gaps = HashMap::new();
    for (index, entry) in raw.iter().enumerate() {
        let _source = warnings::at(sources.get(index).and_then(Option::as_ref));
        let Some((workspace, pixels)) = entry.split_once(char::is_whitespace) else {
            tracing::warn!(
                entry,
                "workspace_gaps needs a workspace and a pixel value, ignoring"
            );
            continue;
        };
        let number = match workspace.parse::<u32>() {
            Ok(n) => Some(n),
            Err(_) => names.get(workspace.trim()).copied(),
        };
        let (Some(number), Ok(pixels)) = (number, pixels.trim().parse::<i32>()) else {
            tracing::warn!(
                entry,
                "Invalid workspace or pixel value in workspace_gaps, ignoring"
            );
            continue;
        };
        gaps.insert(
            number,
            clamp_i32_warn(pixels, GAP_RANGE.0, GAP_RANGE.1, "workspace_gaps"),
        );
    }
    gaps
}

/// Parses every raw `"<N> <name>"` `workspace_name` line into a
/// `name -> number` map. A malformed entry (no name, or a non-numeric `N`)
/// warns and is skipped, same "bad config, log and move on" convention as
/// an unrecognized keybind action. A repeated name keeps the last entry,
/// same "last one wins" convention `resolve_window_rules` uses for a
/// scalar field. `sources` carries each entry's config position.
pub(super) fn parse_workspace_names_at(
    raw: &[String],
    sources: &[Option<waves::SourcePosition>],
) -> HashMap<String, u32> {
    let mut names = HashMap::new();
    for (index, entry) in raw.iter().enumerate() {
        let _source = warnings::at(sources.get(index).and_then(Option::as_ref));
        let Some((number, name)) = entry.split_once(char::is_whitespace) else {
            tracing::warn!(entry, "workspace_name needs a number and a name, ignoring");
            continue;
        };
        let name = name.trim();
        if name.is_empty() {
            tracing::warn!(entry, "workspace_name needs a number and a name, ignoring");
            continue;
        }
        match number.parse::<u32>() {
            Ok(n) => {
                names.insert(name.to_string(), n);
            }
            Err(_) => tracing::warn!(
                entry,
                "Invalid workspace number in workspace_name, ignoring"
            ),
        }
    }
    names
}

#[cfg(test)]
pub(super) fn parse_workspace_gaps(
    raw: &[String],
    names: &HashMap<String, u32>,
) -> HashMap<u32, i32> {
    parse_workspace_gaps_at(raw, names, &[])
}

#[cfg(test)]
pub(super) fn parse_workspace_names(raw: &[String]) -> HashMap<String, u32> {
    parse_workspace_names_at(raw, &[])
}
