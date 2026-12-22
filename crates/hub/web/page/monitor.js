/* ---------- 11. monitor mode (?board=1, or a monitor link) ----------
   An unattended wall display (design: Main-Monitor). It never scrolls. Head, four summary cells, then the usable
   accounts (big tiles), the accounts waiting for their reset (small tiles) and, when there are any, the accounts
   that need a look. Every length is a design pixel times --u, which the script derives from the viewport and the
   number of accounts: more accounts give more columns and a smaller --u, a larger screen a larger --u.
   It shares loadAccounts() and the 1 s tick with the normal page. */
const BD = { prov: "all", hidden: [], ctlKey: "", on: false, rank: new Map(), page: 0, pages: 1, pageAt: 0, shift: 0, shiftAt: 0, idleT: 0, wake: null, reloading: false, full: false, tapAt: 0, inAt: 0, det: null, due: false };
const BD_PAGE_MS = 15e3, BD_SHIFT_MS = 120e3, BD_IDLE_MS = 3000, BD_RETRY_MS = 5000, BD_HOLD_MS = 20e3;
/* where a monitor link was opened before somebody signed in on it (this tab only) */
const BD_FROM = "sw-board-from";
/* somebody is using a control on the wall: no page turn, no reload, nothing moves under the finger */
/* focus left on a tile after a click holds the page only while somebody is still at the screen */
const boardBusy = now => !!BD.det || !!BD.ask || (now - BD.inAt < BD_HOLD_MS && !!(document.activeElement && $("#bdGrid") && $("#bdGrid").contains(document.activeElement))) || now - BD.tapAt < BD_HOLD_MS;
const boardProv = v => (PROV[v] && v !== "mock" ? v : "all");
const boardTheme = () => (store("sw-board-theme") === "light" ? "light" : "dark");

/* no email addresses on the wall: fall back to the id, and drop the domain of a label that is one */
const boardName = a => String(a.label || a.account_id).replace(/@\S+/g, "");
const boardMain = a => a.week || a.five || a.w[0] || null;
const boardSpent = (a, now) => [a.five, a.week].filter(w => w && effUsed(w, now) >= 100);
/* open | near (a window at 90% or more) | spent | rate (checks limited) | fix | none (checking, no usage yet) */
function boardState(a, now) {
  if (problemOf(a) === "new" || isPaused(a)) return "none";
  if (problemOf(a)) return "fix";
  if (metered(a) && a.login_state !== "syncing" && spendOf(a, now)) return budgetUsed(a, now) >= 100 ? "apifull" : budgetUsed(a, now) >= 90 ? "apinear" : "api";
  const av = availability(a, now);
  if (a.login_state === "syncing" || av === "unknown") return "none";
  if (boardSpent(a, now).length) return "spent";
  if (av === "exhausted") return a.status === "rate_limited" ? "rate" : "spent";
  return headroom(a, now) <= 10 ? "near" : "open";
}
/* Usable (most room first), waiting (soonest first), API keys (nearest to the end of their budget first), then the accounts to fix and the rest. An account keeps its
   place until its value has moved by a visible amount, so small changes do not shuffle the wall. */
function boardOrder(now) {
  const next = new Map(), G = { open: 0, near: 0, spent: 1, rate: 1, api: 2, apinear: 2, apifull: 2, fix: 3, none: 4 };
  const L = state.data.accounts.map(a => {
    const st = boardState(a, now), g = G[st], raw = g === 0 ? -headroom(a, now) : g === 1 ? openAt(a, now) || Number.MAX_VALUE : g === 2 ? -budgetUsed(a, now) : g === 3 ? FAULT_ORDER[problemOf(a)] : 0;
    const old = BD.rank.get(a.account_id), v = old && old.g === g && Math.abs(old.v - raw) < [3, 2 * MIN, 3, 1, 1][g] ? old.v : raw;
    next.set(a.account_id, { g, v });
    return { a, st, g, v, name: boardName(a) };
  });
  BD.rank = next;
  /* the provider filter of this monitor; a fault among the hidden accounts is still reported */
  const hid = new Map();
  for (const x of L) if (BD.prov !== "all" && x.a.provider !== BD.prov && x.st === "fix") hid.set(x.a.provider, (hid.get(x.a.provider) || 0) + 1);
  BD.hidden = [...hid].sort((x, y) => PROV_ORDER.indexOf(x[0]) - PROV_ORDER.indexOf(y[0]));
  const col = new Intl.Collator("en", { numeric: true });
  return L.filter(x => BD.prov === "all" || x.a.provider === BD.prov).sort((x, y) => x.g - y.g || x.v - y.v || col.compare(x.name, y.name) || (x.a.account_id < y.a.account_id ? -1 : 1));
}

/* ---- times on the wall: local, 24-hour ---- */
const hm = ms => { const d = new Date(ms); return pad2(d.getHours()) + ":" + pad2(d.getMinutes()); };
const hms = ms => hm(ms) + ":" + pad2(new Date(ms).getSeconds());
/* "6일 08:22" (no seconds) or "22:22" */
const bdDH = ms => { const m = Math.max(0, Math.floor(ms / MIN)), d = Math.floor(m / 1440); return (d ? t("cd_days", d) : "") + pad2(Math.floor((m % 1440) / 60)) + ":" + pad2(m % 60); };
/* a big countdown: "04:22:46" within a day, else "1일 05:22" */
const bdCd = ms => (ms >= DAY_MS ? bdDH(ms) : fmtCountdown(ms));
/* "1:42": time left of a 5-hour window */
const bdHM = ms => { const m = Math.max(0, Math.ceil(ms / MIN)); return Math.floor(m / 60) + ":" + pad2(m % 60); };
/* text of an element that follows the clock (data-at, data-k) */
function bdTime(e, now) {
  const at = Number(e.getAttribute("data-at")), k = e.getAttribute("data-k"), left = at - now;
  if (left <= 0) { BD.due = true; return k === "left" ? t("reset_done") : k === "f5" ? t("bd_idle") : "00:00:00"; }
  return k === "left" ? t("us_left", bdDH(left)) : k === "f5" ? e.getAttribute("data-p") + " · " + bdHM(left) : bdCd(left);
}
const bdTimed = (cls, at, k, now, extra) => { const e = h("span", Object.assign({ class: cls, "data-at": at, "data-k": k }, extra)); e.textContent = bdTime(e, now); return e; };

