# kurag — measurements

The numbers behind kurag's defaults and the sizing advice in [operations.md](operations.md). Everything was measured
on copies of real data (Japanese and English books, notes and technical documentation), embedded with a
768-dimension model. Each table states its size and machine. They say how the choices compare; your data will give
other numbers.

## Memory

| Part | Grows with | Measured |
|---|---|---|
| kurag, `memory` backend | the vectors of the namespaces opened: about `dims` bytes per chunk (8-bit) plus fixed overhead | 320–330 MB resident with 263,000 chunks open (vectors 202 MB); 351 MiB with 285,000 |
| kurag, `txtai` or `helixdb` backend | SQLite page cache and open namespaces only: up to 256 KiB of page cache per open namespace (`pragma cache_size`) | 127 MiB with 326,000 chunks in 53 namespaces, after searching all of them; 14 MiB just after start. With SQLite's default cache (2,000 KiB) 82 namespaces held 208 MiB; reading every table of the same 82 databases took 164 MiB of cache with the default and 29 MiB with 256 KiB |
| kurag-txtai | its indexes: about `dims` bytes per chunk (SQ8) plus Python, numpy and faiss | 380 MiB with 326,000 chunks |
| HelixDB | its caches (it sizes them from the memory it may use) | 1.2 GiB with 47,000 chunks (vectors only), 340–410 MiB more as graph backend |

Each open namespace keeps its SQLite connection, and so its page cache, for the life of the server; that is why the
cache is kept small. The file's pages stay in the OS page cache: a query over 82 namespaces (full-text match and its
chunks) took a median 13.0 ms with SQLite's default cache and 13.8 ms with 256 KiB, once the files were in the OS
cache (30 queries).

## Disk

| What | Per chunk (768 dims) | Measured |
|---|---|---|
| kurag data folder: text, full-text index, float16 vector copy (1.5 KB), similarity edges, knowledge graph | about 5.5–6 KB with typical 1,000–1,500-character chunks | 1.9 GB for 326,000 chunks in 53 namespaces |
| kurag-txtai indexes (SQ8) | about 0.8 KB | 245 MB for the same |
| sync client caches (extracted PDF/EPUB text, git trees) | the source text | 0.5 GB for 1,086 files (mostly books) |

## Search latency

4 vCPU, 16 GB, `VECTOR_BACKEND=txtai`, 53 namespaces, 326,000 chunks, 10 Japanese questions, limit 5, embedding
through a local proxy (27 ms p50 for one query):

| Scope | vector p50 | text p50 | hybrid p50 |
|---|---|---|---|
| one small namespace (272 chunks) | 31 ms | 3 ms | 33 ms |
| a subtree of 17 namespaces | 278 ms | 26 ms | 319 ms |
| all 53 namespaces | 371 ms | 57 ms | 449 ms |

On one namespace of 33,000 chunks (2 vCPU, 77 questions): vector 37–62 ms, hybrid 53–175 ms depending on the backend.
`graph: n` adds milliseconds, `kg: n` tens of milliseconds in SQLite.

`GET /unused` over 84 namespaces (460,000 chunks, 4,990 files): 14 s the first time (opening the namespaces), 0.6 s
after that.

## Reading and filling

- Reading 1,086 files again (209,085 parts, most of them PDF pages; text from the cache): 2 min 57 s.
- Filling an external vector index from the stored vectors: 3 s for 47,000 vectors into txtai, 14 s for 326,000; 50 s
  for 47,000 into HelixDB.

## 8-bit vectors

77 questions, 263,260 chunks in 48 namespaces, against exact search over the float16 copies (`kurag recall`):

| | recall@5, one namespace | top-1 exact | recall@5, over a tree | top-1 exact |
|---|---|---|---|---|
| faiss SQ8 (through txtai) | 99.2 % | 100 % | 99.2 % | 98.7 % |
| one fixed scale (x 127) for every dimension | 97.1 % | 94.8 % | 96.9 % | 92.2 % |
| a range per dimension (what kurag does) | 99.0 % | 100 % | 99.2 % | 100 % |

The components of a 768-dimension unit vector are small (typical size 1 / sqrt(768) = 0.036), so one fixed scale
leaves most of the 255 steps unused. A range per dimension costs the same time and memory.

## Vector index backends

Measured on copies of five real namespaces (47,313 chunks, 768 dimensions; four of them with the 77 questions of
an eval set, and the largest, 33,265 chunks, searched with 20 of the questions), each backend on its own copy of the
same data, the same machine (2 vCPU) and the same embedding API; recall against exact search over the float16
copies (`kurag recall`):

| | memory | txtai | HelixDB |
|---|---|---|---|
| recall@5, 77 questions / top-1 the exact one | 99.0 % / 100 % | 99.7 % / 98.7 % | 99.7 % / 100 % |
| recall@5 on the largest namespace / top-1 | 98.0 % / 100 % | 100 % / 100 % | 97.0 % / 95.0 % |
| vector search p50, 77 questions / largest namespace (embedding of the question included) | 37–40 / 59–62 ms | 50 / 45 ms | 142 / 247 ms |
| hybrid search p50, 77 questions / largest namespace | 53–57 / 155–175 ms | 65 / 151 ms | 157 / 322 ms |
| filling the index from the copies (47,313 vectors) | 1 s (loading) | 3 s | 50 s |
| memory | kurag 53 MB | kurag 17 MB + service 95 MiB | kurag 17 MB + server 1.2 GiB |

Hybrid search agreed with the memory backend on 99.2 % (txtai) and 99.5 % (HelixDB) of the top 5 over the 77
questions, with the same first hit for every question.

