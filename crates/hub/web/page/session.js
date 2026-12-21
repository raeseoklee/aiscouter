/* ---------- 12. who is looking, signing in, screens ----------
   GET /me says who is looking; nothing about it is stored in the browser. The same page is served under
   "/", "/signin", "/setup", "/invite", "/reset", "/monitor" and "/admin". */
const ME = { access: "none", person: null, d: {} };
/* look as another person (admins) or through a monitor link: sent along with every request */
const VIEW = { as: null, monitor: null };
/* a revoked monitor link: the installed app (head.html) stops opening it */
const monForget = () => { try { if (VIEW.monitor && localStorage.getItem("sw-monitor-link") === VIEW.monitor) localStorage.removeItem("sw-monitor-link"); } catch (e) { /* ignore */ } };
const UI = { screen: "", key: "", menu: false, bell: false, lost: null, link: null, next: null, note: "", retry: false };
const isPerson = () => ME.access === "person", previewing = () => ME.access === "preview", isMon = () => ME.access === "monitor";
/* the common view password, or no password at all before the setup */
const oldWay = () => ME.access === "shared_view" || ME.access === "shared_login";
const isAdmin = () => isPerson() && ME.person.role === "admin", isUser = () => (isPerson() || previewing()) && ME.person.role !== "admin";
/* may add and manage accounts; before there is an admin, with the login password */
const canKeep = () => isPerson() || (oldWay() && !!ME.d.setup_needed);
const meKey = () => [ME.access, ME.person ? ME.person.id : "", VIEW.as, VIEW.monitor].join("|");
const AUTH = ["signin", "setup", "invite", "reset", "gone"];

/* a refused request: the session is over, or a right was taken away */
function refused(e, path) {
  const c = (e.body && e.body.code) || "";
  if (c === "address_refused" && !VIEW.monitor) setTimeout(() => location.reload(), 0); /* the hub says it on a page of its own; a wall screen goes on trying */
  else if (c === "monitor_gone") { monForget(); if (UI.screen !== "gone") setTimeout(() => show("gone"), 0); }
  else if (e.status === 401 && c === "signed_out" && (isPerson() || previewing())) setTimeout(sessionLost, 0);
  else if (e.status === 401 && c === "signed_out" && oldWay()) meLoad().catch(() => { /* the next refresh tells */ }); /* the view password was switched off */
  else if (c === "forbidden" && isPerson() && !/\/me$/.test(path)) meLoad().catch(() => { /* the next refresh tells */ });
}
/* after too many attempts the hub says how long to wait: the message counts down */
const BUSY = { until: 0, text: "" };
function waitText() { const s = Math.max(0, Math.ceil((BUSY.until - Date.now()) / 1000)), m = Math.floor(s / 60), j = (n, k) => n + (lang === "ko" ? t(k) : " " + t(k)); return [m ? j(m, "se_mu") : "", s % 60 || !m ? j(s % 60, "unit_s") : ""].filter(Boolean).join(" "); }
function setErr(el, text) {
  el.textContent = text || ""; if (!text || text !== BUSY.text) return;
  const run = setInterval(() => { if (!el.isConnected || el.textContent !== BUSY.text) { clearInterval(run); return; } if (Date.now() >= BUSY.until) { clearInterval(run); el.textContent = t("er_again"); return; } el.textContent = BUSY.text = t("er_many", waitText()); }, 1000);
}
/* the text for an error answer, by its code */
function errText(e) {
  const c = (e.body && e.body.code) || "", m = Math.max(1, Math.ceil((e.wait || 60) / 60));
  if (c === "too_many_creations") return t("er_creations");
  if (c === "too_many_changes") return t("er_too_many_changes");
  if (e.status === 429 && c !== "too_many_sends" && e.wait) { BUSY.until = Date.now() + e.wait * 1000; return BUSY.text = t("er_many", waitText()); }
  if (e.status === 429) return t(c === "too_many_sends" ? "er_sends" : "er_many", m + t("se_mu"));
  if (/^unknown_/.test(c)) return t("er_unknown");
  return "er_" + c in T.ko ? t("er_" + c) : e.status ? t("lg_err", e.status) : t("er_net");
}

