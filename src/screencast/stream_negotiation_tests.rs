use super::*;

const TILED: Modifier = Modifier::Unrecognized(0x0100_0000_0000_0001);

fn offer(modifiers: &[Modifier], needs_fixation: bool) -> ModifierOffer {
    ModifierOffer {
        modifiers: modifiers.to_vec(),
        needs_fixation,
    }
}

fn allocation(modifier: Modifier, planes: usize) -> Allocation {
    Allocation { modifier, planes }
}

#[test]
fn a_format_without_modifiers_uses_shared_memory() {
    let step = format_step(None, None, |_| panic!("no test allocation"));
    assert_eq!(step, FormatStep::MemFd);
}

#[test]
fn an_open_choice_is_fixated_to_what_the_allocator_picked() {
    let offered = offer(&[Modifier::Linear, TILED], true);
    let step = format_step(Some(&offered), None, |modifiers| {
        assert_eq!(modifiers, [Modifier::Linear, TILED]);
        Some(allocation(TILED, 2))
    });
    assert_eq!(step, FormatStep::Fixate(allocation(TILED, 2)));
}

#[test]
fn a_confirmed_fixated_modifier_is_used_without_reallocating() {
    let offered = offer(&[TILED], false);
    let step = format_step(Some(&offered), Some(allocation(TILED, 2)), |_| {
        panic!("already tested")
    });
    assert_eq!(step, FormatStep::DmaBuf(allocation(TILED, 2)));
}

#[test]
fn a_single_modifier_is_test_allocated_before_use() {
    let offered = offer(&[Modifier::Linear], false);
    let step = format_step(Some(&offered), Some(allocation(TILED, 2)), |modifiers| {
        assert_eq!(modifiers, [Modifier::Linear]);
        Some(allocation(Modifier::Linear, 1))
    });
    assert_eq!(step, FormatStep::DmaBuf(allocation(Modifier::Linear, 1)));
}

#[test]
fn failed_or_mismatched_allocations_fall_back_to_shared_memory() {
    let open = offer(&[Modifier::Linear, TILED], true);
    assert_eq!(
        format_step(Some(&open), None, |_| None),
        FormatStep::FallBack
    );
    let single = offer(&[Modifier::Linear], false);
    assert_eq!(
        format_step(Some(&single), None, |_| None),
        FormatStep::FallBack
    );
    // An allocator that silently picks another modifier would hand the
    // consumer buffers in a layout it did not agree to.
    assert_eq!(
        format_step(Some(&single), None, |_| Some(allocation(TILED, 1))),
        FormatStep::FallBack
    );
    assert_eq!(
        format_step(Some(&offer(&[], false)), None, |_| None),
        FormatStep::FallBack
    );
}
