-- Neovim (>= 0.11 native vim.lsp.config + fallback vim.lsp.start) setup for PRPL
-- Drop into ~/.config/nvim/after/plugin/prpl.lua or load via:
--   dofile("/path/to/prpl-lang/editors/neovim/prpl.lua")

vim.filetype.add({
  extension = {
    prpl = "prpl",
  },
})

-- Buffer-local formatting and comment defaults for PRPL files
vim.api.nvim_create_autocmd("FileType", {
  group = vim.api.nvim_create_augroup("prpl_ftplugin", { clear = true }),
  pattern = "prpl",
  callback = function(ev)
    vim.bo[ev.buf].shiftwidth = 4
    vim.bo[ev.buf].tabstop = 4
    vim.bo[ev.buf].softtabstop = 4
    vim.bo[ev.buf].expandtab = true
    vim.bo[ev.buf].commentstring = "// %s"
  end,
})

-- Optional nvim-treesitter parser registration (uses editors/tree-sitter/grammar.js)
local ok_parsers, parsers = pcall(require, "nvim-treesitter.parsers")
if ok_parsers and type(parsers.get_parser_configs) == "function" then
  local parser_config = parsers.get_parser_configs()
  parser_config.prpl = {
    install_info = {
      url = "https://github.com/thecharge/prpl-lang",
      files = { "src/parser.c" },
      location = "editors/tree-sitter",
      branch = "main",
      generate_requires_npm = false,
      requires_generate_from_grammar = true,
    },
    filetype = "prpl",
  }
end

local function find_prpl_bin()
  local local_rel = vim.fn.getcwd() .. "/target/release/prpl"
  if vim.fn.executable(local_rel) == 1 then
    return local_rel
  end
  local local_dbg = vim.fn.getcwd() .. "/target/debug/prpl"
  if vim.fn.executable(local_dbg) == 1 then
    return local_dbg
  end
  return "prpl"
end

if vim.lsp and vim.lsp.config then
  vim.lsp.config("prpl_lsp", {
    cmd = { find_prpl_bin(), "lsp" },
    filetypes = { "prpl" },
    root_markers = { "pkg.toml", "prpl.lock", ".git" },
  })
  vim.lsp.enable("prpl_lsp")
else
  vim.api.nvim_create_autocmd("FileType", {
    pattern = "prpl",
    callback = function(ev)
      vim.lsp.start({
        name = "prpl_lsp",
        cmd = { find_prpl_bin(), "lsp" },
        root_dir = vim.fs.root(ev.buf, { "pkg.toml", "prpl.lock", ".git" }),
      })
    end,
  })
end
