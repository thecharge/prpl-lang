"""Propose a repair through the opt-in PRPL extension. Does not read or write project files."""
from fixture import read, send, start, update


def propose(sid, prompt, number):
    params = {"sessionId": sid, "path": "check.py", "before": "assert 6 * 7 == 100\n",
              "after": "assert 6 * 7 == 42\n"}
    if prompt == "other session":
        params["sessionId"] = "elsewhere"
    elif prompt == "other file":
        params["path"] = "other.py"
    send({"id": number, "method": "_prpl/review_edit", "params": params})
    reply = read()
    assert reply["id"] == number
    if reply.get("result", {}).get("applied"):
        return "Confirmed repair"
    return "No repair"


if __name__ == "__main__":
    session = start("no-load")
    sequence = 100
    while True:
        task = read()
        assert task["method"] == "session/prompt"
        prompt = task["params"]["prompt"][0]["text"]
        sequence += 1
        update(session, propose(session, prompt, sequence))
        send({"id": task["id"], "result": {"stopReason": "end_turn"}})
