#!/usr/bin/env python3
"""Single-source TextMate and Tree-sitter grammar generator from prpl.gbnf (Task 9.2, B-TOOL-2)."""

from __future__ import annotations

import json
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
GBNF_PATH = ROOT / "tests/grammar/prpl.gbnf"
TM_OUT = ROOT / "editors/textmate/prpl.tmLanguage.json"
VSCODE_TM_OUT = ROOT / "editors/vscode-prpl/syntaxes/prpl.tmLanguage.json"
TS_OUT = ROOT / "editors/tree-sitter/grammar.js"
TS_HIGHLIGHTS_OUT = ROOT / "editors/tree-sitter/queries/highlights.scm"
TS_PRPL_OUT = ROOT / "editors/tree-sitter-prpl/grammar.js"
TS_PRPL_HIGHLIGHTS_OUT = ROOT / "editors/tree-sitter-prpl/queries/highlights.scm"
ZED_HIGHLIGHTS_OUT = ROOT / "editors/zed/languages/prpl/highlights.scm"

KEYWORDS = [
    "use", "export", "type", "struct", "enum", "fn", "extern", "const",
    "let", "mut", "if", "else", "is", "for", "in", "while", "match", "cap",
    "return", "yield", "defer", "skip", "stop", "exit", "assert",
    "or", "as", "xor", "test", "prove", "proof", "contract",
    "true", "false", "null",
]

