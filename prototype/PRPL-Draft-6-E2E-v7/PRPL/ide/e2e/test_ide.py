#!/usr/bin/env python3
"""End-to-end test of the PRPL web IDE in a real browser (headless Chrome through Playwright).

python3 ide/e2e/test_ide.py [--url http://localhost:8080] [--shots ide/e2e/screenshots]

Each step checks one feature as a user sees it, and saves a screenshot.
"""

import argparse
import os
import sys
import time

from playwright.sync_api import sync_playwright

STEPS = []


def step(name):
    def deco(fn):
        STEPS.append((name, fn))
        return fn

    return deco


def js(page, code, arg=None):
    return page.evaluate(code, arg)


def at(page, line, column, action=None):
    """Put the cursor at a place, and run an editor action there."""
    js(
        page,
        "a => { const e = monaco.editor.getEditors()[0]; e.setPosition({lineNumber: a[0], column: a[1]}); e.focus();"
        " if (a[2]) e.trigger('test', a[2], {}); }",
        [line, column, action],
    )


def set_text(page, text):
    js(page, "t => { const m = monaco.editor.getEditors()[0].getModel(); m.setValue(t); }", text)


def wait_for(page, code, timeout=20):
    end = time.time() + timeout
    while time.time() < end:
        v = js(page, code)
        if v:
            return v
        time.sleep(0.2)
    raise AssertionError(f"timed out waiting for: {code}")


def open_file(page, path):
    page.click(f'#files li.file[data-path="{path}"]')
    wait_for(page, f"() => monaco.editor.getEditors()[0].getModel().uri.path.endsWith('/{path}')")


def run(page, cmd, coverage=False):
    js(page, "() => { document.querySelector('#output').textContent = ''; }")
    sel = f'#toolbar button[data-cmd="{cmd}"]' + ("[data-coverage]" if coverage else ":not([data-coverage])")
    page.click(sel)
    wait_for(page, "() => /\\(exit code \\d+/.test(document.querySelector('#output').textContent)", 300)
    return page.inner_text("#output")


@step("The IDE loads, and the language server and prover are on")
def loads(page):
    wait_for(page, "() => window.prplReady === true", 60)
    wait_for(page, "() => document.querySelector('#lsp-status').classList.contains('on')")
    assert "on" in page.get_attribute("#prover-status", "class")
    # a fresh copy of the book, so the test never edits the seeded projects
    name = page.evaluate("""async () => {
        const name = 'e2e-' + Date.now().toString(36);
        await fetch('/api/projects', {method: 'POST', headers: {'content-type': 'application/json'},
                                      body: JSON.stringify({name, template: 'book'})});
        await fetch('/api/projects/' + name + '/file?path=playground.prpl', {method: 'PUT', body: ''});
        return name;
    }""")
    page.evaluate("n => loadProjects(n)", name)
    wait_for(page, f"() => state.project === '{name}' && document.querySelectorAll('#files li.file').length >= 10")
    wait_for(page, "() => document.querySelector('#lsp-status').classList.contains('on')")


@step("PRPL highlighting marks keywords, types, decorators, and doc comments")
def highlighting(page):
    open_file(page, "07_shop_test.prpl")
    kinds = js(
        page,
        """() => {
        const toks = monaco.editor.tokenize('/// # T\\n@doc("x")\\ntest "t" {\\n    let n: int = 1_000\\n}', 'prpl');
        return [...new Set(toks.flat().map(t => t.type))];
    }""",
    )
    for want in ("keyword.prpl", "type.prpl", "annotation.prpl", "comment.doc.prpl", "number.prpl", "string.prpl"):
        assert want in kinds, (want, kinds)


@step("The checker underlines an error while you type, and Problems lists it")
def diagnostics(page):
    open_file(page, "playground.prpl")
    set_text(page, "fn demo(): int {\n    let total = 1\n    total = 2\n    return totl\n}\n")
    codes = wait_for(page, "() => { const ms = monaco.editor.getModelMarkers({}); return ms.length >= 2 && ms.map(m => m.code); }")
    assert "E003" in codes and "E002" in codes, codes
    assert int(page.inner_text("#problem-count")) >= 2


