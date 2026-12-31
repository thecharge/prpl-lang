; Symbol tagging queries for PRPL
(function_declaration
  name: (identifier) @name) @definition.function

(extern_declaration
  name: (identifier) @name) @definition.function

(struct_declaration
  name: (type_identifier) @name) @definition.class

(enum_declaration
  name: (type_identifier) @name) @definition.class

(type_declaration
  name: (type_identifier) @name) @definition.type

(const_declaration
  name: (identifier) @name) @definition.constant

(call_expression
  function: (identifier) @name) @reference.call
