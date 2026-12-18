# Search vectors with PRPL

## About This Example

`prpl-vectordb` is a zero-GC vector search engine written in [PRPL](https://prpl.sndv.xyz/). It shows bounded arenas (`mem.limit`), SIMD distances, and `cap` concurrency.

### Compatibility & Trademarks
- **API Compatibility:** This engine implements a subset of the Qdrant REST API. Test it directly with official `qdrant-client` SDKs.
- **Independence:** This is an independent PRPL showcase. It has no affiliation with or endorsement by Qdrant Solutions GmbH. "Qdrant" is a trademark of Qdrant Solutions GmbH.
- **License:** Source code uses the MIT License. This repository includes no Qdrant `.proto` or OpenAPI files.

**Transport scope.** This example serves REST only. Set `prefer_grpc=False` in the Python client.
It includes no Qdrant protocol or OpenAPI files. The conditional license note above does not apply.

## Run locally

The demo finds three nearby vectors. Each row represents one point. Row numbers start at zero.

Run these commands from this directory.

```sh
prpl run --vm demo/main.prpl
prpl test kernel/hnsw_sq8.prpl
prpl prove kernel/hnsw_sq8.prpl
prpl check server/mini_qdrant_server.prpl
prpl build --optimize server/mini_qdrant_server.prpl -o vector-server
./vector-server --port 6333
```

Change the first coordinate in the query from 1.0 to -1.0. Row zero should then rank first.
Compare the visited rows with the final three rows. A search can visit the same row on several levels.

The graph uses integer codes from -127 through 127.
Each new point keeps a two-way link to an older point. This keeps isolated points reachable when neighbors change.
The graph counts these links toward the configured degree. A narrow search can still miss a neighbor.
The server samples the first batch to set a shared scale. Larger values saturate.
It samples one coordinate per interval. This avoids skipping the same columns across many vectors.
Choose a representative first batch. Use exact mode when you need every distance.
Native Boards pack signed codes into one byte each. The VM uses PRPL integers.
The server reranks candidates using their original coordinates. By default it checks twice the requested result count.
By default, points tied at the cutoff also get exact scores. Explicit oversampling limits the candidate count.
Set params.quantization.oversampling between 1 and 64 to adjust this count.
Exact mode scores every point.
The proof covers only the integer clamp.

## Choose how a board stores values

See `server/segments.prpl` for the graph and point tables. See `server/storage.prpl` for field metadata.

- `board.open({ storage: "exclusive" })` uses slots for dense integer keys. Graphs use this mode for local rows.
- `board.open({ storage: "cow" })` keeps old point values available when a writer replaces a shared value.
- `board.open({ storage: "dedup" })` shares repeated text values within one board. Deleting the last reference frees its slot.

A text argument still names a board. For example, `board.open("cow")` uses the default storage policy.
The current VM can exceed its step budget on large uploads. Keep production data out of this example.

## Try a local collection

By default, the server keeps collections in memory. Stopping that process discards every collection.
It accepts 8 collections and up to 1,024 points per request. Send multiple batches to grow a collection.
The server assigns each identifier a stable row. Changed vectors reconnect that row. Payload-only updates keep its links.
Use UUIDs or unsigned integers through 18446744073709551615. Use a client that preserves large integers.
Without a key file, anyone on this machine can use the in-memory server.
Native requests can keep memory. Use disposable synthetic inputs.

```sh
base=http://127.0.0.1:6333/collections/demo
curl -X PUT "$base" -d '{"vectors":{"size":5,"distance":"Dot"}}'
curl -X PUT "$base/points" -d '{"points":[{"id":7,"vector":[0.5,0.5,0.5,0.5,0.5]}]}'
curl "$base/points/search" -d '{"vector":[0.5,0.5,0.5,0.5,0.5],"limit":1}'
```

Expect point 7 with score 1.25. Try the wrong vector length to see a validation error.

## Follow an upload

Use `PUT /collections/demo/points?wait=false` to store points before the graph finishes.
The native server builds links in small groups. It uses the original vectors to search pending points.
Read `GET /collections/demo` to compare `points_count` with `indexed_vectors_count`.
Yellow means construction continues. Wait for green before measuring graph speed.
Use `wait=true` with a storage directory when you need durable writes.
The server writes the journal before replying. New points may still await indexing after that reply.
An in-memory process loses all its points when it stops.

## Stream JSON to a handler

Argument four configures the request limit and decoder.

```prpl
http.serve("127.0.0.1:6333", handle_request, 0, { max_body_bytes: 32<MB>, stream_json: true })
```

The default body limit is 1 MiB. The server checks the enclosing memory limits before reading the body.
Use a Content-Length header. Native HTTP connections support repeated requests. Transfer encoding is unsupported.
The decoder reads at most 256 KiB per window. Set stream_chunk_bytes to reduce the window.
Each raw scalar must fit within 256 KiB. Decoded records and validation copies need more memory.
The handler receives a decoded value. Apply the schema with the as operator before changing state.
Without stream_json the handler receives text.

## Replay the graph search

Run `prpl run --vm replay/main.prpl` to print the visits from the animation.
Each output line describes one layer. The last line gives the nearest rows.
The example uses 48 points with seven coordinates. The query equals row 32.
Start at row 7 on layer two. Row 30 leads to layer one.
Row 32 leads to the base layer. Six candidates remain before the final distance calculation.
The program checks each visit against the normal search function. It stops if the two traces differ.

## Recover local writes

Use a private directory on a local Linux file system. Run one server per directory.
Create a new directory once. Never reset the head of an existing journal.

```sh
mkdir -m 700 vector-state && printf 0 > vector-state/head
(umask 077 && openssl rand -hex 32 > vector.key)
./vector-server --port 6333 --storage vector-state --api-key-file vector.key
```

Keep the key file outside the storage directory. Send its contents in the api-key header.
The server rejects missing, invalid and duplicate keys before reading the body.
The example uses plain HTTP on loopback. Keep the directory private and free of symlinks.

Append `?wait=true` to an upload or point deletion. The default memory mode rejects this option.
Storage mode saves each change before replying. Restart using the same directory to replay the journal.
Each entry contains the request body and route. The journal stores payloads without encryption and grows with each change.
Deletion removes a point from results. Previous versions remain until you drop the collection.
Dropping a collection removes its journal segments. Startup finishes interrupted cleanup. Keep production data out of this example.

## Find points by payload

Run these commands after creating the demo collection above.

```sh
curl -X PUT "$base/index" -d '{"field_name":"city","field_schema":"keyword"}'
curl -X PUT "$base/points" -d '{"points":[{"id":8,"vector":[0.1,0.2,0.3,0.4,0.5],"payload":{"city":"Riga"}}]}'
curl "$base/points/query" -d '{"query":[0.1,0.2,0.3,0.4,0.5],"filter":{"must":[{"key":"city","match":{"value":"Riga"}}]}}'
```

Expect only point 8. Use a keyword index for names and integer or float indexes for ranges.
All must conditions apply. At least one should condition must match when present. Any must_not match excludes the point.
The planner scores small selections exactly. Larger selections use graph links through both matching and excluded rows.
The cutoff uses the number of matching rows. A request can force exact scoring.

Set scalar quantization to int8 with always_ram enabled. The first batch determines the clipping range for later queries.
The server samples up to 4,096 coordinates and uses the requested quantile of their absolute values.

## Read or change points

Run these commands against the in-memory demo above.

```sh
curl "$base/points/7"
curl "$base/points" -d '{"ids":[7,8],"with_vector":true}'
curl "$base/points/scroll" -d '{"limit":1}'
curl "$base/points/count" -d '{"exact":true}'
curl "$base/points/payload" -d '{"points":[7],"payload":{"city":"Riga","reviewed":true}}'
curl "$base/points/payload/delete" -d '{"points":[7],"keys":["reviewed"]}'
curl -X PUT "$base/points/payload" -d '{"points":[7],"payload":{"city":"Sofia"}}'
curl "$base/points/payload/clear" -d '{"points":[7]}'
curl "$base/points/delete" -d '{"points":[7]}'
curl -X DELETE "$base/index/city"
```

Pass next_page_offset as the next scroll offset. Stop when the server returns null.
POST merges payload fields. PUT replaces all fields. Select points with either an ID list or a filter.

## Back up a private server

Start the storage server above. Use an existing collection called records.
These commands save a local copy and check its SHA-256 digest.
Keep the digest separately. Anyone who can replace both files can change the backup.

```sh
umask 077
base=http://127.0.0.1:6333/collections/records
auth() { printf 'api-key: %s\n' "$(cat vector.key)" | curl -fsS -H @- "$@"; }
auth -X POST "$base/snapshots" > metadata.json
name=$(jq -er .result.name metadata.json)
digest=$(jq -er .result.checksum metadata.json)
auth "$base/snapshots/$name" -o saved.snapshot
printf '%s  saved.snapshot\n' "$digest" | sha256sum --check
```

The next command replaces the collection. Run it only on a disposable recovery server.
The multipart body must fit the server's 32 MiB request limit.
For larger archives, copy the file into the private storage directory and use local recovery.

```sh
auth -F snapshot=@saved.snapshot "$base/snapshots/upload?priority=snapshot&checksum=$digest"
auth "$base/points/count" -d '{"exact":true}'
```

For local recovery, send PUT to the collection's snapshots/recover route.
Supply location, priority and checksum in JSON. Use file:// followed by the configured storage directory and filename.
Only use trusted PRPL archives. This format stores journal operations and differs from Qdrant's binary format.
Snapshots keep historical payloads after updates and deletes. Delete obsolete backups separately.

Use POST /snapshots for a full backup. Download it from /snapshots/{name} and check its digest.
Stop the old process before starting the replacement on the same port.
Use a new empty directory. Keep the original data until you verify the recovered rows and indexes.

```sh
mkdir -m 700 recovered
./vector-server --port 6333 --storage recovered --storage-snapshot node.snapshot --api-key-file vector.key
```

## Configure local storage and search

Pass the settings file last. Keep the same settings when comparing runs.

```sh
./vector-server --port 6333 --config config.json
```

The example uses four segments. Each segment owns its points and graph.
Rows 0, 4 and 8 share the first segment. Search merges segment results before exact scoring.
The server uses the original row number to break ties.

| Setting | Meaning | Allowed values |
| --- | --- | --- |
| `memory_bytes` | Server memory budget | 67108864 to 25000000000 |
| `body_bytes` | Largest HTTP request body | 262144 to 33554432 |
| `segment_count` | Independent graphs per collection | 1 to 8 |
| `rows_per_segment` | Rows per background indexing group in each segment | 1 to 64 |
| `queue_depth` | Maximum pending groups copied per segment and worker dispatch | 1 to 8 |

Enable stage timing for a separate diagnostic run.

```sh
PRPL_OTEL_MODE=file PRPL_OTEL_OUT=stages.jsonl ./vector-server --port 6333 --config config.json
```

Choose a new file each time. The server appends one JSON record per span.
Handler time excludes HTTP decoding. Nested spans overlap, so their durations do not add up to elapsed time.
