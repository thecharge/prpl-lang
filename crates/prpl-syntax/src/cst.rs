//! Lossless `rowan` concrete syntax tree (CST) definitions for PRPL.

use crate::token::{SyntaxKind, Token};
use rowan::GreenNodeBuilder;

/// `rowan` language tag for PRPL.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum PrplLanguage {}

impl rowan::Language for PrplLanguage {
    type Kind = SyntaxKind;

    fn kind_from_raw(raw: rowan::SyntaxKind) -> Self::Kind {
        // SAFETY-FREE conversion via explicit exhaustive match / table lookup.
        raw_to_kind(raw.0)
    }

    fn kind_to_raw(kind: Self::Kind) -> rowan::SyntaxKind {
        rowan::SyntaxKind(kind as u16)
    }
}

/// Typed `rowan` CST node for PRPL.
pub type SyntaxNode = rowan::SyntaxNode<PrplLanguage>;

/// Build a lossless root CST directly from the full token stream (including all trivia).
pub fn build_lossless_cst(tokens: &[Token]) -> SyntaxNode {
    let mut builder = GreenNodeBuilder::new();
    builder.start_node(rowan::SyntaxKind(SyntaxKind::Root as u16));
    for tok in tokens {
        if tok.kind == SyntaxKind::Eof {
            break;
        }
        builder.token(rowan::SyntaxKind(tok.kind as u16), &tok.text);
    }
    builder.finish_node();
    SyntaxNode::new_root(builder.finish())
}

const ALL_KINDS: &[SyntaxKind] = &[
    SyntaxKind::Whitespace,
    SyntaxKind::Newline,
    SyntaxKind::Comment,
    SyntaxKind::DocComment,
    SyntaxKind::Ident,
    SyntaxKind::IntLit,
    SyntaxKind::FloatLit,
    SyntaxKind::DecLit,
    SyntaxKind::StringLit,
    SyntaxKind::RawStringLit,
    SyntaxKind::KwAs,
    SyntaxKind::KwCap,
    SyntaxKind::KwDefer,
    SyntaxKind::KwElse,
    SyntaxKind::KwEnum,
    SyntaxKind::KwExit,
    SyntaxKind::KwExport,
    SyntaxKind::KwExtern,
    SyntaxKind::KwFalse,
    SyntaxKind::KwFn,
    SyntaxKind::KwFor,
    SyntaxKind::KwIf,
    SyntaxKind::KwIn,
    SyntaxKind::KwIs,
    SyntaxKind::KwLet,
    SyntaxKind::KwMut,
    SyntaxKind::KwNull,
    SyntaxKind::KwOr,
    SyntaxKind::KwProve,
    SyntaxKind::KwReturn,
    SyntaxKind::KwSkip,
    SyntaxKind::KwStop,
    SyntaxKind::KwTest,
    SyntaxKind::KwTrue,
    SyntaxKind::KwType,
    SyntaxKind::KwUse,
    SyntaxKind::KwYield,
    SyntaxKind::LParen,
    SyntaxKind::RParen,
    SyntaxKind::LBracket,
    SyntaxKind::RBracket,
    SyntaxKind::LBrace,
    SyntaxKind::RBrace,
    SyntaxKind::Comma,
    SyntaxKind::Colon,
    SyntaxKind::Dot,
    SyntaxKind::DotDot,
    SyntaxKind::DotDotEq,
    SyntaxKind::DotDotDot,
    SyntaxKind::Question,
    SyntaxKind::At,
    SyntaxKind::Semicolon,
    SyntaxKind::Eq,
    SyntaxKind::EqEq,
    SyntaxKind::BangEq,
    SyntaxKind::Lt,
    SyntaxKind::LtEq,
    SyntaxKind::Gt,
    SyntaxKind::GtEq,
    SyntaxKind::Plus,
    SyntaxKind::PlusEq,
    SyntaxKind::Minus,
    SyntaxKind::MinusEq,
    SyntaxKind::Star,
    SyntaxKind::StarEq,
    SyntaxKind::Slash,
    SyntaxKind::SlashEq,
    SyntaxKind::Percent,
    SyntaxKind::Caret,
    SyntaxKind::Bang,
    SyntaxKind::Amp,
    SyntaxKind::AmpAmp,
    SyntaxKind::Pipe,
    SyntaxKind::PipePipe,
    SyntaxKind::PipeGt,
    SyntaxKind::FatArrow,
    SyntaxKind::Error,
    SyntaxKind::Eof,
    SyntaxKind::Root,
    SyntaxKind::ItemNode,
];

fn raw_to_kind(raw: u16) -> SyntaxKind {
    ALL_KINDS
        .get(usize::from(raw))
        .copied()
        .unwrap_or(SyntaxKind::Error)
}
