//! A live window preview in the screen-share picker.
//!
//! The thumbnail draws the window's own surfaces, scaled into its card and
//! cut to the picker's scrolling grid. The same window is often drawn on
//! the desktop under the picker in the same frame, so the preview carries
//! its own element id: two elements sharing an id would confuse the damage
//! tracker into skipping one of them.

use smithay::{
    backend::renderer::{
        element::{
            utils::{CropRenderElement, RescaleRenderElement},
            Element, Id, Kind, RenderElement, UnderlyingStorage,
        },
        gles::{GlesError, GlesFrame, GlesRenderer},
        utils::{CommitCounter, DamageSet, OpaqueRegions},
    },
    utils::{Buffer, Physical, Point, Rectangle, Scale, Transform},
};

use crate::decoration::RoundedSurfaceElement;

type Inner = CropRenderElement<RescaleRenderElement<RoundedSurfaceElement>>;

/// Keeps picker previews apart from every desktop element of a surface.
const PICKER_NAMESPACE: usize = 0x7069_636b;

pub struct PickerThumbElement {
    inner: Inner,
    id: Id,
}

#[cfg_attr(not(feature = "screencast"), allow(dead_code))]
impl PickerThumbElement {
    pub(crate) fn new(inner: Inner) -> Self {
        let id = inner.id().clone().namespaced(PICKER_NAMESPACE);
        Self { inner, id }
    }
}

impl Element for PickerThumbElement {
    fn id(&self) -> &Id {
        &self.id
    }
    fn current_commit(&self) -> CommitCounter {
        self.inner.current_commit()
    }
    fn location(&self, scale: Scale<f64>) -> Point<i32, Physical> {
        self.inner.location(scale)
    }
    fn src(&self) -> Rectangle<f64, Buffer> {
        self.inner.src()
    }
    fn transform(&self) -> Transform {
        self.inner.transform()
    }
    fn geometry(&self, scale: Scale<f64>) -> Rectangle<i32, Physical> {
        self.inner.geometry(scale)
    }
    fn damage_since(
        &self,
        scale: Scale<f64>,
        commit: Option<CommitCounter>,
    ) -> DamageSet<i32, Physical> {
        self.inner.damage_since(scale, commit)
    }
    fn opaque_regions(&self, scale: Scale<f64>) -> OpaqueRegions<i32, Physical> {
        self.inner.opaque_regions(scale)
    }
    fn alpha(&self) -> f32 {
        self.inner.alpha()
    }
    fn kind(&self) -> Kind {
        self.inner.kind()
    }
}

impl RenderElement<GlesRenderer> for PickerThumbElement {
    fn draw(
        &self,
        frame: &mut GlesFrame<'_, '_>,
        src: Rectangle<f64, Buffer>,
        dst: Rectangle<i32, Physical>,
        damage: &[Rectangle<i32, Physical>],
        opaque_regions: &[Rectangle<i32, Physical>],
        cache: Option<&smithay::utils::user_data::UserDataMap>,
    ) -> Result<(), GlesError> {
        self.inner
            .draw(frame, src, dst, damage, opaque_regions, cache)
    }
    fn underlying_storage(&self, _renderer: &mut GlesRenderer) -> Option<UnderlyingStorage<'_>> {
        // Never scanned out directly: the preview is scaled and clipped.
        None
    }
}
