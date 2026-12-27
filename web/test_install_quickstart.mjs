import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { copyFileSync, mkdtempSync, mkdirSync, readFileSync, rmSync, symlinkSync } from "node:fs";
import { tmpdir } from "node:os";
import { basename, dirname, join, resolve } from "node:path";
import { checkStarterEditors } from "./starter_editor_test.mjs";
import { preview } from "./preview_server.mjs";

const archive = resolve(process.argv[2]);
const release = dirname(archive);
const { browser, server, baseUrl } = await preview();
const work = mkdtempSync(join(tmpdir(), "prpl-install-guide-"));
try {
  const page = await browser.newPage();
  await page.goto(baseUrl);
  await page.locator('a[href="README.html#install-and-hello-world"]').first().click();
  const blocks = await page.locator("#install-and-hello-world").evaluate(heading => {
    const found = [];
    for (let node = heading.nextElementSibling; node; node = node.nextElementSibling) {
      if (node.tagName === "H2" && node.id !== "build-your-first-project") break;
      const code = node.querySelector("pre code");
      if (code) found.push(code.textContent.trim());
    }
    return found;
  });
  const [install, create, run, greeting, test, passed, build, launch, nativeGreeting, implementation, unitTest] = blocks;
  assert.equal(blocks.length, 11);
  const filename = basename(archive);
  const match = /^prpl-v([0-9A-Za-z.-]+)-linux-x86_64\.tar\.gz$/.exec(filename);
  assert.ok(match);
  const version = match[1];
  assert.equal(install, `bash install.sh --archive ${filename}\nexport PATH="$HOME/.local/bin:$PATH"\nprpl --version\nprpl-task --version`);
  await page.goto(`${baseUrl}/guides/packaging-install.html`);
  const guideInstall = await page.locator("main pre code").first().innerText();
  assert.equal(guideInstall.trim(), `${install}\nprpl-grep -V\nprpl-jq -V`);
  const download = join(work, "download");
  mkdirSync(download);
  for (const asset of [filename, "SHA256SUMS.txt", "install.sh"]) {
    copyFileSync(join(release, asset), join(download, asset));
  }
  const env = { HOME: work, PATH: "/usr/bin:/bin", TMPDIR: work };
  for (const [snippet, home, tools] of [
    [install, work, ["prpl", "prpl-task"]],
    [guideInstall.trim(), join(work, "guide"), ["prpl", "prpl-task", "prpl-grep", "prpl-jq"]],
  ]) {
    mkdirSync(home, {recursive: true});
    const log = execFileSync("sh", ["-ec", snippet + "\ncommand -v prpl"], {
      cwd: download, env: {...env, HOME: home}, encoding: "utf8", timeout: 30000,
    }).trim().split("\n");
    assert.equal(log.pop(), join(home, ".local/bin/prpl"));
    const versions = log.slice(-tools.length).map(line => line.split(" (")[0]);
    assert.deepEqual(versions, tools.map(name => `${name} ${version}`));
  }
  const cli = join(work, ".local/bin/prpl");
  const gateway = join(work, ".local/share/prpl/examples/gateway.zip");
  assert.deepEqual(readFileSync(gateway), readFileSync("site/benchmarks/gateway.zip"));
  const peripherals = join(work, ".local/share/prpl/examples/peripherals.zip");
  assert.deepEqual(readFileSync(peripherals), readFileSync("site/benchmarks/peripherals.zip"));
  const workspace = join(work, "vectors");
  const zip = join(work, ".local/share/prpl/examples/vector_db.zip");
  assert.deepEqual(readFileSync(zip), readFileSync("site/benchmarks/vector_db.zip"));
  execFileSync("unzip", ["-q", zip, "-d", workspace], {env});
  execFileSync("diff", ["-ru", "examples/vector_db", workspace], {env});
  const trace = execFileSync(cli, ["run", "--vm", "replay/main.prpl"], {cwd: workspace, env, timeout: 30000});
  assert.deepEqual(trace, readFileSync("benchmarks/vector_db/results/traversal.jsonl"));
  console.log("The installed vector workspace matched every source file and replayed the recorded HNSW trace.");
  const project = join(work, "project");
  mkdirSync(project);
  function replay(command, subcommand) {
    const [tool, verb, ...args] = command.split(/\s+/);
    assert.equal(tool, "prpl");
    assert.equal(verb, subcommand);
    return execFileSync(cli, [verb, ...args], {cwd: project, env, encoding: "utf8", timeout: 30000}).trim();
  }
  replay(create, "init");
  assert.equal(greeting, "Hello, PRPL!");
  assert.equal(replay(run, "run"), greeting);
  assert.equal(passed, "PASS greet returns greeting");
  assert.ok(replay(test, "test").split("\n").includes(passed));
  assert.equal(readFileSync(join(project, "hello/greeting.prpl"), "utf8").trim(), implementation);
  assert.equal(readFileSync(join(project, "hello/main_test.prpl"), "utf8").trim(), unitTest);
  // Expose only the documented compiler prerequisite beyond the clean host environment.
  const tools = join(work, "tools");
  mkdirSync(tools);
  const zig = execFileSync("sh", ["-ec", "command -v zig"], {encoding:"utf8"}).trim();
  symlinkSync(zig, join(tools, "zig"));
  env.PATH = tools + ":" + env.PATH;
  assert.equal(build, "prpl build hello/main.prpl -o greet");
  replay(build, "build");
  assert.equal(launch, "./greet");
  assert.equal(nativeGreeting, greeting);
  assert.equal(execFileSync(launch, [], {cwd:project, env, encoding:"utf8"}).trim(), nativeGreeting);
  await checkStarterEditors(page, baseUrl, cli, join(project, "hello"));
  console.log("The installer, published starter commands, native LSP, and browser autocomplete passed.");
} finally {
  rmSync(work, {recursive: true, force: true});
  await browser.close();
  server.close();
}
