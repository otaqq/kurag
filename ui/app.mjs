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

function Home({ ns }) {
  const { n, chunks } = totals(ns);
  return html`<div class="tiles">
      <a class="tile" href="#/namespaces"><div class="tile-n">${fmt(n)}</div><div class="muted">${t("nsCount")}</div></a>
      <div class="tile"><div class="tile-n">${fmt(chunks)}</div><div class="muted">${t("chunkCount")}</div></div>
    </div>`;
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
function Graph({ id }) {
  const el = useRef(null), view = useRef(null);
  useEffect(() => {
    view.current = mount(el.current, {
      namespace: id, t,
      choose: (a) => { if (route().id !== a) location.replace("#/graph/" + encodeURIComponent(a)); },
    });
    return () => view.current.destroy();
  }, [lang]);
  useEffect(() => { if (id) view.current.show(id); }, [id]);
  return html`<div class="graph-page" ref=${el}></div>`;
}

function Footer({ ns }) {
  if (!ns) return html`<footer class="foot"></footer>`;
  const { n, chunks } = totals(ns);
  return html`<footer class="foot"><span>${t("nsCount")} ${fmt(n)}</span><span>${t("chunkCount")} ${fmt(chunks)}</span></footer>`;
}

function App() {
  const [r, setR] = useState(route());
  const [, setLang] = useState(lang);
  const [s, setS] = useState({ ns: null, error: null });

  useEffect(() => { const f = () => setR(route()); addEventListener("hashchange", f); return () => removeEventListener("hashchange", f); }, []);
  useEffect(() => { get("ui/namespaces").then(ns => setS({ ns, error: null }), e => setS(x => ({ ...x, error: e.message }))); }, []);
  useEffect(() => { document.documentElement.lang = lang; document.title = "kurag · " + t(r.name) + (r.id ? " · " + r.id : ""); });

  const where = t(r.name) + (r.id ? " · " + r.id : "");
  let body = null;
  if (r.name === "graph") body = html`<${Graph} id=${r.id} />`;
  else if (r.name === "home" || r.name === "namespaces") {
    body = !s.ns ? html`<p class="muted">${t("loading")}</p>`
      : r.name === "home" ? html`<${Home} ns=${s.ns} />` : html`<${Namespaces} ns=${s.ns} />`;
  } else body = html`<p class="empty">${t("notYet")}</p>`;
  return html`
    <header class="top">
      <a class="brand" href="#/home">kurag</a>
      <span class="where">${where}</span>
      <div class="settings">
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
    <${Footer} ns=${s.ns} />`;
}

const root = document.getElementById("root");
root.textContent = ""; // the "loading…" shown until this script runs
render(html`<${App} />`, root);
