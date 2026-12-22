/* ---------- 7b. small screens (approved mockup "작은 화면 시안") ----------
   "t" = 600-1199 px: a four-column table, waiting and faults as one-line rows, filters in a sheet.
   "m" = below 600 px: one block per account, the detail as a full-screen sheet. 1200 px and up: unchanged. */
const NARQ = { m: matchMedia("(max-width:599.98px)"), t: matchMedia("(max-width:1199.98px)") };
const narrow = () => (NARQ.m.matches ? "m" : NARQ.t.matches ? "t" : "");
function narrowChanged() {
  document.documentElement.setAttribute("data-nar", narrow());
  if (SHEET.el && SHEET.kind === "acct" && narrow() !== "m") sheetClose(true);
  if (SHEET.el && SHEET.kind === "fs" && !narrow()) sheetClose(true);
  if (UI.screen === "dash" && state.data && !BD.on) { renderLead(); renderToolbar(); renderRows(); renderStats(); }
}
for (const q of [NARQ.m, NARQ.t]) q.addEventListener("change", narrowChanged);
document.documentElement.setAttribute("data-nar", narrow());

/* a row, block or line opens its detail like the table rows do */
const rowClick = a => e => { if (!String(getSelection()) && !e.target.closest("button:not(.nm-b),a")) toggle(a.account_id, e.detail > 0); };
const nameBtn = (a, open) => h("button", { type: "button", class: "nm-b" + (a.mine && !previewing() ? " own-n" : ""), "data-f": "r:" + a.account_id, "aria-expanded": narrow() === "m" ? null : String(open), "aria-haspopup": narrow() === "m" ? "dialog" : null, "aria-label": fullName(a), title: acctName(a) }, acctName(a));
/* "4일 남음" (whole days), the last day as "05:12 남음" */
const leftShort = ms => (ms >= DAY_MS ? t("mb_days", Math.floor(ms / DAY_MS)) : t("us_left", fmtCdShort(ms)));
const sevCls = (u, old) => (old ? "old" : u >= 100 ? "full" : u >= 90 ? "near" : "");

/* phone: one block per usable account (also the cards view below 1200 px) */
function mbEl(a, g, now) {
  const open = state.expanded.has(a.account_id), old = !!problemOf(a) || isPaused(a) || a.login_state === "syncing";
  const w = a.week || a.five, u = w ? effUsed(w, now) : 0, cls = sevCls(u, old), fr = w ? futureReset(w, now) : null;
  const f5 = a.five && a.five !== w ? a.five : null, u5 = f5 ? effUsed(f5, now) : 0;
  const five = h("span", { class: "mb-5" }, h("span", null, t("w5")), f5 ? [h("span", { class: "gauge g5 " + sevCls(u5, old), "aria-hidden": "true" }, h("i", { style: { width: clamp(u5, 0, 100) + "%" } })), h("span", { class: "num" }, isIdle(f5) ? t("bd_idle") : pct(u5))] : h("span", null, t(a.five ? "bd_idle" : "na")));
  const use = g === "open" || g === "all" ? useCellEl(a) : useOrWatch(a, g);
  if (use) { const go = use.querySelector('[data-f="qo:' + CSS.escape(a.account_id) + '"]'); if (go && !(a.use && a.use.length)) go.classList.add("primary"); }
  return h("article", { class: "mb" + (isMineOn(a) ? " me" : "") + (open ? " open" : ""), "data-id": a.account_id, on: { click: rowClick(a) } },
    h("div", { class: "mb-h" },
      h("div", { class: "mb-a" }, h("div", { class: "mb-n" }, nameBtn(a, open), acctTag(a)), h("div", { class: "pv-l" }, h("span", { class: "pvn" }, provIcon(a.provider), provName(a.provider)), planText(a) ? h("span", { class: "plan" }, planText(a)) : null)),
      h("div", { class: "mb-p" }, h("span", { class: "pct " + cls }, w ? (u >= 100 && !old ? t("spent") : pct(u)) : t("na")), h("span", { class: "k" }, t(w === a.five ? "w5" : "wk")))),
    h("div", { class: "gauge " + cls, "aria-hidden": "true" }, h("i", { style: { width: clamp(u, 0, 100) + "%" } })),
    h("div", { class: "mb-r" }, h("span", { class: "when" }, fr ? t("mb_reset", fmtAt(w.reset)) + " · " + leftShort(w.reset - now) : t(w && isIdle(w) ? "idle" : w ? "reset_done" : "na")), five),
    outPair(w, f5, now, old),
    use ? h("div", { class: "mb-u" }, use) : null);
}

