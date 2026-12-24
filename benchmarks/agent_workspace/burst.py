"""Emit an ACP tool timeline with searchable rows near both eviction boundaries."""
import json
from pathlib import Path
import sys
import time

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "examples/agent_workspace"))
import fixture


def notify(sid, body):
    return {"method": "session/update", "params": {"sessionId": sid, "update": body}}


def burst(sid, count, pause):
    for i in range(1, count + 1):
        title = "match" if i in (count - 2048, count - 2047, count - 50, count) else "check"
        body = {"sessionUpdate": "tool_call", "toolCallId": str(i), "title": f"{title}-{i}", "status": "completed"}
        frame = {"jsonrpc": "2.0", **notify(sid, body)}
        sys.stdout.write(json.dumps(frame) + "\n")
        if pause and i % 100 == 0:
            sys.stdout.flush()
            time.sleep(pause)
    sys.stdout.flush()


def turn(sid, request):
    prompt = request["params"]["prompt"][0]["text"]
    if prompt.startswith("tools "):
        _, count, delay = prompt.split()
        burst(sid, int(count), float(delay))
    elif prompt == "counts":
        fixture.send(notify(sid, {"sessionUpdate": "usage_update", "used": 640, "size": 2048}))
        time.sleep(.08)
        fixture.update(sid, "First visible text")
        time.sleep(.12)
        return {"_meta": {"prpl.sndv.xyz/usage": {"outputTokens": 9, "firstTokenMs": 57}}}
    elif prompt == "bad":
        fixture.send(notify(sid, {"sessionUpdate": "usage_update", "used": 65, "size": 64}))
        return {"_meta": {"prpl.sndv.xyz/usage": {"outputTokens": "123", "firstTokenMs": -2}}}
    else:
        fixture.update(sid, "Received " + prompt)
    return {}


if __name__ == "__main__":
    session = fixture.start("normal")
    while True:
        prompt = fixture.read()
        result = turn(session, prompt)
        fixture.send({"id": prompt["id"], "result": {"stopReason": "end_turn", **result}})
