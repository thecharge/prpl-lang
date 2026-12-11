"""`prpl doc`: documentation built only from passing tests (S-KB-1 to S-KB-10)."""

from .fsutil import read_text
import hashlib
import json
import os
import re
import tomllib

from .errors import CompileError
from .checker import walk

SEGMENT = re.compile(r"^\d\d-[a-z0-9]+(-[a-z0-9]+)*$")
MAX_WORDS = 20


def doc_path(test):
    for d in test.decorators or []:
        if d.name == "doc":
            if len(d.args) != 1 or d.args[0].kind != "Str" or not all(isinstance(p, str) for p in d.args[0].parts):
                raise CompileError(
                    "E038",
                    d.line,
                    "@doc needs one plain text path",
                    "The path places the page in the book.",
                    'Write @doc("02-values/01-let").',
                )
            return "".join(d.args[0].parts), d.line
    return None, None


def first_line(node):
    lines = [node.line] + [d.line for d in getattr(node, "decorators", None) or []]
    return min(lines)


def source_of(lines, node, skip_doc=True):
    """The exact text of a declaration or test, from its first decorator to its closing brace."""
    start = first_line(node)
    text = lines[start - 1 : node.end_line]
    if skip_doc:
        text = [t for t in text if not t.strip().startswith("@doc(")]
    return "\n".join(text)


def prose_of(lines, node):
    """The `///` lines right above the declaration (S-KB-2)."""
    i = first_line(node) - 2
    out = []
    while i >= 0 and lines[i].strip().startswith("///"):
        out.append(re.sub(r"^\s*/// ?", "", lines[i]))
        i -= 1
    return list(reversed(out))


def long_sentences(prose):
    text = re.sub(r"```.*?```", "", "\n".join(prose), flags=re.S)
    for line in text.splitlines():
        s = re.sub(r"`[^`]*`", "X", line.strip())
        s = re.sub(r"\[([^\]]*)\]\([^)]*\)", r"\1", s)
        s = re.sub(r"^#+\s*|^[-*]\s+|^\d+\.\s+", "", s)
        for sent in re.split(r"(?<=[.!?])\s+", s):
            words = [w for w in sent.split() if re.search(r"[A-Za-z0-9]", w)]
            if len(words) > MAX_WORDS:
                yield sent


def helpers_of(test, decls):
    """Functions and types of the same file that the test uses, directly or not (S-KB-4). Source order."""
    seen, work = set(), [test]
    while work:
        node = work.pop(0)
        for n in walk(getattr(node, "body", None) or node):
            for attr in ("name", "enum", "type"):
                v = getattr(n, attr, None)
                if isinstance(v, str) and v in decls and v not in seen:
                    seen.add(v)
                    for d in decls[v]:
                        work.append(d)
                        for dec in d.decorators or []:
                            if dec.name in decls and dec.name not in seen:
                                seen.add(dec.name)
                                work.extend(decls[dec.name])
    return sorted((d for name in seen for d in decls[name]), key=lambda d: d.line)