/* an API key: the amount, the bar of its budget and the reset; the same block on a phone and a tablet */
function mbApi(a, now) {
  const open = state.expanded.has(a.account_id), s = spendOf(a, now);
  return h("article", { class: "mb" + (open ? " open" : ""), "data-id": a.account_id, on: { click: rowClick(a) } },
    h("div", { class: "mb-h" }, h("div", { class: "mb-a" }, h("div", { class: "mb-n" }, nameBtn(a, open), acctTag(a)), h("div", { class: "pv-l" }, h("span", { class: "pvn" }, provIcon(a.provider), provName(a.provider)), planText(a) ? h("span", { class: "plan" }, planText(a)) : null))),
    spendCell(a, now, isPaused(a), true), s && s.rest.length ? spendMore(a, now) : null);
}
/* waiting: icon, name, why and plan, the countdown and when it opens, the bell for "열리면 알림" */
function watchIco(a) {
  const b = watchBtn(a, "ico"); if (!b) return null;
  b.replaceChildren(icon("bell"), h("span", { class: "sr" }, t(a.watched ? "wt_on" : "wt_go"))); return b;
}
function waitLine(a, now) {
  const o = openAt(a, now), s = boardSpentKinds(a, now), open = state.expanded.has(a.account_id);
  const why = s.five && !s.week ? "sp_five_s" : !s.five && !s.week && a.status === "rate_limited" ? "sh_rate" : "sp_week_s";
  const sub = [t(why), planText(a), a.group && a.group.name ? sharedText(a) : null].filter(Boolean).join(" · ");
  return h("div", { class: "wl" + (isMineOn(a) ? " me" : "") + (open ? " open" : ""), "data-id": a.account_id, on: { click: rowClick(a) } },
    provIcon(a.provider), h("div", { class: "wl-a" }, nameBtn(a, open), h("span", { class: "wl-s" }, sub)),
    a.use && a.use.length ? h("div", { class: "wl-u" }, useEl(a)) : null,
    h("div", { class: "wl-t" }, o ? waitCd(o, now) : h("span", { class: "quiet" }, "–"), h("span", { class: "when" }, o ? t("opens_at", fmtAt(o)) : t("opens_unknown"))),
    watchIco(a));
}
/* needs a look: what is wrong, and the login button for those who can fix it */
function faultLine(a, now) {
  const p = problemOf(a), open = state.expanded.has(a.account_id), run = (LOGIN_PROVIDERS.includes(a.provider) && lgActiveFor(a.account_id)) || a.login_state;
  const word = run ? t("sh_sync") : p ? t("sh_" + p) : isPaused(a) ? t("sh_paused") : a.status === "rate_limited" ? t("sh_rate") : t("sh_none");
  const act = run && canAct(a) ? loginBtn(a) : p === "auth" || p === "new" ? loginBtn(a) : null;
  return h("div", { class: "wl fl" + (mustFix(a) && p !== "new" ? " bad" : "") + (open ? " open" : ""), "data-id": a.account_id, on: { click: rowClick(a) } },
    provIcon(a.provider), h("div", { class: "wl-a" }, nameBtn(a, open), h("span", { class: "wl-s" }, [word, planText(a)].filter(Boolean).join(" · "))),
    act ? h("div", { class: "wl-x" }, act) : null);
}

