; Scope and local variable tracking for PRPL
[
  (source_file)
  (function_declaration)
  (lambda_expression)
  (block)
  (for_statement)
  (while_statement)
  (match_statement)
] @local.scope

(function_declaration
  name: (identifier) @local.definition.function)

(parameter
  name: (identifier) @local.definition.parameter)

(let_statement
  pattern: (identifier) @local.definition.var)

(const_declaration
  name: (identifier) @local.definition.constant)

(identifier) @local.reference
