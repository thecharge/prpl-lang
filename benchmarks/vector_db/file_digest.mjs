// Exercise padding boundaries, binary input, invalid sources and recovery on both engines.
import assert from "node:assert/strict";
import {createHash} from "node:crypto";
import {execFileSync,spawnSync} from "node:child_process";
import {mkdtemp, readFile, rm, symlink, writeFile} from "node:fs/promises";
import {tmpdir} from "node:os";
import {join} from "node:path";

const [compiler, native] = process.argv.slice(2);
const dir = await mkdtemp(join(tmpdir(), "prpl-digest-"));
try {
  const program = join(dir,"check.prpl");
  for (const [source,code] of [
    ['write(`out`, [1], `atomic_lines`)',3],
    ['write(`out`, [`a`])',3],
    ['write(`out`, [`a`], `atomic_lines`) or false',0],
  ]) {
    await writeFile(program, source+"\n");
    const result = spawnSync(compiler,["check",program],{encoding:"utf8",timeout:10000});
    assert.equal(result.status,code,result.stderr);
    if (code) assert.match(result.stderr+result.stdout,/E005: argument 2 of 'write'/);
  }
  console.log("atomic_lines: rejected integer paths and unqualified lists, accepted text paths.");
  const paths = [], expected = [];
  for (const n of [0, 1, 55, 56, 63, 64, 65, 119, 120, 128, 1048577]) {
    const data = Buffer.alloc(n);
    for (let i = 0; i < n; ++i) data[i] = i % 256;
    const path = join(dir, String(n));
    await writeFile(path, data);
    paths.push(path);
    expected.push(createHash("sha256").update(data).digest("hex"));
  }
  const link = join(dir, "link");
  await symlink(paths[0], link);
  paths.push(dir, join(dir, "missing"), link, paths[3]);
  expected.push("rejected", "rejected", "rejected", expected[3]);
  const texts = ["","π🚀",...[1,55,56,63,64,65,119,120,128,4096].map(n=>"x".repeat(n))];
  const hashes = texts.map(text=>createHash("sha256").update(text).digest("hex"));
  for (const [command, ...args] of [[compiler, "run", "--vm", "tests/language/file_digest.prpl", "--"], [native]]) {
    const destination = join(dir, "published");
    const output = execFileSync(command, [...args, destination, ...paths, ...texts], {encoding:"utf8", timeout:15000});
    const newline = Buffer.from("\n");
    const copied = Buffer.concat([await readFile(paths[3]), newline, await readFile(paths[10]), newline]);
    assert.deepEqual(await readFile(destination), copied);
    assert.deepEqual(output.trim().split("\n"), [...hashes,...expected]);
  }
  console.log("UTF-8 SHA-256: VM and native matched Node at all 12 boundaries.");
  console.log("File SHA-256: VM and native passed 11 binary lengths, directory, missing file, symlink and recovery.");
} finally {
  await rm(dir, {recursive:true, force:true});
}
