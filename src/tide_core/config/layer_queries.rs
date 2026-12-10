//! Per-namespace `layer_rule { }` lookups on the resolved config.

use super::*;

impl Config {
    /// Whether any `[[layer_rule]]` matching `namespace` sets
    /// `block_capture` -- a single boolean effect, so unlike
    /// `resolve_window_rules` there's nothing to fold across matches beyond
    /// "did any of them say yes."
    pub(crate) fn layer_blocks_capture(&self, namespace: &str) -> bool {
        self.layer_rules
            .iter()
            .any(|rule| rule.block_capture && rule.matches(namespace))
    }

    pub(crate) fn has_layer_capture_exclusions(&self) -> bool {
        self.layer_rules.iter().any(|rule| rule.block_capture)
    }

    /// Last-match-wins render order for `namespace` within its own wlr
    /// layer stratum, skipping matches that don't set `z_order` at all
    /// (so an unrelated later rule matching the same namespace for a
    /// different effect can't reset it back to the default).
    pub(crate) fn layer_z_order(&self, namespace: &str) -> Option<i32> {
        self.layer_rules
            .iter()
            .rev()
            .filter(|rule| rule.matches(namespace))
            .find_map(|rule| rule.z_order)
    }

    /// Last matching `dim_around = true` rule for `namespace`, resolved to
    /// its overlay alpha (its own `dim_amount`, or a fixed default). `None`
    /// when nothing matching dims. Not an `.any()` fold like
    /// `layer_blocks_capture`'s bare bool: the amount has to come from one
    /// authoritative rule, not several that might disagree.
    pub(crate) fn layer_dim_around(&self, namespace: &str) -> Option<f32> {
        self.layer_rules
            .iter()
            .rev()
            .find(|rule| rule.dim_around && rule.matches(namespace))
            .map(|rule| rule.dim_amount.unwrap_or(0.35))
    }

    /// Whether any `[[layer_rule]]` matching `namespace` sets
    /// `above_lock_screen` -- same "did any of them say yes" fold as
    /// `layer_blocks_capture`, since this is a bare bool.
    pub(crate) fn layer_above_lock_screen(&self, namespace: &str) -> bool {
        self.layer_rules
            .iter()
            .any(|rule| rule.above_lock_screen && rule.matches(namespace))
    }

    /// Whether any `[[layer_rule]]` matching `namespace` sets `blur` --
    /// same any-of fold as `layer_blocks_capture`/`layer_above_lock_screen`.
    /// Callers must still check `self.frost.enabled` separately: this is
    /// the per-namespace opt-in, not the global decoration master switch.
    pub(crate) fn layer_blur(&self, namespace: &str) -> bool {
        self.layer_rules
            .iter()
            .any(|rule| rule.blur && rule.matches(namespace))
    }

    /// The custom effect a layer's last matching `layer_rule { shader }`
    /// names, `None` for `shader = none` or no matching assignment.
    pub(crate) fn layer_shader(&self, namespace: &str) -> Option<&str> {
        let assignment = self
            .layer_rules
            .iter()
            .rev()
            .filter(|rule| rule.matches(namespace))
            .find_map(|rule| rule.shader.as_ref());
        ShaderAssignment::resolve(assignment, None)
    }

    /// Last matching alpha threshold for a blurred layer. An unset value
    /// leaves the full negotiated layer geometry blurred.
    pub(crate) fn layer_ignore_alpha(&self, namespace: &str) -> Option<f32> {
        self.layer_rules
            .iter()
            .rev()
            .filter(|rule| rule.matches(namespace))
            .find_map(|rule| rule.ignore_alpha)
    }
}
