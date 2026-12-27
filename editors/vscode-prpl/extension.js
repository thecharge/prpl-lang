// Zero-dependency VS Code Language Server client for `prpl lsp` (PRPL by Radoslav Sandov, https://sndv.xyz).
"use strict";

const { spawn } = require("child_process");
const { resolveCompiler } = require("./compiler-path");
const vscode = require("vscode");
const messages = require("./messages");

class PrplLspConnection {
  constructor(serverPath, level, output, onNotification) {
    this.serverPath = serverPath;
    this.level = level;
    this.output = output;
    this.onNotification = onNotification;
    this.proc = null;
    this.buf = Buffer.alloc(0);
    this.nextId = 1;
    this.pending = new Map();
  }

  start() {
    this.proc = spawn(this.serverPath, ["lsp"], { stdio: ["pipe", "pipe", "pipe"] });
    this.proc.stdout.on("data", (chunk) => this._onData(chunk));
    this.proc.stderr.on("data", (chunk) => this.output.append(chunk.toString("utf8")));
    this.proc.stdin.on("error", (err) => this._fail(err));
    this.proc.stdout.on("error", (err) => this._fail(err));
    this.proc.on("error", (err) => {
      this._fail(err);
      this.output.appendLine(`[prpl-lsp] failed to start '${this.serverPath} lsp': ${err.message}`);
      vscode.window.showErrorMessage(
        messages.startFailed(this.serverPath)
      );
    });
    this.proc.on("exit", (code) => {
      this.output.appendLine(`[prpl-lsp] exited with code ${code}`);
      this._fail(new Error(messages.serverExited));
    });
    return this.request("initialize", {
      processId: process.pid,
      rootUri: vscode.workspace.workspaceFolders?.[0]?.uri.toString() || null,
      capabilities: {},
      initializationOptions: { level: this.level },
    }).then(() => {
      this.notify("initialized", {});
    });
  }

  _fail(error) {
    this.failed = error;
    for (const pending of this.pending.values()) pending.reject(error);
    this.pending.clear();
  }

  _send(msg) {
    if (this.failed || !this.proc || this.proc.killed || !this.proc.stdin.writable) {
      this._fail(this.failed || new Error(messages.serverExited));
      return;
    }
    const body = Buffer.from(JSON.stringify(msg), "utf8");
    const header = Buffer.from(`Content-Length: ${body.length}\r\n\r\n`, "ascii");
    this.proc.stdin.write(Buffer.concat([header, body]));
  }

  request(method, params) {
    const id = this.nextId++;
    return new Promise((resolve, reject) => {
      this.pending.set(id, { resolve, reject });
      this._send({ jsonrpc: "2.0", id, method, params });
    });
  }

  notify(method, params) {
    this._send({ jsonrpc: "2.0", method, params });
  }

  _onData(chunk) {
    this.buf = Buffer.concat([this.buf, chunk]);
    while (true) {
      const sep = this.buf.indexOf("\r\n\r\n");
      if (sep === -1) return;
      const headerStr = this.buf.slice(0, sep).toString("ascii");
      const m = /Content-Length:\s*(\d+)/i.exec(headerStr);
      if (!m) {
        this.buf = this.buf.slice(sep + 4);
        continue;
      }
      const len = Number(m[1]);
      const start = sep + 4;
      if (this.buf.length < start + len) return;
      const payload = this.buf.slice(start, start + len).toString("utf8");
      this.buf = this.buf.slice(start + len);
      try {
        const msg = JSON.parse(payload);
        if (msg.id !== undefined && this.pending.has(msg.id)) {
          const p = this.pending.get(msg.id);
          this.pending.delete(msg.id);
          if (msg.error) p.reject(new Error(msg.error.message || messages.serverError));
          else p.resolve(msg.result);
        } else if (msg.method) {
          this.onNotification(msg.method, msg.params);
        }
      } catch (e) {
        this.output.appendLine(`[prpl-lsp] JSON parse error: ${e.message}`);
      }
    }
  }

  async stop() {
    const proc = this.proc;
    if (!proc || proc.exitCode !== null) return;
    const timeout = setTimeout(() => {
      this._fail(new Error(messages.serverExited));
      proc.kill();
    }, 2000);
    proc.once("exit", () => clearTimeout(timeout));
    try {
      await this.request("shutdown", null);
      this.notify("exit", null);
      proc.stdin.end();
    } catch (error) {
      this.output.appendLine(`[prpl-lsp] ${error.message}`);
      proc.kill();
    }
    this.proc = null;
  }
}