/* ---- tiles ---- */
const bdBar = (cls, v, near) => h("span", { class: cls + (near ? " near" : ""), "aria-hidden": "true" }, h("i", { style: { width: clamp(v, 0, 100) + "%" } }));
/* "Claude · Ultra", then whose account it is when it belongs to a person */
function bdSub(a) {
  const own = a.mine ? t("own_mine") : a.owner && a.owner.name ? t("bd_own", a.owner.name) : "";
  return h("span", { class: "mt-s" }, provIcon(a.provider), h("span", { class: "pn" }, [provName(a.provider), planText(a)].filter(Boolean).join(" · ")), own ? h("span", { class: "mt-o" }, own) : null);
}
const bdUses = a => useEl(a, true, true) || h("span", { class: "mt-e" }, t("bd_empty"));
const bdMine = a => !!(a.use && a.use.some(x => x.me));
/* Direct in-use controls on a tile (design 6.1), as before the detail existed: "사용 시작" when the mark is not mine
   (whether or not others are on), "연장" and "끝내기" when the mark is mine. A personal account has none. Shown on hover or focus
   with a mouse, always on touch; a press holds the page like a tap. */
function bdAct(a, name) {
  if (!canUse(a)) return null;
  const id = a.account_id, me = a.use.find(x => x.me);
  const b = (k, text, what, o) => h("button", Object.assign({ type: "button", class: "btn sm", "data-f": "b" + k + ":" + id, title: text, "aria-label": name + ": " + text,
    on: { click: e => { e.stopPropagation(); BD.tapAt = Date.now(); useDo(what, id); } } }, o), text);
  return h("span", { class: "bd-act" + (me ? " mine" : "") }, me
    ? [b("x", t("us_ext"), "extend", { disabled: me.room < MIN, title: me.room >= MIN ? t("us_extn", fmtDur(me.room / MIN)) : t("us_max", fmtDur(a.useT.max_min || 0)) }), b("f", t("us_end"), "stop")]
    : b("o", t("us_go"), "start"));
}
/* a tile that a signed-in person can act on opens its detail */
const bdCan = (a, wait) => canUse(a) || (wait && canWatch(a));
function bdTile(x, cls, now, kids) {
  const { a, name } = x, can = bdCan(a, cls === "bd-tw"), at = { class: cls + (bdMine(a) ? " me" : ""), role: "listitem", "data-id": a.account_id };
  const e = h("article", at, kids);
  if (can) {
    /* a touch asks first (one tap, one question); a mouse or the keyboard opens the detail */
    const b = h("button", { type: "button", class: "bd-open", "aria-haspopup": "dialog", "aria-label": name + ": " + t("bd_det"), "data-f": "bd:" + a.account_id, on: { click: () => (bdTouch() ? boardAsk(a.account_id) : boardDetail(a.account_id)) } });
    e.append(b); e.classList.add("can");
  }
  return e;
}
/* usable: name, product and plan, weekly figure and bar, the weekly reset with the time left, the 5-hour line, who is on */
function tileOpen(x, now) {
  const a = x.a, w = boardMain(a), u = w ? effUsed(w, now) : 0, five = a.five, wr = futureReset(w, now), near = u >= 90;
  let f5;
  if (w === five) f5 = h("span", { class: "v" }, "");
  else if (!five) f5 = h("span", { class: "v" }, t("bd_na"));
  else { const u5 = effUsed(five, now), r5 = futureReset(five, now); f5 = !u5 ? h("span", { class: "v" }, t("bd_idle")) : outAt(five, now) != null ? h("span", { class: "v" }, pct(u5) + " · ", outEl(five, now)) : r5 ? bdTimed("v", r5, "f5", now, { "data-p": pct(u5) }) : h("span", { class: "v" }, pct(u5)); }
  const u5 = five && w !== five ? effUsed(five, now) || 0 : 0;
  return bdTile(x, "bd-ta" + (near ? " near" : ""), now, [
    h("div", { class: "mt-h" }, h("h3", { class: "mt-n" + (a.mine ? " own-n" : "") }, x.name), bdSub(a)),
    h("div", { class: "mt-v" }, h("span", { class: "mt-p" }, fmtNum(u) + "%"), h("span", { class: "mt-k" }, t(w === five ? "w5" : "wk"))),
    bdBar("mt-b", u, near),
    h("div", { class: "mt-r" }, h("span", { class: "at" }, t("bd_reset") + " ", h("b", null, wr ? fmtWhen(wr) : "-")), outEl(w, now) || (wr ? bdTimed("left", wr, "left", now) : null)),
    h("div", { class: "mt-5" }, h("span", { class: "k" }, t("w5")), bdBar("bd-b5", u5, u5 >= 90), f5),
    h("div", { class: "mt-u" }, bdUses(a), bdAct(a, x.name))]);
}
/* waiting: the countdown to the moment it opens */
function tileWait(x, now) {
  const a = x.a, o = openAt(a, now);
  return bdTile(x, "bd-tw", now, [
    h("div", { class: "mw-h" }, h("span", { class: "mw-n" }, provIcon(a.provider), h("span", { class: "l" + (a.mine ? " own-n" : "") }, x.name)), h("span", { class: "mw-t" }, t(x.st === "rate" ? "sh_rate" : "spent"))),
    o ? bdTimed("mw-c", o, "cd", now) : h("span", { class: "mw-c q" }, t("bd_unknown")),
    h("span", { class: "mw-o" }, o ? t("bd_opens_at", fmtWhen(o)) : "", a.use && a.use.length ? useEl(a, true, true) : null, bdMine(a) ? bdAct(a, x.name) : null)]);
}
/* an API key: spent of its budget, how far that is, and when it starts again; without a budget the amounts only */
function tileApi(x, now) {
  const a = x.a, s = spendOf(a, now), w = a.budget, u = w ? effUsed(w, now) : 0, r = futureReset(w, now);
  return bdTile(x, "bd-tw bd-tp" + (x.st === "apinear" ? " near" : x.st === "apifull" ? " full" : ""), now, [
    h("div", { class: "mw-h" }, h("span", { class: "mw-n" }, provIcon(a.provider), h("span", { class: "l" + (a.mine ? " own-n" : "") }, x.name)), h("span", { class: "mw-t" }, w ? (u >= 100 ? t("spent") : pct(u)) : t(s.label))),
    h("span", { class: "mw-c" }, money(s.main, s.cur), s.of != null ? h("small", null, " / " + money(s.of, s.cur)) : null),
    h("span", { class: "mw-o" }, w ? bdBar("bd-b5", u, u >= 90) : null, h("span", { class: "tx" }, w ? outEl(w, now) || (r ? fmtWhen(r) + " " + t("bd_reset") : t("sp_never")) : s.rest.length ? spendRest(Object.assign({}, s, { rest: s.rest.slice(0, 2) })) : t("sp_nolim")))]);
}
/* to fix (what is wrong, what to do) or not measured yet */
function tileOther(x) {
  const a = x.a, p = problemOf(a), fix = x.st === "fix";
  const word = fix ? t("sh_" + p) : t(a.login_state === "syncing" ? "sh_sync" : isPaused(a) ? "sh_paused" : p === "new" ? "sh_new" : "sh_none");
  return bdTile(x, "bd-tw bd-tx" + (fix ? " bad" : ""), 0, [
    h("div", { class: "mw-h" }, h("span", { class: "mw-n" }, provIcon(a.provider), h("span", { class: "l" + (a.mine ? " own-n" : "") }, x.name)), fix ? h("span", { class: "mw-t" }, planText(a)) : null),
    h("span", { class: "mw-c" }, fix ? [icon("alert"), word] : word),
    h("span", { class: "mw-o" }, fix ? t("do_" + p) : "")]);
}

