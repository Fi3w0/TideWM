//! What a screencast stream does when its consumer picks a format.
//!
//! PipeWire's DMA-BUF modifier negotiation: the producer offers every
//! modifier it can render into; a consumer that can import several leaves
//! the choice open (`DONT_FIXATE`), the producer test-allocates to pick one
//! and offers that single modifier back; once the consumer confirms it the
//! producer allocates buffers in it. Whenever a test allocation fails the
//! stream renegotiates with shared memory only, so a cast never ends
//! because of DMA-BUF.

use smithay::backend::allocator::Modifier;

use super::stream_pods::ModifierOffer;

/// A modifier a test allocation produced and how many planes it has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Allocation {
    pub(super) modifier: Modifier,
    pub(super) planes: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum FormatStep {
    /// Offer this single modifier back and wait for the consumer to take it.
    Fixate(Allocation),
    /// Allocate DMA-BUF buffers in this modifier.
    DmaBuf(Allocation),
    /// Allocate shared-memory buffers.
    MemFd,
    /// DMA-BUF cannot be allocated: offer shared memory only.
    FallBack,
}

/// Decides the next step for a negotiated format. `fixated` is the modifier
/// this stream offered back earlier; `test_allocate` tries to allocate one
/// buffer in any of the given modifiers and reports the one it used.
pub(super) fn format_step(
    offer: Option<&ModifierOffer>,
    fixated: Option<Allocation>,
    test_allocate: impl FnOnce(&[Modifier]) -> Option<Allocation>,
) -> FormatStep {
    let Some(offer) = offer else {
        return FormatStep::MemFd;
    };
    if offer.needs_fixation {
        return match test_allocate(&offer.modifiers) {
            Some(allocation) => FormatStep::Fixate(allocation),
            None => FormatStep::FallBack,
        };
    }
    // A confirmed format carries one modifier (PipeWire fixates any choice
    // left to its default, which is listed first).
    let Some(&modifier) = offer.modifiers.first() else {
        return FormatStep::FallBack;
    };
    if let Some(fixated) = fixated.filter(|fixated| fixated.modifier == modifier) {
        return FormatStep::DmaBuf(fixated);
    }
    match test_allocate(&[modifier]) {
        Some(allocation) if allocation.modifier == modifier => FormatStep::DmaBuf(allocation),
        _ => FormatStep::FallBack,
    }
}

#[cfg(test)]
#[path = "stream_negotiation_tests.rs"]
mod tests;
