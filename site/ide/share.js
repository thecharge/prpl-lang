// Pure URL-hash encoding/decoding for single-file snippets and multi-file PRPL projects.

function toBase64Url(text) {
  const bytes = new TextEncoder().encode(text);
  let bin = "";
  for (const b of bytes) bin += String.fromCharCode(b);
  return btoa(bin).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");
}

function fromBase64Url(encoded) {
  const normalized = encoded.replaceAll("-", "+").replaceAll("_", "/");
  const pad = normalized.length % 4 === 0 ? "" : "=".repeat(4 - (normalized.length % 4));
  const bin = atob(normalized + pad);
  const bytes = Uint8Array.from(bin, (c) => c.charCodeAt(0));
  return new TextDecoder().decode(bytes);
}

function parseLevel(raw) {
  const level = Number(raw);
  return [1, 2, 3].includes(level) ? level : null;
}

export function encodeShareSnippet(source, level = 2) {
  const lvl = parseLevel(level) ?? 2;
  return `#code=${toBase64Url(String(source || ""))}&level=${lvl}`;
}

export function encodeShareProject(files, activeFile, level = 2) {
  const lvl = parseLevel(level) ?? 2;
  const payload = JSON.stringify({
    files: files && typeof files === "object" ? files : {},
    activeFile: String(activeFile || ""),
  });
  return `#files=${toBase64Url(payload)}&level=${lvl}`;
}

export function decodeShareHash(rawHash) {
  const hash = String(rawHash || "").replace(/^#/, "");
  if (!hash) return null;
  const params = new URLSearchParams(hash);
  const exampleId = params.get("example") || params.get("project");
  if (exampleId) return { kind: "example", exampleId };
  const level = parseLevel(params.get("level"));
  const encodedFiles = params.get("files");
  if (encodedFiles) {
    try {
      const parsed = JSON.parse(fromBase64Url(encodedFiles));
      if (parsed && parsed.files && typeof parsed.files === "object") {
        return {
          kind: "project",
          files: parsed.files,
          activeFile: typeof parsed.activeFile === "string" ? parsed.activeFile : "",
          level,
        };
      }
    } catch (_) {
      return null;
    }
  }
  const encodedCode = params.get("code");
  if (encodedCode) {
    try {
      return { kind: "snippet", code: fromBase64Url(encodedCode), level };
    } catch (_) {
      return null;
    }
  }
  return null;
}
