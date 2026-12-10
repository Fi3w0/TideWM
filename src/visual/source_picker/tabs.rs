//! Sorts a request's sources into the picker's tabs.

use super::{
    geometry::{ItemKind, Rect, REGION_LABEL},
    CardText, Entry, Tab,
};
use crate::screencast::{
    chooser::{MONITOR, VIRTUAL},
    ScreencastSource, SourceChoice,
};

/// Screens (the monitors left to right as they sit on the desk, then the
/// region and virtual screen buttons) and Windows; a request that offers
/// only one of them gets a single tab. The region button, when `region`
/// is on, gets the choice index one past `choices`: its source is made
/// when a region is picked.
pub(super) fn build_tabs(
    choices: &[SourceChoice],
    mut texts: Vec<CardText>,
    region: bool,
) -> Vec<Tab> {
    texts.resize_with(choices.len(), || CardText {
        title: String::new(),
        detail: String::new(),
        icon: None,
        desk: None,
    });
    let mut screens = Vec::new();
    let mut virtuals = Vec::new();
    let mut windows = Vec::new();
    for (index, (choice, text)) in choices.iter().zip(texts).enumerate() {
        let (kind, list) = match choice.source_type {
            MONITOR => {
                // A monitor with no known place goes after the others.
                let desk = text.desk.map_or(
                    Rect::new(
                        i32::MAX / 4 + index as i32,
                        0,
                        choice.width.max(1) as i32,
                        choice.height.max(1) as i32,
                    ),
                    |rect| Rect::new(rect.loc.x, rect.loc.y, rect.size.w, rect.size.h),
                );
                (ItemKind::Monitor(desk), &mut screens)
            }
            VIRTUAL => (ItemKind::Virtual, &mut virtuals),
            _ => (ItemKind::Card, &mut windows),
        };
        list.push(Entry {
            choice: index,
            kind,
            title: text.title,
            detail: text.detail,
            icon: text.icon,
        });
    }
    screens.sort_by_key(|entry| match entry.kind {
        ItemKind::Monitor(rect) => (rect.x, rect.y),
        _ => (i32::MAX, i32::MAX),
    });
    // Windows come out of a hash map; keep their order stable.
    windows.sort_by_key(|entry| match choices[entry.choice].source {
        ScreencastSource::Window(id) => id,
        _ => u64::MAX,
    });
    if region {
        screens.push(Entry {
            choice: choices.len(),
            kind: ItemKind::Region,
            title: REGION_LABEL.to_string(),
            detail: String::new(),
            icon: None,
        });
    }
    screens.extend(virtuals);
    [("Screens", screens), ("Windows", windows)]
        .into_iter()
        .filter(|(_, entries)| !entries.is_empty())
        .map(|(label, entries)| Tab {
            label,
            count: entries
                .iter()
                .filter(|entry| matches!(entry.kind, ItemKind::Monitor(_) | ItemKind::Card))
                .count(),
            entries,
        })
        .collect()
}
