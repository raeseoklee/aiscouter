/* ---------- 5. model and sorting ---------- */
const state = {
  data: null, fetchedAt: 0, failing: false, expanded: new Set(), q: "", prov: "all", scope: "all", hs: [], addOpen: false, more: {}, view: ["cards", "tiles"].includes(store("sw-view")) ? "cards" : "list", /* "tiles" is the older name */
  stats: { offset: 0, data: null, err: false, metric: "five", rank: "total", all: false }, hist: new Map(), loginCfg: null, build: null,
};
/* The services, in the order they are listed. key: the account is an API key that is typed on the page and paid by
   use, with money spent and perhaps a budget instead of 5-hour and weekly limits. The hub's table: core/provider.rs. */
const PROV = { claude: { name: "Claude", login: true }, codex: { name: "Codex", login: true }, openrouter: { name: "OpenRouter", login: true, key: true }, litellm: { name: "LiteLLM", login: true, key: true }, mock: { name: "Mock" } };
const PROV_ORDER = Object.keys(PROV);
const provName = p => (PROV[p] ? PROV[p].name : String(p || "?"));
const isKeyProv = p => !!(PROV[p] && PROV[p].key), metered = a => isKeyProv(a.provider);
function acctName(a) { return a.label || a.email || a.account_id; }
/* normalise an API account once per fetch */
function norm(a) {
  const ws = (Array.isArray(a.windows) ? a.windows : []).map(w => ({
    kind: String(w.kind || ""), label: w.label ? String(w.label) : null,
    used: Number.isFinite(Number(w.used_percent)) && w.used_percent != null ? Number(w.used_percent) : null,
    reset: ts(w.resets_at), out: ts(w.runs_out_at),
  })).filter(w => w.used != null);
  const five = ws.find(w => w.kind === "five_hour") || null, week = ws.find(w => w.kind === "weekly") || null, budget = ws.find(w => w.kind === "budget") || null;
  return Object.assign({}, a, {
    w: ws, five, week, budget, extras: ws.filter(w => w !== five && w !== week && w !== budget), models: ws.filter(w => w.kind.indexOf("weekly_model:") === 0),
    collMs: ts(a.collected_at), okMs: ts(a.last_ok_at), use: useNorm(a.use), useT: a.use ? a.use.times : null, via: a.via || [],
  });
}
const isReset = (w, now) => w && w.reset != null && w.reset <= now;
const effUsed = (w, now) => (!w ? null : isReset(w, now) ? 0 : w.used);
/* problem: auth_error > error > stale; "new" = added but never logged in: needs a person, but nothing is broken */
const isPaused = a => a.enabled === false;
function problemOf(a) { if (a.login_state === "syncing" || isPaused(a)) return null; if (a.status === "auth_error") return a.okMs == null ? "new" : "auth"; if (a.status === "error") return "error"; if (a.stale) return "stale"; return null; }
function relevant(a) { const p = [a.five, a.week].filter(Boolean); return p.length ? p : a.w; }
function availability(a, now) {
  if (problemOf(a) || isPaused(a)) return "unknown";
  if (a.status === "rate_limited") return "exhausted";
  const ws = relevant(a);
  if (!ws.length) return "unknown";
  return ws.some(w => effUsed(w, now) >= 100) ? "exhausted" : "usable";
}
function headroom(a, now) {
  const ws = relevant(a); if (!ws.length) return -1;
  return 100 - Math.max(...ws.map(w => effUsed(w, now)));
}
/* ---- header (multi-key) sorting: pure part ----
   Value getters return a number/string, or null when the value is missing.
   Missing values always sort last, whatever the direction. */