@step("A quick fix from the checker turns let into let mut")
def quick_fix(page):
    at(page, 3, 6, "editor.action.quickFix")
    page.wait_for_selector(".action-widget .monaco-list-row.action", timeout=10000)
    page.keyboard.press("Enter")
    wait_for(page, "() => monaco.editor.getEditors()[0].getModel().getLineContent(2) === '    let mut total = 1'")


@step("Completion offers built-ins, package names, and snippets")
def completion(page):
    set_text(page, "fn demo(): text {\n    return mon\n}\n")
    at(page, 2, 15, "editor.action.triggerSuggest")
    page.wait_for_selector(".suggest-widget .monaco-list-row", timeout=10000)
    labels = page.locator(".suggest-widget .monaco-list-row").all_inner_texts()
    assert any("money" in x for x in labels), labels
    page.keyboard.press("Escape")


@step("Hover shows the signature and /// text of a function from another file")
def hover(page):
    set_text(page, "fn demo(): text {\n    return money(5)\n}\n")
    at(page, 2, 14, "editor.action.showHover")
    page.wait_for_selector(".monaco-hover-content", timeout=10000)
    wait_for(page, "() => document.querySelector('.monaco-hover-content').innerText.includes('export fn money(cents: int): text')")


@step("Go to definition opens shop.prpl at the function")
def definition(page):
    at(page, 2, 14, "editor.action.revealDefinition")
    wait_for(page, "() => monaco.editor.getEditors()[0].getModel().uri.path.endsWith('/shop.prpl')")
    line = js(page, "() => monaco.editor.getEditors()[0].getPosition().lineNumber")
    text = js(page, f"() => monaco.editor.getEditors()[0].getModel().getLineContent({line})")
    assert text.startswith("export fn money"), text
    # remove the scratch file so the package tests stay as they were
    page.evaluate("async () => { await fetch(`/api/projects/${state.project}/file?path=playground.prpl`, {method: 'DELETE'}); }")
    page.click('#tabs .tab[data-path="playground.prpl"] b')
    page.evaluate("refreshFiles()")


@step("Test runs every test in both memory backends")
def tests(page):
    open_file(page, "07_shop_test.prpl")
    out = run(page, "test")
    assert "42 passed, 0 failed, in both memory backends" in out, out[-500:]
    assert "PASS apply 25 percent" in out and "PASS money(10) is 0.10" in out, "each case has its own result"
    assert "tiers: unit 40, integration 1, e2e 1" in out, out[-300:]


@step("Coverage marks the lines that never ran")
def coverage(page):
    out = run(page, "test", coverage=True)
    assert "coverage: 30 of 30 statements ran (100.0%)" in out, out[-400:]


@step("Mutation tests report the score and the surviving change")
def mutate(page):
    out = run(page, "mutate")
    assert "mutation score: 27 of 27 mutants killed (100.0%), 1 excluded with a reason" in out, out[-400:]
    assert "EXCLUDED shop.prpl:29" in out


@step("Doc writes the book from passing tests, and the Book panel shows it")
def doc(page):
    out = run(page, "doc")
    assert "Wrote 33 pages from 42 passing tests" in out, out[-300:]
    wait_for(
        page, "() => document.querySelector('#doc-view h1') && document.querySelector('#doc-view h1').textContent === 'PRPL by Example'"
    )
    wait_for(page, "() => document.querySelector('#doc-view .mermaid svg')")
    page.click("#doc-view a[href='07-shop/index.md']")
    page.click("#doc-view a[href='01-factories.md']")
    wait_for(page, "() => document.querySelector('#doc-view h1').textContent === 'Build test data with a factory'")
    page.click("#doc-view a.open-test")
    wait_for(page, "() => monaco.editor.getEditors()[0].getModel().uri.path.endsWith('/07_shop_test.prpl')")


@step("The tier filter runs only the end-to-end test, and Update snapshots works")
def tiers_and_snapshots(page):
    page.select_option("#tier", "e2e")
    out = run(page, "test")
    page.select_option("#tier", "")
    assert "PASS the program prints a receipt [e2e]" in out and "tiers: unit 0, integration 0, e2e 1" in out, out[-400:]
    page.click('#toolbar button[data-update="1"]')
    wait_for(page, "() => /\\(exit code \\d+/.test(document.querySelector('#output').textContent)", 300)
    assert "42 passed" in page.inner_text("#output")
    assert page.locator('#files li.file[data-path="__snapshots__/07_shop_test.prpl.snap"]').count() == 1


