/* ---------- 6. usage block: label, bar, percentage used, reset ---------- */
const isIdle = w => w.reset == null && !w.used;
function gauge(u, old) { return h("div", { class: "gauge " + (old ? "old" : sevOf(u)), "aria-hidden": "true" }, h("i", { style: { width: clamp(u, 0, 100) + "%" } })); }
function pctEl(u, old) {
  if (u >= 100 && !old) return h("div", { class: "pct full", title: pct(u) }, t("spent"));
  return h("div", { class: "pct" + (old ? " old" : u === 0 ? " zero" : "") }, pct(u));
}
function whenEl(w, now) {
  if (!futureReset(w, now)) return h("div", { class: "when idle" }, t(isIdle(w) ? "idle" : "reset_done"));
  return h("div", { class: "when" }, h("span", { class: "cap" }, t("c_left")), cdNode(w.reset, now), h("span", { class: "clk" }, fmtWhen(w.reset)));
}
function blockEl(w, label, now, old, fresh) {
  /* this plan has no such window: say so, unlike an idle window (0%); before the first login nothing is known */
  if (!w) return h("div", { class: "blk none-w" }, h("span", { class: "lab" }, label), h("span", { class: "na" }, fresh ? "" : t("na")));
  const u = effUsed(w, now);
  return h("div", { class: "blk", title: old ? t("old_t") : null }, h("span", { class: "lab" }, label), gauge(u, old), pctEl(u, old), whenEl(w, now));
}
function loginBtn(a) {
  if (!canAct(a)) return null;
  if (lgActiveFor(a.account_id) || a.login_state === "running") return h("button", { type: "button", class: "btn", "data-f": "l:" + a.account_id, title: t("lg_running"), on: { click: e => { e.stopPropagation(); beginLogin(a); } } }, h("span", { class: "pulse", "aria-hidden": "true" }), t("lg_open_running"));
  if (a.login_state === "syncing") return h("span", { class: "lst", role: "status", title: t("lg_syncing") }, h("span", { class: "pulse", "aria-hidden": "true" }), t("sh_sync"));
  if (!loginReady(a)) return null;
  return h("button", { type: "button", class: "btn" + (problemOf(a) === "auth" ? " fix" : ""), "data-f": "l:" + a.account_id, on: { click: e => { e.stopPropagation(); beginLogin(a); } } }, t(metered(a) ? (problemOf(a) === "new" ? "lk_enter" : "lk_again") : problemOf(a) === "new" || /^not logged in/i.test(a.error || "") ? "lg_login" : "lg_relogin"));
}
/* Login controls of the expanded account; without a working web login, how to do it from a terminal. */
function loginBlock(a) {
  if (!canAct(a)) return null;
  const c = state.loginCfg, b = LOGIN_PROVIDERS.includes(a.provider) ? loginBtn(a) : null;
  if (b) return h("div", { class: "act" }, b);
  if (!c || !LOGIN_PROVIDERS.includes(a.provider)) return null;
  const hint = !c.enabled ? (/AISCOUTER_WEB_LOGIN/.test(c.reason || "") ? t("lg_hint_off") : t("lg_hint_pw")) : t("lg_hint_gw");
  if (metered(a)) return h("div", { class: "act hint" }, h("p", null, t(c.enabled ? "lk_hint_gw" : "lk_hint_off")));
  return h("div", { class: "act hint" }, h("p", null, hint, h("code", null, "docker compose exec worker aiscouter-gateway login " + a.account_id)));
}
/* ---- secondary facts, never used for grouping, ranking or "usable now" ---- */
const modelName = w => (w.label || w.kind.replace(/^(weekly_)?(model:)?/, "")).replace(/^7d\s+/, "");
/* the per-model weekly window in the heaviest use, or null */
function topModel(a, now) {
  let best = null;
  for (const w of a.models || []) { const u = effUsed(w, now); if (!best || u > best.u) best = { w, u }; }
  return best;
}
/* "Fable 40%" / "Fable 소진": plain text; amber from 90% */
function modelEl(a, now, cls) {
  const m = topModel(a, now); if (!m) return null;
  const name = modelName(m.w), tip = t("mdl_tip", name, pct(m.u));
  return h("span", { class: (cls || "mdl") + (m.u >= 90 ? " hot" : ""), title: tip }, h("span", { "aria-hidden": "true" }, name + " " + (m.u >= 100 ? t("spent") : pct(m.u))), h("span", { class: "sr" }, tip));
}
/* usage-reset credits (only ever read): null unless at least one is available; expiries already past are dropped */
function creditsOf(a, now) {
  const c = a.reset_credits, n = c ? Math.floor(Number(c.available)) : 0;
  if (!(n > 0)) return null;
  const exp = (Array.isArray(c.expires_at) ? c.expires_at : []).map(ts).filter(x => x != null && x > now).sort((x, y) => x - y);
  return { n, exp };
}
const CR_SOON = 3 * DAY_MS;
const fmtDay = ms => { const d = new Date(ms); return d.getMonth() + 1 + "/" + d.getDate(); };
const fmtStamp = ms => fmtDay(ms) + " (" + new Date(ms).toLocaleDateString(locale(), { weekday: "short" }) + ") " + hm(ms);
function creditEl(c, now, cls) {
  const tip = c.exp.length ? t("cr_tip", c.n, fmtStamp(c.exp[0])) : t("cr_tip0", c.n);
  return h("span", { class: (cls || "cr") + (c.exp.length && c.exp[0] - now < CR_SOON ? " soon" : ""), title: tip }, icon("ticket"), h("span", { "aria-hidden": "true" }, c.n), c.exp.length ? h("span", { class: "cr-d", "aria-hidden": "true" }, "· " + t("cr_until", fmtDay(c.exp[0]))) : null, h("span", { class: "sr" }, tip));
}
function creditDetail(c, now) {
  const soon = e => (e - now < CR_SOON ? "soon" : null);
  if (c.n === 1 && c.exp.length === 1) return h("span", { class: soon(c.exp[0]) }, t("cr_one", c.n, fmtStamp(c.exp[0])));
  return [h("div", null, t("cr_cnt", c.n)), c.exp.map(e => h("div", { class: soon(e) }, t("cr_until", fmtStamp(e))))];
}
/* who is using it comes first; its own end time takes the place of the model use, and a credit keeps its count only */
const secNodes = (a, now, card) => { const u = useEl(a), me = u && a.use[0].me, m = me && !card ? null : modelEl(a, now), c = me && !card ? null : creditsOf(a, now); return [u, m, c ? creditEl(u && !card ? { n: c.n, exp: [] } : c, now) : null].filter(Boolean); };
/* Status: only for accounts that need something; the group heading covers the ordinary states. */
function statusEl(a, g, card, now) {
  const p = problemOf(a), run = (LOGIN_PROVIDERS.includes(a.provider) && lgActiveFor(a.account_id)) || a.login_state;
  const two = (cls, k, todo) => h("div", null, h("div", { class: cls }, t(k)), !card && useEl(a, true) ? h("small", null, useEl(a, true)) : todo ? h("small", { class: "sub-l" }, t(todo)) : null), quick = useQuick(a);
  if (run && canAct(a)) return h("div", { class: "st" }, loginBtn(a));
  /* someone else has to act: the reason in plain text, not in red */
  if (p && !mustFix(a)) return h("div", { class: "st" }, two("", "sh_" + p, p === "new" && canAct(a) ? null : a.shared ? (a.group ? "do_mgr_s" : "do_admin_s") : isGiven(a) && (p === "auth" || p === "new") ? "do_owner_s" : null), p === "new" && canAct(a) ? loginBtn(a) : quick);
  if (p) return h("div", { class: "st", title: t("last_ok", fmtAgo(Date.now() - (a.okMs || a.collMs || Date.now()))) }, two(p === "new" ? "" : "bad", "sh_" + p, p === "new" || (p === "auth" && (canAct(a) || a.mine)) ? null : p === "auth" && !a.shared ? "do_owner_s" : "do_" + p), p === "auth" || p === "new" ? loginBtn(a) : quick);
  if (isPaused(a)) return h("div", { class: "st" }, two("", "sh_paused"), quick);
  if (a.status === "rate_limited") return h("div", { class: "st" }, two("", "sh_rate", "do_rate"), quick);
  if (g === "fault") return h("div", { class: "st", title: t("do_none") }, two("", "sh_none"), quick);
  const sec = card ? [] : secNodes(a, now);
  return h("div", { class: "st" + (sec.length ? " sec" : "") }, sec, quick);
}

