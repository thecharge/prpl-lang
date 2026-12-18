export function loadMonaco() {
  return new Promise((resolve, reject) => {
    window.require.config({ paths: { vs: "./vendor/vs" } });
    window.require(["vs/editor/editor.main"], () => resolve(window.monaco), reject);
  });
}

function lspKindToMonaco(monaco, k) {
  const K = monaco.languages.CompletionItemKind;
  return (
    {
      2: K.Method,
      3: K.Function,
      5: K.Field,
      6: K.Variable,
      7: K.Class,
      9: K.Module,
      10: K.Property,
      12: K.Value,
      13: K.Enum,
      14: K.Keyword,
      15: K.Snippet,
      20: K.EnumMember,
      22: K.Struct,
    }[k] ?? K.Text
  );
}

function lspSymbolKind(monaco, k) {
  const S = monaco.languages.SymbolKind;
  return { 5: S.Class, 10: S.Enum, 12: S.Function, 13: S.Variable, 23: S.Struct }[k] ?? S.Variable;
}

export function lspRangeToMonaco(monaco, r) {
  return new monaco.Range(
    r.start.line + 1,
    r.start.character + 1,
    r.end.line + 1,
    r.end.character + 1,
  );
}

export function registerMonacoLspProviders(monaco, state, openFile, fileUri) {
  function flushChanges() {
    for (const flush of [...state.pendingChanges.values()]) flush();
  }
  monaco.editor.registerEditorOpener({
    openCodeEditor(editor, resource, target) {
      if (editor !== state.editor) return false;
      const name = Object.keys(state.files).find(file => fileUri(file) === resource.toString());
      if (!name) return false;
      openFile(name);
      if (target?.startLineNumber) editor.setSelection(target);
      else if (target) editor.setPosition(target);
      editor.revealPositionInCenter(editor.getPosition());
      editor.focus();
      return true;
    },
  });
  monaco.languages.registerCompletionItemProvider("prpl", {
    triggerCharacters: [".", "@", '"'],
    provideCompletionItems(model, position) {
      if (!state.lsp) return { suggestions: [] };
      flushChanges();
      const word = model.getWordUntilPosition(position);
      const range = {
        startLineNumber: position.lineNumber,
        endLineNumber: position.lineNumber,
        startColumn: word.startColumn,
        endColumn: word.endColumn,
      };
      const items =
        state.lsp.request("textDocument/completion", {
          textDocument: { uri: model.uri.toString() },
          position: { line: position.lineNumber - 1, character: position.column - 1 },
        }) || [];
      return {
        suggestions: items.map((it) => ({
          label: it.label,
          kind: lspKindToMonaco(monaco, it.kind),
          detail: it.detail || "",
          documentation: it.documentation || "",
          insertText: it.insertText || it.label,
          range,
        })),
      };
    },
  });

  monaco.languages.registerHoverProvider("prpl", {
    provideHover(model, position) {
      if (!state.lsp) return null;
      flushChanges();
      const res = state.lsp.request("textDocument/hover", {
        textDocument: { uri: model.uri.toString() },
        position: { line: position.lineNumber - 1, character: position.column - 1 },
      });
      if (!res || !res.contents) return null;
      const val = typeof res.contents === "string" ? res.contents : res.contents.value || "";
      return { contents: [{ value: val }], range: res.range && lspRangeToMonaco(monaco, res.range) };
    },
  });

  monaco.languages.registerDefinitionProvider("prpl", {
    provideDefinition(model, position) {
      if (!state.lsp) return null;
      flushChanges();
      const res = state.lsp.request("textDocument/definition", {
        textDocument: { uri: model.uri.toString() },
        position: { line: position.lineNumber - 1, character: position.column - 1 },
      });
      if (!res || !res.uri || !res.range) return null;
      return {
        uri: monaco.Uri.parse(res.uri),
        range: lspRangeToMonaco(monaco, res.range),
      };
    },
  });

  monaco.languages.registerDocumentSymbolProvider("prpl", {
    provideDocumentSymbols(model) {
      if (!state.lsp) return [];
      const syms =
        state.lsp.request("textDocument/documentSymbol", {
          textDocument: { uri: model.uri.toString() },
        }) || [];
      return syms.map((s) => {
        const range = lspRangeToMonaco(monaco, s.location ? s.location.range : s.range);
        return {
          name: s.name,
          kind: lspSymbolKind(monaco, s.kind),
          range,
          selectionRange: range,
        };
      });
    },
  });

  monaco.languages.registerCodeActionProvider("prpl", {
    provideCodeActions(model, range, context) {
      if (!state.lsp) return { actions: [], dispose() {} };
      const lspRange = range
        ? {
            start: { line: range.startLineNumber - 1, character: range.startColumn - 1 },
            end: { line: range.endLineNumber - 1, character: range.endColumn - 1 },
          }
        : { start: { line: 0, character: 0 }, end: { line: 0, character: 0 } };
      const ctxDiags = (context && Array.isArray(context.markers) ? context.markers : []).map(
        (m) => ({
          range: {
            start: { line: m.startLineNumber - 1, character: m.startColumn - 1 },
            end: { line: m.endLineNumber - 1, character: m.endColumn - 1 },
          },
          code: m.code,
          message: m.message,
        }),
      );
      const actions =
        state.lsp.request("textDocument/codeAction", {
          textDocument: { uri: model.uri.toString() },
          range: lspRange,
          context: { diagnostics: ctxDiags },
        }) || [];
      return {
        actions: actions.map((a) => {
          const edits = [];
          const changes = a.edit && a.edit.changes ? a.edit.changes : {};
          for (const [uri, list] of Object.entries(changes)) {
            for (const ed of list) {
              edits.push({
                resource: monaco.Uri.parse(uri),
                textEdit: { range: lspRangeToMonaco(monaco, ed.range), text: ed.newText },
              });
            }
          }
          return { title: a.title, kind: "quickfix", edit: { edits } };
        }),
        dispose() {},
      };
    },
  });

  monaco.languages.registerDocumentFormattingEditProvider("prpl", {
    provideDocumentFormattingEdits(model) {
      if (!state.lsp) return [];
      flushChanges();
      const edits =
        state.lsp.request("textDocument/formatting", {
          textDocument: { uri: model.uri.toString() },
          options: { tabSize: 4, insertSpaces: true },
        }) || [];
      return edits.map((e) => ({
        range: lspRangeToMonaco(monaco, e.range),
        text: e.newText,
      }));
    },
  });

  monaco.languages.registerRenameProvider("prpl", {
    provideRenameEdits(model, position, newName) {
      if (!state.lsp) return { edits: [] };
      flushChanges();
      const wsEdit = state.lsp.request("textDocument/rename", {
        textDocument: { uri: model.uri.toString() },
        position: { line: position.lineNumber - 1, character: position.column - 1 },
        newName,
      });
      const edits = [];
      const changes = wsEdit && wsEdit.changes ? wsEdit.changes : {};
      for (const [uri, list] of Object.entries(changes)) {
        for (const ed of list) {
          edits.push({
            resource: monaco.Uri.parse(uri),
            textEdit: { range: lspRangeToMonaco(monaco, ed.range), text: ed.newText },
          });
        }
      }
      return { edits };
    },
  });
}
