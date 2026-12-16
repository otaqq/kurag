# kurag — configuration

The server is set up by environment variables; the sync client by a TOML file of sources. How to run either is in
[deployment.md](deployment.md); what the settings cost in memory and time is in [operations.md](operations.md).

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
| `UI_USER`, `UI_PASSWORD` | none | the graph view at `/ui` (Basic login); no `/ui` without a password |
| `HOOK_SECRET` | none | the secret push webhooks are signed with (`POST /hooks/forgejo`); no hooks without it |
| `TASUKEAI_URL` | the sources file's | the tasukeai whose machines the home page shows ("Machines on the home page"); without it, the one the sources file's leases name |
| `TASUKEAI_API_KEY` | none | sent as `X-API-Key` when tasukeai asks for one |
| `TASUKEAI_JOBS` | the sources file's | the tasukeai jobs kurag's leases are for; without it, those of the sources file's leases (else `extract,ocr`) |

### Machines on the home page

kurag-sync sends heavy work to other machines through tasukeai leases: knowledge-graph extraction and the paper
judge (`[extract.lease]`, job `extract`) and the vision model of scanned books (`[source.ocr.model.lease]`, job
`ocr`). kurag-sync sends these leases' URL and job (no keys) with its sources (`PUT /sources`, on every start), so
the tasukeai URL is written once, in the sources file; `TASUKEAI_URL` and `TASUKEAI_JOBS` override what it sent.
With a tasukeai known, the server asks it for its leases, holds and, for each job of `TASUKEAI_JOBS`,
which machines are usable now and why the others are not (`/assess`), and the home page shows one card per machine
on top: kurag's lease (and kurag's running job that reports that machine's endpoint), another job's lease, a hold,
free, or not usable now, with the reasons. Every 10 s. A lease of kurag's jobs can be given back from its card;
kurag-sync's next renew finds it gone, drops that machine and goes on with the others. Leases of other jobs are
not kurag's to end and are refused. Under the cards, a folded table shows where kurag's jobs are installed (machines x
jobs) and the rules that keep each machine out, in words (`/rules`: a rule holds while its signal is below its `min`
or above its `max`; one naming jobs applies only to those). The server trusts the system's CA bundle (a tasukeai behind a private CA:
mount the bundle into the container).

Choosing machines stays in tasukeai (its rules, priorities, holds), not in kurag's screens. dojou places runs
itself because it keeps a queue of runs to place; kurag-sync has no such queue: each run takes what tasukeai says is
free for its job and spreads its work over those machines.

**Turning a machine off for kurag.** The switch on a machine's card keeps it out of kurag's work, for example while
its GPU is needed for something else. Off (`POST /ui/machines/{name}/off`, with an optional `{"note"}`), kurag sets a
hold in the scheduler on that machine for each of its jobs (those above), with who, when and the note in the hold's
note (`kurag: off (me, 2026-01-02T03:04Z): note`); if one of them cannot be set, none is kept. On (`POST
/ui/machines/{name}/on`), those holds end; holds set by hand or by another tool stay. Who is the page's login
(`UI_USER`). The state is read from the holds themselves (`off`: `by`, `at`, `note`, or null), so kurag keeps no copy
of it and ending the holds in the scheduler turns the machine on too. A hold is for a job, whoever asks for it:
another tool's work of the same jobs is kept out as well, and work of other jobs goes on. A lease kurag-sync holds
there is refused at its next renew, and it goes on with the other machines.

Every namespace must use the same embedding model: hits of several namespaces are merged by cosine, and the
dimensions of the first vectors stored fix those of the namespace. Changing the model means sending everything again
(delete the data folder, run the sync client).

All settings are read once at start; change them and restart. A configuration file (TOML) is planned
([design.md](design.md), "Configuration" in architecture.md).

### Choosing the backends

| | `memory` (default) | `txtai` | `helixdb` |
|---|---|---|---|
| Vector search | exact, over 8-bit vectors in kurag's memory | txtai's ANN (faiss): exact (IDMap) below `IVF_MIN` vectors per namespace, IVF above | HelixDB's HNSW |
| Extra process | none | kurag-txtai (`backends/txtai`, image `ghcr.io/otaqq/kurag-txtai`) | a HelixDB server |
| kurag's memory | grows with the vectors (about one byte per dimension per chunk) | small | small |
| When | up to a few hundred thousand chunks on one machine | when kurag's memory should stay small, or past what fits | tried; slower and larger at the sizes measured (search.md) |

