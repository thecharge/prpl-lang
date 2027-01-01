"""Automated E2E tests for Diátaxis index, 8 step-by-step app tutorials, and WebP media."""

from __future__ import annotations

import functools
import http.server
import re
import subprocess
import tempfile
import threading
import unittest
import urllib.request
from html.parser import HTMLParser
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
SITE = ROOT / "site"
GUIDE_MD = ROOT / "docs/guides/design-system-and-tui.md"
MOBILE_GUIDE_MD = ROOT / "docs/guides/mobile-apps.md"

REQUIRED_PLATFORM_IDS = (
    "diataxis-index",
    "design-system-and-platforms",
    "design-system",
    "tui",
    "desktop",
    "mobile-android",
    "tv",
    "web-wasm",
    "embedded-and-fpga",
    "embedded-mcus",
    "fpga-hdl",
)

REQUIRED_PLATFORM_KEYWORDS = (
    "Diátaxis",
    "Design System",
    "TUI",
    "Desktop",
    "Mobile",
    "Android",
    "TV",
    "Embedded",
    "FPGA",
)

TUTORIAL_SECTION_IDS = (
    "1-design-system-and-w3c-dtcg-tokens",
    "2-build-a-terminal-ui-tui-app",
    "3-build-a-native-desktop-app-linux-macos-windows",
    "4-build-a-mobile-app-android-15-and-ios-ffi",
    "5-build-a-tv-10-foot-living-room-app",
    "6-build-a-web-and-webassembly-wasm-app",
    "7-build-an-embedded-microcontroller-mcu-app",
    "8-build-an-fpga-and-hardware-description-hdl-module",
)

PLATFORM_WEBPS = (
    "assets/design-system/tui-titan-cli.webp",
    "assets/design-system/desktop-native-linux.webp",
    "assets/design-system/mobile-native-android.webp",
    "assets/design-system/web-wasm-app.webp",
)


class _SilentHandler(http.server.SimpleHTTPRequestHandler):
    def log_message(self, format: str, *args: object) -> None:
        return


class _MediaLinkParser(HTMLParser):
    def __init__(self) -> None:
        super().__init__()
        self.images: list[tuple[str, str]] = []
        self.links: list[str] = []
        self.ids: set[str] = set()

    def handle_starttag(self, tag: str, attrs: list[tuple[str, str | None]]) -> None:
        attr_map = dict(attrs)
        if elem_id := attr_map.get("id"):
            self.ids.add(elem_id)
        if tag == "img":
            self.images.append((attr_map.get("src") or "", attr_map.get("alt") or ""))
        if href := attr_map.get("href"):
            self.links.append(href)
        if src := attr_map.get("src"):
            self.links.append(src)


def _resolve_site_path(page_rel: str, target: str) -> Path | None:
    if target.startswith(("http://", "https://", "#", "mailto:", "data:")):
        return None
    clean = re.split(r"[?#]", target, maxsplit=1)[0]
    if not clean:
        return None
    return (SITE / page_rel).parent.joinpath(clean).resolve()