// LSP indexes these enumerations from one. The VS Code API indexes them from zero.
function fromLspKind(kind, fallback) {
  return Number.isInteger(kind) && kind > 0 ? kind - 1 : fallback;
}

function toVsRange(r) {
  return new vscode.Range(
    new vscode.Position(r.start.line, r.start.character),
    new vscode.Position(r.end.line, r.end.character)
  );
}

function toLspPos(pos) {
  return { line: pos.line, character: pos.character };
}

function toLspRange(range) {
  return { start: toLspPos(range.start), end: toLspPos(range.end) };
}

function resolveServerPath(cfg) {
  const folders = (vscode.workspace.workspaceFolders || []).map(folder => folder.uri.fsPath);
  return resolveCompiler(cfg.inspect("serverPath"), folders);
}

let conn = null;

async function activate(context) {
  const output = vscode.window.createOutputChannel("PRPL Language Server");
  const diags = vscode.languages.createDiagnosticCollection("prpl");
  context.subscriptions.push(output, diags);

  const cfg = vscode.workspace.getConfiguration("prpl");
  const serverPath = resolveServerPath(cfg);
  const level = cfg.get("level", 2);

  context.subscriptions.push(
    vscode.debug.registerDebugAdapterDescriptorFactory("prpl", {
      createDebugAdapterDescriptor() {
        const latestCfg = vscode.workspace.getConfiguration("prpl");
        const bin = resolveServerPath(latestCfg);
        return new vscode.DebugAdapterExecutable(bin, ["dap"]);
      },
    }),
    vscode.debug.registerDebugConfigurationProvider("prpl", {
      resolveDebugConfiguration(_folder, config) {
        if (!config.type && !config.request && !config.name) {
          const editor = vscode.window.activeTextEditor;
          if (editor && editor.document.languageId === "prpl") {
            config.type = "prpl";
            config.name = "Debug PRPL File";
            config.request = "launch";
            config.program = "${file}";
            config.args = [];
          }
        }
        if (!config.program) {
          return vscode.window
            .showInformationMessage(messages.missingProgram)
            .then(() => undefined);
        }
        return config;
      },
    })
  );

  conn = new PrplLspConnection(serverPath, level, output, (method, params) => {
    if (method === "textDocument/publishDiagnostics" && params?.uri) {
      const uri = vscode.Uri.parse(params.uri);
      const doc = vscode.workspace.textDocuments.find(open => open.uri.toString() === params.uri);
      if (!doc || (params.version !== undefined && params.version !== doc.version)) return;
      const list = (params.diagnostics || []).map((d) => {
        const sev =
          d.severity === 1
            ? vscode.DiagnosticSeverity.Error
            : d.severity === 2
              ? vscode.DiagnosticSeverity.Warning
              : vscode.DiagnosticSeverity.Information;
        const diag = new vscode.Diagnostic(toVsRange(d.range), d.message || "", sev);
        if (d.code !== undefined) diag.code = d.code;
        diag.source = "prpl";
        return diag;
      });
      diags.set(uri, list);
    }
  });

  await conn.start();
  output.appendLine(`[prpl-lsp] connected (${serverPath} lsp, level=${level})`);

  const syncOpen = (doc) => {
    if (doc.languageId !== "prpl") return;
    conn.notify("textDocument/didOpen", {
      textDocument: { uri: doc.uri.toString(), languageId: "prpl", version: doc.version, text: doc.getText() },
    });
  };
  vscode.workspace.textDocuments.forEach(syncOpen);

  context.subscriptions.push(
    vscode.workspace.onDidOpenTextDocument(syncOpen),
    vscode.workspace.onDidSaveTextDocument((doc) => {
      if (doc.languageId === "prpl") {
        conn.notify("textDocument/didSave", {textDocument: {uri: doc.uri.toString()}});
      } else if (doc.uri.scheme === "file") {
        conn.notify("workspace/didChangeWatchedFiles", {changes: [{uri: doc.uri.toString(), type: 2}]});
      }
    }),
    vscode.workspace.onDidChangeTextDocument((ev) => {
      if (ev.document.languageId !== "prpl") return;
      conn.notify("textDocument/didChange", {
        textDocument: { uri: ev.document.uri.toString(), version: ev.document.version },
        contentChanges: [{ text: ev.document.getText() }],
      });
    }),
    vscode.workspace.onDidCloseTextDocument((doc) => {
      if (doc.languageId !== "prpl") return;
      conn.notify("textDocument/didClose", { textDocument: { uri: doc.uri.toString() } });
      diags.delete(doc.uri);
    }),
    vscode.workspace.onDidChangeConfiguration((ev) => {
      if (ev.affectsConfiguration("prpl.level")) {
        const newLvl = vscode.workspace.getConfiguration("prpl").get("level", 2);
        conn.notify("workspace/didChangeConfiguration", { settings: { level: newLvl } });
      }
    }),
    vscode.languages.registerCompletionItemProvider(
      "prpl",
      {
        async provideCompletionItems(doc, pos) {
          const res = await conn.request("textDocument/completion", {
            textDocument: { uri: doc.uri.toString() },
            position: toLspPos(pos),
          });
          const items = Array.isArray(res) ? res : res?.items || [];
          return items.map((it) => {
            const ci = new vscode.CompletionItem(it.label, fromLspKind(it.kind, vscode.CompletionItemKind.Text));
            if (it.detail) ci.detail = it.detail;
            if (it.documentation) {
              ci.documentation = new vscode.MarkdownString(
                typeof it.documentation === "string" ? it.documentation : it.documentation.value || ""
              );
            }
            return ci;
          });
        },
      },
      ".",
      "@",
      ":"
    ),
    vscode.languages.registerHoverProvider("prpl", {
      async provideHover(doc, pos) {
        const res = await conn.request("textDocument/hover", {
          textDocument: { uri: doc.uri.toString() },
          position: toLspPos(pos),
        });
        if (!res || !res.contents) return null;
        const val = typeof res.contents === "string" ? res.contents : res.contents.value || "";
        return new vscode.Hover(new vscode.MarkdownString(val), res.range && toVsRange(res.range));
      },
    }),
    vscode.languages.registerDefinitionProvider("prpl", {
      async provideDefinition(doc, pos) {
        const res = await conn.request("textDocument/definition", {
          textDocument: { uri: doc.uri.toString() },
          position: toLspPos(pos),
        });
        if (!res || !res.uri || !res.range) return null;
        return new vscode.Location(vscode.Uri.parse(res.uri), toVsRange(res.range));
      },
    }),
    vscode.languages.registerDocumentSymbolProvider("prpl", {
      async provideDocumentSymbols(doc) {
        const syms =
          (await conn.request("textDocument/documentSymbol", {
            textDocument: { uri: doc.uri.toString() },
          })) || [];
        return syms.map((s) => {
          const r = toVsRange(s.location ? s.location.range : s.range);
          const selection = s.selectionRange ? toVsRange(s.selectionRange) : r;
          return new vscode.DocumentSymbol(s.name, "", fromLspKind(s.kind, vscode.SymbolKind.Variable), r, selection);
        });
      },
    }),
    vscode.languages.registerCodeActionsProvider("prpl", {
      async provideCodeActions(doc, range, ctx) {
        const actions =
          (await conn.request("textDocument/codeAction", {
            textDocument: { uri: doc.uri.toString() },
            range: toLspRange(range),
            context: {
              diagnostics: ctx.diagnostics.map((d) => ({
                range: toLspRange(d.range),
                code: d.code,
                message: d.message,
              })),
            },
          })) || [];
        return actions.map((a) => {
          const ca = new vscode.CodeAction(a.title, vscode.CodeActionKind.QuickFix);
          const edit = new vscode.WorkspaceEdit();
          const changes = a.edit?.changes || {};
          for (const [u, list] of Object.entries(changes)) {
            for (const ed of list) {
              edit.replace(vscode.Uri.parse(u), toVsRange(ed.range), ed.newText);
            }
          }
          ca.edit = edit;
          return ca;
        });
      },
    }),
    vscode.languages.registerDocumentFormattingEditProvider("prpl", {
      async provideDocumentFormattingEdits(doc, opts) {
        const edits =
          (await conn.request("textDocument/formatting", {
            textDocument: { uri: doc.uri.toString() },
            options: { tabSize: opts.tabSize, insertSpaces: opts.insertSpaces },
          })) || [];
        return edits.map((e) => vscode.TextEdit.replace(toVsRange(e.range), e.newText));
      },
    }),
    vscode.languages.registerRenameProvider("prpl", {
      async provideRenameEdits(doc, pos, newName) {
        const wsEdit = await conn.request("textDocument/rename", {
          textDocument: { uri: doc.uri.toString() },
          position: toLspPos(pos),
          newName,
        });
        if (!wsEdit) return undefined;
        const edit = new vscode.WorkspaceEdit();
        const changes = wsEdit.changes;
        for (const [u, list] of Object.entries(changes)) {
          for (const ed of list) {
            edit.replace(vscode.Uri.parse(u), toVsRange(ed.range), ed.newText);
          }
        }
        return edit;
      },
    })
  );
}

function deactivate() {
  return conn?.stop();
}

module.exports = { activate, deactivate };