const SORT_KEYS = ["prov", "acct", "u5", "r5", "uw", "rw", "ex", "st"];
const STATUS_RANK = { ok: 0, run: 1, rate: 2, paused: 3, new: 4, stale: 5, error: 6, auth: 7 };
function statusRank(a) {
  if (a.login_state === "syncing" || a.login_state === "running") return STATUS_RANK.run;
  const p = problemOf(a);
  if (p) return STATUS_RANK[p];
  if (isPaused(a)) return STATUS_RANK.paused;
  return a.status === "rate_limited" ? STATUS_RANK.rate : STATUS_RANK.ok;
}
const futureReset = (w, now) => (w && w.reset != null && w.reset > now ? w.reset : null);
const SORT_GET = {
  prov: a => { const i = PROV_ORDER.indexOf(a.provider); return i < 0 ? PROV_ORDER.length : i; },
  acct: a => acctName(a),
  u5: (a, now) => (a.five ? effUsed(a.five, now) : null),
  r5: (a, now) => futureReset(a.five, now),
  uw: (a, now) => (a.week ? effUsed(a.week, now) : null),
  rw: (a, now) => futureReset(a.week, now),
  ex: (a, now) => (a.models && a.models.length ? Math.max(...a.models.map(w => effUsed(w, now))) : null),
  st: a => statusRank(a),
};
function makeComparator(keys, now, loc) {
  const col = new Intl.Collator(loc, { numeric: true });
  const cmpv = (u, v) => (typeof u === "string" || typeof v === "string") ? col.compare(String(u), String(v)) : (u < v ? -1 : u > v ? 1 : 0);
  return (x, y) => {
    for (const { k, d } of keys) {
      const u = SORT_GET[k](x, now), v = SORT_GET[k](y, now);
      if (u == null && v == null) continue;
      if (u == null) return 1;
      if (v == null) return -1;
      const c = cmpv(u, v);
      if (c) return c * d;
    }
    return col.compare(acctName(x), acctName(y)) || (x.account_id < y.account_id ? -1 : x.account_id > y.account_id ? 1 : 0);
  };
}
function loadHs() {
  try {
    const j = JSON.parse(localStorage.getItem("sw-sort") || "[]"), out = [];
    if (Array.isArray(j)) for (const e of j) {
      if (e && typeof e === "object" && SORT_KEYS.includes(e.k) && (e.d === 1 || e.d === -1) && !out.some(o => o.k === e.k)) out.push({ k: e.k, d: e.d });
    }
    return out;
  } catch (e) { return []; }
}
function saveHs() { try { if (state.hs.length) localStorage.setItem("sw-sort", JSON.stringify(state.hs)); else localStorage.removeItem("sw-sort"); } catch (e) { /* ignore */ } }
/* plain: this key only (asc -> desc -> cleared); multi: add / flip / remove in place */
function sortToggle(hs, k, multi) {
  const i = hs.findIndex(x => x.k === k);
  if (multi) {
    if (i < 0) return hs.concat({ k, d: 1 });
    if (hs[i].d === 1) return hs.map((x, j) => (j === i ? { k, d: -1 } : x));
    return hs.filter((x, j) => j !== i);
  }
  if (hs.length === 1 && i === 0) return hs[0].d === 1 ? [{ k, d: -1 }] : [];
  return [{ k, d: 1 }];
}
const PLAN = { max_20x: "Max 20x", max_5x: "Max 5x", pro: "Pro", plus: "Plus" };
const manyProviders = () => new Set(state.data.accounts.map(a => a.provider)).size > 1;
const planText = a => (a.plan ? PLAN[a.plan] || a.plan : "");
const fullName = a => [acctName(a), provName(a.provider), planText(a)].filter(Boolean).join(", ");
const sevOf = p => (p >= 100 ? "full" : p >= 90 ? "near" : "");
/* Three groups answer the three questions; API keys are a group of their own ("how much is spent?"). */
function groupOf(a, now) {
  if (problemOf(a) || a.login_state === "syncing") return "fault";
  if (isPaused(a)) return "paused";
  if (metered(a)) return "api";
  return availability(a, now) === "usable" ? "open" : availability(a, now) === "exhausted" ? "wait" : "fault";
}
/* A spent account opens at the latest reset among its windows at 100% or more. */
function openAt(a, now) {
  const r = [a.five, a.week].filter(w => w && effUsed(w, now) >= 100).map(w => w.reset);
  return !r.length || r.some(x => x == null) ? null : Math.max(...r);
}
/* how far a key's budget is used; -1 without one: that is not 0% */
const budgetUsed = (a, now) => (a.budget ? effUsed(a.budget, now) : -1);
/* "$12.50"; less than a cent, but not nothing: "<$0.01" */
function money(v, cur) {
  const f = x => { try { return new Intl.NumberFormat(locale(), { style: "currency", currency: cur || "USD", currencyDisplay: "narrowSymbol", minimumFractionDigits: 2, maximumFractionDigits: 2 }).format(x); } catch (e) { return x.toFixed(2) + " " + cur; } };
  return v > 0 && v < .01 ? "<" + f(.01) : f(v);
}
/* What a key has spent: `main` is the figure to show large (of the budget's period, else of the longest known time),
   `of` the budget, `rest` the other periods as [text key, amount]. A period that has ended counts from 0 again. */
function spendOf(a, now) {
  const s = a.spend, n = x => (Number.isFinite(x) ? x : null); if (!s) return null;
  const P = [["sp_day", n(s.day)], ["sp_wk", n(s.week)], ["sp_mo", n(s.month)], ["sp_all", n(s.total)]].filter(x => x[1] != null), lim = n(s.limit);
  const per = n(s.period) == null ? null : isReset(a.budget, now) ? 0 : n(s.period), long = P.find(x => x[0] === "sp_mo") || P[P.length - 1];
  const main = per != null ? per : long ? long[1] : null; if (main == null) return null;
  return { main, label: per != null ? (lim != null ? "sp_bud" : "sp_per") : long[0], of: lim, cur: s.currency, rest: P.filter(x => per != null || x !== long) };
}
const spendRest = s => s.rest.map(([k, v]) => t(k) + " " + money(v, s.cur)).join(" · ");
const byName = (x, y) => acctName(x).localeCompare(acctName(y), locale(), { numeric: true });
const FAULT_ORDER = { auth: 0, error: 1, stale: 2, new: 3 };
/* -> [{ key: "open" | "wait" | "fault" | "paused" | null, list }]; one unnamed group while sorted by header */
function grouped(now) {
  const q = state.q.trim().toLowerCase();
  const L = state.data.accounts.filter(a => inScope(a) && (state.prov === "all" || a.provider === state.prov) && (!q || [a.owner && a.owner.name, a.use && a.use.map(x => x.name).join(" "), a.label, a.email, a.account_id, a.plan, provName(a.provider), provName(a.provider) + " " + planText(a)].some(s => s && String(s).toLowerCase().includes(q))));
  if (state.hs.length) return [{ key: null, list: L.sort(makeComparator(state.hs, now, locale())) }];
  const g = { open: [], wait: [], api: [], fault: [], paused: [] };
  for (const a of L) g[groupOf(a, now)].push(a);
  g.open.sort((x, y) => headroom(y, now) - headroom(x, now) || byName(x, y));
  g.wait.sort((x, y) => (openAt(x, now) || Infinity) - (openAt(y, now) || Infinity) || byName(x, y));
  g.api.sort((x, y) => budgetUsed(y, now) - budgetUsed(x, now) || byName(x, y));
  g.fault.sort((x, y) => (FAULT_ORDER[problemOf(x)] || 0) - (FAULT_ORDER[problemOf(y)] || 0) || byName(x, y));
  g.paused.sort(byName);
  return ["open", "wait", "api", "fault", "paused"].map(key => ({ key, list: g[key] })).filter(x => x.list.length);
}

