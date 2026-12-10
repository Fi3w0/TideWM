//! The picker's "Share part of a screen" button. Pressing it (or Share or
//! Enter while it is selected and nothing is picked yet) hides the picker
//! and runs the compositor's region drag. The region comes back as a
//! source the compositor made (`ScreencastSource::Region`), the button
//! stays selected, the Share button names the size, and the area shows as
//! an outline on its monitor's live preview. A cancelled drag gives the
//! selection back to what it was.

use smithay::backend::renderer::element::{
    solid::{SolidColorBuffer, SolidColorRenderElement},
    Kind,
};

use super::{
    draw::TEXT,
    geometry::{Hit, ItemKind},
    PickerAction, SourcePicker,
};
use crate::{
    backend::udev::OutputRenderElements,
    screencast::{chooser::MONITOR, CastRegion, ScreencastSource, SourceChoice},
};

/// The outline's width on the preview, the same as the selection ring.
const OUTLINE: f64 = 2.0;

#[derive(Default)]
pub(crate) struct RegionState {
    /// The selection the button took over, given back when the drag is
    /// cancelled before any region was picked.
    before: Option<Option<usize>>,
    /// The picked region: its monitor and the output-local rectangle.
    picked: Option<(String, CastRegion)>,
    outline: [SolidColorBuffer; 4],
}

impl SourcePicker {
    /// Whether the panel-local `local` lands on the region button.
    pub(super) fn region_hit(&self, local: Option<(f64, f64)>) -> bool {
        let hit = local.and_then(|local| {
            self.layout
                .hit(local, self.model.active, self.model.scroll())
        });
        let Some(Hit::Item(item)) = hit else {
            return false;
        };
        self.tabs
            .get(self.model.active)
            .and_then(|tab| tab.entries.get(item))
            .is_some_and(|entry| entry.kind == ItemKind::Region)
    }

    fn region_selected(&self) -> bool {
        self.tabs
            .get(self.model.active)
            .zip(self.model.selection())
            .and_then(|(tab, index)| tab.entries.get(index))
            .is_some_and(|entry| entry.kind == ItemKind::Region)
    }

    /// The region button is selected but no region is picked yet.
    pub(super) fn region_unpicked(&self) -> bool {
        self.region_selected() && self.region.picked.is_none()
    }

    /// Asks the compositor for the drag, remembering the selection.
    pub(super) fn start_region(&mut self, before: Option<usize>) -> PickerAction {
        self.region.before = Some(before);
        self.model.pressed = None;
        self.rebuild();
        PickerAction::PickRegion
    }

    pub(super) fn region_share_label(&self) -> String {
        match self.region.picked {
            Some((_, region)) => format!("Share {} \u{d7} {} region", region.width, region.height),
            None => "Select a region".to_string(),
        }
    }

    /// The whole-monitor source of `output`, from which the compositor
    /// makes a region source.
    pub(crate) fn monitor_choice(&self, output: &str) -> Option<&SourceChoice> {
        self.choices.iter().find(|choice| {
            choice.source_type == MONITOR
                && matches!(&choice.source, ScreencastSource::Output(name) if name == output)
        })
    }

    /// Takes the drag's answer: the region source, or `None` when the drag
    /// was cancelled.
    pub(crate) fn region_picked(&mut self, choice: Option<SourceChoice>) {
        let before = self.region.before.take();
        let index = self.tabs.iter().enumerate().find_map(|(tab, entries)| {
            let item = entries
                .entries
                .iter()
                .position(|entry| entry.kind == ItemKind::Region)?;
            Some((tab, item, entries.entries[item].choice))
        });
        let (Some((tab, item, slot)), Some(choice)) = (index, choice) else {
            if self.region.picked.is_none() {
                if let (Some(before), Some(selected)) =
                    (before, self.model.selected.get_mut(self.model.active))
                {
                    *selected = before;
                }
            }
            self.rebuild();
            return;
        };
        let ScreencastSource::Region { output, region } = &choice.source else {
            return;
        };
        self.region.picked = Some((output.clone(), *region));
        if slot >= self.choices.len() {
            self.choices.push(choice);
        } else {
            self.choices[slot] = choice;
        }
        self.model.active = tab;
        if let Some(selected) = self.model.selected.get_mut(tab) {
            *selected = Some(item);
        }
        self.rebuild();
    }

    /// The picked area as an outline over its monitor's preview on the
    /// showing tab, frontmost.
    pub(super) fn region_outline(&mut self, scale: f64, alpha: f32) -> Vec<OutputRenderElements> {
        let Some((output, region)) = self.region.picked.clone() else {
            return Vec::new();
        };
        let Some(tab) = self.tabs.get(self.model.active) else {
            return Vec::new();
        };
        let monitor = tab.entries.iter().enumerate().find_map(|(index, entry)| {
            let ItemKind::Monitor(desk) = entry.kind else {
                return None;
            };
            let source = &self.choices.get(entry.choice)?.source;
            matches!(source, ScreencastSource::Output(name) if *name == output)
                .then_some((index, desk))
        });
        let Some((index, desk)) = monitor else {
            return Vec::new();
        };
        let Some(item) = self
            .layout
            .item_rect(self.model.active, index, self.model.scroll())
        else {
            return Vec::new();
        };
        let origin = (self.layout.panel.x, self.layout.panel.y);
        let item = item.offset(origin.0, origin.1);
        let clip = self.layout.content.offset(origin.0, origin.1);
        // The region in the preview's logical space, then physical pixels.
        let fx = item.w as f64 / desk.w.max(1) as f64;
        let fy = item.h as f64 / desk.h.max(1) as f64;
        let x0 = item.x as f64 + region.x as f64 * fx;
        let y0 = item.y as f64 + region.y as f64 * fy;
        let x1 = x0 + region.width as f64 * fx;
        let y1 = y0 + region.height as f64 * fy;
        let px = |value: f64| (value * scale).round() as i32;
        let line = px(OUTLINE).max(1);
        let (x0, y0, x1, y1) = (
            px(x0),
            px(y0),
            px(x1).max(px(x0) + 1),
            px(y1).max(px(y0) + 1),
        );
        let (cx0, cy0) = (px(clip.x as f64), px(clip.y as f64));
        let (cx1, cy1) = (px(clip.right() as f64), px(clip.bottom() as f64));
        let edges = [
            (x0 - line, y0 - line, x1 + line, y0),
            (x0 - line, y1, x1 + line, y1 + line),
            (x0 - line, y0, x0, y1),
            (x1, y0, x1 + line, y1),
        ];
        let mut elements = Vec::new();
        for (buffer, (ex0, ey0, ex1, ey1)) in self.region.outline.iter_mut().zip(edges) {
            let (ex0, ey0) = (ex0.max(cx0), ey0.max(cy0));
            let (ex1, ey1) = (ex1.min(cx1), ey1.min(cy1));
            if ex1 <= ex0 || ey1 <= ey0 {
                continue;
            }
            buffer.update((ex1 - ex0, ey1 - ey0), TEXT);
            elements.push(OutputRenderElements::Dim(
                SolidColorRenderElement::from_buffer(
                    buffer,
                    (ex0, ey0),
                    1.0,
                    alpha,
                    Kind::Unspecified,
                ),
            ));
        }
        elements
    }
}
