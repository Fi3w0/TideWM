use super::Action;

/// `create-virtual-output:<mode>` or `create-virtual-output:<name>:<mode>`,
/// where `<mode>` is `1920x1080` or `1920x1080@60`.
pub(super) fn parse_create_virtual_output(rest: &str) -> Option<Action> {
    let (name, mode) = match rest.split_once(':') {
        Some((name, mode)) => {
            let name = name.trim();
            if !crate::config::valid_virtual_output_name(name) {
                return None;
            }
            (Some(name.to_string()), mode)
        }
        None => (None, rest),
    };
    let (width, height, refresh) = crate::config::parse_mode_str(mode.trim())?;
    let refresh_mhz = match refresh {
        Some(hz) => {
            let mhz = (hz * 1000.0).round();
            if !(1.0..=f64::from(u32::MAX)).contains(&mhz) {
                return None;
            }
            Some(mhz as u32)
        }
        None => None,
    };
    Some(Action::CreateVirtualOutput {
        name,
        width,
        height,
        refresh_mhz,
    })
}
