# kurag — configuration

The server is set up by environment variables, the sync client by a TOML file of sources. This page has the server's
settings, the choice of engines, and kurag-sync's commands and state. What goes in the sources file is in
[sources.md](sources.md); how to run either is in [deployment.md](deployment.md).

## Server (`kurag`)

| Variable | Default | Meaning |
|---|---|---|
| `API_KEY` | (required) | clients send it as `X-API-Key`; the server does not start without it |
| `EMBED_URL` | (required) | base URL of an OpenAI-compatible API (`.../v1`); `/embeddings` is appended |
| `EMBED_MODEL` | empty | the `model` sent with every embedding request |
| `EMBED_API_KEY` | none | sent as `Authorization: Bearer` when set |
| `EMBED_BATCH` | 64 | texts per embedding request |
| `LISTEN` | `0.0.0.0:9650` | address and port |
| `DATA_DIR` | `data` (`/data` in the image) | one folder per namespace |
| `EDGE_NEIGHBOURS` | 10 | on upsert, each new chunk is linked to this many nearest chunks |
| `EDGE_MIN` | 0.4 | weaker links (cosine) are not kept |
| `VECTOR_BACKEND` | `memory` | `memory`, `txtai` or `helixdb`: where nearest-neighbour search runs |
| `VECTOR_URL` | none | the kurag-txtai service or the HelixDB server, for those backends |
| `GRAPH_BACKEND` | `sqlite` | `sqlite` or `helixdb`: where similarity edges and the knowledge graph are walked |
| `GRAPH_URL` | none | the HelixDB server, for that backend |
| `UI_USER`, `UI_PASSWORD` | none | the login of the browser view at `/ui`; no `/ui` without a password |
| `HOOK_SECRET` | none | the secret push webhooks are signed with (`POST /hooks/forgejo`); no hooks without it |
| `TASUKEAI_URL` | the sources file's | the tasukeai whose machines the home page shows ([screen.md](screen.md#machines)); without it, the one the sources file's leases name |
| `TASUKEAI_API_KEY` | none | sent as `X-API-Key` when tasukeai asks for one |
| `TASUKEAI_JOBS` | the sources file's | the tasukeai jobs kurag's leases are for; without it, those of the sources file's leases (else `extract,ocr`) |

All settings are read once at start: change them and restart. The Settings page of the browser view shows what the
server runs with.

**One embedding model for everything.** Hits of several namespaces are merged by cosine, and the first vectors stored
fix a namespace's dimensions. Changing the model means sending everything again: delete the data folder and run
kurag-sync with its `state/state.json` removed.

### Choosing the backends

| | `memory` (default) | `txtai` | `helixdb` |
|---|---|---|---|
| Vector search | exact, over 8-bit vectors in kurag's memory | txtai's ANN (faiss): exact (IDMap) below `IVF_MIN` vectors per namespace, IVF above | HelixDB's HNSW |
| Extra process | none | kurag-txtai (`backends/txtai`, image `ghcr.io/otaqq/kurag-txtai`) | a HelixDB server |
| kurag's memory | grows with the vectors (about one byte per dimension per chunk) | small | small |
| When | up to a few hundred thousand chunks on one machine | when kurag's memory should stay small, or past what fits | slower and larger at the sizes measured ([measurements.md](measurements.md#vector-index-backends)) |

Whatever the backend, chunks, full text, edges, the knowledge graph and a float16 copy of every vector stay in
SQLite: an external index can be dropped and filled again from it (`/rebuild`, or by itself when its count differs).
`GRAPH_BACKEND=helixdb` keeps a copy of the graphs in HelixDB; it gave the same answers more slowly
([measurements.md](measurements.md#graph-backends)), so `sqlite` is the recommended setting.

### kurag-txtai (`backends/txtai`)

| Variable | Default | Meaning |
|---|---|---|
| `LISTEN` | `0.0.0.0:9670` | address and port (the chart uses `127.0.0.1:9670` next to kurag) |
| `DATA_DIR` | `data` (`/data` in the image) | one folder per namespace |
| `QUANTIZE` | 8 | faiss scalar quantizer bits (`SQ8`); 0 keeps float32 |
| `IVF_MIN` | 100000 | below this many vectors a namespace's index is exact (IDMap); above, IVF with 4·√n cells |
| `NPROBE` | a quarter of the cells | IVF cells searched |
| `SAVE_SECONDS` | 60 | indexes are written this long after a change, and on SIGTERM |

### HelixDB

The official image (`ghcr.io/helixdb/helixdb`, tested with v0.0.13), port 8080, data in `HELIX_DATA_DIR`. kurag
writes one label set for all namespaces, keyed by namespace, and creates its indexes on first use (a new index takes
about 20 s to become active).

## Sync client (`kurag-sync`)

```
kurag-sync [--config sources.toml] [--data DIR] [--env-file FILE] [--by NAME] COMMAND
```

| Option | Default | Meaning |
|---|---|---|
| `--config` | `./sources.toml` | the sources file; `<name>.local.toml` next to it is read too |
| `--data` | `$XDG_STATE_HOME/kurag-sync` or `~/.local/state/kurag-sync` | state and caches |
| `--env-file` | `.env` next to the config | `KEY=value` lines for secrets; the environment wins |
| `--by` (or `KURAG_SYNC_BY`) | `cli` | who started the run, shown on the jobs page |

| Command | Does |
|---|---|
| `run [--source NAME] [--kind KIND] [--namespace NS] [--due] [--minutes M] [--dry-run]` | sends what changed, deletes what is gone |
| `work` | resident: every minute, runs what is due and what was asked for ([sources.md](sources.md#schedule)) |
| `status` | parts and chunks sent so far, chunks per namespace on the server |
| `shelves [--source NAME] [--files]` | which namespace each folder goes to, and which setting decided it |
| `text --file PATH` | the text kurag-sync reads from a file, without its cache |
| `extract --namespace NS [--model M] [--api-base URL ... \| --api-bases-file FILE] [--json-mode schema\|object\|none] [--api-key-env VAR] [--parallel N] [--minutes M] [--limit N] [--dry-run]` | knowledge graph extraction ([sources.md](sources.md#knowledge-graph-extraction)) |

Options of `run`:

- `--dry-run`: what would be sent, without sending it.
- `--minutes M`: stop each source after M minutes: a short try. What is not reached goes in on the next run.
- `--namespace NS`: only files going to `NS` or below it; what is gone is then deleted only there.
- `--due`: only sources whose schedule has come.

`run` and `extract` report their jobs to the server: one per source (files) or per namespace (chunks), with the
machine's host name and, for an extraction, the model servers in use. Dry runs report nothing.

### State and caches (`--data`)

| Path | Holds |
|---|---|
| `state/state.json` | part key -> sha256 of its text, namespace, chunk count (what was sent) |
| `state/files.json` | `<source>:<path>` -> size, mtime (ns), namespace, hash of the text settings (`label`, `[text]`): unchanged files are not opened. Changing one of those settings reads the source's files again and sends the parts whose text changed |
| `state/runs.json` | source -> start of its last run without errors (for `--due`) |
| `state/lock` | one run at a time; a second waits up to 30 minutes |
| `cache/text/` | extracted PDF and EPUB text, until the file's size or time changes |
| `cache/ocr/` | pages of scanned PDFs read by OCR (`[source.ocr]`), until the file or the OCR command changes |
| `cache/git/<name>` | git work trees |
| `cache/web/<name>` | pages of web sources, and what is needed to see a change |

Deleting `files.json` makes the next run read every file again and send only what changed; deleting `state.json` sends
everything again.
