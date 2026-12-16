// kurag's browser view, in Preact + htm (ui/vendor/, no build step): a sticky header and footer with a side menu
// between them, one page per menu entry (#/<page>/<id>). Read-only. It reads the /ui JSON routes, behind the same
// Basic login as the page; paths are relative to /ui, so the view also works behind a path prefix.
import { h, render } from "preact";
import { useEffect, useRef, useState } from "preact/hooks";
import htm from "htm";
import { mount } from "./graph.mjs";

const html = htm.bind(h);

// ---------- words (English and Japanese; the browser's language, or the one chosen in the header) ----------

const MSG = {
  en: {
    g_find: "Find", g_knowledge: "Knowledge", g_run: "Run",
    home: "Home", search: "Search", graph: "Graph", sources: "Sources", namespaces: "Namespaces", jobs: "Jobs", settings: "Settings",
    lang: "Language", loading: "loading…",
    intro_home: "What kurag holds, and what it is doing.",
    intro_search: "Search one or more namespaces and read the chunks that come back.",
    s_query: "What to look for", s_go: "Search", s_addNs: "Add a namespace…", s_allNs: "all namespaces",
    s_hybrid: "hybrid", s_vector: "vector", s_text: "text",
    s_help_hybrid: "Both searches, fused by rank", s_help_vector: "Cosine similarity of the embeddings: close in meaning", s_help_text: "Full-text search: the share of the query's terms found decides first",
    s_limit: "Chunks", s_limitHelp: "How many chunks to return, before those added by links",
    s_graph: "Add linked", s_graphHelp: "Add up to this many chunks linked to the ones found by similarity (0: none)",
    s_min: "at least", s_minHelp: "Only follow links at least this similar",
    s_kg: "Knowledge graph steps", s_kgHelp: "Walk this many steps from the entities named in the query, and fuse the chunks they are mentioned in (0: off)",
    s_none: "Nothing found.", s_found: (n, s) => `${n} chunk(s) in ${s} s, best first. Searches here do not count as uses of the files.`,
    s_score: "score", s_help_score: "What the order is by: the fused rank (hybrid), the cosine (vector) or the text score (text)",
    s_via: (n) => `linked from ${n}`, s_viaOther: "linked", s_more: "Show all", s_less: "Show less",
    intro_graph: "A namespace drawn around one thing: its similar sections, or its knowledge graph (entities and their relations). Pick or search to draw what is around it.",
    intro_sources: "The folders and sites kurag-sync reads, and their options.",
    intro_namespaces: "The namespaces (shelves) on this server and how many chunks each holds.",
    intro_jobs: "Sync, extraction and other work: who runs it, since when, how far it is and when it should end.",
    intro_settings: "The settings this server runs with (read only).",
    c_help: "Settings are environment variables: change them where kurag is started, then restart it. Keys and passwords are never shown, only whether they are set. The sources have their own page.",
    c_what: "Setting", c_var: "Variable", c_set: "set", c_notSet: "not set",
    c_from_env: "environment", c_from_default: "default", c_from_sources: "sources file", c_from_unset: "—",
    c_server: "Server", c_embedding: "Embedding", c_index: "Search and graph", c_tasukeai: "Machines (tasukeai)",
    c_LISTEN: "Address and port it listens on", c_DATA_DIR: "Folder of the namespaces", c_API_KEY: "Key the clients send", c_HOOK_SECRET: "Secret of push webhooks (not set: no webhooks)",
    c_UI_USER: "User of this page's login", c_UI_PASSWORD: "Password of this page's login",
    c_EMBED_URL: "Embedding API", c_EMBED_MODEL: "Embedding model", c_EMBED_API_KEY: "Key of the embedding API", c_EMBED_BATCH: "Texts per request",
    c_VECTOR_BACKEND: "Where vectors are searched", c_VECTOR_URL: "Its address", c_GRAPH_BACKEND: "Where links and the knowledge graph are walked", c_GRAPH_URL: "Its address",
    c_EDGE_NEIGHBOURS: "Links made for each new chunk", c_EDGE_MIN: "Weakest similarity kept as a link",
    c_TASUKEAI_URL: "Server that lends machines", c_TASUKEAI_JOBS: "Jobs machines are lent for", c_TASUKEAI_API_KEY: "Its key",
    nsCount: "namespaces", chunkCount: "chunks", noNamespaces: "No namespace yet.",
    colNamespace: "Namespace", colChunks: "Chunks", openGraph: "graph",
    // graph page
    g_tree: "Tree", g_levels: "Levels", g_treeToggle: "Show or hide the tree", g_searchHere: "Search this namespace (Enter)",
    g_steps: "Steps", g_minSim: "Edge similarity ≥", g_filter: "Filter namespaces", g_around: "Around this",
    g_aroundHelp: "Draw the sections around this one (or double-click it)",
    g_noneSimilar: "No section is that similar to this one. Lower the edge similarity.",
    g_stats: (n, e, c) => `${n} sections · ${e} edges around “${c}”`,
    g_searching: "Searching…", g_hits: (n, q) => `${n} sections for “${q}”`, g_hubs: "Most linked sections",
    g_links: (n) => `${n} links`, g_chunks: (n) => `${n} chunks`,
    g_start: (ns) => `Pick a section on the left, or search ${ns}, to see the sections around it.`,
    g_empty: "No namespace yet.",
    machines: "Machines",
    machine: "Machine", allocTitle: "Where kurag's jobs are installed, and the rules", allocRules: "Kept out when",
    allocHelp: "From tasukeai's configuration (GET /rules): ✓ the job is installed on the machine. A machine is kept out while a rule holds; a rule without [jobs] applies to every job. Change them in tasukeai's TOML.",
    allocRule: (because, when) => `${because} (${when})`,
    machinesHelp: (jobs) => `Where kurag's work (tasukeai jobs ${jobs}) can go, and what each machine is doing now. Machines are chosen by tasukeai (its rules, priorities and holds); here kurag can give its own leases back, and the switch turns a machine off for its jobs. Every 10 s.`,
    m_kurag: (j) => `kurag: ${j}`, m_other: (j) => `in use: ${j} (outside kurag)`, m_hold: (j) => `held by hand: ${j}`,
    m_off: "off for kurag", m_use: (m) => `use ${m} for kurag`,
    m_turnOff: (jobs) => `Turn this machine off for kurag: holds in tasukeai for ${jobs}. Other tools' work of the same jobs is kept out too; other jobs go on. Work running there moves on at its next renew.`,
    m_turnOn: (jobs) => `Turn this machine on for kurag again: its holds on ${jobs} in tasukeai end.`,
    m_free: "free", m_notNow: "not usable now", m_usable: "usable",
    m_job: (id, kind, what) => `job #${id} ${kind} ${what}`, m_until: (d) => `until ${d}`,
    m_give: "give back", m_giveHelp: "End this lease: kurag-sync drops the machine at its next renew and goes on with the others",
    unusedTitle: "Not used by searches",
    unusedHelp: "Files of this source that searches (/search) have not returned: candidates to drop. Evaluations sent with count: false are not counted.",
    unusedEver: "never since counting began", unusedDays: (n) => `not for ${n} days`, unusedLoad: "List",
    unusedSince: (d) => `Counting since ${d}.`, unusedNotYet: "No search has been counted yet.",
    unusedSummary: (ns, m, n) => `${ns}: ${m} of ${n} files`, unusedHits: "Returned", unusedLast: "Last returned",
    unusedNever: "never", unusedNone: "Every file was returned.",
    g_kSections: "Similar sections", g_kKg: "Knowledge graph",
    g_kSectionsHelp: "Sections linked because their text is similar",
    g_kKgHelp: "Entities (people, things, ideas) and the relations an LLM found between them in the text",
    g_searchEntities: "Search entities in this namespace (Enter)", g_source: "Source", g_allSources: "all",
    g_toKg: "Knowledge graph here", g_toKgHelp: "Draw the knowledge graph around the entities this section mentions",
    g_kgStats: (n, e, c) => `${n} entities · ${e} relations around “${c}”`,
    g_kgStart: (ns) => `Pick an entity on the left, or search ${ns}, to see the entities around it.`,
    g_kgEmpty: (ns) => `${ns} has no knowledge graph yet (no entities were extracted).`,
    g_kgNoMatch: (q) => `No entity matches “${q}”.`,
    g_kgNone: "Nothing is linked to this entity (in this source).",
    g_kgNoneHere: "No entity was found in this section yet.",
    g_entityHits: (n, q) => `${n} entities for “${q}”`, g_entityHubs: "Entities with the most relations",
    g_foundIn: (n) => `Found in ${n} section(s)`, g_weight: (w) => `weight ${w}`,
    g_legendSections: ["● a section (colour: its file; size: its lines in the drawing)", "— similar text (thicker: more similar)", "double-click: draw around it"],
    g_legendKg: ["● an entity (colour: its type; size: its relations)", "→ a relation found in the text (its name on the line)", "bold: where it starts · double-click: draw around it"],
    // scope and sources
    scope: "Scope", scopeOpen: "outside walls", hiddenN: (n) => `${n} behind another wall hidden (pick its scope in the header)`,
    srcHelp: "Changes made here are kept on the server and laid over the sources file (TOML) by kurag-sync from its next run. The file gives the initial values; “Back to TOML” undoes a change.",
    noBase: "kurag-sync has not sent its sources yet: it does on every run (run, status, shelves).",
    baseAt: (t) => `Sources file last sent by kurag-sync: ${t}`,
    colName: "Name", colType: "Type", colKind: "Kind", colLabel: "Label", colSchedule: "Schedule", colShelf: "Namespace",
    colEnabled: "On", colChanged: "Changed", yes: "yes", no: "off",
    onScreen: "changed here", addedHere: "added here", wall: "wall",
    newSource: "New source", newName: "name (letters, digits, _ . -)", add: "Add",
    addsrc: "Add a source", intro_addsrc: "Add a source of one of the three kinds; try it before saving.",
    kind_folder: "Folder", kind_download: "URL, downloaded", kind_reference: "URL, reference only", kind_other: "Other types",
    kindHelp_folder: "Books, PDFs and texts in a folder (local, NFS, …)", kindHelp_download: "Pages from URLs, kept on disk", kindHelp_reference: "Pages from URLs, only their text goes in (nothing kept on disk)",
    addHelp_folder: "Choose the folders, the files to read and one shelf. kurag-sync reads them on the schedule.",
    addHelp_download: "Paste a URL: kurag-sync looks at it and offers its feed, sitemap or links. The pages are fetched on the schedule and kept on disk.",
    addHelp_reference: "Paste a URL: kurag-sync looks at it and offers its feed, sitemap or links. Only the pages' text goes to the shelf; nothing is kept on disk, so a page is fetched again when it changes.",
    otherType: "Other types (git, shelves): name and type, then the keys", colPages: "Pages",
    lookUrl: "Look", asking: "Asking kurag-sync…", noAnswer: "kurag-sync did not answer (is kurag-sync work running?)",
    useFeed: (t, n) => `Feed: ${t} (${n} items)`, useSitemap: (u, n) => `Sitemap: ${u} (${n} pages)`, useSitemapIndex: (u, n) => `Sitemap index: ${u} (${n} sitemaps)`,
    useLinks: (n, m) => `The links of this page to the same site (${n}${m < n ? `, the first ${m}` : ""})`, usePage: "This page only",
    useCrawl: (f) => `Follow the site's links from this page (under ${f}, two links deep; the depth can be changed after saving)`,
    needsRender: (a, b) => `This page shows its text only after its scripts run: ${a} characters as fetched, ${b} rendered. Its pages are rendered when they are fetched (the renderer of [web]).`,
    robotsNo: "robots.txt does not allow this page", crawlDelay: (s) => `Crawl-delay ${s} s`,
    chooseFolders: "Folders and files", chosenN: (n) => `${n} chosen`, whereWhen: "Shelf and schedule", tryAndSave: "Try, then save",
    sch_daily: "every day at 4:00", sch_every6h: "every 6 hours", sch_hourly: "every hour", sch_weekly: "Mondays at 4:00", sch_manual: "only when run by hand",
    onGone: "Pages gone", gone_keep: "keep them", gone_delete: "remove them", maxPages: "Pages at most",
    refNote: "Reference only: kurag-sync keeps only what it needs to see a change (URL, ETag, a hash); the text is in the shelf.",
    dirHelp: "Where the pages are kept: kurag-sync's cache, or a folder under the roots (kurag-sync must be able to write there).",
    dirDefault: "kurag-sync's cache (choose a folder…)",
    preview: "Try", previewHelp: "Try reads a little (the first pages, or the files counted) and sends nothing.",
    colTitle: "Title", colChars: "Letters", colHead: "Start of the text", previewPages: (n, m) => `${n} of the first ${m} pages read.`,
    pdfNoText: "PDFs without text", pdfNotRead: "PDFs not read yet", sample: "For example",
    nameTaken: "A source with this name exists.", savedAs: (n) => `Saved as “${n}” (added here; export as TOML on the sources page).`,
    openSource: "Open the source",
    colKey: "Key", colValue: "Value", colToml: "In the TOML", colFrom: "From",
    from_toml: "TOML", from_screen: "here", from_removed: "removed here",
    edit: "Edit", save: "Save", cancel: "Cancel", remove: "Remove", backToToml: "Back to TOML",
    resetAll: "All back to TOML", deleteSource: "Delete this source",
    addKey: "Add a key", keyName: "key", valueJson: "value (JSON: \"text\", 3, true, [\"a\"], {\"k\": \"v\"}; else text)",
    notFound: "No such source.", lastChange: (t) => `Changed here: ${t}`, back: "All sources",
    mapN: (n) => `${n} in map`,
    colFiles: "Files", files: "Files", st_ok: "ok", st_empty: "no text", st_failed: "failed", st_skipped: "skipped", st_all: "all",
    filesHelp: "What each file gave in kurag-sync's last run of this source: no text is mostly scans (they need OCR); skipped files are in no namespace folder. Hover a row for the reason.",
    noReport: "No report yet: kurag-sync sends one after each full run of this source.",
    reportAt: (t, c) => `Last report: ${t}${c ? "" : " (stopped by max_minutes: the files not reached keep their last state)"}`,
    filterPath: "part of the path", more: "more", colPath: "Path", colParts: "Parts", colRead: "Last read",
    exportToml: "Export the changes as TOML", exportHelp: "The sources changed or added here, merged with the file, as [[source]] blocks: put them in place of the same sources in the sources file (or sources.local.toml), then undo the changes here with “All back to TOML”.",
    copy: "Copy", copied: "Copied", nothingChanged: "Nothing is changed here.",
    pickFolder: "Choose a folder", hideFolders: "Hide the folders",
    foldersHelp: "Folders under the roots, opened one level at a time (kurag-sync looks inside when you open one). Only these can be set here.",
    noRoots: "No roots yet: add one on the Roots page.", truncated: "(more folders, not shown)",
    roots: "Roots", intro_roots: "The folders sources may point under (roots), chosen from what kurag-sync can see (places).",
    places: "Places", placesHelp: "What kurag-sync can see: the mounts of its machine or container (or places in the sources file). They change on the machine (its mounts), not here.",
    noPlaces: "kurag-sync has not said what it can see yet (it does when it starts).",
    rootsHelp: "Sources set on this screen point only under these. The file's roots stay in the file; roots added here are kept on the server (and shown by Export as TOML).",
    fromFile: "file", fromScreen: "added here", addRoot: "Add a root",
    addRootHelp: "Open the places, choose one folder, then its wall. A folder that holds a walled root needs the same wall.",
    editAsJson: "Edit as JSON", editAsRows: "Back to the rows", editAsToml: "Edit as TOML", editAsKeys: "Back to the keys",
    tomlEditHelp: "This source as TOML: the file's values with the changes made here. Saving keeps the keys that differ from the file's as changes made here (a key taken out is removed); the file itself is not written.",
    filterRows: "part of a name or a value", shownOf: (a, b) => `${a} of ${b} shown`, addRow: "Add a row", removeRow: "Remove the row", addValue: "Add a value",
    dupNames: (n) => `The same name twice: ${n}`,
    wallChoose: "Wall", wallPick: "— choose —", wallNone: "none (open)", chosenFolder: (p) => `Chosen: ${p}`,
    usePath: "Use as path", addPath: "Add to path", mapTo: "Map to a namespace…", folderNs: "Namespace of this folder…", fileNs: "Namespace of this file…",
    nsPlaceholder: "namespace (e.g. it.docs)", ok: "OK", filesN: (n) => `${n} files`,
    running: "Running", recent: "Recently ended", noRunning: "Nothing is running.", noRecent: "No job has ended yet.",
    colKind: "Job", colWhat: "What", colWho: "Who / where", colStarted: "Started", colProgress: "Progress", colRate: "Rate",
    colEta: "Expected end", colEnded: "Ended", colTook: "Took", colResult: "Result",
    st_running: "running", st_done: "done", st_stopped: "stopped", st_jobfailed: "failed", silent: "silent for over 15 min: may have died",
    perMin: (n, u) => `${n} ${u}/min`, perSec: (n, u) => `${n} ${u}/s`, failedN: (n) => `${n} failed`,
    freshness: "How fresh the namespaces are", freshHelp: "From kurag-sync's file reports: when it last checked and last read a file of the namespace, and the dates of its files (modification times).",
    colChecked: "Last checked", colReadAt: "Last read", colNewest: "Newest file", colOldest: "Oldest file", colEmpty: "No text", colFailedN: "Failed",
    noFresh: "No file reports yet (kurag-sync sends them after each full run).",
    jobsRunning: (n) => `jobs running ${n}`, jobsSilent: (n) => `${n} silent`, tileJobs: "jobs running",
    colLast: "Last run", colNext: "Next run", nextNow: "now", queuedN: (n) => `queued ${n}`, offSched: "off", noSched: "no schedule",
    workerAlive: (m, t) => `kurag-sync work is running${m ? ` on ${m}` : ""} (last word ${t}).`,
    workerDead: (t) => `kurag-sync work is not running (last word ${t}): schedules and “Run now” wait until it is back.`,
    workerNone: "kurag-sync work has never run: only outside timers (run --due) keep the sources fresh, and “Run now” waits.",
    runNow: "Run now", runMinutes: "minutes at most (empty: the source's own limit)", runQueued: "Queued: kurag-sync work takes it within a minute.",
    runHelp: "Runs this source once, now (kurag-sync work takes it within a minute and reports it as a job, started by screen).",
    jobsHelp: "Jobs report to the server as they go (kurag-sync run and extract); the expected end comes from the rate of the last reports. Updated every 5 seconds.",
    xSched: "Knowledge-graph extraction: the schedule",
    xHelp: "Set in [extract] of the sources file. Last run is when it last started: with no free machine it ends at once, without a job below. The schedules of the sources are on the Sources page.",
    xMinutes: "Minutes at most", xRun: "Extract now", xRunning: "running",
  },
  ja: {
    g_find: "探す", g_knowledge: "知識", g_run: "動かす",
    home: "ホーム", search: "検索", graph: "関連図", sources: "情報源", namespaces: "棚", jobs: "仕事", settings: "設定",
    lang: "言語", loading: "読み込み中…",
    intro_home: "kurag が何を持っていて、今何をしているか。",
    intro_search: "1 つか複数の棚（namespace）を検索して、返ってきたチャンクを読む。",
    s_query: "探すこと", s_go: "検索", s_addNs: "棚を足す…", s_allNs: "すべての棚",
    s_hybrid: "hybrid", s_vector: "vector", s_text: "全文",
    s_help_hybrid: "vector と全文の両方を、順位で合わせる", s_help_vector: "embedding の cosine 類似度: 意味が近いもの", s_help_text: "全文検索: 質問の語がどれだけ含まれるかで先に決まる",
    s_limit: "件数", s_limitHelp: "返すチャンクの数（つながりで足す分の前）",
    s_graph: "つながりで足す", s_graphHelp: "見つかったチャンクと似ているものを、最大この数まで足す（0: 足さない）",
    s_min: "類似度の下限", s_minHelp: "これより似ているつながりだけをたどる",
    s_kg: "ナレッジグラフの段数", s_kgHelp: "質問に出てくる entity からこの段数だけたどり、それが出てくるチャンクを合わせる（0: 使わない）",
    s_none: "見つかりませんでした。", s_found: (n, s) => `${n} 件、${s} 秒。良い順。ここでの検索は、ファイルの使われ方には数えません。`,
    s_score: "score", s_help_score: "並び順の元: 順位を合わせた点（hybrid）、cosine（vector）、全文の点（全文）",
    s_via: (n) => `${n} とのつながり`, s_viaOther: "つながり", s_more: "全部見る", s_less: "たたむ",
    intro_graph: "棚を 1 つのもののまわりで描く: 似た節（section）か、知識グラフ（実体（entity）とその関係）。選ぶか検索すると、まわりを描く。",
    intro_sources: "kurag-sync が読むフォルダとサイト、その設定。",
    intro_namespaces: "このサーバーの棚（namespace）と、それぞれのチャンクの数。",
    intro_jobs: "同期・抽出などの仕事: 誰が、いつから、どこまで進み、いつ終わる見込みか。",
    intro_settings: "このサーバーが今使っている設定（見るだけ）。",
    c_help: "設定は環境変数です。変えるときは、kurag を起動しているところで変えて、起動し直します。鍵とパスワードは出さず、設定してあるかだけを出します。情報源の設定は「情報源」のページにあります。",
    c_what: "設定", c_var: "環境変数", c_set: "設定あり", c_notSet: "なし",
    c_from_env: "環境変数", c_from_default: "既定", c_from_sources: "情報源のファイル", c_from_unset: "—",
    c_server: "サーバー", c_embedding: "embedding", c_index: "検索と関連図", c_tasukeai: "マシン（tasukeai）",
    c_LISTEN: "待ち受けるアドレスと port", c_DATA_DIR: "棚を置くフォルダ", c_API_KEY: "client が送る鍵", c_HOOK_SECRET: "push の webhook の署名の鍵（なし: webhook を受けない）",
    c_UI_USER: "この画面のログインの名前", c_UI_PASSWORD: "この画面のログインのパスワード",
    c_EMBED_URL: "embedding の API", c_EMBED_MODEL: "embedding のモデル", c_EMBED_API_KEY: "embedding の API の鍵", c_EMBED_BATCH: "1 回に送る本文の数",
    c_VECTOR_BACKEND: "vector を検索する backend", c_VECTOR_URL: "そのアドレス", c_GRAPH_BACKEND: "つながりとナレッジグラフをたどる backend", c_GRAPH_URL: "そのアドレス",
    c_EDGE_NEIGHBOURS: "新しいチャンク 1 つに付けるつながりの数", c_EDGE_MIN: "つながりとして残す類似度の下限",
    c_TASUKEAI_URL: "マシンを貸すサーバー", c_TASUKEAI_JOBS: "マシンを借りる仕事", c_TASUKEAI_API_KEY: "その鍵",
    nsCount: "棚", chunkCount: "チャンク", noNamespaces: "棚はまだありません。",
    colNamespace: "棚（namespace）", colChunks: "チャンク", openGraph: "関連図",
    g_tree: "木", g_levels: "階層", g_treeToggle: "木を出す・隠す", g_searchHere: "この棚を検索（Enter）",
    g_steps: "段数", g_minSim: "辺の類似度 ≥", g_filter: "棚を絞り込む", g_around: "この節のまわり",
    g_aroundHelp: "この節のまわりの節を描く（ダブルクリックでも）",
    g_noneSimilar: "これほど似ている節はありません。辺の類似度を下げてください。",
    g_stats: (n, e, c) => `節 ${n}・辺 ${e}（「${c}」のまわり）`,
    g_searching: "検索中…", g_hits: (n, q) => `「${q}」の節 ${n} 件`, g_hubs: "つながりの多い節",
    g_links: (n) => `つながり ${n}`, g_chunks: (n) => `チャンク ${n}`,
    g_start: (ns) => `左の節を選ぶか、${ns} を検索すると、まわりの節を描きます。`,
    g_empty: "棚はまだありません。",
    machines: "機械",
    machine: "機械", allocTitle: "kurag の job を入れている機械と、外す決まり", allocRules: "外すとき",
    allocHelp: "tasukeai の設定から（GET /rules）。✓ はその機械にその job が入っていること。決まりに当たっている間、その機械は外れます。[job] の無い決まりは、すべての job に効きます。変えるのは tasukeai の TOML です。",
    allocRule: (because, when) => `${because}（${when}）`,
    machinesHelp: (jobs) => `kurag の仕事（tasukeai の job: ${jobs}）を送れる機械と、それぞれが今していること。機械を選ぶのは tasukeai（決まり・優先順位・hold）で、ここでは kurag が借りている lease を返すことと、スイッチでその機械を kurag の job から外すことができます。10 秒ごとに更新。`,
    m_kurag: (j) => `kurag が使用中: ${j}`, m_other: (j) => `使用中: ${j}（kurag の外）`, m_hold: (j) => `手で止めている: ${j}`,
    m_off: "kurag では off", m_use: (m) => `${m} を kurag で使う`,
    m_turnOff: (jobs) => `この機械を kurag の仕事から外す（tasukeai に ${jobs} の hold を置く）。同じ job を使うほかの道具の仕事も入らなくなる。ほかの job は続く。動いている仕事は、次の renew で別の機械に移る。`,
    m_turnOn: (jobs) => `この機械を kurag の仕事に戻す（tasukeai の ${jobs} の hold を終える）。`,
    m_free: "空き", m_notNow: "今は使えない", m_usable: "使える",
    m_job: (id, kind, what) => `仕事 #${id} ${kind} ${what}`, m_until: (d) => `${d} まで`,
    m_give: "返す", m_giveHelp: "この lease を終える。kurag-sync は次の renew でこの機械を外し、ほかの機械で続ける",
    unusedTitle: "検索で使われていない資料",
    unusedHelp: "この情報源のファイルのうち、検索（/search）で返っていないもの。捨てる候補です。count: false を付けた評価の検索は数えません。",
    unusedEver: "数え始めてから一度も", unusedDays: (n) => `${n} 日のあいだ`, unusedLoad: "一覧を出す",
    unusedSince: (d) => `${d} から数えています。`, unusedNotYet: "まだ検索を 1 回も数えていません。",
    unusedSummary: (ns, m, n) => `${ns}: ${n} 件のうち ${m} 件`, unusedHits: "返った回数", unusedLast: "最後に返った日時",
    unusedNever: "一度もない", unusedNone: "どのファイルも返っています。",
    g_kSections: "似た節", g_kKg: "知識グラフ",
    g_kSectionsHelp: "文が似ているのでつながった節",
    g_kKgHelp: "文の中から LLM が見つけた実体（entity: 人・物・考え）と、その関係",
    g_searchEntities: "この棚の実体を検索（Enter）", g_source: "情報源", g_allSources: "すべて",
    g_toKg: "この節の知識グラフ", g_toKgHelp: "この節に出てくる実体のまわりの知識グラフを描く",
    g_kgStats: (n, e, c) => `実体 ${n}・関係 ${e}（「${c}」のまわり）`,
    g_kgStart: (ns) => `左の実体を選ぶか、${ns} を検索すると、まわりの実体を描きます。`,
    g_kgEmpty: (ns) => `${ns} にはまだ知識グラフがありません（実体の抽出がまだです）。`,
    g_kgNoMatch: (q) => `「${q}」に合う実体はありません。`,
    g_kgNone: "この実体につながるものはありません（この情報源では）。",
    g_kgNoneHere: "この節からは、まだ実体が抽出されていません。",
    g_entityHits: (n, q) => `「${q}」の実体 ${n} 件`, g_entityHubs: "関係の多い実体",
    g_foundIn: (n) => `出どころの節 ${n} 件`, g_weight: (w) => `重み ${w}`,
    g_legendSections: ["● 節（色: ファイル、大きさ: 図の中の線の数）", "— 文が似ている（太いほど似ている）", "ダブルクリック: そのまわりを描く"],
    g_legendKg: ["● 実体（色: 種類、大きさ: 関係の数）", "→ 文の中で見つかった関係（線の上に関係の名前）", "太枠: 起点・ダブルクリック: そのまわりを描く"],
    scope: "scope", scopeOpen: "壁の外", hiddenN: (n) => `ほかの壁の向こうの ${n} 件を隠しています（ヘッダーでその scope を選ぶと出ます）`,
    srcHelp: "ここで変えた値はサーバーに残り、kurag-sync が次に動くときから、情報源のファイル（TOML）の上に重ねて使います。ファイルが初期値で、「TOML に戻す」で変更を取り消せます。",
    noBase: "kurag-sync がまだ情報源を送っていません。kurag-sync は動くたび（run・status・shelves）に送ります。",
    baseAt: (t) => `kurag-sync が情報源のファイルを最後に送った時刻: ${t}`,
    colName: "名前", colType: "type", colKind: "kind", colLabel: "label", colSchedule: "予定", colShelf: "棚",
    colEnabled: "有効", colChanged: "変更", yes: "有効", no: "止め",
    onScreen: "ここで変更", addedHere: "ここで追加", wall: "壁",
    newSource: "情報源を足す", newName: "名前（英数字と _ . -）", add: "足す",
    addsrc: "情報源を足す", intro_addsrc: "3 つの種類のどれかで情報源を足します。保存の前に試せます。",
    kind_folder: "フォルダ", kind_download: "URL（ダウンロード）", kind_reference: "URL（参照だけ）", kind_other: "その他の type",
    kindHelp_folder: "フォルダ（ローカル・NFS など）の本・PDF・テキスト", kindHelp_download: "URL のページを取って、ディスクに残す", kindHelp_reference: "URL のページを取って、本文だけを棚へ（ディスクに残さない）",
    addHelp_folder: "フォルダと、読むファイルと、棚を 1 つ選びます。kurag-sync が予定どおりに読みます。",
    addHelp_download: "URL を貼ると、kurag-sync がそこを調べて、feed・sitemap・リンクを選択肢に出します。ページは予定どおりに取り、ディスクに残します。",
    addHelp_reference: "URL を貼ると、kurag-sync がそこを調べて、feed・sitemap・リンクを選択肢に出します。棚に入るのはページの本文だけで、ディスクには残しません。ページが変わると取り直します。",
    otherType: "その他の type（git・shelves）: 名前と type を入れて、key を足す", colPages: "ページ",
    lookUrl: "調べる", asking: "kurag-sync に聞いています…", noAnswer: "kurag-sync から答えがありません（kurag-sync work は動いていますか）",
    useFeed: (t, n) => `feed: ${t}（${n} 件）`, useSitemap: (u, n) => `sitemap: ${u}（${n} ページ）`, useSitemapIndex: (u, n) => `sitemap の索引: ${u}（sitemap ${n} 個）`,
    useLinks: (n, m) => `このページの、同じサイトへのリンク（${n} 件${m < n ? `。最初の ${m} 件` : ""}）`, usePage: "このページだけ",
    useCrawl: (f) => `このページからサイトのリンクをたどる（${f} の下、2 段まで。深さは保存の後に変えられる）`,
    needsRender: (a, b) => `このページは、スクリプトが動いてから文字が出ます（ふつうに取ると ${a} 文字、描くと ${b} 文字）。取り込むときは自動で描きます（[web] の renderer）。`,
    robotsNo: "robots.txt がこのページを許していません", crawlDelay: (s) => `Crawl-delay ${s} 秒`,
    chooseFolders: "フォルダとファイル", chosenN: (n) => `${n} 個選択`, whereWhen: "棚と予定", tryAndSave: "試して、保存",
    sch_daily: "毎日 4:00", sch_every6h: "6 時間ごと", sch_hourly: "1 時間ごと", sch_weekly: "毎週月曜 4:00", sch_manual: "手で動かすときだけ",
    onGone: "消えたページ", gone_keep: "残す", gone_delete: "消す", maxPages: "ページの上限",
    refNote: "参照だけ: kurag-sync が残すのは、変わったかを見るためのもの（URL・ETag・ハッシュ）だけ。本文は棚にあります。",
    dirHelp: "ページを置く場所: kurag-sync の cache か、roots の下のフォルダ（kurag-sync がそこに書けること）。",
    dirDefault: "kurag-sync の cache（フォルダを選ぶ…）",
    preview: "試す", previewHelp: "試すは、少しだけ（最初のページ、またはファイルの数え上げ）読み、何も送りません。",
    colTitle: "題", colChars: "文字数", colHead: "本文の始まり", previewPages: (n, m) => `最初の ${m} ページのうち ${n} ページを読めた。`,
    pdfNoText: "文字のない PDF", pdfNotRead: "まだ読んでいない PDF", sample: "例",
    nameTaken: "この名前の情報源はもうあります。", savedAs: (n) => `「${n}」として保存しました（ここで追加。情報源の一覧から TOML に書き出せます）。`,
    openSource: "情報源を開く",
    colKey: "key", colValue: "値", colToml: "TOML の値", colFrom: "出どころ",
    from_toml: "TOML", from_screen: "ここ", from_removed: "ここで外した",
    edit: "変える", save: "保存", cancel: "やめる", remove: "外す", backToToml: "TOML に戻す",
    resetAll: "全部 TOML に戻す", deleteSource: "この情報源を消す",
    addKey: "key を足す", keyName: "key", valueJson: "値（JSON: \"文字\", 3, true, [\"a\"], {\"k\": \"v\"}。それ以外は文字として）",
    notFound: "その情報源はありません。", lastChange: (t) => `ここで変えた時刻: ${t}`, back: "情報源の一覧",
    mapN: (n) => `map に ${n}`,
    colFiles: "ファイル", files: "ファイル", st_ok: "読めた", st_empty: "文字なし", st_failed: "失敗", st_skipped: "対象外", st_all: "全部",
    filesHelp: "kurag-sync がこの情報源を最後に読んだときの、ファイルごとの結果。文字なしはほとんどがスキャン（OCR が要る）。対象外は、どの棚のフォルダにも入っていないファイル。行にマウスを乗せると理由が出ます。",
    noReport: "まだ報告がありません。kurag-sync は、この情報源を全部読んだ run のたびに送ります。",
    reportAt: (t, c) => `最後の報告: ${t}${c ? "" : "（max_minutes で止まった: 届かなかったファイルは前の状態のまま）"}`,
    filterPath: "path の一部", more: "続き", colPath: "path", colParts: "部分", colRead: "最後に読んだ時刻",
    exportToml: "変更を TOML で書き出す", exportHelp: "ここで変えた・足した情報源を、ファイルの値と重ねて [[source]] の形で出します。情報源のファイル（か sources.local.toml）の同じ情報源と置き換えてから、ここの「全部 TOML に戻す」で変更を取り消します。",
    copy: "コピー", copied: "コピーしました", nothingChanged: "ここで変えたものはありません。",
    pickFolder: "フォルダを選ぶ", hideFolders: "フォルダを隠す",
    foldersHelp: "roots の下のフォルダ。開くたびに、kurag-sync がその中を 1 段だけ調べます。ここで選べるのは、この中だけ。",
    noRoots: "roots がまだありません。roots のページで足してください。", truncated: "（ほかにもフォルダがあり、出していません）",
    roots: "roots", intro_roots: "情報源が指してよいフォルダ（roots）を、kurag-sync に見える場所（places）から選びます。",
    places: "置き場所（places）", placesHelp: "kurag-sync に見える場所: 機械かコンテナの mount（情報源のファイルに places があればそれ）。変えるのは機械の側（mount）で、ここではありません。",
    noPlaces: "kurag-sync がまだ、見える場所を知らせていません（起動のときに知らせます）。",
    rootsHelp: "この画面で設定する情報源は、この下だけを指せます。ファイルの roots はファイルに残り、ここで足した roots は server に残ります（TOML の書き出しにも出ます）。",
    fromFile: "ファイル", fromScreen: "ここで追加", addRoot: "root を足す",
    addRootHelp: "置き場所を開いてフォルダを 1 つ選び、壁を選びます。壁のある root を含むフォルダには、同じ壁が要ります。",
    editAsJson: "JSON で編集", editAsRows: "行の表に戻る", editAsToml: "TOML で編集", editAsKeys: "key の表に戻る",
    tomlEditHelp: "この情報源の TOML（ファイルの値に、ここでの変更を重ねたもの）。保存すると、ファイルの値と違う key を、ここでの変更として残します（消した key は「外す」になります）。ファイルそのものは書き換えません。",
    filterRows: "名前か値の一部", shownOf: (a, b) => `${b} 件のうち ${a} 件`, addRow: "行を足す", removeRow: "行を外す", addValue: "値を足す",
    dupNames: (n) => `同じ名前が 2 つあります: ${n}`,
    wallChoose: "壁", wallPick: "— 選ぶ —", wallNone: "なし（壁の外）", chosenFolder: (p) => `選んだもの: ${p}`,
    usePath: "path にする", addPath: "path に足す", mapTo: "棚に割り当てる…", folderNs: "このフォルダの棚…", fileNs: "このファイルの棚…",
    nsPlaceholder: "棚（namespace。例: it.docs）", ok: "OK", filesN: (n) => `ファイル ${n}`,
    running: "動いている仕事", recent: "最近終わった仕事", noRunning: "動いている仕事はありません。", noRecent: "まだ終わった仕事はありません。",
    colKind: "仕事", colWhat: "何を", colWho: "誰が・どこで", colStarted: "始めた時刻", colProgress: "進み具合", colRate: "速さ",
    colEta: "終わる見込み", colEnded: "終わった時刻", colTook: "かかった時間", colResult: "結果",
    st_running: "実行中", st_done: "完了", st_stopped: "途中で止めた", st_jobfailed: "失敗", silent: "15 分以上報告がない: 止まったかもしれない",
    perMin: (n, u) => `${n} ${u}/分`, perSec: (n, u) => `${n} ${u}/秒`, failedN: (n) => `失敗 ${n}`,
    freshness: "棚の新しさ", freshHelp: "kurag-sync のファイルの報告から: その棚のファイルを最後に確かめた時刻・最後に読んだ時刻と、ファイルの日付（更新時刻）の幅。",
    colChecked: "最後に確かめた", colReadAt: "最後に読んだ", colNewest: "一番新しいファイル", colOldest: "一番古いファイル", colEmpty: "文字なし", colFailedN: "失敗",
    noFresh: "まだファイルの報告がありません（kurag-sync が全部を読む run のたびに送ります）。",
    jobsRunning: (n) => `動いている仕事 ${n}`, jobsSilent: (n) => `応答なし ${n}`, tileJobs: "動いている仕事",
    colLast: "前回", colNext: "次回", nextNow: "今", queuedN: (n) => `待ち ${n}`, offSched: "止め", noSched: "予定なし",
    workerAlive: (m, t) => `kurag-sync work が動いています${m ? `（${m}）` : ""}。最後の連絡: ${t}。`,
    workerDead: (t) => `kurag-sync work が止まっています（最後の連絡: ${t}）。予定と「今すぐ取り込む」は、戻るまで待ちます。`,
    workerNone: "kurag-sync work はまだ一度も動いていません。外の timer（run --due）だけが取り込みを回し、「今すぐ取り込む」は待ちます。",
    runNow: "今すぐ取り込む", runMinutes: "最大の分（空: 情報源の上限のまま）", runQueued: "待ちに入れました。kurag-sync work が 1 分以内に取ります。",
    runHelp: "この情報源を 1 回だけ、今取り込みます（kurag-sync work が 1 分以内に取り、仕事として出します。誰が = screen）。",
    jobsHelp: "仕事は進みながらサーバーに報告します（kurag-sync の run と extract）。終わる見込みは、最近の報告の速さから出します。5 秒ごとに更新。",
    xSched: "ナレッジグラフ抽出の予定",
    xHelp: "情報源のファイルの [extract] で決めます。前回 = 最後に始めた時刻です。空いたマシンが無いとすぐ終わり、下の仕事には出ません。情報源ごとの予定は「情報源」のページにあります。",
    xMinutes: "最大の分", xRun: "今すぐ抽出", xRunning: "実行中",
  },
};