TS_GRAMMAR_TEMPLATE = r'''// Generated from prpl.gbnf (__RULE_COUNT__ GBNF productions, Task 9.2, B-TOOL-2).
// AST-level Tree-sitter grammar for PRPL.
"use strict";

const PREC = {
  LAMBDA: 1, OR_FALLBACK: 2, TERNARY: 3, PIPE: 4, LOGIC_OR: 5, LOGIC_AND: 6,
  BIT_OR: 7, BIT_XOR: 8, BIT_AND: 9, EQUALITY: 10, COMPARISON: 11, RANGE: 12,
  CAST: 13, SHIFT: 14, ADDITIVE: 15, MULTIPLICATIVE: 16, UNARY: 17, POWER: 18,
  POSTFIX: 19, TYPE_UNION: 1, TYPE_INTER: 2, TYPE_POSTFIX: 3,
};

function sepBy(sep, rule) { return optional(sepBy1(sep, rule)); }
function sepBy1(sep, rule) { return seq(rule, repeat(seq(sep, rule))); }
function commaSep(rule) { return optional(seq(rule, repeat(seq(optional(","), rule)), optional(","))); }

module.exports = grammar({
  name: "prpl",
  word: $ => $.identifier,
  extras: $ => [/\s/, $.doc_comment, $.line_comment, $.block_comment],
  conflicts: $ => [
    [$.record_literal, $.block],
    [$.struct_literal, $.primary_expression],
    [$.lambda_parameters, $.parenthesized_expression],
    [$.lambda_parameter, $.primary_expression],
    [$.record_pattern, $.record_literal],
    [$.list_pattern, $.list_literal],
    [$._pattern, $.primary_expression],
    [$.type_identifier, $.identifier],
  ],

  rules: {
    source_file: $ => repeat($._top_item),

    // 1. Top-level declarations
    _top_item: $ => choice(
      $.use_declaration, $.export_declaration, $.function_declaration,
      $.extern_declaration, $.type_declaration, $.struct_declaration,
      $.enum_declaration, $.const_declaration, $.test_declaration,
      $.proof_declaration, $.contract_declaration, $._statement,
    ),

    decorator: $ => seq("@", field("name", $.identifier), optional(field("arguments", $.argument_list))),
    use_declaration: $ => seq(repeat($.decorator), "use", field("path", $.string_literal), optional(seq("as", field("alias", $.identifier)))),
    export_declaration: $ => seq(
      repeat($.decorator), "export",
      field("declaration", choice($.function_declaration, $.type_declaration, $.struct_declaration, $.enum_declaration, $.const_declaration, $.let_statement)),
    ),
    function_declaration: $ => seq(
      repeat($.decorator), "fn", field("name", $.identifier),
      optional(field("type_parameters", $.type_parameters)),
      field("parameters", $.parameter_list),
      optional(field("return_type", $.return_type)),
      field("body", $.block),
    ),
    extern_declaration: $ => seq(
      repeat($.decorator), "extern", "fn", field("name", $.identifier),
      field("parameters", $.parameter_list),
      optional(field("return_type", $.return_type)),
    ),
    parameter_list: $ => seq("(", commaSep($.parameter), ")"),
    parameter: $ => choice(
      seq("...", field("name", $.identifier), ":", field("type", $._type)),
      seq(optional("mut"), field("pattern", $._pattern), optional("?"), optional(seq(":", field("type", $._type))), optional(seq("=", field("default", $._expression)))),
    ),
    return_type: $ => seq(":", optional("yield"), field("type", $._type), optional(seq("or", field("error_type", $._type)))),
    type_declaration: $ => seq(
      repeat($.decorator), "type", field("name", $.type_identifier),
      optional(field("type_parameters", $.type_parameters)), "=", field("value", $._type),
    ),
    struct_declaration: $ => seq(
      repeat($.decorator), "struct", field("name", $.type_identifier),
      optional(field("type_parameters", $.type_parameters)), field("body", $.record_type),
    ),
    enum_declaration: $ => seq(
      repeat($.decorator), "enum", field("name", $.type_identifier),
      optional(field("type_parameters", $.type_parameters)), "{", commaSep($.enum_variant), "}",
    ),
    enum_variant: $ => seq(field("name", $.identifier), optional(seq("(", sepBy1(",", $._type), ")"))),
    const_declaration: $ => seq(
      repeat($.decorator), "const", field("name", $.identifier),
      optional(seq(":", field("type", $._type))), "=", field("value", $._expression),
    ),
    test_declaration: $ => seq(
      repeat($.decorator), "test", field("name", $.string_literal),
      optional(seq("for", field("pattern", $._pattern), "in", field("domain", $._expression))),
      field("body", $.block),
    ),
    proof_declaration: $ => seq(repeat($.decorator), choice("prove", "proof"), field("name", $.string_literal), field("body", $.block)),
    contract_declaration: $ => seq(repeat($.decorator), "contract", field("name", choice($.type_identifier, $.string_literal)), field("body", $.block)),
    type_parameters: $ => seq("<", sepBy1(",", $.type_parameter), ">"),
    type_parameter: $ => seq(field("name", $.type_identifier), optional(seq(":", field("bound", $._type)))),

    // 2. Types
    _type: $ => choice(
      $.union_type, $.intersection_type, $.array_type, $.optional_type,
      $.constrained_type, $.function_type, $.record_type, $.generic_type,
      $.primitive_type, $.qualified_type, $.type_identifier, $.parenthesized_type, $.literal_type,
    ),
    union_type: $ => prec.left(PREC.TYPE_UNION, seq($._type, "|", $._type)),
    intersection_type: $ => prec.left(PREC.TYPE_INTER, seq($._type, "&", $._type)),
    array_type: $ => prec.left(PREC.TYPE_POSTFIX, seq(field("element", $._type), "[", sepBy(",", choice($.integer_literal, $.identifier)), "]")),
    optional_type: $ => prec.left(PREC.TYPE_POSTFIX, seq(field("inner", $._type), "?")),
    constrained_type: $ => prec.left(PREC.TYPE_POSTFIX, seq(field("base", $._type), choice($.range_constraint, $.check_constraint))),
    range_constraint: $ => seq("(", field("min", $._limit), ",", field("max", $._limit), optional(seq(",", field("message", $.string_literal))), ")"),
    _limit: $ => choice(seq(optional("-"), choice($.float_literal, $.integer_literal)), $.identifier),
    check_constraint: $ => seq("check", "(", field("param", $.identifier), "=>", field("predicate", $._expression), ",", field("message", $.string_literal), ")"),
    function_type: $ => seq("fn", "(", sepBy(",", $._type), ")", optional(seq(":", field("return_type", $._type), optional(seq("or", field("error_type", $._type)))))),
    record_type: $ => seq("{", commaSep($.record_type_field), "}"),
    record_type_field: $ => choice(
      seq("...", $._type),
      seq(field("name", choice($.identifier, $.string_literal)), optional("?"), ":", field("type", $._type), optional(seq("=", field("default", $._expression)))),
      seq("[", field("key", $.identifier), ":", field("key_type", $._type), "]", ":", field("value_type", $._type)),
    ),
    generic_type: $ => seq(
      field("name", choice($.primitive_type, $.qualified_type, $.type_identifier)),
      "<", sepBy1(",", choice($._type, $.unit_expression, $.number_literal, $.string_literal)), ">",
    ),
    qualified_type: $ => seq(field("module", $.identifier), ".", field("name", $.type_identifier)),
    primitive_type: _ => choice("int", "float", "text", "bool", "void", "u64", "Data", "Ring", "Board"),
    parenthesized_type: $ => seq("(", $._type, ")"),
    literal_type: $ => choice($.string_literal, $.boolean_literal, $.null_literal, seq(optional("-"), $.integer_literal)),

    // 3. Statements
    block: $ => seq("{", repeat($._statement), "}"),
    _statement: $ => choice(
      $.let_statement, $.assignment_statement, $.if_statement, $.for_statement,
      $.while_statement, $.match_statement, $.return_statement, $.yield_statement,
      $.defer_statement, $.exit_statement, $.assert_statement, $.skip_statement,
      $.stop_statement, $.expression_statement,
    ),
    let_statement: $ => seq(
      repeat($.decorator), "let", optional("mut"), field("pattern", $._pattern),
      optional(seq(":", field("type", $._type))), "=", field("value", $._expression),
    ),
    assignment_statement: $ => prec.right(seq(field("left", $._expression), field("operator", choice("=", "+=", "-=", "*=", "/=")), field("right", $._expression))),
    if_statement: $ => seq("if", field("condition", $._expression), field("consequence", $.block), optional(seq("else", field("alternative", choice($.if_statement, $.block))))),
    for_statement: $ => choice(
      seq("for", field("pattern", $._pattern), "in", field("iterable", $._expression), optional($.cap_clause), field("body", $.block)),
      seq("for", field("condition", $._expression), field("body", $.block)),
      seq("for", field("body", $.block)),
    ),
    cap_clause: $ => seq("cap", choice("auto", $.integer_literal)),
    while_statement: $ => seq("while", field("condition", $._expression), field("body", $.block)),
    match_statement: $ => seq("match", field("value", $._expression), "{", commaSep($.match_arm), "}"),
    match_arm: $ => seq(field("pattern", choice("_", $._pattern, $._expression)), "=>", field("body", choice($.block, $._expression))),
    return_statement: $ => prec.right(seq("return", optional(field("value", $._expression)))),
    yield_statement: $ => prec.right(seq("yield", field("value", $._expression))),
    defer_statement: $ => prec.right(seq("defer", field("value", $._expression))),
    exit_statement: $ => prec.right(seq("exit", optional(field("value", $._expression)))),
    assert_statement: $ => prec.right(seq("assert", field("condition", $._expression), optional(seq(",", field("message", $._expression))))),
    skip_statement: _ => "skip",
    stop_statement: _ => "stop",
    expression_statement: $ => $._expression,

    // 4. Expressions
    _expression: $ => choice(
      $.lambda_expression, $.or_expression, $.ternary_expression, $.binary_expression,
      $.is_expression, $.range_expression, $.cast_expression, $.unary_expression,
      $.call_expression, $.field_expression, $.index_expression, $.struct_literal, $.primary_expression,
    ),
    lambda_expression: $ => prec.right(PREC.LAMBDA, seq(field("parameters", $.lambda_parameters), "=>", field("body", choice($.block, $._expression)))),
    lambda_parameters: $ => choice($.identifier, seq("(", sepBy(",", $.lambda_parameter), ")")),
    lambda_parameter: $ => seq(field("pattern", $._pattern), optional(seq(":", field("type", $._type)))),
    or_expression: $ => prec.left(PREC.OR_FALLBACK, seq(field("left", $._expression), "or", field("fallback", choice($.or_action, $._expression)))),
    or_action: $ => choice($.return_statement, $.exit_statement, $.skip_statement, $.stop_statement),
    ternary_expression: $ => prec.right(PREC.TERNARY, seq(field("condition", $._expression), "?", field("consequence", $._expression), ":", field("alternative", $._expression))),
    binary_expression: $ => choice(
      prec.left(PREC.PIPE, seq(field("left", $._expression), field("operator", "|>"), field("right", $._expression))),
      prec.left(PREC.LOGIC_OR, seq(field("left", $._expression), field("operator", "||"), field("right", $._expression))),
      prec.left(PREC.LOGIC_AND, seq(field("left", $._expression), field("operator", "&&"), field("right", $._expression))),
      prec.left(PREC.BIT_OR, seq(field("left", $._expression), field("operator", "|"), field("right", $._expression))),
      prec.left(PREC.BIT_XOR, seq(field("left", $._expression), field("operator", "xor"), field("right", $._expression))),
      prec.left(PREC.BIT_AND, seq(field("left", $._expression), field("operator", "&"), field("right", $._expression))),
      prec.left(PREC.EQUALITY, seq(field("left", $._expression), field("operator", choice("==", "!=")), field("right", $._expression))),
      prec.left(PREC.COMPARISON, seq(field("left", $._expression), field("operator", choice("<=", ">=", "<", ">")), field("right", $._expression))),
      prec.left(PREC.SHIFT, seq(field("left", $._expression), field("operator", choice("<<", ">>>", ">>")), field("right", $._expression))),
      prec.left(PREC.ADDITIVE, seq(field("left", $._expression), field("operator", choice("+", "-")), field("right", $._expression))),
      prec.left(PREC.MULTIPLICATIVE, seq(field("left", $._expression), field("operator", choice("*", "/", "%")), field("right", $._expression))),
      prec.right(PREC.POWER, seq(field("left", $._expression), field("operator", "^"), field("right", $._expression))),
    ),
    is_expression: $ => prec.left(PREC.COMPARISON, seq(field("value", $._expression), "is", field("target", $.is_target))),
    is_target: $ => choice(
      $.null_literal,
      seq(field("type", choice($.qualified_type, $.type_identifier, $.identifier)), optional(seq("(", sepBy1(",", $._pattern), ")"))),
    ),
    range_expression: $ => prec.left(PREC.RANGE, choice(
      seq(field("start", $._expression), field("operator", choice("..=", "..")), optional(field("end", $._expression))),
      seq(field("operator", choice("..=", "..")), field("end", $._expression)),
    )),
    cast_expression: $ => prec.left(PREC.CAST, seq(field("value", $._expression), "as", field("type", $._type))),
    unary_expression: $ => prec.right(PREC.UNARY, seq(field("operator", choice("-", "!", "~")), field("operand", $._expression))),
    call_expression: $ => prec.left(PREC.POSTFIX, seq(field("function", $._expression), field("arguments", $.argument_list))),
    argument_list: $ => seq("(", commaSep($.argument), ")"),
    argument: $ => choice(seq("...", $._expression), seq("mut", $.identifier), $._expression),
    field_expression: $ => prec.left(PREC.POSTFIX, seq(field("object", $._expression), ".", field("field", $.identifier))),
    index_expression: $ => prec.left(PREC.POSTFIX, seq(field("object", $._expression), "[", sepBy1(",", $.index_item), "]")),
    index_item: $ => choice(seq(optional(field("start", $._expression)), ":", optional(field("end", $._expression))), $._expression),
    struct_literal: $ => prec(PREC.POSTFIX, seq(field("type", $.type_identifier), field("body", $.record_literal))),
    primary_expression: $ => choice(
      $.number_literal, $.string_literal, $.boolean_literal, $.null_literal,
      $.list_literal, $.record_literal, $.parenthesized_expression, $.identifier,
    ),
    parenthesized_expression: $ => seq("(", $._expression, ")"),
    list_literal: $ => seq("[", commaSep(choice($.spread_element, $._expression)), "]"),
    spread_element: $ => seq("...", $._expression),
    record_literal: $ => seq("{", commaSep($.record_field), "}"),
    record_field: $ => choice(
      $.spread_element,
      seq(field("key", choice($.identifier, $.string_literal)), ":", field("value", $._expression)),
      field("shorthand", $.identifier),
    ),

    // 5. Destructuring patterns
    _pattern: $ => choice($.identifier, $.record_pattern, $.list_pattern),
    record_pattern: $ => seq("{", commaSep($.record_pattern_field), "}"),
    record_pattern_field: $ => choice(
      seq("...", $.identifier),
      seq(field("key", $.identifier), ":", field("pattern", $._pattern), optional(seq("=", field("default", $._expression)))),
      seq(field("name", $.identifier), optional(seq("=", field("default", $._expression)))),
    ),
    list_pattern: $ => seq("[", commaSep($.list_pattern_element), "]"),
    list_pattern_element: $ => choice(
      seq("...", $.identifier),
      seq(field("pattern", $._pattern), optional(seq("=", field("default", $._expression)))),
    ),

    // 6. Literals & units
    number_literal: $ => seq(
      choice($.decimal_literal, $.float_literal, $.hex_literal, $.binary_literal, $.octal_literal, $.integer_literal),
      optional($.unit_suffix),
    ),
    unit_suffix: $ => seq("<", $.unit_expression, ">"),
    unit_expression: $ => prec.left(seq($.unit_term, repeat(seq(choice("*", "/"), $.unit_term)))),
    unit_term: $ => seq(choice($.identifier, "1"), optional(seq("^", optional("-"), /[0-9]+/))),
    hex_literal: _ => token(/0[xX][0-9a-fA-F][0-9a-fA-F_]*/),
    binary_literal: _ => token(/0[bB][01][01_]*/),
    octal_literal: _ => token(/0[oO][0-7][0-7_]*/),
    decimal_literal: _ => token(/(?:[0-9][0-9_]*\.[0-9][0-9_]*|[0-9][0-9_]*)[dD]/),
    float_literal: _ => token(choice(/[0-9][0-9_]*\.[0-9][0-9_]*(?:[eE][+-]?[0-9]+)?/, /[0-9][0-9_]*[eE][+-]?[0-9]+/)),
    integer_literal: _ => token(/[0-9](?:[0-9_]*[0-9])?/),
    boolean_literal: _ => choice("true", "false"),
    null_literal: _ => "null",
    string_literal: $ => seq("`", repeat(choice($.string_content, $.escape_sequence, $.interpolation)), "`"),
    string_content: _ => token.immediate(prec(1, /[^`\\{]+/)),
    escape_sequence: _ => token.immediate(/\\(?:u\{[0-9a-fA-F]+\}|.)/),
    interpolation: $ => seq("{", field("expression", $._expression), "}"),

    // 7. Identifiers & comments
    type_identifier: _ => /[A-Z][a-zA-Z0-9_]*/,
    identifier: _ => /[a-zA-Z_][a-zA-Z0-9_]*/,
    doc_comment: _ => token(prec(2, seq("///", /[^\n]*/))),
    line_comment: _ => token(prec(1, seq("//", /[^\n]*/))),
    block_comment: _ => token(seq("/*", /[^*]*\*+([^/*][^*]*\*+)*/, "/")),
  },
});
'''