/* ---- touch screens: a tap on a tile asks what to do with it ---- */
let bdPtr = "";
const bdTouch = () => (bdPtr ? bdPtr !== "mouse" : matchMedia("(pointer:coarse)").matches);
function boardAsk(id) {
  const a = acctById(id); if (!a) return;
  const now = Date.now(), st = boardState(a, now), wait = st === "spent" || st === "rate", me = a.use && a.use.find(x => x.me), name = boardName(a);
  let q, sub = null, acts;
  const go = (k, text, fn, primary) => h("button", { type: "button", class: "btn" + (primary ? " primary" : ""), "data-f": "ba" + k + ":" + id, on: { click: () => { boardAskClose(); fn(); } } }, text);
  const close = (k) => h("button", { type: "button", class: "btn", "data-f": "bax:" + id, on: { click: () => boardAskClose() } }, t(k));
  if (me && canUse(a)) {
    q = t("bd_ask_mine", name); sub = me.work === true ? t("us_work") : me.until ? t("us_left", bdHM(me.until - now)) : null;
    acts = [me.room >= MIN ? go("x", t("us_ext"), () => useDo("extend", id)) : null, go("f", t("us_end"), () => useDo("stop", id)), close("ac_close")];
  } else if (wait && canWatch(a)) {
    const o = openAt(a, now); q = o ? t("bd_ask_wait", name, fmtWhen(o)) : t("bd_ask_wait0", name);
    acts = [go("w", t(a.watched ? "wt_cancel" : "wt_go"), () => watchDo(a), !a.watched), close("ac_close")];
  } else if (canUse(a)) {
    const others = a.use.filter(x => !x.me).map(x => x.name);
    q = t("bd_ask_go", name); sub = others.length ? t("bd_ask_oth", others.join(", ")) : null;
    acts = [close("ac_cancel"), go("o", t("us_go"), () => useDo("start", id), true)];
  } else { boardDetail(id); return; }
  boardAskClose(true); boardDetailClose(true);
  const prev = document.activeElement;
  const dlg = h("div", { class: "dlg small bd-ask", role: "dialog", "aria-modal": "true", "aria-labelledby": "bdAQ" },
    h("div", { class: "dlg-h" }, h("h2", { id: "bdAQ" }, q), sub ? h("p", null, sub) : null),
    h("div", { class: "dlg-f bd-aa" }, h("button", { type: "button", class: "bd-more", "data-f": "bam:" + id, on: { click: () => { boardAskClose(true); boardDetail(id); } } }, t("wk_more")), acts));
  const back = h("div", { class: "back" }, dlg), key = trapKeys(dlg, () => boardAskClose());
  back.addEventListener("mousedown", e => { if (e.target === back) boardAskClose(); });
  BD.ask = { id, back, prev, key }; BD.tapAt = Date.now();
  document.addEventListener("keydown", key, true); document.body.append(back);
  const f = dlg.querySelector(".btn.primary") || dlg.querySelector(".bd-aa .btn"); if (f) f.focus();
}
function boardAskClose(quiet) {
  const d = BD.ask; if (!d) return;
  BD.ask = null; BD.tapAt = Date.now(); document.removeEventListener("keydown", d.key, true); d.back.remove();
  if (quiet) return;
  const t0 = $('[data-f="bd:' + CSS.escape(d.id) + '"]'); if (t0) t0.focus({ preventScroll: true });
}

