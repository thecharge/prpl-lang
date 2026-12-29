" Vim 9 / vim-lsp configuration for PRPL
" Drop into ~/.vimrc (`source /path/to/prpl-lang/editors/vim/prpl.vim`)
" or install `editors/vim/` as a package under ~/.vim/pack/prpl/start/prpl/.

let s:prpl_vim_dir = expand('<sfile>:p:h')

function! s:load_prpl_syntax() abort
  if !exists('b:current_syntax')
    let l:syntax_file = s:prpl_vim_dir . '/syntax/prpl.vim'
    if filereadable(l:syntax_file)
      execute 'source ' . fnameescape(l:syntax_file)
    endif
  endif
endfunction

augroup prpl_filetype
  autocmd!
  autocmd BufRead,BufNewFile *.prpl setfiletype prpl
  autocmd FileType prpl setlocal shiftwidth=4 tabstop=4 softtabstop=4 expandtab commentstring=//\ %s
  autocmd FileType prpl call s:load_prpl_syntax()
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