/* ---------- 7. list and cards (design: Main, Main-Cards) ---------- */
/* account cell: name (own accounts in accent blue), a tag (팀 / <group> 그룹 / 개인 / <owner>의 계정), provider and plan */
function acctTag(a) {
  if (oldWay() || isMon()) return null;
  if (a.shared) return h("span", { class: "tag" }, sharedText(a));
  return h("span", { class: "tag own", title: ownText(a) }, a.mine ? t("own_mine") : a.owner ? t("tag_owner", a.owner.name) : t("own_mine"));
}
function acctEl(a, open, card) {
  return h("div", { class: "acct" }, h("div", { class: "nm-l" },
    h(card ? "h3" : "span", { class: "nm-w" }, h("button", { type: "button", class: "nm-b" + (a.mine && !previewing() ? " own-n" : ""), "data-f": "r:" + a.account_id, "aria-expanded": String(open), "aria-label": fullName(a), title: acctName(a) }, acctName(a))), acctTag(a)),
    h("div", { class: "pv-l" }, h("span", { class: "pvn" }, provIcon(a.provider), provName(a.provider)), planText(a) ? h("span", { class: "plan" }, planText(a)) : null));
}
/* one window as bar + percentage + "6일 08:22 · 수 20:00"; the 5h window gets the thin bar */
function barCell(w, now, five, old, fresh, card) {
  if (!w) return h("div", { class: "bc nwin" + (five ? " f5" : "") }, card ? h("div", { class: "bh" }, h("span", { class: "lab" }, t(five ? "w5" : "wk")), h("span", { class: "na" }, fresh ? "" : t("na"))) : h("span", { class: "na" }, fresh ? "" : t("na")), card ? h("div", { class: "gauge" + (five ? " g5" : "") }) : null);
  const u = effUsed(w, now), full = u >= 100 && !old, cls = old ? "old" : full ? "full" : u >= 90 ? "near" : "";
  const g = h("div", { class: "gauge " + cls + (five ? " g5" : ""), "aria-hidden": "true" }, h("i", { style: { width: clamp(u, 0, 100) + "%" } }));
  const p = h("span", { class: "pct " + cls + (u === 0 && !old ? " zero" : "") }, full ? t("spent") : pct(u));
  const fr = futureReset(w, now), line = h("span", { class: "when" }, fr ? [cdNode(w.reset, now, true), " · " + fmtAt(w.reset)] : t(isIdle(w) ? "idle" : "reset_done"));
  if (card) return h("div", { class: "bc" + (five ? " f5" : ""), title: old ? t("old_t") : null }, h("div", { class: "bh" }, h("span", { class: "lab" }, t(five ? "w5" : "wk")), p), g, line);
  return h("div", { class: "bc" + (five ? " f5" : ""), title: old ? t("old_t") : null }, h("div", { class: "bl" }, g, p), line);
}
/* an API key: "$12.50 / $50.00" with a bar, or only the amount when it has no budget */
function spendCell(a, now, old, reset) {
  const s = spendOf(a, now); if (!s) return h("div", { class: "bc nwin" }, h("span", { class: "na" }, problemOf(a) === "new" ? "" : t("na")));
  const w = a.budget, u = w ? effUsed(w, now) : 0, cls = old ? "old" : u >= 100 ? "full" : u >= 90 ? "near" : "";
  return h("div", { class: "bc spd", title: old ? t("old_t") : null },
    h("div", { class: "bh" }, h("span", { class: "amt num" }, money(s.main, s.cur), s.of != null ? h("small", null, " / " + money(s.of, s.cur)) : null), w ? h("span", { class: "pct " + cls }, u >= 100 && !old ? t("spent") : pct(u)) : null),
    w ? h("div", { class: "gauge " + cls, "aria-hidden": "true" }, h("i", { style: { width: clamp(u, 0, 100) + "%" } })) : null,
    h("span", { class: "when" }, s.of == null ? t(s.label) + " · " + t("sp_nolim") : reset && w ? resetLine(w, now) : t("sp_bud")));
}
const resetLine = (w, now) => (futureReset(w, now) ? [cdNode(w.reset, now, true), " · " + fmtAt(w.reset)] : t(w.reset ? "reset_done" : "sp_never"));
const spendMore = (a, now) => { const s = spendOf(a, now); return s && s.rest.length ? h("span", { class: "num sp-r" }, spendRest(s)) : h("span", { class: "quiet" }, "–"); };
/* extra facts: the busiest per-model weekly window, usage-reset credits */
function extraEl(a, now) { const m = modelEl(a, now, "mdl"), c = creditsOf(a, now); return m || c ? h("div", { class: "xt" }, m, c ? creditEl(c, now) : null) : null; }
/* what is wrong, said in a word or two, with the login button for those who can fix it */
function faultEl(a, now) {
  const p = problemOf(a), run = (LOGIN_PROVIDERS.includes(a.provider) && lgActiveFor(a.account_id)) || a.login_state;
  if (run && canAct(a)) return h("div", { class: "st" }, loginBtn(a));
  if (p) { const sub = p === "new" && canAct(a) ? null : !canAct(a) ? (a.shared ? (a.group ? "do_mgr_s" : "do_admin_s") : (p === "auth" || p === "new") ? "do_owner_s" : null) : null;
    return h("div", { class: "st" }, h("div", null, h("div", { class: mustFix(a) && p !== "new" ? "bad" : "" }, t("sh_" + p)), sub ? h("small", null, t(sub)) : null), p === "auth" || p === "new" ? loginBtn(a) : null); }
  if (isPaused(a)) return h("div", { class: "st" }, t("sh_paused"));
  if (a.status === "rate_limited") return h("div", { class: "st" }, h("div", null, t("sh_rate"), h("small", null, t("do_rate"))));
  return h("div", { class: "st", title: t("do_none") }, t("sh_none"));
}
/* the use column: chips and buttons (6.1); a waiting account offers the watch instead */
function useOrWatch(a, g) {
  if (g === "wait") return h("div", { class: "uw" }, useEl(a), watchBtn(a));
  if (g === "fault" || g === "paused") return h("div", { class: "uw" }, useEl(a), faultEl(a, Date.now()));
  return useCellEl(a);
}
/* the waiting account: which limit, and when it opens */
function spentWhy(a, now) { const s = boardSpentKinds(a, now); return t(s.five && s.week ? "sp_both" : s.five ? "sp_five" : "sp_week"); }
const boardSpentKinds = (a, now) => ({ five: !!a.five && effUsed(a.five, now) >= 100, week: !!a.week && effUsed(a.week, now) >= 100 });
function waitCells(a, now) {
  const at = openAt(a, now), s = boardSpentKinds(a, now), w = s.week || !s.five ? a.week : a.five;
  const bar = w ? h("div", { class: "bc" }, h("div", { class: "bl" }, h("div", { class: "gauge full" + (w === a.five ? " g5" : ""), "aria-hidden": "true" }, h("i", { style: { width: "100%" } })), h("span", { class: "pct full" }, t("spent"))), h("span", { class: "when" }, spentWhy(a, now))) : h("span", { class: "na" }, t("na"));
  const open = h("div", { class: "op" }, at ? waitCd(at, now) : h("span", { class: "quiet" }, "–"), h("span", { class: "when" }, at ? t("opens_at", fmtAt(at)) : t("opens_unknown")));
  return [bar, open];
}
/* a long wait counts down in days and minutes, the last day to the second */
const waitCd = (at, now) => cdNode(at, now, at - now >= DAY_MS);
const isMineOn = a => !!a.use && a.use.some(x => x.me);
function rowEl(a, g, now, key) {
  const open = state.expanded.has(a.account_id), old = !!problemOf(a) || isPaused(a) || a.login_state === "syncing", fresh = problemOf(a) === "new";
  const td = (cls, ...k) => h("td", { class: cls || null }, ...k);
  if (metered(a)) {
    const cells = key === "api" ? [td("c-w", spendCell(a, now, old)), td("c-o", a.budget ? h("span", { class: "when" }, resetLine(a.budget, now)) : h("span", { class: "quiet" }, "–"))] : [h("td", { class: "c-w", colspan: 2 }, spendCell(a, now, old, true))];
    return h("tr", { class: "row" + (mustFix(a) ? " is-fault" : "") + (open ? " open" : ""), "data-id": a.account_id, on: { click: e => { if (!String(getSelection()) && !e.target.closest("button:not(.nm-b),a")) toggle(a.account_id, e.detail > 0); } } },
      td("c-a", acctEl(a, open)), cells, h("td", { class: "c-u", colspan: 2 }, g === "api" ? spendMore(a, now) : useOrWatch(a, g)));
  }
  const cells = g === "wait" ? (() => { const [b, o] = waitCells(a, now); return [td("c-w", b), td("c-o", o)]; })() : [td("c-5", barCell(a.five, now, true, old, fresh)), td("c-w", barCell(a.week, now, false, old, fresh))];
  return h("tr", { class: "row" + (isMineOn(a) ? " me" : "") + (mustFix(a) ? " is-fault" : "") + (open ? " open" : ""), "data-id": a.account_id, on: { click: e => { if (!String(getSelection()) && !e.target.closest("button:not(.nm-b),a")) toggle(a.account_id, e.detail > 0); } } },
    td("c-a", acctEl(a, open)), cells, td("c-x", extraEl(a, now)), td("c-u", useOrWatch(a, g)));
}
function cardEl(a, g, now) {
  const open = state.expanded.has(a.account_id), old = !!problemOf(a) || isPaused(a) || a.login_state === "syncing", fresh = problemOf(a) === "new";
  const at = { class: "card" + (g === "wait" ? " wait" : "") + (isMineOn(a) ? " me" : "") + (mustFix(a) ? " is-fault" : "") + (open ? " open" : ""), "data-id": a.account_id, on: { click: e => { if (!String(getSelection()) && !e.target.closest("button:not(.nm-b),a")) toggle(a.account_id, e.detail > 0); } } };
  if (g === "wait") { const o = openAt(a, now); return h("article", at, h("div", { class: "ct" }, acctEl(a, open, true), a.watched && canWatch(a) ? h("span", { class: "tag own wt", title: t("wt_on_t") }, icon("bell"), t("wt_set")) : h("span", { class: "tag" }, t(boardSpentKinds(a, now).five && !boardSpentKinds(a, now).week ? "sp_five_s" : "sp_week_s"))), h("div", { class: "cw" }, o ? waitCd(o, now) : h("span", { class: "quiet" }, "–"), h("span", { class: "when" }, o ? t("opens_at", fmtAt(o)) : t("opens_unknown"))), useEl(a) ? h("div", { class: "cf" }, useEl(a)) : null); }
  if (metered(a)) return h("article", at, h("div", { class: "ct" }, acctEl(a, open, true)), h("div", { class: "cb" }, spendCell(a, now, old, true)), h("div", { class: "cf" }, g === "api" ? spendMore(a, now) : useOrWatch(a, g)));
  const x = extraEl(a, now), u = g === "open" ? useCellEl(a) : useOrWatch(a, g);
  return h("article", at, h("div", { class: "ct" }, acctEl(a, open, true), x), h("div", { class: "cb" }, barCell(a.five, now, true, old, fresh, true), barCell(a.week, now, false, old, fresh, true)), u ? h("div", { class: "cf" }, u) : null);
}
/* columns per group (design: available 20/19/19/10/32 %, waiting the same widths) */
const COLS = { open: ["c_acct", "c_5h", "c_wk", "c_extra", "c_use"], wait: ["c_acct", "c_wk", "c_open_in", "c_extra", "c_watch"], api: ["c_acct", "c_sp", "c_rs", "c_per", null], fault: ["c_acct", "c_5h", "c_wk", "c_extra", "c_status"], paused: ["c_acct", "c_5h", "c_wk", "c_extra", "c_status"], all: ["c_acct", "c_5h", "c_wk", "c_extra", "c_use"] };
const SORT_OF = { c_acct: "acct", c_5h: "u5", c_wk: "uw", c_use: "st", c_status: "st" };
const PAGE_N = { open: Infinity, wait: 6, api: Infinity, fault: Infinity, paused: Infinity, all: Infinity };
function secHead(key, n, legend) {
  return h("div", { class: "sh" }, h("h2", null, key ? t("g_" + key) : t("all")), h("span", { class: "n" + (key === "open" ? " acc" : key === "fault" && n ? " bad" : "") }, n), key ? h("span", { class: "how" }, t("g_" + key + "_h")) : null,
    legend ? h("span", { class: "legend" }, h("span", null, h("i"), t("lg_me")), h("span", null, h("i", { class: "o" }), t("lg_other"))) : null);
}
function moreBtns(key, n) {
  const shown = state.more[key] || PAGE_N[key]; if (n <= PAGE_N[key]) return null;
  if (shown >= n) return h("div", { class: "more-b" }, h("button", { type: "button", class: "btn", "data-f": "less:" + key, on: { click: () => { state.more[key] = 0; renderRows("more:" + key); } } }, t("n_less")));
  const rest = n - shown;
  return h("div", { class: "more-b" }, h("button", { type: "button", class: "btn", "data-f": "more:" + key, on: { click: () => { state.more[key] = shown + Math.min(rest, PAGE_N[key]); renderRows("more:" + key); } } }, t("n_more", Math.min(rest, PAGE_N[key]))),
    h("button", { type: "button", class: "btn strong", "data-f": "all:" + key, on: { click: () => { state.more[key] = n; renderRows("less:" + key); } } }, t("n_all_show")));
}
function tableEl(key, list, now) {
  const cols = COLS[key || "all"], sorted = !key, thEl = (k, i) => { const sk = sorted && SORT_OF[k]; return !k ? null : h("th", { scope: "col", class: "h-" + i, colspan: cols[i + 1] === null ? 2 : null }, sk ? sortBtn(sk, t(k)) : t(k)); };
  const body = h("tbody");
  for (const a of list) { body.append(rowEl(a, key || groupOf(a, now), now, key)); if (state.expanded.has(a.account_id)) body.append(h("tr", { class: "det-r" }, h("td", { colspan: 5 }, detailEl(a, now)))); }
  return h("div", { class: "tw" }, h("table", { class: "t acc g-" + (key || "all") }, h("thead", null, h("tr", null, cols.map(thEl))), body));
}
function sectionEl(key, list, now, card) {
  const n = list.length, cut = list.slice(0, state.more[key || "all"] || PAGE_N[key || "all"]);
  let body;
  if (narrow()) body = narBody(key, cut, now, card);
  else if (card) { body = h("div", { class: "grid" + (key === "wait" ? " gw" : "") }); for (const a of cut) { body.append(cardEl(a, key || groupOf(a, now), now)); if (state.expanded.has(a.account_id)) body.append(detailEl(a, now)); } }
  else body = tableEl(key, cut, now);
  return h("section", { class: "grp g-" + (key || "all") + (key === "fault" && !list.some(mustFix) ? " calm" : ""), id: key ? "g-" + key : null }, secHead(key, n, (key === "open" || key === null) && narrow() !== "m"), body, moreBtns(key || "all", n));
}
function renderRows(focusF) {
  const box = $("#rows"); if (!state.data) return;
  const now = Date.now(), ae = document.activeElement, keep = focusF || (ae && box.contains(ae) && ae.getAttribute("data-f")), card = state.view === "cards";
  const groups = grouped(now), n = groups.reduce((s, g) => s + g.list.length, 0), total = state.data.accounts.length;
  $("#count").textContent = n === total ? t("n_all", n) : t("n_of", n, total);
  $("#bar").hidden = $("#week").hidden = !total; $("#list").hidden = false; $("#side").hidden = !total;
  $("#list").classList.toggle("cards", card && n > 0); $("#secAccounts").classList.toggle("is-cards", card);
  const frag = document.createDocumentFragment();
  if (!n) frag.append(h("div", { class: "none panel" }, h("h3", null, t(total ? "empty_f_h" : "empty_h")), h("p", null, t(total ? "empty_f" : "empty")), total ? h("button", { type: "button", class: "btn", style: { marginTop: "16px" }, on: { click: clearFilter } }, t("empty_btn")) : canKeep() ? h("button", { type: "button", class: "btn primary", "data-f": "ac-first", on: { click: () => openAccounts("add", isAdmin() ? "shared" : "own") } }, t(isAdmin() ? "sh_add" : "ac_add")) : null));
  for (const g of groups) if (g.list.length) frag.append(sectionEl(g.key, g.list, now, card));
  clear(box).append(frag);
  renderSide(now); renderFsBtn(); if (SHEET.el) sheetRefill();
  if (keep) { const el = box.querySelector('[data-f="' + CSS.escape(keep) + '"]'); if (el) el.focus({ preventScroll: true }); }
}
function clearFilter() { state.q = ""; $("#q").value = ""; state.prov = state.scope = "all"; renderToolbar(); renderRows(); }
/* keyboard: focus stays on the row; mouse: no focus ring is left behind */
function toggle(id, mouse) { if (narrow() === "m") { acctSheet(id); return; } if (!state.expanded.delete(id)) state.expanded.add(id); if (mouse && document.activeElement) document.activeElement.blur(); renderRows(mouse ? null : "r:" + id); }
function revealAccount(id) {
  state.q = ""; $("#q").value = ""; state.prov = state.scope = "all"; state.expanded.add(id);
  const a = acctById(id); if (a) { const g = groupOf(a, Date.now()), L = (grouped(Date.now()).find(x => x.key === g) || { list: [] }).list, i = L.indexOf(a); if (i >= (state.more[g] || PAGE_N[g] || Infinity)) state.more[g] = i + 1; }
  renderToolbar(); renderRows("r:" + id);
  const el = $('#rows [data-id="' + CSS.escape(id) + '"]'); if (el) el.scrollIntoView({ block: "center" });
}
const dirTxt = d => t(d === 1 ? "dir_asc" : "dir_desc");
const skLabel = k => t("sk_" + k);
function sortBtn(k, text, cls) {
  const i = state.hs.findIndex(x => x.k === k), on = i >= 0, d = on ? state.hs[i].d : 0, many = state.hs.length > 1;
  return h("button", { type: "button", class: "hs " + (cls || "") + (on ? " on" : ""), "data-f": "h:" + k, title: t("sk_tip", skLabel(k)), "aria-label": skLabel(k) + (on ? ", " + dirTxt(d) + (many ? ", " + t("sb_prio", i + 1) : "") : ""),
    on: { click: e => applySort(sortToggle(state.hs, k, e.shiftKey || e.metaKey || e.ctrlKey)) } }, on && many ? h("span", { class: "prio" }, i + 1) : null, h("span", null, text), on ? h("span", { "aria-hidden": "true" }, d === 1 ? "↑" : "↓") : null);
}
function renderHead() { /* the column heads live in each table now */ }
const focusF = (f, alt) => { const el = $('[data-f="' + f + '"]') || (alt && $('[data-f="' + alt + '"]')); if (el) el.focus({ preventScroll: true }); };
function applySort(hs, alt) {
  const f = document.activeElement && document.activeElement.getAttribute("data-f");
  state.hs = hs; state.addOpen = false; saveHs(); renderToolbar(); renderRows(); if (f || alt) focusF(f || alt, "add");
}
/* sort: one button that names the order; its menu adds, flips and removes keys (no modifier keys needed) */
function renderStrip() {
  const bar = clear($("#sortStrip")), hs = state.hs;
  bar.setAttribute("aria-label", t("sort"));
  const cur = hs.length ? hs.map((x, i) => (hs.length > 1 ? i + 1 + ". " : "") + skLabel(x.k) + (x.d === 1 ? " ↑" : " ↓")).join(", ") : t("s_default");
  bar.append(h("button", { type: "button", class: "btn sortb", "data-f": "add", "aria-expanded": String(state.addOpen), on: { click: e => { e.stopPropagation(); state.addOpen = !state.addOpen; renderStrip(); focusF("add"); } } }, t("sort_btn", cur)));
  if (!state.addOpen) return;
  const rest = SORT_KEYS.filter(k => !hs.some(x => x.k === k) && (k !== "prov" || (state.data && manyProviders())));
  bar.append(h("div", { class: "menu", on: { click: e => e.stopPropagation() } },
    hs.map((x, i) => { const lab = skLabel(x.k); return h("div", { class: "mrow" },
      h("button", { type: "button", "data-f": "c:" + x.k, title: t("sb_flip"), "aria-label": lab + ", " + dirTxt(x.d) + ", " + t("sb_prio", i + 1) + ". " + t("sb_flip"), on: { click: () => applySort(hs.map(y => (y === x ? { k: x.k, d: -x.d } : y)), "add") } }, hs.length > 1 ? h("span", { class: "prio" }, i + 1 + ". ") : null, lab, " ", x.d === 1 ? "↑" : "↓"),
      h("button", { type: "button", class: "x", "data-f": "x:" + x.k, "aria-label": t("sb_rm", lab), title: t("sb_rm", lab), on: { click: () => applySort(hs.filter(y => y !== x), "add") } }, "×")); }),
    rest.length ? [h("p", { class: "mh" }, t("sort_menu")), rest.map(k => h("button", { type: "button", "data-f": "m:" + k, on: { click: () => applySort(hs.concat({ k, d: 1 }), "add") } }, skLabel(k)))] : null,
    hs.length ? h("button", { type: "button", class: "clr", "data-f": "clr", on: { click: () => applySort([], "add") } }, t("sb_clear")) : null));
}
document.addEventListener("click", () => { if (state.addOpen) { state.addOpen = false; renderStrip(); } });