/* ---- the detail of one tile: the in-use controls (design 6.1) and, for a waiting account, "열리면 알림" ---- */
function boardDetail(id) {
  const a = acctById(id); if (!a) return;
  boardDetailClose(true);
  const prev = document.activeElement, body = h("div"), dlg = h("div", { class: "dlg small bd-dlg", role: "dialog", "aria-modal": "true", "aria-labelledby": "bdDT" }, body), back = h("div", { class: "back" }, dlg);
  const key = trapKeys(dlg, () => boardDetailClose());
  back.addEventListener("mousedown", e => { if (e.target === back) boardDetailClose(); });
  BD.det = { id, back, body, prev, key }; BD.tapAt = Date.now();
  document.addEventListener("keydown", key, true); document.body.append(back);
  boardDetailFill();
  const f = body.querySelector(".dlg-b .btn") || body.querySelector(".btn"); if (f) f.focus();
}
function boardDetailClose(quiet) {
  const d = BD.det; if (!d) return;
  BD.det = null; BD.tapAt = Date.now(); document.removeEventListener("keydown", d.key, true); d.back.remove();
  if (quiet) return;
  const t0 = $('[data-f="bd:' + CSS.escape(d.id) + '"]'); if (t0) t0.focus({ preventScroll: true }); else if (d.prev && d.prev.isConnected) d.prev.focus({ preventScroll: true });
}
/* drawn again with every redraw of the wall, so the buttons follow the marks; the focused button keeps its focus */
function boardDetailFill() {
  const d = BD.det; if (!d) return;
  const a = acctById(d.id), now = Date.now();
  if (!a || !BD.on) { boardDetailClose(); return; }
  const st = boardState(a, now), wait = st === "spent" || st === "rate", w = boardMain(a), o = openAt(a, now), wr = futureReset(w, now);
  const ae = document.activeElement, fk = ae && d.body.contains(ae) ? ae.getAttribute("data-f") : null;
  const line = wait ? [t(st === "rate" ? "sh_rate" : "spent"), o ? t("bd_opens_at", fmtWhen(o)) + " (" + bdCd(o - now) + ")" : t("bd_unknown")]
    : w ? [t(w === a.five ? "w5" : "wk") + " " + pct(effUsed(w, now)), wr ? t("bd_reset") + " " + fmtWhen(wr) + " (" + t("us_left", bdDH(wr - now)) + ")" : null, outText(w, now)] : [];
  const btns = canUse(a) ? useBtns(a) : [], wb = wait ? watchBtn(a) : null;
  clear(d.body).append(
    h("div", { class: "dlg-h" }, h("h2", { id: "bdDT" }, provIcon(a.provider), boardName(a)), h("p", null, [provName(a.provider), planText(a)].filter(Boolean).concat(line.filter(Boolean)).join(" · "))),
    h("div", { class: "dlg-b" }, h("div", { class: "bd-du" }, useEl(a, false, true) || h("span", { class: "quiet" }, t("bd_empty"))), btns.length || wb ? h("div", { class: "bd-da" }, btns, wb) : null),
    h("div", { class: "dlg-f" }, h("button", { type: "button", class: "btn", "data-f": "bdx", on: { click: () => boardDetailClose() } }, t("ac_close"))));
  if (fk) { const n = d.body.querySelector('[data-f="' + CSS.escape(fk) + '"]') || d.body.querySelector(".bd-da .btn") || d.body.querySelector('[data-f="bdx"]'); if (n) n.focus({ preventScroll: true }); }
}

/* ---- the head and the summary ---- */
function boardHead(L, now) {
  /* only what a glance needs: no title line, legend, date or "updated" time (a failing hub shows its band) */
  const el = clear($("#bdHead")), mon = !isPerson();
  el.append(h("div", { class: "bd-lg" }, brandEl(),
    BD.prov !== "all" ? h("span", { class: "bd-fl" }, provIcon(BD.prov), provName(BD.prov)) : null,
    BD.pages > 1 ? h("span", { class: "bd-pg" }, t("bd_page", BD.page + 1, BD.pages)) : null),
  h("div", { class: "sp" }), h("div", { class: "bd-ck" }, h("span", { class: "v", id: "bdClock" })));
  /* summary: usable, in use (mine, other people), the next reset, accounts to fix */
  const n = s => L.filter(x => s.includes(x.st)).length, used = L.filter(x => x.a.use && x.a.use.length);
  const mine = used.filter(x => bdMine(x.a)).length, others = new Set(used.flatMap(x => x.a.use.filter(u => !u.me).map(u => u.id || u.name))).size;
  const spent = L.filter(x => x.g === 1).map(x => ({ a: x.a, at: openAt(x.a, now) })).filter(x => x.at).sort((x, y) => x.at - y.at)[0];
  const any = L.filter(x => x.g === 0).map(x => ({ a: x.a, at: Math.min(futureReset(x.a.five, now) || Infinity, futureReset(x.a.week, now) || Infinity) })).sort((x, y) => x.at - y.at)[0];
  const next = spent || (any && Number.isFinite(any.at) ? any : null), fix = n(["fix"]);
  const cell = (cls, k, v, sub) => h("div", { class: "bd-c " + cls }, h("span", { class: "k" }, t(k)), h("span", { class: "v" }, v), sub ? h("span", { class: "s" }, sub) : null);
  const hid = BD.hidden.map(([p, c]) => t("bd_hidden", provName(p), c)).join(" · ");
  clear($("#bdSum")).append(
    cell("c-open", "bd_now", String(n(["open", "near"]))),
    cell("c-use", "us_h", t("bd_cnt", used.length), used.length ? (mine && !mon ? t("bd_use_me", mine, others) : others ? t("bd_use_ot", others) : null) : null),
    cell("c-next", "bd_next", next ? bdTimed("", next.at, "cd", now) : "-", next ? boardName(next.a) : null),
    cell("c-fix" + (fix ? " bad" : ""), "bd_fix", String(fix), hid || null));
  boardTexts(now);
}
/* texts that change with the clock only */
function boardTexts(now) {
  const c = $("#bdClock"), b = $("#bdBand");
  if (c) setText(c, hms(now));
  for (const e of document.querySelectorAll("#board [data-at]")) setText(e, bdTime(e, now));
  if (state.failing) setText(b, state.data ? t("bd_down", fmtAgo(now - state.fetchedAt)) : t("bd_down_first"));
}

