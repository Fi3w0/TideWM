//! Input device snapshots shared by the IPC query and hotplug events.

use serde::Serialize;
use smithay::reexports::input::{AccelProfile, Device, DeviceCapability, SendEventsMode};

use crate::state::Tide;

#[derive(Serialize)]
pub(crate) struct InputDeviceInfo {
    name: String,
    #[serde(rename = "type")]
    kind: &'static str,
    #[serde(flatten)]
    native: Option<NativeDeviceInfo>,
}

#[derive(Serialize)]
struct NativeDeviceInfo {
    id: String,
    capabilities: Vec<&'static str>,
    vendor_id: u32,
    product_id: u32,
    enabled: bool,
    mapped_output: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    touchpad: Option<TouchpadSettings>,
}

#[derive(Serialize)]
struct TouchpadSettings {
    tap: bool,
    natural_scroll: bool,
    accel_profile: Option<&'static str>,
    accel_speed: Option<f64>,
    disable_while_typing: bool,
}

const CAPABILITIES: [(DeviceCapability, &str); 7] = [
    (DeviceCapability::Keyboard, "keyboard"),
    (DeviceCapability::Pointer, "pointer"),
    (DeviceCapability::Touch, "touch"),
    (DeviceCapability::TabletTool, "tablet-tool"),
    (DeviceCapability::TabletPad, "tablet-pad"),
    (DeviceCapability::Gesture, "gesture"),
    (DeviceCapability::Switch, "switch"),
];

impl TouchpadSettings {
    fn from_device(device: &Device) -> Self {
        Self {
            tap: device.config_tap_enabled(),
            natural_scroll: device.config_scroll_natural_scroll_enabled(),
            accel_profile: match device.config_accel_profile() {
                Some(AccelProfile::Flat) => Some("flat"),
                Some(AccelProfile::Adaptive) => Some("adaptive"),
                _ => None,
            },
            accel_speed: device
                .config_accel_is_available()
                .then(|| device.config_accel_speed()),
            disable_while_typing: device.config_dwt_enabled(),
        }
    }
}

impl Tide {
    pub(crate) fn input_devices(&self) -> Vec<InputDeviceInfo> {
        if self.backend_name == "winit" {
            return [("winit keyboard", "keyboard"), ("winit pointer", "pointer")]
                .into_iter()
                .map(|(name, kind)| InputDeviceInfo {
                    name: name.into(),
                    kind,
                    native: None,
                })
                .collect();
        }

        self.input
            .known_input_devices
            .iter()
            .map(|device| self.input_device_info(device))
            .collect()
    }

    /// Remembers a seat device, refreshes output mappings, and announces
    /// `device-added` the first time the device is seen.
    pub(crate) fn track_input_device(&mut self, device: &Device) {
        let added = !self.input.known_input_devices.contains(device);
        if added {
            self.input.known_input_devices.push(device.clone());
        }
        self.refresh_input_device_outputs();
        if added {
            self.emit_ipc_event(crate::ipc::IpcEvent::DeviceAdded {
                info: self.input_device_info(device),
            });
        }
    }

    /// Forgets a seat device and announces `device-removed` with its last
    /// snapshot, taken before the output mapping is dropped.
    pub(crate) fn untrack_input_device(&mut self, device: &Device) {
        let info = self
            .input
            .known_input_devices
            .iter()
            .position(|known| known == device)
            .map(|index| {
                let device = self.input.known_input_devices.remove(index);
                self.input_device_info(&device)
            });
        self.input.input_device_outputs.remove(device);
        if let Some(info) = info {
            self.emit_ipc_event(crate::ipc::IpcEvent::DeviceRemoved { info });
        }
    }

