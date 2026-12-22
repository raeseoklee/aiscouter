/* ---------- 8. facts, toolbar, chrome ---------- */
/* Title line and five summary cards (design: Main). "Next reset" is the next used-up account to open, else the earliest reset. */
function renderHero() {
  const A = state.data ? state.data.accounts : [], sh = A.filter(a => a.shared).length, own = A.length - sh, now = new Date(), off = -now.getTimezoneOffset();
  setText($("#hTitle"), t("h_title"));
  setText($("#hSub"), !A.length ? "" : sh && own ? t("h_sub", sh, own, A.length) : t("h_sub1", A.length));
  const d = fmtDay(+now) + " (" + now.toLocaleDateString(locale(), { weekday: "short" }) + ") " + pad2(now.getHours()) + ":" + pad2(now.getMinutes()), z = " · " + t("h_utc", (off >= 0 ? "+" : "-") + Math.floor(Math.abs(off) / 60) + (Math.abs(off) % 60 ? ":" + pad2(Math.abs(off) % 60) : ""));
  const hd = $("#hDate"); if (hd.getAttribute("data-s") !== d + z) { hd.setAttribute("data-s", d + z); hd.replaceChildren(h("span", { class: "hd-d" }, d), h("span", { class: "hd-z" }, z)); }
}
function renderLead() {
  renderHero();
  const box = clear($("#lead")); if (!state.data) { if (!state.failing) box.append(h("p", { class: "quiet" }, t("loading"))); return; }
  const A = state.data.accounts, now = Date.now(); box.hidden = !A.length; if (!A.length) return;
  const n = k => A.filter(a => groupOf(a, now) === k).length, bad = A.filter(a => problemOf(a)), hard = A.some(mustFix);
  const at = (list, f) => list.map(a => ({ a, at: f(a) })).filter(x => x.at).sort((x, y) => x.at - y.at)[0];
  const next = at(A.filter(a => groupOf(a, now) === "wait"), a => openAt(a, now)) || at(A.filter(a => !problemOf(a)), a => Math.min(futureReset(a.five, now) || Infinity, futureReset(a.week, now) || Infinity));
  const mine = A.filter(a => a.use && a.use.some(x => x.me)), oth = A.filter(a => a.use && a.use.some(x => !x.me)), ppl = new Set(oth.flatMap(a => a.use.filter(x => !x.me).map(x => x.id || x.name)));
  /* below 1200 px the cards drop their third line; `k2` joins the label instead ("내가 사용 중 · 다른 사람 3") */
  const card = (cls, label, value, sub, k2) => h("div", { class: "sc " + cls }, h("span", { class: "k" }, label, k2 ? h("span", { class: "k2" }, " · " + k2) : null), h("span", { class: "v" }, value), h("span", { class: "s" }, sub));
  const link = a => h("button", { type: "button", class: "link", on: { click: () => revealAccount(a.account_id) } }, acctName(a)), join = (list, f) => list.flatMap((x, i) => (i ? [" · ", f(x)] : [f(x)]));
  box.append(card("", t("s_open"), t("cnt", n("open")), t("s_open_s", A.filter(a => !metered(a)).length)),
    card("me", t("s_mine"), t("cnt", mine.length), mine.length ? join(mine.slice(0, 3), link) : t("s_mine_0"), ppl.size ? t("k2_oth", ppl.size) : null),
    card("oth", t("s_oth"), t("n_ppl", ppl.size), oth.length ? join(oth.slice(0, 3), a => { const k = a.use.filter(x => !x.me).length; return k > 1 ? [link(a), " " + t("n_ppl", k)] : link(a); }) : t("s_oth_0")),
    next && Number.isFinite(next.at) ? card("", t("s_next"), cdNode(next.at, now), tn("s_next_s", link(next.a), fmtAt(next.at)), acctName(next.a)) : card("", t("s_next"), "–", t("s_next_0")),
    card(bad.length && hard ? "bad" : "", t("s_fault"), bad.length ? h("button", { type: "button", class: "link", on: { click: showFaults } }, t("cnt", bad.length)) : t("cnt", 0), bad.length ? join(bad.slice(0, 3), link) : t("s_fault_0")));
}
function showFaults() { state.hs = []; saveHs(); clearFilter(); const el = $("#g-fault"); if (el) { el.scrollIntoView({ block: "center" }); const b = el.querySelector(".nm-b"); if (b) b.focus({ preventScroll: true }); } }
function segBtns(box, items, cur, pick) { clear(box); for (const [v, text] of items) box.append(h("button", { type: "button", "aria-pressed": String(v === cur), "data-f": box.id + v, on: { click: () => { pick(v); focusF(box.id + v); } } }, text)); }
function renderToolbar() {
  const ALL = state.data ? state.data.accounts : [], sc = ["shared", "mine", "given", "users"].filter(k => ALL.some(a => scopeOf(a) === k));
  if (sc.length < 2 || (state.scope !== "all" && !sc.includes(state.scope))) state.scope = "all";
  $("#scopeSeg").hidden = sc.length < 2; $("#scopeSeg").setAttribute("aria-label", t("d_kind")); $("#provSeg").setAttribute("aria-label", t("sk_prov"));
  segBtns($("#scopeSeg"), [["all", t("all") + " " + ALL.length]].concat(sc.map(k => [k, t({ shared: "own_shared", mine: "own_mine", given: "sc_given", users: "sc_user" }[k]) + " " + ALL.filter(a => scopeOf(a) === k).length])), state.scope, v => { state.scope = v; state.prov = "all"; renderToolbar(); renderRows(); });
  const A = ALL.filter(inScope), present = [...new Set(A.map(a => a.provider))].sort((x, y) => PROV_ORDER.indexOf(x) - PROV_ORDER.indexOf(y));
  $("#provSeg").hidden = present.length < 2;
  segBtns($("#provSeg"), [["all", t("all") + " " + A.length]].concat(present.map(p => [p, [provIcon(p), provName(p) + " " + A.filter(a => a.provider === p).length]])), state.prov, v => { state.prov = v; renderToolbar(); renderRows(); });
  segBtns($("#viewSeg"), [["list", t("v_list")], ["cards", t("v_cards")], ["mon", t("v_mon")]], state.view, v => { if (v === "mon") { enterBoard(true); return; } state.view = v; store("sw-view", v); renderToolbar(); renderRows(); });
  renderFsBtn(); $("#q").placeholder = t("search_ph"); $("#qL").textContent = t("search");
  renderStrip();
}
const effectiveTheme = () => (document.documentElement.getAttribute("data-theme") === "dark" ? "dark" : "light");
function renderChrome() {
  const dark = effectiveTheme() === "dark", set = (id, ic, text) => { const b = $(id); b.replaceChildren(ic ? icon(ic) : "", h("span", null, text)); b.title = text; b.setAttribute("aria-label", text); };
  document.documentElement.lang = lang;
  $("#btnAccts").textContent = t(isPerson() ? "ac_btn_u" : "ac_btn"); $("#btnHome").textContent = t("nav_usage");
  set("#btnBoard", "monitor", t("bd_btn")); set("#btnHelp", "help", t("hp_h")); $("#btnHelp").hidden = !canHelp(); set("#btnRefresh", "refresh", t("refresh")); set("#btnTheme", dark ? "sun" : "moon", t(dark ? "theme_light" : "theme_dark")); set("#btnLang", "globe", t("lang"));
  $("#demoTag").textContent = DEMO_MODE ? t("demo") : ""; $("#demoTag").hidden = !DEMO_MODE; renderPeople();
}
function setText(el, s) { if (el.textContent !== s) el.textContent = s; }
function renderBanner() {
  const b = $("#banner"), ago = state.fetchedAt ? fmtAgo(Date.now() - state.fetchedAt) : "";
  if (b.hidden === state.failing) b.hidden = !state.failing;
  if (state.failing) { if (!b.firstChild) b.append(icon("wifioff"), h("div")); setText(b.lastChild, state.data ? t("api_down", ago) : t("api_down_first")); }
  const u = $("#upd"); if (!u.firstChild) u.append(h("span", { class: "pulse", "aria-hidden": "true" }), h("span")); u.firstChild.classList.toggle("off", !!state.failing || !ago); setText(u.lastChild, ago ? t("updated", ago) : t("never"));
  /* the hero repeats it below 1200 px, where the header has no room */
  const hu = $("#hUpd"); if (hu) { if (!hu.firstChild) hu.append(h("span", { class: "pulse", "aria-hidden": "true" }), h("span")); hu.firstChild.classList.toggle("off", !!state.failing || !ago); setText(hu.lastChild, ago ? t("updated", ago) : t("never")); }
}
/* A newer deployment: `page_build` from the API differs from the id the hub put into this page. */
const isStale = build => PAGE_BUILD_SET && typeof build === "string" && build !== "" && build !== PAGE_BUILD;
function renderStale() {
  const b = $("#stale"), on = isStale(state.build), sig = on ? lang : "";
  if (b.getAttribute("data-s") === sig) return;
  b.setAttribute("data-s", sig); b.hidden = !on;
  if (on) clear(b).append(h("div", null, t("stale")), h("button", { type: "button", class: "btn primary", on: { click: () => location.reload() } }, t("stale_btn")));
}
/* The logins were exported to another machine: collection stays paused here until the owner resumes it. */
function renderMoved() {
  const b = $("#moved"), at = state.exported, may = isAdmin() || (oldWay() && ME.d.setup_needed), sig = at ? lang + at + may : "";
  if (b.getAttribute("data-s") === sig) return;
  b.setAttribute("data-s", sig); b.hidden = !at;
  if (at) clear(b).append(icon("pause"), h("div", null, t("mv_note", new Date(at).toLocaleString(locale(), { dateStyle: "medium", timeStyle: "short" }))), may ? h("button", { type: "button", class: "btn", on: { click: resumeHere } }, t("mv_btn")) : "");
}

