/* ---------- 13. header menu, dialogs, "in use" ---------- */
/* One dialog for questions and small forms. `onYes` may be async; it returns an error text to stay open, or nothing to close. */
function ask(head, sub, kids, yes, onYes, fix) {
  return new Promise(resolve => {
    const prev = document.activeElement, err = h("div", { class: "err", role: "alert", hidden: true }); let busy = false;
    const done = v => { document.removeEventListener("keydown", key, true); back.remove(); holdScroll(); if (prev && prev.isConnected) prev.focus({ preventScroll: true }); else if (prev && prev.getAttribute && prev.getAttribute("data-f")) focusF(prev.getAttribute("data-f")); resolve(v); };
    const go = async () => {
      if (busy) return; busy = ok.disabled = true; err.hidden = true; let e = null;
      try { e = onYes ? await onYes() : null; } catch (x) { e = errText(x); }
      busy = ok.disabled = false; if (!e) { done(true); return; }
      setErr(err, e); err.hidden = false; if (!dlg.contains(document.activeElement)) ok.focus();
    };
    const no = yes ? acBtn("", t("ac_cancel"), () => done(false)) : null, ok = acBtn(fix ? "fix" : yes ? "primary" : "", yes || t("ac_close"), yes ? go : () => done(true));
    const dlg = h("div", { class: "dlg small", role: fix ? "alertdialog" : "dialog", "aria-modal": "true", "aria-labelledby": "akT" }, h("div", { class: "dlg-h" }, h("h2", { id: "akT" }, head), sub ? h("p", null, sub) : null), h("div", { class: "dlg-b" }, kids, err), h("div", { class: "dlg-f" }, no, ok));
    const back = h("div", { class: "back" }, dlg), key = trapKeys(dlg, () => done(false));
    back.addEventListener("mousedown", e => { if (e.target === back && !dlg.querySelector("input.in")) done(false); });
    dlg.addEventListener("keydown", e => { if (e.key === "Enter" && !e.isComposing && yes && e.target.matches("input.in")) { e.preventDefault(); go(); } });
    document.addEventListener("keydown", key, true); document.body.append(back); holdScroll(); (dlg.querySelector("input.in:not([readonly])") || no || ok).focus();
  });
}
const tell = text => ask(t("tell_h"), text);
const field = (id, label, hint, attrs) => { const i = h("input", Object.assign({ class: "in", id, type: "text" }, attrs)); return { i, row: [h("label", { class: "fld", for: id }, label, hint ? h("span", null, " " + hint) : null), i] }; };
const check = (label, on, click, extra, f) => h("label", { class: "ck" }, h("input", { type: "checkbox", checked: on, "data-f": f, on: { change: e => click(e.target.checked, e.target) } }), label, extra ? h("small", null, extra) : null);
function copyBtn(text, cls) { const b = acBtn(cls || "", t("copy"), e => { e.stopPropagation(); copyText(text()).then(() => { b.textContent = t("copied"); setTimeout(() => { b.textContent = t("copy"); }, 1500); }).catch(() => { /* the link stays visible */ }); }); return b; }
/* A link is shown this once: the hub keeps only a hash. Sending by mail makes a new one, as only then the hub knows it. */
function linkBox(link, to, mail) {
  const url = l => l.url || location.origin + l.path, i = h("input", { class: "in", readonly: true, value: url(link), "aria-label": t("link_l"), on: { focus: e => e.target.select() } }), said = h("p", { class: "quiet", role: "status" });
  const send = mail && ME.d.mail ? acBtn("", t("send_mail"), async () => { send.disabled = true; said.textContent = ""; try { const r = await mail(); i.value = url(r.link); const ok = r.mail && r.mail.sent; said.textContent = ok ? t("sent_mail", to) : t("sent_no", sendErr(r.mail)); send.disabled = ok; } catch (e) { said.textContent = errText(e); send.disabled = false; } }) : null;
  return [h("div", { class: "linkbox" }, i), h("div", { class: "acts-r", style: { marginTop: "10px" } }, copyBtn(() => i.value, "primary"), send), h("p", { class: "quiet", style: { marginTop: "10px" } }, t("link_once")), said];
}
const sendErr = r => { const c = r && r.error ? String(r.error).split(" ")[0] : "", s = r && (r.status || r.smtp_code); return ("sx_" + c in T.ko ? t("sx_" + c) : c || "?") + (s ? " (" + s + ")" : ""); };

