//! `hide-layer`, `show-layer` and `toggle-layer`: runtime visibility of
//! layer-shell surfaces by namespace.
//!
//! A hidden namespace is not drawn, takes no input or focus, and releases its
//! exclusive zone. The state is session-only and never written to the config.

/// Byte cap on a layer namespace taken from an action string.
pub(crate) const MAX_LAYER_NAMESPACE_BYTES: usize = 128;
/// Byte cap on an output name taken from an action string.
pub(crate) const MAX_LAYER_OUTPUT_BYTES: usize = 64;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LayerVisibilityVerb {
    Hide,
    Show,
    Toggle,
}

/// One `hide-layer`/`show-layer`/`toggle-layer <namespace> [output]` action.
/// `output: None` means every output.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LayerVisibilityRequest {
    pub verb: LayerVisibilityVerb,
    pub namespace: String,
    pub output: Option<String>,
}

fn valid_token(text: &str, max: usize) -> bool {
    !text.is_empty()
        && text.len() <= max
        && text.chars().all(|c| !c.is_control() && !c.is_whitespace())
}

/// A namespace is a non-empty run of non-whitespace, non-control characters
/// within the byte cap, so it survives the whitespace-separated action syntax.
pub(crate) fn valid_layer_namespace(namespace: &str) -> bool {
    valid_token(namespace, MAX_LAYER_NAMESPACE_BYTES)
}

/// An output name has the same shape as a namespace with a smaller cap.
pub(crate) fn valid_layer_output(output: &str) -> bool {
    valid_token(output, MAX_LAYER_OUTPUT_BYTES)
}

/// The verb of a layer visibility action string, if `action` starts with one
/// followed by `:` or a space.
fn split_verb(action: &str) -> Option<(LayerVisibilityVerb, &str)> {
    let (verb, rest) = action.split_once([':', ' '])?;
    let verb = match verb {
        "hide-layer" => LayerVisibilityVerb::Hide,
        "show-layer" => LayerVisibilityVerb::Show,
        "toggle-layer" => LayerVisibilityVerb::Toggle,
        _ => return None,
    };
    Some((verb, rest))
}

/// Whether `action` names a layer visibility verb, valid arguments or not.
pub(crate) fn is_layer_visibility_action(action: &str) -> bool {
    split_verb(action).is_some()
}

/// Parses `hide-layer <namespace> [output]` (and `show-layer`,
/// `toggle-layer`). `:` may stand in for the first space, as in the other
/// actions with arguments.
pub(super) fn parse_layer_visibility_action(action: &str) -> Option<LayerVisibilityRequest> {
    let (verb, rest) = split_verb(action)?;
    if rest.chars().any(char::is_control) {
        return None;
    }
    let mut words = rest.split_whitespace();
    let namespace = words.next().filter(|word| valid_layer_namespace(word))?;
    let output = match words.next() {
        Some(word) if valid_layer_output(word) => Some(word.to_string()),
        Some(_) => return None,
        None => None,
    };
    if words.next().is_some() {
        return None;
    }
    Some(LayerVisibilityRequest {
        verb,
        namespace: namespace.to_string(),
        output,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{parse_action, Action};

    fn parsed(action: &str) -> Option<LayerVisibilityRequest> {
        match parse_action(action) {
            Some(Action::LayerVisibility(request)) => Some(request),
            _ => None,
        }
    }

    #[test]
    fn parses_every_verb_with_and_without_an_output() {
        let hide = parsed("hide-layer bar").unwrap();
        assert_eq!(hide.verb, LayerVisibilityVerb::Hide);
        assert_eq!(hide.namespace, "bar");
        assert_eq!(hide.output, None);

        let colon = parsed("show-layer:bar:baz").unwrap();
        assert_eq!(
            colon.namespace, "bar:baz",
            "a second colon is part of the namespace"
        );

        let show = parsed("show-layer:bar").unwrap();
        assert_eq!(show.verb, LayerVisibilityVerb::Show);

        let toggle = parsed("toggle-layer  bar   DP-1 ").unwrap();
        assert_eq!(toggle.verb, LayerVisibilityVerb::Toggle);
        assert_eq!(toggle.output.as_deref(), Some("DP-1"));
    }

    #[test]
    fn rejects_missing_extra_and_malformed_arguments() {
        for bad in [
            "hide-layer",
            "hide-layer:",
            "hide-layer ",
            "hide-layer a b c",
            "hide-layer bar\nDP-1",
            "hide-layer bar\0",
            "toggle-layer\tbar",
            "hide-layers bar",
        ] {
            assert!(parsed(bad).is_none(), "expected rejection for {bad:?}");
        }
        let long_namespace = format!("hide-layer {}", "n".repeat(MAX_LAYER_NAMESPACE_BYTES + 1));
        assert!(parsed(&long_namespace).is_none());
        let long_output = format!("hide-layer bar {}", "o".repeat(MAX_LAYER_OUTPUT_BYTES + 1));
        assert!(parsed(&long_output).is_none());
        let max = format!("hide-layer {}", "n".repeat(MAX_LAYER_NAMESPACE_BYTES));
        assert!(parsed(&max).is_some());
    }

    #[test]
    fn is_layer_visibility_action_matches_the_verbs_only() {
        assert!(is_layer_visibility_action("hide-layer:x"));
        assert!(is_layer_visibility_action("toggle-layer x y z"));
        assert!(!is_layer_visibility_action("toggle-layer"));
        assert!(!is_layer_visibility_action("hide-layers x"));
        assert!(!is_layer_visibility_action("spawn:hide-layer x"));
    }
}
