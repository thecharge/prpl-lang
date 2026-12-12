" Vim 9 / vim-lsp configuration for PRPL (drop into ~/.vimrc or pack/*/start/prpl/)
augroup prpl_filetype
  autocmd!
  autocmd BufRead,BufNewFile *.prpl setfiletype prpl
  autocmd FileType prpl setlocal shiftwidth=4 tabstop=4 expandtab commentstring=//\ %s
augroup END

" Works with prabirshrestha/vim-lsp:
if exists('*lsp#register_server')
  augroup prpl_lsp
    autocmd!
    autocmd User lsp_setup call lsp#register_server({
          \ 'name': 'prpl-lsp',
          \ 'cmd': {server_info -> ['prpl', 'lsp']},
          \ 'root_uri': {server_info -> lsp#utils#path_to_uri(
          \   lsp#utils#find_nearest_parent_file_directory(lsp#utils#get_buffer_path(), 'pkg.toml'))},
          \ 'allowlist': ['prpl'],
          \ })
  augroup END
endif