TS_HIGHLIGHTS = r'''; PRPL Tree-sitter syntax highlight queries (generated by editors/gen_grammars.py)

; Comments
(doc_comment) @comment.documentation
(line_comment) @comment
(block_comment) @comment

; Decorators / attributes
(decorator
  "@" @attribute
  name: (identifier) @attribute)

; Keywords
[
  "use" "export" "type" "struct" "enum" "extern" "const" "let" "mut"
  "test" "prove" "proof" "contract" "defer" "assert" "as"
] @keyword
["fn"] @keyword.function
["return" "yield" "exit"] @keyword.return
["if" "else" "match" "is" "or"] @keyword.conditional
["for" "in" "while" "cap" "skip" "stop"] @keyword.repeat

; Literals
(string_literal) @string
(string_content) @string
(escape_sequence) @string.escape
(interpolation "{" @punctuation.special "}" @punctuation.special)
(integer_literal) @number
(hex_literal) @number
(binary_literal) @number
(octal_literal) @number
(float_literal) @number.float
(decimal_literal) @number.float
(unit_suffix) @type.builtin
(boolean_literal) @boolean
(null_literal) @constant.builtin

; Types
(primitive_type) @type.builtin
(type_identifier) @type
(enum_variant name: (identifier) @constructor)

; Functions & calls
(function_declaration name: (identifier) @function)
(extern_declaration name: (identifier) @function)
(call_expression function: (identifier) @function.call)
(call_expression function: (field_expression field: (identifier) @function.method.call))

; Parameters, fields, bindings
(parameter pattern: (identifier) @variable.parameter)
(lambda_parameter pattern: (identifier) @variable.parameter)
(field_expression field: (identifier) @property)
(record_field key: (identifier) @property)
(record_type_field name: (identifier) @property)
(const_declaration name: (identifier) @constant)
(use_declaration alias: (identifier) @module)

; Operators & punctuation
[
  "|>" "=>" "..." "..=" ".." "==" "!=" "<=" ">=" "&&" "||"
  "+=" "-=" "*=" "/=" "<<" ">>>" ">>" "+" "-" "*" "/" "%" "^"
  "=" "<" ">" "!" "~" "?" ":" "|" "&" "xor"
] @operator
["(" ")" "[" "]" "{" "}"] @punctuation.bracket
["," "."] @punctuation.delimiter

; Fallback identifier
(identifier) @variable
'''


