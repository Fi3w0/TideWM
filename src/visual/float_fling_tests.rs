//! Replays a floating-window fling through the full-tier integrator at the
//! frame cadences of a real mixed-refresh desktop and checks that the drawn
//! offset follows the true trajectory frame by frame.
//!
//! The same kicks (a 1 kHz pointer stream, as the move grab delivers them)
//! drive a finely stepped reference. A scheme is smooth when each frame's
//! displacement matches the reference's displacement over the same frame
//! interval: a repeated frame (no step that frame) or a double step shows up
//! as a displacement error of a full step's travel.

use super::float_clock::{advance_for, plan_substeps, MAX_ADVANCE};
use super::float_physics::{resolve_edge_collision, step_body, FloatBody};
use std::time::{Duration, Instant};

const STIFFNESS: f64 = 101.0; // (2 pi * 1.6)^2, the `physics { }` default
const DRAG: f64 = 6.0; // 2 * damping 3.0
const MAX_OFFSET: f64 = 24.0;
const RESTITUTION: f64 = 0.3;
const RESPONSE: f64 = 0.08;
const LEGACY_STEP: f64 = 1.0 / 120.0;
/// Window anchor and output edge: the fling drives the body into the edge.
const ANCHOR: (f64, f64, f64, f64) = (1500.0, 400.0, 900.0, 500.0);
const OUTPUT: (f64, f64, f64, f64) = (0.0, 0.0, 2560.0, 1440.0);

/// One pointer motion event per millisecond for 220 ms at 1.5 px per event
/// (1500 px/s), the way a real drag arrives. Time in seconds, delta in px.
fn drag_kicks() -> Vec<(f64, f64)> {
    (0..300).map(|ms| (ms as f64 / 1000.0, 6.0)).collect()
}

fn advance_one(body: &mut FloatBody, dt: f64) {
    step_body(body, (0.0, 0.0), STIFFNESS, DRAG, MAX_OFFSET, dt);
    let rect = (
        ANCHOR.0 + body.offset.0,
        ANCHOR.1 + body.offset.1,
        ANCHOR.2,
        ANCHOR.3,
    );
    resolve_edge_collision(rect, &mut body.velocity, OUTPUT, RESTITUTION);
}

/// The trajectory with a 0.25 ms step and every kick applied at its instant.
fn reference(kicks: &[(f64, f64)], times: &[f64]) -> Vec<f64> {
    const DT: f64 = 0.000_25;
    let mut body = FloatBody::at_rest();
    let mut next_kick = 0;
    let mut t = 0.0;
    times
        .iter()
        .map(|&target| {
            while t + DT <= target + 1e-12 {
                while next_kick < kicks.len() && kicks[next_kick].0 <= t + 1e-12 {
                    body.kick((kicks[next_kick].1, 0.0), RESPONSE);
                    next_kick += 1;
                }
                advance_one(&mut body, DT);
                t += DT;
            }
            body.offset.0
        })
        .collect()
}

/// What shipped before: a fixed 1/120 s step with the remainder carried over
/// and never drawn. `calls` holds every update instant; `sample_at` marks
/// the instants whose offset is drawn.
fn run_legacy(kicks: &[(f64, f64)], calls: &[(f64, bool)]) -> Vec<f64> {
    run(kicks, calls, |body, elapsed, accum| {
        *accum = (*accum + elapsed).min(LEGACY_STEP * 8.0);
        while *accum >= LEGACY_STEP {
            *accum -= LEGACY_STEP;
            advance_one(body, LEGACY_STEP);
        }
        true
    })
}

/// The shipped stepper: advance exactly to the call time.
fn run_exact(kicks: &[(f64, f64)], calls: &[(f64, bool)]) -> Vec<f64> {
    let base = Instant::now();
    run(kicks, calls, move |body, elapsed, _| {
        if advance_for(base, base + Duration::from_secs_f64(elapsed)).is_none() {
            return false;
        }
        let (count, dt) = plan_substeps(elapsed.min(MAX_ADVANCE));
        for _ in 0..count {
            advance_one(body, dt);
        }
        true
    })
}

