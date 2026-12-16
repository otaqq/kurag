# kurag — design

Why kurag exists, what it holds to, and the decisions behind it. How it is put together is in
[architecture.md](architecture.md); the numbers are in [measurements.md](measurements.md).

## Why

Most of a retrieval server for RAG is not the database engine. It is the layer on top: cutting Japanese into terms,
scoring and fusing hits, chunk ids and prefix deletes, the bookkeeping of a knowledge graph, the API. Clients depend on
that layer, and it should outlive any one engine. kurag is that layer, with the engine replaceable.

```mermaid
flowchart TD
  clients["Clients<br/>(sync tools, LLM proxies, agents)"] -->|HTTP API| layer
  subgraph layer["kurag: the retrieval layer"]
    api["API, auth, UI"]
    rules["chunk ids, namespaces, prefix delete"]
    text["tokenizer: words + CJK bigrams"]
    rank["scoring, RRF fusion, graph expansion"]
    kg["knowledge graph: todo / done, entities, relations"]
  end
  layer -->|backend trait| engines
  subgraph engines["engines (not written here)"]
    store["storage + transactions<br/>SQLite, Postgres, HelixDB, ..."]
    ann["ANN index<br/>HNSW, IVF, disk-based, ..."]
    bm25["full-text index<br/>FTS5, Tantivy, ..."]
  end
```

What it adds over an engine such as txtai or HelixDB: full-text scoring for Japanese and other languages without
spaces, stable chunk ids with delete by prefix, namespaces searched as a tree, a knowledge graph that knows where each
fact came from and what is still to extract, and a browser view of all of it.

Goals, in order:

1. **A stable API**, so that engines can change without touching clients.
2. **Small resident memory**: tens of megabytes plus the vectors, not a Python runtime.
3. **Grow past RAM**: 8-bit vectors, and an index that can live in another process or on disk.
4. **One binary** to ship: container image, release archive, systemd unit, Helm chart.

Not a goal: writing an ANN algorithm, a full-text engine or a storage engine.

## Principles

1. **The API is the product.** Engines change; what clients send and get back does not, except by new versions.
   Contract tests define it.
2. **Own the rules, borrow the engines.** Tokenizing, scoring, fusion, ids and deletes live in kurag, so they
   behave the same on every backend. Storage, ANN and BM25 come from existing engines.
3. **Measure before choosing.** An engine, an index type or a default changes only with numbers from real data
   (recall, RSS, latency), written down in the docs.
4. **Disk first, memory bounded.** Text, graphs and full-precision vectors stay on disk; memory holds quantized
   vectors or a bounded cache, and the docs state how memory grows with data.
5. **Multilingual from the start.** Japanese (no spaces) is searched as well as languages with spaces; tests
   include both.
6. **No hidden work.** No background LLM calls of its own: embedding happens on writes and queries, extraction
   (knowledge graph, memory) is done by clients that report what they learned. Every write is undoable by a
   prefix delete.
7. **Small to run.** One binary, one data folder, configuration in the environment; runs on a
   laptop, a VM or Kubernetes the same way.

## Decisions

### Rust

Searching is not where it pays off: the embedding call dominates a query. It pays off in resident memory, one static
binary, and building for amd64 and arm64 without a C++ toolchain. For the same reason, engines with C++ build
dependencies (faiss) stay in a process of their own.

### The sync client is part of kurag

Something has to turn files into chunks and keep them in step. That work talks only to the API, so it is the same for
every engine, and one rule is shared with the server: chunk ids are cut by the client and deleted by prefix on the
server. One workspace keeps that rule in one place. Clients talk HTTP, so others can be written in any language.

### SQLite is the truth, engines are copies

Chunks, edges, the knowledge graph and a float16 copy of every vector are always in SQLite. An external engine is
filled from it when its count or version differs, after a failed write, and on `/rebuild`. So an engine can be tried,
dropped or lost without sending anything again, and prefix deletes and provenance work the same with each.

### Exact vector search by default

Each namespace is searched exactly, over 8-bit vectors with a range per dimension. There is no index to build or tune,
and recall is that of faiss's SQ8. At a few hundred thousand chunks the embedding of the query costs more than the
search. Past what fits in memory, `VECTOR_BACKEND=txtai` hands the search to faiss.

### HelixDB stays an option

It was built as a vector and a graph backend and compared on real data. It gave the same answers more slowly, from a
larger process, also on an SSD, so SQLite and the in-memory index are the defaults. It stays selectable for graphs that
outgrow one process.

### The knowledge graph in search is off by default

On questions that need two documents, `kg: n` found no more answers than hybrid search with graph expansion. The sets
were small, so this says "no gain seen", not "harmful". `/kg/search` and the graph view use the knowledge graph in
any case.

### Extraction is a client's work

The server makes no LLM calls. It keeps the list of chunks to do and what was learned from each, so extractors can
stop, resume and share the work without keeping state.

### The screen changes sources, not the file

Changes made in the browser are kept on the server and laid over the sources file. The file stays what it is in version
control, every value shows where it comes from, and undoing a change is dropping it. The screen can only point a source
at folders under the roots: they are the boundary of what it can make kurag-sync read.

### Machines are chosen elsewhere

Extraction and OCR can use machines that are also used for other things.
[tasukeai](https://github.com/otaqq/tasukeai) decides which are free (its rules, priorities and holds); kurag takes
what it is given and gives it back. It is optional: fixed URLs work too.

## Contract tests

Black-box HTTP tests that run against any server with this API; they define what "the same API" means.

- Small namespaces in English and Japanese, with known answers: an exact term only text search finds, a paraphrase
  only vector search finds, a hiragana-only query, the prefix delete of a whole file.
- Checked: answers and their shapes, ordering, deletes reaching vectors, full text, edges and the knowledge graph,
  empty namespaces disappearing. Not checked: exact scores that depend on the engine.
- `fake-embed` stands in for the embedding API, so every server gets the same vectors and no model is needed.

How to run them: [development.md](development.md#contract-tests).

## Later

- **Agent memory**: users, sessions, memories with provenance, correction, decay and expiry.
- **Graph-prefiltered search**: walk the graph, then rank only the chunks reached.
- **A dictionary tokenizer** for Japanese as an option next to bigrams.
- **Several embedding endpoints**: a list tried in order, or a scheduler asked for free machines.
- **Per-client keys** with scopes.
- **More backends** only when a measured need appears.
