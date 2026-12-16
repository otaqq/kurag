# kurag — sources

What kurag-sync reads and how: the sources file, the kinds of source, OCR, the schedule and knowledge graph
extraction. Sources can also be added and changed in the browser ([screen.md](screen.md)). The commands and the state
folder are in [configuration.md](configuration.md#sync-client-kurag-sync).

| You have | Use |
|---|---|
| a git repository | [`git`](#git) |
| one folder of documents | [`dir`](#folders-dir-shelf-shelves) |
| books in folders by subject, each subject its own namespace | [`shelf` or `shelves`](#folders-dir-shelf-shelves) |
| web pages, a feed, a sitemap, a whole site | [`web`](#web-pages-web) |
| papers people voted for | [`web` with `[source.papers]`](#papers) |
| releases of projects you follow | [`web` with `[source.releases]`](#releases) |
| Wikipedia articles | [`web` with `[source.mediawiki]`](#wikipedia) |
| scanned books | any folder source with [`[source.ocr]`](#ocr-of-scanned-pdfs) |

## The sources file

```toml
walls = ["private"]                 # top level, before any table ("Walls" below)
roots = ["/srv/docs", {path = "/srv/private", wall = "private"}]   # folders the screen may choose (screen.md, "Roots")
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
namespace = "team.docs"
include = ["**/*.md"]
exclude = ["archive/**"]
```

Keys of every `[[source]]`:

| Key | Types | Meaning |
|---|---|---|
| `name` | all | unique; the first part of chunk ids, so renaming sends everything again |
| `type` | all | `git`, `dir`, `shelf`, `shelves` or `web`; other types are left out with one log line (the file can be shared with other tools) |
| `include`, `exclude` | all | fnmatch patterns on the path relative to the root (`*` matches `/` too); a leading `**/` also matches nothing. Default include `**/*.md` (`web`: Markdown, PDF and text) |
| `enabled` | all | `false` leaves the source out of everything; what it sent stays |
| `kind` | all | the `[kinds.<kind>]` schedule, and `run --kind` |
| `cron`, `every`, `at` | all | its own schedule, which wins over the kind's ("Schedule" below) |
| `max_minutes` | all | stop the source after this long; the rest goes in on the next run, and nothing is deleted as gone |
| `[source.ocr]` | all | OCR of scanned PDFs (below) |
| `prefer` | all | `["epub", "pdf"]`: of files with the same folder and name, read only the first extension listed |
| `label` | all | the "where" of parts (default: `name`; none for shelf sources, whose paths are absolute) |
| `namespace` | git, dir, web | the namespace every file goes to |

### Private settings: `<name>.local.toml`

Read after the sources file, for what should not be in version control (private folders, other servers):

- a source with the same name replaces the shared one; new names are added after the shared ones;
- `[rag]`, `[text]`, `[extract]`, `[web]` and `[kinds]` keys replace the shared ones;
- `walls` replaces the list; `roots` are added to the shared ones.

Keep secrets in the environment or `.env` (`token_env`, `api_key_env`), never as values in either file: both are shown
on the screen.

### Walls

`walls = ["private"]` lists first namespace segments that are kept apart. A source mapped under `private.*` may only
send to `private.*`, and no other source ever sends there. A folder setting that breaks this stops the files below it
with an error rather than guessing. On the screen, what is behind a wall is hidden until that wall is picked.

## Git

```toml
[[source]]
name = "docs"
type = "git"
url = "https://example.org/team/docs.git"
branch = "main"
token_env = "GIT_TOKEN"             # optional: the environment variable holding a token
token_auth = "token"                # token (Forgejo, Gitea), bearer, or basic (GitHub: user x-access-token)
namespace = "team.docs"
label = "git/team/docs"             # shown in "Source:" lines
```

A shallow clone in `<data>/cache/git/<name>`. A push webhook can run it at once ("Schedule" below).

## Folders: `dir`, `shelf`, `shelves`

| Type | What | Keys |
|---|---|---|
| `dir` | one namespace from one folder, or from a list of them | `path` (with a list, ids start with each folder's name), `namespace` |
| `shelf` | a table of namespaces and their folders | `[source.map]`: namespace -> folder or list of folders, read in the file's order; `sub`: appended to every namespace (`math` + `book` -> `math.book`) |
| `shelves` | every folder under `path` whose name is a namespace | `path`; `prefix`: put before the name; `only`: keep names containing `.<only>.` |

```toml
[[source]]
name = "books"
type = "shelf"
sub = "book"
include = ["**/*.pdf", "**/*.epub"]
prefer = ["epub", "pdf"]
[source.map]
"math.algebra" = ["/srv/books/math/algebra"]
```

### A namespace for one folder or file

In a shelf source, a `.rag.toml` sets the namespace of the files below its folder:

```toml
namespace = "math.algebra"          # this folder and below (shelf = is read too)
[[file]]
path = "Galois*.pdf"                # fnmatch, relative to this folder
namespace = "math.galois"
```

The same can be set in the source itself, without writing into the folders (this is what the screen does):

```toml
[source.folders]                    # folder -> namespace
"/srv/books/math/algebra" = "math.algebra"
[source.files]                      # one file -> namespace (exact path)
"/srv/books/math/algebra/Galois.pdf" = "math.galois"
```

`files` comes first, then the nearest setting above a file. In one folder, the source's `folders` wins over a
`.rag.toml`, and a `.rag.toml` over `[source.map]`. An entry of `folders` or `files` with a bad name is left out with
an error; a `.rag.toml` that cannot be read stops the files below it. `kurag-sync shelves` shows the result per folder
and which setting decided it.

## How files are read

| File | Parts |
|---|---|
| Markdown (`.md`) | one per `## ` section outside code fences; the text before the first is `[text] intro` |
| PDF | one per page, through `pdftotext` |
| EPUB | one per chapter of the spine |
| anything else | the whole file, as plain text |

- PDF pages and EPUB chapters with fewer than 50 letters are left out (scans without a text layer), unless the source
  has `[source.ocr]`.
- Parts are cut into **chunks** of at most 1,500 characters at paragraph breaks. Each chunk after the first starts with
  "title › section", then the `### ` to `###### ` headings open at that point ("title › section › 2 Setup › 2.1
  Install"), so a chunk far below its heading still says what it is about.
- A Markdown file whose YAML front matter has the top-level property **`rag: false`** is not indexed. One that was is
  removed on the next run; removing the property adds it again.
- `kurag-sync text --file F` prints the text a file gives.

Only what changed is sent: a file with the same size and time is not opened, and a part with the same text is not
sent ([architecture.md](architecture.md#sync-client)).

## Web pages: `web`

```toml
[[source]]
name = "tool-docs"
type = "web"
namespace = "it.docs"
every = "1d"
urls = ["https://docs.example/intro.html"]     # pages
links = "/srv/links/tool-docs.md"              # and/or a file of URLs (a Markdown link list; <!-- --> left out)
feed = "https://blog.example/feed.xml"         # and/or RSS or Atom: the items' pages (one or a list)
sitemap = "https://docs.example/sitemap.xml"   # and/or its pages (one level of sitemap index)
```

| Key | Default | Meaning |
|---|---|---|
| `newest` | all | only each feed's newest items (some feeds list their whole past) |
| `max_pages` | 200 | at most this many pages per run |
| `fetch` | `download` | keep a copy of each page, or `reference`: keep only the knowledge (below) |
| `dir` | the cache | with `download`: keep the pages in this folder (under a root, writable by kurag-sync) |
| `on_gone` | `keep` | `delete` removes pages that answer 404 or 410 three runs in a row, or that the lists no longer name |
| `interval` | 1.0 | seconds between requests to one host; a longer `Crawl-delay` in robots.txt wins |
| `extract` | trafilatura | the command that makes Markdown from HTML (below) |
| `render`, `renderer`, `render_min` | | pages that need their JavaScript (below) |

**Fetching.** robots.txt is obeyed (the group naming `kurag-sync`, else `*`; the longest matching rule wins). A page is
asked with its ETag and Last-Modified, so an unchanged page is not read again. A failed fetch, a failed command or an
empty extraction keeps the last good copy. A list that could not be read in a run does not count its pages as no
longer named. Pages are fetched in a dry run too; nothing is sent.

**HTML to Markdown.** `extract` is a command that reads HTML on stdin and writes Markdown on stdout, with the URL in
`KURAG_URL`. The default is trafilatura's CLI (`trafilatura --output-format markdown --formatting --with-metadata
--no-comments`; Python, `pip install trafilatura`, included in the `sync` image): on Japanese technical pages it kept
headings and code intact where others broke them. PDFs and plain text are kept as they are.

**Where a hit comes from.** Parts and chunks of a web page name the page's URL as their source, so search results and
answers show the URL, not the cached file.

### Following a site's links

```toml
[source.crawl]
start = "https://docs.example/guide/"          # one URL or a list
depth = 2                                      # links away from a start page (default 2; 0: the start pages only)
include = ["https://docs.example/guide/"]      # URL prefixes, or patterns with * (default: under each start page's folder)
exclude = ["*/old/*"]                          # left out even when included
```

Links (`<a href>`) are followed breadth-first on the start pages' hosts only. Pictures, styles, scripts, archives and
media are not followed. The pages count toward `max_pages`; links past it are counted in the log and not taken this
run. The links of an unchanged page are remembered, so the crawl goes on through it. A crawl that was cut short does
not count the pages it did not reach as no longer named.

### Keeping a copy, or only the knowledge

| `fetch` | On disk | When |
|---|---|---|
| `download` | every page, as `<host>/<path>.md` in the cache or `dir` | the pages may go away, or you want to read them |
| `reference` | only what is needed to see a change (URL, ETag, Last-Modified, a hash) | the data is large and a copy is not worth the disk |

A source can switch either way without sending anything again. The price of `reference`: a change of how chunks are
made cannot re-read unchanged pages (delete the source's `state.json` to fetch everything again), and a page gone from
the web cannot be read again.

### Pages that need JavaScript

kurag-sync has no browser. It asks a **renderer**: a service that answers `GET <prefix><the page's URL,
percent-encoded>` with the page's HTML after its scripts ran. Set it once for every web source:

```toml
[web]
renderer = ["http://127.0.0.1:9680/render?engine=lightpanda&url=", "http://127.0.0.1:9680/render?engine=chromium&url="]
```

| `render` | Does |
|---|---|
| `auto` (default with a renderer) | fetches the plain page first; when its text is shorter than `render_min` characters (default 200), asks the renderers in turn and keeps the first long enough, else the longest |
| `always` | every HTML page goes to the renderers, without a conditional request |
| `never` | no rendering |

`render`, `renderer` and `render_min` can be set per source too. `backends/renderer` is such a service
([deployment.md](deployment.md#renderer-for-web-pages)). It fetches any URL it is given, so publish it only where
kurag-sync runs.

### Papers

```toml
[source.papers]
from = "hf-daily"                  # Hugging Face Daily Papers
after_days = 3                     # days at least this old (their upvotes have settled)
days = 7                           # this many days back from there
take = 50                          # upvotes at least: taken
consider = 20                      # upvotes at least (below take): asked to the judge, if there is one
[source.papers.judge]              # optional: an LLM scores the borderline papers
genres = "judge-genres.md"         # a file: the genres and their weights (high, mid, low, none), in your words
take = 7                           # score at least (1 to 10): taken
max = 20                           # at most this many new judgements a run
```

Each paper taken is fetched from arXiv's HTML version, or its abstract page when there is none. Its front matter gets
`arxiv`, `title`, `upvotes`, `daily_papers` (the day it was listed) and `organization`. arXiv's robots.txt asks for 15
seconds between requests, which is obeyed.

The judge uses `[extract]`'s model. It reads the title and abstract with your genres file and answers a genre, its
weight, a score and a reason. A paper is judged once (`cache/web/<name>/judged.json`); when no machine is free, the
rest waits for the next run.

### Releases

```toml
[source.releases]
newest = 10                                               # releases per repository (default 10)
skip = ["rc", "alpha", "beta", "nightly", "dev", "pre"]   # words of tags left out (the default)
forgejo_hosts = ["codeberg.org"]                          # Forgejo / Gitea hosts (the default); github.com always
max_chars = 100000                                        # notes cut at this many characters (default)
```

Repository links in `urls` and `links` (`https://github.com/<owner>/<repo>`) then give the newest releases of that
repository, one file each at `<name>/<tag>.md`, instead of the page. `<name>` is the link's name in the list. Each file
starts with the name, tag and date, so a hit says which version it is about. Tags with a `/` (sub-packages) are left
out. Notes that only point to a file in the repository are replaced by that file.

### Wikipedia

```toml
[source.mediawiki]
max_pages = 3000                                 # articles per category link (default)
max_chars = 100000                               # articles cut at this many characters (default)
# api = "https://{lang}.wikipedia.org/w/api.php"
```

A link to an article gives its plain text at `<name>/<Title>.md`, with `source`, `revision` and the license under its
heading. A category link (`Category:<Name>`) gives every article of the category; `#depth=N` takes subcategories N−1
levels down. An article's text is asked for only when its revision changed, with `maxlag` and `Retry-After` obeyed
(Wikimedia's API etiquette). A file already there at the same revision is taken as it is.

## OCR of scanned PDFs

```toml
[source.ocr]
skip = ["academic.math", "academic.phys"]   # namespaces left out, with what is below them (default none)
lang = "jpn+eng"                            # Tesseract languages (default)
share = 0.5                                 # OCR a PDF when at least this share of its pages has no text (default)
# command = ["sh", "-c", "...", "ocr", "{file}", "{page}", "{lang}"]   # default: pdftoppm (300 dpi) | tesseract
```

A PDF whose pages mostly have no text layer gets those pages read one at a time by a command, which writes the page's
text to stdout. Pages with text keep it, and PDFs with text are not touched. The default needs `pdftoppm` and
Tesseract (`tesseract-ocr`, `tesseract-ocr-jpn`; both in the `sync` image).

OCR is slow, so it stops with the source's `max_minutes` and goes on from the next page in the next run; until a book
is finished it keeps its old parts. A failing command counts as an error of the run, and the book is tried again.

### Books with formulas: a vision model

Tesseract breaks formulas. These namespaces can be read by a vision model instead:

```toml
[source.ocr.model]
namespaces = ["academic.math", "academic.phys"]   # these (and below) are read by the model, the rest by the command
model = "ibm-granite/granite-docling-v2-500m"     # its name on the server
key_env = "OCR_API_KEY"                           # the servers' bearer key, from the env file (optional)
urls = ["http://gpu-host:8095/v1"]                # fixed OpenAI-compatible servers
# prompt = "<doclang>"   dpi = 144   parallel = 2   max_tokens = 8192   (defaults)

# or, instead of urls, machines leased from a tasukeai scheduler:
[source.ocr.model.lease]
url = "http://tasukeai:9660"
job = "ocr"                                       # a spread job whose endpoint is the machine's server (default)
count = 4
```

Each scanned page is sent as an image to `<server>/chat/completions`. The answer is DocLang, the page markup of the
Granite Docling v2 models, which becomes Markdown: formulas stay LaTeX (`$…$`, `$$…$$`), tables become `|` rows, page
headers, footers and pictures are left out. `parallel` pages go to each server at a time. Changing the model, the
prompt or `dpi` reads those books again.

Servers:

- **Apple silicon**: [mlx-vlm](https://github.com/Blaizzy/mlx-vlm), `python -m mlx_vlm.server --port 8095` with
  `MLX_VLM_SERVER_API_KEY` set. This is the one tested.
- **NVIDIA**: Docling's own pipeline names vLLM (`vllm serve ibm-granite/granite-docling-v2-500m`); not tested here.
- Ollama's `ibm/granite-docling:258m` is the older model: it broke formulas, and Ollama's OpenAI-compatible route
  dropped its markup.

Speeds: [measurements.md](measurements.md#ocr).

## Schedule

| Key | Example | Meaning |
|---|---|---|
| `cron` | `"0 3 * * *"` | 5 fields, local time. The minute is not used: a matching hour runs once |
| `every` | `"30m"`, `"1h"`, `"2d"` | time since the last run, with 10 minutes of slack |
| `at` | `4` | the hour of the day an `every` source may run |

They go in the source or in its kind (`[kinds.<kind>]`), and the screen can change them. kurag-sync decides what is
due. Two ways to run it:

- **`kurag-sync work`**, resident: every minute it reads the sources file and the screen's changes again, runs what is
  due and what was asked for, and reports each source's last and next run. The screen's "Run now", adding a source with
  a try, and webhooks need it.
- **`kurag-sync run --due`** from an outside timer once an hour (systemd, cron, a Kubernetes CronJob).

Runs wait for each other through one lock, so both can be used together.

**Run one now**: the button on the source's page, `POST /sources/<name>/run` (with `{"minutes": 3}` for a short try),
or `kurag-sync run --source <name> --minutes 3`.

**Run on push**: point a webhook of Forgejo, Gitea or GitHub at `POST /hooks/forgejo`, signed with the server's
`HOOK_SECRET`. Every git source whose `url` is the pushed repository is queued.

## Knowledge graph extraction

An LLM reads each chunk once and sends back the entities and relations in it
([search.md](search.md#knowledge-graph)). It is optional: search works without it.

```toml
[extract]
model = "gemma4:12b-it-qat"
api_base = ["http://gpu1:11434/v1", "http://gpu2:11434/v1"]   # one per machine; list one twice for twice the requests
api_key_env = "LLM_API_KEY"         # if the API needs a key
json_mode = "schema"                # schema (default), object, or none
reasoning_effort = "none"           # for a model that thinks first (absent: not sent); the paper judge uses it too
parallel = 1                        # requests at a time per API base
minutes = 50                        # stop after this long (all namespaces together); the rest goes on next time
namespaces = ["it.docs", "academic.ml"]   # in this order
cron = "0 0-2,4-23 * * *"           # kurag-sync work runs it on this schedule (cron / every / at)

[extract.lease]                     # machines leased from a tasukeai scheduler instead of api_base
url = "https://tasukeai.example"
job = "extract"                     # the job whose slots to take (its endpoint = the machine's model server)
count = 4                           # at most this many slots
renew_seconds = 180
key_env = "TASUKEAI_API_KEY"        # if tasukeai needs a key
```

By hand: `kurag-sync extract --namespace it.docs --limit 10`, or "Extract now" on the jobs page. Options on the command
line win over the file.

- A chunk counts as done once its result is on the server, so a stopped run goes on where it left off.
- A chunk's text is cut at 6,000 characters; an answer holds at most 15 entities and 20 relations.
- A request waits up to 300 s and is retried after 15 and 60 s when the API cannot be reached or answers 5xx.
- A chunk is asked once more at temperature 0.7 when the model repeated itself or its answer is not JSON: at
  temperature 0 the same text fails the same way every time.
- A model that thinks before it answers needs `reasoning_effort = "none"`, or a chunk may not finish in time.

**Which model servers**, in this order: `--api-base`; `--api-bases-file` (read again before every batch, "URL" or
"URL 2" per line, so machines can be added or taken out of a running extraction); `[extract.lease]`; `api_base`.

**With leases**, kurag-sync takes up to `count` free machines from [tasukeai](https://github.com/otaqq/tasukeai) and
renews them while it works. A machine taken back gets no new chunk; the run goes on with the others and ends when none
is left. None free is not an error: the next run tries again. Sources with a paper judge that are due at the same time
run before the extraction, since it may hold the only free machine for long.
