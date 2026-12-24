"""Credential-free ACP peer for the terminal walkthrough. Never contacts a model."""
import json
import os
from pathlib import Path
import sys
import time


def read():
    raw = sys.stdin.readline()
    if not raw:
        raise SystemExit(0)
    message = json.loads(raw)
    assert message["jsonrpc"] == "2.0"
    return message


def send(message, split=False):
    data = (json.dumps({"jsonrpc": "2.0", **message}, ensure_ascii=False) + "\n").encode()
    if split:
        index = data.index("界".encode()) + 1
        os.write(1, data[:index])
        time.sleep(0.06)
        data = data[index:]
    os.write(1, data)


def update(sid, text, split=False):
    content = {"type": "text", "text": text}
    body = {"sessionUpdate": "agent_message_chunk", "content": content}
    send({"method": "session/update", "params": {"sessionId": sid, "update": body}}, split)


def start(mode):
    init = read()
    assert init["method"] == "initialize"
    assert init["params"] == {"protocolVersion": 1, "clientCapabilities": {}}
    send({"id": init["id"], "result": {"protocolVersion": 2 if mode == "wrong-version" else 1,
          "agentCapabilities": {"loadSession": mode != "no-load"}}})
    create = read()
    params = create["params"]
    assert params["cwd"] == str(Path.cwd().resolve()) and params["mcpServers"] == []
    sid = "fixture-" + Path.cwd().name
    if create["method"] == "session/load":
        assert params["sessionId"] == sid
        update(sid, "Replayed greeting")
        send({"id": create["id"], "result": {}})
    else:
        assert create["method"] == "session/new"
        send({"id": create["id"], "result": {"sessionId": sid}})
    return sid


def reply(sid, request):
    assert request["method"] == "session/prompt"
    params = request["params"]
    assert params["sessionId"] == sid
    prompt, = params["prompt"]
    assert prompt["type"] == "text"
    if prompt["text"] == "wait":
        update(sid, "Waiting for cancellation")
        cancel = read()
        assert cancel["method"] == "session/cancel" and cancel["params"] == {"sessionId": sid}
        update(sid, "LATE MESSAGE")
        return "cancelled"
    if prompt["text"] == "probe":
        update("another", "WRONG SESSION")
        send({"method": "fs/write_text_file", "id": 72, "params": {"path": "untouched.txt"}})
        assert read()["error"]["code"] == -32601
        update(sid, "\033]0;fixture-title\007")
    if prompt["text"].startswith("measure-"):
        update(sid, "Receipt " + prompt["text"])
        return "end_turn"
    update(sid, "Fixture > ")
    update(sid, "世界 " + prompt["text"], split=True)
    return "end_turn"


if __name__ == "__main__":
    session = start(sys.argv[1] if len(sys.argv) > 1 else "normal")
    while True:
        turn = read()
        if turn["method"] == "session/new":
            assert turn["params"] == {"cwd": str(Path.cwd().resolve()), "mcpServers": []}
            session = "fresh-" + str(turn["id"])
            send({"id": turn["id"], "result": {"sessionId": session}})
            continue
        reason = reply(session, turn)
        send({"id": turn["id"], "result": {"stopReason": reason}})