/* ---- the layout ---- */
/* Design lengths (Main-Monitor, 1920 x 1080 with 26 accounts in 7 columns). */
const BDL = { padY: 28, padX: 32, head: 48, gap: 18, sum: 68, band: 40, h2: 24, h2gap: 10, tg: 12, tw: 255, twMin: .95, th: [238, 118, 118, 118] };
/* height and minimum width of the wall in design px, for `c` columns and the tile counts of the four sections */
function bdNeed(c, ns, band) {
  let H = 2 * BDL.padY + BDL.head + BDL.gap + BDL.sum + (band ? BDL.gap + BDL.band : 0);
  ns.forEach((n, i) => { if (!n) return; const r = Math.ceil(n / c); H += BDL.gap + BDL.h2 + BDL.h2gap + r * BDL.th[i] + (r - 1) * BDL.tg; });
  return { H, W: 2 * BDL.padX + BDL.tg * (c - 1) + BDL.tw * BDL.twMin * c };
}
/* The column count that gives the largest scale; between near equals, tiles closest to their design width.
   The scale never passes the screen's own (short side / 1080), so a few accounts keep the design size. */
function bdFit(ns, vw, vh, band, only) {
  const cap = bdCap(vw, vh), most = Math.max(1, ...ns);
  let best = null;
  for (let c = only || 1; c <= (only || Math.min(16, Math.max(7, most))); c++) {
    const N = bdNeed(c, ns, band), u = Math.min(cap, vw / N.W, vh / N.H), tw = (vw - u * (2 * BDL.padX + BDL.tg * (c - 1))) / c, off = Math.abs(Math.log(tw / (BDL.tw * u)));
    if (!best || u > best.u * 1.005 || (u >= best.u * .995 && off < best.off)) best = { c, u, off };
  }
  return best;
}
/* below this scale a wall cannot be read any more: pages instead (see renderBoard). It stays well under the screen's
   own scale (short side / 1080): above it no page could ever reach it, and the wall would show one tile at a time. */
const bdFloor0 = (vw, vh) => { const cap = Math.min(vw, vh) / 1080; return Math.min(Math.max(.55, .55 * cap), .75 * cap); };
/* The size of the wall. "small" is the fit above: every account on one screen, measured against the screen's short
   side, so a screen scaled by the system (FHD at 175% is 1097 x 617) or a tablet ends up with tiny text. "auto" and
   "large" keep a floor in CSS px instead, which already carries the system's and the browser's zoom. "auto": the
   smallest text stays at 9.6 px. "large": a fifth over the screen's own scale, at least the design size. When the
   accounts do not fit, the wall turns pages. The address (?size=) wins over the choice stored in this browser, so a
   monitor link can carry it. */
const BD_SIZES = ["small", "auto", "large"];
const bdSize = () => { let q = null; try { q = new URL(location.href).searchParams.get("size"); } catch (e) { /* file: pages */ } if (BD_SIZES.includes(q)) return q; const v = store("sw-board-size"); return BD_SIZES.includes(v) ? v : "auto"; };
const bdFloor = (vw, vh) => { const f = bdFloor0(vw, vh), s = bdSize(); return s === "small" ? f : s === "large" ? Math.max(1, 1.2 * Math.min(vw, vh) / 1080) : Math.max(.8, f); };
/* the largest scale: the screen's own (short side / 1080), and never below the floor for auto and large */
const bdCap = (vw, vh) => { const c = Math.min(vw, vh) / 1080; return bdSize() === "small" ? c : Math.max(c, bdFloor(vw, vh)); };
/* The columns an admin set for "auto" (settings: tiles in a row), at most: fewer where they would fall below the floor
   on this screen's width, or where no section has that many tiles. null: as many as fit (0, or another size). */
function bdCols(ns, vw, vh, band) {
  const want = state.boardCols | 0;
  if (want < 1 || bdSize() !== "auto") return null;
  const fl = bdFloor(vw, vh);
  let c = 1;
  while (c < 16 && bdNeed(c + 1, [1, 0, 0], band).W * fl <= vw) c++;
  return Math.max(1, Math.min(want, c, Math.max(...ns)));
}
const BD_SECT = ["bd_s_open", "bd_s_wait", "bd_s_api", "bd_s_more"], BD_LAST = BD_SECT.length - 1;
/* the section of a tile: g is 0 usable, 1 waiting, 2 API keys, 3 to fix, 4 the rest */
const bdSec = x => Math.min(x.g, BD_LAST);

