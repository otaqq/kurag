# kurag — architecture

How kurag is put together today. Why it is built this way is in [design.md](design.md); how search works inside
(terms, scores, quantization, graphs) is in [search.md](search.md).

## Overview

```mermaid
flowchart LR
  files["files, git, web pages"] --> sync
  sync["kurag-sync<br/>(reads, cuts, sends what changed)"] -->|HTTP, X-API-Key| http
  client["other clients<br/>(LLM proxy, agent, scripts)"] -->|HTTP, X-API-Key| http
  browser["browser"] -->|login| http
  subgraph server["kurag (one binary)"]
    http["routes, auth, UI files"]
    search["search: fan out, fuse, expand"]
    write["write: upsert, delete, kg"]
    ns["namespaces: open, lock"]
  end
  http --> search & write
  search & write -->|embed| emb["embedding API"]
  search & write --> ns
  ns --> sqlite["SQLite, one database per namespace"]
  ns --> mem["8-bit vectors in memory"]
  ns -. "optional" .-> engines["txtai or HelixDB"]
  sync -->|extraction| llm["LLM API"]
```

| Crate | What |
|---|---|
| `kurag-core` | the rules every backend shares: terms (`text.rs`), scores (`score.rs`), namespaces and chunk ids (`ids.rs`), request and answer types (`types.rs`) |
| `kurag` | the server: HTTP API, search, storage, the browser view |
| `kurag-sync` | the client: sources, changes, schedule, OCR, extraction |
| `kurag-contract` (`tests/contract`) | black-box tests of the HTTP API, a stand-in embedding API, and a tool that compares two servers |

In the server:

| File | Does |
|---|---|
| `http.rs`, `ui.rs` | routes, API key, the browser view's login and files |
| `search.rs` | picks namespaces, embeds the query once, asks each namespace, merges |
| `store.rs`, `fts.rs`, `vectors.rs` | a namespace: its database, its full-text index, its 8-bit vectors |
| `backend.rs` | vector indexes (`RemoteIndex`) and graph stores (`GraphStore`) outside the process, filled from the tables |
| `kg.rs`, `sections.rs` | the knowledge graph; sections and their labels for the graph view |
| `embed.rs` | batches texts to the embedding API and checks the answer |
| `sources.rs`, `schedule.rs`, `jobs.rs`, `machines.rs`, `usage.rs`, `metrics.rs` | what kurag-sync reports and the screen changes; which files searches use |

## Requests

Search:

```mermaid
sequenceDiagram
  participant C as Client
  participant S as search
  participant E as embed
  participant N as namespace (x n)
  C->>S: POST /search {query, namespaces, mode, limit, graph}
  S->>S: expand namespaces (children, minus exclude)
  opt vector or hybrid
    S->>E: embed query (once)
  end
  S->>S: tokenize query (text or hybrid)
  par each namespace
    S->>N: nearest k / text match
  end
  S->>S: merge lists, fuse (RRF), top limit
  opt graph > 0
    S->>N: neighbours of the hits
  end
  S-->>C: hits
```

Upsert:

```mermaid
sequenceDiagram
  participant C as Client
  participant W as write
  participant E as embed
  participant N as namespace
  C->>W: POST /upsert {namespace, documents}
  W->>N: which ids are new or changed (text hash)
  W->>E: embed only those (no lock held)
  W->>N: lock; one transaction: chunks, vectors, tokens, similarity edges; reset kg done marks
  N-->>W: count
  W-->>C: {namespace, count}
```

Chunks sent again with the same text keep their vectors (no embedding call). A failed transaction leaves the namespace as it was.

## Storage

```
DATA_DIR/
  server.db        what is not a namespace's: sources and the screen's changes, jobs, schedule
  <namespace>/
    kurag.db       SQLite (WAL): chunks, float16 vectors, full text (FTS5), similarity edges, knowledge graph
```

- `kurag.db` is the truth. The 8-bit vectors in memory and any external index are made from its float16 copies,
  without calling the embedding API.
