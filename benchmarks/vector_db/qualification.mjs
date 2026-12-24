import assert from "node:assert/strict";

// Do not substitute another beam width or concurrency for a missing measurement.
export function qualify100K(rows) {
  const failures = [];
  for (const parallel of [1, 100]) {
    for (const ef of [64, 128]) {
      const matches = rows.filter(row => row.parallel === parallel && row.ef === ef);
      assert.equal(matches.length, 1, `Expected one ef=${ef} result for ${parallel} clients`);
      const {upload, uploadAndIndex, peakKiB, rps, recall} = matches[0];
      if (!(upload > 0 && upload < 10)) failures.push("upload must finish under 10 seconds");
      if (!(uploadAndIndex >= upload && uploadAndIndex <= 39.6)) failures.push("index gate failed");
      if (!(peakKiB > 0 && peakKiB <= 1.6 * 1024 ** 2)) failures.push("RSS gate failed");
      if (!validRate(parallel, ef, rps)) {
        failures.push(`invalid throughput for ${parallel} clients at ef=${ef}`);
      }
      if (!(recall >= 0.997 && recall <= 1)) failures.push("Recall@10 outside 99.7% to 100%");
    }
  }
  assert.equal(failures.length, 0, [...new Set(failures)].join("\n"));
}

function validRate(parallel, ef, rps) {
  const minimum = parallel === 1 ? 360 : 1270;
  return Number.isFinite(rps) && rps > 0 && (ef !== 64 || rps >= minimum);
}
