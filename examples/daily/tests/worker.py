"""Simulate two turns using the documented command worker protocol."""
import json
import sys
import time


def emit(event, **fields):
    print(json.dumps({"event": event, **fields}), flush=True)


request = json.load(sys.stdin)
emit("started", provider="Scripted")
if request["input"]["text"] == "Finish integration":
    emit("text_delta", text="Sapphire build passed")
    emit("completed")
else:
    emit("request", kind="approval", id=7, text="Approve the canary?")
    time.sleep(120)
