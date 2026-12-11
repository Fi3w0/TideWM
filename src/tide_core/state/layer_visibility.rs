//! Runtime hide, show and toggle of layer-shell surfaces by namespace
//! (`hide-layer`, `show-layer`, `toggle-layer`).
//!
//! A hidden layer is taken out of its output's `LayerMap` and parked here.
//! Everything that reads the map (drawing, input, focus, capture, the
//! exclusive zone that windows tile around) then ignores it, with no change to
//! those readers. Showing maps it back and re-arranges. The client keeps its
//! surface and buffer the whole time and is never told to close.
//!
//! Hiding is a rule on a namespace, optionally for one output, so a surface
//! created later with a hidden namespace (a shell restarting) starts hidden.
//! The rules live for the session only and are never written to the config.

use smithay::{
    backend::renderer::utils::with_renderer_surface_state,
    desktop::{self, layer_map_for_output},
    output::Output,
    reexports::wayland_server::protocol::wl_surface::WlSurface,
    utils::SERIAL_COUNTER,
};

use super::Tide;
use crate::config::{
    valid_layer_namespace, valid_layer_output, LayerVisibilityRequest, LayerVisibilityVerb,
};

/// Cap on live hide rules so IPC calls cannot grow the list without bound.
pub(crate) const MAX_LAYER_HIDE_RULES: usize = 64;

#[derive(Debug, Clone, PartialEq, Eq)]
struct HideRule {
    namespace: String,
    /// `None` hides the namespace on every output.
    output: Option<String>,
}

impl HideRule {
    fn covers(&self, namespace: &str, output: &str) -> bool {
        self.namespace == namespace && self.output.as_deref().is_none_or(|o| o == output)
    }
}

struct HiddenLayer {
    layer: desktop::LayerSurface,
    output: Output,
}

/// The hide rules and the layer surfaces they currently hold out of the maps.
#[derive(Default)]
pub(crate) struct LayerVisibility {
    rules: Vec<HideRule>,
    hidden: Vec<HiddenLayer>,
}

impl LayerVisibility {
    fn covers(&self, namespace: &str, output: &str) -> bool {
        self.rules.iter().any(|rule| rule.covers(namespace, output))
    }
}

impl Tide {
    /// Runs one layer visibility action. `Err` is the reason it was refused;
    /// keybinds log it and `tidectl` prints it.
    pub(crate) fn layer_visibility_request(
        &mut self,
        request: &LayerVisibilityRequest,
    ) -> Result<(), String> {
        let LayerVisibilityRequest {
            verb,
            namespace,
            output,
        } = request;
        if !valid_layer_namespace(namespace) || !output.as_deref().is_none_or(valid_layer_output) {
            return Err("invalid layer namespace or output".to_string());
        }
        if let Some(name) = output {
            if self.output_by_name(name).is_none() {
                return Err(format!("unknown output: {name}"));
            }
        }
        let hidden_now = match output {
            None => self
                .layer_visibility
                .rules
                .iter()
                .any(|r| r.namespace == *namespace),
            Some(name) => self.layer_visibility.covers(namespace, name),
        };
        let hide = match verb {
            LayerVisibilityVerb::Hide => true,
            LayerVisibilityVerb::Show => false,
            LayerVisibilityVerb::Toggle => !hidden_now,
        };
        if hide {
            self.add_hide_rule(namespace, output.as_deref())?;
        } else {
            self.remove_hide_rule(namespace, output.as_deref())?;
        }
        self.apply_layer_visibility();
        Ok(())
    }

    fn add_hide_rule(&mut self, namespace: &str, output: Option<&str>) -> Result<(), String> {
        let rules = &mut self.layer_visibility.rules;
        match output {
            // One rule for every output replaces the per-output ones.
            None => rules.retain(|rule| rule.namespace != namespace),
            Some(name) if rules.iter().any(|r| r.covers(namespace, name)) => return Ok(()),
            Some(_) => {}
        }
        if rules.len() >= MAX_LAYER_HIDE_RULES {
            return Err("layer hide limit reached".to_string());
        }
        rules.push(HideRule {
            namespace: namespace.to_string(),
            output: output.map(str::to_string),
        });
        Ok(())
    }