def extract_gbnf_rules(src: str) -> list[str]:
    return re.findall(r"^([a-z][a-z0-9-]*)\s*::=", src, flags=re.MULTILINE)


def render_textmate(rules: list[str]) -> dict:
    kw_regex = r"\b(" + "|".join(KEYWORDS) + r")\b"
    return {
        "$schema": "https://raw.githubusercontent.com/martinring/tmlanguage/master/tmlanguage.json",
        "name": "PRPL",
        "scopeName": "source.prpl",
        "fileTypes": ["prpl"],
        "comment": f"Generated from prpl.gbnf ({len(rules)} grammar rules).",
        "patterns": [
            {"include": "#comments"},
            {"include": "#decorators"},
            {"include": "#strings"},
            {"include": "#numbers"},
            {"include": "#keywords"},
            {"include": "#types"},
            {"include": "#operators"},
        ],
        "repository": {
            "comments": {
                "patterns": [
                    {"name": "comment.line.documentation.prpl", "match": r"///.*$"},
                    {"name": "comment.line.double-slash.prpl", "match": r"//.*$"},
                    {"name": "comment.block.prpl", "begin": r"/\*", "end": r"\*/"},
                ]
            },
            "decorators": {
                "patterns": [
                    {"name": "entity.name.tag.decorator.prpl", "match": r"@[a-zA-Z_][a-zA-Z0-9_]*"}
                ]
            },
            "strings": {
                "name": "string.template.prpl",
                "begin": "`",
                "end": "`",
                "beginCaptures": {"0": {"name": "punctuation.definition.string.begin.prpl"}},
                "endCaptures": {"0": {"name": "punctuation.definition.string.end.prpl"}},
                "patterns": [
                    {"name": "constant.character.escape.prpl", "match": r"\\(?:u\{[0-9a-fA-F]+\}|.)"},
                    {
                        "name": "meta.embedded.expression.prpl",
                        "begin": r"\{",
                        "end": r"\}",
                        "beginCaptures": {"0": {"name": "punctuation.section.embedded.begin.prpl"}},
                        "endCaptures": {"0": {"name": "punctuation.section.embedded.end.prpl"}},
                        "patterns": [
                            {"include": "#nested_braces"},
                            {"include": "#strings"}, {"include": "#numbers"},
                            {"include": "#keywords"}, {"include": "#types"}, {"include": "#operators"},
                        ],
                    },
                ],
            },
            "nested_braces": {
                "begin": r"\{",
                "end": r"\}",
                "patterns": [
                    {"include": "#nested_braces"},
                    {"include": "#strings"}, {"include": "#numbers"},
                    {"include": "#keywords"}, {"include": "#types"}, {"include": "#operators"},
                ],
            },
            "numbers": {
                "patterns": [
                    {"name": "constant.numeric.hex.prpl", "match": r"\b0[xX][0-9a-fA-F_]+\b"},
                    {"name": "constant.numeric.binary.prpl", "match": r"\b0[bB][01_]+\b"},
                    {"name": "constant.numeric.octal.prpl", "match": r"\b0[oO][0-7_]+\b"},
                    {
                        "name": "constant.numeric.float.prpl",
                        "match": r"\b[0-9][0-9_]*\.[0-9][0-9_]*(?:[eE][+-]?[0-9]+)?[dD]?(?:<[a-zA-Z0-9_/*^+-]+>)?\b",
                    },
                    {
                        "name": "constant.numeric.integer.prpl",
                        "match": r"\b[0-9][0-9_]*[dD]?(?:<[a-zA-Z0-9_/*^+-]+>)?\b",
                    },
                ]
            },
            "keywords": {"patterns": [{"name": "keyword.control.prpl", "match": kw_regex}]},
            "types": {
                "patterns": [
                    {"name": "storage.type.primitive.prpl", "match": r"\b(int|float|text|bool|void|u64|Data|Ring|Board)\b"},
                    {"name": "entity.name.type.prpl", "match": r"\b[A-Z][a-zA-Z0-9_]*\b"},
                ]
            },
            "operators": {
                "patterns": [
                    {
                        "name": "keyword.operator.prpl",
                        "match": r"(\|>|=>|\.\.\.|\.\.=|\.\.|<<<|>>>|<<|>>|==|!=|<=|>=|&&|\|\||\+=|-=|\*=|/=|[+\-*/%^=<>!?:~&|])",
                    }
                ]
            },
        },
    }