function passwordDialog() {
  const a = field("pwA", t("pw_old"), "", { type: "password", autocomplete: "current-password" }), p = newPassword(t("pw_new"), t("pw_new2"));
  ask(t("pw_h"), t("pw_p"), [a.row, p.row], t("ac_save"), async () => {
    if (!a.i.value) { a.i.focus(); return t("pw_need_old"); }
    const bad = p.check(); if (bad) return bad;
    try { await apiPost("/api/v1/me/password", { old: a.i.value, new: p.value() }); return null; } catch (e) { if (e.body && e.body.code === "bad_password") { a.i.select(); return t("pw_old_bad"); } return errText(e); }
  }).then(ok => { if (ok) ask(t("pw_ok")); });
}
async function sessionsDialog() {
  const list = h("ul", { class: "plist" }), name = s => { const a = s.agent || "", b = /Edg\//.test(a) ? "Edge" : /Firefox\//.test(a) ? "Firefox" : /Chrome\//.test(a) ? "Chrome" : /Safari\//.test(a) ? "Safari" : "", o = /iPhone|iPad/.test(a) ? "iOS" : /Android/.test(a) ? "Android" : /Windows/.test(a) ? "Windows" : /Mac OS/.test(a) ? "macOS" : /Linux/.test(a) ? "Linux" : ""; return [b, o].filter(Boolean).join(", ") || t("ss_other"); };
  const load = async () => {
    const r = await apiGet("/api/v1/me/sessions");
    clear(list).append(...r.sessions.map(s => h("li", null, h("div", null, name(s), h("small", null, s.ip + ", " + fmtAgo(Date.now() - ts(s.used_at)))), s.current ? h("small", null, t("ss_this")) : acBtn("", t("me_out"), async () => { try { await apiPost("/api/v1/me/sessions/" + encodeURIComponent(s.id) + "/end"); await load(); } catch (e) { tell(errText(e)); } }, { "aria-label": name(s) + ": " + t("me_out") }))));
  };
  try { await load(); } catch (e) { tell(errText(e)); return; }
  ask(t("ss_h"), t("ss_p"), list);
}
function meMenu(box) {
  const p = ME.person; clear(box); if (!isPerson()) return;
  const item = (text, fn, cls) => h("button", { type: "button", class: cls || null, on: { click: () => { UI.menu = false; meMenus(); focusF("me"); fn(); } } }, text);
  box.append(h("button", { type: "button", class: "btn plain", "aria-expanded": String(UI.menu), "aria-label": p.name, "data-f": "me", on: { click: e => { e.stopPropagation(); UI.menu = !UI.menu; UI.bell = false; meMenus(); focusF("me"); } } }, h("span", { class: "mav", "aria-hidden": "true" }, avInit(p.name)), h("span", { class: "nm" }, p.name)));
  if (UI.menu) box.append(h("div", { class: "menu" }, h("div", { class: "id" }, h("b", null, p.name), p.email + ", " + t("role_" + p.role)), item(t("lang"), () => $("#btnLang").click(), "nar"), item(t(effectiveTheme() === "dark" ? "theme_light" : "theme_dark"), () => $("#btnTheme").click(), "nar"), item(t("refresh"), () => $("#btnRefresh").click(), "nar"), UI.screen === "admin" ? null : item(t("bd_btn"), () => $("#btnBoard").click(), "nar"),
    canHelp() && UI.screen !== "help" ? item(t("hp_h"), () => openHelp()) : null,
    isAdmin() && UI.screen !== "admin" ? item(t("adm_go"), () => admGo("users")) : null, !isAdmin() && (ME.d.manages || []).length && UI.screen !== "team" ? item(t("tm_go"), () => teamGo("acct")) : null, item(t("nt_mine"), myNotices), item(t("me_pw"), passwordDialog), item(t("ss_h"), sessionsDialog), item(t("ax_h"), autoDialog), item(t("me_out"), signOut)));
}
const meMenus = () => { document.querySelectorAll(".me.menu-w").forEach(meMenu); document.querySelectorAll(".bell.menu-w").forEach(bellMenu); };
document.addEventListener("click", e => { if (!e.target.isConnected) return; const b = UI.bell && !e.target.closest(".bell"), m = UI.menu && !e.target.closest(".me"); if (b) UI.bell = false; if (m) UI.menu = false; if (b || m) meMenus(); });
document.addEventListener("keydown", e => { if (e.key !== "Escape" || $(".back") || !(UI.bell || UI.menu)) return; const f = UI.bell ? "bell" : "me"; UI.bell = UI.menu = false; meMenus(); focusF(f); });

/* the parts of the normal page that depend on who is looking */
function renderPeople() {
  const pv = previewing(), b = clear($("#preview")), f = clear($("#first")), n = clear($("#note"));
  $("#btnAccts").hidden = !canKeep(); $("#btnAccts").classList.toggle("by-adm", isAdmin()); $("#btnAdmin").hidden = !isAdmin();
  $("#btnTeam").hidden = !(isPerson() && !isAdmin() && (ME.d.manages || []).length); $("#btnTeam").textContent = t("tm_go"); $("#btnAdmin").textContent = t("nav_admin"); $("#btnAccts").classList.toggle("by-adm", isAdmin() || !$("#btnTeam").hidden); $("#btnBoard").hidden = pv; $("#btnSign").hidden = !oldWay();
  $("#btnSign").textContent = t("si_go");
  b.hidden = !pv; if (pv) b.append(icon("user"), h("div", null, t("pv_note", ME.person.name)), h("button", { type: "button", class: "btn primary", "data-f": "pvb", on: { click: () => lookBack() } }, t("pv_back")));
  f.hidden = !(oldWay() && ME.d.setup_needed && ME.d.setup_possible) || store("sw-setup-later") === "1";
  if (!f.hidden) f.append(h("div", null, t("su_note")), h("button", { type: "button", class: "btn plain", on: { click: () => { store("sw-setup-later", "1"); renderPeople(); } } }, t("ac_later")), h("button", { type: "button", class: "btn primary", on: { click: () => show("setup", true) } }, t("su_btn")));
  n.hidden = !UI.note; if (UI.note) n.append(h("div", null, UI.note), h("button", { type: "button", class: "btn", on: { click: () => { UI.note = ""; renderPeople(); } } }, t("ac_close")));
  meMenus();
}

/* ---- whose account, and who may do something about it ---- */
/* another person's account that they let me look at */
const isGiven = a => !!a.owner && !a.mine && !isAdmin();
const shareText = s => (s.all ? t("sr_with_all") : s.groups.length ? t("sr_with", s.groups.map(g => g.name).join(", ")) : t("sr_none"));
/* "팀" for the installation's team accounts, "<group> 그룹" for a group's own */
const sharedText = a => (a.group && a.group.name ? t("own_group", a.group.name) : t("own_shared"));
const ownText = a => (oldWay() || isMon() ? "" : a.mine ? t("own_mine") : isGiven(a) ? t("own_given", a.owner.name) : a.owner ? t("own_user", a.owner.name) : sharedText(a));
/* Logging in is up to the person the account belongs to; for shared ones to the admins, for a group's own also to its managers.
   Looking as somebody else never allows it. */
const canAct = a => !previewing() && !isMon() && (a.mine || (a.shared && canKeep() && (!isUser() || (!!a.group && !!a.can_manage))));
const mustFix = a => { const p = problemOf(a); return !!p && p !== "new" && (a.mine || isAdmin() || (a.shared && !!a.group && !!a.can_manage) || (oldWay() && !!ME.d.setup_needed)); };
/* what to do about problem `p`, said to the one who can do it or to the one who cannot */
const doText = (a, p) => (a.mine || canAct(a) ? "do_" + p : a.shared ? (a.group ? "do_mgr" : "do_admin") : p === "auth" || p === "new" ? "do_owner" : isGiven(a) ? "do_admin" : "do_" + p);
const scopeOf = a => (a.shared ? "shared" : a.mine ? "mine" : isGiven(a) ? "given" : "users");
const inScope = a => !state.scope || state.scope === "all" || scopeOf(a) === state.scope;
/* admins: who can see a team account; asked for when an account is opened */
const WHO = { at: 0, items: new Map(), run: null };
function whoSees(a) {
  const box = h("span", null), fill = () => { const x = WHO.items.get(a.account_id); box.textContent = (x ? (x.people.length ? x.people.map(p => p.name).join(", ") : t("who_none")) : "") + " "; };
  fill();
  if (Date.now() - WHO.at > 30000) { WHO.run = WHO.run || apiGet("/api/v1/shared").then(r => { WHO.at = Date.now(); WHO.items = new Map(r.items.map(x => [x.id, x])); }).finally(() => { WHO.run = null; }); WHO.run.then(fill).catch(() => { /* the link still works */ }); }
  return [box, linkBtn(t("who_open"), () => { admGo("shared", { item: a.account_id }); })];
}

/* ---- "in use" on a team account ---- */
const fmtDur = m => { m = Math.round(m); const hh = Math.floor(m / 60), mm = m % 60, j = (n, k) => n + (lang === "ko" ? t(k) : " " + t(k)); return [hh ? j(hh, "se_hu") : "", mm || !hh ? j(mm, "se_mu") : ""].filter(Boolean).join(" "); };
const fmtMax = m => (m == null ? t("se_nolim") : fmtDur(m)), timesText = c => [fmtDur(c.auto_off_min), fmtDur(c.extend_min), fmtMax(c.max_min)];
/* the marks of one account as the hub sends them; null where the mark is not used */
const useNorm = u => (u ? u.users.map(x => ({ name: x.name, id: x.person_id, me: x.me, auto: !!x.auto, work: x.auto && typeof x.work === "boolean" ? x.work : null, since: ts(x.started_at), until: ts(x.ends_at), room: (x.extend_secs || 0) * 1000 })).filter(x => x.until == null || x.until > Date.now()) : null);
/* with others beside it a two-part name is shortened to its first word: "Daniel 외 1명" */
const shortName = n => (/^[\x00-\x7f]+$/.test(n) ? n.split(" ")[0] : n);
const useNames = (L, wall) => { const first = h("b", null, L[0].me && !wall ? t("us_me") : L.length > 1 ? shortName(L[0].name) : L[0].name); return L.length > 1 ? [first, h("span", { class: "oth" }, t("us_more", "", L.length - 1).trim())] : first; };
/* "김하늘 사용 중" / "in use by Daniel" */
/* a mark that somebody's own machine set says so: "나 사용 중 · 자동" */
const useSay = (L, wall) => [t("us_pre") ? h("span", { class: "oth" }, t("us_pre")) : null, useNames(L, wall), t("us_suf") ? h("span", { class: "oth" }, t("us_suf")) : null, L[0].auto ? h("span", { class: "us-auto" }, " · " + t("us_auto")) : null];
const canUse = a => !!a.use && !!a.can_use && isPerson();
/* one colour per person from a fixed palette (design 6.1), the same everywhere for the same person */
const AV_N = 8;
const avColor = key => { let x = 0; for (const c of String(key || "")) x = (x * 31 + c.codePointAt(0)) >>> 0; return "var(--av" + (1 + (x % AV_N)) + ")"; };
const avInit = n => { const s = String(n || "?").trim(); return (/^[\x00-\x7f]/.test(s) ? s[0].toUpperCase() : [...s][0]) || "?"; };
const avEl = x => h("span", { class: "av", "aria-hidden": "true", style: { background: avColor(x.id || x.name) } }, avInit(x.name));
/* "1:24 남음" */
const leftText = until => { const m = Math.max(0, Math.round((until - Date.now()) / MIN)); return t("us_left", Math.floor(m / 60) + ":" + pad2(m % 60)); };
/* The marks as chips: mine = accent fill with "나", "사용 중" and the time left; others = one grey chip with stacked avatars
   and the names. Null when nobody is on. `wall`: the monitor, where "나" only makes sense for a signed-in person. */
function useEl(a, bare, wall) {
  const L = a.use; if (!L || !L.length) return null;
  const me = L.find(x => x.me), rest = L.filter(x => !x.me), out = [];
  if (me) out.push(h("span", { class: "uchip mine", title: t("us_tip", me.name) }, h("span", { class: "av" }, t("us_me")), h("span", null, t(me.work === true ? "us_work" : me.work === false ? "us_done" : "us_h")), me.auto ? h("span", { class: "auto" }, t("us_auto")) : null, me.until && !bare && me.work !== true ? h("span", { class: "left" }, leftText(me.until)) : null));
  if (rest.length) out.push(h("span", { class: "uchip", title: t("us_tip", rest.map(x => x.name).join(", ")) }, h("span", { class: "avs" }, rest.slice(0, 3).map(avEl)), h("span", { class: "nm" }, rest.map(x => x.name).join(", ")), rest.some(x => x.auto) ? h("span", { class: "auto" }, t("us_auto")) : null));
  return h("span", { class: "uses" }, out);
}
/* marks go out by themselves *//* marks go out by themselves */
function useExpire(now) { let n = 0; if (state.data) for (const a of state.data.accounts) if (a.use && a.use.some(x => x.until && x.until <= now)) { a.use = a.use.filter(x => !x.until || x.until > now); n++; } return n > 0; }
async function useDo(what, id, person) {
  try { const r = await apiPost("/api/v1/use/" + what, Object.assign({ kind: "account", id }, person ? { person_id: person } : null)), a = acctById(id); if (a) { a.use = useNorm(r.use); a.useT = r.use ? r.use.times : a.useT; } }
  catch (e) { const c = e.body && e.body.code; if (c !== "use_at_max" && c !== "not_in_use") tell(errText(e)); loadAccounts(true); return; }
  const f = document.activeElement && document.activeElement.getAttribute("data-f"); renderData(); if (UI.screen === "admin") admRender(); else if (f && !$('[data-f="' + CSS.escape(f) + '"]')) focusF((f[0] === "q" ? "q" : "p") + (what === "start" ? "f" : "o") + ":" + id, "r:" + id);
}
const useClick = (...a) => e => { e.stopPropagation(); useDo(...a); };
/* not mine (nobody or others) -> "사용 시작"; mine -> "연장" and "끝내기" on a line of their own */
function useBtns(a, short) {
  const id = a.account_id, me = a.use.find(x => x.me), pre = short ? "q" : "p", b = (k, text, what, o) => h("button", Object.assign({ type: "button", class: "btn sm", "data-f": pre + k + ":" + id, title: text, "aria-label": acctName(a) + ": " + text, on: { click: useClick(what, id) } }, o), text);
  if (!me) return [b("o", t("us_go"), "start")];
  return [b("x", t("us_ext"), "extend", { disabled: me.room < MIN, title: me.room >= MIN ? t("us_extn", fmtDur(me.room / MIN)) : t("us_max", fmtDur(a.useT.max_min || 0)) }), b("f", t("us_end"), "stop")];
}
/* the use cell of a list row or card: chips, then the buttons (beside the chip; on a second line when the mark is mine) */
function useCellEl(a) {
  if (!a.use && !a.shared && !isMon()) return h("span", { class: "quiet own-acct" }, t("us_own"));
  const chips = useEl(a), can = canUse(a), me = can && a.use.some(x => x.me);
  if (!chips && !can) return null;
  if (me) return h("div", { class: "ucell stack" }, chips, h("div", { class: "ubtn" }, useBtns(a, true)));
  return h("div", { class: "ucell" }, chips, can ? useBtns(a, true) : null);
}
const useQuick = a => null;
/* an automatic mark whose work runs has no end to show yet (it ends with the work, or at the longest run) */
const useLine = x => x.work === true ? t("us_since_w", fmtClock(x.since), fmtDur((Date.now() - x.since) / MIN)) : t("us_since", fmtClock(x.since), fmtDur((Date.now() - x.since) / MIN), fmtClock(x.until));
/* the expanded account: everybody who is on, since when and until when */
function usePanel(a) {
  if (!a.use || (!a.use.length && !canUse(a))) return null;
  const me = a.use.find(x => x.me);
  const who = x => x.me ? h("span", { class: "uchip mine" }, h("span", { class: "av" }, t("lg_me")), h("span", null, x.name), x.auto ? h("span", { class: "auto" }, t("us_auto")) : null)
    : h("span", { class: "uchip" }, h("span", { class: "avs" }, avEl(x)), h("span", { class: "nm" }, x.name), x.auto ? h("span", { class: "auto" }, t("us_auto")) : null);
  return h("div", { class: "upan" }, h("h4", null, t("us_h")), a.use.length ? h("ul", null, a.use.map(x => h("li", null, h("div", null, who(x), x.until ? h("small", null, useLine(x)) : null),
    x.me && canUse(a) ? h("div", { class: "ubtn" }, useBtns(a)) : isPerson() && x.id ? acBtn("sm", t("us_off"), useClick("stop", a.account_id, x.id), { "aria-label": t("us_offn", x.name) }) : null))) : null,
    !me && canUse(a) ? h("div", { class: "act ubtn" }, useBtns(a)) : null,
    canUse(a) ? h("p", null, me && me.room < MIN ? t("us_max", fmtDur(a.useT.max_min || 0)) : me ? null : t("us_info", fmtDur(a.useT.auto_off_min))) : null);
}

/* ---- "열리면 알림": tell me once when this waiting account opens again (server: /api/v1/watches) ---- */
const canWatch = a => isPerson() && !previewing() && !isMon() && typeof a.watched === "boolean";
async function watchDo(a) {
  const id = a.account_id, on = !a.watched, f = document.activeElement && document.activeElement.getAttribute("data-f");
  try { await apiCall(on ? "PUT" : "DELETE", "/api/v1/watches/" + encodeURIComponent(id), on ? {} : undefined); a.watched = on; }
  catch (e) { const c = e.body && e.body.code; if (c === "not_waiting") a.watched = false; tell(errText(e)); }
  renderData(); if (f) focusF(f);
}
/* "열리면 알림" / "알림 예약됨 · 취소"; null where a watch does not apply */
function watchBtn(a, cls) {
  if (!canWatch(a)) return null;
  const on = a.watched, text = t(on ? "wt_on" : "wt_go");
  return h("button", { type: "button", class: "btn sm watch" + (on ? " on" : "") + (cls ? " " + cls : ""), "aria-pressed": String(on), "data-f": "w:" + a.account_id, title: t(on ? "wt_on_t" : "wt_go_t"), "aria-label": acctName(a) + ": " + text, on: { click: e => { e.stopPropagation(); watchDo(a); } } }, icon("bell"), text);
}
