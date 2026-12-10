use super::Action;

/// `mirror-output:<target>:<source>`: both are output selectors (a connector
/// name or `make model serial`). The text up to the first `:` after the
/// prefix is the target, so a source selector may not hold a `:` here (a
/// config `mirror = ...` value can).
pub(super) fn parse_mirror_output(rest: &str) -> Option<Action> {
    let (target, source) = rest.split_once(':')?;
    Some(Action::MirrorOutput {
        target: crate::config::valid_output_selector(target)?,
        source: crate::config::valid_output_selector(source)?,
    })
}

/// `unmirror-output:<target>`.
pub(super) fn parse_unmirror_output(rest: &str) -> Option<Action> {
    crate::config::valid_output_selector(rest).map(Action::UnmirrorOutput)
}