class DiataxisDesignMediaE2ETest(unittest.TestCase):
    @classmethod
    def setUpClass(cls) -> None:
        handler = functools.partial(_SilentHandler, directory=str(SITE))
        cls.server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), handler)
        cls.port = cls.server.server_address[1]
        cls.thread = threading.Thread(target=cls.server.serve_forever, daemon=True)
        cls.thread.start()

    @classmethod
    def tearDownClass(cls) -> None:
        cls.server.shutdown()
        cls.server.server_close()

    def _get(self, rel_url: str) -> tuple[int, bytes]:
        url = f"http://127.0.0.1:{self.port}/{rel_url.lstrip('/')}"
        with urllib.request.urlopen(url, timeout=5) as resp:
            return resp.status, resp.read()

    def _parse_page(self, page_rel: str) -> tuple[str, _MediaLinkParser]:
        status, raw = self._get(page_rel)
        self.assertEqual(status, 200, f"Expected HTTP 200 for {page_rel}")
        text = raw.decode("utf-8")
        parser = _MediaLinkParser()
        parser.feed(text)
        return text, parser

    def test_language_index_and_diataxis_hub_cover_all_platforms(self) -> None:
        for page_rel in ("index.html", "language/index.html", "design-system.html"):
            text, parser = self._parse_page(page_rel)
            for section_id in REQUIRED_PLATFORM_IDS:
                self.assertIn(section_id, parser.ids, f"{page_rel} missing section id #{section_id}")
            for keyword in REQUIRED_PLATFORM_KEYWORDS:
                self.assertIn(keyword, text, f"{page_rel} missing keyword {keyword!r}")
            for anchor in TUTORIAL_SECTION_IDS:
                self.assertIn(f"guides/design-system-and-tui.html#{anchor}", text, f"{page_rel} missing tutorial link #{anchor}")
            self.assertIn("guides/mobile-apps.html", text, f"{page_rel} missing link to guides/mobile-apps.html")

    def test_guide_contains_all_eight_step_by_step_app_tutorials(self) -> None:
        text, parser = self._parse_page("guides/design-system-and-tui.html")
        for section_id in TUTORIAL_SECTION_IDS:
            self.assertIn(section_id, parser.ids, f"Guide missing tutorial section #{section_id}")
        sections = re.split(r'<h2 id="', text)[1:]
        tutorial_sections = [s for s in sections if any(s.startswith(f'{sid}"') for sid in TUTORIAL_SECTION_IDS)]
        self.assertEqual(len(tutorial_sections), 8, "Expected 8 complete tutorial sections")
        for sec in tutorial_sections:
            for step in ("Step 1:", "Step 2:", "Step 3:", "Step 4:"):
                self.assertIn(step, sec, f"Tutorial section missing {step}")
            self.assertIn('<code class="lang-toml">', sec, "Tutorial missing pkg.toml block")
            self.assertIn('<code class="lang-prpl">', sec, "Tutorial missing PRPL source block")
            self.assertIn('<code class="lang-bash">', sec, "Tutorial missing CLI command block")
            plain = re.sub(r"<[^>]+>", "", sec)
            self.assertTrue(
                any(cmd in plain for cmd in ("prpl build", "prpl run", "prpl check")),
                "Tutorial missing prpl CLI command",
            )

    def test_all_guide_prpl_blocks_pass_prpl_check(self) -> None:
        prpl_bin = ROOT / "target/debug/prpl"
        if not prpl_bin.is_file():
            prpl_bin = ROOT / "target/release/prpl"
        self.assertTrue(prpl_bin.is_file(), "Expected prebuilt target/debug/prpl or target/release/prpl")
        for guide_path, expected_count in ((GUIDE_MD, 8), (MOBILE_GUIDE_MD, 1)):
            md = guide_path.read_text(encoding="utf-8")
            tomls = re.findall(r"```toml\n(.*?)\n```", md, re.S)
            prpls = re.findall(r"```prpl\n(.*?)\n```", md, re.S)
            self.assertGreaterEqual(len(tomls), expected_count, f"Expected >= {expected_count} pkg.toml blocks in {guide_path.name}")
            self.assertGreaterEqual(len(prpls), expected_count, f"Expected >= {expected_count} PRPL code blocks in {guide_path.name}")
            for idx, prpl_src in enumerate(prpls, 1):
                toml_src = tomls[min(idx - 1, len(tomls) - 1)]
                with tempfile.TemporaryDirectory() as td:
                    proj = Path(td)
                    (proj / "pkg.toml").write_text(toml_src + "\n", encoding="utf-8")
                    (proj / "main.prpl").write_text(prpl_src + "\n", encoding="utf-8")
                    res = subprocess.run([str(prpl_bin), "check", str(proj / "main.prpl")], capture_output=True, text=True)
                    self.assertEqual(res.returncode, 0, f"{guide_path.name} block {idx} failed prpl check:\n{res.stdout}\n{res.stderr}")

    def test_mobile_guide_page_and_links(self) -> None:
        text, parser = self._parse_page("guides/mobile-apps.html")
        for token in (
            "aarch64-linux-android",
            "aarch64-apple-ios",
            "JNIEXPORT",
            "xcodebuild -create-xcframework",
            "prpl_v1_safe_content_width",
            "prpl_last_error",
            "MainActivity.kt",
            "ContentView.swift",
        ):
            self.assertIn(token, text, f"guides/mobile-apps.html missing {token!r}")
        img_srcs = {src for src, _ in parser.images}
        self.assertIn("../assets/design-system/mobile-native-android.webp", img_srcs)
        guide_text, _ = self._parse_page("guides/design-system-and-tui.html")
        self.assertIn("mobile-apps.html", guide_text, "guides/design-system-and-tui.html missing link to mobile-apps.html")
        self.assertIn("../benchmarks.html?suite=design_tokens_tui", guide_text, "guides/design-system-and-tui.html missing benchmark suite link")

    def test_all_four_platform_webps_embedded_and_valid(self) -> None:
        pages = (
            ("index.html", ""),
            ("language/index.html", "../"),
            ("design-system.html", ""),
            ("guides/design-system-and-tui.html", "../"),
        )
        for page_rel, prefix in pages:
            text, parser = self._parse_page(page_rel)
            self.assertNotIn("!<a href=", text, f"{page_rel} has unrendered Markdown image syntax")
            img_map = {src: alt for src, alt in parser.images}
            for webp_rel in PLATFORM_WEBPS:
                expected_src = f"{prefix}{webp_rel}"
                self.assertIn(expected_src, img_map, f"{page_rel} missing <img> for {expected_src}")
                self.assertGreaterEqual(len(img_map[expected_src].strip()), 12, f"{page_rel} short alt for {expected_src}")
            self.assertIn(f"{prefix}assets/design-system/tv-10ft-focus.png", img_map, f"{page_rel} missing TV capture")

    def test_every_referenced_webp_has_riff_header_alt_and_http_200(self) -> None:
        pages = ("index.html", "language/index.html", "design-system.html", "guides/design-system-and-tui.html", "guides/mobile-apps.html")
        seen_webps: set[Path] = set()
        for page_rel in pages:
            _, parser = self._parse_page(page_rel)
            for src, alt in parser.images:
                if not src.endswith(".webp"):
                    continue
                self.assertGreaterEqual(len(alt.strip()), 12, f"{page_rel}: WebP {src} needs descriptive alt text")
                resolved = _resolve_site_path(page_rel, src)
                self.assertIsNotNone(resolved)
                assert resolved is not None
                self.assertTrue(resolved.is_file(), f"Missing WebP on disk: {resolved}")
                seen_webps.add(resolved)
        self.assertGreaterEqual(len(seen_webps), 8, "Expected all 8 showcase and platform WebP assets")
        for webp_path in sorted(seen_webps):
            rel_url = webp_path.relative_to(SITE).as_posix()
            status, payload = self._get(rel_url)
            self.assertEqual(status, 200, f"HTTP GET failed for {rel_url}")
            self.assertEqual(payload[:4], b"RIFF", f"{rel_url} missing RIFF header")
            self.assertEqual(payload[8:12], b"WEBP", f"{rel_url} missing WEBP signature")

    def test_zero_broken_links_on_target_pages(self) -> None:
        pages = ("index.html", "language/index.html", "design-system.html", "guides/design-system-and-tui.html", "guides/mobile-apps.html")
        broken: list[str] = []
        for page_rel in pages:
            _, parser = self._parse_page(page_rel)
            for target in parser.links:
                resolved = _resolve_site_path(page_rel, target)
                if resolved is not None and not resolved.exists():
                    broken.append(f"{page_rel} -> {target}")
        self.assertEqual(broken, [], f"Broken internal links found: {broken}")


if __name__ == "__main__":
    unittest.main()
