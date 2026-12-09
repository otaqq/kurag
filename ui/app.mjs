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
    lang: "Language", loading: "loading…", notYet: "Not built yet.",
    intro_home: "What kurag holds, and what it is doing.",
    intro_search: "Search one or more namespaces and read the chunks that come back.",
    intro_graph: "The sections of a namespace and how similar they are: pick or search a section to draw the ones around it.",
    intro_sources: "The folders and sites kurag-sync reads, and their options.",
    intro_namespaces: "The namespaces (shelves) on this server and how many chunks each holds.",
    intro_jobs: "Sync, extraction and other work: who runs it, since when, how far it is and when it should end.",
    intro_settings: "The settings of this server.",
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
    // scope and sources
    scope: "Scope", scopeOpen: "outside walls", hiddenN: (n) => `${n} behind another wall hidden (pick its scope in the header)`,
    srcHelp: "Changes made here are kept on the server and laid over the sources file (TOML) by kurag-sync from its next run. The file gives the initial values; “Back to TOML” undoes a change.",
    noBase: "kurag-sync has not sent its sources yet: it does on every run (run, status, shelves).",
    baseAt: (t) => `Sources file last sent by kurag-sync: ${t}`,
    colName: "Name", colType: "Type", colKind: "Kind", colLabel: "Label", colSchedule: "Schedule", colShelf: "Namespace",
    colEnabled: "On", colChanged: "Changed", yes: "yes", no: "off",
    onScreen: "changed here", addedHere: "added here", wall: "wall",
    newSource: "New source", newName: "name (letters, digits, _ . -)", add: "Add",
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
    foldersHelp: "Folders under the roots of the sources file (roots), as kurag-sync last listed them. Only these can be set here.",
    noRoots: "The sources file names no roots: add roots = [\"/path\", ...] at its top to choose folders here.",
    foldersAt: (t) => `Listed by kurag-sync: ${t}`, noFolders: "kurag-sync has not listed the folders yet (it does on run and shelves).",
    truncated: "(cut: too deep or too many folders)", filterFolders: "part of the folder path", shownOf: (a, b) => `${a} of ${b} shown`,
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
  },
  ja: {
    g_find: "探す", g_knowledge: "知識", g_run: "動かす",
    home: "ホーム", search: "検索", graph: "関連図", sources: "情報源", namespaces: "棚", jobs: "仕事", settings: "設定",
    lang: "言語", loading: "読み込み中…", notYet: "まだ作っていません。",
    intro_home: "kurag が何を持っていて、今何をしているか。",
    intro_search: "1 つか複数の棚（namespace）を検索して、返ってきたチャンクを読む。",
    intro_graph: "棚の中の節（section）と、その似ている度合い。節を選ぶか検索すると、まわりの節を描く。",
    intro_sources: "kurag-sync が読むフォルダとサイト、その設定。",
    intro_namespaces: "このサーバーの棚（namespace）と、それぞれのチャンクの数。",
    intro_jobs: "同期・抽出などの仕事: 誰が、いつから、どこまで進み、いつ終わる見込みか。",
    intro_settings: "このサーバーの設定。",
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
    scope: "scope", scopeOpen: "壁の外", hiddenN: (n) => `ほかの壁の向こうの ${n} 件を隠しています（ヘッダーでその scope を選ぶと出ます）`,
    srcHelp: "ここで変えた値はサーバーに残り、kurag-sync が次に動くときから、情報源のファイル（TOML）の上に重ねて使います。ファイルが初期値で、「TOML に戻す」で変更を取り消せます。",
    noBase: "kurag-sync がまだ情報源を送っていません。kurag-sync は動くたび（run・status・shelves）に送ります。",
    baseAt: (t) => `kurag-sync が情報源のファイルを最後に送った時刻: ${t}`,
    colName: "名前", colType: "type", colKind: "kind", colLabel: "label", colSchedule: "予定", colShelf: "棚",
    colEnabled: "有効", colChanged: "変更", yes: "有効", no: "止め",
    onScreen: "ここで変更", addedHere: "ここで追加", wall: "壁",
    newSource: "情報源を足す", newName: "名前（英数字と _ . -）", add: "足す",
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
    foldersHelp: "情報源のファイルの roots の下のフォルダ（kurag-sync が最後に調べたもの）。ここで選べるのは、この中だけ。",
    noRoots: "情報源のファイルに roots がありません。ここでフォルダを選ぶには、ファイルの一番上に roots = [\"/path\", ...] を足してください。",
    foldersAt: (t) => `kurag-sync が調べた時刻: ${t}`, noFolders: "kurag-sync がまだフォルダを調べていません（run と shelves のたびに調べます）。",
    truncated: "（深すぎるか多すぎて、途中まで）", filterFolders: "フォルダの path の一部", shownOf: (a, b) => `${b} 件のうち ${a} 件`,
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

const NAV = [["g_find", ["home", "search", "graph"]], ["g_knowledge", ["sources", "namespaces"]], ["g_run", ["jobs", "settings"]]];
const PAGES = NAV.flatMap(([, p]) => p);

function route() {
  const p = location.hash.replace(/^#\/?/, "").split("/");
  return { name: PAGES.includes(p[0]) ? p[0] : "home", id: p[1] ? decodeURIComponent(p[1]) : null };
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

function Home({ ns, jobs, walls, src }) {
  const { n, chunks } = totals(ns);
  const running = jobs ? jobs.running.filter(j => jobVisible(j, walls, src)).length : null;
  return html`<div class="tiles">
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

// The graph page keeps its own DOM (graph.mjs); this only mounts it, and tells it when the address names a namespace
function Graph({ id, walls }) {
  const el = useRef(null), view = useRef(null);
  useEffect(() => {
    view.current = mount(el.current, {
      namespace: id, t, visible: (a) => inScope(wallOf(a, walls)),
      choose: (a) => { if (route().id !== a) location.replace("#/graph/" + encodeURIComponent(a)); },
    });
    return () => view.current.destroy();
  }, [lang, scope, walls.join()]);
  useEffect(() => { if (id) view.current.show(id); }, [id]);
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

// The folders under the roots; what a folder can become depends on the source's type
function FolderPicker({ s, save }) {
  const [d, setD] = useState(null), [q, setQ] = useState(""), [err, setErr] = useState(null);
  useEffect(() => { get("ui/folders").then(setD, e => setErr(e.message)); }, []);
  if (err) return html`<p class="warn">${err}</p>`;
  if (!d) return html`<p class="muted">${t("loading")}</p>`;
  const roots = d.roots.filter(r => inScope(r.wall));
  if (!d.at) return html`<p class="empty">${t("noFolders")}</p>`;
  const type = s.values.type, v = s.values;
  const rows = [];
  for (const r of roots) for (const [rel, n] of r.dirs) rows.push({ path: rel ? `${r.path}/${rel}` : r.path, depth: rel ? rel.split("/").length : 0, n, root: !rel, r });
  const ql = q.toLowerCase();
  const hit = rows.filter(x => !ql || x.path.toLowerCase().includes(ql));
  const shown = hit.slice(0, 400);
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
  return html`<p class="help">${t("foldersHelp")} ${t("foldersAt", when(d.at))}</p>
    ${!roots.length ? html`<p class="empty">${t("noRoots")}</p>` : html`
    <div class="toolbar"><input type="search" placeholder=${t("filterFolders")} value=${q} onInput=${e => setQ(e.target.value)} />
      <span class="muted">${t("shownOf", shown.length, hit.length)}</span>
      ${roots.some(r => r.truncated) ? html`<span class="warn">${t("truncated")}</span>` : null}</div>
    <div class="scroll folders"><table><tbody>${shown.map(x => html`<tr>
      <td class="wrap"><span style=${`padding-left:${ql ? 0 : x.depth * 14}px`}><code>${ql || x.root ? x.path : x.path.split("/").pop()}</code></span>
        ${x.r.wall ? html` <span class="chip">${t("wall")} ${x.r.wall}</span>` : null}</td>
      <td class="num muted">${t("filesN", x.n)}</td><td>${actions(x)}</td></tr>`)}</tbody></table></div>`}`;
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
  const [name, setName] = useState(""), [type, setType] = useState("dir"), [err, setErr] = useState(null);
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
    ${list.length ? html`<div class="scroll"><table>
      <thead><tr><th>${t("colName")}</th><th>${t("colType")}</th><th>${t("colKind")}</th><th>${t("colLabel")}</th>
        <th>${t("colSchedule")}</th><th>${t("colLast")}</th><th>${t("colNext")}</th><th>${t("colShelf")}</th><th>${t("colEnabled")}</th><th>${t("colFiles")}</th><th>${t("colChanged")}</th></tr></thead>
      <tbody>${list.map(s => html`<tr class=${s.values.enabled === false ? "off" : ""}>
        <td><a href=${"#/sources/" + encodeURIComponent(s.name)}>${s.name}</a>${s.wall ? html` <span class="chip">${t("wall")} ${s.wall}</span>` : null}</td>
        <td>${show(s.values.type)}</td><td>${show(s.values.kind)}</td><td class="wrap">${show(s.values.label)}</td>
        <td>${schedule(s.values)}</td><td>${when((s.schedule || {}).last)}</td>
        <td>${nextText(s.schedule)}${(s.schedule || {}).queued ? html` <span class="chip on">${t("queuedN", s.schedule.queued)}</span>` : null}</td>
        <td>${shelf(s.values)}</td>
        <td>${s.values.enabled === false ? t("no") : t("yes")}</td>
        <td><${FileCounts} files=${s.files} /></td>
        <td>${!s.in_toml ? html`<span class="chip on">${t("addedHere")}</span>` : s.changed ? html`<span class="chip on">${t("onScreen")}</span>` : null}</td>
      </tr>`)}</tbody></table></div>` : null}
    ${hidden ? html`<p class="help">${t("hiddenN", hidden)}</p>` : null}
    <h2>${t("newSource")}</h2>
    <form class="row-form" onSubmit=${add}>
      <input placeholder=${t("newName")} value=${name} onInput=${e => setName(e.target.value)} pattern="[A-Za-z0-9_.\-]+" required />
      <select value=${type} onChange=${e => setType(e.target.value)}>${["dir", "git", "shelf", "shelves", "web"].map(x => html`<option>${x}</option>`)}</select>
      <button>${t("add")}</button>
      ${err ? html`<span class="warn">${err}</span>` : null}
    </form>
    <${Export} src=${{ ...src, sources: list }} />`;
}

// One key: shown, or edited in place (text for text, a box for true/false, JSON for the rest)
function KeyRow({ k, over, save }) {
  const [editing, setEditing] = useState(false);
  const v = k.value;
  const [text, setText] = useState("");
  const start = () => { setText(typeof v === "string" ? v : JSON.stringify(v ?? "")); setEditing(true); };
  const commit = () => {
    let nv = text;
    if (typeof v !== "string") { try { nv = JSON.parse(text); } catch { nv = text; } }
    save(k.key, nv); setEditing(false);
  };
  const value = typeof v === "boolean"
    ? html`<label><input type="checkbox" checked=${v} onChange=${e => save(k.key, e.target.checked)} /> ${show(v)}</label>`
    : editing
      ? html`<span class="edit"><textarea rows=${Math.min(8, 1 + (text.match(/\n/g) || []).length)} value=${text} onInput=${e => setText(e.target.value)}></textarea>
          <button onClick=${commit}>${t("save")}</button><button onClick=${() => setEditing(false)}>${t("cancel")}</button></span>`
      : html`<code>${show(v)}</code>`;
  return html`<tr class=${"from-" + k.from}>
    <td><code>${k.key}</code></td>
    <td class="wrap">${value}</td>
    <td class="wrap muted"><code>${show(k.toml)}</code></td>
    <td>${t("from_" + k.from)}</td>
    <td>${!editing && typeof v !== "boolean" && k.from !== "removed" ? html`<button onClick=${start}>${t("edit")}</button>` : null}
      ${k.from !== "removed" ? html` <button onClick=${() => save(k.key, null)}>${t("remove")}</button>` : null}
      ${k.key in over && k.toml !== undefined && k.toml !== null ? html` <button onClick=${() => save(k.key, undefined)}>${t("backToToml")}</button>` : null}</td>
  </tr>`;
}

function Source({ src, name, onSrc }) {
  const [err, setErr] = useState(null), [nk, setNk] = useState(""), [nv, setNv] = useState(""), [pick, setPick] = useState(false);
  const [mins, setMins] = useState(""), [queued, setQueued] = useState(false);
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
    <div class="scroll"><table class="keys">
      <thead><tr><th>${t("colKey")}</th><th>${t("colValue")}</th><th>${t("colToml")}</th><th>${t("colFrom")}</th><th></th></tr></thead>
      <tbody>${s.keys.map(k => html`<${KeyRow} key=${k.key + JSON.stringify(k.value)} k=${k} over=${over} save=${save} />`)}</tbody>
    </table></div>
    <h2>${t("addKey")}</h2>
    <form class="row-form" onSubmit=${addKey}>
      <input placeholder=${t("keyName")} value=${nk} onInput=${e => setNk(e.target.value)} pattern="[A-Za-z0-9_]+" required />
      <input class="grow" placeholder=${t("valueJson")} value=${nv} onInput=${e => setNv(e.target.value)} required />
      <button>${t("add")}</button>
    </form>
    ${s.changed || !s.in_toml ? html`<p><button onClick=${reset}>${s.in_toml ? t("resetAll") : t("deleteSource")}</button></p>` : null}
    ${s.values.type !== "git" ? html`<h2>${t("pickFolder")}</h2>
      <p><button onClick=${() => setPick(!pick)}>${pick ? t("hideFolders") : t("pickFolder")}</button></p>
      ${pick ? html`<${FolderPicker} s=${s} save=${save} />` : null}` : null}
    <${Files} name=${name} report=${s.report} counts=${s.files} s=${s} save=${save} />`;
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
  useEffect(() => { document.documentElement.lang = lang; document.title = "kurag · " + t(r.name) + (r.id ? " · " + r.id : ""); });

  const where = t(r.name) + (r.id ? " · " + r.id : "");
  const walls = s.src ? s.src.walls : [];
  const ns = s.ns && visibleNs(s.ns, walls);
  let body = null;
  if (!s.ns || !s.src) body = html`<p class="muted">${t("loading")}</p>`;
  else if (r.name === "graph") body = html`<${Graph} id=${r.id} walls=${walls} />`;
  else if (r.name === "home") body = html`<${Home} ns=${ns} jobs=${jobs} walls=${walls} src=${s.src} />`;
  else if (r.name === "jobs") body = html`<p class="help">${t("jobsHelp")}</p><${JobTables} jobs=${jobs} walls=${walls} src=${s.src} recentMax=${200} />`;
  else if (r.name === "namespaces") body = html`<${Namespaces} ns=${ns} />`;
  else if (r.name === "sources") body = r.id ? html`<${Source} src=${s.src} name=${r.id} onSrc=${setSrc} />` : html`<${Sources} src=${s.src} onSrc=${setSrc} />`;
  else body = html`<p class="empty">${t("notYet")}</p>`;
  return html`
    <header class="top">
      <a class="brand" href="#/home">kurag</a>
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
        ${pages.map(p => html`<a href=${"#/" + p} class=${p === r.name ? "on" : ""}>${t(p)}</a>`)}`)}</nav></aside>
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
