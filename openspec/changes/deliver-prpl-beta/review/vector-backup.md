# Local snapshot recovery

These results cover an optimized native build with seven dimensions and an integer payload index.
The official client also checked the REST snapshot lifecycle. This format cannot import Qdrant binary archives.
The drill checks six exact queries against independently calculated cosine rankings.
It compares every ID, vector and payload. The extra collection has one point.
The download samples measure live resident memory after each received chunk.

Run these commands from the repository root with a local server binary named vector-server.

```sh
node benchmarks/vector_db/backup_drill.mjs ./vector-server
node benchmarks/vector_db/snapshot_crash.mjs ./vector-server
node benchmarks/vector_db/archives.mjs ./vector-server
node benchmarks/vector_db/large_archive.mjs ./vector-server
```

```text
Durable upserts: 2500
Durable upserts: 5000
Durable upserts: 7500
Durable upserts: 10000
Snapshot #1 SHA-256: 2dc0d4bcb7a72ecc4c74ebfae3cbee41153fae1719efdd4e76169ef3f2170b7e
Snapshot download bytes=2248461 VmRSS KiB baseline=70184 peak=70184 retained=70056
Restored 10000 vectors and payloads, reversed 1000 deletes and 500 overwrites, removed 500 additions. Exact Recall@10=1.0 (60/60).
One-byte corruption: HTTP 400. All 10000 rows and index unchanged.
Snapshot download bytes=2249246 VmRSS KiB baseline=73288 peak=73288 retained=73288
Cold restore after data directory removal: both collections, 10001 points and integer index recovered.
Snapshot SIGKILL: 18/18 fsync boundaries recovered with verified downloads and a new backup.
Snapshot SIGKILL: 5/5 linkat boundaries recovered with verified downloads and a new backup.
Snapshot SIGKILL: 5/5 rename boundaries recovered with verified downloads and a new backup.
SIGKILL during upsert: 512 acknowledged, 1 deleted, 511/511 recovered. Exact Recall@10=1.0. No API key in logs or journal.
qdrant-client: merge, remove, overwrite, clear, index recreation and filter deletion passed.
qdrant-client: retrieve, filtered count, scroll, mixed IDs and deletion passed.
qdrant-client: collection snapshot, checksum, multipart recovery and full snapshot lifecycle passed.
qdrant-client: unsigned 64-bit batch, record, replacement, payload, scroll, search and delete passed.
qdrant-client REST 6333: lifecycle, UUID record, integer batch, wait=true, index, filtered search, universal query and delete passed.
Collection drop removed all journal segments.
```

Server SHA-256 for the drill and client checks is `4f924b65289e100f99cb116482761731a54eb0a3c769932d35150ee493deffed`.
An earlier large-file test recorded this separate result.

```text
File restore bytes=38413068 VmRSS KiB baseline=1976 peak=16852 retained=4124
```

The interruption test sends SIGKILL during full snapshot publication. It checks every listed file after restart.
The restart checks also compare all published files with the catalog. They preserve unrelated files.
Both engines recovered from SIGKILL during an unfinished multipart upload.
An unavailable upload directory returned HTTP 500. The same upload succeeded after the directory returned.
The test does not simulate power loss or a failed disk.
Keep a trusted digest outside the server. Internal checks detect damage but cannot authenticate an attacker-controlled backup.
The multipart body limit is 32 MiB. Larger files require local recovery.
Production qualification still requires the matched large dataset comparisons and sustained load tests.

## Directory ownership and journal checks

The competing writer test failed before the lock. A second process stayed alive until the test timeout.
The server now obtains the lock before recovery or cold restore.
Older journals remain readable. Checksums become mandatory from the first upgraded write.

```text
Both engines rejected altered JSON, a removed checksum and a missing segment before serving.
Legacy journal: VM upgraded the first new operation. Native recovered all three IDs.
Exclusive storage: four competing writers rejected. Both engines recovered after SIGKILL. Symlinks rejected.
UTF-8 SHA-256: VM and native matched Node at all 12 boundaries.
File SHA-256: VM and native passed 11 binary lengths, directory, missing file, symlink and recovery.
Reused the same socket after 4.5s, idle close after 5007 ms. Reconnected.
```

The unavailable directory test exposed a broken pipe during multipart upload.
The server now discards the remaining admitted bytes before returning HTTP 500.
The test delays the final part and retries after restoring storage.
These local results precede the final workspace run.

