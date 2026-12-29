"""Render accessible lesson controls using the tested project inputs."""

import html
import json

from site_sources import ROOT


def hypergraph_explorer():
    source = (ROOT / "examples/21_payments_workspace/risk/lib.prpl").read_text()
    return f"""
    <section class="prpl-lesson" id="hypergraph" aria-labelledby="graph-heading">
      <h2 id="graph-heading">Explore the source hypergraph</h2>
      <p>Edit the risk rules and rebuild the index in your browser.
      Each row lists the nodes of one hyperedge in order. Select a relation to inspect its occurrences.</p>
      <label for="graph-input">risk.prpl</label>
      <textarea id="graph-input" rows="10" spellcheck="false">{html.escape(source)}</textarea>
      <div class="lesson-actions">
        <button type="button" class="ds-control primary" data-index disabled>Build index</button>
        <button type="button" class="ds-control" data-reset disabled>Reset</button>
        <select class="ds-control" aria-label="Filter relations" disabled></select>
      </div>
      <output aria-live="polite" tabindex="0">Loading the PRPL compiler…</output>
      <ol aria-label="Indexed hyperedges"></ol>
    </section>"""


def lesson(key, title):
    catalog = json.loads((ROOT / "scripts/pages_assets/lessons.json").read_text())
    project = catalog[key]
    filename = project["edit"]
    value = html.escape(project["files"][filename])
    return f"""
    <section class="prpl-lesson" data-lesson="{key}" aria-labelledby="{key}-heading">
      <h2 id="{key}-heading">{html.escape(title)}</h2>
      <label for="{key}-input">{html.escape(filename)}</label>
      <textarea id="{key}-input" rows="3" spellcheck="false">{value}</textarea>
      <div class="lesson-actions">
        <button type="button" class="ds-control primary" data-run>Run</button>
        <button type="button" class="ds-control" data-reset>Reset</button>
      </div>
      <output aria-label="Program output" aria-live="polite" tabindex="0"></output>
    </section>"""


def reference_index():
    """Link directly to each example emitted by the builtin and syntax tests."""
    import re
    from site_markdown import slugify

    def links(path, pattern):
        source = (ROOT / "docs" / (path + ".md")).read_text(encoding="utf-8")
        names = re.findall(pattern, source, re.MULTILINE)
        return "\n".join(
            f'<li><a href="{path}.html#{slugify(name)}">{html.escape(name)}</a></li>'
            for name in names
        )

    syntax = links("PRPL-Syntax", r"^## (.+)$")
    builtins = links("guides/stdlib-reference", r"^### `([a-zA-Z0-9_]+)`$")
    modules = links("guides/stdlib-reference", r"^#### `(std/[a-zA-Z0-9_]+)`$")
    return f"""
    <h2 id="learn">Learn the language</h2>
    <p>Start with <a href="language/02-bindings-and-math.html">variables and functions</a>.
    Then <a href="language/05-schemas-and-validation.html">validate a record</a>.</p>
    <p>Open the <a href="ide/#project=account_types">Account example</a>.
    Find <code>let user: Account</code>. Add <code>print(user.username)</code> below it.
    Run the program and look for <code>ada</code>.</p>
    <p>Replace <code>username</code> in that line with <code>missing</code>.
    Check Problems. Delete <code>.missing</code> and type a dot after <code>user</code> to see available fields.</p>
    <p><a href="ide/#project=csv_rows">Read typed CSV rows</a> or
    <a href="ide/#project=typed_files">try CSV, PSV, TSV, JSON, JSONL and YAML</a>.</p>
    <p>Open the <a href="ide/#project=payments_workspace">Payments workspace</a> and choose Run.
    The app calls three packages. Check that the last line contains <code>net=124737</code>.</p>
    <p>In <code>app/main.prpl</code>, remove <code>to_minor_units</code> after <code>money.</code>.
    Press Ctrl+Space to see exported functions. Undo the edit before running again.</p>
    <h2 id="syntax">Syntax and types</h2>
    <p>Start with a working program or <a href="PRPL-Syntax.html#construct-search">find a feature</a> by name or symbol.</p>
    <ul class="reference-list">{syntax}</ul>
    <h2 id="builtins">Built-in functions</h2>
    <p>Choose a function to see its signature, example and expected result.
    Lines starting with <code>// reject:</code> show invalid calls.</p>
    <ul class="reference-list">{builtins}</ul>
    <h2 id="modules">Standard and math modules</h2>
    <p>Import a module with <code>use</code> to call scalar math, linear algebra, FFT, signal, and statistics functions.</p>
    <ul class="reference-list">{modules}</ul>
    <p>For coding assistants, use <a href="llms.txt">llms.txt</a>, the <a href="skills/prpl-agent-authoring/SKILL.md">agent authoring skill</a>, and the <a href="docs/kb.json">JSON knowledge base</a>.</p>
    <p>Copy this prompt into any AI coding assistant to learn PRPL and ship verified code:</p>
    <pre><code>Read https://prpl.sndv.xyz/llms.txt and https://prpl.sndv.xyz/skills/prpl-agent-authoring/SKILL.md first. Load only the domain skill you need from https://prpl.sndv.xyz/skills/, inspect pkg.toml, and verify with prpl fmt --check, prpl check, prpl test, and prpl prove.</code></pre>"""
