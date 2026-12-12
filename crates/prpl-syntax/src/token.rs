//! Lexical token kinds, reserved keywords (`S-LEX-3`), and lossless CST node kinds.

use serde::{Deserialize, Serialize};

/// Byte range in UTF-8 source text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Span {
    /// Inclusive start byte offset.
    pub start: usize,
    /// Exclusive end byte offset.
    pub end: usize,
}

/// All 27 reserved PRPL keywords (`S-LEX-3`).
pub const RESERVED_KEYWORDS: &[&str] = &[
    "as", "cap", "defer", "else", "enum", "exit", "export", "extern", "false", "fn", "for", "if",
    "in", "is", "let", "mut", "null", "or", "prove", "return", "skip", "stop", "test", "true",
    "type", "use", "yield",
];

/// Token and CST syntax kinds for PRPL.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[repr(u16)]
pub enum SyntaxKind {
    // Trivia
    /// Horizontal whitespace (spaces/tabs).
    Whitespace = 0,
    /// Line break (`\n` or `\r\n`).
    Newline,
    /// Regular `//` line comment.
    Comment,
    /// Documentation `///` comment.
    DocComment,

    // Identifiers and literals
    /// Identifier matching `[a-zA-Z_][a-zA-Z0-9_]*`.
    Ident,
    /// Integer literal (`42`, `1_000`, `0xFF`, `0b1010`).
    IntLit,
    /// Floating-point literal (`3.14`, `6.02e23`).
    FloatLit,
    /// Double-quoted or triple-quoted interpolated text literal (raw token text).
    StringLit,
    /// Backtick pure raw text literal (zero escapes, zero interpolation).
    RawStringLit,

    // Reserved keywords (27)
    /// `as`
    KwAs,
    /// `cap`
    KwCap,
    /// `defer`
    KwDefer,
    /// `else`
    KwElse,
    /// `enum`
    KwEnum,
    /// `exit`
    KwExit,
    /// `export`
    KwExport,
    /// `extern`
    KwExtern,
    /// `false`
    KwFalse,
    /// `fn`
    KwFn,
    /// `for`
    KwFor,
    /// `if`
    KwIf,
    /// `in`
    KwIn,
    /// `is`
    KwIs,
    /// `let`
    KwLet,
    /// `mut`
    KwMut,
    /// `null`
    KwNull,
    /// `or`
    KwOr,
    /// `prove`
    KwProve,
    /// `return`
    KwReturn,
    /// `skip`
    KwSkip,
    /// `stop`
    KwStop,
    /// `test`
    KwTest,
    /// `true`
    KwTrue,
    /// `type`
    KwType,
    /// `use`
    KwUse,
    /// `yield`
    KwYield,

    // Punctuation and operators
    /// `(`
    LParen,
    /// `)`
    RParen,
    /// `[`
    LBracket,
    /// `]`
    RBracket,
    /// `{`
    LBrace,
    /// `}`
    RBrace,
    /// `,`
    Comma,
    /// `:`
    Colon,
    /// `.`
    Dot,
    /// `..`
    DotDot,
    /// `..=`
    DotDotEq,
    /// `...`
    DotDotDot,
    /// `?`
    Question,
    /// `@`
    At,
    /// `;` (rejected with E001 per S-SYN-4)
    Semicolon,
    /// `=`
    Eq,
    /// `==`
    EqEq,
    /// `!=`
    BangEq,
    /// `<`
    Lt,
    /// `<=`
    LtEq,
    /// `>`
    Gt,
    /// `>=`
    GtEq,
    /// `+`
    Plus,
    /// `+=`
    PlusEq,
    /// `-`
    Minus,
    /// `-=`
    MinusEq,
    /// `*`
    Star,
    /// `*=`
    StarEq,
    /// `/`
    Slash,
    /// `/=`
    SlashEq,
    /// `%`
    Percent,
    /// `^`
    Caret,
    /// `!`
    Bang,
    /// `&`
    Amp,
    /// `&&`
    AmpAmp,
    /// `|`
    Pipe,
    /// `||`
    PipePipe,
    /// `|>`
    PipeGt,
    /// `=>`
    FatArrow,

    // Special tokens
    /// Unrecognized lexical error token.
    Error,
    /// End of file sentinel.
    Eof,

    // Composite CST nodes
    /// Root file node.
    Root,
    /// Generic statement/item wrapper node for lossless CST fidelity.
    ItemNode,
}

impl SyntaxKind {
    /// Map a word to its reserved keyword kind, if any.
    pub fn keyword_from_str(word: &str) -> Option<Self> {
        match word {
            "as" => Some(Self::KwAs),
            "cap" => Some(Self::KwCap),
            "defer" => Some(Self::KwDefer),
            "else" => Some(Self::KwElse),
            "enum" => Some(Self::KwEnum),
            "exit" => Some(Self::KwExit),
            "export" => Some(Self::KwExport),
            "extern" => Some(Self::KwExtern),
            "false" => Some(Self::KwFalse),
            "fn" => Some(Self::KwFn),
            "for" => Some(Self::KwFor),
            "if" => Some(Self::KwIf),
            "in" => Some(Self::KwIn),
            "is" => Some(Self::KwIs),
            "let" => Some(Self::KwLet),
            "mut" => Some(Self::KwMut),
            "null" => Some(Self::KwNull),
            "or" => Some(Self::KwOr),
            "prove" => Some(Self::KwProve),
            "return" => Some(Self::KwReturn),
            "skip" => Some(Self::KwSkip),
            "stop" => Some(Self::KwStop),
            "test" => Some(Self::KwTest),
            "true" => Some(Self::KwTrue),
            "type" => Some(Self::KwType),
            "use" => Some(Self::KwUse),
            "yield" => Some(Self::KwYield),
            _ => None,
        }
    }

    /// True when this kind is a reserved PRPL keyword (`S-LEX-3`).
    pub const fn is_keyword(self) -> bool {
        (self as u16) >= (Self::KwAs as u16) && (self as u16) <= (Self::KwYield as u16)
    }

    /// True when this kind is non-semantic trivia (whitespace or comment).
    pub const fn is_trivia(self) -> bool {
        matches!(self, Self::Whitespace | Self::Comment | Self::DocComment)
    }
}

/// A single lexed token with exact source span and 1-based line/column.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Token {
    /// Token classification.
    pub kind: SyntaxKind,
    /// Exact slice of source text for lossless CST reconstruction.
    pub text: String,
    /// Byte span in source.
    pub span: Span,
    /// 1-based starting line number.
    pub line: usize,
    /// 1-based starting column number.
    pub col: usize,
}
