# Alpha.5 local vector checks

Production remains blocked. These results cover the local CRUD implementation after VM row sharing.
Run `bash benchmarks/vector_db/verify.sh "$PWD/target/debug/prpl"` with the pinned runner installed.
The indexed search uses 512 points. The stateful upload test replaces a matrix without building the index.
The official small search runs use 128 points each. They cannot establish DBpedia performance.

## Native read scaling and matrix retention

```text
cores=1 parallel=16 RPS=2940.34 Recall@10=1.0
cores=1 parallel=100 RPS=2726.58 Recall@10=1.0
cores=4 parallel=16 RPS=4294.44 Recall@10=1.0
cores=4 parallel=100 RPS=4746.61 Recall@10=1.0
strace: Process 478136 attached with 8 threads
strace: Process 478136 detached
strace: Process 478143 detached
strace: Process 478142 detached
strace: Process 478141 detached
strace: Process 478140 detached
strace: Process 478139 detached
strace: Process 478138 detached
strace: Process 478137 detached
% time     seconds  usecs/call     calls    errors syscall
------ ----------- ----------- --------- --------- ----------------
 51.01    0.354625          22     15835       682 futex
 42.75    0.297198         292      1017           poll
  5.19    0.036116        9029         4           restart_syscall
  0.61    0.004210           1      3000           recvfrom
  0.45    0.003100           3      1000           sendmsg
------ ----------- ----------- --------- --------- ----------------
100.00    0.695249          33     20856       682 total
searches=1000 Recall@10=1.0 mmap+munmap=0
Upload 1 VmRSS KiB { peak: 38844, retained: 14868 }
Upload 2 VmRSS KiB { peak: 39912, retained: 14872 }
Upload 3 VmRSS KiB { peak: 39916, retained: 14952 }
Upload 4 VmRSS KiB { peak: 39996, retained: 14952 }
Upload 5 VmRSS KiB { peak: 40028, retained: 15016 }
Upload 6 VmRSS KiB { peak: 40028, retained: 15016 }
Upload 7 VmRSS KiB { peak: 40056, retained: 15012 }
Upload 8 VmRSS KiB { peak: 40028, retained: 15016 }
Upload 9 VmRSS KiB { peak: 40056, retained: 15016 }
Upload 10 VmRSS KiB { peak: 40056, retained: 15012 }
```

## Authenticated CRUD and crash recovery

The cleanup drill models an interrupted unlink sequence. The upsert drill sends SIGKILL to a running writer.
The recovery oracle checks every remaining point using exact search. It checks logs and journal files for the canary.
The loopback connection carries plain HTTP. This test does not qualify TLS or trace export.

```text
Missing, invalid and duplicate keys rejected. Body not required. Valid key recovered.
Collection drop window averages KiB { warm: 6374.2, final: 7140.2 }
100 drops, interrupted cleanup and restart preserved the adjacent collection and unsigned ID.
Unsigned ID boundaries: three distinct integers preserved, four invalid IDs rejected.
Concurrent retrieve, scroll and count: 64 reads, four writes, no torn batches.
SIGKILL during upsert: 512 acknowledged, 1 deleted, 511/511 recovered. Exact Recall@10=1.0. No API key in logs or journal.
qdrant-client: merge, remove, overwrite, clear, index recreation and filter deletion passed.
qdrant-client: retrieve, filtered count, scroll, mixed IDs and deletion passed.
qdrant-client: unsigned 64-bit batch, record, replacement, payload, scroll, search and delete passed.
qdrant-client REST 6333: lifecycle, UUID record, integer batch, wait=true, index, filtered search, universal query and delete passed.
Collection drop removed all journal segments.
Concurrent snapshots, exclusive writes, Board and Ring rejection and recovery passed.
```

## VM ingestion after row sharing

The previous VM process reached 904596 KiB. Each request below contains 1024 rows with 1536 coordinates.
Run `node benchmarks/vector_db/stream_test.mjs --large target/debug/prpl run --vm benchmarks/vector_db/ingest.prpl --`.
The sampler reads live RSS every two milliseconds. The high-water mark comes from a separate kernel counter.

```text
Sampled ingestion peak KiB 52504
Sampled ingestion peak KiB 52508
Sampled ingestion peak KiB 52516
Live KiB after each request [ 41556, 41580, 41580 ]
Peak KiB after each request [ 51964, 52016, 52016 ]
Typed upload 26740759 bytes VmHWM:	   52016 kB
HTTP rejection, typed validation and recovery passed.
```

## Worker pool regression

The first GCC run fell to 971.42 RPS on 5D queries. Both dimensions retained perfect recall.
A process-wide submission mutex serialized scoring across independent requests.
The replacement queues individual jobs. Each caller waits for its own lanes.
The single-client regression cannot measure concurrent progress. The sanitizer fixture requires two independent jobs to rendezvous.

```text
Concurrent cap submissions: 1000 paired worker rendezvous passed.
prpl-cosine-5d {
  total_time: 0.027847162913531065,
  mean_time: 0.0008568195844418369,
  mean_precisions: 1,
  std_time: 0.00039614612902925803,
  min_time: 0.0006206589750945568,
  max_time: 0.0025873230770230293,
  rps: 1149.129629447855,
  p95_time: 0.0015372027875855561,
  p99_time: 0.0023358228895813235
}
prpl-cosine-7d {
  total_time: 0.02511540614068508,
  mean_time: 0.0007720059729763307,
  mean_precisions: 1,
  std_time: 0.00025482909770179916,
  min_time: 0.0006062709726393223,
  max_time: 0.0015730159357190132,
  rps: 1274.1183567070568,
  p95_time: 0.001449296635109931,
  p99_time: 0.0015567164518870413
}
```

## Outstanding verification

The workspace passed 767 tests with one compiler digest after VM packing.
The subsequent header removal and worker changes require fresh qualification.
Snapshot recovery, the real-scale comparison, the mixed soak and suites two through five remain open.
