// Copies the front-end libraries from node_modules to static/vendor.
import { cpSync, mkdirSync, rmSync } from "node:fs";
const out = "static/vendor";
rmSync(out, { recursive: true, force: true });
mkdirSync(out, { recursive: true });
cpSync("node_modules/monaco-editor/min/vs", `${out}/vs`, { recursive: true });
cpSync("node_modules/marked/lib/marked.umd.js", `${out}/marked.umd.js`);
cpSync("node_modules/mermaid/dist/mermaid.min.js", `${out}/mermaid.min.js`);
console.log("vendor files copied to", out);
