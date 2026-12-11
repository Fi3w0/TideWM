//! `screencast-target`: points a live cast at another window or output
//! without restarting its stream.
//!
//! The compositor resolves the target (a window id, an output name, or the
//! focused one), takes its capture size, and hands the stream a retarget; the
//! stream's PipeWire thread swaps the source and, when the size differs,
//! renegotiates the format on the same node (`stream_retarget`). Everything
//! a frame request does already follows the new source: `block_capture`,
//! the cursor mode and frame callbacks to a hidden window.

use super::{retarget::Retarget, ScreencastSource};
use crate::{config::ScreencastTargetSpec, state::Tide};

impl Tide {
    pub(crate) fn retarget_screencast(
        &mut self,
        id: u64,
        spec: &ScreencastTargetSpec,
    ) -> Result<(), String> {
        let Some(screencast) = &self.screencast else {
            return Err(format!("unknown screencast id: {id}"));
        };
        let request = self.resolve_cast_target(spec)?;
        screencast.registry().retarget(id, request)
    }

    fn resolve_cast_target(&self, spec: &ScreencastTargetSpec) -> Result<Retarget, String> {
        match spec {
            ScreencastTargetSpec::Window(window) => {
                let surface = match window {
                    Some(id) => self
                        .window_surface_by_id(*id)
                        .ok_or_else(|| format!("unknown window id: {id}"))?,
                    None => self
                        .focused_window_surface()
                        .ok_or("no focused window to cast")?,
                };
                let snapshot = self
                    .screencast_window_snapshot(&surface)
                    .ok_or("the window cannot be captured")?;
                Ok(Retarget {
                    source: ScreencastSource::Window(snapshot.id),
                    width: snapshot.width,
                    height: snapshot.height,
                })
            }
            ScreencastTargetSpec::Output(name) => {
                let output = match name {
                    Some(name) => self
                        .space
                        .outputs()
                        .find(|output| &output.name() == name)
                        .cloned()
                        .ok_or_else(|| format!("unknown output: {name}"))?,
                    None => self.focused_output().ok_or("no focused output to cast")?,
                };
                let size = crate::capture::output_capture_size(&output)
                    .ok_or("the output has no mode to capture")?;
                Ok(Retarget {
                    source: ScreencastSource::Output(output.name()),
                    width: u32::try_from(size.w).map_err(|_| "invalid output size")?,
                    height: u32::try_from(size.h).map_err(|_| "invalid output size")?,
                })
            }
        }
    }
}
