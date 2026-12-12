-- Neovim (>= 0.11 native vim.lsp.config + fallback nvim-lspconfig) setup for PRPL
-- Drop into ~/.config/nvim/after/ftplugin/prpl.lua or require from init.lua.

vim.filetype.add({
  extension = {
    prpl = "prpl",
  },
})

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