function storageGet(k) { try { return localStorage.getItem(k); } catch { return null; } }
function storageSet(k, v) { try { localStorage.setItem(k, v); } catch { /* no storage: kept until the tab closes */ } }
let lang = storageGet("kurag.lang") || ((navigator.language || "").startsWith("ja") ? "ja" : "en");
const t = (k, ...a) => { const m = MSG[lang][k] ?? MSG.en[k] ?? k; return typeof m === "function" ? m(...a) : m; };

async function get(path) {
  const r = await fetch(path);
  if (!r.ok) throw new Error(path + ": " + r.status);
  return r.json();
}

async function send(method, path, body) {
  const r = await fetch(path, { method, headers: { "Content-Type": "application/json" }, body: body === undefined ? undefined : JSON.stringify(body) });
  const j = await r.json().catch(() => null);
  if (!r.ok) throw new Error((j && j.detail) || path + ": " + r.status);
  return j;
}

// ---------- scope: walls (from the sources file) keep some namespaces and sources apart; the header picks which show ----------

let scope = storageGet("kurag.scope") || "";
const wallOf = (ns, walls) => { const first = ns.split(".")[0]; return walls.includes(first) ? first : null; };
const inScope = (wall) => !wall || wall === scope;
const visibleNs = (ns, walls) => {
  const out = {};
  for (const [a, n] of Object.entries(ns || {})) if (inScope(wallOf(a, walls))) out[a] = n;
  return out;
};
const when = (s) => s ? new Date(s * 1000).toLocaleString(lang) : "—";