function renderBoard() {
  if (!BD.on) return;
  boardCtl();
  const now = Date.now(), el = $("#board"), box = $("#bdGrid"), vw = innerWidth, vh = innerHeight, band = !!state.failing;
  /* a hidden tab, a sleeping screen or a window in the middle of a resize can report a size near 0: keep the last
     layout and fit again once the size is real (resize or visibilitychange) */
  if (box.firstChild && (document.hidden || vw < 240 || vh < 200)) return;
  const L = state.data ? boardOrder(now) : [];
  $("#bdBand").hidden = !band;
  /* a control in use keeps its focus across the redraw */
  const ae = document.activeElement, keepF = ae && box.contains(ae) ? ae.getAttribute("data-f") : null;
  clear(box);
  if (!L.length) {
    BD.pages = 1; BD.page = 0; const u = bdCap(vw, vh); el.style.setProperty("--u", u.toFixed(4));
    boardHead(L, now); box.append(h("div", { class: "bd-none" }, state.data && BD.prov !== "all" ? t("bd_noprov", provName(BD.prov)) : state.data || !state.failing ? t(state.data ? "empty_h" : "loading") : ""));
    boardDetailFill(); return;
  }
  const part = list => BD_SECT.map((_, i) => list.filter(x => bdSec(x) === i));
  const cols = bdCols(part(L).map(s => s.length), vw, vh, band);
  let show = L, fit = bdFit(part(L).map(s => s.length), vw, vh, band, cols);
  BD.pages = 1;
  /* Last resort, for very many accounts on a small screen: when even the narrowest tiles would fall below a readable
     size, the wall turns pages every 15 s (in the order of the list, the summary always counts everything). */
  if (fit.u < bdFloor(vw, vh)) {
    /* Pages by room, not by count: a usable account is twice as tall as a waiting one. For each column count that
       fits the width at the floor, pages filled in order as far as they fit at the floor; the column count with the
       fewest pages wins, then the larger scale. Every page keeps the same columns and size. */
    const fl = bdFloor(vw, vh), n = L.length, pre = [BD_SECT.map(() => 0)];
    L.forEach((x, k) => { const r = pre[k].slice(); r[bdSec(x)]++; pre.push(r); });
    const need = (i, j, c) => bdNeed(c, BD_SECT.map((_, s) => pre[j][s] - pre[i][s]), band).H;
    let pf = null, cuts = null;
    for (let c = cols || 1; c <= (cols || 16); c++) {
      if (bdNeed(c, [1, 0, 0], band).W * fl > vw && !cols) break;
      /* greedy: every page as full as it fits, at least two; a lone account at the end takes one from the page before */
      const cs = [0];
      let ok = true;
      for (let i = 0; i < n;) { if (i + 2 <= n && need(i, i + 2, c) * fl > vh) { ok = false; break; } let j = Math.min(n, i + 2); while (j < n && need(i, j + 1, c) * fl <= vh) j++; cs.push(j); i = j; }
      if (!ok || cs.length < 3) continue;
      const k = cs.length - 1; if (cs[k] - cs[k - 1] < 2) cs[k - 1]--;
      const pages2 = cs.length - 1; let top = 0; for (let q = 0; q < pages2; q++) top = Math.max(top, need(cs[q], cs[q + 1], c));
      if (top * fl > vh) continue;
      const N = bdNeed(c, [1, 0, 0], band), u = Math.min(bdCap(vw, vh), vw / N.W, vh / top);
      if (!cuts || pages2 < cuts.length - 1 || (pages2 === cuts.length - 1 && u > pf.u)) { cuts = cs; pf = { c, u }; }
    }
    /* no page count helps: one wall, as small as it must be */
    if (pf) {
      BD.pages = cuts.length - 1; BD.page %= BD.pages;
      show = L.slice(cuts[BD.page], cuts[BD.page + 1]);
      /* every page keeps the same columns and size */
      fit = { c: pf.c, u: pf.u };
    }
  }
  if (BD.pages === 1) BD.page = 0;
  el.style.setProperty("--c", fit.c);
  boardHead(L, now);
  const sec = part(show), counts = part(L).map(s => s.length), fixN = L.filter(x => x.st === "fix").length;
  sec.forEach((list, i) => {
    if (!list.length) return;
    const k = BD_SECT[i], sub = i === BD_LAST && fixN ? t("bd_s_more_s", fixN) : null;
    box.append(h("section", { class: "bd-s s" + i, "aria-labelledby": "bdS" + i }, h("h2", { id: "bdS" + i }, t(k, counts[i]), sub ? h("span", null, " " + sub) : null),
      h("div", { class: "bd-t", role: "list" }, list.map(x => (i === 0 ? tileOpen(x, now) : i === 1 ? tileWait(x, now) : i === 2 ? tileApi(x, now) : tileOther(x))))));
  });
  /* estimate -> measured: the head and the summary drop their extras when narrow, then the scale shrinks until nothing is cut */
  const head = $("#bdHead"), sum = $("#bdSum"), inner = $("#bdIn");
  const cut = () => inner.scrollHeight > inner.clientHeight + 1 || box.scrollHeight > box.clientHeight + 1 || Array.from(box.querySelectorAll(".bd-ta,.bd-tw")).some(e => e.scrollHeight > e.clientHeight + 1 || e.scrollWidth > e.clientWidth + 1);
  let u = fit.u;
  for (let i = 0; i < 16; i++) {
    el.style.setProperty("--u", u.toFixed(4));
    head.classList.remove("n1", "n2"); sum.classList.remove("n1", "n2");
    if (head.scrollWidth > head.clientWidth + 1) head.classList.add("n1");
    if (head.scrollWidth > head.clientWidth + 1) head.classList.add("n2");
    const sumCut = () => Array.from(sum.children).some(c => c.scrollWidth > c.clientWidth + 1);
    if (sumCut()) sum.classList.add("n1");
    if (sumCut()) sum.classList.add("n2");
    /* a narrow screen (a phone, a tablet upright) at the floor: the head and the summary must fit as well */
    if (!cut() && head.scrollWidth <= head.clientWidth + 1 && !sumCut()) break;
    u *= .97;
  }
  /* a control that went away with the press ("끝내기" -> "사용 시작") hands the focus to its tile's other control */
  if (keepF) { const id = keepF.replace(/^b[oxf]:/, ""), n = box.querySelector('[data-f="' + CSS.escape(keepF) + '"]') || (/^b[oxf]:/.test(keepF) ? box.querySelector('[data-f="bo:' + CSS.escape(id) + '"],[data-f="bf:' + CSS.escape(id) + '"],[data-f="bd:' + CSS.escape(id) + '"]') : null); if (n) n.focus({ preventScroll: true }); }
  boardDetailFill();
}

/* called by the 1 s tick */
function boardTick(now) {
  /* the page stays while somebody uses a control on it */
  if (BD.pages > 1 && now - BD.pageAt >= BD_PAGE_MS) { BD.pageAt = now; if (!boardBusy(now)) { BD.page = (BD.page + 1) % BD.pages; renderBoard(); } }
  BD.due = false; boardTexts(now);
  /* a countdown has run out: the account moves to its new place */
  if (BD.due) { BD.due = false; renderBoard(); }
  if (now - BD.shiftAt >= BD_SHIFT_MS) { /* move everything by a few pixels against burn-in */
    BD.shiftAt = now; BD.shift = (BD.shift + 1) % 8;
    const s = Math.max(3, Math.round(Math.min(innerWidth, innerHeight) * .005)), [x, y] = [[0, 0], [1, 0], [1, 1], [0, 1], [-1, 1], [-1, 0], [-1, -1], [1, -1]][BD.shift];
    $("#bdIn").style.transform = matchMedia("(prefers-reduced-motion:reduce)").matches ? "" : "translate(" + x * s + "px," + y * s + "px)";
  }
}
/* A newer page is deployed: load it without waiting for a click. Guards against reload loops: only when the hub
   really serves that build at this address, and at most once in 10 minutes per build. */
