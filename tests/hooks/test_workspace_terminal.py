"""Drive the compiled PRPL workspace through a second, independent Linux PTY."""
import os
from pathlib import Path
import pty
import re
import select
import signal
import subprocess
import sys
import tempfile
import termios
import time
import unittest

CLIENT = Path(sys.argv.pop(1)).resolve()
FIXTURE = Path("examples/agent_workspace/fixture.py").resolve()
if "--installed" in sys.argv:
    sys.argv.remove("--installed")
    FIXTURE = CLIENT.with_name("fixture.py")
METER = rb"PID (\d+)  CPU ([.\d]+)%  RSS (\d+) KiB  Peak (\d+) KiB"


class Terminal(unittest.TestCase):
    def launch(self, *args, columns=160, rows=50, hold=False, options=(), cwd=None):
        self.master, self.slave = pty.openpty()
        self.addCleanup(os.close, self.master)
        self.addCleanup(os.close, self.slave)
        self.original = termios.tcgetattr(self.slave)
        termios.tcsetwinsize(self.slave, (rows, columns))
        self.output = b""
        flags = ["--hold"] if hold else []
        self.process = subprocess.Popen([CLIENT, *flags, *options, "--", *args], stdin=self.slave,
                                        stdout=self.slave, stderr=self.slave, cwd=cwd,
                                        start_new_session=True)
        self.addCleanup(self.stop, self.process)

    def stop(self, process):
        if process.poll() is None:
            process.terminate()
            process.wait(timeout=3)

    def until(self, pattern, seconds=6):
        end = time.monotonic() + seconds
        start = len(self.output)
        while time.monotonic() < end:
            if select.select([self.master], [], [], 0.1)[0]:
                self.output += os.read(self.master, 65536)
                match = re.search(pattern, self.output[start:])
                if match:
                    return match
            elif self.process.poll() is not None:
                break
        self.fail((pattern, self.process.poll(), self.output[-600:]))

    def status(self, code):
        if b"PRPL workspace exit" not in self.output:
            self.until(rb"PRPL workspace exit \d+\r?\n")
        self.assertEqual(self.process.wait(timeout=3), code)
        self.assertIn(f"PRPL workspace exit {code}".encode(), self.output)
        self.assertEqual(termios.tcgetattr(self.slave), self.original)

    def start_server(self, port, work, env):
        import http.client

        server = subprocess.Popen([CLIENT.with_name("opencode-server")], env=env, cwd=work)
        self.addCleanup(self.stop, server)
        for _ in range(150):
            conn = http.client.HTTPConnection("127.0.0.1", port, timeout=1)
            try:
                conn.request("GET", "/global/health")
                self.assertEqual(conn.getresponse().status, 200)
                return server
            except ConnectionRefusedError:
                time.sleep(.02)
            finally:
                conn.close()
        self.fail("server failed to start")

    def continue_session(self, peer, work, sid, fork, prompt):
        opts = ["--acp"]
        if fork:
            peer = (*peer, "--fork", sid)
        else:
            opts.extend(["--resume", sid])
        self.launch(*peer, "--model", "openai-compatible/second-model", options=opts, cwd=work)
        self.until(b"You >")
        if not fork:
            self.assertIn(b"The result is 42.", self.output)
            self.assertIn(b"What is 6 times 7?", self.output)
            self.assertIn(f"Resumed {sid}".encode(), self.output)
        os.write(self.master, prompt + b"\r")
        self.until(rb"\[end_turn\]")
        os.write(self.master, b"/quit\r")
        self.status(0)

    def test_server(self):
        import http.client
        import http.server
        import json
        import socket
        import threading

        received = []
        credentials = []

        class Provider(http.server.BaseHTTPRequestHandler):
            def do_POST(self):
                credentials.append(self.headers.get("Authorization"))
                received.append((self.path, json.loads(self.rfile.read(int(self.headers["Content-Length"])))))
                chunks = [json.dumps({"choices": [{"delta": {"content": s}}]}) for s in ["The result ", "is 42."]]
                data = "".join(f"data: {s}\n\n" for s in [*chunks, "[DONE]"]).encode()
                self.send_response(200)
                self.send_header("Content-Type", "text/event-stream")
                self.send_header("Content-Length", str(len(data)))
                self.end_headers()
                self.wfile.write(data)

        provider = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Provider)
        self.addCleanup(provider.server_close)
        threading.Thread(target=provider.serve_forever, daemon=True).start()
        self.addCleanup(provider.shutdown)
        with socket.socket() as sock:
            sock.bind(("127.0.0.1", 0))
            port = sock.getsockname()[1]
        with tempfile.TemporaryDirectory() as work:
            env = dict(OPENCODE_ADDR=f"127.0.0.1:{port}", OPENCODE_WORKSPACE=work,
                       OPENCODE_CONFIG=str(Path("examples/opencode_server/opencode.json").resolve()),
                       OPENCODE_PROVIDER_URL=f"http://127.0.0.1:{provider.server_port}/v1/chat/completions")
            env["OPENCODE_DATA_DIR"] = work
            server = self.start_server(port, work, env)
            peer = (CLIENT.with_name("prpl-local"), str(port))
            self.launch(*peer, options=["--acp"])
            self.status(3)
            self.assertEqual(received, [])
            self.launch(*peer, options=["--acp"], cwd=work)
            self.until(b"You >")
            os.write(self.master, b"What is 6 times 7?\r")
            self.until(rb"\[end_turn\]")
            self.assertIn(b"The result is 42.", self.output)
            (path, body), = received
            self.assertEqual(path, "/v1/chat/completions")
            self.assertEqual(body["messages"][-1], {"role": "user", "content": "What is 6 times 7?"})
            self.assertTrue(body["stream"])
            os.write(self.master, b"/quit\r")
            self.status(0)
            sid = body["session_id"]
            self.stop(server)
            journal = Path(work, f"history_{sid}.ndjson")
            original = journal.read_bytes()
            self.assertEqual(len(original.splitlines()), 2)
            with journal.open("ab") as out:
                out.write(b'{"truncated":')
            self.start_server(port, work, env)
            conn = http.client.HTTPConnection("127.0.0.1", port, timeout=2)
            self.addCleanup(conn.close)
            secret = "local-synthetic-key"
            conn.request("PUT", "/auth/openai-compatible", json.dumps({"type": "api", "key": secret}),
                         headers={"Content-Type": "application/json"})
            self.assertEqual(conn.getresponse().status, 200)
            self.continue_session(peer, work, sid, True, b"Add six")
            self.continue_session(peer, work, sid, False, b"Subtract two")
            self.assertNotEqual(received[1][1]["session_id"], sid)
            self.assertTrue(journal.read_bytes().startswith(original))
            entries = [json.loads(row) for row in journal.read_bytes().splitlines()]
            self.assertEqual([row["parts"][0]["text"] for row in entries],
                             ["What is 6 times 7?", "The result is 42.", "Subtract two", "The result is 42."])
            self.assertEqual(received[2][1]["session_id"], sid)
            self.assertEqual(body["model"], "prpl-coder")
            for (_, call), question in zip(received[1:], ["Add six", "Subtract two"], strict=True):
                self.assertEqual(call["model"], "second-model")
                self.assertEqual(call["messages"], [*body["messages"],
                                 {"role": "assistant", "content": "The result is 42."},
                                 {"role": "user", "content": question}])
            self.assertEqual(credentials, [None, "Bearer " + secret, "Bearer " + secret])
            for file in Path(work).iterdir():
                self.assertNotIn(secret.encode(), file.read_bytes())
            self.assertNotIn(secret.encode(), self.output)

    def test_usage(self):
        peer = Path("benchmarks/agent_workspace/burst.py").resolve()
        self.launch(sys.executable, "-B", peer, options=["--replay"])
        self.until(b"You >")
        os.write(self.master, b"counts\r")
        row = rb"\x1b\[\d+;1H\x1b\[2K"
        stats = self.until(rb"First text (\d+) ms   First token 57 ms \(agent\)" + row +
                           rb"Total (\d+) ms   ([\d.]+) tokens/s")
        first, total, speed = map(float, stats.groups())
        self.assertIn(b"Context 640/2048 tokens (agent)", self.output)
        self.assertGreaterEqual(first, 70)
        self.assertGreaterEqual(total - first, 100)
        self.assertAlmostEqual(speed, 9000 / total, places=3)
        os.write(self.master, b"bad\r")
        self.until(rb"First text n/a   First token n/a" + row + rb"Total \d+ ms   n/a")
        self.assertIn(b"Context unavailable", self.output)
        os.write(self.master, b"/quit\r")
        self.status(0)

    def test_timeline(self):
        peer = Path("benchmarks/agent_workspace/burst.py").resolve()
        self.launch(sys.executable, "-B", peer, options=["--replay"], columns=80, rows=24)
        self.until(b"You >")
        os.write(self.master, b"tools 100000 0\r")
        self.until(rb"Tool events 100000", seconds=90)
        os.write(self.master, b"/tools match\r")
        self.until(rb"Tool timeline 2048/100000.*?#100000 .*?match-100000.*?#99950 .*?match-99950"
                   rb".*?#97953 .*?match-97953.*?You >")
        os.write(self.master, b"/tools match-97952\r")
        self.until(b"No matching tool events")
        os.write(self.master, b"still editable\r")
        self.until(b"Received still editable")
        os.write(self.master, b"/quit\r")
        self.status(0)

    def test_journal(self):
        import json

        reader = CLIENT.with_name("prpl-chat")
        secret = "sample-secret-42"
        with tempfile.TemporaryDirectory() as work:
            journal = Path(work, "private.jsonl")
            opts = ["--replay", "--journal", journal]
            self.launch(sys.executable, "-B", FIXTURE, "no-load", options=opts, cwd=work)
            self.until(b"You >")
            self.assertIn(b"loadSession=false", self.output)
            os.write(self.master, secret.encode() + b"\r")
            self.until(rb"\[end_turn\]")
            os.write(self.master, b"/quit\r")
            self.status(0)
            self.assertEqual(journal.stat().st_mode & 0o777, 0o600)
            with journal.open("ab") as out:
                out.write(b'{"role":"assistant","body":"torn')
            original = journal.read_bytes()
            history = subprocess.run([reader, "--history", journal], capture_output=True, check=True)
            self.assertIn(b"Read-only transcript", history.stdout)
            self.assertIn(f"You > {secret}\nAgent > Fixture > 世界 {secret}".encode(), history.stdout)
            self.assertNotIn(b"torn", history.stdout)
            self.assertIn(b"incomplete final record", history.stderr)
            export = subprocess.run([reader, "--export", journal], capture_output=True, check=True)
            self.assertNotIn(secret.encode(), export.stdout + export.stderr)
            records = [json.loads(line) for line in export.stdout.splitlines()]
            self.assertEqual([x["role"] for x in records], ["user", "assistant", "assistant", "finish"])
            self.assertEqual(records[0]["characters"], len(secret))
            self.launch(sys.executable, "-B", FIXTURE, options=opts, cwd=work)
            self.status(125)
            self.assertEqual(journal.read_bytes(), original)
            with journal.open("ab") as out:
                out.write(b"\n")
            self.assertEqual(subprocess.run([reader, "--history", journal], capture_output=True).returncode, 3)

    def test_edit_review(self):
        import hashlib

        with tempfile.TemporaryDirectory() as work:
            target = Path(work, "check.py")
            other = Path(work, "other.py")
            original = b"assert 6 * 7 == 100\n"
            target.write_bytes(original)
            other.write_bytes(original)

            def digests():
                return {p.name: hashlib.sha256(p.read_bytes()).digest() for p in Path(work).iterdir()}

            def propose(expected):
                os.write(self.master, b"repair\r")
                return self.until(f"Review check.py   request {expected}".encode() +
                                  rb".*?Before .*?assert 6 \* 7 == 100.*?After .*?assert 6 \* 7 == 42"
                                  rb".*?/approve ([0-9a-f]{8})   or   /deny").group(1)

            initial = digests()
            self.launch(sys.executable, "-B", FIXTURE.with_name("review_fixture.py"),
                        options=["--replay", "--review", "check.py"], cwd=work)
            self.until(b"You >")
            for prompt in [b"other session", b"other file"]:
                os.write(self.master, prompt + b"\r")
                self.until(rb"No repair.*?\[end_turn\]")
                self.assertEqual(digests(), initial)
            old = propose(103)
            os.write(self.master, b"/deny\r")
            self.until(rb"Edit denied.*?No repair.*?\[end_turn\]")
            self.assertEqual(digests(), initial)
            self.assertNotEqual(propose(104), old)
            os.write(self.master, b"/approve " + old + b"\r")
            self.until(rb"Edit denied.*?No repair.*?\[end_turn\]")
            self.assertEqual(digests(), initial)
            code = propose(105)
            target.write_bytes(b"changed by the user\n")
            os.write(self.master, b"/approve " + code + b"\r")
            self.until(rb"Edit refused.*?No repair.*?\[end_turn\]")
            self.assertEqual(target.read_bytes(), b"changed by the user\n")
            target.write_bytes(original)
            code = propose(106)
            os.write(self.master, b"/approve " + code + b"\r")
            self.until(rb"Edit applied.*?Confirmed repair.*?\[end_turn\]")
            self.assertEqual(target.read_bytes(), b"assert 6 * 7 == 42\n")
            subprocess.run([sys.executable, "-B", target], check=True)
            other.write_bytes(b"other change\n")
            os.write(self.master, b"/undo\r")
            self.until(b"Edit undone")
            self.assertEqual(other.read_bytes(), b"other change\n")
            self.assertEqual(target.read_bytes(), original)
            self.assertEqual(subprocess.run([sys.executable, "-B", target], capture_output=True).returncode, 1)
            os.write(self.master, b"/quit\r")
            self.status(0)

    def test_acp(self):
        with tempfile.TemporaryDirectory() as work:
            self.launch(sys.executable, "-B", FIXTURE, options=["--acp"], cwd=work)
            self.until(b"You >")
            self.assertIn(b"ACP 1   loadSession=true", self.output)
            self.assertIn(("Session fixture-" + Path(work).name).encode(), self.output)
            os.write(self.master, 'test "quotes" \\ end\n'.encode())
            self.until(rb"\[end_turn\]")
            expected = 'Fixture > 世界 test "quotes" \\ end'.encode()
            self.assertIn(expected, self.output)
            self.assertNotIn(b"Fixture > Fixture > ", self.output)
            os.write(self.master, b"probe\n")
            self.until("世界 probe".encode())
            self.assertNotIn(b"WRONG SESSION", self.output)
            self.assertNotIn(b"\033]0;", self.output)
            self.assertIn(b"Denied client action", self.output)
            self.assertEqual(list(Path(work).iterdir()), [])
            os.write(self.master, b"/quit\n")
            self.status(0)

    def test_prompt(self):
        sample = "Здравей\nsecond\tline 世界\nlast".encode()
        peer = """import sys
sys.path.insert(0,sys.argv[1])
import fixture as f
sid = f.start("normal")
request = f.read()
prompt, = request["params"]["prompt"]
assert prompt["text"].encode().hex() == sys.argv[2]
f.update(sid, "Exact prompt bytes")
f.send({"id":request["id"], "result":{"stopReason":"end_turn"}})
f.read()
"""
        self.launch(sys.executable, "-B", "-c", peer, FIXTURE.parent, sample.hex(),
                    options=["--replay"])
        self.until(b"You >")
        os.write(self.master, "draft界".encode() + b"\x1b[1;2D")
        selected = "draft⟦界⟧".encode()
        self.until(selected)
        termios.tcsetwinsize(self.slave, (24, 80))
        self.process.send_signal(signal.SIGWINCH)
        self.until(selected)
        os.write(self.master, b"x")
        self.until(b"draftx")
        os.write(self.master, b"\x1a")
        self.until(selected)
        os.write(self.master, b"\x01\x1b[200~" + sample[:3])
        os.write(self.master, sample[3:] + b"\x1b[201~")
        self.until("世界↵last".encode())
        self.assertNotIn(b"Exact prompt bytes", self.output)
        os.write(self.master, b"\r")
        self.until(b"Exact prompt bytes")
        os.write(self.master, b"/quit\r")
        self.status(0)
        self.assertIn(b"\x1b[?2004h", self.output)
        self.assertIn(b"\x1b[?2004l", self.output)

    def test_multiple(self):
        with tempfile.TemporaryDirectory() as work:
            left, right = Path(work, "left"), Path(work, "right")
            left.mkdir()
            right.mkdir()
            peer = [sys.executable, "-B", FIXTURE]
            self.launch(*peer, ":::", right, *peer, options=["--replay"], cwd=left)
            self.until(b"You >")
            self.assertIn(b"Session fixture-left", self.output)
            self.assertIn(b"REPLAY 1 of 2", self.output)
            os.write(self.master, b"\x07")
            self.until(b"Enter send")
            os.write(self.master, b"\x07wait\n")
            self.until(b"Waiting for cancellation")
            os.write(self.master, b"\x06")
            self.until(b"Session fixture-right")
            self.assertIn(b"REPLAY 2 of 2", self.output)
            # One host read can contain input for both destinations.
            os.write(self.master, b"still-working\n\x06/cancel\n")
            self.until(rb"\[cancelled\]")
            first = self.output.rsplit(b"REPLAY 1 of 2", 1)[1]
            self.assertNotIn(b"still-working", first)
            self.assertNotIn(b"LATE MESSAGE", self.output)
            offset = len(self.output)
            os.write(self.master, b"\x06")
            self.until("世界 still-working".encode())
            self.assertNotIn(b"Waiting for cancellation", self.output[offset:])
            os.write(self.master, b"/quit\n")
            self.until(b"Closed   Ctrl\\+F next")
            os.write(self.master, b"\x06")
            self.until(b"Session fixture-left")
            os.write(self.master, b"recovered\n")
            self.until("世界 recovered".encode())
            os.write(self.master, b"/quit\n")
            self.status(0)

    def test_load(self):
        with tempfile.TemporaryDirectory() as work:
            sid = "fixture-" + Path(work).name
            flags = ["--replay", "--resume", sid]
            self.launch(sys.executable, "-B", FIXTURE, "no-load", options=flags, cwd=work)
            self.status(3)
            self.assertIn(b"Live resume unavailable", self.output)
            self.launch(sys.executable, "-B", FIXTURE, options=flags, cwd=work)
            self.until(b"You >")
            self.assertIn(b"Replayed greeting", self.output)
            self.assertIn(("Resumed " + sid).encode(), self.output)
            os.write(self.master, b"continue\n")
            self.until("世界 continue".encode())
            os.write(self.master, b"/quit\n")
            self.status(0)

    def test_incompatible(self):
        self.launch(sys.executable, "-B", FIXTURE, "wrong-version", options=["--acp"])
        self.status(3)
        self.assertIn(b"Incompatible ACP version", self.output)
        self.assertNotIn(b"You >", self.output)

    def test_library_identity(self):
        version = subprocess.check_output([CLIENT, "--version"], text=True)
        self.assertEqual(version, "PRPL workspace / libghostty-vt 1.1.0\n")
        with tempfile.TemporaryDirectory() as work:
            source = Path(work) / "old.c"
            source.write_text('const char *ghostty_version(void) { return "1.0.2"; }\n')
            mismatch = Path(work) / "version.so"
            subprocess.run(["cc", "-shared", "-fPIC", source, "-o", mismatch],
                           check=True)
            result = subprocess.run([CLIENT, "--version"], capture_output=True,
                                    env=dict(os.environ, LD_PRELOAD=str(mismatch)))
            self.assertEqual(result.returncode, 125)
            self.assertIn(b"Expected libghostty-vt 1.1.0, loaded 1.0.2", result.stderr)
        self.assertEqual(subprocess.check_output([CLIENT, "--version"], text=True), version)

    def test_echo_resize(self):
        program = """import os
assert os.isatty(0)
print("ready", os.get_terminal_size().columns)
print("reply", input())
input()
print("after", os.get_terminal_size().columns, os.get_terminal_size().lines)
"""
        self.launch(sys.executable, "-u", "-c", program)
        self.until(b"ready 159")
        prompt = "Здравей 世界 e\u0301".encode()
        os.write(self.master, prompt + b"\n")
        self.until(b"reply " + prompt)
        termios.tcsetwinsize(self.slave, (24, 80))
        self.process.send_signal(signal.SIGWINCH)
        self.until(b"reply " + prompt)
        os.write(self.master, b"\n")
        self.status(0)
        self.assertIn(b"after 79 21", self.output)

    def test_terminal_sequences(self):
        child = r"""import os
os.write(1, b'not-this\r\x1b[2K\x1b[32mPASS\x1b[0m\x1b]0;title-change\x07\x1b[?25l')
os.write(1, b'\x1b[3;1Hthird row\x1b[2;1Hsecond row')
"""
        self.launch(sys.executable, "-c", child)
        self.status(0)
        self.assertIn(b"PASS", self.output)
        self.assertIn(b"second row", self.output)
        self.assertLess(self.output.index(b"second row"), self.output.index(b"third row"))
        for token in [b"not-this", b"title-change", b"\x1b[32m", b"\x1b]"]:
            self.assertNotIn(token, self.output)
        self.assertEqual(self.output.count(b"\x1b[?1049h"), 1)
        self.assertEqual(self.output.count(b"\x1b[?1049l"), 1)

    def test_restore(self):
        self.launch("cat")
        self.until(b"interrupt child")
        self.process.send_signal(signal.SIGTERM)
        self.status(143)
        with subprocess.Popen(["sh", "-c", 'read line && echo "normal=$line"'],
                              stdin=self.slave, stdout=self.slave) as shell:
            os.write(self.master, b"restored\n")
            self.until(b"normal=restored")
            self.assertEqual(shell.wait(timeout=2), 0)

    def test_fail_then_repair(self):
        with tempfile.TemporaryDirectory() as work:
            test = Path(work) / "test.py"
            test.write_text('print("test needs 42")\nraise SystemExit(37)\n')
            self.launch(sys.executable, test)
            self.status(37)
            self.assertIn(b"test needs 42", self.output)
            test.write_text('assert 6 * 7 == 42\nprint("test passed")\n')
            self.launch(sys.executable, test)
            self.status(0)
            self.assertIn(b"test passed", self.output)

    def test_graphemes(self):
        # A double-width glyph cannot start in the last cell. Split its UTF-8 bytes over reads.
        child = """import os, time
os.write(1, b'X' * 78)
for byte in '界e\\u0301!'.encode():
    os.write(1, bytes([byte]))
    time.sleep(.025)
"""
        self.launch(sys.executable, "-c", child, columns=80, rows=24, hold=True)
        self.until(b"Exit 0  Enter to close")
        self.assertIn(b"X" * 78, self.output)
        self.assertIn(b"\x1b[3;1H\x1b[2K" + "界e\u0301!".encode(), self.output)
        os.write(self.master, b"\r")
        self.status(0)

    def test_closed_streams(self):
        self.launch(sys.executable, "-c",
                    "import os,time;os.closerange(0,3);time.sleep(.45);os._exit(38)")
        self.status(38)

    def test_owned_exit(self):
        external = subprocess.Popen(["sleep", "60"], start_new_session=True)
        try:
            self.launch(sys.executable, "-u", "-c",
                        "import os,time;print('owned',os.getpid());time.sleep(60)")
            pid = int(self.until(rb"owned (\d+)\x1b")[1])
            os.write(self.master, b"\x1d")
            self.status(130)
            self.assertFalse(Path("/proc", str(pid)).exists())
            self.assertIsNone(external.poll())
        finally:
            external.terminate()
            external.wait(timeout=2)

    def test_process_identity(self):
        with tempfile.TemporaryDirectory() as work:
            binary = Path(work) / "meter"
            subprocess.run(["cc", "-std=c11", "-Wall", "-Wextra", "-Werror",
                            "-Iexamples/agent_workspace", "-I", CLIENT.parent,
                            "tests/hooks/workspace_meter.c", "-L", CLIENT.parent, "-lworkspace",
                            f"-Wl,-rpath,{CLIENT.parent}", "-o", binary], check=True)
            subprocess.run([binary], check=True, timeout=5)

    def test_busy(self):
        child = """import os, time
print('busy', os.getpid())
t = time.monotonic()
cpu = time.process_time()
while time.monotonic() - t < 2:
    pass
print("independent", round(100 * (time.process_time()-cpu)/(time.monotonic()-t)))
"""
        self.launch(sys.executable, "-u", "-c", child)
        self.status(0)
        pid = re.search(rb"busy (\d+)", self.output)[1]
        independent = int(re.search(rb"independent (\d+)", self.output)[1])
        samples = [float(cpu) for owner, cpu, _, _ in re.findall(METER, self.output) if owner == pid]
        self.assertGreaterEqual(len(samples), 5)
        self.assertGreater(independent, 0)
        average = sum(samples) / len(samples)
        print("Busy child", pid, "samples", samples, "mean", round(average, 2), "clock", independent)
        self.assertAlmostEqual(average, independent, delta=12)

    def test_memory(self):
        child = """import os
print('idle', os.getpid())
input()
payload = bytearray(48 * 1024 * 1024)
print('allocated')
input()
del payload
print('released')
input()
"""
        self.launch(sys.executable, "-u", "-c", child)
        pid = self.until(rb"idle (\d+)\x1b")[1]
        def observe():
            owner, _, rss, peak = self.until(METER).groups()
            self.assertEqual(owner, pid)
            stat = Path("/proc", pid.decode(), "statm").read_text()
            resident = int(stat.split()[1]) * os.sysconf("SC_PAGE_SIZE") // 1024
            self.assertAlmostEqual(int(rss), resident, delta=2048)
            return int(rss), int(peak)
        start, _ = observe()
        os.write(self.master, b"\n")
        self.until(b"allocated")
        high, peak = observe()
        os.write(self.master, b"\n")
        self.until(b"released")
        low, last = observe()
        self.assertGreater(high - start, 45000)
        self.assertGreater(high - low, 45000)
        self.assertGreaterEqual(last, peak)
        self.assertGreaterEqual(peak, high)
        print("Memory child", pid, "KiB", start, high, low, "peak", last)
        os.write(self.master, b"\n")
        self.status(0)


if __name__ == "__main__":
    unittest.main()
