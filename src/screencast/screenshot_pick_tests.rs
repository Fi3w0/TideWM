use super::*;
use std::net::Shutdown;

#[test]
fn a_picked_pixel_becomes_portal_unit_values() {
    let line = r##"{"ok":true,"data":{"r":255,"g":0,"b":51,"a":255,"hex":"#ff0033"}}"##;
    assert_eq!(parse_color(line), Ok(Some((1.0, 0.0, 51.0 / 255.0))));
}

#[test]
fn a_pick_that_ended_without_a_pixel_is_not_an_error() {
    assert_eq!(parse_color(r#"{"ok":true,"data":null}"#), Ok(None));
}

#[test]
fn error_replies_and_bad_lines_are_errors() {
    assert_eq!(
        parse_color(r#"{"ok":false,"error":"the session is locked"}"#),
        Err("the session is locked".to_string())
    );
    assert!(parse_color("not json").is_err());
    assert!(parse_color(r#"{"ok":true,"data":{"r":300,"g":0,"b":0}}"#).is_err());
    assert!(parse_color(r#"{"ok":true,"data":{"r":1,"g":2}}"#).is_err());
}

#[test]
fn the_reply_line_is_read_up_to_its_newline_and_a_closed_socket_is_an_error() {
    let (ours, mut theirs) = UnixStream::pair().unwrap();
    std::io::Write::write_all(&mut theirs, b"{\"ok\":true,\"data\":null}\nextra").unwrap();
    assert_eq!(read_reply(ours).unwrap(), "{\"ok\":true,\"data\":null}\n");
    let (ours, theirs) = UnixStream::pair().unwrap();
    drop(theirs);
    assert!(read_reply(ours).is_err());
}

#[test]
fn shutting_our_end_ends_the_read_and_the_other_end_sees_hangup() {
    let (ours, theirs) = UnixStream::pair().unwrap();
    let reader = ours.try_clone().unwrap();
    let waiting = std::thread::spawn(move || read_reply(reader));
    std::thread::sleep(Duration::from_millis(50));
    ours.shutdown(Shutdown::Both).unwrap();
    assert!(waiting.join().unwrap().is_err());

    // The compositor's `pick_waiting` polls for exactly this.
    use std::os::fd::AsRawFd;
    let mut poll = libc::pollfd {
        fd: theirs.as_raw_fd(),
        events: 0,
        revents: 0,
    };
    // Safety: one valid pollfd for a live fd, zero timeout.
    let ready = unsafe { libc::poll(&mut poll, 1, 0) };
    assert!(ready > 0);
    assert_ne!(poll.revents & (libc::POLLHUP | libc::POLLERR), 0);
}
