#![forbid(unsafe_code)]

use zed_extension_api as zed;

/// Zed WASM extension scaffold for the PRPL language server (`prpl lsp`).
struct PrplExtension;

impl zed::Extension for PrplExtension {
    fn new() -> Self {
        Self
    }

    fn language_server_command(
        &mut self,
        _language_server_id: &zed::LanguageServerId,
        worktree: &zed::Worktree,
    ) -> zed::Result<zed::Command> {
        let binary = worktree
            .which("prpl")
            .ok_or_else(|| "prpl binary not found in PATH; install PRPL first".to_string())?;
        Ok(zed::Command {
            command: binary,
            args: vec!["lsp".to_string()],
            env: worktree.shell_env(),
        })
    }

    fn language_server_initialization_options(
        &mut self,
        _language_server_id: &zed::LanguageServerId,
        _worktree: &zed::Worktree,
    ) -> zed::Result<Option<zed::serde_json::Value>> {
        Ok(Some(zed::serde_json::json!({
            "prpl": { "level": 2 }
        })))
    }
}

zed::register_extension!(PrplExtension);
