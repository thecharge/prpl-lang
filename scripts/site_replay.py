"""Publish only the checked execution traces. Keep the whole table readable without scripting."""
from hashlib import sha256
from html import escape
import json

import execution_capture
import request_capture
import stage_capture
from release_receipts import fingerprint
from site_sources import ROOT

RECEIPT = "5dee992f262e77d625347496db7a81fc83e9ffea5e57fc40cb3f520e786f8490"
REQUEST_RECEIPT = "4471ada1a86ab144ec6cec4d2f2235d81651c38eeddc6c59ff5bf0b4628b879a"
STAGE_RECEIPT = "7f4ff84100ec4eee71ae9d05adcb142ba6cffdb0ad33b8f527d9bc22e0ab502a"
SCENARIOS = {**execution_capture.SCENARIOS, **request_capture.SCENARIOS, **stage_capture.SCENARIOS}
PAGES = {"language/04a-repair-readings.html": "slice", "guides/distributed-stages.html": "cap",
         "guides/http-services.html": "http", "guides/observability-otel.html": "trace",
         "guides/memory-and-cluster.html": "memory"}
HEADINGS = {"cap": "When do the checksums finish?", "slice": "Which readings move into the new list?",
            "stage": "What crosses the process boundary?",
            "http": "Which request reaches the handler?", "trace": "Which calls share a parent?",
            "memory": "What happens to the first reading?"}
STATES = {"cap": "Worker activity and result", "slice": "Indices and readings",
          "stage": "Call, result and saved state",
          "http": "Request and response", "trace": "Timing and parent",
          "memory": "Storage and returned values"}
OPTIONS = {"cap": ["cap 1", "cap 2", "cap 0 · automatic", "Fail input 0", "Retry with cap 2"],
           "stage": ["Two error lines", "One error line"],
           "http": ["GET · Encoded name", "GET · Duplicate field", "GET · Out of range",
                    "GET · Text in a number", "POST · Invalid note", "POST · Null note", "GET · Default limit"],
           "trace": ["Sum through 50 and 100", "Sum through 50 and 5", "Sum through 50 and 0"],
           "memory": [f"{name} · Ring size {n}" for n in (2, 3)
                      for name in ("Tree", "Slab", "Fixed slab", "Heap")],
           "slice": ["Replace index 2", "Replace index 0", "Replace index 4"]}


def recording(topic):
    if topic in stage_capture.SCENARIOS:
        return stage_capture, stage_capture.REPORT, STAGE_RECEIPT
    if topic in request_capture.SCENARIOS:
        return request_capture, request_capture.REPORT, REQUEST_RECEIPT
    return execution_capture, execution_capture.REPLAY, RECEIPT


def load_report(topic="slice"):
    checks, path, stamp = recording(topic)
    content = (ROOT/path).read_bytes()
    if sha256(content).hexdigest() != stamp:
        raise ValueError("Unreviewed execution capture")
    report = json.loads(content)
    checks.validate_report(report)
    return report


def sample(topic, key, report):
    run = report["cases"][topic][key]
    checks, _, _ = recording(topic)
    data = checks.validate(topic, key, run)
    lines = "".join(f'<span data-line="{i}">{escape(line)}</span>'
                    for i, line in enumerate(data["program"], 1))
    rows = "".join(f'<tr data-step="{line}"><td>{line}</td><th scope="row">{escape(event)}</th>'
                   f'<td>{escape(detail)}</td></tr>' for line, event, detail in data["events"])
    state = STATES[topic]
    caption = OPTIONS[topic][SCENARIOS[topic].index(key)]
    if topic == "cap":
        width = 3 if key == "0" else 1 if key == "1" else 2
        caption += f" · Resolved capacity {width}"
    revision = fingerprint(report["inputs"])
    identity = [run["source"], revision, report["compiler"], run["binary"]]
    payload = [key, caption, data["program"], data["events"], identity]
    stamp = sha256(json.dumps(payload, ensure_ascii=False, separators=(",", ":")).encode()).hexdigest()
    return f"""<article data-case="{key}" data-stamp="{stamp}">
    <h3>{caption}</h3>
    <pre tabindex="0" aria-label="Recorded program"><code>{lines}</code></pre>
    <div class="replay-scroll" tabindex="0" role="region" aria-label="All recorded steps">
      <table><caption>{caption}</caption>
        <thead><tr><th>Line</th><th>Event</th><th>{state}</th></tr></thead>
        <tbody>{rows}</tbody>
      </table>
    </div>
    <details><summary>Build and source</summary>
      <p>Linux C11 · GCC {escape(report["gcc"])} · Native output checked against the VM.</p>
      <dl><dt>Source SHA-256</dt><dd>{run["source"]}</dd>
      <dt>Input revision SHA-256</dt><dd>{revision}</dd>
      <dt>Compiler SHA-256</dt><dd>{report["compiler"]}</dd>
      <dt>Program SHA-256</dt><dd>{run["binary"]}</dd></dl>
    </details>
    </article>"""


def has_fresh_replay(rel, body):
    if rel not in PAGES:
        return False
    topic = PAGES[rel]
    topics = (topic, "stage") if topic == "cap" else (topic,)
    for name in topics:
        checks, path, stamp = recording(name)
        report_path = ROOT / path
        if not report_path.is_file():
            return False
        content = report_path.read_bytes()
        if sha256(content).hexdigest() != stamp:
            return False
        report = json.loads(content)
        if report.get("inputs") != checks.inputs():
            return False
    before = {"trace": "compare-output-modes", "http": "submit-the-form-in-a-browser"}
    if topic in before:
        return body.find(f'<h2 id="{before[topic]}">') >= 0
    if topic == "cap":
        first = body.find("<h2")
        return first >= 0 and body.find("<h2", first + 1) >= 0
    return True


def insert(rel, body, scripts):
    if rel not in PAGES:
        return body
    replay = render(PAGES[rel])
    scripts.append("assets/replay.js")
    before = {"trace": "compare-output-modes", "http": "submit-the-form-in-a-browser"}
    if PAGES[rel] in before:
        anchor = body.find(f'<h2 id="{before[PAGES[rel]]}">')
    elif PAGES[rel] == "cap":
        anchor = body.find("<h2", body.find("<h2") + 1)
        body += render("stage")
    else:
        return body + replay
    if anchor < 0:
        raise ValueError(f"Missing replay insertion point in {rel}")
    return body[:anchor] + replay + body[anchor:]


def render(topic):
    report = load_report(topic)
    inputs = "".join(f'<option value="{key}">{label}</option>'
                     for key, label in zip(SCENARIOS[topic], OPTIONS[topic], strict=True))
    cases = "".join(sample(topic, key, report) for key in SCENARIOS[topic])
    section = "stage-replay" if topic == "stage" else "replay"
    return f"""<section class="prpl-lesson replay" id="{section}" data-replay="{topic}" aria-labelledby="{section}-title">
      <h2 id="{section}-title">{HEADINGS[topic]}</h2>
      <p>Follow a recorded Linux run. The line numbers link each event to its source.</p>
      <p hidden data-missing role="alert">This recording is unavailable. Reload the page to try again.</p>
      <div class="lesson-actions" hidden>
        <label>Recording <select class="ds-control">{inputs}</select></label>
        <button type="button" class="ds-control" data-back>Previous</button>
        <button type="button" class="ds-control primary" data-next>Next</button>
      </div>
      <output hidden aria-live="polite"></output>
      {cases}
    </section>"""
