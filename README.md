# kurag

A retrieval server for RAG: search your own documents by meaning and by words, from one small binary. It comes with a
client that keeps it in step with your files and web pages, and with a screen to see what is inside.

The name is *kura* (蔵, storehouse) + *RAG*.

![The search page: a question, the chunks that came back and their scores](docs/images/search.png)

## What it does

- **Hybrid search**: vectors and full text, fused by rank. Japanese and Chinese are found as well as languages with
  spaces.
- **Namespaces**: one index per shelf (`books.math.algebra`); search one, several, or everything under one.
- **Reads your sources** (`kurag-sync`): folders, git repositories, PDF, EPUB, scanned books through OCR, web pages,
  feeds, whole sites, releases, Wikipedia. Only what changed is sent.
- **Graphs**: links between similar sections, and a knowledge graph an LLM of your choice extracts.
- **A screen**: search, graphs, sources, schedules and jobs in the browser, in English and Japanese.
- **Small**: SQLite inside, one binary, about 330 MB of memory for 263,000 chunks. The vector index can move to txtai
  (faiss) when the data outgrows that.

![The graph page: sections of the documentation linked by similarity](docs/images/graph.png)

## Quick start

kurag needs an OpenAI-compatible embedding API, such as [Ollama](https://ollama.com) (`ollama pull embeddinggemma`).

```sh
docker run -d --name kurag -p 9650:9650 -v kurag-data:/data --add-host host.docker.internal:host-gateway \
  -e API_KEY=change-me -e UI_USER=me -e UI_PASSWORD=change-me-too \
  -e EMBED_URL=http://host.docker.internal:11434/v1 -e EMBED_MODEL=embeddinggemma ghcr.io/otaqq/kurag
```

Add a text and search it:

```sh
curl -s localhost:9650/upsert -H 'X-API-Key: change-me' -H 'Content-Type: application/json' -d '{
  "namespace": "notes",
  "documents": [{"id": "notes:a.md#Intro#0", "text": "kurag keeps chunks in SQLite.", "source": "a.md"}]}'
curl -s localhost:9650/search -H 'X-API-Key: change-me' -H 'Content-Type: application/json' -d '{
  "query": "where are chunks stored?", "namespaces": ["notes"], "mode": "hybrid", "limit": 5}'
```

The screen is at <http://localhost:9650/ui>. **[Getting started](docs/getting-started.md)** goes on from here to your own
documents.

## Documentation

| | |
|---|---|
| **Use it** | |
| [Getting started](docs/getting-started.md) | from nothing to searching your documents |
| [The screen](docs/screen.md) | what each page is for |
| [Sources](docs/sources.md) | what kurag-sync can read, OCR, schedules, knowledge graph extraction |
| [HTTP API](docs/api.md) | every route, request and answer |
| **Run it** | |
| [Deployment](docs/deployment.md) | Docker Compose, Kubernetes (Helm), systemd, upgrades, backups, security |
| [Configuration](docs/configuration.md) | the server's settings, engines, kurag-sync's commands |
| [Operations](docs/operations.md) | memory, disk, speed, metrics and alerts, troubleshooting |
| **Understand it** | |
| [How search works](docs/search.md) | terms, scores, quantization, fusion, graphs |
| [Architecture](docs/architecture.md) | the parts and how they talk |
| [Design](docs/design.md) | why it is built this way |
| [Measurements](docs/measurements.md) | the numbers behind the defaults |
| [Development](docs/development.md) | build, tests, CI, releases |

The HTTP API (version 1) is stable. Releases are on
[GitHub](https://github.com/otaqq/kurag/releases).

## License

Apache License 2.0 ([LICENSE](LICENSE), [NOTICE](NOTICE)). The screen bundles Preact (MIT), htm (Apache-2.0) and
Cytoscape.js (MIT); see [ui/vendor/README.md](ui/vendor/README.md).
