# kurag — HTTP API (version 1)

Every route but `/health`, `/metrics`, `/hooks/forgejo` (signed instead) and the browser view under `/ui` (its own login) needs
the header
`X-API-Key: <API_KEY>`. Bodies are JSON (`Content-Type: application/json`). How the scores are made is in
[search.md](search.md); the settings are in [configuration.md](configuration.md).

| Route | Does |
|---|---|
| `GET /health` | liveness, and the namespaces on disk |
| `GET /metrics` | whether the scheduled work runs, for Prometheus ([operations.md](operations.md#metrics-and-alerts)) |
| `GET /namespaces` | chunks per namespace |
| `POST /upsert` | add or replace chunks (embeds new text) |
| `POST /delete` | delete chunks by id prefix |
| `POST /search` | vector, text or hybrid search, with graph expansion and the knowledge graph |
| `POST /kg/upsert` | add entities, relations and mentions; mark chunks extracted |
| `POST /kg/todo` | chunks not extracted yet |
| `POST /chunks` | a namespace's chunks page by page, in the order they were stored |
| `POST /kg/delete` | delete what was learned from chunks, by id prefix |
| `POST /kg/search` | entities named in a query and the relations around them |
| `POST /rebuild` | rebuild the vector index of one or all namespaces |
| `GET /sources` | the sources: kurag-sync's file, the changes made on the screen, the two laid over each other |
| `PUT /sources` | kurag-sync sends its sources file; the answer is the same as `GET /sources` |
| `PUT /sources/<name>` | replace the screen's changes to one source |
| `DELETE /sources/<name>` | drop the screen's changes to one source (back to the file) |
| `PUT /sources/<name>/files` | kurag-sync reports what each file of a source gave in a run |
| `GET /sources/<name>/files` | a source's files as last reported, failed and empty first |
| `POST /jobs` | a client reports that a job starts |
| `PATCH /jobs/<id>` | its progress and its end |
| `GET /jobs` | running jobs and the newest ended ones, with rate and expected end |
| `GET /freshness` | per namespace: files, when last checked and read, the dates of its files |
| `POST /sources/<name>/run` | queue one run of a source now (taken by `kurag-sync work`) |
| `POST /extract/run` | run the knowledge-graph extraction once, now |
| `POST /work/take` | `kurag-sync work` takes the queued runs |
| `PUT /schedule`, `GET /schedule` | `kurag-sync work` reports each source's last and next run; read them |
| `POST /asks/take`, `PUT /asks/<id>` | `kurag-sync work` takes the screen's asks (look at a URL, preview a draft source) and answers them |
| `POST /hooks/forgejo` | a push webhook (no API key: signed with `HOOK_SECRET`) queues the git sources of that repository |

## Namespaces and ids

A **namespace** is one index (one folder with one SQLite database). Names are lower-case dot paths:
`^[a-z][a-z0-9-]*(\.[a-z0-9][a-z0-9-]*)*$`, e.g. `books.math.algebra`. Searching `books` covers `books` and every
namespace under it (`books.math`, `books.math.algebra`, ...); `exclude` removes namespaces the same way. A namespace
is created by its first upsert and removed when a delete leaves it empty.

A **chunk id** is chosen by the client. kurag-sync uses `<source>:<path>#<section>#<n>`, so that every chunk of a
file (`<source>:<path>#`) or of a section (`<source>:<path>#<section>#`) can be deleted by one prefix. Ids are
compared as UTF-8 bytes; any string works, the prefix rule is what matters.

## GET /health

```json
{"ok": true, "namespaces": ["books.math", "notes"]}
```

No key needed. `kurag health` (the binary) asks this route on its own port; the image uses it as health check.

## GET /namespaces

```json
{"books.math": 26547, "notes": 272}
```

## POST /upsert

```json
{"namespace": "notes",
 "documents": [{"id": "notes:a.md#Intro#0", "text": "...", "source": "a.md"}]}
```

Answer: `{"namespace": "notes", "count": 273}` (chunks in the namespace afterwards).

- A chunk with an existing id is replaced. Text that did not change keeps its stored vector (no embedding call);
  only new or changed text is sent to the embedding API, in batches of `EMBED_BATCH`.
- Each new chunk gets similarity edges to its `EDGE_NEIGHBOURS` nearest chunks with a cosine of at least
  `EDGE_MIN` (search.md, "Similarity graph").
- An empty `documents` list only reports the count.
- `source` is free text shown with hits (a path, a URL).
- A replaced chunk gets a new row id: the knowledge graph treats it as not extracted again.

## POST /delete

```json
{"namespace": "notes", "prefix": "notes:a.md#"}
{"namespace": "notes", "prefixes": ["notes:a.md#", "notes:b.md#"]}
```

Answer: `{"namespace": "notes", "deleted": 12}`, plus `"removed": true` when the namespace became empty and was
removed. Deletes reach the chunk, its vector, its full-text entry, its edges and its knowledge-graph mentions. An
empty prefix deletes nothing (use a real prefix to delete everything of a source).

## POST /search

```json
{"query": "where are chunks stored?",
 "namespaces": ["notes"], "exclude": ["notes.private"],
 "mode": "hybrid", "limit": 5, "graph": 2, "min_weight": 0.75, "kg": 0}
```

| Field | Default | Range | Meaning |
|---|---|---|---|
| `query` | (required) | | the question |
| `namespaces` | all | | namespaces to search, each with everything under it |
| `exclude` | none | | namespaces (and everything under them) to leave out |
| `mode` | `vector` | `vector`, `text`, `hybrid` | which search |
| `limit` | 5 | 1..1000 | hits to return (before graph expansion) |
| `graph` | 0 | 0..100 | add up to this many chunks linked to the hits by similarity edges |
| `min_weight` | 0.75 | | only follow edges at least this similar |
| `kg` | 0 | 0..3 (hybrid only) | walk this many steps of the knowledge graph from the entities named in the query |
| `count` | true | | count the files returned as used (`GET /unused`); send `false` for evaluations and measurements |

Answer: a list of hits, best first.

```json
[{"namespace": "notes", "id": "notes:a.md#Intro#0", "source": "a.md", "text": "...",
  "score": 0.0328, "vector_score": 0.71, "text_score": 1.0002},
 {"namespace": "notes", "id": "notes:b.md#Setup#1", "source": "b.md", "text": "...",
  "score": 0.62, "via": "notes:a.md#Intro#0"}]
```

- `score`: in `vector` mode the cosine similarity; in `text` mode coverage plus BM25 / 10000 (the share of query
  terms found decides first); in `hybrid` mode the reciprocal rank fusion score (search.md).
- `vector_score`, `text_score`: in `hybrid` mode, the two scores the fusion started from (`vector_score` is computed
  also for hits only the text search found).
- `via`: a chunk added by graph expansion, and the hit it is linked to.
- Hits of several namespaces are merged by score; all namespaces use the same embedding model, so cosines compare.
- A query that finds nothing returns `[]`; asking for namespaces that do not exist is not an error.

## GET /unused

Which files searches do not use, as candidates to drop when shelves grow. Every `/search` (unless `count: false`)
counts, per namespace and file (`<source>:<path>`, a chunk id up to its first `#`), how often the file's chunks
were returned and when last; the counts gather in memory and are written to the namespace's `hits` table once a
minute and when the server stops (a crash loses at most that minute). Counting begins with the first search
written (`since`); only `/search` counts, not the browser view.

`GET /unused?namespace=notes&source=docs&days=90&limit=100`: all optional. `days` lists the files not returned for
that many days; without it, the files never returned since counting began. `limit` caps the files listed per
namespace and source (all are counted). Answer:

```json
{"cutoff": 1796887900.0,
 "namespaces": [{"namespace": "notes", "source": "docs", "since": 1796880000.0, "files": 9, "unused": 7,
   "list": [{"file": "docs:a.md", "hits": 0, "last": null}, {"file": "docs:b.md", "hits": 3, "last": 1796000000.0}]}]}
```

Never returned files come first, then the longest unreturned. `cutoff` is null without `days`. Measured on 84
namespaces (460,000 chunks, 4,990 files): all of them 14 s the first time (opening the namespaces, reading from
disk), 0.6 s after that; one source of most of them 0.6 s. The sources page of
the browser view shows the same list for one source (`/ui/unused`).

## POST /kg/upsert

What an extractor found in some chunks:

```json
{"namespace": "notes",
 "entities": [{"name": "kurag", "type": "software", "description": "a retrieval server"}],
 "relations": [{"source": "kurag", "target": "SQLite", "type": "uses", "description": "...", "weight": 1.0,
                "chunk": "notes:a.md#Intro#0"}],
 "mentions": [{"entity": "kurag", "chunk": "notes:a.md#Intro#0"}],
 "done": ["notes:a.md#Intro#0"]}
```

Answer: `{"namespace": "notes", "entities": 120, "relations": 300, "mentions": 410, "done": 57}` (totals).

- `done`: the chunks this is the whole extraction of. What was learned from them before is replaced, and they
  leave the to-do list. Chunks with nothing to learn are sent in `done` with no entities.
- A relation's `chunk` is where it was learned: deleting that chunk deletes the relation. Entities no relation or
  mention refers to any more are removed.
- Entity names are matched exactly (case and width as given). A non-empty `type` or `description` sent again
  replaces the stored one; an empty one keeps it.

## POST /kg/todo

```json
{"namespace": "notes", "limit": 10}
```

Answer: `{"namespace": "notes", "chunks": [{"id": "...", "source": "...", "text": "..."}], "remaining": 9616}`.
`limit` 1..1000. A namespace that does not exist is 404.

## POST /chunks

```json
{"namespace": "notes", "after": 0, "limit": 100}
```

Answer: `{"namespace": "notes", "chunks": [{"vid": 1, "id": "...", "source": "...", "text": "..."}], "next": 1,
"total": 9616}`. The chunks in the order they were stored, after `after` (the `next` of the page before, 0 for the first);
`next` is null when none is left. `limit` 1..10000. A namespace that does not exist is 404. For reading a shelf's text
as a whole, e.g. as a corpus to train a model on.

## POST /kg/delete

`{"namespace": "notes", "prefix": "notes:a.md#"}` (or `prefixes`). Deletes relations and mentions learned from those
chunks and the entities left without any. Answer: `{"namespace": ..., "relations": n, "mentions": n, "entities": n}`.

## POST /kg/search

```json
{"query": "what does kurag use?", "namespaces": ["notes"], "limit": 10, "depth": 1}
```

`limit` 1..200 entities found from the query (same name first, then full text on names and descriptions), `depth`
0..3 steps of relations around them. Answer: `{"entities": [{"namespace", "name", "type", "description",
"chunks"}], "relations": [{"namespace", "source", "target", "type", "description", "weight", "chunks"}]}`, with
`chunks` the ids an entity is mentioned in (up to 20) or a relation was learned from.

## POST /rebuild

`{"namespace": "notes"}`, or `{}` for every namespace. Learns the 8-bit vector ranges again and refills an external
vector index (txtai, HelixDB) from the stored float16 vectors; no embedding calls. Answer: `{"notes": 273}`
(vectors per namespace). Needed only after a large change of content. With the in-memory index kurag learns the
ranges again by itself when a namespace's vector count has doubled; an external index is refilled when it differs
from the database (after a failed write, or a count that does not match).

## Sources

kurag-sync reads the sources file; the server never reads files. The screen's changes to the sources are kept on
the server (`DATA_DIR/server.db`) and laid over the file by kurag-sync (configuration.md, "Sources on the screen").

`PUT /sources` (kurag-sync, on every `run`, `status` and `shelves`): `{"sources": [{"name": "docs", "type": "dir",
...}], "walls": ["private"]}`, the sources of the file (with `<name>.local.toml`) as JSON. Every source needs a
`name` of letters, digits, `_ . -`. It also carries `"tasukeai": [{"url", "job"}]`, the file's leases (no keys),
from which the home page knows which tasukeai to show (configuration.md, "Machines on the home page"). The server
keeps the last one sent (the base) and answers as `GET /sources`.

`GET /sources`:

```json
{"base_at": 1796775662.9, "walls": ["private"],
 "overrides": {"docs": {"enabled": false, "cron": null, "every": 7200}},
 "sources": [{"name": "docs", "in_toml": true, "changed": true, "at": 1796775662.8, "wall": null,
              "values": {"name": "docs", "type": "dir", "path": "/d", "enabled": false, "every": 7200},
              "keys": [{"key": "path", "value": "/d", "toml": "/d", "from": "toml"},
                       {"key": "cron", "value": null, "toml": "0 3 * * *", "from": "removed"},
                       {"key": "enabled", "value": false, "toml": null, "from": "screen"}, ...]}]}
```

`overrides` is what kurag-sync lays over its file: per source, a value sets a key and `null` removes it. A name
the file does not have is a source added on the screen; it comes after the file's sources. `sources` is for the
screen: each source's merged `values`, and per key its value, the file's value and where it comes from (`toml`,
`screen`, `removed`). `wall` is the wall the source sends behind (the first segment of its `namespace`, of a
`map` namespace or of its `prefix`, when that is in `walls`).

`PUT /sources/<name>` replaces the changes to one source with an object of keys (`{}` is the same as `DELETE`).
`name` cannot be set; `enabled` is true, false or null; a source that is not in the file needs a `type`
(`git`, `dir`, `shelf`, `shelves`); `path`, the folders of `map` and the keys of `folders` and `files` must be
absolute, without `.` or `..`, and under a root (`roots` in `PUT /sources`: `[{"path", "wall"}]`, or one added on
the screen). Answers as `GET /sources`, which also gives `roots` (each with `from`: `file` or `screen`),
`screen_roots` (those added on the screen, which kurag-sync lays over its file's) and `places` (what kurag-sync can
see, as it sent them in `PUT /sources`).

A source as TOML (only behind the page's login): `GET /ui/sources/<name>/toml` gives `{"toml"}`, the source as a
`[[source]]` block as the screen shows it; `PUT` with `{"toml"}` (one `[[source]]` block, or its keys alone; `name`
cannot change) keeps the keys that differ from the file's as the changes to that source, a file's key left out as
`null`, and answers as `GET /sources` (422 with the parser's message and position when it does not parse).

Roots on the screen (only behind the page's login): `POST /ui/roots` `{"path", "wall"}` adds one (`wall` a name of
`walls` or null), `DELETE /ui/roots` `{"path"}` removes one added there; both answer as `GET /sources`, or 422 with
why: not under a place, under a root already, a folder holding a walled root without its wall, an unknown wall, or
(removing) a source changed on the screen still names a folder under it.

`PUT /sources/<name>/files` (kurag-sync, after each source of a full run, not with `--namespace` or `--dry-run`):
`{"complete": true, "files": [{"path": "a.pdf", "namespace": "it.docs", "status": "empty", "parts": 0, "reason":
"...", "opened": true}]}`. `status` is `ok` (gave parts), `empty` (no text: a scan, an empty file), `failed` (not
read) or `skipped` (in no namespace folder of a shelf source). A file that was `opened` gets a new read time; the
others keep theirs. `complete` is false when `max_minutes` stopped the source: files not reached keep their last
state; a complete report drops the files it no longer lists. Answer: `{"files": 3}`.

`GET /sources/<name>/files?status=empty&q=part&offset=0&limit=100` (limit 1..1000): `{"total": 12, "files":
[{"path", "namespace", "status", "parts", "reason", "read_at", "seen_at"}]}`, failed first, then empty, skipped,
ok, by path; `q` is a part of the path. `GET /sources` gives per source `files` (counts by status) and `report`
(`{"at", "complete"}` of the last report).

## Jobs

A client tells the server what it is doing, for the dashboard (kurag-sync does for `run` and `extract`).

`POST /jobs`: `{"kind": "sync", "source": "docs", "namespace": "it.docs", "by": "cli", "machine": "host",
"endpoints": ["http://gpu:11434/v1"], "unit": "files", "total": 120}`; only `kind` (lower-case letters and `-`) is
required. Answer: `{"id": 7}`.

`PATCH /jobs/<id>`: any of `{"done": 40, "total": 120, "failed": 1, "state": "running", "message": "...",
"endpoints": [...]}`; `state` is `running`, `done`, `failed` or `stopped` (the last three end the job). 404 for an
unknown id.

`GET /jobs?limit=50` (1..500): `{"now": 1796784610.7, "running": [...], "recent": [...]}`, every running job and
the newest ended ones. Each job has the fields above plus `started_at`, `updated_at`, `ended_at`, `rate` (units a
second over the last 10 reports), `eta` (the expected end, from that rate) and `silent` (running, but no report for
15 minutes: its client may have died). The server keeps the newest 500 ended jobs.

`GET /freshness`: `{"namespaces": [{"namespace", "files", "seen_at", "read_at", "oldest", "newest", "empty",
"failed"}]}` from the file reports (`PUT /sources/<name>/files`, whose files may carry `mtime`): when kurag-sync last
saw and last read a file of the namespace, and the oldest and newest modification time of its files.

## Schedule

Whether a source is due is decided by kurag-sync (configuration.md, "The schedule"); the server keeps the queue of
runs asked for and what `kurag-sync work` last reported.

`POST /sources/<name>/run`, body `{"minutes": 3}` or none: queue one run (404 for a source neither the file nor the
screen has). A run already waiting for that source is not doubled. Answer: `{"queued": true}`.

`POST /work/take` (`kurag-sync work`, every minute): `{"requests": [{"source", "by", "minutes", "at"}]}`, the waiting
runs, now taken. `by` is `api`, `screen` or `hook`; the source `@extract` is the extraction.

`POST /extract/run`, the same body and answer: queue one run of the knowledge-graph extraction (404 when the sources
file has no `[extract]`, or `kurag-sync work` has never reported one). Asked while one is running, it is dropped.

`PUT /schedule` (`kurag-sync work`, every minute): `{"machine": "host", "sources": {"docs": {"last": 1796784000.0,
"next": 1796787600.0}, "off": {"last": null, "next": null, "off": true}}, "extract": {"cron": "0 3 * * *", "minutes": 50,
"namespaces": ["docs"], "last": null, "next": 1796839200.0}}` (`extract` only when the sources file has `[extract]`;
`cron`, `every` and `at` as the file has them). `GET /schedule`: `{"worker": {"machine",
"at", "alive"} | null, "sources": {name: {"last", "next", "queued"}}, "extract": {..., "queued"} | null}`; the worker is alive while it reported in the
last 3 minutes. `GET /sources` gives each source's `schedule` and the `worker` too.

`POST /hooks/forgejo`, no API key: a push webhook of Forgejo, Gitea or GitHub, its body signed with `HOOK_SECRET`
(HMAC-SHA256, hex, in `X-Forgejo-Signature`, `X-Gitea-Signature` or `X-Hub-Signature-256: sha256=...`). Every git
source (not turned off) whose `url` is the repository's clone or web URL (compared without `.git`, `/` and case) is
queued, started by `hook`. Answer: `{"queued": ["docs-repo"]}`; 401 for a bad signature, 404 without
`HOOK_SECRET`.

## Asks

Questions from the screen that need kurag-sync's reach: the server does not fetch pages or read folders itself.
The screen asks (`POST /ui/asks`, body `{"kind": "look", "url": "https://..."}`, `{"kind": "preview", "source":
{...}}` or `{"kind": "folders", "path": "/srv/docs"}`, answer `{"id"}`) and reads the answer (`GET /ui/asks/<id>`: `{"id", "kind", "state", "answer"}`, state
`waiting`, `taken`, `answered`, or `unanswered` when no worker took it or answered within 2 minutes).

`POST /asks/take` (`kurag-sync work`, in a loop beside its runs): `{"asks": [{"id", "kind", ...}], "roots": [...]}`,
the asks now taken and the roots added on the screen. When none waits, the answer waits up to 25 seconds for one, so
an ask is answered at once without kurag-sync asking every second.
`PUT /asks/<id>`: the answer, any JSON (`{"error": "..."}` when it could not be answered); 404 for an unknown id.

- `look`: `{"url", "final_url", "status", "content_type", "is": "page" | "feed" | "sitemap" | "pdf", "title",
  "robots_allowed", "crawl_delay", "feeds": [{"url", "title", "items", "sample"}], "sitemaps": [{"url", "index",
  "entries", "sample"}], "links": {"count", "urls"}, "render"}`: the feeds the page names (or the URL is), the
  sitemaps of robots.txt or `/sitemap.xml`, and up to 200 links to the same host. `render` (a page, with a renderer in
  `[web]`): `{"plain", "rendered", "min", "needed"}`, the characters of text as fetched and as the first answering
  renderer gives it; `needed` when the plain text is shorter than `render_min` and rendering gives more.
- `preview` of a web source: `{"pages": [{"file", "url", "title", "chars", "head"}], "tried"}`, its first 3 pages
  fetched and extracted into memory (as `fetch = "reference"`, in a folder that is removed after), nothing sent.
- `preview` of a `dir` or `shelf` source: `{"files", "by_type": {"pdf": 3}, "pdf_no_text", "pdf_not_read", "sample",
  "truncated"}`: its files counted (at most 50,000), and of the PDFs kurag-sync read before, those mostly without text.
- `folders`: `{"path", "dirs": [[name, files, has folders]], "files", "truncated"}`: the folders right inside one
  folder under a place or a root (hidden ones left out, at most 2,000), each with the files directly in it.

Asks are kept for a day.

## Errors

Errors are `{"detail": "message"}` with:

| Status | When |
|---|---|
| 400 | bad namespace name; vectors of other dimensions than the namespace's (another embedding model) |
| 401 | missing or wrong `X-API-Key` |
| 404 | `/kg/todo`, `/chunks` or `/rebuild` of a namespace that does not exist |
| 415 | no `Content-Type: application/json` |
| 422 | a source change that is not allowed (`/sources`); a value out of range (`limit`, `graph`, `kg`, `depth`), `kg` without `mode: hybrid`, or JSON with missing or wrong fields (400 when it does not parse) |
| 500 | the database or the files failed |
| 502 | the embedding API or the external vector index failed (the request can be repeated) |

## Browser view

With `UI_PASSWORD` set, `/ui` serves a read-only browser view (Basic login with `UI_USER` / `UI_PASSWORD`). Its
pages are addressed as `/ui#/<page>/<id>` (for example `/ui#/graph/<ns>`). Its icon (`/ui/icon.svg`, also in the
header) is a kura, a Japanese storehouse with white walls, with a book in the doorway: knowledge put in store. The graph page shows search, hub
sections, sections linked to one and the text of a section, or the knowledge graph around an entity or a section
(search.md, "The knowledge graph in the view"). Its JSON routes (`/ui/namespaces`, `/ui/search/<ns>`,
`/ui/hubs/<ns>`, `/ui/around/<ns>`, `/ui/section/<ns>`, `/ui/kg/entities/<ns>`, `/ui/kg/around/<ns>`) are for that page and may change between versions; a section of a
web page carries its `url` (its chunks' source), which the page's lists link to. The
sources page uses `/ui/sources`, `/ui/sources/<name>`, `/ui/sources/<name>/files`, `/ui/roots` and `/ui/asks`, which
are `GET /sources`, `PUT` and `DELETE /sources/<name>`, `GET /sources/<name>/files`, the roots above and the asks
behind the page's login. The home page shows the machines kurag's work can go to (`/ui/machines`; `DELETE /ui/machines/leases/<id>` gives one
of kurag's leases back, `POST /ui/machines/<name>/off` `{"note"?}` and `/on` turn a machine off and on for kurag's jobs; configuration.md, "Machines on the home page"). The sources page also lists the files searches have not returned (`/ui/unused`, `GET /unused`). The home page (the dashboard) and the jobs page use `/ui/jobs` and `/ui/freshness` (`GET /jobs`, `GET
/freshness`).