/* ---- side column: use by hour this week, and the accounts that open soonest ---- */
function renderSide(now) {
  const box = $("#side"); if (!box || !state.data) return;
  const soon = state.data.accounts.filter(a => groupOf(a, now) === "wait").map(a => ({ a, at: openAt(a, now) })).filter(x => x.at).sort((x, y) => x.at - y.at).slice(0, 3);
  const sig = lang + "|" + soon.map(x => x.a.account_id + x.at).join(",") + "|" + (state.stats.data ? state.stats.offset + ":" + state.stats.data.days[0] : state.stats.err ? "e" : "-");
  if (box.getAttribute("data-s") === sig) return; box.setAttribute("data-s", sig);
  clear(box).append(heatCard(), h("section", { class: "panel sc2 soonc" }, h("h2", null, t("side_soon")), soon.length ? h("ol", { class: "soon" }, soon.map((x, i) => h("li", null, h("button", { type: "button", class: "nm", on: { click: () => revealAccount(x.a.account_id) } }, provIcon(x.a.provider), acctName(x.a)), h("span", { class: "num" + (i ? "" : " acc") }, cdNode(x.at, now))))) : h("p", { class: "quiet" }, t("side_soon_0"))));
}
function heatCard() {
  const S = state.stats, d = S.data, sec = h("section", { class: "panel sc2 heatc" });
  const off = d ? d.utc_offset_min || 0 : -new Date().getTimezoneOffset(), offS = (off >= 0 ? "+" : "-") + Math.floor(Math.abs(off) / 60) + (Math.abs(off) % 60 ? ":" + pad2(Math.abs(off) % 60) : "");
  const dl = d ? d.days.map(dayLabel) : null;
  sec.append(h("div", { class: "hh" }, h("h2", null, S.offset === 0 || !dl ? t("side_heat") : t("side_heat_w", dl[0].md + " ~ " + dl[6].md)), h("span", { class: "quiet" }, t("h_utc", offS))));
  if (!d) { sec.append(h("p", { class: "quiet" }, S.err ? t("stats_fail") : t("loading"))); return sec; }
  const H = d.fleet.hourly_five_hour_consumed, mx = Math.max(0, ...H.flat()), lvl = v => (!v || !mx ? 0 : Math.min(5, 1 + Math.floor((v / mx) * 4.999)));
  let best = null; H.forEach((r, i) => r.forEach((v, k) => { if (v && (!best || v > best.v)) best = { v, i, k }; }));
  const grid = h("div", { class: "heat", role: "img", "aria-label": best ? t("heat_aria", t("wd_hr", dl[best.i].wd, best.k), fmtNum(best.v)) : t("heat_aria0") });
  dl.forEach((day, i) => grid.append(h("div", { class: "hr" }, h("span", { class: "d" }, day.wd), Array.from({ length: 24 }, (_, k) => h("div", { class: "c l" + lvl(H[i][k] || 0), title: day.wd + " " + t("hour_h", k) + ": " + fmtNum(H[i][k] || 0) })))));
  grid.append(h("div", { class: "hx" }, h("span"), [0, 6, 12, 18].map(k => h("span", { class: "num" }, t("hour_h", k)))));
  const byHour = Array.from({ length: 24 }, (_, k) => sum(dl.map((_, i) => (i < 5 ? H[i][k] || 0 : 0)))), work = byHour.map((v, k) => ({ v, k })).filter(x => x.k >= 9 && x.k <= 20).sort((x, y) => x.v - y.v || x.k - y.k)[0];
  sec.append(grid, h("div", { class: "hk" }, h("span", null, t("side_less")), [0, 1, 2, 3, 4, 5].map(k => h("span", { class: "c l" + k })), h("span", null, t("side_more"))),
    h("div", { class: "hf" }, h("div", null, h("span", { class: "k" }, t("side_busy")), h("span", { class: "v" }, best ? t("wd_hr", dl[best.i].wd, best.k) : "–")), h("div", null, h("span", { class: "k" }, t("side_calm")), h("span", { class: "v" }, best && work ? t("wd_hr", t("weekdays"), work.k) : "–"))));
  return sec;
}

