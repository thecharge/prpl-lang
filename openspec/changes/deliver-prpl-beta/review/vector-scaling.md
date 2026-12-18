# Gate 1 on Linux

Run `bash benchmarks/vector_db/verify.sh "$PWD/target/debug/prpl"` with strace and four available CPUs.
The optimized native test alternates both search routes on 512 points. It checks every response against exhaustive cosine truth.
The GCC matrix test stores the latest matrix on a Board. It does not construct an index.
The separate VM decoder test peaked at 53,464 KiB across three typed uploads.
That result does not cover the 100-request edge workload.
These tests do not establish production readiness or compare against Qdrant.

```text
cores=1 parallel=16 RPS=1715.35 Recall@10=1.0
cores=1 parallel=100 RPS=1730.89 Recall@10=1.0
cores=4 parallel=16 RPS=3371.88 Recall@10=1.0
cores=4 parallel=100 RPS=4286.79 Recall@10=1.0
strace: Process 4039498 attached with 8 threads
strace: Process 4039498 detached
strace: Process 4039505 detached
strace: Process 4039504 detached
strace: Process 4039503 detached
strace: Process 4039502 detached
strace: Process 4039501 detached
strace: Process 4039500 detached
strace: Process 4039499 detached
% time     seconds  usecs/call     calls    errors syscall
------ ----------- ----------- --------- --------- ----------------
 49.92    0.398253          25     15785       625 futex
 43.38    0.346083         340      1017           poll
  5.73    0.045725       11431         4           restart_syscall
  0.56    0.004486           1      3000           recvfrom
  0.41    0.003264           3      1000           sendmsg
------ ----------- ----------- --------- --------- ----------------
100.00    0.797811          38     20806       625 total
searches=1000 Recall@10=1.0 mmap+munmap=0
Upload 1 VmRSS KiB { peak: 39128, retained: 14984 }
Upload 2 VmRSS KiB { peak: 40028, retained: 14988 }
Upload 3 VmRSS KiB { peak: 40052, retained: 15004 }
Upload 4 VmRSS KiB { peak: 39988, retained: 15012 }
Upload 5 VmRSS KiB { peak: 39996, retained: 15016 }
Upload 6 VmRSS KiB { peak: 40000, retained: 15036 }
Upload 7 VmRSS KiB { peak: 40080, retained: 15040 }
Upload 8 VmRSS KiB { peak: 40116, retained: 15104 }
Upload 9 VmRSS KiB { peak: 40116, retained: 15104 }
Upload 10 VmRSS KiB { peak: 39596, retained: 15108 }
```

## Full index and worker attribution

The full index is a separate test from the matrix handler.
Run `node benchmarks/vector_db/index_memory.mjs ./vector-server` with an optimized native server.
This run used SHA-256 `302496fe000f35c9d770c175bf84fa05b4c5a638196512c720f789dd757882e1`.
The test loads 1,024 vectors with 1,536 dimensions and checks three stored vectors after each write.
Every request changes one coordinate while keeping all IDs stable.
A previous run retained 22,200 KiB after starting at 21,036 KiB. That exceeded 5%.
Workers now retire their spare pages after an idle poll without any connected clients.

```text
Indexed upload 1 VmRSS KiB { peak: 44516, retained: 20836 }
Indexed upload 2 VmRSS KiB { peak: 41188, retained: 20852 }
Indexed upload 3 VmRSS KiB { peak: 41160, retained: 21048 }
Indexed upload 4 VmRSS KiB { peak: 41240, retained: 21116 }
Indexed upload 5 VmRSS KiB { peak: 41348, retained: 21120 }
Indexed upload 6 VmRSS KiB { peak: 41356, retained: 21248 }
Indexed upload 7 VmRSS KiB { peak: 41352, retained: 20992 }
Indexed upload 8 VmRSS KiB { peak: 41348, retained: 21120 }
Indexed upload 9 VmRSS KiB { peak: 41316, retained: 21120 }
Indexed upload 10 VmRSS KiB { peak: 41348, retained: 21120 }
```

A separate diagnostic used strace with per-thread output and summary counts.
It traced only poll, sendmsg, sendto, mmap and munmap.
The worker sending all 1,000 responses performed no mappings or unmaps.
Three idle workers released eight pages each. These calls count toward the limit of 50.

```text
7405 responses 0 maps 8 poll_timeouts 11
7406 responses 0 maps 8 poll_timeouts 11
7407 responses 1000 maps 0 poll_timeouts 0
7408 responses 0 maps 8 poll_timeouts 12
% time     seconds  usecs/call     calls    errors syscall
------ ----------- ----------- --------- --------- ----------------
 98.98    0.580710         562      1033           poll
  0.96    0.005647           5      1000           sendmsg
  0.06    0.000329          13        24           munmap
------ ----------- ----------- --------- --------- ----------------
100.00    0.586686         285      2057           total
searches=1000 Recall@10=1.0 mmap+munmap=24
```

## Staggered clients

The old worker race assigned 15 of 16 connections to one thread.
Its mixed workload ended at 16,992 KiB, up from 15,664 KiB.
The memory gate failed despite passing the upload test.

```text
elapsed_s 900 queries 1545000 upserts 1425 payloads 1425 snapshots 15 VmRSS_KiB 16992
AssertionError [ERR_ASSERTION]: RSS grew over 5% after warmup
```