async function meLoad() { const d = await apiGet("/api/v1/me"); return applyMe(d); }
/* true: the same person with the same rights as before */
function applyMe(d) {
  const was = ME.access, id = ME.person && ME.person.id, role = ME.person && ME.person.role, setup = ME.d.setup_needed;
  const same = was === d.access && id === (d.person ? d.person.id : null);
  if (UI.lost) { if (same) UI.lost(true); return false; } /* signed in again in another tab */
  if (!UI.screen || AUTH.includes(UI.screen)) { Object.assign(ME, { access: d.access, person: d.person, d }); return same; }
  if ((was === "person" || was === "preview") && !d.person) { sessionLost(); return false; }
  Object.assign(ME, { access: d.access, person: d.person, d });
  if (was === "monitor" && !isMon()) { show("gone"); return false; }
  if (!same) { if (d.access === "none") UI.note = t("shared_gone"); show(d.access === "none" ? "signin" : "dash"); return false; }
  if (UI.screen === "team" && !(d.manages || []).length) { UI.note = t("tm_gone"); show("dash"); return false; }
  if (d.person && role !== d.person.role) { /* promoted or demoted */
    ADM.d = {}; if (UI.screen === "admin" && !isAdmin()) { UI.note = t("role_gone"); show("dash"); return false; }
    renderAll();
  } else if (setup !== d.setup_needed) renderAll();
  else meMenus();
  return true;
}

