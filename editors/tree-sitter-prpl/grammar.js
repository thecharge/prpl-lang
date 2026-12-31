// Generated from prpl.gbnf (113 GBNF productions, Task 9.2, B-TOOL-2).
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
