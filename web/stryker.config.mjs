export default {
  mutate: ["wasm-bridge.js", "messages.js"],
  testRunner: "command",
  commandRunner: {
    command: "node --test test_web.mjs",
  },
  reporters: ["clear-text", "progress"],
  thresholds: { high: 85, low: 80, break: 80 },
  concurrency: 4,
};
