# kurag — the screen

The browser view at `/ui`: what each page is for and what you can do there. It is off until `UI_PASSWORD` is set
([configuration.md](configuration.md#server-kurag)). English and Japanese, chosen in the header.

| Group | Page | For |
|---|---|---|
| Find | [Home](#home) | what kurag holds and what it is doing |
| | [Search](#search) | searching, and seeing why each chunk came back |
| | [Graph](#graph) | what is around a section or an entity |
| Knowledge | [Sources](#sources) | what kurag-sync reads: add, change, turn off, run now |
| | [Roots](#roots) | the folders sources may point at |
| | [Namespaces](#namespaces) | the namespaces and their sizes |
| Run | [Jobs](#jobs) | running and ended work, the extraction's schedule |
| | [Settings](#settings) | the settings the server runs with (read only) |

Whoever has the login sees everything. The **Scope** in the header (shown when the sources file has `walls`) hides the
namespaces and sources behind a wall until that wall is picked: it keeps them apart on the screen, it does not protect
them.

## Home

Counts of namespaces and chunks, the running jobs with progress, speed and expected end, the newest ended jobs, and how
fresh each namespace is: when its files were last checked and read, and which have no text or failed.

### Machines

Shown when kurag-sync leases machines from [tasukeai](https://github.com/otaqq/tasukeai) for extraction or OCR
([sources.md](sources.md#knowledge-graph-extraction)). One card per machine: kurag's lease and job, another job's lease,
a hold, free, or not usable now and why.

- **Give back** ends one of kurag's leases. kurag-sync drops the machine at its next renew and goes on with the others.
  Leases of other jobs are not kurag's to end.
- **The switch** turns a machine off for kurag, for example while its GPU is needed for something else. kurag sets a
  hold in tasukeai for each of its jobs, with who and when in the note; turning it on ends those holds and no others.
  Another tool's work of the same jobs is kept out as well.
- The folded table shows where kurag's jobs are installed and the rules that keep each machine out.

The tasukeai address comes from the sources file's leases; `TASUKEAI_URL` and `TASUKEAI_JOBS` override it. Which machine
gets which work stays tasukeai's decision (its rules, priorities and holds). A tasukeai behind a private CA: mount the
CA bundle into the container.

## Search

What a client gets from `/search`, to read and to see why.

| Choice | Does |
|---|---|
| Namespaces | one or more, each with everything under it; none: all |
| hybrid / vector / text | both searches fused by rank / close in meaning / the query's words |
| Chunks | how many to return |
| Add linked, at least | also add chunks linked to the ones found, at least this similar |
| Knowledge graph steps | walk from the entities named in the query |

Each chunk shows its scores, namespace, file or page, and a link to the graph around it. The address holds the search,
so it can be shared and the back button works. Searches here do not count as uses of the files.

## Graph

A namespace drawn around one thing, in two views:

- **Similar sections**: sections (a heading, a page) linked because their text is close. Pick one from the most linked
  sections, or search.
- **Knowledge graph**: entities and the relations an LLM found between them, when the namespace has been extracted. An
  entity's or a relation's panel lists the sections it was found in.

Double-click a dot to draw around it. *Steps* sets how far to go, *Edge similarity* how close sections must be.

## Sources

The sources from kurag-sync's file and those added here, grouped by kind. A source's page shows every key with where its
value comes from.

**Change one.** Turn it off, change its schedule, namespace or any other key, or edit the whole source as TOML. The
changes are kept on the server and laid over the file from the next run; the file is never written. *Back to TOML* undoes
one, *All back to TOML* every one. *Export the changes as TOML* gives the blocks to put into the file.

**Run one now**, for its whole length or a few minutes. `kurag-sync work` must be running.

**Add one.** First the kind:

| Kind | You give | Becomes |
|---|---|---|
| Folder | folders under the roots, the kinds of file, one namespace | a `shelf` source |
| URL, downloaded | a URL; kurag-sync looks at it and offers its feeds, sitemaps, links, or following the site | a `web` source that keeps the pages |
| URL, reference only | the same | a `web` source that keeps only the knowledge |

Then a schedule. *Try* reads the first pages or counts the files and sends nothing. Other types (`git`, `shelves`) are
added by name and type, then their keys.

**Files.** What each file gave in the last full run: ok, no text (mostly scans, which need
[OCR](sources.md#ocr-of-scanned-pdfs)), failed, or skipped (in no namespace's folder).

**Not used by searches.** Files that `/search` has not returned for some days, or ever: candidates to drop.

## Roots

The screen can point a source only at folders under a **root**. Roots come from the sources file (`roots`) and from this
page. To add one, open the folders kurag-sync can see (its **places**), choose a folder, then its wall or none.

Places are the mount points of kurag-sync's machine or container, without the system's own and without the folder it
works in; `places` in the sources file names them instead. In a container a new place is a new volume, not a setting
here. Anyone with the login can make any folder under a place a root, so mount only what may be read.

A root is refused when it is under another root already, when it names an unknown wall, or when it holds a walled root
without the same wall. A root added here can be removed when no source changed on the screen needs it.

Folders open one level at a time, so a large network share costs nothing until it is opened. Hidden folders (`.`, `@`,
`#`) are left out, and at most 2,000 are shown per folder.

## Namespaces

Every namespace with its chunks, and a link to its graph.

## Jobs

Syncs and extractions: who started each (by hand, the schedule, the screen, the API, a webhook), on which machine, how
far it is, its speed and expected end. A running job that has not reported for 15 minutes is marked silent: its process
may have died. The extraction's schedule is on top, with *Extract now*.

## Settings

The environment variables the server was started with, each with its value or default. Keys and passwords only say
whether they are set. To change one, start kurag again.