/* 600-1199 px: account · weekly (the 5-hour bar small under it) · reset · in use */
const COLS_T = ["c_acct", "c_wk", "c_rs", "c_use"];
function rowT(a, g, now) {
  const open = state.expanded.has(a.account_id), old = !!problemOf(a) || isPaused(a) || a.login_state === "syncing", fresh = problemOf(a) === "new";
  const w = a.week || a.five, fr = w ? futureReset(w, now) : null;
  const td = (cls, ...k) => h("td", { class: cls }, ...k);
  return h("tr", { class: "row" + (isMineOn(a) ? " me" : "") + (mustFix(a) ? " is-fault" : "") + (open ? " open" : ""), "data-id": a.account_id, on: { click: rowClick(a) } },
    td("c-a", acctEl(a, open)), metered(a) ? [h("td", { class: "c-w", colspan: 2 }, spendCell(a, now, old, true)), td("c-u", g === "api" ? spendMore(a, now) : useOrWatch(a, g))] : [td("c-w", barCell(a.week, now, false, old, fresh), a.five && a.week ? h("div", { class: "f5r" }, h("span", null, t("w5")), barCell(a.five, now, true, old, fresh)) : !a.week && a.five ? barCell(a.five, now, true, old, fresh) : null),
    td("c-r", fr ? [cdNode(w.reset, now, true), h("span", { class: "when" }, fmtAt(w.reset))] : h("span", { class: "quiet" }, t(w && isIdle(w) ? "idle" : w ? "reset_done" : "na"))),
    td("c-u", g === "open" ? useCellEl(a) : useOrWatch(a, g))]);
}
function tableT(key, list, now) {
  const sorted = !key, body = h("tbody");
  for (const a of list) { body.append(rowT(a, key || groupOf(a, now), now)); if (state.expanded.has(a.account_id)) body.append(h("tr", { class: "det-r" }, h("td", { colspan: 4 }, detailEl(a, now)))); }
  const thEl = (k, i) => { const sk = sorted && SORT_OF[k]; return h("th", { scope: "col", class: "h-" + i }, sk ? sortBtn(sk, t(k)) : t(k)); };
  return h("div", { class: "tw" }, h("table", { class: "t acc tab g-" + (key || "all") }, h("thead", null, h("tr", null, COLS_T.map(thEl))), body));
}
/* the body of one section below 1200 px */
function narBody(key, list, now, card) {
  const nar = narrow(), det = a => (nar === "t" && state.expanded.has(a.account_id) ? detailEl(a, now) : null);
  const one = a => { const g = key || groupOf(a, now); return g === "wait" ? waitLine(a, now) : g === "fault" || g === "paused" ? faultLine(a, now) : g === "api" ? mbApi(a, now) : mbEl(a, g, now); };
  if (key === "wait" || key === "fault" || key === "paused") return h("div", { class: "wls" }, list.map(a => [one(a), det(a)]));
  if (nar === "m" || card || key === "api") return h("div", { class: "mbs" + (nar === "t" ? " two" : "") }, list.map(a => [one(a), det(a)]));
  return tableT(key, list, now);
}

/* ---- sheets: the filters (from the bottom) and, on a phone, an account's detail (full screen) ---- */
const SHEET = { el: null, kind: "", id: "", prevF: null, prev: null, fill: null, kd: null, body: null };
function sheetOpen(kind, id, title, fill) {
  sheetClose(true);
  const prev = document.activeElement, body = h("div", { class: "shb" });
  const head = h("div", { class: "shh" }, h("h2", { id: "shT" }, title), h("button", { type: "button", class: "btn icon plain", "data-f": "shx", "aria-label": t("ac_close"), title: t("ac_close"), on: { click: () => sheetClose() } }, icon("close")));
  const dlg = h("div", { class: "sheet" + (kind === "acct" ? " full" : ""), role: "dialog", "aria-modal": "true", "aria-labelledby": "shT" }, kind === "fs" ? h("span", { class: "grab", "aria-hidden": "true" }) : null, head, body);
  const back = h("div", { class: "back shback" + (kind === "acct" ? " full" : "") }, dlg);
  back.addEventListener("mousedown", e => { if (e.target === back) sheetClose(); });
  const kd = trapKeys(dlg, () => sheetClose());
  document.addEventListener("keydown", kd, true);
  Object.assign(SHEET, { el: back, kind, id, prev, prevF: prev && prev.getAttribute ? prev.getAttribute("data-f") : null, fill, kd, body, head });
  document.body.append(back); document.documentElement.classList.add("sheet-on");
  fill(body);
  const f = body.querySelector("[aria-pressed=true],button,input") || head.querySelector("button"); if (f) f.focus();
}
function sheetRefill() {
  if (!SHEET.el) return;
  const ae = document.activeElement, f = ae && SHEET.el.contains(ae) ? ae.getAttribute("data-f") : null;
  clear(SHEET.body); if (SHEET.fill(SHEET.body) === false) { sheetClose(); return; }
  if (f) { const n = SHEET.el.querySelector('[data-f="' + CSS.escape(f) + '"]'); if (n) n.focus({ preventScroll: true }); }
}
function sheetClose(quiet) {
  const s = Object.assign({}, SHEET); if (!s.el) return;
  SHEET.el = null; SHEET.kind = ""; document.removeEventListener("keydown", s.kd, true); s.el.remove(); document.documentElement.classList.remove("sheet-on");
  if (quiet) return;
  const back = (s.prev && s.prev.isConnected && s.prev) || (s.prevF && $('#page [data-f="' + CSS.escape(s.prevF) + '"]')); if (back) back.focus({ preventScroll: true });
}