- One folder per namespace, so a namespace can be copied, backed up or removed on its own.
- A namespace opens on first use and stays open.
- An engine outside (txtai, HelixDB) holds only row ids and vectors, or a copy of the graphs; it can be dropped and
  filled again.

## Concurrency

- One process per `DATA_DIR`.
- One lock per namespace; different namespaces never block each other.
- Embedding calls happen outside the locks.
- Searches over several namespaces run in parallel; the answer waits for the slowest.

## Sync client

```mermaid
flowchart LR
  src["sources.toml<br/>(+ sources.local.toml)"] --> walk["list files<br/>git / dir / shelf / shelves / web<br/>.rag.toml per folder"]
  walk --> stamp{"size and mtime<br/>as last run?<br/>(files.json)"}
  stamp -- same --> skip["not opened"]
  stamp -- changed --> read["read: Markdown, text,<br/>PDF (pdftotext), EPUB<br/>(cache/text)"]
  read --> parts["parts: ## section,<br/>page, chapter"]
  parts --> sha{"sha256 and namespace<br/>as in state.json?"}
  sha -- same --> keep["nothing sent"]
  sha -- changed --> send["/delete <part>#<br/>/upsert chunks"]
  walk --> gone["parts no file gives<br/>any more"] --> del["/delete <part>#"]
```

- **A part** is what the state tracks: a Markdown section, a PDF page, an EPUB chapter, another file as a whole. Its
  chunks have the ids `<source>:<path>#<section>#<n>`, so one prefix delete replaces a part.