/* ---- addresses ---- */
const HEX64 = /^[0-9a-f]{64}$/;
function route() {
  const p = location.pathname.replace(/\/+$/, "").slice(1), hash = location.hash.slice(1), as = DEMO_MODE ? params.get("as") : null;
  if (!p && as === "expired") return { screen: "invite", hash: "demo" };
  if (!p && ["signin", "setup", "monitor", "invite", "reset"].includes(as)) return { screen: as, hash: hash || "demo" };
  if (["signin", "setup", "invite", "reset", "monitor", "admin", "team", "help"].includes(p)) return { screen: p, hash: hash || (DEMO_MODE && p !== "admin" && p !== "team" && p !== "help" ? "demo" : "") };
  return { screen: "dash", hash, board: params.get("board") === "1" };
}
function setUrl(push) {
  const s = UI.screen, path = s === "dash" ? "/" : s === "admin" || (s === "signin" && UI.next === "admin") ? "/admin" : s === "team" || (s === "signin" && UI.next === "team") ? "/team" : "/" + s;
  if (s === "gone" || s === "board" || BD.on) return; /* a monitor link keeps its address for a reload */
  const hash = path === "/help" ? (s === "help" && HLP.sec ? "#" + HLP.sec : "") : path === "/team" ? (s === "team" && TM.group ? "#" + [TM.group, TM.sec].join("/") : location.hash) : path !== "/admin" ? "" : s === "admin" ? "#" + [ADM.sec, ADM.user || ADM.item || (ADM.sec === "groups" && ADM.group)].filter(Boolean).join("/") : location.hash;
  const url = path + (DEMO_MODE ? location.search : "") + hash;
  try { if (push && url !== location.pathname + location.search + location.hash) history.pushState(null, "", url); else history.replaceState(null, "", url); } catch (e) { /* file: pages */ }
}
/* Decide what this address shows. Called at the start, and for back and forward. */
async function openPage() {
  const r = route(), link = r.screen === "invite" || r.screen === "reset";
  if (link) { /* the secret leaves the address bar before anything else happens */
    UI.link = { kind: r.screen, token: HEX64.test(r.hash) || (DEMO_MODE && r.hash) ? r.hash : "", info: null, by: null };
    if (location.hash) history.replaceState(null, "", location.pathname + location.search);
  }
  VIEW.monitor = r.screen === "monitor" && r.hash ? r.hash : null; if (r.screen !== "admin") VIEW.as = null;
  if (VIEW.monitor && !HEX64.test(VIEW.monitor) && !DEMO_MODE) VIEW.monitor = "0";
  UI.retry = false;
  try { UI.screen = ""; await meLoad(); if (link && UI.link.token) await openLink(); }
  catch (e) { /* no answer: say so and try again */
    state.failing = UI.retry = true; accLastLoad = Date.now(); if (r.screen === "monitor") enterBoard(false); else $("#page").hidden = false;
    renderChrome(); renderBanner(); return;
  }
  state.failing = false; renderBanner();
  if (r.screen === "monitor") { if (isMon()) show("board"); else { monForget(); show("gone"); } return; }
  if (link) { show(r.screen); return; }
  if (r.screen === "setup" && ME.d.setup_needed) { show("setup"); return; }
  if (r.screen === "admin") { readAdminHash(r.hash); if (isAdmin()) { show("admin"); return; } if (!isPerson()) { UI.next = "admin"; show("signin"); return; } }
  if (r.screen === "help") { readHelpHash(r.hash); if (canHelp()) { show("help"); return; } if (!isPerson()) { UI.next = "help"; show("signin"); return; } }
  if (r.screen === "team") { readTeamHash(r.hash); if (isPerson() && (ME.d.manages || []).length) { show("team"); return; } if (!isPerson()) { UI.next = "team"; show("signin"); return; } }
  if (ME.access === "none" || (r.screen === "signin" && !isPerson()) || (r.screen === "setup" && !isPerson())) { show("signin"); return; }
  show("dash"); if (r.board) enterBoard(false);
}
async function openLink() {
  const L = UI.link;
  try { L.info = await apiPost("/api/v1/" + L.kind + "/open", { token: L.token }); }
  catch (e) { if (e.status !== 410 && e.status !== 422) throw e; L.by = (e.body && e.body.by) || null; L.why = (e.body && e.body.code) || ""; L.token = ""; }
}
/* everything that belongs to the person who was looking */
function forget() {
  Object.assign(state, { data: null, fetchedAt: 0, scope: "all", prov: "all", q: "", loginCfg: null, exported: null }); $("#q").value = "";
  state.expanded.clear(); state.hist.clear(); Object.assign(state.stats, { data: null, offset: 0, err: false });
  LGS.map.clear(); LGS.queue = []; discovered = false; AC.data = null; ADM.d = {}; ADM.sel = null; BELL.list = null; WHO.at = 0; clear($("#rows")); clear($("#week")); clear($("#lead"));
  if (!oldWay()) unlockClear();
}
function show(screen, push) {
  if (BD.on) exitBoard(true);
  closeLogin(); closeAccounts(); document.querySelectorAll(".back").forEach(x => x.remove()); holdScroll(); UI.menu = UI.bell = false; UI.lost = null;
  const key = meKey(), auth = AUTH.includes(screen); UI.screen = screen; if (key !== UI.key) { UI.key = key; forget(); }
  if (!auth) UI.next = null;
  const con = screen === "admin" || screen === "team";
  $("#page").hidden = screen !== "dash"; $("#adm").hidden = !con; $("#hlp").hidden = screen !== "help"; if (screen !== "help") clear($("#hlp")); $("#auth").hidden = !auth; if (!auth) clear($("#auth")); if (!con) clear($("#adm"));
  setUrl(push);
  if (screen === "board") { enterBoard(false); loadAccounts(true); return; }
  applyTheme(); renderAll(); scrollTo(0, 0);
  if (auth) { const f = $("#auth input:not([readonly])"); if (f) f.focus({ preventScroll: true }); return; }
  if (screen === "help") return;
  if (screen === "admin") admLoad();
  if (screen === "team") teamLoad();
  loadAccounts(true).then(() => { if (UI.screen === "dash" && UI.key === key) loadStats(); });
}
/* after signing in: where one was going */
async function home() { const to = UI.next; UI.note = ""; try { await meLoad(); } catch (e) { UI.retry = true; return; } show(to === "help" && canHelp() ? "help" : to === "admin" && isAdmin() ? "admin" : to === "team" && (ME.d.manages || []).length ? "team" : "dash"); }
async function signOut() {
  try { await apiPost("/api/v1/signout"); } catch (e) { tell(errText(e)); return; }
  try { sessionStorage.removeItem(BD_FROM); } catch (e) { /* ignore */ }
  Object.assign(ME, { access: "none", person: null }); VIEW.as = null; UI.note = ""; show("signin");
}
/* an admin looks at the page as `id` sees it; the hub refuses every change meanwhile */
async function lookAs(id) {
  VIEW.as = id;
  try { const d = await apiGet("/api/v1/me"); if (!d.person) throw Object.assign(new Error("HTTP 401"), { status: 401, body: { code: "signed_out" } }); Object.assign(ME, { access: d.access, person: d.person, d }); }
  catch (e) { VIEW.as = null; tell(errText(e)); return; }
  show("dash"); $("#page").hidden = false;
}
async function lookBack(why) {
  const id = VIEW.as; VIEW.as = null;
  try { const d = await apiGet("/api/v1/me"); Object.assign(ME, { access: d.access, person: d.person, d }); } catch (e) { VIEW.as = id; tell(errText(e)); return; }
  if (isAdmin()) { Object.assign(ADM, { sec: "users", user: why ? null : id }); show("admin"); if (why) tell(why); } else show(isPerson() ? "dash" : "signin");
}

