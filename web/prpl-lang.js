// PRPL language definition for Monaco Editor: Monarch syntax highlighting,
// brackets, comments, indentation rules, and `prpl-dark` theme (from prpl.gbnf / SPEC.md).
window.PRPL_LANG = {
  keywords: [
    "as", "cap", "defer", "else", "enum", "exit", "export", "extern", "false",
    "fn", "for", "if", "in", "is", "let", "mut", "null", "or", "prove",
    "return", "skip", "stop", "test", "true", "type", "use", "yield",
  ],
  contextual: ["auto", "check"],
  types: [
    "int", "float", "decimal", "text", "bool", "bytes", "void",
    "i8", "i16", "i32", "i64", "i128", "i256", "isize",
    "u8", "u16", "u32", "u64", "u128", "u256", "usize",
    "f16", "bf16", "f32", "f64", "f128",
    "Data", "Board", "Ring", "Map", "Set", "Buf", "Pool",
  ],
  builtins: [
    "print", "len", "byte_len", "sum", "mean", "abs", "dot_i8", "norm2_i8", "sqrt", "round", "floor",
    "div", "upper", "lower", "map", "filter", "take", "collect", "first", "sort", "decimal",
    "range", "is_ok", "assert", "assume", "any", "env", "now", "now_ms", "sleep",
    "read", "read_line", "write", "write_csv", "write_psv", "write_tsv", "write_json", "write_jsonl",
    "open", "create", "close",
    "write_to", "matmul", "alloc_bytes", "sizeof", "offsetof", "min", "max",
  ],
};

window.registerPrpl = function registerPrpl(monaco) {
  const L = window.PRPL_LANG;
  monaco.languages.register({ id: "prpl", extensions: [".prpl"] });
  monaco.languages.setLanguageConfiguration("prpl", {
    comments: { lineComment: "//" },
    brackets: [["{", "}"], ["[", "]"], ["(", ")"]],
    autoClosingPairs: [
      { open: "{", close: "}" },
      { open: "[", close: "]" },
      { open: "(", close: ")" },
      { open: "`", close: "`", notIn: ["string"] },
    ],
    surroundingPairs: [
      { open: "{", close: "}" },
      { open: "[", close: "]" },
      { open: "(", close: ")" },
      { open: "`", close: "`" },
    ],
    indentationRules: {
      increaseIndentPattern: /\{\s*$/,
      decreaseIndentPattern: /^\s*\}/,
    },
  });

  monaco.languages.setMonarchTokensProvider("prpl", {
    keywords: L.keywords,
    contextual: L.contextual,
    types: L.types,
    builtins: L.builtins,
    tokenizer: {
      root: [
        [/\/\/\/.*$/, "comment.doc"],
        [/\/\/.*$/, "comment"],
        [/@[a-zA-Z_]\w*/, "annotation"],
        [/`/, "string", "@string"],
        [/(\d[\d_]*(?:\.\d[\d_]*)?(?:[eE][+-]?\d+)?)(<[A-Za-z][^>\s]*>)/, ["number", "type.unit"]],
        [/\d[\d_]*(?:\.\d[\d_]*)?d\b/, "number"],
        [/0x[0-9a-fA-F_]+|0b[01_]+/, "number.hex"],
        [/\d[\d_]*(?:\.\d[\d_]*)?(?:[eE][+-]?\d+)?/, "number"],
        [/[A-Z]\w*/, "type.identifier"],
        [/xor(?=\s+[-~(\w])/, "operator"],
        [
          /[a-z_]\w*/,
          {
            cases: {
              "@keywords": "keyword",
              "@types": "type",
              "@builtins": "predefined",
              "@contextual": "keyword.contextual",
              "@default": "identifier",
            },
          },
        ],
        [/\|>|=>|\.\.\.|\.\.=|\.\.|[=!<>]=|&&|\|\||>>>|>>|<<|[+\-*/%^=<>!?~&|]/, "operator"],
        [/[{}()[\]]/, "@brackets"],
        [/[,.:]/, "delimiter"],
      ],
      string: [
        [/\\./, "string.escape"],
        [/\{/, { token: "string.interp", next: "@interp" }],
        [/`/, "string", "@pop"],
        [/[^\\`{]+/, "string"],
      ],
      interp: [
        [/\}/, { token: "string.interp", next: "@pop" }],
        { include: "root" },
      ],
    },
  });

  monaco.editor.defineTheme("prpl-dark", {
    base: "vs-dark",
    inherit: true,
    rules: [
      { token: "keyword", foreground: "c792ea", fontStyle: "bold" },
      { token: "keyword.contextual", foreground: "c792ea" },
      { token: "type", foreground: "82aaff" },
      { token: "type.identifier", foreground: "ffcb6b" },
      { token: "type.unit", foreground: "89ddff", fontStyle: "italic" },
      { token: "predefined", foreground: "82aaff" },
      { token: "annotation", foreground: "f78c6c" },
      { token: "comment", foreground: "697098", fontStyle: "italic" },
      { token: "comment.doc", foreground: "9ece6a" },
      { token: "string", foreground: "c3e88d" },
      { token: "string.interp", foreground: "f07178" },
      { token: "string.escape", foreground: "89ddff" },
      { token: "number", foreground: "f78c6c" },
      { token: "number.hex", foreground: "f78c6c" },
      { token: "operator", foreground: "89ddff" },
    ],
    colors: {
      "editor.background": "#1b1626",
      "editor.lineHighlightBackground": "#251e35",
      "editorLineNumber.foreground": "#5a5275",
      "editorCursor.foreground": "#c792ea",
    },
  });
};
