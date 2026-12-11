//! A config written with one-line blocks lowers to the same `Config` as
//! the same config written over several lines.

use super::*;

fn lowered(source: &str) -> Config {
    let entries =
        crate::wave::evaluate(source, std::path::Path::new("test.wave")).expect("evaluates");
    Config::from_raw(lower_entries(&entries)).0
}

const INLINE: &str = "gaps = 6
overview { live = true; clip = false zoom = 0.4 }
rule { app_id = kitty max_fps = 30 }
input { touchpad { tap_to_click = false } }
";

const MULTI_LINE: &str = "gaps = 6
overview {
  live = true
  clip = false
  zoom = 0.4
}
rule {
  app_id = kitty
  max_fps = 30
}
input {
  touchpad {
    tap_to_click = false
  }
}
";

#[test]
fn inline_and_multi_line_configs_lower_identically() {
    let (inline, multi) = (lowered(INLINE), lowered(MULTI_LINE));
    assert_eq!(inline.overview, multi.overview);
    assert!(inline.overview.live && !inline.overview.clip);
    assert_eq!(inline.overview.zoom, 0.4);
    assert_eq!(inline.gaps, multi.gaps);
    assert_eq!(inline.window_rules.len(), 1);
    assert_eq!(inline.window_rules.len(), multi.window_rules.len());
    let (rule, other) = (&inline.window_rules[0], &multi.window_rules[0]);
    assert_eq!(rule.app_id.as_deref(), Some("kitty"));
    assert_eq!(rule.app_id, other.app_id);
    assert_eq!(rule.max_fps, Some(super::frame_cap::MaxFps::Fps(30)));
    assert_eq!(rule.max_fps, other.max_fps);
    assert_eq!(inline.input.touchpad.tap_to_click, Some(false));
    assert_eq!(
        inline.input.touchpad.tap_to_click,
        multi.input.touchpad.tap_to_click
    );
}