def collect(loader):
    """Find every doc test, check its path and prose, and read kb.toml (S-KB-1, S-KB-2, S-KB-5)."""
    entry = next(p for p in loader.order if p.is_entry)
    kb_file = os.path.join(entry.root, "kb.toml")
    if not os.path.exists(kb_file):
        raise CompileError(
            "E037",
            1,
            "kb.toml is missing",
            "The book needs its section titles and order.",
            "Add kb.toml with [book] title and [sections].",
            file=kb_file,
        )
    with open(kb_file, "rb") as f:
        kb = tomllib.load(f)
    sections = kb.get("sections", {})
    pages, seen_paths, seen_slots = [], {}, {}
    for path, prog in entry.files:
        lines = read_text(path).splitlines()
        decls = {}
        for item in prog.items:
            if item.kind in ("FnDecl", "TypeDecl", "EnumDecl") and getattr(item, "body", True) is not None:
                decls.setdefault(item.name, []).append(item)
        for item in prog.items:
            if item.kind != "Test":
                continue
            p, dline = doc_path(item)
            if p is None:
                continue
            segs = p.split("/")
            bad = [s for s in segs if not SEGMENT.match(s)]
            if bad:
                raise CompileError(
                    "E038",
                    dline,
                    f"the doc path part {bad[0]} has the wrong form",
                    "Each part is two digits, a dash, and lowercase words.",
                    'Write a part like "03-loops".',
                    file=path,
                )
            for k in range(1, len(segs)):
                folder = "/".join(segs[:k])
                if folder not in sections:
                    raise CompileError(
                        "E037",
                        dline,
                        f"the section {folder} is not in kb.toml",
                        "Every folder of the book needs a title in kb.toml.",
                        f'Add "{folder}" = "Title" under [sections].',
                        file=path,
                    )
            if p in seen_paths or p in sections:
                raise CompileError(
                    "E038",
                    dline,
                    f"two pages use the path {p}",
                    f"The other one is {seen_paths.get(p, 'a section')}.",
                    "Give each page its own path.",
                    file=path,
                )
            slot = ("/".join(segs[:-1]), segs[-1][:2])
            if slot in seen_slots:
                raise CompileError(
                    "E038",
                    dline,
                    f"two pages have the number {slot[1]} in one section",
                    f"The other one is {seen_slots[slot]}.",
                    "Give each page its own number.",
                    file=path,
                )
            seen_paths[p] = seen_slots[slot] = f'test "{item.name}"'
            prose = prose_of(lines, item)
            if not prose or not prose[0].startswith("# "):
                raise CompileError(
                    "E039",
                    item.line,
                    f'the doc test "{item.name}" has no title',
                    "The first /// line must be a heading.",
                    "Add /// # Title above the test.",
                    file=path,
                )
            for sent in long_sentences(prose):
                raise CompileError(
                    "E039",
                    item.line,
                    "a doc sentence has more than 20 words",
                    f"The sentence is: {sent}",
                    "Split it into two sentences.",
                    file=path,
                )
            helpers = helpers_of(item, decls)
            pages.append(
                {
                    "path": p,
                    "title": prose[0][2:].strip(),
                    "prose": "\n".join(prose[1:]).strip(),
                    "recipe": source_of(lines, item),
                    "helpers": [source_of(lines, d, skip_doc=False) for d in helpers],
                    "test": item.name,
                    "file": os.path.basename(path),
                    "line": item.line,
                    "node": item,
                }
            )
    for folder in sections:
        if not all(SEGMENT.match(s) for s in folder.split("/")):
            raise CompileError(
                "E038",
                1,
                f"the section {folder} has the wrong form",
                "Each part is two digits, a dash, and lowercase words.",
                'Write a section like "03-loops".',
                file=kb_file,
            )
    pages.sort(key=lambda pg: pg["path"])
    return kb, pages


def helper_sep(lang):
    """Python style wants two blank lines between top-level functions."""
    return "\n\n\n" if lang == "python" else "\n\n"


def fence(lang, text):
    return f"```{lang}\n{text.rstrip()}\n```"


