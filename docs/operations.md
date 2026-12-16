# kurag — operations: resources, speed, running it

What kurag uses, how fast it answers, and what to watch. The numbers come from [measurements.md](measurements.md); the
formulas are estimates fitted to them, not limits. The settings are in [configuration.md](configuration.md).

## Where the work goes

| Request | Work |
|---|---|
| `/upsert` | one embedding call per `EMBED_BATCH` new or changed texts (unchanged text keeps its vector), a nearest-neighbour search per new chunk for its similarity edges, full-text terms, one SQLite transaction |
| `/search` vector | one embedding call for the query, then a nearest-neighbour search **in every namespace searched**, merged by cosine |
| `/search` text | full-text match and BM25 in every namespace searched; no embedding call |
| `/search` hybrid | both, fused by RRF; cosines of text-only hits from the stored copies |
| `/kg/*` | SQLite only |

The embedding API is the slowest part of adding documents and a fixed cost per vector query (27 ms p50 for one query
through a local proxy to a small model on GPU, as measured). Searching many namespaces costs a search
per namespace: ask for the subtree you need (`"namespaces": ["books.math"]`) rather than everything.

## Memory

| Part | Grows with | About |
|---|---|---|
| kurag, `memory` backend | the vectors of the namespaces opened | one byte per dimension per chunk, plus fixed overhead: 330 MB with 263,000 chunks |
| kurag, `txtai` or `helixdb` backend | the number of open namespaces | 127 MiB with 326,000 chunks in 53 namespaces |
| kurag-txtai | its indexes | one byte per dimension per chunk, plus Python and faiss: 380 MiB with 326,000 chunks |
| HelixDB | its caches | 1.2 GiB with 47,000 chunks |

Estimate for the `memory` backend: `chunks × dims × 1 byte × 1.1 + 100 MB`. For 1 million chunks of 768 dimensions
that is about 950 MB; past a few million, use `txtai` (its IVF and memory-mapped index kinds keep memory down) on
a machine that has the room. Namespaces open on first use and stay open.

Details: [measurements.md](measurements.md#memory).

## Disk

| What | Per chunk (768 dimensions) |
|---|---|
| kurag's data folder: text, full-text index, float16 vectors, edges, knowledge graph | 5.5–6 KB with typical 1,000–1,500-character chunks |
| kurag-txtai's indexes | 0.8 KB |
| kurag-sync's caches: extracted PDF and EPUB text, git trees, web pages | the source text |

SQLite files do not shrink when chunks are deleted; the space is reused by later upserts.

## Search latency

With 326,000 chunks in 53 namespaces on 4 vCPU: about 30 ms in one small namespace and 450 ms over all of them
(hybrid, median), most of the first being the embedding of the query. Tables by scope and mode:
[measurements.md](measurements.md#search-latency). `graph: n` adds milliseconds, `kg: n` tens of milliseconds.

## Adding documents

- Throughput is set by the embedding API: kurag sends `EMBED_BATCH` texts per request and does the rest in the
  same request's transaction. Sending a chunk again with the same text costs no embedding.
- Each new chunk is linked to its `EDGE_NEIGHBOURS` nearest chunks, a vector search per chunk inside the namespace:
  noticeable on large namespaces and with external indexes. Lower `EDGE_NEIGHBOURS` for bulk loads if similarity
  edges (graph expansion, the graph view) matter less.
- kurag-sync sends at most 200 chunks per request and saves its state after each, so a stopped run goes on where it
  left off. Reading about 1,100 files again (no changes, text from the cache) takes about 3 minutes.
- Filling an external index from the stored vectors (after `/rebuild`, a new txtai, a copied data folder) needs no
  embedding: 3 s for 47,000 vectors into txtai, 14 s for 326,000; 50 s for 47,000 into HelixDB.

## CPU

Idle when nothing is asked. A search uses one core per request for the namespaces it touches; requests run in
parallel on a blocking pool, and each namespace is locked while it is searched or written (writes to one namespace
wait for each other; different namespaces do not). Upserts spend most CPU on edges and full-text terms.

## Watching it

- `GET /health` (no key): `{"ok": true, "namespaces": [...]}`; `kurag health` inside the container. The image and
  the chart use it.
- `GET /namespaces`: chunk counts; `kurag-sync status` adds what the client has sent.
- Logs (stderr): one line at start (address, data folder, backends) and errors that stop it. Failed requests are
  answered with their reason (`{"detail": ...}`) rather than logged; a proxy in front gives a request log.
- `GET /metrics` (no key, Prometheus text format): whether the scheduled work runs; see below. Container metrics
  (memory, CPU) and the request latency of a proxy in front cover the rest.

### Metrics and alerts

A process that has stopped cannot say so, so the judgement belongs to the monitoring system that scrapes kurag.

| Metric | Labels | Value |
|---|---|---|
| `kurag_worker_last_report_timestamp_seconds` | | when `kurag-sync work` last reported (every minute) |
| `kurag_schedule_last_run_timestamp_seconds` | `kind`, `name` | when a source (`sync`) or the extraction (`extract`, name `all`) last started |
| `kurag_schedule_next_run_timestamp_seconds` | `kind`, `name` | when it is due next; while it is due and waits, the time of the last report |
| `kurag_job_last_ok` | `kind`, `name` | 0 when the last ended job of a source or an extracted namespace failed, else 1 (`stopped` by its time limit is not a failure) |
| `kurag_job_last_end_timestamp_seconds` | `kind`, `name` | when that job ended |
| `kurag_job_last_failed_items` | `kind`, `name` | files or chunks that failed in it |
| `kurag_jobs_running`, `kurag_jobs_silent` | | jobs running, and those of them without a report for 15 minutes |

Only the sources and namespaces in the worker's last report are shown, so one taken out of the sources file does not
stay as a failure. The names of sources and namespaces are readable without the key (as the namespaces are in
`/health`); keep the route behind the proxy when that matters.

Rules to start from:

```yaml
- alert: WorkerSilent
  expr: time() - kurag_worker_last_report_timestamp_seconds > 600
- alert: JobLate        # due all the time for two hours, and not run
  expr: kurag_schedule_next_run_timestamp_seconds - time() < 180
  for: 2h
- alert: JobFailed
  expr: kurag_job_last_ok == 0
```

## When something is wrong

| Symptom | Likely cause |
|---|---|
| 401 on every request | wrong `X-API-Key`, or `API_KEY` changed without updating the clients |
| 502 on upsert or vector search | the embedding API is down or slow (search in `text` mode still works) |
| 400 "vectors of N dimensions, the namespace has M" | the embedding model changed; one namespace holds one model's vectors |
| the first searches after a restart are slow | namespaces open (and an external index is checked or filled) on first use |
| vector search slower than expected | the query searches many namespaces: narrow `namespaces` |
| hits from a deleted file | the sync client has not run since (deletes go with its next run), or the file is still matched by another source |
| kurag-sync sends everything again | its `state/` was lost, the source was renamed, or `[text]` changed |
| kurag-sync reads every file again | `state/files.json` was deleted or the files' times changed (a copy without preserving them) |
