//! Wire-level helpers for the pointer fixture: registry binding and an
//! unasserted read that lets a test observe a protocol error.

use std::{io::Read, time::Duration};

use super::pointer_fixture::{string, Fixture, NEXT_ID};

impl Fixture {
    pub(super) fn dispatch_raw(&mut self) -> Vec<(u32, u16, Vec<u8>)> {
        self.event_loop
            .dispatch(Some(Duration::ZERO), &mut self.state)
            .unwrap();
        self.state.display_handle.flush_clients().unwrap();
        let mut bytes = Vec::new();
        let mut buffer = [0; 4096];
        loop {
            match self.peer.read(&mut buffer) {
                Ok(n) if n > 0 => bytes.extend_from_slice(&buffer[..n]),
                Ok(0) if !bytes.is_empty() => break,
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => break,
                other => panic!("unexpected Wayland read: {other:?}"),
            }
        }
        let mut events = Vec::new();
        let mut offset = 0;
        while offset < bytes.len() {
            let object = u32::from_ne_bytes(bytes[offset..offset + 4].try_into().unwrap());
            let header = u32::from_ne_bytes(bytes[offset + 4..offset + 8].try_into().unwrap());
            let size = (header >> 16) as usize;
            assert!(size >= 8 && offset + size <= bytes.len());
            let body = bytes[offset + 8..offset + size].to_vec();
            events.push((object, header as u16, body));
            offset += size;
        }
        events
    }

    pub(super) fn bind_test_global(&mut self, interface: &str) -> u32 {
        let globals = self.registry_globals(NEXT_ID);
        self.bind_global(NEXT_ID, &globals, interface, NEXT_ID + 1, 1);
        NEXT_ID + 1
    }

    pub(super) fn registry_globals(&mut self, registry: u32) -> Vec<(String, u32)> {
        self.request(1, 1, &[registry], &[]);
        self.dispatch()
            .into_iter()
            .filter(|(object, opcode, _)| (*object, *opcode) == (registry, 0))
            .map(|(_, _, body)| {
                let name = u32::from_ne_bytes(body[..4].try_into().unwrap());
                let length = u32::from_ne_bytes(body[4..8].try_into().unwrap()) as usize;
                (
                    String::from_utf8(body[8..8 + length - 1].to_vec()).unwrap(),
                    name,
                )
            })
            .collect()
    }

    pub(super) fn bind_global(
        &mut self,
        registry: u32,
        globals: &[(String, u32)],
        interface: &str,
        id: u32,
        version: u32,
    ) {
        let name = globals
            .iter()
            .find(|(candidate, _)| candidate == interface)
            .unwrap_or_else(|| panic!("{interface} not advertised"))
            .1;
        let mut tail = string(interface);
        tail.extend_from_slice(&version.to_ne_bytes());
        tail.extend_from_slice(&id.to_ne_bytes());
        self.request(registry, 0, &[name], &tail);
    }
}
