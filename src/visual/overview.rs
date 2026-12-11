//! CPU-rendered schematic workspace grid for one output. It is rebuilt only
//! when toggled, and draws tiled layout rectangles and titles rather than
//! live client textures. Floating windows and runtime fullscreen, maximize,
//! and pseudo-tile overrides are therefore omitted.
//!
//! The minimap reuses the raster helpers below for the same visual language.
//! They now live in `raster.rs`.

use crate::raster::{draw_label, fill_rect, put_pixel, rgba, stroke_rect};
use fontdue::Font;
use smithay::{
    backend::allocator::Fourcc,
    backend::renderer::element::{
        memory::{MemoryRenderBuffer, MemoryRenderBufferRenderElement},
        Kind,
    },
    backend::renderer::gles::GlesRenderer,
    utils::{Logical, Rectangle, Transform},
};

const BG_RGBA: (u8, u8, u8, u8) = (10, 10, 12, 220);
const CELL_BG: (u8, u8, u8) = (30, 30, 34);
const CELL_ACTIVE_BORDER: (u8, u8, u8) = (60, 170, 200); // same water-palette accent as Toast's Info kind
const CELL_BORDER: (u8, u8, u8) = (70, 70, 76);
const WINDOW_BG: (u8, u8, u8) = (52, 52, 58);
const WINDOW_BORDER: (u8, u8, u8) = (100, 100, 108);
const CELL_BORDER_PX: i32 = 2;
const WINDOW_BORDER_PX: i32 = 1;

/// One workspace's grid cell: its own on-canvas area, whether it's the
/// output's currently active workspace (drawn with a highlighted border,
/// same idea as `tab_strip`'s active segment), and its windows' rects
/// (already computed at cell scale) plus titles.
pub struct OverviewCell {
    pub workspace: u32,
    pub area: Rectangle<i32, Logical>,
    pub active: bool,
    pub windows: Vec<(Rectangle<i32, Logical>, String)>,
}

pub struct Overview {
    /// Which output this was built for -- a render loop iterating every
    /// output must only draw this on the one it matches, not all of them
    /// (it's sized and laid out for exactly one output's mode).
    output_name: String,
    #[cfg(feature = "accessibility")]
    workspaces: Vec<u32>,
    buffer: MemoryRenderBuffer,
}

impl Overview {
    pub fn build(output_name: String, cells: &[OverviewCell], output_size: (i32, i32)) -> Self {
        let (width, height) = output_size;
        let mut pixels = vec![0u8; (width * height * 4) as usize];

        for y in 0..height {
            for x in 0..width {
                put_pixel(&mut pixels, width, x, y, BG_RGBA);
            }
        }

        let font = crate::toast::font();
        for cell in cells {
            draw_cell(&mut pixels, width, height, font, cell);
        }

        let buffer = MemoryRenderBuffer::from_slice(
            &pixels,
            Fourcc::Argb8888,
            (width, height),
            1,
            Transform::Normal,
            None,
        );
        Self {
            output_name,
            #[cfg(feature = "accessibility")]
            workspaces: cells.iter().map(|cell| cell.workspace).collect(),
            buffer,
        }
    }

    pub fn output_name(&self) -> &str {
        &self.output_name
    }

    #[cfg(feature = "accessibility")]
    pub(crate) fn workspaces(&self) -> &[u32] {
        &self.workspaces
    }

    pub fn render_element(
        &self,
        renderer: &mut GlesRenderer,
    ) -> Option<MemoryRenderBufferRenderElement<GlesRenderer>> {
        MemoryRenderBufferRenderElement::from_buffer(
            renderer,
            (0.0, 0.0),
            &self.buffer,
            None,
            None,
            None,
            Kind::Unspecified,
        )
        .ok()
    }
}

fn draw_cell(pixels: &mut [u8], canvas_w: i32, canvas_h: i32, font: &Font, cell: &OverviewCell) {
    let border = if cell.active {
        CELL_ACTIVE_BORDER
    } else {
        CELL_BORDER
    };
    fill_rect(pixels, canvas_w, canvas_h, cell.area, rgba(CELL_BG));
    stroke_rect(
        pixels,
        canvas_w,
        canvas_h,
        cell.area,
        border,
        CELL_BORDER_PX,
    );

    for (rect, title) in &cell.windows {
        fill_rect(pixels, canvas_w, canvas_h, *rect, rgba(WINDOW_BG));
        stroke_rect(
            pixels,
            canvas_w,
            canvas_h,
            *rect,
            WINDOW_BORDER,
            WINDOW_BORDER_PX,
        );
        draw_label(pixels, canvas_w, canvas_h, font, title, *rect);
    }
}
