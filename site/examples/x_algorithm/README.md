# X Algorithm Feed Ranker (`examples/x_algorithm`)

Clean-room PRPL port of the candidate-retrieval, filtering, 22-head weighted scoring, and author-diversity pipeline. Based on [`xai-org/x-algorithm`](https://github.com/xai-org/x-algorithm) (commit `303c941`, Apache License 2.0).

> **Attribution & Non-Endorsement:** Derived from the open-source algorithm specification in `xai-org/x-algorithm` (Apache 2.0). This example and benchmark are independent and are not affiliated with, sponsored by, or endorsed by X Corp. or xAI.

## Run, Test & Prove

```bash
prpl test examples/x_algorithm/feed_test.prpl
prpl prove examples/x_algorithm/store.prpl
prpl build --release examples/x_algorithm/main.prpl -o /tmp/x_algo
/tmp/x_algo 1000000 1000 1798440416 0 1   # 1 thread  (508 feeds/s, checksum -2411715522037696261)
/tmp/x_algo 1000000 1000 1798440416 0 8   # 8 threads (2,976 feeds/s, checksum -2411715522037696261)
```