@step("The static checker marks a type error in a function that never runs, and hover shows inferred types")
def static_types(page):
    page.evaluate("async () => { await fetch(`/api/projects/${state.project}/file?path=types_demo.prpl`, {method: 'PUT', body: ''}); }")
    page.evaluate("refreshFiles()")
    page.wait_for_selector('#files li.file[data-path="types_demo.prpl"]')
    open_file(page, "types_demo.prpl")
    set_text(page, 'fn never_called(): int {\n    let xs = [1, 2] |> map(n => n * 2) |> collect()\n    return "text"\n}\n')
    msg = wait_for(page, "() => { const m = monaco.editor.getModelMarkers({}).find(m => m.code === 'E005'); return m && m.message; }")
    assert "this returns text, but the function gives int" in msg, msg
    at(page, 2, 10, "editor.action.showHover")
    page.wait_for_selector(".monaco-hover-content", timeout=10000)
    wait_for(page, "() => document.querySelector('.monaco-hover-content').innerText.includes('xs: int[]')")
    page.evaluate("async () => { await fetch(`/api/projects/${state.project}/file?path=types_demo.prpl`, {method: 'DELETE'}); }")
    page.click('#tabs .tab[data-path="types_demo.prpl"] b')
    page.evaluate("refreshFiles()")


@step("A new scratch program runs, with a cap loop trace")
def scratch(page):
    page.select_option("#project", "scratch")
    wait_for(
        page, "() => monaco.editor.getEditors()[0].getModel() && monaco.editor.getEditors()[0].getModel().uri.path.endsWith('/main.prpl')"
    )
    set_text(page, "let squares = for i in 0..6 cap 3 {\n    sleep(60 - i * 10)\n    yield i * i\n}\nprint(squares)\n")
    page.check("#trace")
    out = run(page, "run")
    page.uncheck("#trace")
    assert "[0, 1, 4, 9, 16, 25]" in out and "trace:" in out and "(exit code 0" in out, out[-600:]


@step("A memory boundary turns running out into a MemoryError value")
def memory_boundary(page):
    set_text(
        page,
        'use "std/mem"\nfn numbers(n: int): int[] {\n    let xs = for i in 0..n {\n        yield i\n    }\n    return xs\n}\n'
        "let r = mem.limit(1_000, () => len(numbers(500)))\n"
        'if r is MemoryError.Full(needed, limit) {\n    print("needed {needed}, limit {limit}")\n}\n',
    )
    out = run(page, "run")
    assert "needed 4016, limit 1000" in out and "(exit code 0" in out, out[-300:]


@step("W003 marks a value that piles up in a loop, and a typed ring queue keeps memory flat")
def ring_queue(page):
    set_text(
        page,
        "type State = { x: float, v: float }\nlet mut s: State = { x: 1.0, v: 0.0 }\nfor i in 0..3 {\n"
        "    s = { x: s.x + s.v, v: s.v - 0.5 }\n}\nprint(s.x)\n",
    )
    msg = wait_for(
        page,
        "() => { const m = monaco.editor.getModelMarkers({}).find(m => m.code === 'W003'); return m && m.severity === 4 && m.message; }",
    )
    assert "keeps a new value of s in memory" in msg, msg
    kinds = js(page, "() => [...new Set(monaco.editor.tokenize('let r: Ring<int> = queue.ring(2)', 'prpl').flat().map(t => t.type))]")
    assert "type.prpl" in kinds, kinds
    set_text(
        page,
        'use "std/queue"\nuse "std/mem"\ntype State = { x: float, v: float }\n'
        "fn last(n: int): int {\n    let recent: Ring<State> = queue.ring(3)\n    for i in 0..n {\n"
        "        queue.push(recent, { x: float(i), v: 0.0 })\n    }\n    return queue.len(recent)\n}\n"
        "print(mem.limit(1_000, () => last(20_000)) or -1)\nlet bad: Ring<text> = queue.ring(2)\n",
    )
    wait_for(page, "() => monaco.editor.getModelMarkers({}).some(m => m.code === 'E048')")
    set_text(
        page, js(page, "() => monaco.editor.getEditors()[0].getModel().getValue()").replace("let bad: Ring<text> = queue.ring(2)\n", "")
    )
    out = run(page, "run")
    assert "\n3\n" in out and "(exit code 0" in out, out[-300:]


