#!/usr/bin/env bash
# Builds TideWM and installs it (binary, Wayland session entry, session
# icon) so a display manager (SDDM, GDM, greetd) launches the latest build.
# Re-run this instead of repeating README.md's "Building"/"Running" steps by
# hand after every change; log out and pick TideWM again afterward to use it.
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")"

# The `screencast` feature is off by default (it pulls in the zbus async
# runtime and PipeWire threads); without it there is no portal screencast
# interface at all and OBS sees "No capture sources available". Enable it
# here so the installed compositor can screen-share.
cargo build --release --locked --features screencast

sudo install -Dm755 target/release/TideWM /usr/local/bin/TideWM
sudo install -Dm755 target/release/tidectl /usr/local/bin/tidectl
sudo install -Dm644 share/wayland-sessions/tidewm.desktop /usr/share/wayland-sessions/tidewm.desktop
sudo install -Dm644 share/icons/tidewm.png /usr/share/pixmaps/tidewm.png
sudo install -Dm644 LICENSE /usr/local/share/licenses/tidewm/LICENSE
sudo install -Dm644 share/icons/LICENSE /usr/local/share/licenses/tidewm/LOGO-NOTICE
sudo install -Dm644 LICENSES/CC-BY-SA-4.0.txt /usr/local/share/licenses/tidewm/CC-BY-SA-4.0.txt
sudo install -Dm644 assets/fonts/OFL-LICENSE.txt /usr/local/share/licenses/tidewm/OFL-LICENSE.txt
sudo install -Dm644 LICENSING.md /usr/local/share/doc/tidewm/LICENSING.md

# The `screencast` feature built above is unreachable without these: they're
# what tells xdg-desktop-portal TideWM implements ScreenCast itself, instead
# of falling through to gtk and reporting no capture sources.
sudo install -Dm644 share/xdg-desktop-portal/tidewm.portal /usr/share/xdg-desktop-portal/portals/tidewm.portal
sudo install -Dm644 share/xdg-desktop-portal/tidewm-portals.conf /usr/share/xdg-desktop-portal/tidewm-portals.conf

# Protocol schemas and an example for `screencast { chooser_cmd }`.
sudo install -Dm644 share/tidewm/chooser/request.schema.json /usr/local/share/tidewm/chooser/request.schema.json
sudo install -Dm644 share/tidewm/chooser/response.schema.json /usr/local/share/tidewm/chooser/response.schema.json
sudo install -Dm644 share/tidewm/chooser/examples/sample-request.json /usr/local/share/tidewm/chooser/examples/sample-request.json
sudo install -Dm755 share/tidewm/chooser/examples/dmenu-chooser.py /usr/local/share/tidewm/chooser/examples/dmenu-chooser.py
sudo install -Dm755 share/tidewm/chooser/examples/ipc-chooser.py /usr/local/share/tidewm/chooser/examples/ipc-chooser.py

# Always supply the data, but preserve an existing administrator profile.
sudo install -Dm644 share/nvidia/50-tidewm.json /usr/local/share/tidewm/nvidia/50-tidewm.json
nvidia_profile=/etc/nvidia/nvidia-application-profiles-rc.d/50-tidewm.json
if [[ ! -e "$nvidia_profile" && ! -L "$nvidia_profile" ]]; then
    sudo install -Dm644 share/nvidia/50-tidewm.json "$nvidia_profile"
fi

echo "Installed. Log out and pick TideWM in your display manager to use this build."