/* ---- expanded account ---- */
const nextMidnight = ms => { const d = new Date(ms); d.setHours(24, 0, 0, 0); return d.getTime(); };
const paceOf = (w, now) => (w && w.reset > now ? clamp((1 - (w.reset - now) / WEEK_MS) * 100, 0, 100) : null);
function detailEl(a, now) {
  const dl = h("dl"), add = (k, v) => { if (v != null && v !== "") dl.append(h("dt", null, k), h("dd", null, v)); };
  const when = ms => [cdNode(ms, now), ", ", fmtWhen(ms)], w = a.week, pc = paceOf(w, now), p = problemOf(a);
  if (ownText(a)) add(t("d_kind"), [a.mine ? t("own_mine") : a.owner ? t("k_user", a.owner.name) : a.group ? t("k_group", a.group.name) : t("k_shared"), isAdmin() ? [" ", h("button", { type: "button", class: "link", "data-f": "kind:" + a.account_id, on: { click: () => kindDialog([a]) } }, t("kd_btn"))] : null]);
  if (a.sharing) add(t("sr_btn"), [shareText(a.sharing), a.mine && !previewing() ? [" ", h("button", { type: "button", class: "link", "data-f": "srl:" + a.account_id, on: { click: () => { AC.share = a.account_id; AC.pickShare = null; openAccounts("share", "own"); } } }, t("sr_edit"))] : null]);
  if (a.via.length) add(t("d_why"), a.via.map(g => (isGiven(a) ? t(g ? "why_given" : "why_given_all", a.owner.name, g) : g ? t("why_group", g) : t("why_direct"))).join(", "));
  if (isAdmin() && a.shared) add(t("d_who"), whoSees(a));
  add(t("d_mail"), a.email); add(t("d_plan"), a.plan ? planText(a) : null);
  if (futureReset(w, now)) add(t("d_resetw"), when(w.reset));
  if (futureReset(a.five, now)) add(t("d_reset5"), when(a.five.reset));
  const sp = spendOf(a, now); if (sp) { add(t(sp.label), money(sp.main, sp.cur) + (sp.of != null ? " / " + money(sp.of, sp.cur) : "")); for (const [k, v] of sp.rest) add(t(k), money(v, sp.cur)); }
  if (futureReset(a.budget, now)) add(t("d_resetb"), when(a.budget.reset));
  if (a.provider === "litellm") add(t("d_src"), t("d_src_l"));
  if (pc != null && w.used < 100) { const d = w.used - pc; add(t("d_pace"), t(d >= 0 ? "pace_ahead" : "pace_behind", fmtNum(Math.abs(d)))); }
  const cr = creditsOf(a, now); if (cr) add(t("cr_name"), creditDetail(cr, now));
  for (const x of a.extras) add(modelName(x) + " " + t("wk"), pct(effUsed(x, now)) + " " + t("used"));
  add(t("d_collected"), a.collMs ? fmtAgo(now - a.collMs) + ", " + fmtWhen(a.collMs) : null);
  add(t("d_id"), a.account_id); add(t("d_agent"), a.agent_version);
  const chart = x => {
    const name = x.kind === "five_hour" ? t("w5") : x.kind === "weekly" ? t("wk") : x.kind === "budget" ? t("sp_pct") : modelName(x), slot = h("div", { class: "quiet" }, t("loading")), box = h("div", null, h("h4", null, name, h("span", null, t("d_hist"))), slot);
    loadHistory(a.account_id, x.kind).then(pts => slot.replaceWith(h("div", null, lineChart(pts, name), h("div", { class: "proj" }, isIdle(x) ? t("proj_idle") : projection(pts, x, Date.now()))))).catch(() => { if (slot.isConnected) slot.textContent = t("d_fail"); });
    return box;
  };
  return h("div", { class: "det", "data-for": a.account_id },
    p && p !== "new" ? h("div", { class: "why" + (mustFix(a) ? "" : " calm") }, icon("alert"), h("span", null, t("sh_" + p) + ". " + t(doText(a, p))), h("span", { class: "quiet", style: { fontWeight: 400 } }, t("last_ok", fmtAgo(now - (a.okMs || now)))), a.error && mustFix(a) ? h("code", null, a.error) : null) : null,
    h("div", { class: "facts" }, usePanel(a), groupOf(a, now) === "wait" && watchBtn(a) ? h("div", { class: "wtc" }, watchBtn(a)) : null, dl, cr && !p && relevant(a).some(x => effUsed(x, now) >= 100) ? h("p", { class: "crh" }, t("cr_hint")) : null, loginBlock(a)), (a.five || w ? [a.five, w].filter(Boolean) : a.w.slice(0, 2)).map(chart));
}
async function loadHistory(id, kind) {
  const key = id + "|" + kind, c = state.hist.get(key);
  if (c && Date.now() - c.at < 60000) return c.pts;
  if (c && c.pending) return c.pending;
  const bucket = kind === "five_hour" ? 600 : 3600;
  const pending = apiGet("/api/v1/history?account_id=" + encodeURIComponent(id) + "&kind=" + encodeURIComponent(kind) + "&bucket_secs=" + bucket).then(j => {
    const pts = (j.points || []).map(p => ({ t: ts(p.t), u: Number(p.used_percent) })).filter(p => p.t != null && Number.isFinite(p.u)).sort((x, y) => x.t - y.t);
    state.hist.set(key, { at: Date.now(), pts, bucket }); return pts;
  });
  state.hist.set(key, { at: 0, pending, pts: c ? c.pts : [] });
  try { return await pending; } catch (e) { state.hist.delete(key); throw e; }
}
function projection(pts, w, now) {
  const isFive = w.kind === "five_hour", span = isFive ? 3600e3 : 864e5;
  if (w.reset == null || w.reset <= now) return null;
  const winStart = w.reset - (isFive ? 5 * 3600e3 : 7 * 864e5);
  const sel = pts.filter(p => p.t >= now - span && p.t >= winStart && p.t <= now);
  if (sel.length < 3) return null;
  if (w.used >= 100) return t("proj_full");
  const n = sel.length, mt = sel.reduce((s, p) => s + p.t, 0) / n, mu = sel.reduce((s, p) => s + p.u, 0) / n;
  let num = 0, den = 0; for (const p of sel) { num += (p.t - mt) * (p.u - mu); den += (p.t - mt) * (p.t - mt); }
  const slope = den ? num / den : 0; /* percent per ms */
  if (slope <= 0) return t("proj_none");
  const hit = now + (100 - w.used) / slope;
  return hit < w.reset ? t("proj_hit", fmtClock(hit)) : t("proj_none");
}
function lineChart(pts, name) {
  return fit(W => {
    const H = 176, ml = 34, mr = 4, mt = 8, mb = 22, now = Date.now(), t0 = now - WEEK_MS, top = Math.ceil(Math.max(100, ...pts.map(p => p.u)) / 25) * 25;
    const X = v => ml + ((v - t0) / WEEK_MS) * (W - ml - mr), Y = u => mt + (1 - u / top) * (H - mt - mb);
    const svg = sv("svg", { class: "ch", width: W, height: H, role: "img", "aria-label": name + " " + t("d_hist") + ", " + t("d_peak", fmtNum(Math.max(0, ...pts.map(p => p.u)))) });
    for (const g of [0, 50, 100]) svg.append(sv("line", { class: "gl" + (g === 100 ? " lim" : ""), x1: ml, x2: W - mr, y1: Y(g), y2: Y(g) }), sv("text", { x: ml - 6, y: Y(g) + 4, "text-anchor": "end" }, g));
    for (let m = nextMidnight(t0); m < now; m += DAY_MS) { svg.append(sv("line", { class: "gl", x1: X(m), x2: X(m), y1: H - mb, y2: H - mb + 4 })); const c = X(m + DAY_MS / 2); if (c < W - mr - 8) svg.append(sv("text", { x: c, y: H - 5, "text-anchor": "middle" }, new Date(m).toLocaleDateString(locale(), { weekday: "short" }))); }
    const segs = [[]]; pts.forEach((p, i) => { if (i && p.t - pts[i - 1].t > 3 * HOUR) segs.push([]); segs[segs.length - 1].push(p); });
    for (const s of segs) if (s.length > 1) { const d = s.map((p, i) => (i ? "L" : "M") + X(p.t).toFixed(1) + " " + Y(p.u).toFixed(1)).join(""); svg.append(sv("path", { class: "ar", d: d + "L" + X(s[s.length - 1].t).toFixed(1) + " " + Y(0) + "L" + X(s[0].t).toFixed(1) + " " + Y(0) + "Z" }), sv("path", { class: "ln", d })); }
    const cross = sv("line", { class: "gl lim", y1: mt, y2: H - mb, visibility: "hidden" }), dot = sv("circle", { r: 4, fill: "var(--ink)", visibility: "hidden" }), lab = sv("text", { class: "strong", y: mt + 12 }, "");
    svg.append(cross, dot, lab);
    svg.addEventListener("pointermove", e => {
      if (!pts.length) return; const tt = t0 + ((e.clientX - svg.getBoundingClientRect().left - ml) / (W - ml - mr)) * WEEK_MS;
      const b = pts.reduce((x, p) => (Math.abs(p.t - tt) < Math.abs(x.t - tt) ? p : x)), x = X(b.t), left = x > W / 2;
      setAttrs(cross, { x1: x, x2: x, visibility: "visible" }); setAttrs(dot, { cx: x, cy: Y(b.u), visibility: "visible" }); setAttrs(lab, { x: x + (left ? -8 : 8), "text-anchor": left ? "end" : "start" });
      lab.textContent = new Date(b.t).toLocaleDateString(locale(), { weekday: "short" }) + " " + pad2(new Date(b.t).getHours()) + ":" + pad2(new Date(b.t).getMinutes()) + "  " + pct(b.u);
    });
    svg.addEventListener("pointerleave", () => { for (const e of [cross, dot]) e.setAttribute("visibility", "hidden"); lab.textContent = ""; });
    return svg;
  });
}