/* filters and sort in one sheet; the button shows how many are on */
const FS_SORTS = [["def", []], ["name", [{ k: "acct", d: 1 }]], ["reset", [{ k: "rw", d: 1 }]]];
const fsSortNow = () => { const j = JSON.stringify(state.hs); const x = FS_SORTS.find(s => JSON.stringify(s[1]) === j); return x ? x[0] : state.hs.length ? "custom" : "def"; };
const fsCount = () => (state.scope !== "all" ? 1 : 0) + (state.prov !== "all" ? 1 : 0) + (state.hs.length ? 1 : 0);
function renderFsBtn() {
  const b = $("#fsBtn"); if (!b) return; const n = fsCount();
  b.replaceChildren(...[icon("filter"), h("span", null, t("fs_btn")), n ? h("span", { class: "fsn", "aria-hidden": "true" }, String(n)) : null].filter(Boolean));
  b.setAttribute("aria-label", t("fs_btn") + (n ? ", " + t("fs_n", n) : ""));
}
function fsFill(body) {
  const ALL = state.data ? state.data.accounts : [], sc = ["shared", "mine", "given", "users"].filter(k => ALL.some(a => scopeOf(a) === k));
  const A = ALL.filter(inScope), present = [...new Set(A.map(a => a.provider))].sort((x, y) => PROV_ORDER.indexOf(x) - PROV_ORDER.indexOf(y));
  const chips = (name, items, cur, pick) => h("div", { class: "fsg", role: "group", "aria-labelledby": "fs-" + name }, h("h3", { id: "fs-" + name }, t("fs_" + name)),
    h("div", { class: "chips" }, items.map(([v, text]) => h("button", { type: "button", class: "chip", "aria-pressed": String(v === cur), "data-f": "fs:" + name + ":" + v, on: { click: () => { pick(v); renderToolbar(); renderRows(); sheetRefill(); } } }, text))));
  body.append(
    sc.length >= 2 ? chips("acct", [["all", t("all") + " " + ALL.length]].concat(sc.map(k => [k, t({ shared: "own_shared", mine: "own_mine", given: "sc_given", users: "sc_user" }[k]) + " " + ALL.filter(a => scopeOf(a) === k).length])), state.scope, v => { state.scope = v; state.prov = "all"; }) : null,
    present.length >= 2 ? chips("prov", [["all", t("all") + " " + A.length]].concat(present.map(p => [p, provName(p) + " " + A.filter(a => a.provider === p).length])), state.prov, v => { state.prov = v; }) : null,
    chips("sort", FS_SORTS.map(([k]) => [k, t("fs_s_" + k)]), fsSortNow(), v => { state.hs = FS_SORTS.find(s => s[0] === v)[1].slice(); saveHs(); }));
}
const openFs = () => sheetOpen("fs", "", t("fs_btn"), fsFill);

/* phone: everything about one account, including what the block leaves out (the busiest model, the 5-hour detail) */
function acctSheet(id) {
  const a = acctById(id); if (!a) return;
  sheetOpen("acct", id, acctName(a), body => {
    const a = acctById(id); if (!a) return false;
    const now = Date.now(), old = !!problemOf(a) || isPaused(a) || a.login_state === "syncing", fresh = problemOf(a) === "new";
    setText($("#shT"), acctName(a));
    body.append(h("div", { class: "pv-l" }, acctTag(a), h("span", { class: "pvn" }, provIcon(a.provider), provName(a.provider)), planText(a) ? h("span", { class: "plan" }, planText(a)) : null),
      h("div", { class: "shbars" }, metered(a) ? spendCell(a, now, old, true) : [barCell(a.five, now, true, old, fresh, true), barCell(a.week, now, false, old, fresh, true)]),
      extraEl(a, now),
      /* the in-use panel, "열리면 알림" and the login come with the detail itself */
      detailEl(a, now));
  });
}
$("#fsBtn").addEventListener("click", openFs);
