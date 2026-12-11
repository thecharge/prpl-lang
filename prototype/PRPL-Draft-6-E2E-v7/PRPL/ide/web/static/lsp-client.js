// A small Language Server Protocol client over WebSocket, wired to Monaco.
// The server is `prpl lsp`, the real checker of the VM.
class LspClient {
  constructor(url, rootUri, level, onStatus) {
    this.url = url; this.rootUri = rootUri; this.level = level; this.onStatus = onStatus;
    this.nextId = 0; this.waiting = new Map(); this.handlers = {}; this.ready = null; this.versions = new Map();
  }

  start() {
    this.ready = new Promise((resolve, reject) => {
      this.ws = new WebSocket(this.url);
      this.ws.onopen = async () => {
        try {
          await this.request("initialize", { processId: null, rootUri: this.rootUri, capabilities: {},
            initializationOptions: { level: this.level } });
          this.notify("initialized", {});
          this.onStatus(true); resolve();
        } catch (e) { reject(e); }
      };
      this.ws.onmessage = (ev) => this.receive(JSON.parse(ev.data));
      this.ws.onclose = () => { this.onStatus(false); for (const [, w] of this.waiting) w.reject(new Error("closed")); };
      this.ws.onerror = () => this.onStatus(false);
    });
    return this.ready;
  }

  stop() { try { this.ws.close(); } catch (e) { /* already closed */ } }

  receive(msg) {
    if (msg.id !== undefined && this.waiting.has(msg.id)) {
      const w = this.waiting.get(msg.id); this.waiting.delete(msg.id);
      msg.error ? w.reject(new Error(msg.error.message)) : w.resolve(msg.result);
    } else if (msg.method && this.handlers[msg.method]) {
      this.handlers[msg.method](msg.params);
    }
  }

  request(method, params) {
    const id = ++this.nextId;
    return new Promise((resolve, reject) => {
      this.waiting.set(id, { resolve, reject });
      this.ws.send(JSON.stringify({ jsonrpc: "2.0", id, method, params }));
    });
  }

  notify(method, params) { this.ws.send(JSON.stringify({ jsonrpc: "2.0", method, params })); }
  on(method, fn) { this.handlers[method] = fn; }

  didOpen(uri, text) {
    this.versions.set(uri, 1);
    this.notify("textDocument/didOpen", { textDocument: { uri, languageId: "prpl", version: 1, text } });
  }

  didChange(uri, text) {
    const v = (this.versions.get(uri) || 1) + 1; this.versions.set(uri, v);
    this.notify("textDocument/didChange", { textDocument: { uri, version: v }, contentChanges: [{ text }] });
  }

  setLevel(level) {
    this.level = level;
    this.notify("workspace/didChangeConfiguration", { settings: { level } });
  }
}

// LSP shapes to Monaco shapes
const Lsp = {
  pos: (p) => ({ line: p.lineNumber - 1, character: p.column - 1 }),
  range: (monaco, r) => new monaco.Range(r.start.line + 1, r.start.character + 1, r.end.line + 1, r.end.character + 1),
  kind(monaco, k) {
    const K = monaco.languages.CompletionItemKind;
    return ({ 3: K.Function, 5: K.Class, 6: K.Variable, 7: K.Class, 9: K.Module, 10: K.Enum, 12: K.Function,
      13: K.Variable, 14: K.Keyword, 15: K.Snippet, 20: K.EnumMember })[k] || K.Text;
  },
  symbolKind(monaco, k) {
    const S = monaco.languages.SymbolKind;
    return ({ 5: S.Class, 10: S.Enum, 12: S.Function, 13: S.Variable })[k] || S.Variable;
  },
};
window.LspClient = LspClient;
window.Lsp = Lsp;