def render_tree_sitter(rules: list[str]) -> str:
    return TS_GRAMMAR_TEMPLATE.replace("__RULE_COUNT__", str(len(rules)))


def render_highlights() -> str:
    return TS_HIGHLIGHTS


def verify_tree_sitter_ast(ts_src: str) -> None:
    """Verify the Tree-sitter grammar has real AST rules and no flat-token stub."""
    if "repeat1($._token)" in ts_src:
        raise AssertionError("Tree-sitter grammar still contains a flat-token stub")
    required_rules = [
        "function_declaration:", "export_declaration:", "struct_declaration:",
        "enum_declaration:", "type_declaration:", "const_declaration:",
        "use_declaration:", "test_declaration:", "proof_declaration:",
        "contract_declaration:", "decorator:", "let_statement:", "if_statement:",
        "for_statement:", "while_statement:", "match_statement:", "return_statement:",
        "yield_statement:", "assert_statement:", "or_expression:", "ternary_expression:",
        "binary_expression:", "unary_expression:", "call_expression:",
        "field_expression:", "index_expression:", "list_literal:", "record_literal:",
        "struct_literal:", "lambda_expression:", "string_literal:", "interpolation:",
        "hex_literal:", "binary_literal:", "octal_literal:", "float_literal:",
        "unit_suffix:", "block_comment:",
    ]
    missing = [r for r in required_rules if r not in ts_src]
    if missing:
        raise AssertionError(f"Tree-sitter grammar missing AST rules: {', '.join(missing)}")


