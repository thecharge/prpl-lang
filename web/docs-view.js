// Documentation panel rendering and strict DOM sanitization for the PRPL IDE.
import { messages } from "./messages.js";
import { clearNode } from "./telemetry.js";

const BLOCKED_TAGS = new Set([
  "SCRIPT",
  "IFRAME",
  "OBJECT",
  "EMBED",
  "FORM",
  "STYLE",
  "LINK",
  "META",
]);

function stripUnsafeAttributes(node) {
  for (const attr of Array.from(node.attributes)) {
    const lname = attr.name.toLowerCase();
    const val = attr.value.trim().toLowerCase();
    const isUrlAttr = lname === "href" || lname === "src" || lname === "xlink:href";
    const isUnsafeUrl =
      val.startsWith("javascript:") || val.startsWith("data:") || val.startsWith("vbscript:");
    if (lname.startsWith("on") || (isUrlAttr && isUnsafeUrl)) {
      node.removeAttribute(attr.name);
    }
  }
}

export function sanitizeDomTree(root) {
  const walker = document.createTreeWalker(root, NodeFilter.SHOW_ELEMENT);
  const toRemove = [];
  let node = walker.nextNode();
  while (node) {
    if (BLOCKED_TAGS.has(node.tagName)) toRemove.push(node);
    else stripUnsafeAttributes(node);
    node = walker.nextNode();
  }
  for (const el of toRemove) el.remove();
}

function wrapScrollTables(view) {
  for (const table of view.querySelectorAll("table")) {
    if (table.parentElement.classList.contains("table-scroll")) continue;
    const region = document.createElement("div");
    region.className = "table-scroll";
    region.tabIndex = 0;
    region.setAttribute("role", "region");
    region.setAttribute("aria-label", messages.scrollTable);
    table.replaceWith(region);
    region.append(table);
  }
}

function attachSnippetButtons(view, tab, isTestSnippet, openSnippet) {
  for (const pre of view.querySelectorAll("pre")) pre.tabIndex = 0;
  view.querySelectorAll("pre code.language-prpl").forEach((codeEl) => {
    const pre = codeEl.closest("pre");
    if (!pre || pre.querySelector("button.try-btn")) return;
    const btn = document.createElement("button");
    btn.className = "try-btn";
    btn.textContent = messages.tryInEditor;
    btn.onclick = () => {
      const snippet = codeEl.textContent || "";
      openSnippet(snippet, tab === "syntax" ? (isTestSnippet(snippet) ? 2 : 1) : null);
    };
    pre.appendChild(btn);
  });
}

async function renderMermaidBlocks(view) {
  if (!window.mermaid) return;
  for (const codeEl of view.querySelectorAll("pre > code.language-mermaid")) {
    const div = document.createElement("div");
    div.className = "mermaid";
    div.textContent = codeEl.textContent || "";
    codeEl.parentElement.replaceWith(div);
  }
  try {
    await window.mermaid.run({ nodes: view.querySelectorAll(".mermaid") });
  } catch (_) {
    // keep raw diagram if mermaid encounters syntax edge case
  }
}

export async function renderDocView({ tab, raw, view, isTestSnippet, openSnippet }) {
  clearNode(view);
  if (tab === "llms") {
    const pre = document.createElement("pre");
    const code = document.createElement("code");
    code.textContent = raw;
    pre.appendChild(code);
    view.appendChild(pre);
    return;
  }
  if (window.marked) {
    const doc = new DOMParser().parseFromString(window.marked.parse(raw), "text/html");
    sanitizeDomTree(doc.body);
    for (const heading of doc.querySelectorAll("h1")) {
      const section = document.createElement("h2");
      section.textContent = heading.textContent;
      heading.replaceWith(section);
    }
    while (doc.body.firstChild) view.appendChild(doc.body.firstChild);
  } else {
    const pre = document.createElement("pre");
    pre.textContent = raw;
    view.appendChild(pre);
  }
  wrapScrollTables(view);
  attachSnippetButtons(view, tab, isTestSnippet, openSnippet);
  await renderMermaidBlocks(view);
}
