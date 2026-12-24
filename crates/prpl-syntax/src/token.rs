//! Lexical token kinds, reserved keywords (`S-LEX-3`), and lossless CST node kinds.

use serde::{Deserialize, Serialize};

pub use prpl_diag::Span;

macro_rules! keywords {
    ($($word:literal => $kind:ident),+ $(,)?) => {
        /// Reserved spellings in lexical order for keyword lookup.
        pub const RESERVED_KEYWORDS: &[&str] = &[$($word),+];
        const KEYWORD_KINDS: &[SyntaxKind] = &[$(SyntaxKind::$kind),+];
    };
}

keywords! {
    "as" => KwAs,
    "cap" => KwCap,
    "defer" => KwDefer,
    "else" => KwElse,
    "enum" => KwEnum,
    "exit" => KwExit,
    "export" => KwExport,
    "extern" => KwExtern,
    "false" => KwFalse,
    "fn" => KwFn,
    "for" => KwFor,
    "if" => KwIf,
    "in" => KwIn,
    "is" => KwIs,
    "let" => KwLet,
    "mut" => KwMut,
    "null" => KwNull,
    "or" => KwOr,
    "prove" => KwProve,
    "return" => KwReturn,
    "skip" => KwSkip,
    "stop" => KwStop,
    "test" => KwTest,
    "true" => KwTrue,
    "type" => KwType,
    "use" => KwUse,
    "yield" => KwYield,
}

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
    /// Exact base-10 decimal literal (`19.99d`, `10d`).
    DecLit,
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
    /// Integer complement.
    Tilde,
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
        RESERVED_KEYWORDS
            .binary_search(&word)
            .ok()
            .map(|index| KEYWORD_KINDS[index])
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