Whatever the backend, chunks, full text, edges, the knowledge graph and a float16 copy of every vector stay in
SQLite: an external index can be dropped and filled again from it (`/rebuild`, or by itself when its count differs).
`GRAPH_BACKEND=helixdb` keeps a copy of the graphs in HelixDB; it gave the same answers more slowly (search.md,
"Graph backends"), so `sqlite` is the recommended setting.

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
  run [--source NAME] [--kind KIND] [--namespace NS] [--due] [--minutes M] [--dry-run]
  work
  status
  shelves [--source NAME] [--files]
  text --file PATH
  extract --namespace NS [--model M] [--api-base URL ... | --api-bases-file FILE] [--json-mode schema|object|none]
          [--api-key-env VAR] [--parallel N] [--minutes M] [--limit N] [--dry-run]
```

- `--config`: the sources file (default `./sources.toml`); `<name>.local.toml` next to it is read too.
- `--data`: state and caches (default `$XDG_STATE_HOME/kurag-sync` or `~/.local/state/kurag-sync`).
- `--env-file`: `KEY=value` lines for secrets (default `.env` next to the config); the environment wins.
- `--by NAME` (or `KURAG_SYNC_BY`; default `cli`): who started the run, shown on the dashboard. `run` and `extract`
  report their jobs to the server (`POST /jobs`): one per source of a run (files), one per extraction (chunks), with
  the machine's host name and, for an extraction, the API bases in use. Dry runs report nothing.
- `run --namespace NS`: only files going to `NS` or below it; what is gone is then deleted only there.
- `run --due`: only sources whose schedule has come (below); meant to run once an hour (systemd timer, cron).
- `run --minutes M`: stop each source after M minutes (its `max_minutes` for this run): a short try now; what is not
  reached goes in on the next run.
- `work`: resident; every minute it runs what is due and what the server was asked to run ("The schedule", below).
- `status`: parts and chunks in the state, chunks per namespace on the server. `shelves`: which namespace each
  folder of a shelf source goes to, and which setting decided it. `text`: the text kurag-sync reads from a file.

### The schedule

Each source's schedule is `cron` (5 fields, local time, hour by hour: a matching hour runs once, in its first
check: due when the last run started before that hour began), `every` (`30m`,
`1h`, `1d`, with 10 minutes of slack) and `at` (an hour of the day for `every`), its own or its kind's
(`[kinds.<kind>]`); the screen can change them like any key. kurag-sync decides what is due, from the sources file
with the screen's changes and the start of each source's last run without errors (`state/runs.json`). Two ways to
run it:

- `kurag-sync run --due` from an outside timer once an hour (systemd timer, cron, a Kubernetes CronJob);
- `kurag-sync work`, resident: every minute it reads the sources file and the screen's changes again, runs what is
  due (the job says `schedule`), takes the requests waiting on the server and runs them (`screen`, `api` or
  `hook`), and reports each source's last and next run, which also tells the screen that the worker is alive.
  Folders are listed only when it runs something. Runs wait for each other through the same lock as `run`, so a
  timer and `work` can overlap safely.

"Run now" on a source's page, `POST /sources/<name>/run` (with `minutes` for a short try) and push webhooks queue a
run; only `work` takes the queue. A webhook from Forgejo, Gitea or GitHub (`POST /hooks/forgejo`, signed with
`HOOK_SECRET`) queues every git source whose `url` is the pushed repository (clone or web URL, without `.git`).

### Sources on the screen

The sources page of the browser view (`/ui#/sources`) changes sources without editing the file: turn one off, change
its schedule, namespace or any other key, remove a key, add a source. The file gives the initial values; the
changes are kept on the server (`DATA_DIR/server.db`) and laid over the file in this order: `sources.toml` <
`sources.local.toml` < screen.

On every `run`, `status` and `shelves`, kurag-sync sends its sources (`PUT /sources`, api.md "Sources") and gets
back the changes, which it applies before anything else; it logs the names of the sources changed there. Without
the server (or with a server older than this), it goes on with the file alone. The server keeps the file's sources
to show on the screen which value comes from the file. So the screen shows `sources.local.toml` too: keep secrets
in the environment (`token_env`), never as values in the sources file.

**Adding a source.** "Add a source" asks first which of three kinds:

- **Folder**: choose folders under the roots (several), the files to read (PDF, EPUB, Markdown, text) and one
  shelf: a `shelf` source with `map = {<shelf> = [folders]}`, `include`, and `prefer = ["epub", "pdf"]` when both are
  read.
- **URL, downloaded** and **URL, reference only**: paste a URL; kurag-sync looks at it (api.md "Asks") and offers its
  feeds, sitemaps, the links of the page to the same site, following the site's links from the page (`crawl`), or the
  page alone. One shelf, `on_gone`, `max_pages`; for a
  download, the folder the pages are kept in (`dir`, under a root; default the cache). A `web` source with `fetch`
  `download` or `reference`.

Each kind takes a schedule (every day at 4:00, every 6 hours, every hour, Mondays at 4:00, or by hand only) and can
be tried before saving (the first pages, or the files counted; nothing is sent). Saving adds the source on the screen
like any other change, and offers to run it now. The sources list is grouped by the same kinds; other types (git,
shelves) are added by name and type, then their keys.