async function boardReload() {
  const build = state.build;
  if (!BD.on || BD.reloading || !isStale(build) || boardBusy(Date.now())) return;
  BD.reloading = true;
  try {
    const last = JSON.parse(sessionStorage.getItem("sw-board-reload") || "null");
    if (last && last.b === build && Date.now() - last.at < 10 * MIN) return;
    const r = await fetch(location.pathname + location.search, { cache: "no-store" });
    if (!r.ok || !(await r.text()).includes('"' + build + '"')) return;
    sessionStorage.setItem("sw-board-reload", JSON.stringify({ b: build, at: Date.now() }));
    location.reload();
  } catch (e) { /* tried again with the next refresh */ } finally { BD.reloading = false; }
}
/* only offered on https or localhost; failure is fine, the display's own sleep setting decides */
async function boardWake() {
  try { if (BD.on && !document.hidden && navigator.wakeLock && (!BD.wake || BD.wake.released)) BD.wake = await navigator.wakeLock.request("screen"); } catch (e) { /* ignore */ }
}
function boardAwake() { BD.inAt = Date.now(); clearTimeout(BD.idleT); $("#board").classList.remove("idle"); BD.idleT = setTimeout(() => $("#board").classList.add("idle"), BD_IDLE_MS); }
/* the controls that appear on mouse movement: provider switch (only when there is a choice), theme, exit */
function boardCtl() {
  const dark = boardTheme() === "dark", present = [...new Set((state.data ? state.data.accounts : []).map(a => a.provider))].sort((x, y) => PROV_ORDER.indexOf(x) - PROV_ORDER.indexOf(y));
  const from = boardFrom(), size = bdSize(), key = [dark, lang, BD.prov, size, present.join(), ME.access, !!from, !!ME.d.board_session, !!BD_APP.ask].join("|"), box = $("#bdCtl");
  if (key === BD.ctlKey && box.firstChild) return;
  BD.ctlKey = key;
  const ae = document.activeElement, fk = ae && box.contains(ae) ? ae.getAttribute("data-k") : null;
  const btn = (ic, text, click, k) => h("button", { type: "button", class: "btn", "data-k": k, on: { click } }, ic, text);
  const kids = [];
  if (present.length > 1 || BD.prov !== "all") kids.push(h("div", { class: "bd-seg", role: "group", "aria-label": t("sk_prov") }, ...["all"].concat(present).map(p => {
    const b = btn(p === "all" ? null : provIcon(p), p === "all" ? t("all") : provName(p), () => boardSetProv(p), "p-" + p); b.setAttribute("aria-pressed", String(p === BD.prov)); return b;
  })));
  /* the size of the wall (see bdSize) */
  kids.push(h("div", { class: "bd-seg bd-size", role: "group", "aria-label": t("sk_size") }, ...BD_SIZES.map(z => {
    const b = btn(null, t("bd_sz_" + z), () => boardSetSize(z), "z-" + z); b.setAttribute("aria-pressed", String(z === size)); return b;
  })));
  /* nobody is signed in on a monitor link: signing in here shows the same wall with one's own name to mark with */
  if (isMon()) kids.push(btn(icon("user"), t("bd_signin"), boardSignIn, "signin"));
  /* a short wall-screen session (8 h, or 30 min without a change): say so, with the way out next to it */
  if (isPerson() && (from || ME.d.board_session)) kids.push(h("span", { class: "bd-here" }, ME.d.board_session ? h("small", null, t("bd_here"), " · ") : null, btn(icon("user"), t("bd_signout"), boardSignOut, "signout")));
  /* the browser can install the wall as an app (HTTPS): fullscreen hides the address bar and its install icon */
  if (BD_APP.ask || BD_APP.ios || BD_APP.android) kids.push(btn(icon("install"), t("bd_install"), boardInstall, "install"));
  kids.push(btn(icon(dark ? "sun" : "moon"), t(dark ? "theme_light" : "theme_dark"), () => { store("sw-board-theme", dark ? "light" : "dark"); applyTheme(); boardCtl(); }, "theme"), isMon() ? "" : btn(icon("exit"), t("bd_exit"), exitBoard, "exit"));
  clear(box).append(...kids);
  if (fk) { const n = box.querySelector('[data-k="' + fk + '"]'); if (n) n.focus(); }
}
/* "Install app": Chrome and Edge say once a page can be installed (beforeinstallprompt); kept for the button above */
/* Safari (iPhone, iPad) has no such event: it installs from Share > Add to Home Screen, which the button explains */
const BD_APP = { ask: null, ios: (/iPad|iPhone|iPod/.test(navigator.userAgent) || (navigator.platform === "MacIntel" && navigator.maxTouchPoints > 1)) && navigator.standalone !== true,
  /* Chrome on Android offers the prompt only over HTTPS with a trusted certificate; otherwise the button explains the menu */
  android: /Android/.test(navigator.userAgent) && !["fullscreen", "standalone"].some(d => matchMedia("(display-mode: " + d + ")").matches) };
addEventListener("beforeinstallprompt", e => { e.preventDefault(); BD_APP.ask = e; if (BD.on) boardCtl(); });
addEventListener("appinstalled", () => { BD_APP.ask = null; BD_APP.android = false; if (BD.on) boardCtl(); });
async function boardInstall() {
  const e = BD_APP.ask;
  if (document.fullscreenElement) await document.exitFullscreen().catch(() => { /* the prompt shows anyway */ });
  if (!e) { if (BD_APP.ios) ask(t("bd_install_h"), t("bd_install_ios")); else if (BD_APP.android) ask(t("bd_install_h"), t(window.isSecureContext ? "bd_install_and" : "bd_install_and_http")); return; }
  e.prompt();
  try { await e.userChoice; } catch (x) { /* dismissed */ }
  BD_APP.ask = null; boardCtl();
}
const boardFrom = () => { try { const v = sessionStorage.getItem(BD_FROM); return v && /^\/(monitor|\?)/.test(v) ? v : null; } catch (e) { return null; } };
/* Sign in on the wall. The monitor link gains nothing by it: afterwards this tab shows the person's own monitor mode
   (?board=1 with the same provider), and signing out from there leads back to the link. */
