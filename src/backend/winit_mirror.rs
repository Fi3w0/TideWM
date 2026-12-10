//! The nested window as a mirror target: it draws only the newest frame of
//! its source, fitted and centred on black. The source here is a virtual
//! output, the only other kind that exists next to the single window; its
//! picture is queued by `Tide::queue_virtual_mirror_sources`.

use super::WinitOutput;
use crate::Tide;

const BARS: [f32; 4] = [0.0, 0.0, 0.0, 1.0];

pub(super) fn render(state: &mut Tide, entry: &mut WinitOutput) {
    let elements = state.mirror_frame_elements(entry.backend.renderer(), &entry.output);
    let rendered = {
        let (renderer, mut framebuffer) = match entry.backend.bind() {
            Ok(bound) => bound,
            Err(error) => {
                tracing::warn!(
                    ?error,
                    "Failed to bind the nested output for a mirror frame"
                );
                entry.dirty = true;
                return;
            }
        };
        entry
            .damage_tracker
            .render_output(renderer, &mut framebuffer, 0, &elements, BARS)
    };
    match rendered {
        Ok(result) => {
            if let Some(damage) = result.damage {
                if let Err(error) = entry.backend.submit(Some(damage)) {
                    tracing::warn!(?error, "Failed to submit a mirror frame");
                    entry.dirty = true;
                }
            }
        }
        Err(error) => {
            tracing::warn!(?error, "Failed to render a mirror frame");
            entry.dirty = true;
        }
    }
}