The page shows each value with its origin (file, changed on the screen, removed on the screen), sets a value back to
the file's, and undoes all changes to a source. Tables of names to folders or shelves (`map`, `folders`, `files`) are
edited row by row (the name, each folder, rows added and removed, a filter) or as indented JSON; other keys as
text or JSON. "Edit as
TOML" shows the whole source as a `[[source]]` block (the file's values with the changes, arrays one item per line);
saving keeps the keys that differ from the file's as changes made on the screen, and a key taken out as removed. The
file itself is never written. "Export the changes as TOML" gives the changed and added sources,
merged with the file, as `[[source]]` blocks to put in place of the same sources in the file; after that, "All back
to TOML" on the screen drops the changes.

After each source of a full run (not with `--namespace` or `--dry-run`) kurag-sync also reports its files: ok,
no text (mostly scans, which need OCR), failed, or skipped (in no namespace folder). The page shows the counts per
source and the files, failed and empty first. The header's scope hides the sources and namespaces behind a wall
(`walls`) unless that wall is picked. This hides only: one login sees every scope.

**Folders.** The screen can point a source only at folders under the roots: `path`, `dir`, the folders of `map`,
and the keys of `folders` and `files` are refused outside them, by the server (at once) and by kurag-sync (which
keeps the file's value and logs why). Without roots no folder can be set on the screen.

Roots come from two places: `roots` at the top of the sources file, and the Roots page. That page shows what
kurag-sync can see (its places, below) and adds a root under one: open the places one folder at a time, choose a
folder, then its wall (or none; it is chosen, not defaulted). The server keeps the roots added there and gives them to
kurag-sync with the source changes; "Export the changes as TOML" writes the whole `roots = [...]` line. A root added
on the screen can be removed there when no source changed on the screen still names a folder only it allows; the
file's roots stay in the file. The server refuses a root that is not under a place, one under a root already, a wall
the file does not name, and a folder that holds a walled root without the same wall (so no folder behind a wall is
offered outside it); kurag-sync takes a screen root only under a place.

**Places** are what kurag-sync can see: `places = [...]` at the top of the sources file, or else the mount points of
its machine or container (`/proc/self/mountinfo`), without `/` and the system's own (`/proc`, `/sys`, `/dev`,
`/run`, `/etc`, `/boot`, `/tmp`, `/var`, `/usr` and below), and without the mount it works in (its folder, with the
sources file, `.env` and the data) or one inside it. In a container these are its volumes, so a new place is
a new mount (compose `volumes`), not a screen setting. Name `places` on a machine without a container, or to show
fewer. Anyone with the screen's login can make any folder under a place a root.

Folder trees open one level at a time: opening a folder asks kurag-sync (the `folders` ask, api.md "Asks") for the
folders right inside it, with the files directly in each; folders starting with `.`, `@` or `#` (git, Synology's
`@eaDir`, `#recycle`) are left out, and at most 2,000 are shown per folder. Nothing is listed ahead, so a large NAS
share costs nothing until it is opened. The page's "Choose a folder" offers, per source type: use as `path` (dir,
shelves), add to `path` (dir), map to a namespace (shelf: `map`), the namespace of this folder (shelf, shelves:
`folders`); a file in the files list can get its own namespace (shelf, shelves: `files`).

### The sources file

```toml
walls = ["private"]                 # top level, before any table (see .rag.toml)
roots = ["/srv/docs", {path = "/srv/private", wall = "private"}]   # folders the screen may choose (above)
# places = ["/srv"]                 # what the Roots page offers roots under (default: the mount points)

[rag]
url = "http://localhost:9650"
api_key_env = "RAG_API_KEY"         # default; the key itself goes in .env or the environment

[text]                              # words put into every part; changing them sends everything again
intro = "(intro)"                   # name of the text before a Markdown file's first "## "
source = "Source: {where}"          # the line saying where a part comes from

[kinds.docs]                        # a schedule shared by the sources of a kind
cron = "0 3 * * *"
[kinds.notes]
every = "1h"

[[source]]
name = "docs"                       # first part of every chunk id: "docs:<path>#<section>#<n>"
kind = "docs"
type = "git"
url = "https://example.org/team/docs.git"
branch = "main"
token_env = "GIT_TOKEN"             # optional: env var with a token
token_auth = "token"                # token (Forgejo, Gitea), bearer, or basic (GitHub: user x-access-token)
namespace = "team.docs"
label = "git/team/docs"             # shown in "Source:" lines (default: the source's name)
include = ["**/*.md"]
exclude = ["archive/**"]
```

Keys of every `[[source]]`:

