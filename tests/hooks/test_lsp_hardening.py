#!/usr/bin/env python3
"""LSP, Editor & KB Assurance tests (Task 20.7)."""

import json
import os
import pathlib
import shutil
import subprocess
import tempfile
import unittest

ROOT = pathlib.Path(__file__).resolve().parents[2]


def find_lsp_cmd() -> list[str]:
    override = os.environ.get("PRPL_BIN")
    if override and pathlib.Path(override).is_file():
        return [override, "lsp"]
    example_bin = ROOT / "target" / "debug" / "examples" / "prpl_lsp_stdio"
    build = subprocess.run(
        ["cargo", "build", "--locked", "-p", "prpl-lsp", "--example", "prpl_lsp_stdio"],
        cwd=str(ROOT),
        capture_output=True,
        text=True,
        timeout=120,
        check=False,
    )
    if build.returncode == 0 and example_bin.is_file():
        return [str(example_bin)]
    for rel in ("target/debug/prpl", "target/release/prpl"):
        cand = ROOT / rel
        if cand.is_file():
            return [str(cand), "lsp"]
    raise FileNotFoundError(f"No compiled prpl-lsp binary found: {build.stderr}")


def encode_frame(payload: bytes) -> bytes:
    return f"Content-Length: {len(payload)}\r\n\r\n".encode("ascii") + payload


def encode_json(obj: object) -> bytes:
    return encode_frame(json.dumps(obj).encode("utf-8"))


def decode_frames(raw: bytes) -> list[dict]:
    frames = []
    idx = 0
    while idx < len(raw):
        sep = raw.find(b"\r\n\r\n", idx)
        if sep < 0:
            break
        headers = raw[idx:sep].decode("ascii", errors="replace")
        length = None
        for line in headers.split("\r\n"):
            if line.lower().startswith("content-length:"):
                length = int(line.split(":", 1)[1].strip())
        if length is None:
            break
        body_start = sep + 4
        body_end = body_start + length
        frames.append(json.loads(raw[body_start:body_end].decode("utf-8")))
        idx = body_end
    return frames


def run_lsp_session(payload: bytes, cwd: pathlib.Path) -> tuple[int, list[dict], str]:
    proc = subprocess.run(
        find_lsp_cmd(),
        input=payload,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        cwd=str(cwd),
        timeout=30,
        check=False,
    )
    return proc.returncode, decode_frames(proc.stdout), proc.stderr.decode("utf-8", errors="replace")


