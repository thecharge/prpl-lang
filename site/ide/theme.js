// Monaco theme definition, editor options, and Mermaid initialization for the PRPL IDE.

export const EDITOR_OPTIONS = {
  theme: "sndv-dark",
  automaticLayout: true,
  fixedOverflowWidgets: true,
  minimap: { enabled: false },
  fontFamily:
    '"JetBrains Mono", "JetBrains Mono Variable", ui-monospace, "SFMono-Regular", Menlo, monospace',
  fontSize: 13.5,
  tabSize: 4,
  insertSpaces: true,
  scrollBeyondLastLine: false,
  quickSuggestions: { other: true, comments: false, strings: false },
  quickSuggestionsDelay: 40,
  suggestOnTriggerCharacters: true,
  wordBasedSuggestions: "off",
  acceptSuggestionOnEnter: "on",
};

export function defineSndvTheme(monaco) {
  monaco.editor.defineTheme("sndv-dark", {
    base: "vs-dark",
    inherit: true,
    rules: [
      { token: "keyword", foreground: "f8bb5c", fontStyle: "bold" },
      { token: "keyword.contextual", foreground: "f8bb5c" },
      { token: "string", foreground: "8caeaf" },
      { token: "string.escape", foreground: "97c4cf" },
      { token: "string.interp", foreground: "cf8e72" },
      { token: "type", foreground: "97c4cf" },
      { token: "type.identifier", foreground: "97c4cf" },
      { token: "type.unit", foreground: "97c4cf", fontStyle: "italic" },
      { token: "predefined", foreground: "97c4cf" },
      { token: "annotation", foreground: "a79bc8" },
      { token: "comment", foreground: "b9babb", fontStyle: "italic" },
      { token: "comment.doc", foreground: "8caeaf" },
      { token: "number", foreground: "cf8e72" },
      { token: "number.hex", foreground: "cf8e72" },
      { token: "operator", foreground: "d3d6d5" },
      { token: "delimiter", foreground: "b9babb" },
      { token: "identifier", foreground: "f3f5f6" },
    ],
    colors: {
      "editor.background": "#242424",
      "editor.foreground": "#f3f5f6",
      "editor.selectionBackground": "#3d3d3d",
      "editor.inactiveSelectionBackground": "#333333",
      "editor.lineHighlightBackground": "#303337",
      "editor.lineHighlightBorder": "#303337",
      "editorLineNumber.foreground": "#666666",
      "editorLineNumber.activeForeground": "#d3d6d5",
      "editorCursor.foreground": "#f8bb5c",
      "editorGutter.background": "#242424",
      "editorIndentGuide.background": "#333333",
      "editorIndentGuide.activeBackground": "#666666",
      "editorWidget.background": "#303337",
      "editorWidget.border": "#666666",
      "editorSuggestWidget.background": "#303337",
      "editorSuggestWidget.border": "#666666",
      "editorSuggestWidget.foreground": "#f3f5f6",
      "editorSuggestWidget.selectedBackground": "#3d3d3d",
      "editorSuggestWidget.highlightForeground": "#f8bb5c",
      "editorHoverWidget.background": "#303337",
      "editorHoverWidget.border": "#666666",
      "scrollbarSlider.background": "#66666655",
      "scrollbarSlider.hoverBackground": "#66666688",
      "scrollbarSlider.activeBackground": "#f8bb5c88",
    },
  });
}

export function initMermaid() {
  if (!window.mermaid) return;
  window.mermaid.initialize({
    startOnLoad: false,
    theme: "base",
    securityLevel: "strict",
    themeVariables: {
      background: "#242424",
      primaryColor: "#333333",
      primaryTextColor: "#f3f5f6",
      primaryBorderColor: "#666666",
      lineColor: "#97c4cf",
      secondaryColor: "#303337",
      tertiaryColor: "#2b2b2b",
      fontFamily: "Inter, system-ui, sans-serif",
    },
  });
}
