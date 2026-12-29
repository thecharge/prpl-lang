# PRPL for Emacs

## Setup (Emacs 29+ with built-in Eglot)

Add to `~/.emacs.d/init.el`:

```elisp
(load "/path/to/prpl-lang/editors/emacs/prpl-mode.el")
(add-hook 'prpl-mode-hook #'eglot-ensure)
```

Or with `lsp-mode`:

```elisp
(load "/path/to/prpl-lang/editors/emacs/prpl-mode.el")
(add-hook 'prpl-mode-hook #'lsp-deferred)
```
