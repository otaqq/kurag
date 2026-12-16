# kurag — getting started

From nothing to searching your own documents in the browser, with Docker Compose. Other ways to run it (Kubernetes,
systemd, from source) are in [deployment.md](deployment.md).

```mermaid
flowchart LR
  a["1. an embedding API"] --> b["2. start kurag"] --> c["3. add documents<br/>with kurag-sync"] --> d["4. search<br/>in the browser or over HTTP"]
```

## 1. An embedding API

kurag turns text into vectors through any OpenAI-compatible API. With [Ollama](https://ollama.com) on the same machine:

```sh
ollama pull embeddinggemma
```

Ollama listens on 127.0.0.1 only by default. For kurag in a container to reach it, let it listen on the Docker
network too (`OLLAMA_HOST=0.0.0.0`; keep a firewall in front).

Pick the model before you add much: all namespaces use the same one, and changing it means sending everything again.

## 2. Start kurag

```sh
git clone https://github.com/otaqq/kurag.git && cd kurag
cat > docker/.env <<'EOF'
KURAG_API_KEY=change-me
KURAG_UI_USER=me
KURAG_UI_PASSWORD=change-me-too
EMBED_URL=http://host.docker.internal:11434/v1
EMBED_MODEL=embeddinggemma
EOF
docker compose -f docker/compose.yaml up -d
curl -s localhost:9650/health        # {"namespaces":[],"ok":true}
```

## 3. Add documents

kurag-sync reads your sources and sends what changed. Tell it what to read in `docker/sync/sources.toml`. This one reads
kurag's own documentation from git, once an hour:

```sh
mkdir -p docker/sync
echo 'RAG_API_KEY=change-me' > docker/sync/.env      # the KURAG_API_KEY above
cat > docker/sync/sources.toml <<'EOF'
[rag]
url = "http://kurag:9650"

[[source]]
name = "kurag-docs"
type = "git"
url = "https://github.com/otaqq/kurag.git"
namespace = "docs.kurag"
include = ["README.md", "docs/*.md"]
every = "1h"
EOF
docker compose -f docker/compose.yaml --profile sync up -d
docker compose -f docker/compose.yaml logs -f sync    # Ctrl+C when it has sent its chunks
```

The first start builds kurag-sync's image, which takes a few minutes.

**Your own folders.** Mount them into the `sync` service in `docker/compose.yaml`, read-only and at the same path
(`- /srv/docs:/srv/docs:ro`), then add a source:

```toml
[[source]]
name = "my-docs"
type = "dir"
path = "/srv/docs"
namespace = "docs.mine"
include = ["**/*.md", "**/*.pdf"]
every = "1h"
```

You can also do this in the browser: *Roots* → choose the folder, then *Sources* → *Add a source*.

## 4. Search

**In the browser**: open <http://localhost:9650/ui> and log in as `me`. *Search* shows the chunks that come back and why;
*Graph* shows what is close to what. Every page is described in [screen.md](screen.md).

**Over HTTP**, as your LLM proxy or agent would:

```sh
curl -s localhost:9650/search -H 'X-API-Key: change-me' -H 'Content-Type: application/json' -d '{
  "query": "how are Japanese words found?", "namespaces": ["docs"], "mode": "hybrid", "limit": 3}'
```

**Without kurag-sync**, any program can add text:

```sh
curl -s localhost:9650/upsert -H 'X-API-Key: change-me' -H 'Content-Type: application/json' -d '{
  "namespace": "notes",
  "documents": [{"id": "notes:a.md#Intro#0", "text": "kurag keeps chunks in SQLite.", "source": "a.md"}]}'
```

## Where next

| You want to | Read |
|---|---|
| read web pages, books, scans, releases, Wikipedia | [sources.md](sources.md) |
| choose how to search (`hybrid`, `graph`, `kg`) | [api.md](api.md#post-search), [search.md](search.md) |
| have an LLM build a knowledge graph | [sources.md](sources.md#knowledge-graph-extraction) |
| run it for real: TLS, backups, upgrades | [deployment.md](deployment.md) |
| know how much memory it needs | [operations.md](operations.md#memory) |