/* ---- sign-in, also in the middle of work ---- */
/* email and password; `go` answers with an error text or null */
function signInFields(mail, done, board) {
  const m = field("siM", t("si_mail"), "", { type: "email", autocomplete: "username", inputmode: "email", autocapitalize: "off" }), p = field("siP", t("si_pw"), "", { type: "password", autocomplete: "current-password" });
  m.i.value = mail || "";
  return { m, p, rows: [m.row, p.row], async go() {
    if (!m.i.value.trim() || !p.i.value) { (m.i.value.trim() ? p : m).i.focus(); return t("si_need"); }
    try { const r = await apiPost("/api/v1/signin", board ? { email: m.i.value.trim(), password: p.i.value, board: true } : { email: m.i.value.trim(), password: p.i.value }); p.i.value = ""; await done(r.person); return null; }
    catch (e) { if (e.status === 401 || e.status === 403) p.i.select(); return errText(e); }
  } };
}
/* a form with one button; the button waits for the answer */
function askForm(kids, submit, go) {
  const err = h("div", { class: "err", role: "alert" }), b = h("button", { type: "submit", class: "btn primary" }, submit); let busy = false;
  return h("form", { novalidate: true, on: { submit: async e => { e.preventDefault(); if (busy) return; busy = b.disabled = true; err.textContent = ""; const x = await go(); busy = b.disabled = false; if (x) setErr(err, x); } } }, kids, err, b);
}
/* The session ended while the page is open: everything stays as it is behind a calm question. */
function sessionLost() {
  if (UI.lost || AUTH.includes(UI.screen) || !ME.person) return;
  /* a wall-screen sign-in that ran out: the screen goes back to its monitor link, not to a sign-in form */
  if (ME.d.board_session && typeof boardFrom === "function" && boardFrom()) { const from = boardFrom(); try { sessionStorage.removeItem(BD_FROM); } catch (e) { /* ignore */ } location.replace(from); return; }
  const me = VIEW.as ? null : ME.person, prev = document.activeElement;
  const f = signInFields(me && me.email, async p => {
    if ((me && p.id === me.id) || VIEW.as) { UI.lost(true); return; }
    UI.lost(false); VIEW.as = null; UI.screen = ""; await meLoad(); show("dash");
  });
  const dlg = h("div", { class: "dlg small auth-d", role: "dialog", "aria-modal": "true", "aria-labelledby": "loT", "aria-describedby": "loP" }, h("div", { class: "dlg-h" }, h("h2", { id: "loT" }, t("lost_h")), h("p", { id: "loP" }, t("lost_p"))),
    h("div", { class: "dlg-b" }, askForm(f.rows, t("si_go"), f.go), h("button", { type: "button", class: "btn plain", on: { click: () => { UI.lost(false); Object.assign(ME, { access: "none", person: null }); VIEW.as = null; show("signin"); } } }, t("lost_leave"))));
  const back = h("div", { class: "back", id: "lostBack" }, dlg), key = trapKeys(dlg, () => { /* stays until it is answered */ });
  UI.lost = again => {
    document.removeEventListener("keydown", key, true); back.remove(); holdScroll(); UI.lost = null;
    if (!again) return;
    if (prev && prev.isConnected) prev.focus({ preventScroll: true });
    loadAccounts(true); lgResume(); if (UI.screen === "admin") admLoad();
  };
  document.addEventListener("keydown", key, true); document.body.append(back); holdScroll(); (me ? f.p : f.m).i.focus();
}

