;;; prpl-mode.el --- Major mode and LSP integration for PRPL -*- lexical-binding: t; -*-

;; Author: Radoslav Sandov <https://sndv.xyz>
;; URL: https://github.com/thecharge/prpl-lang
;; Version: 1.0.0-alpha.8.9
;; Package-Requires: ((emacs "29.1"))
;; Keywords: languages

;;; Commentary:
;; Major mode for PRPL (.prpl) files with syntax highlighting, indentation,
;; and Eglot / lsp-mode integration for `prpl lsp`.

;;; Code:

(defgroup prpl nil
  "Major mode for editing PRPL source files."
  :group 'languages
  :prefix "prpl-")

(defcustom prpl-indent-offset 4
  "Number of spaces for each indentation step in `prpl-mode'."
  :type 'integer
  :group 'prpl)

(defcustom prpl-executable "prpl"
  "Path to the `prpl' compiler binary."
  :type 'string
  :group 'prpl)

(defvar prpl-mode-syntax-table
  (let ((st (make-syntax-table)))
    ;; // line comments and /* ... */ block comments
    (modify-syntax-entry ?/ ". 124b" st)
    (modify-syntax-entry ?* ". 23" st)
    (modify-syntax-entry ?\n "> b" st)
    ;; Unified backtick strings
    (modify-syntax-entry ?` "\"" st)
    (modify-syntax-entry ?\\ "\\" st)
    ;; Underscore is part of identifiers
    (modify-syntax-entry ?_ "w" st)
    st)
  "Syntax table for `prpl-mode'.")

(defconst prpl-keywords
  '("use" "export" "type" "struct" "enum" "fn" "extern" "const"
    "let" "mut" "if" "else" "is" "for" "in" "while" "match" "cap"
    "return" "yield" "defer" "skip" "stop" "exit" "assert"
    "or" "as" "xor" "test" "prove" "proof" "contract")
  "PRPL language keywords.")

(defconst prpl-builtin-types
  '("int" "float" "text" "bool" "void" "u64" "Data" "Ring" "Board")
  "PRPL built-in primitive types.")

(defconst prpl-constants
  '("true" "false" "null" "auto")
  "PRPL built-in constants.")

(defvar prpl-font-lock-keywords
  `((,(concat "\\_<" (regexp-opt prpl-keywords) "\\_>") . font-lock-keyword-face)
    (,(concat "\\_<" (regexp-opt prpl-builtin-types) "\\_>") . font-lock-type-face)
    (,(concat "\\_<" (regexp-opt prpl-constants) "\\_>") . font-lock-constant-face)
    ;; Decorators (@pure, @inline, etc.)
    ("@[a-zA-Z_][a-zA-Z0-9_]*" . font-lock-preprocessor-face)
    ;; Function declarations
    ("\\_<fn\\s-+\\([a-zA-Z_][a-zA-Z0-9_]*\\)" 1 font-lock-function-name-face)
    ;; PascalCase user types
    ("\\_<[A-Z][a-zA-Z0-9_]*\\_>" . font-lock-type-face)
    ;; Hex, binary, octal, float, integer, and <unit> suffixes
    ("\\_<0[xX][0-9a-fA-F_]+\\_>" . font-lock-constant-face)
    ("\\_<0[bB][01_]+\\_>" . font-lock-constant-face)
    ("\\_<0[oO][0-7_]+\\_>" . font-lock-constant-face)
    ("\\_<[0-9][0-9_]*\\(?:\\.[0-9][0-9_]*\\)?\\(?:[eE][+-]?[0-9]+\\)?[dD]?\\(<[a-zA-Z0-9_/*^+-]+>\\)?"
     (0 font-lock-constant-face)
     (1 font-lock-type-face nil t))
    ;; String interpolation braces inside backtick strings
    ("{\\([^}]+\\)}" 1 font-lock-variable-name-face t))
  "Font-lock rules for `prpl-mode'.")

;;;###autoload
(define-derived-mode prpl-mode prog-mode "PRPL"
  "Major mode for editing PRPL source code."
  :syntax-table prpl-mode-syntax-table
  (setq-local font-lock-defaults '(prpl-font-lock-keywords))
  (setq-local comment-start "// ")
  (setq-local comment-end "")
  (setq-local indent-tabs-mode nil)
  (setq-local tab-width prpl-indent-offset)
  (setq-local standard-indent prpl-indent-offset))

;;;###autoload
(add-to-list 'auto-mode-alist '("\\.prpl\\'" . prpl-mode))

;; Eglot integration (built into Emacs 29+)
(with-eval-after-load 'eglot
  (add-to-list 'eglot-server-programs
               `(prpl-mode . (,prpl-executable "lsp"))))

;; Optional lsp-mode integration
(with-eval-after-load 'lsp-mode
  (add-to-list 'lsp-language-id-configuration '(prpl-mode . "prpl"))
  (lsp-register-client
   (make-lsp-client
    :new-connection (lsp-stdio-connection (lambda () (list prpl-executable "lsp")))
    :major-modes '(prpl-mode)
    :server-id 'prpl-lsp)))

(provide 'prpl-mode)
;;; prpl-mode.el ends here