HelixDB's memory is mostly its caches (960 MiB budgeted of the 1.5 GiB the container could use).

Its HNSW search widens with the number of hits asked for: on 33,000 vectors, recall@5 was 81 % when asking for 5 or 50
hits, 91 % for 200 and 99 % for 800, its cap. kurag therefore asks for 800 and keeps the best k.

## Graph backends

Measured on copies of five real namespaces (47,313 chunks, 365,768 similarity edges, 15,739 entities, 28,785
relations, 41,939 mentions; 2 vCPU, a spinning disk under HelixDB), the same 77 questions to two servers on the same
data, one per backend:

| | SQLite | HelixDB |
|---|---|---|
| results (graph expansion, knowledge graph in search, `/kg/search` depth 2) | | the same as SQLite, all three |
| hybrid with `graph: 5`, p50 / p95 | 59 / 111 ms | 93 / 157 ms |
| hybrid with `kg: 2`, p50 / p95 | 68 / 162 ms | 238 / 1,171 ms |
| `/kg/search` depth 2, p50 / p95 | 14 / 27 ms | 143 / 674 ms |
| knowledge-graph upsert of one chunk's extraction | 0.01–0.02 s | 0.4–0.6 s |
| upsert of two chunks / delete by prefix | 0.10 / 0.06 s | 0.85 / 1.0 s |
| filling the copy | | 166 s |
| memory | in kurag (59 MB) | kurag 58 MB + server 338–409 MiB |

The same on a machine with a local SSD under both (HelixDB's own diagnostics: "local SSD", no warning), p50:
graph 47 / 68 ms, kg 55 / 208 ms, `/kg/search` 6 / 108 ms (SQLite / HelixDB); filling 160 s; HelixDB 395–669 MiB.
The SSD made HelixDB a fifth to a third faster, not as fast as SQLite. Where the time goes, query by query on that
machine: an empty query (`RETURN 1`) takes 1.5 ms over HTTP; looking up 5 entities by an indexed id list 39 ms;
one step of relations from them 165–235 ms; the chunks mentioning them 255 ms. A depth-2 `/kg/search` sends four
or five such queries. So the cost is HelixDB reading node by node in this version and this use, not the disk and
not the round trips; SQLite answers the same from tables in the page cache in about a millisecond.

## Knowledge graph in search

Does `kg: n` find more on questions whose answer needs two chunks of different documents? Pairs of chunks sharing a
rare term were picked without the knowledge graph (picking them by the graph would favour it), an LLM of another
family than the extractor wrote one question per pair, and a second look kept only questions neither chunk answers
alone. Hybrid search, limit 5, graph 2, against the two source chunks, kg 0 / 1 / 2:

| Set | Questions | Both chunks found | Recall |
|---|---|---|---|
| technical notes, dev | 9 | 0.44 / 0.22 / 0.33 | 0.72 / 0.61 / 0.67 |
| technical notes, test | 9 | 0.56 / 0.56 / 0.56 | 0.78 / 0.78 / 0.78 |
| books on Kubernetes, dev | 15 | 0.27 / 0.27 / 0.27 | 0.63 / 0.57 / 0.57 |
| books on Kubernetes, test | 15 | 0.20 / 0.20 / 0.20 | 0.47 / 0.50 / 0.50 |

The knowledge graph did not find more of the second chunk, and on the dev sets it pushed found chunks out of the
results (the reached chunks take places in the fused list; why exactly is not checked). The sets are small (one
question is 7 to 11 points), so this says "no gain seen", not "harmful". `kg` stays off by default.

## The graph view

47 namespaces, mostly books, up to 33,000 chunks, 4 vCPU: drawing the sections around a hub the first time, labels
included, took 138 ms at the median and 1.0 s at most; drawn again, 10 ms and 19 ms. Listing the hubs takes up to
0.85 s on the largest namespaces. The 60 entities around one entity (3,074 chunks, 9,220 entities): 0.05 s.

## OCR

| Reader | Machine | Per page | Result |
|---|---|---|---|
| Tesseract 5.5 (OCRmyPDF) | 4-core CPU | 2.9 s (Japanese), 0.6 s (English mathematics) | prose readable, formulas broken |
| granite-docling-v2-500m (mlx-vlm 0.8.4) | Apple M4, 16 GB | 11–14 s alone, 7 s two at a time; about 2.1 GB | formulas inside sentences as LaTeX |
| the same | Apple M5 | 9.6 s | the same |
| granite-docling-v2-2b | Apple M4, 16 GB | about 52 s; 5.8 GB | much the same reading |

144 dpi for the models, one scanned book each. A scanned Japanese physics book took 9.3 s per page with the 500m model;
numbered display formulas and Japanese prose read well.

## Knowledge graph extraction

7 chunks on a 16 GB Apple silicon machine:

| | gemma4:12b-it-qat, `reasoning_effort = "none"` | gemma3:12b |
|---|---|---|
| Per chunk | 65 s | 73 s |
| Relations found | 71 | 71 |
| Relations naming something not in the answer's entities | 4 | 19 |

Without `reasoning_effort = "none"`, gemma4 did not finish one chunk in 300 s.

## Papers

Hugging Face Daily Papers over 30 days (936 papers): 39 papers a day at the median, 11 upvotes at the median; 9.7
papers a day with 20 upvotes or more, 2.8 with 50 or more. A paper in HTML is about 100,000 characters and 20 headings.

## Measuring yourself

`kurag recall` judges a quantization or an index, `compare` two servers side by side
([development.md](development.md#tools-for-comparing-and-measuring)). Send `"count": false` with test searches so that
they do not count as uses of the files.