| Key | Types | Meaning |
|---|---|---|
| `name` | all | unique; the first part of chunk ids, so renaming sends everything again |
| `type` | all | `git`, `dir`, `shelf` or `shelves`; other types are left out with one log line (the file can be shared with other tools) |
| `include`, `exclude` | all | fnmatch patterns on the path relative to the root (`*` matches `/` too); a leading `**/` also matches nothing. Default include `**/*.md` |
| `enabled` | all | `false` leaves the source out of everything; what it sent stays |
| `kind` | all | the `[kinds.<kind>]` schedule, and `run --kind` |
| `cron`, `every`, `at` | all | own schedule (wins over the kind's): `cron` "min hour day month weekday" (the minute is not used, runs once in a matching hour), `every` "30m" / "1h" / "2d" with 10 minutes of slack, `at` the hour an `every` source may run |
| `max_minutes` | all | stop the source after this long; the rest goes in on the next run, nothing is deleted as gone |
| `[source.ocr]` | all | OCR of scanned PDFs (below) |
| `prefer` | all | `["epub", "pdf"]`: of files with the same folder and name, read only the first extension listed |
| `label` | all | the "where" of parts (default: `name`; none for shelf sources, whose paths are absolute) |
| `namespace` | git, dir | the namespace every file goes to |
| `url`, `branch`, `token_env`, `token_auth` | git | shallow clone into `<data>/cache/git/<name>` |
| `path` | dir, shelves | a folder; for `dir` also a list (ids then start with each folder's name) |
| `[source.map]` | shelf | namespace -> folder or list of folders, read in the file's order |
| `sub` | shelf | appended to every namespace (`math` + `book` -> `math.book`) |
| `prefix`, `only` | shelves | every folder under `path` named like a namespace is one: `prefix` is put before the name, `only` keeps names containing `.<only>.` |

Files are read as Markdown (`.md`, split at `## ` outside code fences), PDF (`.pdf`, one part per page through
`pdftotext`), EPUB (`.epub`, one part per chapter of the spine) or plain text (anything else, one part). PDF pages and
EPUB chapters with fewer than 50 letters are left out (scans without a text layer), unless the source has
`[source.ocr]` (below). Parts are cut into chunks of at
most 1,500 characters at paragraph breaks, each after the first starting with "title › section", followed by the
`### ` .. `###### ` headings open where the chunk starts ("title › section › 2 Setup › 2.1 Install"), so a
chunk far below its heading still says what it is about. A paragraph that is only headings is not left at the end of
a chunk; it starts the next one. How chunks are made is part of each file's stamp in `state/files.json`, and parts
with such headings keep a different sha256 in the state, so after an upgrade from a version without this the next
run reads every file once and sends only the parts with such headings (their chunks are replaced, so the knowledge
graph extracts them again). Measured on one install (2026-11-15): 170 of the parts sent again, from about 1,500
files.

### OCR of scanned PDFs (`[source.ocr]`)

```toml
[source.ocr]
skip = ["academic.math", "academic.phys"]   # namespaces left out, with what is below them (default none)
lang = "jpn+eng"                            # Tesseract languages (default)
share = 0.5                                 # OCR a PDF when at least this share of its pages has no text (default)
# command = ["sh", "-c", "...", "ocr", "{file}", "{page}", "{lang}"]   # default: pdftoppm (300 dpi) | tesseract
```

A PDF whose pages mostly have no text layer (fewer than 50 letters on at least `share` of its pages) gets those
pages read by an external command, one page at a time; pages with text keep pdftotext's text, and PDFs with text are
not touched. The command gets `{file}`, `{page}` (1-based) and `{lang}` filled in and writes the page's text to
stdout. The default renders the page with `pdftoppm` and reads it with Tesseract (`tesseract-ocr`,
`tesseract-ocr-jpn` in the `sync` image).

OCR is slow, so it runs inside the source's run and stops with its `max_minutes`: the pages read are kept in
`cache/ocr/`, the book keeps its old parts, and the next run goes on from the next page. Turning `[source.ocr]` on
or changing it opens the PDFs it applies to again (it is part of their stamp); the ones with text are only read from
`cache/text/`. A failing command counts as an error of the run (logged with the page) and the book is tried again
next run.

Measured on one machine (2026-12-09, 4-core CPU, OCRmyPDF with Tesseract 5.5, 10 pages each): a scanned Japanese
book 2.9 s per page with readable text; an English mathematics book 0.6 s per page, prose readable, formulas broken.
Books with many formulas need another reader: a vision model (below), or leave their namespaces out with `skip`.

#### Scanned books with formulas: a vision model (`[source.ocr.model]`)

```toml
[source.ocr.model]
namespaces = ["academic.math", "academic.phys"]   # these (and below) are read by the model, the rest by the command
model = "ibm-granite/granite-docling-v2-500m"     # its name on the server
key_env = "OCR_API_KEY"                           # the servers' bearer key, from the env file (optional)
# urls = ["http://gpu-host:8095/v1"]              # fixed OpenAI-compatible servers, or leased ones:
# prompt = "<doclang>"   dpi = 144   parallel = 2   max_tokens = 8192   (defaults)
[source.ocr.model.lease]                          # machines from a tasukeai scheduler (as [extract.lease])
url = "http://tasukeai:9660"
job = "ocr"                                       # a spread job whose endpoint is the machine's server (default)
count = 4
```

Each scanned page of those namespaces is rendered by `pdftoppm` (`dpi`) and sent as an image with the `prompt` to
`<server>/chat/completions`. The answer is DocLang, the page markup of the Granite Docling v2 models; kurag-sync turns
it into Markdown: formulas stay LaTeX (`$…$` inside a line, `$$…$$` on their own), page headers and footers and
pictures are left out, table cells become `|` rows. `parallel` pages go to each server at a time.

The servers are the fixed `urls`, or machines leased at the first such book of the run (given back when the
source's run ends). A machine taken back (its owner came back, it got hot) gets no more pages; when no machine is
free, or none is left, the book keeps its old parts and its pages read so far, and a later run goes on (no error).
The model, prompt and dpi are the stamp of those books, so changing them reads them again; the servers are not.

A server for this: [mlx-vlm](https://github.com/Blaizzy/mlx-vlm) on Apple silicon
(`python -m mlx_vlm.server --port 8095` with `MLX_VLM_SERVER_API_KEY` set; it keeps DocLang's markup in the answer).
Docling's own pipeline names vLLM for NVIDIA GPUs (`vllm serve ibm-granite/granite-docling-v2-500m`, newer than
0.34, with transformers 5.23 or newer; not tried here). Ollama's `ibm/granite-docling:258m` is the older model, whose
formulas broke on scanned mathematics books like Tesseract's, and Ollama's OpenAI-compatible route dropped its markup.

Measured (2026-12-11, one scanned English mathematics book, 144 dpi): granite-docling-v2-500m on an Apple M4 (16 GB,
mlx-vlm 0.8.4) 11-14 s per page alone, 2 pages in 14 s two at a time, about 2.1 GB; on an M5 9.6 s; formulas inside
sentences come out as LaTeX (`\mathbb{K}\supseteq[M]`, `a^{-1}`). granite-docling-v2-2b: about 52 s per page on
the M4 (5.8 GB), much the same reading. A scanned Japanese physics book: 9.3 s per page, numbered display formulas
and Japanese prose read well.

### Web sources

```toml
[[source]]
name = "tool-docs"
type = "web"
namespace = "it.docs"
every = "1d"
urls = ["https://docs.example/intro.html"]     # pages, and/or:
links = "/srv/links/tool-docs.md"              # a file of URLs (a Markdown link list; <!-- --> left out)
feed = "https://blog.example/feed.xml"         # RSS or Atom: the items' pages (one or a list)
newest = 50                                    # each feed's newest items only (some feeds list their whole past)
sitemap = "https://docs.example/sitemap.xml"   # its pages (one level of sitemap index)
max_pages = 200                                # at most this many pages per run (default 200)
[source.crawl]                                 # and/or follow the site's links (below)
start = "https://docs.example/guide/"          # one URL or a list
depth = 2                                      # links away from a start page (default 2; 0: the start pages only)
include = ["https://docs.example/guide/"]      # URL prefixes, or patterns with * (default: under each start page's folder)
exclude = ["*/old/*"]                          # left out even when included
[source.papers]                                # and/or papers people picked (below)
from = "hf-daily"                              # Hugging Face Daily Papers
after_days = 3                                 # days at least this old (their upvotes have settled)
days = 7                                       # this many days back from there
take = 50                                      # upvotes at least: taken
consider = 20                                  # upvotes at least (below take): asked to the judge, if there is one
[source.papers.judge]                          # an LLM scores the borderline papers (below)
genres = "judge-genres.md"                     # a file: the genres and their weights (high, mid, low, none), in your words
take = 7                                       # score at least (1 to 10): taken
max = 20                                       # at most this many new judgements a run; the rest the next run
[source.releases]                              # and/or repository links of the lists give their releases (below)
newest = 10                                    # releases per repository (default 10)
skip = ["rc", "alpha", "beta", "nightly", "dev", "pre"]   # words of tags left out (the default); a tag with "/" always
forgejo_hosts = ["codeberg.org"]               # Forgejo / Gitea hosts (default codeberg.org); github.com always
max_chars = 100000                             # notes cut at this many characters (default 100,000)
[source.mediawiki]                             # and/or Wikipedia links of the lists give articles (below)
max_pages = 3000                               # articles per category link (default 3000)
max_chars = 100000                             # articles cut at this many characters (default 100,000)
# api = "https://{lang}.wikipedia.org/w/api.php"   # the default
interval = 1.0                                 # seconds between requests to one host (default 1; robots' Crawl-delay wins if longer)
extract = "trafilatura --output-format markdown --formatting --with-metadata --no-comments"   # the default
on_gone = "keep"                               # keep (default) or delete: pages that answer 404 / 410 three runs in a row, or that the lists no longer name
fetch = "download"                             # download (default): keep a copy of each page; reference: keep only the knowledge (below)
render = "auto"                                # never, auto or always: pages whose text their scripts make (below; default auto with a renderer)
renderer = ["http://127.0.0.1:9680/render?engine=lightpanda&url="]   # usually once for all in [web] (below)
render_min = 200                               # auto: fewer characters of text than this, and the renderers are asked (default 200)
# dir = "/srv/web/ai-blogs"                    # download: keep the pages in this folder (under a root, writable by kurag-sync), not the cache
```

`[source.papers]` adds papers: each paper of Hugging Face Daily Papers on those days with at least `take` upvotes is
fetched from arXiv's HTML version (`arxiv.org/html/<id>`), or its abstract page when there is none, and its front
matter gets `arxiv`, `title`, `upvotes`, `daily_papers` (the day it was listed) and `organization`. arXiv's
robots.txt asks 15 seconds between requests, which is obeyed. With `[source.papers.judge]`, the papers between `consider` and `take` go to a judge: `[extract]`'s model
(on one slot leased from `[extract.lease]` when there is a paper to judge, else `[extract] api_base`) reads the
title and abstract with the genres file, answers a genre, its weight, a score from 1 to 10 and a reason, and a paper
with at least the judge's `take` is fetched like the others, with `judge_score` and `judge_genre` in its front
matter. Decisions are kept in `cache/web/<name>/judged.json`, so a paper is judged once; no free machine leaves the
rest for the next run (a source with a judge goes before an extraction due at the same time). On a 4 GB GPU with gemma3:12b mostly on the CPU a judgement took about a minute. Measured on 30 days (936 papers, 2026-12): 39 papers a
day (median), upvotes median 11, 9.7 papers a day with 20 or more, 2.8 with 50 or more; an HTML paper is about
100,000 characters and 20 headings.

`[source.releases]` and `[source.mediawiki]` read some links of `urls` and the `links` files as what they point to,
not as pages (the others stay pages). With `[source.releases]`, a repository link (`https://github.com/<owner>/<repo>`,
or the same on a host of `forgejo_hosts`) gives the newest `newest` releases of its release feed (GitHub's
`releases.atom`, Forgejo's `releases.rss`), one Markdown file each at `<name>/<tag>.md`, where `<name>` is the link's
name in the list (`- [Name](URL)`, made lower case with `-`; the repository's name for a bare URL). The file starts
with `# <Name> <tag> (<date>)` and `source: <the release's URL>`, so a hit says which version and when; the notes'
HTML becomes plain Markdown. A tag with `/` (a sub-package's tag, the same notes again) and one with a word of `skip`
(the tag split at what is not a letter or digit, and between letters and digits: `v1.0.0-rc1` has `rc`) are left
out. Notes that are only `See <file>.md` (Forgejo projects keep them in the repository) are replaced by that file
(its raw address), fetched once. With `[source.mediawiki]`, a link to a Wikipedia article
(`https://<lang>.wikipedia.org/wiki/<Title>`) gives the article as plain text (the MediaWiki API's TextExtracts) at
`<name>/<Title>.md`, with `source`, `revision` and `license: CC BY-SA 4.0 (Wikipedia)` under its heading; a category
link (`Category:<Name>`, `#depth=N` to take subcategories N−1 levels down; default 1, its own articles) gives every
article of the category, at most `max_pages`. The revisions are asked 50 a call and an article's text is asked only
when its revision changed, each call `interval` seconds apart with `maxlag=5`, waiting as a 429's or 503's
Retry-After says (Wikimedia's API etiquette). A file already in the folder at the same revision (one another tool wrote into `dir`) is taken as it is, so moving such a folder to a web source does not fetch it again. These files are kept, changed and removed like pages (the state keeps
them by the release's or article's URL; a release that left the feed is no longer named, so `on_gone = "keep"`, the
default, keeps it). A feed or a category that could not be read counts as a list not read this run.

`[source.crawl]` follows links: the start pages are fetched, and the links of each page (`<a href>`, without the
fragment) are followed breadth-first up to `depth` links away, on the start pages' hosts only, when they match an
`include` pattern and no `exclude` one (a pattern is a URL prefix, or with `*` a pattern of the whole URL; the default
`include` is each start page's folder, so `https://site/docs/` stays under `/docs/`). Pictures, styles, scripts,
archives and media are not followed. The crawl's pages count toward `max_pages`; links past it are counted in the log
and not taken this run. A page's links are kept in the state, so a page that is unchanged (304, no body) is still
followed. robots.txt, `interval`, change detection, `fetch` and `on_gone` are as for any page; a run whose crawl was
cut (by `max_pages`, or a page that could not be read) does not count the pages it did not reach as no longer named.

A web source fetches its pages into `<data>/cache/web/<name>/pages/<host>/<path>.md` (or `<dir>/<host>/<path>.md`; a page missing there is fetched whole, not asked if it changed) (a folder's URL becomes
`index.md`, a query a short hash) and is then read like a dir source: change detection, namespaces, walls, chunks
and deletes are the same, and its `include` defaults to Markdown, PDF and text. robots.txt of each host is obeyed
(the group naming `kurag-sync`, else `*`; the longest matching rule wins). A page is asked with its ETag and
Last-Modified, so an unchanged page (304) is not read again. HTML goes through `extract`: a command that reads the
page's HTML on stdin and writes Markdown on stdout, with the URL in `KURAG_URL`; the default is trafilatura's CLI
(Python, `pip install trafilatura`; the image's target `sync` has it), chosen because it kept headings and code
intact on Japanese technical pages where others broke them (measured on 12 pages, 2026-12). Its front matter keeps
`url:` and drops what changes on every fetch, so the page's URL and title are in the first chunk and an unchanged
page stays unchanged. A web page's parts and chunks name the page's URL as where they come from (`[text] source`'s
`{where}` and each chunk's `source`, which search results and answers show), not the cached file; the keys stay the
file's. (Before kurag #22 they named the cached file: a downloaded page is read and sent again once, on the next
run; a `fetch = "reference"` page, which has no copy to read again, names its URL when it next changes.) PDFs and plain text are kept as they are and read as other files. A failed fetch, an error of
the command or an empty extraction keeps the last good copy. Relative links of a feed (some Atom feeds write `/post/`) are taken against the feed's URL. When a feed or a sitemap cannot be read in a run, the pages it named before are not taken as no longer named (`on_gone = "delete"` waits for a run that read every list). The pages are fetched in a dry run too (nothing is
sent). **`fetch = "reference"`** keeps no copy of the pages: each page is fetched, made Markdown and chunked in memory
and sent to the server, and only the fetch state stays on disk (URL, ETag, Last-Modified, the hash of the text, in
`cache/web/<name>/state.json`); a PDF is on disk only while pdftotext reads it. The knowledge is the server's
(chunks, vectors, the knowledge graph). Any source can
switch either way: switching to reference removes the copies and sends nothing again (the texts' hashes are the
same). The price: a page that changed is fetched again, a change of the chunk format cannot re-read unchanged pages
(delete `state.json` to fetch everything again), and a page gone from the web cannot be read again. Use it where the
data is large and the copy is not worth the disk (stock data, a large crawl).

**`render`** is for pages that show their text only after their JavaScript ran. kurag-sync has no browser: it asks a
renderer, a service that answers `GET <prefix><the page's URL, percent-encoded>` with the page's HTML after its scripts
ran (2xx; anything else is a failed render). `renderer` is one URL prefix or a list, tried in order. With `auto`, the
plain page is fetched and extracted first; when its text (front matter left out) is shorter than `render_min`
characters, the renderers are asked in turn, and the first whose text is long enough is kept, else the longest of
all. With `always`, every HTML page goes to the renderers, and without a conditional request (a script page's shell
can stay the same while what it shows changes; the hash of the text tells a change). A crawl also follows the links
in the rendered HTML. When no renderer gives the page, the last good copy stays, as for any failed fetch.
`[web]` in the sources file (or its `.local.toml`) sets `renderer`, `render` and `render_min` for every web source,
under each source's own keys; a source with a renderer (its own or `[web]`'s) and no `render` is `render = "auto"`, so
with `[web] renderer = [...]` every web source renders the pages that need it and nothing else, and `render =
"never"` leaves one out. The screen's preview uses the same defaults, and its "look at a URL" tells when a page needs
rendering (its text as fetched and rendered, api.md).

```toml
[web]
renderer = ["http://127.0.0.1:9680/render?engine=lightpanda&url=", "http://127.0.0.1:9680/render?engine=chromium&url="]
```
`backends/renderer` is such a service (Python and Playwright, `GET /render?url=…&engine=lightpanda|chromium`): the
usual list is Lightpanda first (a light headless browser, in a container of its own) and Chromium for the pages
Lightpanda cannot render. It fetches any URL it is given, so publish it only where kurag-sync runs (deployment.md).

### `<name>.local.toml`

Read after the sources file, for what should not be in version control (private folders, other servers): a source
with the same name replaces the shared one, new names are added after the shared ones; `[rag]`, `[text]`,
`[extract]` and `[kinds]` keys replace the shared ones; `walls` replaces the list; `roots` are added to the shared
ones.

### Leaving a note out

A Markdown file whose YAML front matter has the top-level property `rag: false` is not indexed, in every source type.
A file that was indexed before is removed on the next run, like a deleted file; removing the property adds it again.
Other values, and files that are not Markdown, are not affected.

### `.rag.toml` (folder settings in shelf sources)

```toml
namespace = "math.algebra"          # this folder and below (older files may say shelf)
[[file]]
path = "Galois*.pdf"                # fnmatch, relative to this folder
namespace = "math.galois"
```

The same can be set in the source itself, without writing into the folders (this is what the screen does):

```toml
[source.folders]                    # folder -> namespace, like a .rag.toml's namespace there
"/srv/docs/books/algebra" = "math.algebra"
[source.files]                      # one file -> namespace (exact path), before anything else
"/srv/docs/books/algebra/Galois.pdf" = "math.galois"
```

A source's `files` comes first; then the nearest setting above a file wins; in one folder the source's `folders`
wins over a `.rag.toml`, and a `.rag.toml` over `[source.map]`. An entry of `folders` or `files` with a bad name or
on the other side of a wall is left out with an error. Only `namespace` (or
`shelf`) and `[[file]]` may be set. A `.rag.toml` that cannot be read, or that names a namespace on the other side of
a wall (a source mapped under `private.*` may only send to `private.*`, and other sources never there), stops the files
below it with an error rather than guessing. `kurag-sync shelves` shows the result per folder.

### Knowledge graph extraction (`[extract]` and `extract`)

```toml
[extract]
model = "gemma4:12b-it-qat"
api_base = ["http://gpu1:11434/v1", "http://gpu2:11434/v1"]   # one per machine; list one twice for twice the requests
api_key_env = "LLM_API_KEY"         # if the API needs a key
json_mode = "schema"                # schema (default), object, or none
reasoning_effort = "none"           # sent as it is, for a model that thinks first (absent: not sent); the judge too
parallel = 1                        # requests at a time per API base
minutes = 50                        # stop after this long (all namespaces together); the rest goes on next time
namespaces = ["it.docs", "academic.ml"]   # extract --namespace absent: these, in this order
cron = "0 0-2,4-23 * * *"           # kurag-sync work runs it on this schedule (cron / every / at, as sources)

[extract.lease]                     # machines leased from a tasukeai scheduler instead of api_base
url = "https://tasukeai.example"
job = "extract"                     # the job whose slots to take (its endpoint = the machine's model server)
count = 4                           # at most this many slots
renew_seconds = 180                 # renew every lease this often; a lease tasukeai takes back is dropped
key_env = "TASUKEAI_API_KEY"        # if tasukeai needs a key
```

Options on the command line win. `--api-bases-file` reads the bases from a file before every batch ("URL" or "URL 2"
per line, `#` comments), so a caller can take machines out of a running extraction or add them. Each chunk's text is
cut at 6,000 characters; an answer may hold at most 15 entities and 20 relations; a request waits up to 300 s and is
retried after 15 and 60 s when the API cannot be reached or answers 5xx. A chunk is asked once more at temperature 0.7
when the server stopped a model that repeated itself (Ollama: "token repeat limit reached"; seen on the index page of a
book, a bare list of terms) or when the answer is not JSON (seen with a schema too: gemma4 ended the answer inside a
string, its closing quote forgotten): at 0 the same text fails the same way again, in every run. A
model that thinks before it answers needs `reasoning_effort = "none"`: gemma4:12b-it-qat did not finish one chunk in
300 s without it. Measured with it on 7 chunks on a 16 GB Apple silicon machine (2026-12): 65 s per chunk against 73 s
for gemma3:12b, 71 relations each, of which 4 against 19 named something not in the answer's entities. A chunk counts as done once its result is on the server, so a stopped run goes on where it
left off.

Model servers, in this order: `--api-base` or `--api-bases-file`; else `[extract.lease]`: `POST /spread` takes up to
`count` free slots (none free: nothing to do, exit 0; the reasons of the machines not used are logged), each lease's
`endpoint` is a base, a thread renews the leases every `renew_seconds` and drops a machine tasukeai takes back (its
owner came back, it got hot, a hold: no new chunk goes there, the running one finishes), and the leases are given
back at the end, also on errors; when every machine is taken back the extraction stops; else `api_base`. Without
`--namespace` the extraction goes through `namespaces` in order within `minutes`. With `cron` or `every` in
`[extract]`, `kurag-sync work` runs the extraction on that schedule beside the syncs (one at a time, started by
`schedule`; its last start is `@extract` in `state/runs.json`). Sources with a judge (`[source.papers.judge]`) that are
due at the same time run before it, as the extraction may hold the only free machine for its whole `minutes` while the
judge needs one for a few. The jobs page shows that schedule, its last and next
run, and "Extract now" (or `POST /extract/run`) asks for one run. HTTPS servers are trusted as the system trusts them
(its CA bundle), so a private CA works once the system has it.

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

Deleting `files.json` makes the next run read every file again (and send only what changed); deleting `state.json`
sends everything again.