fn run(
    kicks: &[(f64, f64)],
    calls: &[(f64, bool)],
    mut advance: impl FnMut(&mut FloatBody, f64, &mut f64) -> bool,
) -> Vec<f64> {
    let mut body = FloatBody::at_rest();
    let mut accum = 0.0;
    let mut last = 0.0;
    let mut next_kick = 0;
    let mut drawn = Vec::new();
    for &(t, sampled) in calls {
        while next_kick < kicks.len() && kicks[next_kick].0 <= t {
            body.kick((kicks[next_kick].1, 0.0), RESPONSE);
            next_kick += 1;
        }
        if advance(&mut body, t - last, &mut accum) {
            last = t;
        }
        if sampled {
            drawn.push(body.offset.0);
        }
    }
    drawn
}

fn steady(hz: f64, seconds: f64) -> Vec<(f64, bool)> {
    let n = (seconds * hz) as usize;
    (1..=n).map(|i| (i as f64 / hz, true)).collect()
}

/// Both outputs render and advance the clocks; only HDMI's frames are drawn.
fn two_outputs(seconds: f64) -> Vec<(f64, bool)> {
    let mut calls: Vec<(f64, bool)> = steady(144.0, seconds);
    calls.extend(
        steady(180.0, seconds)
            .into_iter()
            .map(|(t, _)| (t + 0.0013, false)),
    );
    calls.sort_by(|a, b| a.0.total_cmp(&b.0));
    calls
}

/// A 144 Hz stream with one missed vblank and a late frame.
fn with_drops(seconds: f64) -> Vec<(f64, bool)> {
    steady(144.0, seconds)
        .into_iter()
        .filter(|&(t, _)| (t * 144.0).round() as u64 != 40)
        .map(|(t, s)| {
            if (t * 144.0).round() as u64 == 90 {
                (t + 0.0031, s)
            } else {
                (t, s)
            }
        })
        .collect()
}

/// Worst per-frame displacement error against the reference, and the number
/// of frames that failed to move while the reference was clearly moving.
fn hitches(drawn: &[f64], calls: &[(f64, bool)], kicks: &[(f64, f64)]) -> (f64, usize) {
    let times: Vec<f64> = calls.iter().filter(|c| c.1).map(|c| c.0).collect();
    let truth = reference(kicks, &times);
    let mut worst: f64 = 0.0;
    let mut repeats = 0;
    for i in 1..drawn.len() {
        let got = drawn[i] - drawn[i - 1];
        let want = truth[i] - truth[i - 1];
        worst = worst.max((got - want).abs());
        if want.abs() > 0.5 && got.abs() < 0.05 {
            repeats += 1;
        }
    }
    (worst, repeats)
}

fn schedules() -> Vec<(&'static str, Vec<(f64, bool)>)> {
    vec![
        ("144 Hz", steady(144.0, 2.0)),
        ("180 Hz", steady(180.0, 2.0)),
        ("144 Hz + 180 Hz outputs", two_outputs(2.0)),
        ("144 Hz with a dropped and a late frame", with_drops(2.0)),
    ]
}

#[test]
fn legacy_fixed_step_draws_each_frame_off_its_own_instant() {
    // Documents the defect this module guards against: the carried-remainder
    // scheme draws every frame up to one 1/120 s step stale by a varying
    // amount, so the per-frame travel is wrong by a large share of itself.
    let kicks = drag_kicks();
    for (name, calls) in schedules() {
        let drawn = run_legacy(&kicks, &calls);
        let (worst, repeats) = hitches(&drawn, &calls, &kicks);
        eprintln!(
            "legacy {name}: worst displacement error {worst:.3} px, {repeats} repeated frames"
        );
        assert!(
            worst > 0.15,
            "{name}: expected the legacy error, got {worst}"
        );
    }
}

#[test]
fn fling_displacement_tracks_the_reference_on_every_frame() {
    let kicks = drag_kicks();
    for (name, calls) in schedules() {
        let drawn = run_exact(&kicks, &calls);
        let (worst, repeats) = hitches(&drawn, &calls, &kicks);
        eprintln!(
            "exact {name}: worst displacement error {worst:.3} px, {repeats} repeated frames"
        );
        assert_eq!(repeats, 0, "{name}: frames repeated while moving");
        assert!(worst < 0.15, "{name}: displacement error {worst:.3} px");
    }
}

#[test]
fn fling_offset_stays_inside_the_cap_and_settles() {
    let kicks = drag_kicks();
    let calls = steady(144.0, 6.0);
    let drawn = run_exact(&kicks, &calls);
    assert!(drawn.iter().all(|x| x.abs() <= MAX_OFFSET + 1e-6));
    assert!(drawn.last().unwrap().abs() < 0.25, "the body comes to rest");
}
