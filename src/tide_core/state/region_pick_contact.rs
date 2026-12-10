//! The region drag's contacts (`tide_core::region_pick::DragSource`): the
//! pointer's left button, one finger of a touchscreen, and a pen's tip all
//! drag the same way. Down starts on the output under it, motion stretches
//! the rectangle, up accepts it, and a contact that never moved is not a
//! region: the overlay stays and the next contact starts over. The first
//! contact holds the drag; another finger or button is ignored until it
//! lets go.

use smithay::{
    backend::input::TouchSlot,
    utils::{Logical, Point},
};

use super::Tide;
use crate::tide_core::region_pick::{DragSource, OutputLook, RegionDrag};

impl Tide {
    /// Starts the drag on the output under `location`, unless a contact
    /// already holds one or the point is on no output.
    pub(super) fn begin_region_drag(&mut self, location: Point<f64, Logical>, source: DragSource) {
        // A pick whose client hung up ends here instead of taking the touch.
        if !self.region_pick_alive()
            || self
                .region_pick
                .as_ref()
                .is_none_or(|pick| pick.drag.is_some())
        {
            return;
        }
        let output = self
            .space
            .outputs()
            .filter_map(|output| Some((output, self.space.output_geometry(output)?)))
            .find(|(_, geometry)| geometry.to_f64().contains(location))
            .map(|(output, bounds)| {
                let look = OutputLook {
                    scale: output.current_scale().fractional_scale(),
                    transform: output.current_transform(),
                };
                (output.name(), bounds, look)
            });
        if let (Some((name, bounds, look)), Some(pick)) = (output, self.region_pick.as_mut()) {
            let mut drag = RegionDrag::start(name, bounds, location);
            drag.look = Some(look);
            pick.drag = Some(drag);
            pick.source = source;
        }
    }

    /// Moves the drag's far corner. `touch` names the finger that moved,
    /// `None` is the pointer or the pen; a drag only follows its own
    /// contact.
    pub(super) fn stretch_region_drag(
        &mut self,
        location: Point<f64, Logical>,
        touch: Option<TouchSlot>,
    ) {
        let Some(pick) = self.region_pick.as_mut() else {
            return;
        };
        let follows = match (touch, pick.source) {
            (None, DragSource::Touch(_)) | (Some(_), DragSource::Pointer | DragSource::Pen) => {
                false
            }
            (Some(slot), DragSource::Touch(held)) => slot == held,
            (None, _) => true,
        };
        if let (true, Some(drag)) = (follows, pick.drag.as_mut()) {
            drag.update(location);
        }
    }

    /// The contact `source` let go: accepts the rectangle if it holds the
    /// drag and the drag is not empty.
    pub(super) fn release_region_drag(&mut self, source: DragSource) {
        let picked = self
            .region_pick
            .as_mut()
            .filter(|pick| pick.source == source)
            .and_then(|pick| pick.drag.take())
            .and_then(|drag| drag.picked());
        if let Some(picked) = picked {
            self.accept_region_pick(picked);
        }
    }

    /// A finger went down while a region pick runs.
    pub(crate) fn region_pick_touch_down(
        &mut self,
        slot: TouchSlot,
        location: Point<f64, Logical>,
    ) {
        self.begin_region_drag(location, DragSource::Touch(slot));
        self.request_redraw();
    }

    /// A finger moved while a region pick runs.
    pub(crate) fn region_pick_touch_motion(
        &mut self,
        slot: TouchSlot,
        location: Point<f64, Logical>,
    ) {
        self.stretch_region_drag(location, Some(slot));
        self.request_redraw();
    }

    /// A finger lifted while a region pick runs.
    pub(crate) fn region_pick_touch_up(&mut self, slot: TouchSlot) {
        self.release_region_drag(DragSource::Touch(slot));
        self.request_redraw();
    }

    /// A pen tip touched or left the tablet while a region pick runs. The
    /// pen moves the pointer, so the drag starts where the pointer is.
    pub(crate) fn region_pick_pen_tip(&mut self, down: bool) {
        if down {
            let Some(location) = self
                .seat
                .get_pointer()
                .map(|pointer| pointer.current_location())
            else {
                return;
            };
            self.begin_region_drag(location, DragSource::Pen);
        } else {
            self.release_region_drag(DragSource::Pen);
        }
        self.request_redraw();
    }
}