class LspHardeningTests(unittest.TestCase):
    def test_jsonrpc_lifecycle_negative_controls(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            stream = b"".join([
                encode_frame(b"{malformed json"),
                encode_json({"jsonrpc": "2.0", "id": 1}),
                encode_json({
                    "jsonrpc": "2.0",
                    "id": 2,
                    "method": "textDocument/hover",
                    "params": {
                        "textDocument": {"uri": "file:///uninit.prpl"},
                        "position": {"line": 0, "character": 0},
                    },
                }),
                encode_json({"jsonrpc": "2.0", "id": 3, "method": "initialize", "params": {}}),
                encode_json({"jsonrpc": "2.0", "id": 4, "method": "initialize", "params": {}}),
                encode_json({"jsonrpc": "2.0", "id": 5, "method": "shutdown"}),
                encode_json({
                    "jsonrpc": "2.0",
                    "id": 6,
                    "method": "textDocument/formatting",
                    "params": {"textDocument": {"uri": "file:///uninit.prpl"}},
                }),
                encode_json({"jsonrpc": "2.0", "method": "exit"}),
            ])
            rc, frames, stderr = run_lsp_session(stream, pathlib.Path(tmp))
            self.assertEqual(rc, 0, stderr)
            codes = [f.get("error", {}).get("code") for f in frames]
            self.assertEqual(codes[0], -32700, f"Expected ParseError (-32700): {frames[0]}")
            self.assertEqual(codes[1], -32600, f"Expected InvalidRequest (-32600): {frames[1]}")
            self.assertEqual(codes[2], -32002, f"Expected ServerNotInitialized (-32002): {frames[2]}")
            version = (ROOT / "VERSION").read_text(encoding="utf-8").strip()
            self.assertEqual(frames[3]["result"]["serverInfo"]["version"], version)
            self.assertEqual(codes[4], -32600, f"Expected InvalidRequest on duplicate init: {frames[4]}")
            self.assertIsNone(frames[5]["result"])
            self.assertEqual(codes[6], -32600, f"Expected InvalidRequest post-shutdown: {frames[6]}")

    def test_utf16_diagnostics_rename_and_cwd_independent_kb_hover(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            pkg = pathlib.Path(tmp) / "demo"
            pkg.mkdir()
            (pkg / "pkg.toml").write_text('[package]\nname = "demo"\n', encoding="utf-8")
            (pkg / "caller.prpl").write_text("print(calc(1))\n", encoding="utf-8")
            helper_uri = (pkg / "helper.prpl").as_uri()
            caller_uri = (pkg / "caller.prpl").as_uri()
            emoji_uri = (pkg / "emoji.prpl").as_uri()
            emoji_src = "// 🌍 performace\nlet n = 1\nn += 2\n// Eytzinger\n"

            stream = b"".join([
                encode_json({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {}}),
                encode_json({
                    "jsonrpc": "2.0",
                    "method": "textDocument/didOpen",
                    "params": {
                        "textDocument": {
                            "uri": emoji_uri,
                            "languageId": "prpl",
                            "version": 1,
                            "text": emoji_src,
                        }
                    },
                }),
                encode_json({
                    "jsonrpc": "2.0",
                    "id": 2,
                    "method": "textDocument/hover",
                    "params": {
                        "textDocument": {"uri": emoji_uri},
                        "position": {"line": 3, "character": 5},
                    },
                }),
                encode_json({
                    "jsonrpc": "2.0",
                    "id": 3,
                    "method": "textDocument/codeAction",
                    "params": {
                        "textDocument": {"uri": emoji_uri},
                        "range": {"start": {"line": 2, "character": 0}, "end": {"line": 2, "character": 6}},
                    },
                }),
                encode_json({
                    "jsonrpc": "2.0",
                    "method": "textDocument/didOpen",
                    "params": {
                        "textDocument": {
                            "uri": helper_uri,
                            "languageId": "prpl",
                            "version": 1,
                            "text": "fn calc(x: int): int { return x + 1 }\n",
                        }
                    },
                }),
                encode_json({
                    "jsonrpc": "2.0",
                    "id": 4,
                    "method": "textDocument/rename",
                    "params": {
                        "textDocument": {"uri": helper_uri},
                        "position": {"line": 0, "character": 4},
                        "newName": "compute",
                    },
                }),
                encode_json({"jsonrpc": "2.0", "id": 5, "method": "shutdown"}),
                encode_json({"jsonrpc": "2.0", "method": "exit"}),
            ])
            # Run from an unrelated temp dir to verify CWD-independent embedded KB
            rc, frames, stderr = run_lsp_session(stream, pathlib.Path(tmp))
            self.assertEqual(rc, 0, stderr)
            by_id = {f["id"]: f for f in frames if "id" in f}
            diags = [f for f in frames if f.get("method") == "textDocument/publishDiagnostics"]
            emoji_diag = next(d for d in diags if d["params"]["uri"] == emoji_uri)
            self.assertEqual(emoji_diag["params"]["version"], 1)
            w010 = next(d for d in emoji_diag["params"]["diagnostics"] if d["code"] == "W010")
            self.assertEqual(w010["range"]["start"]["character"], 6)
            self.assertEqual(w010["range"]["end"]["character"], 16)

            hover_val = by_id[2]["result"]["contents"]["value"]
            self.assertIn("Eytzinger", hover_val)

            actions = by_id[3]["result"]
            self.assertTrue(any(
                e["newText"] == "let mut n"
                for a in actions
                for e in a["edit"]["changes"].get(emoji_uri, [])
            ))

            rename_changes = by_id[4]["result"]["changes"]
            self.assertIn(helper_uri, rename_changes)
            self.assertIn(caller_uri, rename_changes)

    def test_editor_configs_and_headless_vim_nvim_startup(self) -> None:
        vim_cfg = ROOT / "editors" / "vim" / "prpl.vim"
        nvim_cfg = ROOT / "editors" / "neovim" / "prpl.lua"
        vscode_pkg = ROOT / "editors" / "vscode-prpl" / "package.json"
        self.assertIn("setfiletype prpl", vim_cfg.read_text(encoding="utf-8"))
        self.assertIn('prpl = "prpl"', nvim_cfg.read_text(encoding="utf-8"))
        version = (ROOT / "VERSION").read_text(encoding="utf-8").strip()
        self.assertEqual(json.loads(vscode_pkg.read_text(encoding="utf-8"))["version"], version)

        vim = shutil.which("vim")
        if vim:
            proc = subprocess.run(
                [vim, "-u", "NONE", "-N", "-e", "-s", "-c", f"source {vim_cfg}", "-c", "q"],
                capture_output=True,
                text=True,
                timeout=15,
                check=False,
            )
            self.assertEqual(proc.returncode, 0, proc.stderr)

        nvim = shutil.which("nvim")
        if nvim:
            proc = subprocess.run(
                [nvim, "--headless", "-u", "NONE", "-c", f"luafile {nvim_cfg}", "-c", "q"],
                capture_output=True,
                text=True,
                timeout=15,
                check=False,
            )
            self.assertEqual(proc.returncode, 0, proc.stderr)


if __name__ == "__main__":
    unittest.main()
