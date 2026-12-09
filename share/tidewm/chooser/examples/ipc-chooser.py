#!/usr/bin/env python3
"""Example screencast chooser for TideWM's IPC mode (python3 standard library).

Set in config.wave:

    screencast {
        chooser_ipc = true
    }

Then run this script in your session. It subscribes to the screencast-choose
channel and, for every request, answers with the first monitor offered. A
real shell does the same with its own picker UI in the middle.

The flow:

  1. Connect to the IPC socket and send
         {"request":"subscribe","events":["screencast-choose"]}
     TideWM replies with one ack line, then streams one JSON line per event.
  2. A portal screencast request arrives as
         {"event":"screencast-choose","data":{"id":N,"request":{...}}}
     where "request" is the same object a chooser_cmd program reads on stdin
     (see `tidectl chooser-schema request`).
  3. Answer on a new connection with the action
         screencast-answer N <response-json>
     (the same as `tidectl screencast answer N '<response-json>'`) where the
     response is the object a chooser_cmd program prints (see
     `tidectl chooser-schema response`). The reply is {"ok":true} or an error.
  4. {"event":"screencast-choose-closed","data":{"id":N,"reason":...}} means
     the request ended without your answer (superseded, timeout, rejected):
     close the picker.

Without a subscriber on screencast-choose, after chooser_timeout, or after an
invalid answer, TideWM shows its built-in picker for the same request.

Usage: ipc-chooser.py [--once]   (--once exits after the first answer)
"""
import glob
import json
import os
import socket
import sys


def find_socket():
    path = os.environ.get("TIDEWM_SOCKET")
    if path:
        return path
    runtime = os.environ.get("XDG_RUNTIME_DIR", "/tmp")
    sockets = glob.glob(os.path.join(runtime, "tidewm-*.sock"))
    if not sockets:
        sys.exit("no TideWM socket found (is TideWM running?)")
    return max(sockets, key=os.path.getmtime)


def connect(path):
    sock = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
    sock.connect(path)
    return sock


def request_once(path, body):
    """One request, one reply line, on a fresh connection."""
    with connect(path) as sock:
        sock.sendall(json.dumps(body).encode() + b"\n")
        reader = sock.makefile("r", encoding="utf-8")
        return json.loads(reader.readline())


def answer_for(request):
    """Pick the first monitor; cancel when the request offers none."""
    if request["outputs"]:
        return {
            "version": request["version"],
            "selections": [{"kind": "monitor", "output": request["outputs"][0]["name"]}],
        }
    return {"version": request["version"], "cancelled": True}


def main():
    once = "--once" in sys.argv[1:]
    path = find_socket()
    with connect(path) as sock:
        sock.sendall(b'{"request":"subscribe","events":["screencast-choose"]}\n')
        lines = sock.makefile("r", encoding="utf-8")
        ack = json.loads(lines.readline())
        if not ack.get("ok"):
            sys.exit(f"subscribe refused: {ack}")
        print("subscribed to screencast-choose", file=sys.stderr, flush=True)
        for line in lines:
            event = json.loads(line)
            data = event["data"]
            if event["event"] == "screencast-choose-closed":
                print(f"request {data['id']} closed: {data['reason']}", file=sys.stderr, flush=True)
                continue
            if event["event"] != "screencast-choose":
                continue
            response = json.dumps(answer_for(data["request"]), separators=(",", ":"))
            reply = request_once(
                path,
                {"request": "action", "action": f"screencast-answer {data['id']} {response}"},
            )
            print(f"answered request {data['id']}: {reply}", file=sys.stderr, flush=True)
            if once:
                return


if __name__ == "__main__":
    main()