    pub(crate) fn input_device_info(&self, device: &Device) -> InputDeviceInfo {
        let capabilities: Vec<_> = CAPABILITIES
            .iter()
            .filter_map(|&(capability, name)| device.has_capability(capability).then_some(name))
            .collect();
        // Use the same touchpad test as the input configuration path.
        let touchpad =
            (device.config_tap_finger_count() > 0).then(|| TouchpadSettings::from_device(device));
        let kind = if touchpad.is_some() {
            "touchpad"
        } else if capabilities.contains(&"tablet-tool") || capabilities.contains(&"tablet-pad") {
            "tablet"
        } else {
            ["touch", "pointer", "keyboard", "switch"]
                .into_iter()
                .find(|kind| capabilities.contains(kind))
                .unwrap_or("other")
        };
        InputDeviceInfo {
            name: device.name().into_owned(),
            kind,
            native: Some(NativeDeviceInfo {
                id: device.sysname().into(),
                capabilities,
                vendor_id: device.id_vendor(),
                product_id: device.id_product(),
                enabled: !device
                    .config_send_events_mode()
                    .contains(SendEventsMode::DISABLED),
                mapped_output: self
                    .input
                    .input_device_outputs
                    .get(device)
                    .map(|o| o.name()),
                touchpad,
            }),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::{
        collections::{HashSet, VecDeque},
        io::{BufRead, BufReader, Read},
        os::unix::net::UnixStream,
        time::Duration,
    };

    use serde_json::{json, Value};
    use smithay::reexports::{calloop::EventLoop, wayland_server::Display};

    use super::*;
    use crate::{
        handlers::pointer_fixture::run_isolated,
        ipc::{event_matches, test_response, ConnectionLease, EventKind, IpcEvent, IpcSubscriber},
    };

    fn touchpad() -> InputDeviceInfo {
        InputDeviceInfo {
            name: "Test touchpad".into(),
            kind: "touchpad",
            native: Some(NativeDeviceInfo {
                id: "event7".into(),
                capabilities: vec!["pointer", "gesture"],
                vendor_id: 0x1234,
                product_id: 0x5678,
                enabled: false,
                mapped_output: Some("mapped-output".into()),
                touchpad: Some(TouchpadSettings {
                    tap: true,
                    natural_scroll: false,
                    accel_profile: Some("flat"),
                    accel_speed: Some(0.25),
                    disable_while_typing: true,
                }),
            }),
        }
    }

    fn touchpad_json() -> Value {
        json!({
            "name": "Test touchpad", "type": "touchpad", "id": "event7",
            "capabilities": ["pointer", "gesture"], "vendor_id": 0x1234,
            "product_id": 0x5678, "enabled": false, "mapped_output": "mapped-output",
            "touchpad": {
                "tap": true, "natural_scroll": false, "accel_profile": "flat",
                "accel_speed": 0.25, "disable_while_typing": true
            }
        })
    }

    fn hotplug_events() -> [(IpcEvent, &'static str); 2] {
        [
            (IpcEvent::DeviceAdded { info: touchpad() }, "device-added"),
            (
                IpcEvent::DeviceRemoved { info: touchpad() },
                "device-removed",
            ),
        ]
    }

    #[test]
    fn device_snapshots_and_channels_match_the_wire_format() {
        assert_eq!(json!(touchpad()), touchpad_json());
        assert_eq!(
            json!(InputDeviceInfo {
                name: "winit keyboard".into(),
                kind: "keyboard",
                native: None,
            }),
            json!({"name": "winit keyboard", "type": "keyboard"})
        );
        let pointer = InputDeviceInfo {
            name: "Test pointer".into(),
            kind: "pointer",
            native: Some(NativeDeviceInfo {
                capabilities: vec!["pointer"],
                mapped_output: None,
                touchpad: None,
                ..touchpad().native.unwrap()
            }),
        };
        let pointer = json!(pointer);
        assert!(pointer.get("touchpad").is_none());
        assert!(pointer.get("mapped_output").is_some_and(Value::is_null));
        for (event, name) in hotplug_events() {
            assert_eq!(event.event_name(), name);
            assert!(event_matches(&HashSet::from([EventKind::Device]), &event));
            assert!(!event_matches(&HashSet::from([EventKind::Layout]), &event));
        }
    }

    #[test]
    fn devices_query_and_hotplug_payloads() {
        if run_isolated(
            "TIDEWM_IPC_DEVICES_CHILD",
            concat!(module_path!(), "::devices_query_and_hotplug_payloads"),
            "welcome_hint = false\n",
        ) {
            return;
        }
        let mut event_loop = EventLoop::try_new().unwrap();
        let mut state = Tide::new(&mut event_loop, Display::new().unwrap(), "winit");
        let request = r#"{"request":"devices"}"#;
        state.backend_name = "winit";
        assert_eq!(
            test_response(&mut state, request),
            json!({"ok": true, "data": [
                {"name": "winit keyboard", "type": "keyboard"},
                {"name": "winit pointer", "type": "pointer"}
            ]})
        );
        state.backend_name = "udev";
        assert_eq!(
            test_response(&mut state, request),
            json!({"ok": true, "data": []})
        );

        let subscribe = |state: &mut Tide, id, channel| {
            let (stream, peer) = UnixStream::pair().unwrap();
            stream.set_nonblocking(true).unwrap();
            peer.set_read_timeout(Some(Duration::from_secs(1))).unwrap();
            state.ipc.subscribers.insert(
                id,
                IpcSubscriber {
                    _connection_lease: ConnectionLease::for_test(),
                    stream,
                    filter: HashSet::from([channel]),
                    pending: VecDeque::new(),
                    read_token: None,
                },
            );
            peer
        };
        let mut device_events = BufReader::new(subscribe(&mut state, 0, EventKind::Device));
        let mut layout_events = subscribe(&mut state, 1, EventKind::Layout);
        for (event, name) in hotplug_events() {
            state.emit_ipc_event(event);
            let mut line = String::new();
            device_events.read_line(&mut line).unwrap();
            assert!(line.ends_with('\n'));
            assert_eq!(
                serde_json::from_str::<Value>(&line).unwrap(),
                json!({"event": name, "data": touchpad_json()})
            );
        }
        layout_events.set_nonblocking(true).unwrap();
        assert_eq!(
            layout_events.read(&mut [0]).unwrap_err().kind(),
            std::io::ErrorKind::WouldBlock
        );
    }
}
