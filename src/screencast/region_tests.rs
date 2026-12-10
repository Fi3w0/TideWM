use super::*;

#[test]
fn new_bounds_edges_and_corner() {
    assert!(CastRegion::new(0, 0, 1, 1).is_some());
    assert!(CastRegion::new(-10, 5, 100, 50).is_some());
    assert!(CastRegion::new(0, 0, 0, 10).is_none());
    assert!(CastRegion::new(0, 0, 10, -1).is_none());
    assert!(CastRegion::new(0, 0, i64::from(MAX_REGION_EDGE) + 1, 10).is_none());
    assert!(CastRegion::new(i64::from(i32::MAX), 0, 10, 10).is_none());
    assert!(CastRegion::new(0, i64::MIN, 10, 10).is_none());
}

#[test]
fn clamp_keeps_the_part_on_the_output() {
    let region = CastRegion::new(-20, 100, 200, 2000).unwrap();
    assert_eq!(
        region.clamp_to((1920, 1080)),
        Some(CastRegion {
            x: 0,
            y: 100,
            width: 180,
            height: 980,
        })
    );
    let inside = CastRegion::new(10, 20, 30, 40).unwrap();
    assert_eq!(inside.clamp_to((1920, 1080)), Some(inside));
}

#[test]
fn clamp_rejects_a_region_off_the_output() {
    let region = CastRegion::new(1920, 0, 100, 100).unwrap();
    assert_eq!(region.clamp_to((1920, 1080)), None);
    let above = CastRegion::new(0, -100, 100, 100).unwrap();
    assert_eq!(above.clamp_to((1920, 1080)), None);
}

#[test]
fn describe_reads_like_a_geometry() {
    let region = CastRegion::new(10, 20, 300, 400).unwrap();
    assert_eq!(region.describe(), "300x400+10+20");
}

#[test]
fn the_chooser_protocol_takes_the_same_edge_limit() {
    let protocol = crate::screencast::chooser::protocol::MAX_REGION_EDGE;
    assert_eq!(i64::from(protocol), i64::from(MAX_REGION_EDGE));
}