```text
Restart removed the interrupted upload and preserved the unrelated file.
Multipart restore recreated a missing collection and rejected a corrupt upload without changing its point.
Collection and node archives: SHA-256, journal isolation, file recovery, rollback, restart, download, symlink rejection, corruption detection and deletion passed.
Durable upserts: 2500
Durable upserts: 5000
Durable upserts: 7500
Durable upserts: 10000
Snapshot #1 SHA-256: 2dc0d4bcb7a72ecc4c74ebfae3cbee41153fae1719efdd4e76169ef3f2170b7e
Snapshot download bytes=2248461 VmRSS KiB baseline=51704 peak=51704 retained=51704
Restored 10000 vectors and payloads, reversed 1000 deletes and 500 overwrites, removed 500 additions. Exact Recall@10=1.0 (60/60).
One-byte corruption: HTTP 400. All 10000 rows and index unchanged.
Snapshot download bytes=2249246 VmRSS KiB baseline=48668 peak=48672 retained=48672
Cold restore after data directory removal: both collections, 10001 points and integer index recovered.
SIGKILL during upsert: 512 acknowledged, 1 deleted, 511/511 recovered. Exact Recall@10=1.0. No API key in logs or journal.
File restore bytes=38416344 VmRSS KiB baseline=9972 peak=22092 retained=6800
Snapshot SIGKILL: 18/18 fsync boundaries recovered with verified downloads and a new backup.
Snapshot SIGKILL: 5/5 linkat boundaries recovered with verified downloads and a new backup.
Snapshot SIGKILL: 5/5 rename boundaries recovered with verified downloads and a new backup.
```

## Request scratch regression check

The server SHA-256 was `b860f6d775bb26d6726c4285ef998975e6755f942c09bb2565bc3a9d421579bc`.
The following drill used disposable local storage.

```text
Durable upserts: 5000
Durable upserts: 7500
Durable upserts: 10000
Snapshot #1 SHA-256: 2dc0d4bcb7a72ecc4c74ebfae3cbee41153fae1719efdd4e76169ef3f2170b7e
Snapshot download bytes=2248461 VmRSS KiB baseline=68076 peak=68080 retained=68080
Restored 10000 vectors and payloads, reversed 1000 deletes and 500 overwrites, removed 500 additions. Exact Recall@10=1.0 (60/60).
One-byte corruption: HTTP 400. All 10000 rows and index unchanged.
Snapshot download bytes=2249246 VmRSS KiB baseline=68908 peak=69040 retained=69040
Cold restore after data directory removal: both collections, 10001 points and integer index recovered.
Snapshot SIGKILL: 18/18 fsync boundaries recovered with verified downloads and a new backup.
Snapshot SIGKILL: 5/5 linkat boundaries recovered with verified downloads and a new backup.
Snapshot SIGKILL: 5/5 rename boundaries recovered with verified downloads and a new backup.
SIGKILL during upsert: 512 acknowledged, 1 deleted, 511/511 recovered. Exact Recall@10=1.0. No API key in logs or journal.
```

## Independent pages and directional links

The following hashes identify the local artifacts for this drill.

```text
8be1d68df94ac4444feb8a0152f4bfc7ae4f2f63e98998c3e368838faac8b563  target/gauntlet/pages-zig
e04777d2aaf06146e7026accf8ea587459400adcb9d94e281a78a0124fa16647  target/debug/prpl
703ac49452b189265bd94ea2b466889b5f9539635395317e45f6f5a108949e6c  site/benchmarks/vector_db.zip
Durable upserts: 5000
Durable upserts: 7500
Durable upserts: 10000
Snapshot #1 SHA-256: 2dc0d4bcb7a72ecc4c74ebfae3cbee41153fae1719efdd4e76169ef3f2170b7e
Snapshot download bytes=2248461 VmRSS KiB baseline=52356 peak=52360 retained=52360
Restored 10000 vectors and payloads, reversed 1000 deletes and 500 overwrites, removed 500 additions. Exact Recall@10=1.0 (60/60).
One-byte corruption: HTTP 400. All 10000 rows and index unchanged.
Snapshot download bytes=2249246 VmRSS KiB baseline=52932 peak=53068 retained=53068
Cold restore after data directory removal: both collections, 10001 points and integer index recovered.
Snapshot SIGKILL: 18/18 fsync boundaries recovered with verified downloads and a new backup.
Snapshot SIGKILL: 5/5 linkat boundaries recovered with verified downloads and a new backup.
Snapshot SIGKILL: 5/5 rename boundaries recovered with verified downloads and a new backup.
SIGKILL during upsert: 512 acknowledged, 1 deleted, 511/511 recovered. Exact Recall@10=1.0. No API key in logs or journal.
```

## Interrupted replay cleanup

Startup rejected a missing journal segment. LeakSanitizer still found an allocation from the parent scope.

```text
SUMMARY: AddressSanitizer: 16 byte(s) leaked in 1 allocation(s).
```

An explicit exit skips normal scope completion. The native runtime now drops detached parent storage before thread cleanup.
The worker stops at borrowed server storage. The test checks a live parent and two nested allocations.
The same journal test passed under ASan and UBSan after the fix.

```text
Exit retired nested owners without releasing borrowed storage.
Both engines rejected altered JSON, a removed checksum and a missing segment before serving.
Legacy journal: VM upgraded the first new operation. Native recovered all three IDs.
Exclusive storage: four competing writers rejected. Both engines recovered after SIGKILL. Symlinks rejected.
```