@step("Fix applies every fix the checker offers, and the editor shows the new text")
def fix_all(page):
    set_text(page, "let count = 0\ncount = 1\nlet total = 0\ntotal += 2\nprint(count + total)\n")
    out = run(page, "fix")
    assert "(exit code 0" in out, out[-300:]
    text = wait_for(
        page, "() => { const t = monaco.editor.getEditors()[0].getModel().getValue(); return t.includes('let mut total') && t; }"
    )
    assert "let mut count = 0" in text, text


@step("Inputs reach main, and Fail stage makes a Level 3 stage fail")
def inputs_and_stages(page):
    set_text(page, "fn main(args: text[]) {\n    print(args)\n}\n")
    page.fill("#args", "red green -v")
    out = run(page, "run")
    page.fill("#args", "")
    assert '["red", "green", "-v"]' in out, out[-300:]
    set_text(
        page,
        '@stage("train")\nfn train_step(n: int): int or NodeError {\n    return n * 2\n}\n'
        'let w = train_step(4)\nif w is NodeError {\n    print("the train stage is down")\n} else {\n    print(w)\n}\n',
    )
    page.select_option("#level", "3")
    assert "\n8\n" in run(page, "run")
    page.fill("#fail-stage", "train")
    out = run(page, "run")
    page.fill("#fail-stage", "")
    page.select_option("#level", "2")
    assert "the train stage is down" in out, out[-300:]


@step("Lock writes prpl.lock, and the file list shows it")
def lock(page):
    set_text(page, 'print("locked")\n')
    out = run(page, "lock")
    assert "wrote" in out and "prpl.lock" in out, out[-300:]
    page.wait_for_selector('#files li.file[data-path="prpl.lock"]')


@step("Prove finds a counterexample with Z3")
def prove(page):
    set_text(
        page,
        "fn twice(n: int): int {\n    return n * 2\n}\n"
        'prove "twice is bigger" {\n    let n: int(0, 100) = any()\n    assert(twice(n) > n)\n}\n',
    )
    out = run(page, "prove")
    assert "n = 0" in out, out[-500:]


@step("AST shows the tree with metadata")
def ast(page):
    out = run(page, "ast")
    assert '"complexity"' in out
    page.wait_for_selector("#ast details summary")


@step("A Level 3 program is checked at Level 2 and gets a level error")
def levels(page):
    set_text(page, "let small: u8 = 7\nprint(small)\n")
    here = "monaco.editor.getModelMarkers({resource: monaco.editor.getEditors()[0].getModel().uri})"
    codes = wait_for(page, f"() => {{ const ms = {here}.filter(m => m.code === 'E030'); return ms.length && ms.map(m => m.code); }}")
    assert "E030" in codes, codes
    page.select_option("#level", "3")
    wait_for(page, f"() => {here}.filter(m => m.code === 'E030').length === 0")
    out = run(page, "run")
    assert "7" in out and "(exit code 0" in out, out
    page.select_option("#level", "2")


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--url", default="http://localhost:8080")
    ap.add_argument("--shots", default=os.path.join(os.path.dirname(os.path.abspath(__file__)), "screenshots"))
    a = ap.parse_args()
    os.makedirs(a.shots, exist_ok=True)
    failed = 0
    with sync_playwright() as p:
        browser = p.chromium.launch(channel="chrome", headless=True)
        page = browser.new_page(viewport={"width": 1600, "height": 950})
        errors = []
        page.on("pageerror", lambda e: errors.append(str(e)))
        page.goto(a.url)
        for i, (name, fn) in enumerate(STEPS, 1):
            t0 = time.time()
            try:
                fn(page)
                status = "PASS"
            except Exception as e:  # report and go on, so one failure shows the rest
                status, failed = f"FAIL {type(e).__name__}: {str(e)[:300]}", failed + 1
            page.screenshot(path=os.path.join(a.shots, f"{i:02d}.png"))
            print(
                f"{status[:4]} {i:02d} {name} ({time.time() - t0:.1f} s)" + ("" if status == "PASS" else "\n     " + status[5:]), flush=True
            )
        if errors:
            print("Browser errors:", *errors[:5], sep="\n  ")
        browser.close()
    print(f"{len(STEPS) - failed} of {len(STEPS)} IDE steps pass.")
    return 1 if failed or errors else 0


if __name__ == "__main__":
    sys.exit(main())
