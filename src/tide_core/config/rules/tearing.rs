//! `rule { allow_tearing }`.

/// Per-window fullscreen tearing policy inside `rule { allow_tearing = ... }`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TearingPolicy {
    /// Honor the client's `wp_tearing_control_v1` async presentation hint.
    Allow,
    /// Never tear for this window.
    Deny,
    /// Allow fullscreen direct-scanout tearing even without a client async hint.
    Force,
}

pub(in super::super) fn parse_tearing_policy(value: &str) -> Option<TearingPolicy> {
    match value.trim().to_ascii_lowercase().as_str() {
        "true" | "on" | "allow" => Some(TearingPolicy::Allow),
        "false" | "off" | "deny" => Some(TearingPolicy::Deny),
        "force" | "always" => Some(TearingPolicy::Force),
        _ => None,
    }
}