- **Changes**: a file with the same size, time and settings is not opened; a part with the same text (sha256) and
  namespace is not sent. Both are kept in the state folder ([configuration.md](configuration.md#state-and-caches---data)).
- **Deletes**: parts no file gives any more are deleted at the end of a source's run. Nothing is deleted as gone after
  a run stopped by `max_minutes`, and a run with errors reads the changed files again next time.
- **Saved often**: the state is saved after every batch of 200 chunks, so a stopped run goes on where it left off.
- **One run at a time**: a second waits up to 30 minutes for the lock.

## Sources: the file and the screen

```mermaid
sequenceDiagram
  participant S as kurag-sync
  participant K as kurag (server.db)
  participant U as browser (/ui#/sources)
  S->>K: PUT /sources (sources.toml + .local, as JSON)
  K-->>S: overrides {name: {key: value | null}}, screen_roots
  S->>S: lay them over the file, then run
  S->>K: POST /asks/take (work: waits for an ask, e.g. the folders inside one)
  S->>K: PUT /sources/<name>/files (after each source of a full run)
  U->>K: GET /ui/sources
  U->>K: PUT /ui/sources/<name> (keys) or DELETE (back to the file)
```

The server keeps its tables in `DATA_DIR/server.db` (a file, so it is never taken for a namespace folder):
`sources_base` (the last sources kurag-sync sent, one row), `source_override` (one JSON object per source name),
`source_files` (per source and file: namespace, status, parts, reason, last read, last seen), `source_reports`
(per source: when it last reported, and whether the report was complete) and `screen_roots` (the roots added on the
screen, with their walls).
Only kurag-sync reads files, so the server cannot check that a folder exists; it checks names, keys, `enabled`,
that a new source has a type kurag-sync reads, and that every folder or file a change names lies under a root (the
same rule kurag-sync applies again: absolute, no `.` or `..`, a root or below one). The roots are the boundary of
what the screen can make kurag-sync read. The screen can add roots, but only under the places kurag-sync reported
(its mounts), and kurag-sync checks that again; the places themselves are set on the machine. kurag-sync applies the changes before its own checks, so a change
that kurag-sync refuses (a namespace across a wall, a bad schedule) fails there, as it would in the file.
serde_json keeps key order (`preserve_order`) on both sides, because a `[source.map]` is read in its order.

A file report lists every file of the source, opened or not, because only a full list tells which files are gone;
each file is one JSON object of about 100-200 bytes (path, namespace, status). "Empty" is decided by the text (blank after reading), or,
for a file not opened again, by its part count in kurag-sync's state.

The TOML export is written in the page (`toToml` in `ui/app.mjs`): strings, numbers, booleans and arrays inline,
an object value as a `[source.<key>]` table, deeper objects as inline tables.

The editor shows text values as text, true/false as a box, and the rest as JSON. Saving the file's own value, or
"Back to TOML", drops that key from the changes, so the changes stay the smallest set.

## Jobs

```mermaid
sequenceDiagram
  participant S as kurag-sync (run, extract)
  participant K as kurag (server.db: jobs)
  participant U as browser (home, jobs)
  S->>K: POST /jobs (kind, source, namespace, by, machine, unit, total)
  loop at most every 10 s
    S->>K: PATCH /jobs/<id> (done, failed)
  end
  S->>K: PATCH /jobs/<id> (state done / stopped / failed, message)
  U->>K: GET /ui/jobs every 5 s, GET /ui/freshness
```

A job is one source of a `kurag-sync run` (unit: files, total: the files after include, exclude and prefer) or one
extraction (unit: chunks, total: the chunks not extracted yet, or the limit). The client sends progress at most
every 10 seconds and never stops its work over a report the server does not take; a job dropped without an end
(the run stopped on an error) is reported as failed. The server keeps the last 10 (time, done) pairs of a job and
gives its rate as the slope between the first and the last, and the expected end as now plus what is left over
that rate. A running job that has not reported for 15 minutes is marked silent. Who started a job comes from the
client (`--by`): `cli` by default, the scheduler's name when a scheduler starts it.

## Schedule

```mermaid
sequenceDiagram
  participant W as kurag-sync work (every minute)
  participant K as kurag (server.db)
  participant U as screen, API, webhook
  U->>K: POST /ui/sources/<name>/run, /sources/<name>/run, /hooks/forgejo (signed)
  W->>K: PUT /sources (file) -> the screen's changes
  W->>W: due? (cron / every / at, runs.json)
  W->>K: POST /work/take -> queued runs
  W->>K: PUT /schedule (last, next per source and of the extraction; alive)
  W->>K: jobs and file reports of each run (by schedule / screen / api / hook)
```

The decision what is due stays in kurag-sync, so an outside timer and the resident
`work` agree, and the server needs no time zone; the server only keeps the queue and shows what `work` reported.
`work` is one process looping: a failed round is logged and the next starts a minute later; a run in progress when
the process stops is cut off like any run (state is saved every batch, the rest goes in next time). Requests are
taken once; a request that fails is not retried by the queue (the schedule, or a new request, runs it again).
Webhook signatures are checked with HMAC-SHA256 written over sha2 (RFC 4231 test vector in the tests).

## Leased machines

```mermaid
sequenceDiagram
  participant X as kurag-sync extract
  participant T as tasukeai
  participant M as leased machine (model server)
  X->>T: POST /spread?job=extract&count=N
  T-->>X: leases (machine, endpoint), why the others were not used
  loop every batch
    X->>M: chat completions (one chunk each, parallel per base)
  end
  loop every renew_seconds (thread)
    X->>T: POST /leases/<id>/renew
    T-->>X: 409: taken back -> no new chunk there
  end
  X->>T: DELETE /leases/<id> (at the end, also on errors)
```

The leased endpoints are one more kind of model server list, read before every batch like `--api-bases-file`, so the
extraction loop is the same for fixed servers, a file and leases. OCR with a vision model leases machines the same way.
kurag-sync itself always runs where it was started; only requests go to the leased machines.

## Browser view

`/ui` is one page (`ui/index.html`) that loads `ui/app.mjs`, written in Preact with htm templates. The files are built
into the binary: no build step, and no request to a CDN. What each page does is in [screen.md](screen.md).

- Pages are addressed by the hash, `#/<page>/<id>`, so the back button and links work. Every path is relative to
  `/ui`, so the view works behind a path prefix.
- The graph page keeps its own DOM: `ui/graph.mjs` exports `mount(el, { namespace, t, choose })` and draws with
  Cytoscape.js.
- The Search page's `POST /ui/search` takes the body of `/search` and runs the same search, not counted as a use of
  the files.
- `GET /ui/settings` only says whether a key or a password is set, and sends URLs without the login and query they may
  carry, so nothing secret reaches the browser.