function boardSignIn() {
  const prev = document.activeElement, f = signInFields("", async () => {
    try { sessionStorage.setItem(BD_FROM, location.pathname + location.search + location.hash); } catch (e) { /* signing out then shows the sign-in page */ }
    const u = new URL("/", location.origin); u.searchParams.set("board", "1"); if (BD.prov !== "all") u.searchParams.set("provider", BD.prov); if (DEMO_MODE) { u.searchParams.set("demo", "1"); u.searchParams.set("as", "user"); }
    location.assign(u.pathname + u.search);
  }, true);
  const close = () => { document.removeEventListener("keydown", key, true); back.remove(); if (prev && prev.isConnected) prev.focus({ preventScroll: true }); };
  const dlg = h("div", { class: "dlg small auth-d", role: "dialog", "aria-modal": "true", "aria-labelledby": "bsT", "aria-describedby": "bsP" }, h("div", { class: "dlg-h" }, h("h2", { id: "bsT" }, t("bd_si_h")), h("p", { id: "bsP" }, t("bd_si_p"))),
    h("div", { class: "dlg-b" }, askForm(f.rows, t("si_go"), f.go), h("button", { type: "button", class: "btn plain", on: { click: close } }, t("ac_cancel"))));
  const back = h("div", { class: "back" }, dlg), key = trapKeys(dlg, close);
  document.addEventListener("keydown", key, true); document.body.append(back); f.m.i.focus();
}
async function boardSignOut() {
  const from = boardFrom();
  try { await apiPost("/api/v1/signout"); } catch (e) { tell(errText(e)); return; }
  try { sessionStorage.removeItem(BD_FROM); } catch (e) { /* ignore */ }
  location.replace(from || "/signin");
}
/* the filter lives in the address only (never in storage): two monitors on one browser profile may differ */
function boardSetProv(p) { BD.prov = boardProv(p); BD.page = 0; boardUrl(true); renderBoard(); boardCtl(); }
/* the size is kept in this browser and, unless it is "auto", in the address (a link copied from here keeps it) */
function boardSetSize(z) {
  if (!BD_SIZES.includes(z)) return;
  store("sw-board-size", z);
  try { const u = new URL(location.href); if (z === "auto") u.searchParams.delete("size"); else u.searchParams.set("size", z); history.replaceState(null, "", u); } catch (e) { /* file: pages */ }
  BD.page = 0; renderBoard(); boardCtl();
}
function boardUrl(on) {
  try {
    const u = new URL(location.href);
    if (on) { if (!isMon()) u.searchParams.set("board", "1"); if (BD.prov !== "all") u.searchParams.set("provider", BD.prov); else u.searchParams.delete("provider"); } else { u.searchParams.delete("board"); u.searchParams.delete("provider"); u.searchParams.delete("size"); }
    history.replaceState(null, "", u);
  } catch (e) { /* file: pages */ }
}
function enterBoard(click) {
  if (BD.on) return;
  closeLogin(); closeAccounts(); BD.prov = click ? boardProv(state.prov) : boardProv(params.get("provider")); BD.ctlKey = ""; BD.on = true; BD.full = false; BD.page = 0; BD.pageAt = BD.shiftAt = Date.now(); BD.rank.clear();
  /* the address says it, so that a reload (or the way back after signing in) shows the same */
  boardUrl(true);
  if (click) {
    const r = document.documentElement; if (r.requestFullscreen) r.requestFullscreen().catch(() => { /* stays a normal window */ });
  }
  document.body.classList.add("board-on"); $("#board").hidden = false;
  applyTheme(); boardCtl(); boardAwake(); renderBoard(); boardWake(); boardReload();
}
function exitBoard(force) {
  if (!BD.on || (isMon() && force !== true)) return; /* a monitor link has no page behind it */
  BD.on = false; clearTimeout(BD.idleT); boardUrl(false);
  if (document.fullscreenElement) document.exitFullscreen().catch(() => { /* ignore */ });
  if (BD.wake) { BD.wake.release().catch(() => { /* ignore */ }); BD.wake = null; }
  boardDetailClose(true); boardAskClose(true); document.body.classList.remove("board-on"); $("#board").hidden = true; clear($("#bdGrid")); clear($("#bdHead")); if ($("#bdSum")) clear($("#bdSum"));
  applyTheme(); if (force === true) return; renderAll(); loadAccounts(true); loadStats(); $("#btnBoard").focus({ preventScroll: true });
}
function initBoard() {
  const el = $("#board");
  /* the summary row sits between the head and the band; the sections inside #bdGrid carry their own lists */
  if (!$("#bdSum")) $("#bdHead").after(h("div", { class: "bd-sum", id: "bdSum" }));
  $("#bdGrid").removeAttribute("role");
  for (const ev of ["pointermove", "pointerdown"]) el.addEventListener(ev, boardAwake);
  /* a touch on a tile holds the page for a while */
  el.addEventListener("pointerdown", e => { bdPtr = e.pointerType || "mouse"; if (e.target.closest && e.target.closest(".bd-ta,.bd-tw")) BD.tapAt = Date.now(); });
  document.addEventListener("keydown", e => { if (BD.on && (e.key === "Enter" || e.key === " ")) bdPtr = "mouse"; }, true);
  $("#btnBoard").addEventListener("click", () => enterBoard(true));
  document.addEventListener("keydown", e => { if (!BD.on) return; boardAwake(); if (e.key === "Escape" && !$(".back")) exitBoard(); });
  /* in browser fullscreen Esc is taken by the browser: leaving fullscreen leaves the mode */
  document.addEventListener("fullscreenchange", () => { if (document.fullscreenElement) { BD.full = true; renderBoard(); } else if (BD.full) { BD.full = false; exitBoard(); } });
  document.addEventListener("visibilitychange", () => { boardWake(); if (!document.hidden) renderBoard(); });
  let rz; addEventListener("resize", () => { clearTimeout(rz); rz = setTimeout(renderBoard, 120); });
  /* sizes are measured with the real typeface: fit again once it has arrived */
  if (document.fonts) { document.fonts.ready.then(renderBoard); document.fonts.addEventListener("loadingdone", renderBoard); }
}

