//! Minimal stdio entrypoint for running `prpl-lsp` directly in isolation tests.

fn main() -> std::io::Result<()> {
    prpl_lsp::run_stdio_server(None)
}
