//! Name-ownership tests on a private `dbus-daemon`, never the real session bus.

use std::io::{BufRead, BufReader};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use super::*;

struct PrivateBus {
    daemon: Child,
    address: String,
}

impl PrivateBus {
    /// `None` when `dbus-daemon` is not installed; the test then skips.
    fn start() -> Option<Self> {
        let mut daemon = Command::new("dbus-daemon")
            .args(["--session", "--nofork", "--print-address"])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .spawn()
            .ok()?;
        let mut address = String::new();
        BufReader::new(daemon.stdout.take()?)
            .read_line(&mut address)
            .ok()?;
        let address = address.trim().to_string();
        if address.is_empty() {
            let _ = daemon.kill();
            let _ = daemon.wait();
            return None;
        }
        Some(Self { daemon, address })
    }

    fn connect(&self) -> Connection {
        async_io::block_on(async {
            zbus::connection::Builder::address(self.address.as_str())
                .unwrap()
                .build()
                .await
                .unwrap()
        })
    }
}

impl Drop for PrivateBus {
    fn drop(&mut self) {
        let _ = self.daemon.kill();
        let _ = self.daemon.wait();
    }
}

fn owner_of(connection: &Connection, name: &'static str) -> Option<String> {
    async_io::block_on(async {
        let proxy = DBusProxy::new(connection).await.unwrap();
        proxy
            .get_name_owner(name.try_into().unwrap())
            .await
            .ok()
            .map(|owner| owner.to_string())
    })
}

fn unique(connection: &Connection) -> String {
    connection.unique_name().unwrap().to_string()
}

/// Polls the bus for up to five seconds. The code under test never polls.
fn wait_for_owner(observer: &Connection, name: &'static str, expected: &str) -> bool {
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        if owner_of(observer, name).as_deref() == Some(expected) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    false
}

fn group(name: &'static str) -> NameGroup {
    NameGroup {
        names: Box::leak(Box::new([name])),
        what: "test service",
    }
}

#[test]
fn second_instance_cannot_steal_a_name() {
    const NAME: &str = "org.tidewm.Test.Steal";
    let Some(bus) = PrivateBus::start() else {
        eprintln!("skipped: dbus-daemon not installed");
        return;
    };
    let (first, second) = (bus.connect(), bus.connect());
    assert_eq!(
        async_io::block_on(claim(&first, NAME)).unwrap(),
        Claim::Owner
    );
    assert_eq!(
        async_io::block_on(claim(&second, NAME)).unwrap(),
        Claim::Queued
    );
    assert_eq!(owner_of(&second, NAME), Some(unique(&first)));
    // Zbus's own default flags (what the old code used) must not take it either.
    let thief = bus.connect();
    assert!(async_io::block_on(thief.request_name(NAME)).is_err());
    assert_eq!(owner_of(&second, NAME), Some(unique(&first)));
}

#[test]
fn queued_instance_acquires_when_owner_exits() {
    const NAME: &str = "org.tidewm.Test.Handover";
    let Some(bus) = PrivateBus::start() else {
        eprintln!("skipped: dbus-daemon not installed");
        return;
    };
    let (first, second) = (bus.connect(), bus.connect());
    async_io::block_on(claim(&first, NAME)).unwrap();
    async_io::block_on(claim(&second, NAME)).unwrap();
    let successor = unique(&second);
    async_io::block_on(first.graceful_shutdown());
    assert!(wait_for_owner(&second, NAME, &successor));
}

#[test]
fn serve_reclaims_a_name_after_a_forced_release() {
    const NAME: &str = "org.tidewm.Test.Reclaim";
    let Some(bus) = PrivateBus::start() else {
        eprintln!("skipped: dbus-daemon not installed");
        return;
    };
    let (service, observer) = (bus.connect(), bus.connect());
    service
        .executor()
        .spawn(serve(service.clone(), group(NAME)), "test names")
        .detach();
    assert!(wait_for_owner(&observer, NAME, &unique(&service)));

    assert!(async_io::block_on(service.release_name(NAME)).unwrap());
    // Nobody else wants it, so the watcher takes it back.
    assert!(wait_for_owner(&observer, NAME, &unique(&service)));
}

#[test]
fn serve_queues_behind_a_foreign_owner_then_takes_over() {
    const NAME: &str = "org.tidewm.Test.Foreign";
    let Some(bus) = PrivateBus::start() else {
        eprintln!("skipped: dbus-daemon not installed");
        return;
    };
    let (foreign, service) = (bus.connect(), bus.connect());
    async_io::block_on(foreign.request_name(NAME)).unwrap();
    service
        .executor()
        .spawn(serve(service.clone(), group(NAME)), "test names")
        .detach();
    // Give the service time to queue, then check it did not replace the owner.
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(owner_of(&service, NAME), Some(unique(&foreign)));

    let successor = unique(&service);
    async_io::block_on(foreign.graceful_shutdown());
    assert!(wait_for_owner(&service, NAME, &successor));
}
