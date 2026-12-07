#!/usr/bin/env python3
"""Example TideWM screencast chooser built on any dmenu-style menu.

Set in config.wave:

    screencast {
        chooser_cmd = /path/to/dmenu-chooser.py
    }

The menu program comes from TIDEWM_CHOOSER_MENU (default: fuzzel --dmenu).
Anything that reads lines on stdin and prints the chosen line works, for
example "rofi -dmenu" or "wofi --dmenu".

Protocol: one JSON request on stdin, one JSON line on stdout. See
`tidectl chooser-schema request` and `tidectl chooser-schema response`.
Try it without the compositor: tidectl chooser-test ./dmenu-chooser.py
"""
import json
import os
import shlex
import subprocess
import sys

request = json.load(sys.stdin)
entries = {}  # menu line -> selection

for output in request["outputs"]:
    label = "Screen  {name}  {width}x{height}  {description}".format(**output)
    entries[label] = {"kind": "monitor", "output": output["name"]}
for window in request["windows"]:
    label = "Window  {title}  [{app}]  {width}x{height}".format(
        app=window.get("app_id", "?"), **window
    )
    entries[label] = {"kind": "window", "id": window["id"]}
if "virtual_display" in request:
    entries["Virtual display"] = {"kind": "virtual"}


def answer(body):
    print(json.dumps({"version": request["version"], **body}))


menu = shlex.split(os.environ.get("TIDEWM_CHOOSER_MENU", "fuzzel --dmenu"))
try:
    picked = subprocess.run(
        menu, input="\n".join(entries), capture_output=True, text=True
    ).stdout.rstrip("\n")
except OSError as error:
    # A missing menu program is a failure, not a cancel: exit non-zero and
    # TideWM shows its built-in picker instead.
    sys.exit("cannot run {}: {}".format(menu[0], error))

if picked in entries:
    answer({"selections": [entries[picked]]})
else:
    # Escape or an empty answer from the menu.
    answer({"cancelled": True})