def render(kb, pages):
    """Return {relative file name: text}. The same input gives the same bytes (S-KB-8)."""
    title = kb.get("book", {}).get("title", "Book")
    sections = kb.get("sections", {})
    files = {}
    for i, pg in enumerate(pages):
        body = [f"# {pg['title']}", ""]
        if pg["prose"]:
            body += [pg["prose"], ""]
        lang = pg.get("lang", "prpl")
        body += ["## Recipe", "", fence(lang, pg["recipe"]), ""]
        if pg["helpers"]:
            note = pg.get("helpers_note", "The recipe uses these declarations from the same file.")
            body += ["## Helpers", "", note, "", fence(lang, helper_sep(lang).join(pg["helpers"])), ""]
        if pg.get("cases"):
            body += ["## Cases", "", f"Each case is its own test. All {len(pg['cases'])} pass.", ""]
            body += [f"- `{c}`" for c in pg["cases"]] + [""]
        body += ["## Output", ""]
        body += [fence("console", pg["output"]) if pg["output"].strip() else "This recipe prints nothing. Its checks pass.", ""]
        proof = pg.get("verified", "It passes in the tree and slab backends.")
        body += [
            "---",
            "",
            f"Verified by the test `{pg['test']}` in `{pg['file']}` (line {pg['line']}). {proof} Fingerprint: `{pg['fingerprint']}`.",
            "",
        ]
        nav = []
        if i > 0:
            nav.append(f"Back: [{pages[i - 1]['title']}]({rel(pg['path'], pages[i - 1]['path'])}.md)")
        if i + 1 < len(pages):
            nav.append(f"Next: [{pages[i + 1]['title']}]({rel(pg['path'], pages[i + 1]['path'])}.md)")
        if nav:
            body += [" · ".join(nav), ""]
        files[pg["path"] + ".md"] = "\n".join(body)
    # one index per folder, children in number order
    folders = sorted(set([""] + list(sections)))
    for folder in folders:
        kids = sorted(
            set(child_of(folder, s) for s in sections if parent(s) == folder)
            | set(child_of(folder, pg["path"]) for pg in pages if parent(pg["path"]) == folder)
        )
        lines = [f"# {title if folder == '' else sections[folder]}", ""]
        if folder == "":
            lines += [
                f"This book has {plural(len(pages), 'page')}. A passing test made each page.",
                "",
                "```mermaid",
                "graph TD",
                '    root["' + title + '"]',
            ]
            for s in sorted(sections):
                lines.append(f'    {node_id(parent(s))} --> {node_id(s)}["{sections[s]}"]')
            lines += ["```", ""]
        for k in kids:
            full = k if folder == "" else f"{folder}/{k}"
            if full in sections:
                lines.append(f"- [{sections[full]}]({k}/index.md)")
            else:
                pg = next(p for p in pages if p["path"] == full)
                lines.append(f"- [{pg['title']}]({k}.md)")
        lines.append("")
        files[(folder + "/" if folder else "") + "index.md"] = "\n".join(lines)
    # one file to read in order, and one file for tools
    book = [f"# {title}", ""]
    last = []
    for pg in pages:
        segs = pg["path"].split("/")[:-1]
        for k in range(len(segs)):
            if segs[: k + 1] != last[: k + 1]:
                book += ["#" * (k + 2) + " " + sections["/".join(segs[: k + 1])], ""]
        last = segs
        level = "#" * (len(segs) + 2)
        book += [level + " " + pg["title"], ""]
        if pg["prose"]:
            book += [pg["prose"], ""]
        lang = pg.get("lang", "prpl")
        book += [fence(lang, pg["recipe"]), ""]
        if pg["helpers"]:
            book += [fence(lang, helper_sep(lang).join(pg["helpers"])), ""]
        if pg["output"].strip():
            book += ["Output:", "", fence("console", pg["output"]), ""]
    files["book.md"] = "\n".join(book)
    files["kb.json"] = (
        json.dumps(
            {
                "title": title,
                "sections": sections,
                "pages": [
                    {
                        k: pg[k]
                        for k in (
                            "path",
                            "title",
                            "prose",
                            "recipe",
                            "helpers",
                            "output",
                            "test",
                            "file",
                            "line",
                            "fingerprint",
                            "lang",
                            "tier",
                        )
                        if k in pg
                    }
                    for pg in pages
                ],
            },
            indent=2,
        )
        + "\n"
    )
    return files


def parent(path):
    return path.rsplit("/", 1)[0] if "/" in path else ""


def child_of(folder, path):
    rest = path[len(folder) + 1 :] if folder else path
    return rest.split("/")[0]


def node_id(path):
    return "root" if path == "" else "n_" + re.sub(r"[^a-z0-9]", "_", path)


def rel(from_path, to_path):
    up = from_path.count("/")
    return "../" * up + to_path


def fingerprint(pg):
    h = hashlib.sha256()
    for part in [pg["recipe"]] + pg["helpers"] + [pg["output"]]:
        h.update(part.encode() + b"\0")
    return h.hexdigest()[:12]


def plural(n, word):
    return f"{n} {word}" + ("" if n == 1 else "s")