/* A new password and its confirmation. Each field says where it stands, in words, with an icon and its border:
   the length from the first character, the match once the confirmation was typed in (not before). `check()`
   for a submit: focuses the first field that is not right, shows why there, and returns a short text for the form. */
function newPassword(l1, l2) {
  const min = ME.d.password_min || 10, live = h("p", { class: "sr", role: "status", "aria-live": "polite" }), T0 = { a: false, b: false }; let said = "";
  const one = (id, label) => {
    const f = field(id, label, "", { type: "password", autocomplete: "new-password", "aria-describedby": id + "m", spellcheck: "false" }), msg = h("p", { class: "pwm", id: id + "m" });
    const eye = h("button", { type: "button", class: "pw-eye", "aria-pressed": "false", "aria-label": t("pw_show"), title: t("pw_show"), on: { click: () => { const on = f.i.type === "password"; f.i.type = on ? "text" : "password"; eye.setAttribute("aria-pressed", String(on)); eye.setAttribute("aria-label", t(on ? "pw_hide" : "pw_show")); eye.title = t(on ? "pw_hide" : "pw_show"); eye.replaceChildren(icon(on ? "eyeoff" : "eye")); } } }, icon("eye"));
    return { i: f.i, msg, row: [f.row[0], h("div", { class: "pw-w" }, f.i, eye), msg] };
  };
  const a = one("npA", l1), b = one("npB", l2);
  const put = (x, kind, text) => { x.msg.className = "pwm" + (kind ? " " + kind : ""); x.msg.replaceChildren(kind ? icon(kind === "ok" ? "check" : "alert") : "", h("span", null, text)); x.i.classList.toggle("bad", kind === "bad"); x.i.classList.toggle("good", kind === "ok"); if (kind === "bad") x.i.setAttribute("aria-invalid", "true"); else x.i.removeAttribute("aria-invalid"); };
  const state = () => { const n = [...a.i.value].length; return { n, long: n >= min, same: !!b.i.value && a.i.value === b.i.value }; };
  const draw = () => {
    const s = state();
    put(a, !T0.a ? "" : s.long ? "ok" : "bad", !T0.a ? t("pw_rule", min) : s.long ? t("pw_len_ok", min) : t("pw_len_bad", min, s.n));
    put(b, !T0.b ? "" : s.same ? "ok" : "bad", !T0.b ? t("pw_same_h") : s.same ? t("pw_same") : t("pw_diff"));
    /* the screen reader hears a change of state, not every key */
    const now = [T0.a ? (s.long ? t("pw_len_ok", min) : t("pw_len_bad", min, s.n).split(".")[0]) : "", T0.b ? (s.same ? t("pw_same") : t("pw_diff")) : ""].filter(Boolean).join(". ");
    const key = [T0.a && s.long, T0.b && s.same, T0.a, T0.b].join();
    if (key !== said) { said = key; live.textContent = now; }
  };
  a.i.addEventListener("input", () => { T0.a = T0.a || !!a.i.value; draw(); });
  b.i.addEventListener("input", () => { T0.b = T0.b || !!b.i.value; draw(); });
  for (const x of [a, b]) x.i.addEventListener("blur", () => { if (x.i.value) { T0[x === a ? "a" : "b"] = true; draw(); } });
  draw();
  const ok = () => { const s = state(); return s.long && s.same; };
  return {
    ok, value: () => a.i.value, row: [a.row, b.row, live],
    check() {
      const s = state(); if (s.long && s.same) return null;
      if (s.long) T0.b = true; else T0.a = true;
      draw(); (s.long ? b : a).i.focus(); return t(s.long ? "pw_fix_same" : "pw_fix_len", min);
    },
  };
}
const fixedMail = mail => [h("label", { class: "fld", for: "inM" }, t("in_mail")), h("input", { class: "in fixed", id: "inM", readonly: true, value: mail, autocomplete: "username" })];
const linkBtn = (text, click) => h("button", { type: "button", class: "link", on: { click } }, text);
const foot = (...k) => h("p", { class: "foot" }, k);
function renderAuth() {
  const box = $("#auth"), keep = {}; for (const i of box.querySelectorAll("input")) keep[i.id] = i.type === "checkbox" ? i.checked : i.value; /* a change of language keeps what was typed */
  const ae = document.activeElement, had = box.contains(ae) ? ae.id : "", L = UI.link, s = UI.screen; clear(box).append(brandEl());
  const pane = (...k) => h("div", { class: "pane" }, k), note = UI.note ? h("p", { class: "say" }, UI.note) : null;
  if (s === "signin") {
    const f = signInFields("", home);
    box.append(askForm([h("h1", null, t("si_h")), note, f.rows], t("si_go"), f.go), pane(foot(t("si_forgot")),
      ME.d.setup_needed ? foot(t(ME.d.setup_possible ? "su_first" : "su_env"), " ", ME.d.setup_possible ? linkBtn(t("su_btn"), () => show("setup", true)) : null) : null,
      oldWay() ? foot(linkBtn(t("si_look"), () => show("dash", true))) : null));
  } else if (s === "setup") renderSetup(box);
  else if (s === "invite" && L && L.info) {
    const I = L.info, n = field("inN", t("in_name"), "(" + t("in_name_h") + ")", { autocomplete: "name", maxlength: 40 }), p = newPassword(t("in_pw"), t("in_pw2"));
    box.append(askForm([h("h1", null, t("in_h")), h("p", null, t("in_p", I.by || t("role_admin"))), h("p", null, I.role === "admin" ? t("u_adminall") : I.groups.length ? t("in_see", I.groups.join(", "), I.shared_accounts) : t("in_see0")),
      isPerson() ? h("p", null, t("in_other", ME.person.name)) : null, fixedMail(I.email), n.row, p.row], t("in_go"), async () => {
      if (!n.i.value.trim()) { n.i.focus(); return t("er_empty_name"); }
      const bad = p.check(); if (bad) return bad;
      try { await apiPost("/api/v1/invite/accept", { token: L.token, name: n.i.value.trim(), password: p.value() }); } catch (e) { if (e.status === 410) { L.info = null; L.why = (e.body && e.body.code) || ""; renderAuth(); return null; } return errText(e); }
      UI.link = null; await home(); return null;
    }));
  } else if (s === "reset" && L && L.info) {
    const p = newPassword(t("pw_new"), t("pw_new2"));
    box.append(askForm([h("h1", null, t("rs_h")), h("p", null, t("rs_p", L.info.name || L.info.email)), fixedMail(L.info.email), p.row], t("rs_go"), async () => {
      const bad = p.check(); if (bad) return bad;
      try { await apiPost("/api/v1/reset/accept", { token: L.token, password: p.value() }); } catch (e) { if (e.status === 410) { L.info = null; renderAuth(); return null; } return errText(e); }
      const mail = L.info.email; UI.link = null; UI.note = t("rs_ok"); Object.assign(ME, { access: "none", person: null }); show("signin"); $("#siM").value = mail; $("#siP").focus(); return null;
    }));
  } else if (s === "gone") box.append(pane(h("span", { class: "auth-ic" }, icon("monitor")), h("h1", null, t("mo_gone_h")), h("p", null, t("mo_gone"))));
  else { const re = s === "reset", by = L && L.by; box.append(pane(h("span", { class: "auth-ic warn" }, icon("clock")), h("h1", null, t(re ? "ex_hr" : "ex_h")), h("p", null, !re && L && L.why === "invite_groups_gone" ? t("ex_groups") : t(re ? "ex_pr" : "ex_p") + " " + (by ? t("ex_by", by) : t("ex_by0"))), foot(linkBtn(t(re ? "ex_gor" : "ex_go"), () => { UI.link = null; show("signin"); })))); }
  /* everything but the logo sits on one card; language and theme below it */
  const card = h("div", { class: "auth-card" }); while (box.children.length > 1) card.append(box.children[1]);
  const dark = effectiveTheme() === "dark";
  box.append(card, h("div", { class: "auth-tools" }, h("button", { type: "button", class: "btn plain lng", id: "atLng", on: { click: () => $("#btnLang").click() } }, icon("globe"), t("lang")),
    h("button", { type: "button", class: "btn plain thm", id: "atThm", "aria-label": t(dark ? "theme_light" : "theme_dark"), title: t(dark ? "theme_light" : "theme_dark"), on: { click: () => { $("#btnTheme").click(); renderAuth(); } } }, icon(dark ? "sun" : "moon"))));
  for (const id in keep) { const i = document.getElementById(id); if (i && box.contains(i) && !i.readOnly) { if (i.type === "checkbox") i.checked = keep[id]; else { i.value = keep[id]; i.dispatchEvent(new Event("input")); } } }
  if (had && document.getElementById(had)) document.getElementById(had).focus({ preventScroll: true });
}
/* the first admin: whoever knows the login password of the installation */
function renderSetup(box) {
  const k = field("suK", t("su_key"), "", { type: "password", autocomplete: "off" }), m = field("suM", t("si_mail"), "", { type: "email", autocomplete: "username", autocapitalize: "off" }), n = field("inN", t("in_name"), "(" + t("in_name_h") + ")", { autocomplete: "name", maxlength: 40 }), p = newPassword(t("in_pw"), t("in_pw2"));
  const view = h("input", { type: "checkbox", id: "suV", checked: true });
  if (!ME.d.setup_possible) { box.append(h("div", { class: "pane" }, h("h1", null, t("su_h")), h("p", null, t("su_env")))); return; }
  box.append(askForm([h("h1", null, t("su_h")), h("p", null, t("su_p")), k.row, h("p", { class: "rule" }, t("su_key_d")), m.row, n.row, p.row, h("label", { class: "ck tall" }, view, h("span", null, t("su_view"), h("small", null, t("su_view_d"))))], t("su_go"), async () => {
    if (!k.i.value) { k.i.focus(); return t("su_need"); } if (!m.i.value.trim()) { m.i.focus(); return t("er_invalid_email"); } if (!n.i.value.trim()) { n.i.focus(); return t("er_empty_name"); } const bad = p.check(); if (bad) return bad;
    try { await apiPost("/api/v1/setup", Object.assign({ login_password: k.i.value, email: m.i.value.trim(), name: n.i.value.trim(), password: p.value() }, setupView(view.checked))); }
    catch (e) { if (e.body && e.body.code === "bad_password") { k.i.select(); return t("lg_pw_bad"); } return errText(e); }
    UI.next = "admin"; await home(); return null;
  }), h("div", { class: "pane" }, foot(linkBtn(t("su_back"), () => show(oldWay() ? "dash" : "signin", true)))));
}
const setupView = on => ({ keep_view_password: on });
