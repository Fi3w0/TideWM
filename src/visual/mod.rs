//! TideWM's visual identity, animation, and compositor-owned UI.
//!
//! The modules remain re-exported at the crate root so established paths such
//! as `crate::ripple` and `crate::toast` do not change as part of this physical
//! source-tree reorganization.

pub(crate) mod animation;
pub(crate) mod backdrop;
mod bundled_font;
pub(crate) mod buoyancy;
pub(crate) mod cascade_transition;
pub(crate) mod caustics;
pub(crate) mod compass;
pub(crate) mod currents;
pub(crate) mod decoration;
pub(crate) mod depth;
pub(crate) mod depth_background;
pub(crate) mod depth_deck;
mod depth_decoder;
pub(crate) mod depth_transition;
pub(crate) mod error_overlay;
pub(crate) mod float_clock;
#[cfg(test)]
mod float_fling_tests;
pub(crate) mod float_physics;
mod font_fallback;
pub(crate) mod frost_glass;
pub(crate) mod minimap;
pub(crate) mod ocean_canvas;
pub(crate) mod ocean_chip;
mod outline_raster;
pub(crate) mod output_shader;
pub(crate) mod overview;
pub(crate) mod overview_title;
pub(crate) mod picker_thumb;
pub(crate) mod raster;
pub(crate) mod region_mask;
pub(crate) mod region_overlay;
pub(crate) mod ripple;
pub(crate) mod shader_effect;
pub(crate) mod shadow;
#[cfg(feature = "screencast")]
pub(crate) mod source_picker;
pub(crate) mod spring;
pub(crate) mod sway;
pub(crate) mod swim;
pub(crate) mod tab_strip;
pub(crate) mod text;
pub(crate) mod toast;
pub(crate) mod ui_theme;
pub(crate) mod viscosity;
pub(crate) mod wallpaper;
pub(crate) mod water_glass;
pub(crate) mod welcome;
pub(crate) mod window_animation;
pub(crate) mod workspace_transition;