    fn remove_hide_rule(&mut self, namespace: &str, output: Option<&str>) -> Result<(), String> {
        let rules = &mut self.layer_visibility.rules;
        match output {
            None => rules.retain(|rule| rule.namespace != namespace),
            Some(name) => {
                if rules
                    .iter()
                    .any(|r| r.namespace == namespace && r.output.is_none())
                {
                    return Err(format!(
                        "{namespace} is hidden on every output; show it without an output"
                    ));
                }
                rules.retain(|rule| !rule.covers(namespace, name));
            }
        }
        Ok(())
    }

    /// Moves mapped layers that a rule now covers out of their maps, and held
    /// layers that no rule covers back in.
    pub(crate) fn apply_layer_visibility(&mut self) {
        let mut changed = false;
        let outputs: Vec<Output> = self.space.outputs().cloned().collect();
        for output in outputs {
            let covered: Vec<desktop::LayerSurface> = layer_map_for_output(&output)
                .layers()
                .filter(|layer| {
                    self.layer_visibility
                        .covers(layer.namespace(), &output.name())
                })
                .cloned()
                .collect();
            for layer in covered {
                self.hold_layer(layer, &output);
                changed = true;
            }
        }
        let held = std::mem::take(&mut self.layer_visibility.hidden);
        for entry in held {
            if self
                .layer_visibility
                .covers(entry.layer.namespace(), &entry.output.name())
            {
                self.layer_visibility.hidden.push(entry);
                continue;
            }
            // `map_layer` arranges, which sends the client its configure.
            let mapped = layer_map_for_output(&entry.output).map_layer(&entry.layer);
            if let Err(err) = mapped {
                tracing::warn!(%err, "Failed to show layer surface again");
            }
            changed = true;
        }
        if changed {
            self.finish_layer_visibility_change();
        }
    }

    /// Parks `layer` outside `output`'s map. The caller retiles afterwards.
    fn hold_layer(&mut self, layer: desktop::LayerSurface, output: &Output) {
        layer_map_for_output(output).unmap_layer(&layer);
        self.forget_layer_focus(layer.wl_surface());
        self.layer_visibility.hidden.push(HiddenLayer {
            layer,
            output: output.clone(),
        });
    }

    fn finish_layer_visibility_change(&mut self) {
        // The usable area moved, so windows tile around the new exclusive zones.
        self.retile();
        let serial = SERIAL_COUNTER.next_serial();
        self.repair_keyboard_focus(None, serial);
        self.reconcile_keyboard_focus(serial);
        self.queue_pointer_focus_refresh();
    }

    /// A new layer surface whose namespace is hidden starts hidden. Called
    /// from `new_layer_surface` once the role is in its output's map.
    pub(crate) fn hide_new_layer_if_covered(
        &mut self,
        layer: &desktop::LayerSurface,
        output: &Output,
    ) {
        if self
            .layer_visibility
            .covers(layer.namespace(), &output.name())
        {
            self.hold_layer(layer.clone(), output);
        }
    }

    /// The commit side of a hidden layer. Returns whether `root` is one.
    ///
    /// A hidden layer is not arranged, so its initial configure is sent here,
    /// sized from its request and the output, or the client would wait for it
    /// forever. The mapped/unmapped tracking follows the buffer so that
    /// showing the layer needs no new commit when it already has content.
    pub(crate) fn commit_hidden_layer(&mut self, root: &WlSurface, surface: &WlSurface) -> bool {
        let Some(held) = self
            .layer_visibility
            .hidden
            .iter()
            .find(|held| held.layer.wl_surface() == root)
        else {
            return false;
        };
        if surface != root {
            return true;
        }
        let layer = held.layer.clone();
        let output_size = self
            .space
            .output_geometry(&held.output)
            .map(|geometry| geometry.size);
        let has_buffer =
            with_renderer_surface_state(root, |state| state.buffer().is_some()).unwrap_or(false);
        if has_buffer {
            self.unmapped_layer_surfaces.remove(root);
        } else {
            self.unmapped_layer_surfaces.insert(root.clone());
        }
        let configured = smithay::wayland::compositor::with_states(root, |states| {
            states
                .data_map
                .get::<smithay::wayland::shell::wlr_layer::LayerSurfaceData>()
                .is_some_and(|data| data.lock().unwrap().initial_configure_sent)
        });
        if !configured {
            let requested = layer.cached_state().size;
            layer.layer_surface().with_pending_state(|state| {
                if let Some(out) = output_size {
                    state.size = Some(
                        (
                            if requested.w == 0 { out.w } else { requested.w },
                            if requested.h == 0 { out.h } else { requested.h },
                        )
                            .into(),
                    );
                }
            });
            layer.layer_surface().send_configure();
        }
        true
    }

