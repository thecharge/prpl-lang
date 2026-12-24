"""Read first-party prose from published HTML, including help and accessible names."""

from html.parser import HTMLParser
import re
from pathlib import Path

from check_prose import MAX_WORDS, count_words, split_sentences

BLOCKS = set("""address article aside blockquote button caption dd details dialog div dl dt fieldset
figcaption figure footer form h1 h2 h3 h4 h5 h6 header label legend li main nav ol option p section
summary table td th title ul""".split())
CODE = {"script", "style", "pre", "textarea", "code", "svg"}
ATTRIBUTES = {"alt", "aria-description", "aria-label", "placeholder", "title"}


class PublishedProse(HTMLParser):
    def __init__(self, path):
        super().__init__(convert_charrefs=True)
        self.path = path
        self.raw = []
        self.line = 1
        self.ignored = []
        self.diagram = False
        self.errors = []

    def inspect(self, value, line):
        text = " ".join(value.split())
        for sentence in split_sentences(text):
            count = count_words(sentence)
            if count > MAX_WORDS:
                self.errors.append(f"{self.path}:{line}: {count} words (maximum {MAX_WORDS}): {sentence}")

    def flush(self):
        if self.raw:
            text = "".join(self.raw)
            if self.diagram:
                for offset, line in enumerate(text.splitlines()):
                    labels = re.findall(r'"([^"]+)"|\|([^|]+)\||(?:--?>>?|--):?[^:]*:\s*(.+)$', line)
                    for match in labels:
                        self.inspect(next(value for value in match if value), self.line + offset)
            else:
                self.inspect(text, self.line)
            self.raw.clear()

    def handle_starttag(self, tag, attrs):
        if self.ignored:
            if tag in CODE:
                self.ignored.append(tag)
            return
        if tag in BLOCKS:
            self.flush()
        if tag == "div" and "mermaid" in (dict(attrs).get("class") or "").split():
            self.diagram = True
        for key, value in attrs:
            if key in ATTRIBUTES and value:
                self.inspect(value, self.getpos()[0])
        if tag in CODE:
            if tag == "code":
                self.handle_data(" code ")
            else:
                self.flush()
            self.ignored.append(tag)
        elif tag == "br":
            self.handle_data(" ")

    def handle_endtag(self, tag):
        if self.ignored:
            if tag == self.ignored[-1]:
                self.ignored.pop()
        elif tag in BLOCKS:
            self.flush()
            if tag == "div":
                self.diagram = False

    def handle_data(self, data):
        if self.ignored or (not self.raw and not data.strip()):
            return
        if not self.raw:
            self.line = self.getpos()[0]
        self.raw.append(data)

    def close(self):
        super().close()
        self.flush()


def check_html(path: Path):
    parser = PublishedProse(path)
    parser.feed(path.read_text())
    parser.close()
    return parser.errors


def published_html(site):
    return [path for path in sorted(site.rglob("*.html")) if not path.is_relative_to(site / "ide/vendor")]


if __name__ == "__main__":
    root = Path(__file__).resolve().parents[1]
    failures = [error for path in published_html(root / "site") for error in check_html(path)]
    for error in failures:
        print(error)
    raise SystemExit(bool(failures))
