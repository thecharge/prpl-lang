// Browser IDE messages shared by its editor and runtime views.
function errorText(error) {
  return error?.message || String(error);
}

export const messages = {
  fuelExhausted: "F006: execution step/fuel limit exceeded (infinite loop trapped)\n",
  jitTrap: err => `F002/Trap: ${errorText(err)}\n`,
  jitError: err => `WASM-JIT error: ${errorText(err)}\n`,
  vmTrap: err => `WASM VM trap: ${errorText(err)}\n`,
  toolTrap: (command, err) => `WASM tool trap (${command}): ${errorText(err)}\n`,
  unknownCommand: command => `Unknown command: ${command}\n`,
  commandFailure: err => `Command failed. Retry after checking the connection. ${errorText(err)}`,
  noOutput: "(no output)",
  lessonFilesUnavailable: "Could not load the lesson files.",
  projectOpened: file => `Opened ${file}. Press Run (Ctrl+Enter). JIT supports a subset of PRPL.`,
  jitUnsupported: "This program uses features outside the WASM-JIT subset. Select Tier-0 VM and press Run.",
  run: "Run",
  runVm: "Run with Tier-0 VM",
  runProject: "Run project",
  runFile: "Run (Ctrl+Enter)",
  runEntry: file => `Run ${file} with the current project files and arguments (Ctrl+Enter)`,
  running: "Running…",
  noFixes: "(no fixes needed)",
  noWat: "No WAT generated (check compilation error in Output).",
  formatStatus: canonical => canonical ? "Already canonical." : "Formatted to canonical PRPL.",
  commandHeader: (command, file, details) => `$ prpl ${command} ${file}  [${details}]`,
  nativeExit: code => `native Docker | exit ${code}`,
  vmStats: res => `${res.steps} steps | ${res.peak_bytes} B peak | ${res.elapsedMs} ms | exit ${res.exit_code}`,
  jitStats: res => `${res.wasmSize} bytes .wasm | compile ${res.compileMs} ms | exec ${res.elapsedMs} ms | exit ${res.exit_code}`,
  nativeRunStats: (elapsed, code) => `native Docker | ${elapsed} ms | exit ${code}`,
  nativeRequestFailed: (endpoint, status) => `Native API ${endpoint} failed with HTTP ${status}`,
  unknownWorkerRequest: (kind) => `Unknown worker request kind: ${kind}`,
  noSpans: "No OpenTelemetry spans captured for this run.",
  noProblems: "No problems in this file.",
  tryInEditor: "Try in Editor",
  scrollTable: "Scrollable table",
  nativeRuntime: "Native prpl (Docker)",
};