// ---------- the frame: header, side menu, footer ----------

const NAV = [["g_find", ["home", "search", "graph"]], ["g_knowledge", ["sources", "roots", "namespaces"]], ["g_run", ["jobs", "settings"]]];
const PAGES = NAV.flatMap(([, p]) => p);

function route() {
  const p = location.hash.replace(/^#\/?/, "").split("/");
  const part = (i) => p[i] ? decodeURIComponent(p[i]) : null;
  return { name: PAGES.includes(p[0]) || p[0] === "addsrc" ? p[0] : "home", id: part(1), sub: part(2) };
}

const fmt = (n) => n.toLocaleString(lang);
const totals = (ns) => ({ n: Object.keys(ns).length, chunks: Object.values(ns).reduce((s, c) => s + c, 0) });

// ---------- pages ----------

// ---- jobs: what kurag-sync and the others are doing
const dur = (s) => {
  if (s === null || s === undefined || !isFinite(s)) return "—";
  s = Math.max(0, Math.round(s));
  const h = Math.floor(s / 3600), m = Math.floor(s % 3600 / 60), x = s % 60;
  return h ? `${h}h ${m}m` : m ? `${m}m ${x}s` : `${x}s`;
};
const rateText = (r, u) => !r ? "—" : r >= 1 ? t("perSec", r.toFixed(1), u || "") : t("perMin", (r * 60).toFixed(1), u || "");
const what = (j) => [j.source, j.namespace].filter(Boolean).join(" · ") || "—";
function jobVisible(j, walls, src) {
  const s = j.source && src ? src.sources.find(x => x.name === j.source) : null;
  return inScope(j.namespace ? wallOf(j.namespace, walls) : null) && inScope(s ? s.wall : null);
}
function Who({ j }) {
  return html`${j.by || "—"}${j.machine ? html` · ${j.machine}` : null}
    ${(j.endpoints || []).length ? html`<div class="small muted">${j.endpoints.map(e => html`<span class="chip">${String(e).replace(/^https?:\/\//, "")}</span>`)}</div>` : null}`;
}
function Bar({ j }) {
  const pct = j.total ? Math.min(100, 100 * j.done / j.total) : null;
  return html`<div class="bar"><div class="bar-fill" style=${`width:${pct ?? 0}%`}></div></div>
    <div class="small">${fmt(j.done)}${j.total !== null ? ` / ${fmt(j.total)}` : ""} ${j.unit || ""}${pct !== null ? ` (${pct.toFixed(0)}%)` : ""}
      ${j.failed ? html` <span class="warn">${t("failedN", j.failed)}</span>` : null}</div>`;
}
function JobTables({ jobs, walls, src, recentMax }) {
  if (!jobs) return html`<p class="muted">${t("loading")}</p>`;
  const run = jobs.running.filter(j => jobVisible(j, walls, src));
  const rec = jobs.recent.filter(j => jobVisible(j, walls, src)).slice(0, recentMax);
  return html`
    <h2>${t("running")}</h2>
    ${!run.length ? html`<p class="empty">${t("noRunning")}</p>` : html`<div class="scroll"><table>
      <thead><tr><th>${t("colKind")}</th><th>${t("colWhat")}</th><th>${t("colWho")}</th><th>${t("colStarted")}</th>
        <th>${t("colProgress")}</th><th>${t("colRate")}</th><th>${t("colEta")}</th></tr></thead>
      <tbody>${run.map(j => html`<tr class=${j.silent ? "silent" : ""} title=${j.silent ? t("silent") : ""}>
        <td>${j.kind}${j.silent ? html` <span class="chip st-failed">!</span>` : null}</td><td class="wrap">${what(j)}</td>
        <td class="wrap"><${Who} j=${j} /></td><td>${when(j.started_at)}</td><td class="prog"><${Bar} j=${j} /></td>
        <td>${rateText(j.rate, j.unit)}</td><td>${j.eta ? html`${when(j.eta)}<div class="small muted">${dur(j.eta - jobs.now)}</div>` : "—"}</td></tr>`)}</tbody>
    </table></div>`}
    <h2>${t("recent")}</h2>
    ${!rec.length ? html`<p class="empty">${t("noRecent")}</p>` : html`<div class="scroll"><table>
      <thead><tr><th>${t("colKind")}</th><th>${t("colWhat")}</th><th>${t("colWho")}</th><th>${t("colStarted")}</th>
        <th>${t("colTook")}</th><th>${t("colResult")}</th></tr></thead>
      <tbody>${rec.map(j => html`<tr>
        <td>${j.kind}</td><td class="wrap">${what(j)}</td><td class="wrap"><${Who} j=${j} /></td>
        <td>${when(j.started_at)}</td><td>${dur(j.ended_at - j.started_at)}</td>
        <td class="wrap"><span class=${"chip " + (j.state === "done" ? "st-ok" : j.state === "failed" ? "st-failed" : "st-empty")}>${t(j.state === "failed" ? "st_jobfailed" : "st_" + j.state)}</span>
          ${fmt(j.done)}${j.total !== null ? ` / ${fmt(j.total)}` : ""} ${j.unit || ""}${j.failed ? html` <span class="warn">${t("failedN", j.failed)}</span>` : null}
          ${j.message ? html`<div class="small muted">${j.message}</div>` : null}</td></tr>`)}</tbody>
    </table></div>`}`;
}

// The extraction's schedule (its runs are jobs like any other); read again with the jobs
function ExtractSchedule({ jobs, walls }) {
  const [v, setV] = useState(null), [mins, setMins] = useState(""), [err, setErr] = useState(null);
  useEffect(() => { get("ui/schedule").then(setV, () => {}); }, [jobs]);
  const x = v && v.extract;
  if (!x) return null;
  const spaces = (x.namespaces || []).filter(n => inScope(wallOf(n, walls)));
  const running = !!jobs && jobs.running.some(j => j.kind === "extract" && !j.silent);
  const run = (e) => {
    e.preventDefault();
    send("POST", "ui/extract/run", mins ? { minutes: parseFloat(mins) } : {}).then(r => { setV(r); setErr(null); }, r => setErr(r.message));
  };
  return html`<h2>${t("xSched")}</h2><p class="help">${t("xHelp")}</p>
    ${v.worker && v.worker.alive ? null : html`<${Worker} w=${v.worker} />`}
    <div class="scroll"><table>
      <thead><tr><th>${t("colNamespace")}</th><th>${t("colSchedule")}</th><th class="num">${t("xMinutes")}</th><th>${t("colLast")}</th><th>${t("colNext")}</th></tr></thead>
      <tbody><tr><td class="wrap">${spaces.map(n => html`<div>${n}</div>`)}</td><td>${schedule(x) || t("noSched")}</td><td class="num">${x.minutes ?? "—"}</td>
        <td>${when(x.last)}${running ? html` <span class="chip on">${t("xRunning")}</span>` : null}</td>
        <td>${nextText(x)}${x.queued ? html` <span class="chip on">${t("queuedN", x.queued)}</span>` : null}</td></tr></tbody></table></div>
    <form class="row-form" onSubmit=${run}>
      <input type="number" min="1" step="1" placeholder=${t("xMinutes")} value=${mins} onInput=${e => setMins(e.target.value)} style="width:10em" />
      <button disabled=${running || !!x.queued}>${t("xRun")}</button>${x.queued ? html`<span class="muted">${t("runQueued")}</span>` : null}
      ${err ? html`<span class="warn">${err}</span>` : null}
    </form>`;
}

function Freshness({ ns, walls }) {
  const [f, setF] = useState(null), [err, setErr] = useState(null);
  useEffect(() => { get("ui/freshness").then(setF, e => setErr(e.message)); }, []);
  if (err) return html`<p class="warn">${err}</p>`;
  if (!f) return html`<p class="muted">${t("loading")}</p>`;
  const rows = f.namespaces.filter(r => inScope(wallOf(r.namespace, walls)));
  const day = (s) => s ? new Date(s * 1000).toLocaleDateString(lang) : "—";
  return html`<h2>${t("freshness")}</h2><p class="help">${t("freshHelp")}</p>
    ${!rows.length ? html`<p class="empty">${t("noFresh")}</p>` : html`<div class="scroll"><table>
      <thead><tr><th>${t("colNamespace")}</th><th class="num">${t("colChunks")}</th><th class="num">${t("colFiles")}</th>
        <th class="num">${t("colEmpty")}</th><th class="num">${t("colFailedN")}</th><th>${t("colChecked")}</th><th>${t("colReadAt")}</th>
        <th>${t("colNewest")}</th><th>${t("colOldest")}</th></tr></thead>
      <tbody>${rows.map(r => html`<tr><td>${r.namespace}</td><td class="num">${ns[r.namespace] !== undefined ? fmt(ns[r.namespace]) : "—"}</td>
        <td class="num">${fmt(r.files)}</td><td class="num">${r.empty ? html`<span class="warn">${fmt(r.empty)}</span>` : 0}</td>
        <td class="num">${r.failed ? html`<span class="warn">${fmt(r.failed)}</span>` : 0}</td>
        <td>${when(r.seen_at)}</td><td>${when(r.read_at)}</td><td>${day(r.newest)}</td><td>${day(r.oldest)}</td></tr>`)}</tbody>
    </table></div>`}`;
}

// ---------- machines: where kurag's work can go (tasukeai), what each is doing; on top of the home page ----------
function Machines() {
  const [d, setD] = useState(null), [err, setErr] = useState(null);
  const load = () => get("ui/machines").then(v => { setD(v); setErr(null); }, e => setErr(e.message));
  useEffect(() => { load(); const id = setInterval(load, 10000); return () => clearInterval(id); }, []);
  if (!d || d.machines === null) return null;  // no TASUKEAI_URL: kurag's work stays on this machine
  if (d.error) return html`<h2>${t("machines")}</h2><p class="warn">${d.error}</p>`;  // tasukeai does not answer
  const give = (id) => send("DELETE", "ui/machines/leases/" + encodeURIComponent(id)).then(load, e => setErr(e.message));
  const turn = (m) => send("POST", "ui/machines/" + encodeURIComponent(m.name) + (m.off ? "/on" : "/off"), {}).then(load, e => { load(); setErr(e.message); });
  return html`<h2>${t("machines")}</h2>
    <p class="help">${t("machinesHelp", d.jobs.join(", "))}</p>
    ${err ? html`<p class="warn">${err}</p>` : null}
    <div class="mcards">${d.machines.map(m => {
      const mine = m.leases.filter(l => l.kurag), other = m.leases.filter(l => !l.kurag);
      const usable = Object.entries(m.jobs).filter(([, j]) => j.usable).map(([k]) => k);
      const holds = m.holds.filter(h => !h.kurag);
      const [word, cls] = m.off ? [t("m_off"), "off"]
        : mine.length ? [t("m_kurag", mine.map(l => l.job).join(", ")), "on"]
        : other.length ? [t("m_other", other.map(l => l.job).join(", ")), "busy"]
        : holds.length ? [t("m_hold", holds.map(h => h.job + (h.note ? `（${h.note}）` : "")).join(", ")), "busy"]
        : usable.length ? [t("m_free"), "free"] : [t("m_notNow"), "busy"];
      return html`<div class="mcard">
        <div class="mhead"><label class="switch" title=${t(m.off ? "m_turnOn" : "m_turnOff", d.jobs.join(", "))}>
          <input type="checkbox" role="switch" aria-label=${t("m_use", m.name)} checked=${!m.off} onChange=${() => turn(m)} /><span class="slider"></span></label> <b>${m.name}</b> <span class=${"chip m-" + cls}>${word}</span></div>
        ${m.off ? html`<div class="small muted">${[m.off.by, when(Date.parse(m.off.at) / 1000), m.off.note].filter(Boolean).join(" · ")}</div>` : null}
        ${m.kurag.map(j => html`<div class="small">${t("m_job", j.id, j.kind, j.namespace || j.source || "")}</div>`)}
        ${mine.map(l => html`<div class="small">${l.job} · ${t("m_until", when(l.until))}
          <button class="small" title=${t("m_giveHelp")} onClick=${() => give(l.id)}>${t("m_give")}</button></div>`)}
        ${Object.entries(m.jobs).map(([k, j]) => html`<div class="small muted" title=${(j.reasons || []).join("\n")}>
          ${k}: ${j.usable ? t("m_usable") : (j.reasons || []).join(", ")}</div>`)}
      </div>`;
    })}</div>
    <details class="alloc"><summary>${t("allocTitle")}</summary>
      <p class="help">${t("allocHelp")}</p>
      <div class="scroll"><table>
        <thead><tr><th>${t("machine")}</th>${d.jobs.map(j => html`<th>${j}</th>`)}<th>${t("allocRules")}</th></tr></thead>
        <tbody>${d.machines.map(m => html`<tr><td><b>${m.name}</b></td>
          ${d.jobs.map(j => html`<td>${(m.installed || {})[j] ? "✓" : html`<span class="muted">—</span>`}</td>`)}
          <td class="small">${(m.rules || []).map(r => html`<div>${ruleText(r, d.jobs)}</div>`)}</td></tr>`)}</tbody>
      </table></div>
      ${Object.entries(d.job_rules || {}).filter(([, rs]) => rs.length).map(([j, rs]) => html`<p class="small"><b>${j}</b>: ${rs.map(r => ruleText(r, d.jobs)).join(" · ")}</p>`)}
    </details>`;
}

// A tasukeai rule in words: when it keeps a machine out, and for which of kurag's jobs
function ruleText(r, jobs) {
  const when = r.min !== null && r.min !== undefined ? `${r.signal} < ${r.min}` : `${r.signal} > ${r.max}`;
  const only = r.jobs ? r.jobs.filter(j => jobs.includes(j)) : null;
  return t("allocRule", r.because, when) + (only ? ` [${only.join(", ")}]` : "");
}

function Home({ ns, jobs, walls, src }) {
  const { n, chunks } = totals(ns);
  const running = jobs ? jobs.running.filter(j => jobVisible(j, walls, src)).length : null;
  return html`<${Machines} />
    <div class="tiles">
      <a class="tile" href="#/jobs"><div class="tile-n">${running ?? "—"}</div><div class="muted">${t("tileJobs")}</div></a>
      <a class="tile" href="#/namespaces"><div class="tile-n">${fmt(n)}</div><div class="muted">${t("nsCount")}</div></a>
      <div class="tile"><div class="tile-n">${fmt(chunks)}</div><div class="muted">${t("chunkCount")}</div></div>
    </div>
    <${JobTables} jobs=${jobs} walls=${walls} src=${src} recentMax=${10} />
    <${Freshness} ns=${ns} walls=${walls} />`;
}

function Namespaces({ ns }) {
  const names = Object.keys(ns).sort();
  if (!names.length) return html`<p class="empty">${t("noNamespaces")}</p>`;
  return html`<div class="scroll"><table>
    <thead><tr><th>${t("colNamespace")}</th><th class="num">${t("colChunks")}</th><th></th></tr></thead>
    <tbody>${names.map(a => html`<tr><td>${a}</td><td class="num">${fmt(ns[a])}</td>
      <td><a href=${"#/graph/" + encodeURIComponent(a)}>${t("openGraph")}</a></td></tr>`)}</tbody>
  </table></div>`;
}

// ---- search: what clients get from /search, to read. The address holds the search (#/search/<q=...&ns=...>), so the
// back button and a link give the same one again
const SEARCH = { q: "", mode: "hybrid", limit: "10", graph: "0", min: "0.75", kg: "0" };
const MODES = ["hybrid", "vector", "text"];
// Every level that holds namespaces, with the chunks under it
function levels(ns) {
  const out = {};
  for (const [a, n] of Object.entries(ns)) {
    const ps = a.split(".");
    ps.forEach((_, i) => { const p = ps.slice(0, i + 1).join("."); out[p] = (out[p] || 0) + n; });
  }
  return Object.entries(out).sort(([a], [b]) => a < b ? -1 : 1);
}
function readSearch(id) {
  const p = new URLSearchParams(id), f = { ns: p.getAll("ns") };
  for (const [k, v] of Object.entries(SEARCH)) f[k] = p.get(k) ?? v;
  return f;
}
function Search({ id, ns, walls }) {
  const [f, setF] = useState(readSearch(id)), [r, setR] = useState(null), [err, setErr] = useState(null), [busy, setBusy] = useState(false);
  const turn = useRef(0);
  const run = (x) => {
    const mine = ++turn.current, t0 = performance.now();
    setBusy(true);
    send("POST", "ui/search", {
      query: x.q, mode: x.mode, limit: +x.limit, graph: +x.graph, min_weight: +x.min, kg: x.mode === "hybrid" ? +x.kg : 0,
      namespaces: x.ns.length ? x.ns : null, exclude: walls.filter(w => w !== scope),  // the walls the header does not open
    }).then(hits => { if (mine === turn.current) { setR({ hits, secs: (performance.now() - t0) / 1000 }); setErr(null); } },
      e => { if (mine === turn.current) { setR(null); setErr(e.message); } })
      .finally(() => { if (mine === turn.current) setBusy(false); });
  };
  useEffect(() => {
    const x = readSearch(id);
    setF(x);
    if (x.q) run(x); else { turn.current++; setR(null); setErr(null); setBusy(false); }
  }, [id, scope]);
  const set = (k) => (e) => setF({ ...f, [k]: e.target.value });
  const go = (e) => {
    e.preventDefault();
    const q = f.q.trim();
    if (!q) return;
    const p = new URLSearchParams({ q });
    for (const a of f.ns) p.append("ns", a);
    for (const [k, v] of Object.entries(SEARCH)) if (k !== "q" && f[k] !== v) p.set(k, f[k]);
    if (p.toString() === id) run(readSearch(id)); else location.hash = "#/search/" + encodeURIComponent(p);
  };
  const num = (k, label, help, min, max, step) => html`<label title=${help}>${label}
    <input type="number" min=${min} max=${max} step=${step} value=${f[k]} onInput=${set(k)} required style="width:5em" /></label>`;
  return html`<form class="search" onSubmit=${go}>
      <div class="row-form"><input type="search" class="grow" autofocus placeholder=${t("s_query")} aria-label=${t("s_query")} value=${f.q} onInput=${set("q")} />
        <button disabled=${busy || !f.q.trim()}>${busy ? "…" : t("s_go")}</button></div>
      <div class="row-form">
        <select aria-label=${t("s_addNs")} value="" onChange=${e => { const a = e.target.value; e.target.value = ""; if (a) setF({ ...f, ns: [...f.ns.filter(x => x !== a), a] }); }}>
          <option value="">${t("s_addNs")}</option>
          ${levels(ns).map(([a, n]) => html`<option value=${a}>${a} (${fmt(n)})</option>`)}
        </select>
        ${f.ns.length ? f.ns.map(a => html`<span class="chip on">${a} <button type="button" class="x" title=${t("remove")} aria-label=${`${t("remove")} ${a}`}
          onClick=${() => setF({ ...f, ns: f.ns.filter(x => x !== a) })}>×</button></span>`) : html`<span class="muted small">${t("s_allNs")}</span>`}
      </div>
      <div class="row-form small">
        <span class="seg">${MODES.map(m => html`<button type="button" class=${f.mode === m ? "on" : ""} aria-pressed=${f.mode === m} title=${t("s_help_" + m)} onClick=${() => setF({ ...f, mode: m })}>${t("s_" + m)}</button>`)}</span>
        ${num("limit", t("s_limit"), t("s_limitHelp"), 1, 100, 1)}
        ${num("graph", t("s_graph"), t("s_graphHelp"), 0, 100, 1)}
        ${+f.graph ? num("min", t("s_min"), t("s_minHelp"), 0, 1, 0.01) : null}
        ${f.mode === "hybrid" ? num("kg", t("s_kg"), t("s_kgHelp"), 0, 3, 1) : null}
      </div>
    </form>
    ${err ? html`<p class="warn">${err}</p>` : null}
    ${!r ? null : !r.hits.length ? html`<p class="empty">${t("s_none")}</p>` : html`
      <p class="help">${t("s_found", r.hits.length, r.secs.toFixed(2))}</p>
      <ol class="hits">${r.hits.map((h, i) => html`<${Hit} key=${h.namespace + " " + h.id} h=${h} n=${i + 1} hits=${r.hits} />`)}</ol>`}`;
}
function Hit({ h, n, hits }) {
  const [all, setAll] = useState(false);
  // <source>:<path>#<heading or page>#<n>
  const section = h.id.replace(/#[^#]*$/, ""), [file, ...name] = section.replace(/^[^:]*:/, "").split("#");
  const web = /^https?:\/\//.test(h.source), via = h.via ? hits.findIndex(x => x.id === h.via) + 1 : 0, long = h.text.length > 400;
  const score = (k, v, d) => v === undefined ? null : html`<span title=${t("s_help_" + k)}>${t("s_" + k)} <b>${v.toFixed(d)}</b></span>`;
  return html`<li class="hit">
    <div class="hit-head"><span class="hit-n">${n}</span>
      <b class="hit-name">${name.join("#") || file.split("/").pop()}</b><span class="chip">${h.namespace}</span>
      ${h.via ? html`<span class="chip on">${via ? t("s_via", via) : t("s_viaOther")}</span>` : null}
      <span class="grow"></span><a href=${`#/graph/${encodeURIComponent(h.namespace)}/${encodeURIComponent(section)}`}>${t("openGraph")}</a></div>
    <div class="small muted hit-src">${web ? html`<a href=${h.source} target="_blank" rel="noopener noreferrer">${h.source}</a>` : file}</div>
    <div class="small muted hit-scores">${score("score", h.score, 4)}${score("vector", h.vector_score, 3)}${score("text", h.text_score, 3)}</div>
    <div class=${"hit-text" + (long && !all ? " cut" : "")}>${h.text}</div>
    ${long ? html`<button class="small" onClick=${() => setAll(!all)}>${t(all ? "s_less" : "s_more")}</button>` : null}</li>`;
}

// The graph page keeps its own DOM (graph.mjs); this only mounts it, and tells it when the address names a namespace
function Graph({ id, sub, walls }) {
  const el = useRef(null), view = useRef(null);
  useEffect(() => {
    view.current = mount(el.current, {
      namespace: id, section: sub, t, visible: (a) => inScope(wallOf(a, walls)),
      choose: (a) => { if (route().id !== a) location.replace("#/graph/" + encodeURIComponent(a)); },
    });
    return () => view.current.destroy();
  }, [lang, scope, walls.join()]);
  useEffect(() => { if (id) view.current.show(id, sub); }, [id, sub]);
  return html`<div class="graph-page" ref=${el}></div>`;
}

// ---------- sources: the file's (TOML) with the changes made here laid over them ----------

const show = (v) => v === undefined || v === null ? "" : typeof v === "string" ? v : JSON.stringify(v);
const schedule = (v) => v.cron ? `cron ${v.cron}` : v.every ? `every ${v.every}` : v.at ? `at ${show(v.at)}` : "";
const shelf = (v) => v.namespace ? show(v.namespace) : v.map && typeof v.map === "object" ? t("mapN", Object.keys(v.map).length) : v.prefix ? v.prefix + "*" : "";

// ---- TOML: the changed sources as [[source]] blocks (strings, numbers, booleans, arrays, tables)
const tkey = (k) => /^[A-Za-z0-9_-]+$/.test(k) ? k : JSON.stringify(k);
const isObj = (v) => v && typeof v === "object" && !Array.isArray(v);
function tval(v) {
  if (typeof v === "string") return JSON.stringify(v);
  if (typeof v === "number" || typeof v === "boolean") return String(v);
  if (Array.isArray(v)) return "[" + v.map(tval).join(", ") + "]";
  if (isObj(v)) return "{ " + Object.entries(v).map(([k, x]) => `${tkey(k)} = ${tval(x)}`).join(", ") + " }";
  return '""';
}
function toToml(src) {
  const out = [];
  const screen = (src.roots || []).filter(r => r.from === "screen");
  if (screen.length) {
    out.push("# roots, with those added on kurag's screen: put in place of roots at the top of the sources file");
    out.push("roots = [" + (src.roots || []).map(r => r.wall ? tval({ path: r.path, wall: r.wall }) : tval(r.path)).join(", ") + "]", "");
  }
  for (const s of src.sources.filter(x => x.changed)) {
    const over = src.overrides[s.name] || {};
    const set = Object.keys(over).filter(k => over[k] !== null), gone = Object.keys(over).filter(k => over[k] === null);
    out.push(`# ${s.name}: ${s.in_toml ? "changed" : "added"} on kurag's screen` + (set.length ? `; set ${set.join(", ")}` : "") + (gone.length ? `; removed ${gone.join(", ")}` : ""));
    out.push("[[source]]");
    const v = { name: s.name, ...s.values };
    const tables = Object.entries(v).filter(([, x]) => isObj(x));
    for (const [k, x] of Object.entries(v)) if (!isObj(x)) out.push(`${tkey(k)} = ${tval(x)}`);
    for (const [k, x] of tables) {
      out.push(`[source.${tkey(k)}]`);
      for (const [kk, xx] of Object.entries(x)) out.push(`${tkey(kk)} = ${tval(xx)}`);
    }
    out.push("");
  }
  return out.join("\n");
}

const STATUS = ["failed", "empty", "skipped", "ok"];
function FileCounts({ files }) {
  const n = files || {};
  return html`${STATUS.filter(st => n[st]).map(st => html`<span class=${"chip st-" + st}>${t("st_" + st)} ${fmt(n[st])}</span> `)}`;
}

function Export({ src }) {
  const [open, setOpen] = useState(false), [done, setDone] = useState(false);
  const text = toToml(src);
  return html`<h2>${t("exportToml")}</h2>
    <p class="help">${t("exportHelp")}</p>
    ${!text ? html`<p class="empty">${t("nothingChanged")}</p>`
      : !open ? html`<button onClick=${() => setOpen(true)}>${t("exportToml")}</button>`
      : html`<p><button onClick=${() => navigator.clipboard.writeText(text).then(() => setDone(true))}>${done ? t("copied") : t("copy")}</button></p>
        <pre class="toml">${text}</pre>`}`;
}

// A button that asks for a namespace in place, then calls onOk(namespace)
function AskNs({ label, onOk }) {
  const [open, setOpen] = useState(false), [v, setV] = useState("");
  if (!open) return html`<button onClick=${() => setOpen(true)}>${label}</button>`;
  return html`<form class="inline" onSubmit=${e => { e.preventDefault(); if (v.trim()) { onOk(v.trim()); setOpen(false); setV(""); } }}>
    <input placeholder=${t("nsPlaceholder")} value=${v} onInput=${e => setV(e.target.value)} pattern="[a-z0-9_\-]+(\.[a-z0-9_\-]+)*" autofocus />
    <button>${t("ok")}</button><button type="button" onClick=${() => setOpen(false)}>${t("cancel")}</button></form>`;
}

const asList = (v) => v === undefined || v === null ? [] : Array.isArray(v) ? v : [v];

// A folder tree opened one level at a time: kurag-sync lists the folders inside one when it is opened (the folders
// ask). tops: [{path, wall}]; row(x) renders the cells after the name; folders behind a wall out of scope are left out.
function Tree({ tops, row, src }) {
  const [kids, setKids] = useState({}), [open, setOpen] = useState({});
  const hidden = (p) => (src.roots || []).some(r => r.wall && !inScope(r.wall) && (p === r.path || p.startsWith(r.path + "/")));
  const toggle = (p) => {
    const o = !open[p];
    setOpen(x => ({ ...x, [p]: o }));
    if (o && !kids[p]) {
      setKids(x => ({ ...x, [p]: "loading" }));
      askSync({ kind: "folders", path: p }).then(d => setKids(x => ({ ...x, [p]: d })), e => setKids(x => ({ ...x, [p]: { error: e.message } })));
    }
  };
  const rows = [];
  const walk = (n, depth) => {
    const k = kids[n.path];
    rows.push({ ...n, depth, files: k && k.dirs ? k.files : n.files });
    if (!open[n.path]) return;
    if (k === "loading") rows.push({ note: t("loading"), depth: depth + 1 });
    else if (k && k.error) rows.push({ note: k.error, warn: true, depth: depth + 1 });
    else if (k) {
      for (const [name, files, inner] of k.dirs) {
        const p = n.path === "/" ? "/" + name : `${n.path}/${name}`;
        if (!hidden(p)) walk({ path: p, name, files, inner, wall: n.wall }, depth + 1);
      }
      if (k.truncated) rows.push({ note: t("truncated"), warn: true, depth: depth + 1 });
    }
  };
  for (const n of tops) if (!hidden(n.path)) walk({ ...n, name: n.path, inner: true }, 0);
  return html`<div class="scroll folders"><table><tbody>${rows.map(x => x.note
    ? html`<tr><td colspan="3"><span class=${x.warn ? "warn" : "muted"} style=${`padding-left:${x.depth * 14 + 18}px`}>${x.note}</span></td></tr>`
    : html`<tr><td class="wrap"><span style=${`padding-left:${x.depth * 14}px`}>
        ${x.inner ? html`<button class="twist" onClick=${() => toggle(x.path)}>${open[x.path] ? "▾" : "▸"}</button>` : html`<span class="twist"></span>`}
        <code>${x.name}</code></span>${x.wall ? html` <span class="chip">${t("wall")} ${x.wall}</span>` : null}</td>
      <td class="num muted">${x.files === undefined ? "" : t("filesN", x.files)}</td><td>${row ? row(x) : null}</td></tr>`)}</tbody></table></div>`;
}

const rootsInScope = (src) => (src.roots || []).filter(r => inScope(r.wall));
const NoRoots = () => html`<p class="empty">${t("noRoots")} <a href="#/roots">${t("roots")}</a></p>`;

// The folders under the roots; what a folder can become depends on the source's type
function FolderPicker({ s, save, src }) {
  const roots = rootsInScope(src);
  const type = s.values.type, v = s.values;
  const actions = (x) => {
    const a = [];
    if (type === "dir" || type === "shelves") a.push(html`<button onClick=${() => save("path", x.path)}>${t("usePath")}</button>`);
    if (type === "dir" && v.path && !asList(v.path).includes(x.path)) a.push(html`<button onClick=${() => save("path", [...asList(v.path), x.path])}>${t("addPath")}</button>`);
    if (type === "shelf") a.push(html`<${AskNs} label=${t("mapTo")} onOk=${ns => {
      const map = { ...(v.map || {}) };
      map[ns] = map[ns] === undefined ? x.path : [...new Set([...asList(map[ns]), x.path])];
      save("map", map);
    }} />`);
    if (type === "shelf" || type === "shelves") a.push(html`<${AskNs} label=${t("folderNs")} onOk=${ns => save("folders", { ...(v.folders || {}), [x.path]: ns })} />`);
    return a;
  };
  return html`<p class="help">${t("foldersHelp")}</p>
    ${!roots.length ? html`<${NoRoots} />` : html`<${Tree} tops=${roots} row=${actions} src=${src} />`}`;
}

function Files({ name, report, counts, s, save }) {
  const [st, setSt] = useState(""), [q, setQ] = useState(""), [d, setD] = useState({ total: 0, files: [] }), [err, setErr] = useState(null);
  const load = (offset) => get(`ui/sources/${encodeURIComponent(name)}/files?` + new URLSearchParams({ status: st, q, offset, limit: 200 }))
    .then(r => setD(x => ({ total: r.total, files: offset ? [...x.files, ...r.files] : r.files })), e => setErr(e.message));
  useEffect(() => { load(0); }, [name, st, q, report && report.at]);
  if (!report) return html`<h2>${t("files")}</h2><p class="empty">${t("noReport")}</p>`;
  return html`<h2>${t("files")}</h2>
    <p class="help">${t("filesHelp")}</p>
    <p class="help">${t("reportAt", when(report.at), report.complete)}</p>
    <div class="toolbar">
      <span class="seg">${["", ...STATUS].map(x => html`<button class=${x === st ? "on" : ""} onClick=${() => setSt(x)}>
        ${t("st_" + (x || "all"))}${x ? ` ${fmt((counts || {})[x] || 0)}` : ""}</button>`)}</span>
      <input type="search" placeholder=${t("filterPath")} value=${q} onInput=${e => setQ(e.target.value)} />
      <span class="muted">${fmt(d.total)}</span>
    </div>
    ${err ? html`<p class="warn">${err}</p>` : null}
    <div class="scroll"><table>
      <thead><tr><th>${t("colPath")}</th><th>${t("colShelf")}</th><th></th><th class="num">${t("colParts")}</th><th>${t("colRead")}</th><th></th></tr></thead>
      <tbody>${d.files.map(f => html`<tr title=${f.reason || ""}>
        <td class="wrap"><code>${f.path}</code></td><td>${f.namespace || ""}</td>
        <td><span class=${"chip st-" + f.status}>${t("st_" + f.status)}</span></td>
        <td class="num">${f.parts}</td><td>${when(f.read_at)}</td>
        <td>${s && (s.values.type === "shelf" || s.values.type === "shelves")
          ? html`<${AskNs} label=${t("fileNs")} onOk=${ns => save("files", { ...(s.values.files || {}), ["/" + f.path]: ns })} />` : null}</td></tr>`)}</tbody>
    </table></div>
    ${d.files.length < d.total ? html`<p><button onClick=${() => load(d.files.length)}>${t("more")}</button></p>` : null}`;
}

function Worker({ w }) {
  if (!w) return html`<p class="help warn">${t("workerNone")}</p>`;
  return html`<p class=${"help" + (w.alive ? "" : " warn")}>${w.alive ? t("workerAlive", w.machine, when(w.at)) : t("workerDead", when(w.at))}</p>`;
}
const nextText = (sc) => !sc ? "—" : sc.off ? t("offSched") : sc.next === null || sc.next === undefined ? t("noSched")
  : sc.next <= Date.now() / 1000 + 60 ? t("nextNow") : when(sc.next);

function Sources({ src, onSrc }) {
  const [name, setName] = useState(""), [type, setType] = useState("git"), [err, setErr] = useState(null);
  const list = src.sources.filter(s => inScope(s.wall));
  const hidden = src.sources.length - list.length;
  const add = (e) => {
    e.preventDefault();
    send("PUT", "ui/sources/" + encodeURIComponent(name.trim()), { type })
      .then(v => { onSrc(v); location.hash = "#/sources/" + encodeURIComponent(name.trim()); }, x => setErr(x.message));
  };
  return html`
    <p class="help">${t("srcHelp")}</p>
    <p class="help">${src.base_at ? t("baseAt", when(src.base_at)) : html`<span class="warn">${t("noBase")}</span>`}</p>
    <${Worker} w=${src.worker} />
    <h2>${t("newSource")}</h2>
    <div class="tiles">${KINDS.map(k => html`<a class="tile" href=${"#/addsrc/" + k}><b>${t("kind_" + k)}</b><div class="small muted">${t("kindHelp_" + k)}</div></a>`)}</div>
    ${[...KINDS, "other"].map(k => {
      const rows = list.filter(s => kindOf(s.values) === k);
      return rows.length ? html`<h2>${t("kind_" + k)}</h2><div class="scroll"><table>
      <thead><tr><th>${t("colName")}</th>${k === "other" ? html`<th>${t("colType")}</th>` : null}<th>${t("colShelf")}</th>
        <th>${t("colSchedule")}</th><th>${t("colLast")}</th><th>${t("colNext")}</th><th>${t("colEnabled")}</th><th>${t(k === "folder" || k === "other" ? "colFiles" : "colPages")}</th><th>${t("colChanged")}</th></tr></thead>
      <tbody>${rows.map(s => html`<tr class=${s.values.enabled === false ? "off" : ""}>
        <td><a href=${"#/sources/" + encodeURIComponent(s.name)}>${s.name}</a>${s.wall ? html` <span class="chip">${t("wall")} ${s.wall}</span>` : null}</td>
        ${k === "other" ? html`<td>${show(s.values.type)}</td>` : null}
        <td>${shelf(s.values)}</td>
        <td>${schedule(s.values) || show(s.values.kind)}</td><td>${when((s.schedule || {}).last)}</td>
        <td>${nextText(s.schedule)}${(s.schedule || {}).queued ? html` <span class="chip on">${t("queuedN", s.schedule.queued)}</span>` : null}</td>
        <td>${s.values.enabled === false ? t("no") : t("yes")}</td>
        <td><${FileCounts} files=${s.files} /></td>
        <td>${!s.in_toml ? html`<span class="chip on">${t("addedHere")}</span>` : s.changed ? html`<span class="chip on">${t("onScreen")}</span>` : null}</td>
      </tr>`)}</tbody></table></div>` : null;
    })}
    ${hidden ? html`<p class="help">${t("hiddenN", hidden)}</p>` : null}
    <details><summary>${t("otherType")}</summary>
    <form class="row-form" onSubmit=${add}>
      <input placeholder=${t("newName")} value=${name} onInput=${e => setName(e.target.value)} pattern="[A-Za-z0-9_.\-]+" required />
      <select value=${type} onChange=${e => setType(e.target.value)}>${["dir", "git", "shelf", "shelves", "web"].map(x => html`<option>${x}</option>`)}</select>
      <button>${t("add")}</button>
      ${err ? html`<span class="warn">${err}</span>` : null}
    </form></details>
    <${Export} src=${{ ...src, sources: list }} />`;
}

// ---------- adding a source by its kind: a folder, a URL downloaded, a URL referenced (docs/configuration.md) ----------

const KINDS = ["folder", "download", "reference"];
const kindOf = (v) => v.type === "web" ? (v.fetch === "reference" ? "reference" : "download")
  : ["dir", "shelf", "shelves"].includes(v.type) ? "folder" : "other";

// Asks kurag-sync something through the server and waits for the answer (kurag-sync waits on the server for asks)
async function askSync(body) {
  const { id } = await send("POST", "ui/asks", body);
  for (let i = 0; i < 150; i++) {
    await new Promise(r => setTimeout(r, i < 5 ? 300 : 1000));
    const a = await get("ui/asks/" + id);
    if (a.state === "answered") { if (a.answer && a.answer.error) throw new Error(a.answer.error); return a.answer; }
    if (a.state === "unanswered") throw new Error(t("noAnswer"));
  }
  throw new Error(t("noAnswer"));
}

const SCHEDULES = [["daily", { cron: "0 4 * * *" }], ["every6h", { every: "6h" }], ["hourly", { every: "1h" }],
  ["weekly", { cron: "0 4 * * 1" }], ["manual", {}]];
const slug = (s) => (s || "").toLowerCase().replace(/^www\./, "").replace(/[^a-z0-9_.-]+/g, "-").replace(/^[-.]+|[-.]+$/g, "").slice(0, 40);

// The common fields: name, shelf, schedule
function Common({ v, set, ns }) {
  const shelves = Object.keys(ns || {}).sort();
  return html`
    <label>${t("colName")} <input value=${v.name} onInput=${e => set({ name: e.target.value })} pattern="[A-Za-z0-9_.\-]+" required placeholder=${t("newName")} /></label>
    <label>${t("colShelf")} <input list="shelves" value=${v.namespace} onInput=${e => set({ namespace: e.target.value })}
      pattern="[a-z0-9_\-]+(\.[a-z0-9_\-]+)*" required placeholder=${t("nsPlaceholder")} class="grow" />
      <datalist id="shelves">${shelves.map(s => html`<option value=${s} />`)}</datalist></label>
    <label>${t("colSchedule")} <select value=${v.sched} onChange=${e => set({ sched: e.target.value })}>
      ${SCHEDULES.map(([k]) => html`<option value=${k}>${t("sch_" + k)}</option>`)}</select></label>`;
}

// Folders under the roots, chosen with checkboxes (several), or one (single)
function FolderChoose({ chosen, onChange, single, src }) {
  const roots = rootsInScope(src);
  if (!roots.length) return html`<${NoRoots} />`;
  const toggle = (p) => onChange(single ? (chosen.includes(p) ? [] : [p]) : chosen.includes(p) ? chosen.filter(x => x !== p) : [...chosen, p]);
  return html`<p class="help">${t("foldersHelp")}${chosen.length ? " · " + t("chosenN", chosen.length) : ""}</p>
    <${Tree} tops=${roots} src=${src} row=${x => html`<input type=${single ? "radio" : "checkbox"} checked=${chosen.includes(x.path)} onChange=${() => toggle(x.path)} />`} />`;
}

// The roots: the file's and the screen's, and adding one under a place kurag-sync can see
function Roots({ src, onSrc }) {
  const [pick, setPick] = useState(null), [wall, setWall] = useState(""), [err, setErr] = useState(null);
  const roots = rootsInScope(src), hiddenN = (src.roots || []).length - roots.length;
  const places = src.places || [];
  const call = (method, body) => send(method, "ui/roots", body).then(v => { onSrc(v); setErr(null); setPick(null); setWall(""); }, e => setErr(e.message));
  return html`
    <h2>${t("places")}</h2>
    <p class="help">${t("placesHelp")}</p>
    ${places.length ? html`<p>${places.map(p => html`<code class="chip">${p}</code> `)}</p>` : html`<p class="empty">${t("noPlaces")}</p>`}
    <h2>${t("roots")}</h2>
    <p class="help">${t("rootsHelp")}</p>
    ${err ? html`<p class="warn">${err}</p>` : null}
    ${roots.length ? html`<div class="scroll"><table><tbody>${roots.map(r => html`<tr>
      <td><code>${r.path}</code>${r.wall ? html` <span class="chip">${t("wall")} ${r.wall}</span>` : null}</td>
      <td>${r.from === "screen" ? html`<span class="chip on">${t("fromScreen")}</span>` : html`<span class="muted">${t("fromFile")}</span>`}</td>
      <td>${r.from === "screen" ? html`<button onClick=${() => call("DELETE", { path: r.path })}>${t("remove")}</button>` : null}</td></tr>`)}</tbody></table></div>`
      : html`<p class="empty">${t("noRoots")}</p>`}
    ${hiddenN ? html`<p class="help">${t("hiddenN", hiddenN)}</p>` : null}
    ${places.length ? html`<h2>${t("addRoot")}</h2>
      <p class="help">${t("addRootHelp")}</p>
      <${Tree} tops=${places.map(p => ({ path: p }))} src=${src}
        row=${x => html`<input type="radio" name="root" checked=${pick === x.path} onChange=${() => setPick(x.path)} />`} />
      <form class="row-form" onSubmit=${e => { e.preventDefault(); call("POST", { path: pick, wall: wall === "-" ? null : wall }); }}>
        <span>${pick ? t("chosenFolder", pick) : ""}</span>
        <label>${t("wallChoose")} <select value=${wall} onChange=${e => setWall(e.target.value)} required>
          <option value="">${t("wallPick")}</option><option value="-">${t("wallNone")}</option>
          ${(src.walls || []).filter(w => inScope(w)).map(w => html`<option value=${w}>${w}</option>`)}</select></label>
        <button disabled=${!pick || !wall}>${t("addRoot")}</button>
      </form>` : null}
    <${Export} src=${{ ...src, sources: src.sources.filter(x => inScope(x.wall)) }} />`;
}

// What kurag-sync found at a URL, offered as choices
function LookResult({ r, pick, setPick }) {
  const opts = [];
  for (const f of r.feeds || []) if (!f.error) opts.push({ key: "feed:" + f.url, label: t("useFeed", f.title || f.url, f.items), values: { feed: [f.url] } });
  for (const m of r.sitemaps || []) opts.push({ key: "sitemap:" + m.url, label: t(m.index ? "useSitemapIndex" : "useSitemap", m.url, m.entries), values: { sitemap: [m.url] } });
  if (r.links && r.links.count) opts.push({ key: "links", label: t("useLinks", r.links.count, r.links.urls.length), values: { urls: r.links.urls } });
  if (r.links && r.links.count) {
    const start = r.final_url || r.url;
    opts.push({ key: "crawl", label: t("useCrawl", start.slice(0, start.lastIndexOf("/") + 1)), values: { crawl: { start: [start], depth: 2 } } });
  }
  opts.push({ key: "page", label: t("usePage"), values: { urls: [r.final_url || r.url] } });
  useEffect(() => { if (!pick || !opts.some(o => o.key === pick.key)) setPick(opts[0]); }, [r]);
  return html`
    <p class="help">${r.title ? html`<b>${r.title}</b> · ` : null}<code>${r.final_url}</code> · HTTP ${r.status}
      ${r.robots_allowed === false ? html` · <span class="warn">${t("robotsNo")}</span>` : null}
      ${r.crawl_delay ? html` · ${t("crawlDelay", r.crawl_delay)}` : null}</p>
    ${r.error ? html`<p class="warn">${r.error}</p>` : null}
    ${r.render && r.render.needed ? html`<p class="help">${t("needsRender", fmt(r.render.plain), fmt(r.render.rendered))}</p>` : null}
    <div class="choices">${opts.map(o => html`<label><input type="radio" name="what" checked=${pick && pick.key === o.key} onChange=${() => setPick(o)} /> ${o.label}</label>`)}</div>`;
}

function Preview({ p }) {
  if (!p) return null;
  if (p.pages) return html`<div class="scroll"><table><thead><tr><th>${t("colTitle")}</th><th class="num">${t("colChars")}</th><th>${t("colHead")}</th></tr></thead>
    <tbody>${p.pages.map(x => html`<tr><td class="wrap">${x.title || x.file}<br /><code class="muted">${x.url}</code></td>
      <td class="num">${fmt(x.chars)}</td><td class="wrap small">${x.head}</td></tr>`)}</tbody></table></div>
    <p class="help">${t("previewPages", p.pages.length, p.tried)}</p>`;
  return html`<div class="tiles">
    <div class="tile"><div class="tile-n">${fmt(p.files)}</div>${t("files")}${p.truncated ? " +" : ""}</div>
    ${Object.entries(p.by_type).map(([k, n]) => html`<div class="tile"><div class="tile-n">${fmt(n)}</div>${k || "?"}</div>`)}
    <div class="tile"><div class="tile-n">${fmt(p.pdf_no_text)}</div>${t("pdfNoText")}</div>
    <div class="tile"><div class="tile-n">${fmt(p.pdf_not_read)}</div>${t("pdfNotRead")}</div></div>
    ${p.sample.length ? html`<p class="help">${t("sample")}: ${p.sample.slice(0, 5).map(s => html`<code>${s}</code> `)}</p>` : null}`;
}

const TYPES = [["pdf", ["**/*.pdf", "**/*.PDF"]], ["epub", ["**/*.epub"]], ["md", ["**/*.md"]], ["txt", ["**/*.txt"]]];

function AddSource({ kind, src, ns, onSrc }) {
  const web = kind !== "folder";
  const [v, setV] = useState({ name: "", namespace: "", sched: "daily", url: "", folders: [], dir: [], types: ["pdf", "epub", "md", "txt"],
    on_gone: "keep", max_pages: 200 });
  const set = (o) => setV(x => ({ ...x, ...o }));
  const [look, setLook] = useState(null), [pick, setPick] = useState(null), [prev, setPrev] = useState(null);
  const [busy, setBusy] = useState(null), [err, setErr] = useState(null), [saved, setSaved] = useState(null);
  if (!KINDS.includes(kind)) return html`<p class="empty">${t("notFound")}</p>`;
  const draft = () => {
    const sch = Object.fromEntries(SCHEDULES)[v.sched];
    if (!web) {
      const include = TYPES.filter(([k]) => v.types.includes(k)).flatMap(([, p]) => p);
      return { type: "shelf", map: { [v.namespace]: v.folders.length === 1 ? v.folders[0] : v.folders }, include,
        ...(v.types.includes("pdf") && v.types.includes("epub") ? { prefer: ["epub", "pdf"] } : {}), ...sch };
    }
    return { type: "web", namespace: v.namespace, fetch: kind, ...(pick ? pick.values : { urls: [v.url] }), on_gone: v.on_gone,
      max_pages: Number(v.max_pages) || 200, ...(kind === "download" && v.dir.length ? { dir: v.dir[0] } : {}), ...sch };
  };
  const run = (what, f) => { setBusy(what); setErr(null); return f().then(x => { setBusy(null); return x; }, e => { setBusy(null); setErr(e.message); }); };
  const doLook = (e) => {
    e.preventDefault();
    run("look", () => askSync({ kind: "look", url: v.url.trim() })).then(r => {
      if (!r) return;
      setLook(r); setPrev(null);
      if (!v.name) { try { set({ name: slug(new URL(r.final_url || r.url).hostname) }); } catch { /* not a URL */ } }
    });
  };
  const ready = v.name && v.namespace && (web ? look : v.folders.length && v.types.length);
  const doPreview = () => run("preview", () => askSync({ kind: "preview", source: draft() })).then(p => p && setPrev(p));
  const doSave = () => {
    if (src.sources.some(s => s.name === v.name)) { setErr(t("nameTaken")); return; }
    run("save", () => send("PUT", "ui/sources/" + encodeURIComponent(v.name), draft())).then(r => { if (r) { onSrc(r); setSaved(v.name); } });
  };
  const runNow = () => send("POST", "ui/sources/" + encodeURIComponent(saved) + "/run", {})
    .then(r => { onSrc(r); location.hash = "#/sources/" + encodeURIComponent(saved); }, e => setErr(e.message));
  if (saved) return html`<p>${t("savedAs", saved)}</p>
    <div class="row-form"><button onClick=${runNow}>${t("runNow")}</button><a href=${"#/sources/" + encodeURIComponent(saved)}>${t("openSource")}</a></div>
    ${err ? html`<p class="warn">${err}</p>` : null}`;
  return html`
    <p class="help">${t("addHelp_" + kind)}</p>
    ${web ? html`
      <h2>1. URL</h2>
      <form class="row-form" onSubmit=${doLook}>
        <input class="grow" type="url" required placeholder="https://…" value=${v.url} onInput=${e => set({ url: e.target.value })} />
        <button disabled=${busy === "look"}>${busy === "look" ? t("asking") : t("lookUrl")}</button></form>
      ${look ? html`<${LookResult} r=${look} pick=${pick} setPick=${setPick} />` : null}` : html`
      <h2>1. ${t("chooseFolders")}</h2>
      <${FolderChoose} src=${src} chosen=${v.folders} onChange=${f => { set({ folders: f, ...(v.name || !f.length ? {} : { name: slug(f[0].split("/").pop()) }) }); setPrev(null); }} />
      <div class="choices">${TYPES.map(([k]) => html`<label><input type="checkbox" checked=${v.types.includes(k)}
        onChange=${() => set({ types: v.types.includes(k) ? v.types.filter(x => x !== k) : [...v.types, k] })} /> ${k.toUpperCase()}</label>`)}</div>`}
    <h2>2. ${t("whereWhen")}</h2>
    <div class="row-form"><${Common} v=${v} set=${set} ns=${ns} /></div>
    ${web ? html`<div class="row-form">
      <label>${t("onGone")} <select value=${v.on_gone} onChange=${e => set({ on_gone: e.target.value })}>
        <option value="keep">${t("gone_keep")}</option><option value="delete">${t("gone_delete")}</option></select></label>
      <label>${t("maxPages")} <input type="number" min="1" value=${v.max_pages} onInput=${e => set({ max_pages: e.target.value })} style="width:6em" /></label></div>
      ${kind === "reference" ? html`<p class="help">${t("refNote")}</p>` : html`
        <p class="help">${t("dirHelp")}</p>
        <details><summary>${v.dir.length ? html`<code>${v.dir[0]}</code>` : t("dirDefault")}</summary>
          <${FolderChoose} src=${src} chosen=${v.dir} onChange=${d => set({ dir: d })} single=${true} /></details>`}` : null}
    <h2>3. ${t("tryAndSave")}</h2>
    <div class="row-form">
      <button disabled=${!ready || !!busy} onClick=${doPreview}>${busy === "preview" ? t("asking") : t("preview")}</button>
      <button disabled=${!ready || !!busy} onClick=${doSave}>${t("save")}</button>
      <span class="muted">${t("previewHelp")}</span></div>
    ${err ? html`<p class="warn">${err}</p>` : null}
    <${Preview} p=${prev} />`;
}

// One key: shown, or edited in place (text for text, a box for true/false, JSON for the rest)
// A value laid out: an object one key per line (key = value), a list one item per line unless it is short
function Val({ v }) {
  if (Array.isArray(v)) {
    const flat = v.every(x => x === null || typeof x !== "object");
    if (flat && v.length <= 3 && JSON.stringify(v).length <= 60) return html`<code>${show(v)}</code>`;
    return html`<ul class="val">${v.map(x => html`<li><${Val} v=${x} /></li>`)}</ul>`;
  }
  if (isObj(v)) return html`<ul class="val">${Object.entries(v).map(([k, x]) => html`<li><code class="k">${k}</code> = <${Val} v=${x} /></li>`)}</ul>`;
  return html`<code>${show(v)}</code>`;
}

// A table of names to one or more strings (map: shelf → folders; folders, files: path → shelf)
const isTable = (v) => isObj(v) && Object.values(v).every(x => typeof x === "string" || (Array.isArray(x) && x.every(y => typeof y === "string")));

// Edits such a table row by row: the name, each value (✕ removes, ＋ adds), rows added and removed, a filter
function TableEdit({ v, onSave, onCancel }) {
  const [rows, setRows] = useState(() => Object.entries(v).map(([k, x]) => ({ k, vals: asList(x), arr: Array.isArray(x) })));
  const [q, setQ] = useState(""), [json, setJson] = useState(null), [jerr, setJerr] = useState(null);
  if (json !== null) {
    // the same table as indented JSON
    const saveJson = () => { let o; try { o = JSON.parse(json); } catch (e) { setJerr(e.message); return; } onSave(o); };
    return html`<div class="tedit tomledit">
      <p><button onClick=${() => { setJson(null); setJerr(null); }}>${t("editAsRows")}</button></p>
      <textarea spellcheck="false" rows=${Math.min(40, 2 + (json.match(/\n/g) || []).length)} value=${json} onInput=${e => setJson(e.target.value)}></textarea>
      ${jerr ? html`<pre class="warn">${jerr}</pre>` : null}
      <p><button onClick=${saveJson}>${t("save")}</button> <button onClick=${onCancel}>${t("cancel")}</button></p></div>`;
  }
  const upd = (i, f) => setRows(r => r.map((x, j) => j === i ? { ...x, ...f(x) } : x));
  const names = rows.map(r => r.k.trim()).filter(Boolean);
  const dup = [...new Set(names.filter((n, i) => names.indexOf(n) !== i))];
  const build = () => {
    const o = {};
    for (const r of rows) {
      const k = r.k.trim(), vals = r.vals.map(x => x.trim()).filter(Boolean);
      if (k && vals.length) o[k] = vals.length === 1 && !r.arr ? vals[0] : vals;
    }
    return o;
  };
  const save = () => onSave(build());
  const ql = q.toLowerCase();
  const shown = rows.map((r, i) => [r, i]).filter(([r]) => !ql || r.k.toLowerCase().includes(ql) || r.vals.some(x => x.toLowerCase().includes(ql)));
  return html`<div class="tedit">
    <div class="toolbar"><input type="search" placeholder=${t("filterRows")} value=${q} onInput=${e => setQ(e.target.value)} />
      <span class="muted">${t("shownOf", shown.length, rows.length)}</span>
      <button onClick=${() => setJson(JSON.stringify(build(), null, 2))}>${t("editAsJson")}</button>
      <button onClick=${save} disabled=${dup.length > 0}>${t("save")}</button><button onClick=${onCancel}>${t("cancel")}</button>
      ${dup.length ? html`<span class="warn">${t("dupNames", dup.join(", "))}</span>` : null}</div>
    <table><tbody>${shown.map(([r, i]) => html`<tr>
      <td><input class="name" value=${r.k} onInput=${e => upd(i, () => ({ k: e.target.value }))} /></td>
      <td>${r.vals.map((x, j) => html`<div class="val-row"><input value=${x} onInput=${e => upd(i, y => ({ vals: y.vals.map((z, n) => n === j ? e.target.value : z) }))} />
          <button title=${t("remove")} onClick=${() => upd(i, y => ({ vals: y.vals.filter((_, n) => n !== j) }))}>✕</button></div>`)}
        <button title=${t("addValue")} onClick=${() => upd(i, y => ({ vals: [...y.vals, ""] }))}>＋</button></td>
      <td><button onClick=${() => setRows(rs => rs.filter((_, j) => j !== i))}>${t("removeRow")}</button></td></tr>`)}</tbody></table>
    <p><button onClick=${() => { setQ(""); setRows(rs => [...rs, { k: "", vals: [""], arr: false }]); }}>${t("addRow")}</button>
      <button onClick=${save} disabled=${dup.length > 0}>${t("save")}</button><button onClick=${onCancel}>${t("cancel")}</button></p>
  </div>`;
}

// The whole source as TOML (as the screen shows it: the file's values with the changes laid over); saving keeps the
// keys that differ from the file's as changes made on the screen
function TomlEdit({ name, onSrc, onClose }) {
  const [text, setText] = useState(null), [err, setErr] = useState(null);
  const url = "ui/sources/" + encodeURIComponent(name) + "/toml";
  useEffect(() => { get(url).then(d => setText(d.toml), e => setErr(e.message)); }, [name]);
  if (text === null) return err ? html`<p class="warn">${err}</p>` : html`<p class="muted">${t("loading")}</p>`;
  const save = () => send("PUT", url, { toml: text }).then(v => { onSrc(v); onClose(); }, e => setErr(e.message));
  return html`<div class="tomledit">
    <p class="help">${t("tomlEditHelp")}</p>
    <textarea spellcheck="false" rows=${Math.min(40, 2 + (text.match(/\n/g) || []).length)} value=${text} onInput=${e => setText(e.target.value)}></textarea>
    ${err ? html`<pre class="warn">${err}</pre>` : null}
    <p><button onClick=${save}>${t("save")}</button> <button onClick=${onClose}>${t("cancel")}</button></p></div>`;
}

function KeyRow({ k, over, save }) {
  const [editing, setEditing] = useState(false);
  const v = k.value;
  const [text, setText] = useState("");
  const start = () => { setText(typeof v === "string" ? v : JSON.stringify(v ?? "", null, 2)); setEditing(true); };
  const commit = () => {
    let nv = text;
    if (typeof v !== "string") { try { nv = JSON.parse(text); } catch { nv = text; } }
    save(k.key, nv); setEditing(false);
  };
  if (editing && isTable(v)) return html`<tr class=${"from-" + k.from}><td><code>${k.key}</code></td>
    <td colspan="4"><${TableEdit} v=${v} onSave=${o => { save(k.key, o); setEditing(false); }} onCancel=${() => setEditing(false)} /></td></tr>`;
  const value = typeof v === "boolean"
    ? html`<label><input type="checkbox" checked=${v} onChange=${e => save(k.key, e.target.checked)} /> ${show(v)}</label>`
    : editing
      ? html`<span class="edit"><textarea rows=${Math.min(24, 1 + (text.match(/\n/g) || []).length)} value=${text} onInput=${e => setText(e.target.value)}></textarea>
          <button onClick=${commit}>${t("save")}</button><button onClick=${() => setEditing(false)}>${t("cancel")}</button></span>`
      : html`<${Val} v=${v} />`;
  return html`<tr class=${"from-" + k.from}>
    <td><code>${k.key}</code></td>
    <td class="wrap">${value}</td>
    <td class="wrap muted">${k.toml === undefined || k.toml === null ? null : html`<${Val} v=${k.toml} />`}</td>
    <td>${t("from_" + k.from)}</td>
    <td>${!editing && typeof v !== "boolean" && k.from !== "removed" ? html`<button onClick=${start}>${t("edit")}</button>` : null}
      ${k.from !== "removed" ? html` <button onClick=${() => save(k.key, null)}>${t("remove")}</button>` : null}
      ${k.key in over && k.toml !== undefined && k.toml !== null ? html` <button onClick=${() => save(k.key, undefined)}>${t("backToToml")}</button>` : null}</td>
  </tr>`;
}

function Source({ src, name, onSrc }) {
  const [err, setErr] = useState(null), [nk, setNk] = useState(""), [nv, setNv] = useState(""), [pick, setPick] = useState(false);
  const [mins, setMins] = useState(""), [queued, setQueued] = useState(false), [asToml, setAsToml] = useState(false);
  const s = src.sources.find(x => x.name === name);
  if (!s || !inScope(s.wall)) return html`<p class="empty">${t("notFound")}</p><p><a href="#/sources">${t("back")}</a></p>`;
  const over = src.overrides[name] || {};
  const put = (o) => send("PUT", "ui/sources/" + encodeURIComponent(name), o).then(v => { setErr(null); onSrc(v); }, x => setErr(x.message));
  // undefined: back to the TOML; null: removed; the TOML's own value also goes back to the TOML
  const save = (key, value) => {
    const o = { ...over };
    const toml = s.keys.find(k => k.key === key)?.toml;
    const inToml = toml !== undefined && toml !== null;
    if (value === undefined || (value === null && !inToml) || (inToml && JSON.stringify(toml) === JSON.stringify(value))) delete o[key];
    else o[key] = value;
    put(o);
  };
  const reset = () => send("DELETE", "ui/sources/" + encodeURIComponent(name))
    .then(v => { onSrc(v); if (!s.in_toml) location.hash = "#/sources"; }, x => setErr(x.message));
  const addKey = (e) => {
    e.preventDefault();
    let v; try { v = JSON.parse(nv); } catch { v = nv; }
    save(nk.trim(), v); setNk(""); setNv("");
  };
  return html`
    <p><a href="#/sources">← ${t("back")}</a></p>
    <h2>${name} ${s.wall ? html`<span class="chip">${t("wall")} ${s.wall}</span>` : null}
      ${!s.in_toml ? html` <span class="chip on">${t("addedHere")}</span>` : s.changed ? html` <span class="chip on">${t("onScreen")}</span>` : null}</h2>
    ${s.at ? html`<p class="help">${t("lastChange", when(s.at))}</p>` : null}
    <p class="help">${t("colLast")}: ${when((s.schedule || {}).last)} · ${t("colNext")}: ${nextText(s.schedule)}</p>
    <${Worker} w=${src.worker} />
    <p class="help">${t("runHelp")}</p>
    <form class="row-form" onSubmit=${e => { e.preventDefault();
      send("POST", "ui/sources/" + encodeURIComponent(name) + "/run", mins ? { minutes: parseFloat(mins) } : {})
        .then(v => { onSrc(v); setQueued(true); }, x => setErr(x.message)); }}>
      <input type="number" min="1" step="1" placeholder=${t("runMinutes")} value=${mins} onInput=${e => setMins(e.target.value)} style="width:16em" />
      <button>${t("runNow")}</button>${queued ? html`<span class="muted">${t("runQueued")}</span>` : null}
    </form>
    ${err ? html`<p class="warn">${err}</p>` : null}
    <p><button onClick=${() => setAsToml(!asToml)}>${asToml ? t("editAsKeys") : t("editAsToml")}</button></p>
    ${asToml ? html`<${TomlEdit} name=${name} onSrc=${onSrc} onClose=${() => setAsToml(false)} />` : html`
    <div class="scroll"><table class="keys">
      <thead><tr><th>${t("colKey")}</th><th>${t("colValue")}</th><th>${t("colToml")}</th><th>${t("colFrom")}</th><th></th></tr></thead>
      <tbody>${s.keys.map(k => html`<${KeyRow} key=${k.key + JSON.stringify(k.value)} k=${k} over=${over} save=${save} />`)}</tbody>
    </table></div>`}
    <h2>${t("addKey")}</h2>
    <form class="row-form" onSubmit=${addKey}>
      <input placeholder=${t("keyName")} value=${nk} onInput=${e => setNk(e.target.value)} pattern="[A-Za-z0-9_]+" required />
      <input class="grow" placeholder=${t("valueJson")} value=${nv} onInput=${e => setNv(e.target.value)} required />
      <button>${t("add")}</button>
    </form>
    ${s.changed || !s.in_toml ? html`<p><button onClick=${reset}>${s.in_toml ? t("resetAll") : t("deleteSource")}</button></p>` : null}
    ${s.values.type !== "git" ? html`<h2>${t("pickFolder")}</h2>
      <p><button onClick=${() => setPick(!pick)}>${pick ? t("hideFolders") : t("pickFolder")}</button></p>
      ${pick ? html`<${FolderPicker} s=${s} save=${save} src=${src} />` : null}` : null}
    <${Files} name=${name} report=${s.report} counts=${s.files} s=${s} save=${save} />
    <${Unused} name=${name} />`;
}

// The files of this source searches have not returned (GET /unused): candidates to drop as shelves grow
function Unused({ name }) {
  const [days, setDays] = useState("0"), [d, setD] = useState(null), [err, setErr] = useState(null), [busy, setBusy] = useState(false);
  const load = () => {
    setBusy(true);
    get("ui/unused?" + new URLSearchParams({ source: name, days, limit: 200 }))
      .then(r => { setD(r); setErr(null); }, e => setErr(e.message)).finally(() => setBusy(false));
  };
  const rows = d ? d.namespaces.flatMap(n => n.list.map(f => ({ ...f, namespace: n.namespace }))) : [];
  const since = d ? Math.min(...d.namespaces.map(n => n.since).filter(Boolean)) : null;
  return html`<h2>${t("unusedTitle")}</h2>
    <p class="help">${t("unusedHelp")}</p>
    <form class="row-form" onSubmit=${e => { e.preventDefault(); load(); }}>
      <select value=${days} onChange=${e => setDays(e.target.value)}>
        ${["0", "30", "90", "180", "365"].map(x => html`<option value=${x}>${x === "0" ? t("unusedEver") : t("unusedDays", x)}</option>`)}
      </select>
      <button disabled=${busy}>${busy ? "…" : t("unusedLoad")}</button>
    </form>
    ${err ? html`<p class="warn">${err}</p>` : null}
    ${d ? html`
      <p class="help">${Number.isFinite(since) ? t("unusedSince", when(since)) : t("unusedNotYet")}</p>
      <ul class="help">${d.namespaces.map(n => html`<li>${t("unusedSummary", n.namespace, fmt(n.unused), fmt(n.files))}</li>`)}</ul>
      ${rows.length ? html`<div class="scroll"><table>
        <thead><tr><th>${t("colPath")}</th><th>${t("colShelf")}</th><th class="num">${t("unusedHits")}</th><th>${t("unusedLast")}</th></tr></thead>
        <tbody>${rows.map(f => html`<tr><td class="wrap"><code>${f.file.replace(/^[^:]*:/, "")}</code></td><td>${f.namespace}</td>
          <td class="num">${f.hits}</td><td>${f.last ? when(f.last) : t("unusedNever")}</td></tr>`)}</tbody>
      </table></div>` : html`<p class="empty">${t("unusedNone")}</p>`}` : null}`;
}

// The server's settings, read only; keys and passwords only as set or not (the server never sends them)
function Settings() {
  const [v, setV] = useState(null), [err, setErr] = useState(null);
  useEffect(() => { get("ui/settings").then(setV, e => setErr(e.message)); }, []);
  if (err) return html`<p class="warn">${err}</p>`;
  if (!v) return html`<p class="muted">${t("loading")}</p>`;
  const value = (r) => r.secret ? html`<span class=${"chip " + (r.value ? "st-ok" : "")}>${t(r.value ? "c_set" : "c_notSet")}</span>`
    : r.value === null || r.value === "" ? html`<span class="muted">—</span>` : html`<code>${String(r.value)}</code>`;
  return html`<p class="help">${t("c_help")}</p><p>kurag ${v.version}</p>
    ${v.groups.map(g => html`<h2>${t("c_" + g.group)}</h2><div class="scroll"><table class="settings-table">
      <thead><tr><th>${t("c_what")}</th><th>${t("colValue")}</th><th>${t("c_var")}</th><th>${t("colFrom")}</th></tr></thead>
      <tbody>${g.rows.map(r => html`<tr><td class="wrap">${t("c_" + r.var)}</td><td class="wrap">${value(r)}</td>
        <td><code>${r.var}</code></td><td>${t("c_from_" + r.from)}</td></tr>`)}</tbody></table></div>`)}`;
}

function Footer({ ns, jobs, walls, src }) {
  if (!ns) return html`<footer class="foot"></footer>`;
  const { n, chunks } = totals(ns);
  const run = jobs ? jobs.running.filter(j => jobVisible(j, walls, src)) : [];
  const silent = run.filter(j => j.silent).length;
  return html`<footer class="foot">
    <a href="#/jobs">${t("jobsRunning", run.length)}</a>${silent ? html`<span class="warn">${t("jobsSilent", silent)}</span>` : null}
    <span class="grow"></span><span>${t("nsCount")} ${fmt(n)}</span><span>${t("chunkCount")} ${fmt(chunks)}</span></footer>`;
}

// What the address names after the page, for the header and the window's title
const idText = (r) => !r.id ? "" : r.name === "addsrc" ? t("kind_" + r.id) : r.name === "search" ? new URLSearchParams(r.id).get("q") || "" : r.id;

function App() {
  const [r, setR] = useState(route());
  const [, setLang] = useState(lang);
  const [, setScope] = useState(scope);
  const [s, setS] = useState({ ns: null, src: null, error: null });
  const setSrc = (src) => setS(x => ({ ...x, src }));

  useEffect(() => { const f = () => setR(route()); addEventListener("hashchange", f); return () => removeEventListener("hashchange", f); }, []);
  useEffect(() => {
    Promise.all([get("ui/namespaces"), get("ui/sources")])
      .then(([ns, src]) => setS(x => ({ ...x, ns, src, error: null })), e => setS(x => ({ ...x, error: e.message })));
  }, []);
  // jobs every 5 seconds, for the footer, home and the jobs page
  const [jobs, setJobs] = useState(null);
  useEffect(() => {
    const go = () => get("ui/jobs?limit=200").then(setJobs, () => {});
    go();
    const id = setInterval(go, 5000);
    return () => clearInterval(id);
  }, []);
  const where = t(r.name) + (idText(r) ? " · " + idText(r) : "");
  useEffect(() => { document.documentElement.lang = lang; document.title = "kurag · " + where; });

  const walls = s.src ? s.src.walls : [];
  const ns = s.ns && visibleNs(s.ns, walls);
  let body = null;
  if (!s.ns || !s.src) body = html`<p class="muted">${t("loading")}</p>`;
  else if (r.name === "graph") body = html`<${Graph} id=${r.id} sub=${r.sub} walls=${walls} />`;
  else if (r.name === "search") body = html`<${Search} id=${r.id || ""} ns=${ns} walls=${walls} />`;
  else if (r.name === "home") body = html`<${Home} ns=${ns} jobs=${jobs} walls=${walls} src=${s.src} />`;
  else if (r.name === "jobs") body = html`<p class="help">${t("jobsHelp")}</p><${ExtractSchedule} jobs=${jobs} walls=${walls} /><${JobTables} jobs=${jobs} walls=${walls} src=${s.src} recentMax=${200} />`;
  else if (r.name === "namespaces") body = html`<${Namespaces} ns=${ns} />`;
  else if (r.name === "addsrc") body = html`<${AddSource} key=${r.id} kind=${r.id} src=${s.src} ns=${ns} onSrc=${setSrc} />`;
  else if (r.name === "roots") body = html`<${Roots} src=${s.src} onSrc=${setSrc} />`;
  else if (r.name === "sources") body = r.id ? html`<${Source} src=${s.src} name=${r.id} onSrc=${setSrc} />` : html`<${Sources} src=${s.src} onSrc=${setSrc} />`;
  else body = html`<${Settings} />`;
  return html`
    <header class="top">
      <a class="brand" href="#/home"><img src="ui/icon.svg" alt="" width="28" height="28" />kurag</a>
      <span class="where">${where}</span>
      <div class="settings">
        ${walls.length ? html`<label>${t("scope")} <select value=${scope} onChange=${e => { scope = e.target.value; storageSet("kurag.scope", scope); setScope(scope); }}>
          <option value="">${t("scopeOpen")}</option>${walls.map(w => html`<option value=${w}>${w}</option>`)}</select></label>` : null}
        <label>${t("lang")} <select value=${lang} onChange=${e => { lang = e.target.value; storageSet("kurag.lang", lang); setLang(lang); }}>
          <option value="ja">日本語</option><option value="en">English</option></select></label>
        ${s.error ? html`<span class="warn">${s.error}</span>` : null}
      </div>
    </header>
    <div class="shell">
      <aside><nav>${NAV.map(([g, pages]) => html`<div class="group">${t(g)}</div>
        ${pages.map(p => html`<a href=${"#/" + p} class=${p === r.name || (p === "sources" && r.name === "addsrc") ? "on" : ""}>${t(p)}</a>`)}`)}</nav></aside>
      <main class=${r.name === "graph" ? "full" : ""}>
        <p class="help intro">${t("intro_" + r.name)}</p>
        ${body}
      </main>
    </div>
    <${Footer} ns=${ns} jobs=${jobs} walls=${walls} src=${s.src} />`;
}

const root = document.getElementById("root");
root.textContent = ""; // the "loading…" shown until this script runs
render(html`<${App} />`, root);