    /// Drops a destroyed layer surface from the hidden list.
    pub(crate) fn forget_hidden_layer(&mut self, surface: &WlSurface) {
        self.layer_visibility
            .hidden
            .retain(|held| held.layer.wl_surface() != surface);
    }

    /// Closes the hidden layers of a monitor that is going away, as is done
    /// for the mapped ones, since the destroy callbacks cannot find them.
    pub(crate) fn remove_hidden_layers_on(&mut self, output: &Output) {
        let (gone, kept): (Vec<_>, Vec<_>) = std::mem::take(&mut self.layer_visibility.hidden)
            .into_iter()
            .partition(|held| held.output == *output);
        self.layer_visibility.hidden = kept;
        for held in gone {
            let surface = held.layer.wl_surface().clone();
            held.layer.layer_surface().send_close();
            self.unmapped_layer_surfaces.remove(&surface);
            self.release_layer_render_state(&surface);
        }
    }

    /// Frees what `layer_rule` effects keep per layer surface.
    pub(crate) fn release_layer_render_state(&mut self, surface: &WlSurface) {
        self.render.gpu.backdrop_textures.remove(surface);
        self.render.gpu.layer_alpha_masks.remove(surface);
        self.render.windows.layer_shader_assignments.remove(surface);
        self.render.gpu.custom_shader_instances.remove(surface);
        self.render.gpu.custom_shader_bypassed.remove(surface);
    }

    /// The `hidden-layers` query: one entry per hide rule, with how many
    /// surfaces it holds out right now.
    pub(crate) fn hidden_layers_json(&self) -> serde_json::Value {
        let entries: Vec<_> = self
            .layer_visibility
            .rules
            .iter()
            .map(|rule| {
                let surfaces = self
                    .layer_visibility
                    .hidden
                    .iter()
                    .filter(|held| rule.covers(held.layer.namespace(), &held.output.name()))
                    .count();
                serde_json::json!({
                    "namespace": rule.namespace,
                    "output": rule.output,
                    "surfaces": surfaces,
                })
            })
            .collect();
        serde_json::json!(entries)
    }

    /// The `layers` entries of the hidden surfaces, flagged `"hidden": true`.
    pub(crate) fn hidden_layer_entries(&self) -> Vec<serde_json::Value> {
        self.layer_visibility
            .hidden
            .iter()
            .map(|held| {
                serde_json::json!({
                    "namespace": held.layer.namespace(),
                    "layer": format!("{:?}", held.layer.layer()).to_ascii_lowercase(),
                    "output": held.output.name(),
                    "geometry": serde_json::Value::Null,
                    "pid": self.client_pid(held.layer.wl_surface()),
                    "hidden": true,
                })
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rule(namespace: &str, output: Option<&str>) -> HideRule {
        HideRule {
            namespace: namespace.to_string(),
            output: output.map(str::to_string),
        }
    }

    #[test]
    fn a_rule_without_an_output_covers_every_output() {
        let everywhere = rule("bar", None);
        assert!(everywhere.covers("bar", "DP-1"));
        assert!(everywhere.covers("bar", "HDMI-A-1"));
        assert!(!everywhere.covers("bar2", "DP-1"));
        assert!(!everywhere.covers("ba", "DP-1"));
    }

    #[test]
    fn a_rule_with_an_output_covers_only_that_output() {
        let one = rule("bar", Some("DP-1"));
        assert!(one.covers("bar", "DP-1"));
        assert!(!one.covers("bar", "DP-2"));
    }

    #[test]
    fn visibility_covers_the_union_of_its_rules() {
        let state = LayerVisibility {
            rules: vec![rule("bar", Some("DP-1")), rule("wall", None)],
            hidden: Vec::new(),
        };
        assert!(state.covers("bar", "DP-1"));
        assert!(!state.covers("bar", "DP-2"));
        assert!(state.covers("wall", "DP-2"));
        assert!(!state.covers("dock", "DP-1"));
    }
}
