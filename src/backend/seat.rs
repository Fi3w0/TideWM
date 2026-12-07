//! The name TideWM's `wl_seat` carries. A native session takes it from
//! libseat (`seat0`, or `seatN` on a multiseat machine), the way niri does;
//! the nested backend has no logind seat and keeps `winit`.

use smithay::backend::session::{
    libseat::{LibSeatSession, LibSeatSessionNotifier},
    Session,
};

/// The native libseat session and its event source.
pub type NativeSession = (LibSeatSession, LibSeatSessionNotifier);

/// The seat name of a nested session.
const NESTED_SEAT: &str = "winit";

/// Opens the libseat session unless `nested`, before `Tide::new` creates the
/// seat, and returns it with the seat name for `wl_seat`.
pub fn open(nested: bool) -> Result<(Option<NativeSession>, String), Box<dyn std::error::Error>> {
    if nested {
        return Ok((None, NESTED_SEAT.to_owned()));
    }
    let (session, notifier) = LibSeatSession::new()
        .map_err(|e| format!("Failed to create a session (are you running from a TTY?): {e}"))?;
    let seat_name = session.seat();
    Ok((Some((session, notifier)), seat_name))
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_nested_session_opens_no_libseat_session_and_keeps_winit() {
        let (session, seat_name) = super::open(true).unwrap();
        assert!(session.is_none());
        assert_eq!(seat_name, "winit");
    }
}