The listener now assigns sockets to the least occupied worker.
This count includes sockets waiting for the worker. Equal counts rotate the next assignment.
The sanitizer test fills every worker and checks descriptor cleanup.
The new trace uses the real server, alternating search and universal query requests.

```text
Full workers rejected admission. Shutdown closed queued descriptors.
Staggered connections per worker: [4, 4, 4, 4]
Persistent search responses: 1000 active worker mappings: 0 all worker mappings: 0
Staggered connections per worker: [4, 4, 4, 4]
Persistent search responses: 1000 active worker mappings: 0 all worker mappings: 0
```

## Short keys and request scratch

Balancing the connections alone failed the 15-minute memory check.

```text
elapsed_s 6 queries 10000 upserts 10 payloads 10 snapshots 1 VmRSS_KiB 15748
elapsed_s 901 queries 1475000 upserts 1404 payloads 1404 snapshots 15 VmRSS_KiB 16924
AssertionError [ERR_ASSERTION]: RSS grew over 5% after warmup
```

Storing short Board keys inline removed their separate allocations.
A diagnostic trace then counted 123 mapping calls on the active worker.
The decoder now keeps small input windows and initial number buffers in the request arena.
Larger numeric arrays move to owned storage. Rewind releases both allocations.
The sanitizer test checks the first sixteen numbers and growth to eighty.

The following scaling test used one or four cores.
The worker trace checks active requests separately from idle worker cleanup.

```text
cores=1 parallel=16 RPS=2475.20 Recall@10=1.0
cores=1 parallel=100 RPS=2578.29 Recall@10=1.0
cores=4 parallel=16 RPS=5707.69 Recall@10=1.0
cores=4 parallel=100 RPS=4791.76 Recall@10=1.0
strace: Process 278882 attached with 8 threads
strace: Process 278882 detached
strace: Process 278889 detached
strace: Process 278888 detached
strace: Process 278887 detached
strace: Process 278886 detached
strace: Process 278885 detached
strace: Process 278884 detached
strace: Process 278883 detached
% time     seconds  usecs/call     calls    errors syscall
------ ----------- ----------- --------- --------- ----------------
 49.14    0.442690         432      1023           poll
 44.25    0.398708          25     15701       687 futex
  5.60    0.050454       10090         5           restart_syscall
  0.53    0.004742           1      3000           recvfrom
  0.39    0.003555           3      1000           sendmsg
  0.09    0.000808          33        24           munmap
------ ----------- ----------- --------- --------- ----------------
100.00    0.900957          43     20753       687 total
searches=1000 Recall@10=1.0 mmap+munmap=24
```

The same server sources also passed four sets of ten indexed uploads.
The highest observed peak was 44,096 KiB.

## Independent Linux tree pages

A diagnostic trace showed groups of allocations sharing one 1 MiB mapping.
One long-lived allocation could keep released scratch pages resident.
Linux tree pages now use separate mappings. The worker cache still reuses warm pages.
The sanitizer test checks both mappings with mincore before and after releasing a page.

```text
A retired page left the address space while its neighbor stayed mapped.
cores=1 parallel=16 RPS=3182.24 Recall@10=1.0
cores=1 parallel=100 RPS=3138.37 Recall@10=1.0
cores=4 parallel=16 RPS=6988.56 Recall@10=1.0
cores=4 parallel=100 RPS=6879.74 Recall@10=1.0
strace: Process 431393 attached with 8 threads
strace: Process 431393 detached
strace: Process 431400 detached
strace: Process 431399 detached
strace: Process 431398 detached
strace: Process 431397 detached
strace: Process 431396 detached
strace: Process 431395 detached
strace: Process 431394 detached
% time     seconds  usecs/call     calls    errors syscall
------ ----------- ----------- --------- --------- ----------------
 48.93    0.371606         364      1020           poll
 43.63    0.331318          20     15811       660 futex
  6.60    0.050086       10017         5           restart_syscall
  0.49    0.003736           1      3000           recvfrom
  0.35    0.002624           2      1000           sendmsg
  0.00    0.000037           1        21           munmap
------ ----------- ----------- --------- --------- ----------------
100.00    0.759407          36     20857       660 total
searches=1000 Recall@10=1.0 mmap+munmap=21
```

Per-worker traces recorded the following results twice.

```text
Staggered connections per worker: [4, 4, 4, 4]
Persistent search responses: 1000 active worker mappings: 0 all worker mappings: 0
```

The following indexed uploads used the optimized executable from the same compiler sources.

```text
Indexed upload 1 VmRSS KiB { peak: 42840, retained: 20400 }
Indexed upload 2 VmRSS KiB { peak: 40728, retained: 20420 }
Indexed upload 3 VmRSS KiB { peak: 40716, retained: 20424 }
Indexed upload 4 VmRSS KiB { peak: 40724, retained: 20428 }
Indexed upload 5 VmRSS KiB { peak: 40696, retained: 20428 }
Indexed upload 6 VmRSS KiB { peak: 40716, retained: 20428 }
Indexed upload 7 VmRSS KiB { peak: 40712, retained: 20428 }
Indexed upload 8 VmRSS KiB { peak: 40712, retained: 20428 }
Indexed upload 9 VmRSS KiB { peak: 40732, retained: 20428 }
Indexed upload 10 VmRSS KiB { peak: 40732, retained: 20424 }
```
