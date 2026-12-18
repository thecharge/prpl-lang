"use strict";

module.exports = {
  invalidCompiler: 'Install PRPL outside the workspace or set an absolute executable path in your user setting "prpl.serverPath".',
  serverExited: "LSP process exited",
  serverError: "LSP error",
  missingProgram: "Cannot find a PRPL program to debug.",
  startFailed: (path) => `PRPL LSP failed to start '${path}'. Set "prpl.serverPath" in VS Code settings.`,
};