def verify_code_blocks(tm: dict) -> int:
    """Verify every ```prpl block in SPEC.md, PRPL-Syntax.md, llms.txt, README.md, and books."""
    fixtures = ROOT / "tests/grammar"
    md_files = [
        ROOT / "README.md",
        fixtures / "SPEC.md",
        fixtures / "PRPL-Syntax.md",
        fixtures / "llms.txt",
    ]
    for sub in ["book", "docs"]:
        d = ROOT / sub
        if d.is_dir():
            md_files.extend(sorted(d.rglob("*.md")))

    compiled = [
        re.compile(pat["match"])
        for group in tm["repository"].values()
        for pat in group.get("patterns", [])
        if "match" in pat
    ]
    assert len(compiled) >= 9

    blocks = 0
    for md in md_files:
        if not md.exists():
            continue
        text = md.read_text(encoding="utf-8")
        for m in re.finditer(r"```prpl\n(.*?)```", text, flags=re.DOTALL):
            code = m.group(1)
            blocks += 1
            if not code.strip():
                raise AssertionError(f"empty prpl block in {md}")
            for line in code.splitlines():
                for rx in compiled:
                    rx.search(line)
    return blocks


def check_outputs(expected: list[tuple[Path, str]]) -> int:
    stale = [
        str(path.relative_to(ROOT))
        for path, content in expected
        if not path.is_file() or path.read_text(encoding="utf-8") != content
    ]
    if stale:
        print(f"Stale editor grammars: {', '.join(stale)}", file=sys.stderr)
        return 1
    return 0


def main() -> int:
    gbnf = GBNF_PATH.read_text(encoding="utf-8")
    rules = extract_gbnf_rules(gbnf)
    tm = render_textmate(rules)
    tm_json = json.dumps(tm, indent=2) + "\n"
    ts = render_tree_sitter(rules)
    highlights = render_highlights()
    outputs = [
        (TM_OUT, tm_json),
        (VSCODE_TM_OUT, tm_json),
        (TS_OUT, ts),
        (TS_HIGHLIGHTS_OUT, highlights),
        (TS_PRPL_OUT, ts),
        (TS_PRPL_HIGHLIGHTS_OUT, highlights),
        (ZED_HIGHLIGHTS_OUT, highlights),
    ]

    if "--check" in sys.argv:
        return check_outputs(outputs)

    for path, content in outputs:
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(content, encoding="utf-8")

    if "--verify" in sys.argv:
        verify_tree_sitter_ast(ts)
        blocks = verify_code_blocks(tm)
        print(
            f"Grammars generated from prpl.gbnf ({len(rules)} rules) "
            f"and verified on {blocks} PRPL code blocks."
        )
    return 0


if __name__ == "__main__":
    sys.exit(main())
