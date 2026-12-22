/* ---------- 15. admin console (/admin) ----------
   ADM.d holds the last answers of the hub; every change is sent, then the section is loaded again.
   Layout (design Admin-*): full-width header, the menu on the left, a main column with a title, a summary strip,
   a toolbar and tables. The group page (team.js) uses the same header, menu and page parts. */
const ADM = { sec: "users", user: null, group: null, item: null, log: "all", chan: null, dirty: false, said: "", saidAt: "", d: {}, entries: null, before: null, note: "", noteBad: false, err: "", mailSaid: null, more: false, sel: null, n: 0,
  q: {}, uf: "all", gf: "all", sf: "all", show: 20, msc: "", setAt: "use", all: null };
const ADM_SECS = ["users", "groups", "shared", "uacc", "report", "mon", "notify", "set", "log"];
const ADM_URL = { people: "people", groups: "groups", shared: "shared", monitors: "monitors", settings: "settings", ranges: "settings/ranges", plan: "notices/shared", manage: "manage/accounts" };
const ADM_NEED = { users: ["people", "groups", "settings"], groups: ["groups", "people", "shared"], shared: ["shared", "groups", "people", "manage", "plan"], uacc: ["people", "manage"], report: [], mon: ["monitors", "groups"], notify: ["plan", "settings", "people", "groups", "shared"], set: ["settings", "shared", "ranges"], log: [] };
/* loaded once for the counts in the menu, then kept fresh by the sections that show them */
const ADM_COUNTS = ["people", "groups", "shared", "monitors"];
const SH_PAGE = 20, LOG_CAP = 5000, LOG_PAGES = 50;
const G = () => ADM.d.groups.groups, P = () => ADM.d.people.people, S = () => ADM.d.shared.items, groupBy = id => G().find(g => g.id === id) || null, enc = encodeURIComponent;
function readAdminHash(x) {
  const [sec, id] = decodeURIComponent(x || "").split("/"); if (!ADM_SECS.includes(sec)) { ADM.sec = "users"; ADM.user = ADM.item = null; return; }
  Object.assign(ADM, { sec, user: sec === "users" && id ? id : null, item: sec === "shared" && id ? id : null, group: sec === "groups" && id ? id : ADM.group });
}
function admGo(sec, o) {
  if (!ADM_SECS.includes(sec)) sec = "users"; /* an unknown section opens the first one */
  Object.assign(ADM, { sec, user: null, item: null, chan: null, dirty: false, said: "", saidAt: "", note: "", err: "", mailSaid: null, entries: null, more: false, sel: null, show: SH_PAGE, all: null }, o || {});
  if (UI.screen !== "admin") show("admin", true); else { setUrl(true); admRender(); scrollTo(0, 0); admLoad(); loadAccounts(true); const t1 = $("#adm h1"); if (t1) t1.focus({ preventScroll: true }); }
  if (ADM.item) { UI.reveal = true; }
}
async function admNeed(keys) { await Promise.all(keys.map(async k => { ADM.d[k] = await apiGet("/api/v1/" + ADM_URL[k]); })); }
/* load what the section shows, then draw it; a form that is being edited is left alone */
async function admLoad() {
  if (!isAdmin() || UI.lost) return; const n = ++ADM.n, sec = ADM.sec, u = ADM.user, keys = [...new Set(ADM_NEED[sec].concat(ADM_COUNTS.filter(k => !ADM.d[k])))];
  try {
    await Promise.all([admNeed(keys), u ? apiGet("/api/v1/people/" + enc(u)).then(p => { ADM.d["p:" + u] = p; }) : null, sec === "log" && !ADM.all ? admLog0() : null, sec === "report" ? repLoad("report") : null]); ADM.err = "";
  } catch (e) { if (e.status === 404 && u && ADM.user === u) { ADM.user = null; setUrl(); } else ADM.err = errText(e); }
  if (n === ADM.n) admRender(true);
}
/* a change: send it, say what went wrong, show the result */
async function admDo(fn) {
  ADM.note = ""; let r = null, ok = true;
  try { r = await fn(); } catch (e) { ok = false; await tell(errText(e)); }
  await Promise.all([admLoad(), loadAccounts(true)]); return ok ? r || true : null;
}
const api = (method, path, body) => apiCall(method, "/api/v1/" + path, body);
const live = id => acctById(id);

/* ---- page parts (also used by the group page) ---- */
const AIC = { globe: ["M12 21a9 9 0 1 0 0-18 9 9 0 0 0 0 18z", "M3 12h18", "M12 3a14 14 0 0 1 0 18", "M12 3a14 14 0 0 0 0 18"], dots: ["M5 12h.01", "M12 12h.01", "M19 12h.01"], shield: ["M12 3l8 3v6c0 4.6-3.4 8.3-8 9-4.6-.7-8-4.4-8-9V6z", "M12 8v4", "M12 16h.01"] };
const aic = name => sv("svg", { class: "ic" + (name === "dots" ? " a-dots" : ""), viewBox: "0 0 24 24", "aria-hidden": "true" }, AIC[name].map(d => sv("path", { d })));
/* rows: arrays of cells; cols: [header, class, width]. Every table sits in its own horizontal scroll box. */
function table(cols, rows, cls, empty, minW) {
  cols = cols.filter(Boolean);
  return h("div", { class: "tw" }, h("table", { class: "t " + (cls || ""), style: minW ? { minWidth: minW + "px" } : null }, h("thead", null, h("tr", null, cols.map(c => h("th", { scope: "col", class: c[1] || null, style: c[2] ? { width: c[2] } : null }, c[0])))), h("tbody", null, rows.length ? rows.flat() : h("tr", null, h("td", { class: "empty", colspan: cols.length }, empty)))));
}
const cell = (label, ...kids) => h("td", { "data-l": label || null }, h("div", null, kids));
const acctCell = (a, btn) => { const l = live(a.account_id || a.id), pl = l && l.plan ? planText(l) : ""; return h("td", null, h("div", { class: "a-nmc" }, btn || h("span", { class: "nm" + (l && l.mine ? " own-n" : "") }, a.label || a.account_id || a.id), h("div", { class: "a-pvl" }, h("span", { class: "a-pvn" }, provIcon(a.provider), provName(a.provider)), pl ? h("span", { class: "a-plan" }, pl) : null, a.tag ? h("span", { class: "tag" }, a.tag) : null))); };
/* bar + percentage, then the reset line; the 5-hour window gets the thin bar (6.2) */
function useBar(id, k) {
  const a = live(id), w = a && a[k], now = Date.now(); if (!w) return h("span", { class: "quiet" }, a && problemOf(a) !== "new" ? t("na") : "");
  const u = effUsed(w, now), old = !!problemOf(a) || isPaused(a), full = u >= 100 && !old, c = old ? "old" : full ? "full" : u >= 90 ? "near" : "";
  const fr = futureReset(w, now);
  return h("div", { class: "a-bar" + (k === "five" ? " a-b5" : "") }, h("div", { class: "a-bl" }, h("div", { class: "gauge " + c, "aria-hidden": "true" }, h("i", { style: { width: clamp(u, 0, 100) + "%" } })), h("span", { class: "a-pct " + c }, full ? t("spent") : pct(u))),
    h("span", { class: "a-bw" }, fr ? fmtCdShort(w.reset - now) + " · " + fmtAt(w.reset) : t(w.reset == null && !w.used ? "idle" : "reset_done")));
}
const useCell = (label, id, k) => h("td", { "data-l": label || null }, useBar(id, k));
/* the collector's word first (it knows about a stopped process), then the last answer */
function stateText(id) {
  const m = ADM.d.manage && ADM.d.manage.accounts.find(x => x.account_id === id), a = live(id);
  if (m) { const [text, bad] = acState(m, ADM.d.manage); return h("span", { class: bad ? "bad" : null }, text); }
  if (!a) return t("ac_wait"); const p = problemOf(a);
  return p ? h("span", { class: p === "new" ? null : "bad" }, t("sh_" + p)) : t(a.login_state === "syncing" ? "sh_sync" : isPaused(a) ? "sh_paused" : a.status === "rate_limited" ? "sh_rate" : "ac_ok");
}
/* the same as a dot and a word: green collecting, red to fix, grey paused or new */
function stateEl(id) {
  const x = stateText(id), bad = !!(x && x.classList && x.classList.contains("bad")), a = live(id), off = !bad && a && (isPaused(a) || problemOf(a) === "new");
  return h("span", { class: "a-sd" + (bad ? " bad" : off ? " off" : "") }, h("i", { "aria-hidden": "true" }), typeof x === "string" ? x : x.textContent);
}
const whys = w => w.map(r => (r.direct ? t("why_direct") : t("why_group", r.group))).join(", ");
const users = () => P().filter(u => u.role !== "admin");
function pick(label, opts, fn, f) { const s = h("select", { class: "sel", "aria-label": label, "data-f": f, "data-hold": true }, h("option", { value: "" }, label), opts.map(([v, x]) => h("option", { value: v }, x))), b = acBtn("sm", t("u_add"), () => { if (!s.value) { s.focus(); return; } const v = s.value; s.value = ""; if (document.activeElement === s) b.focus(); fn(v); }, { "aria-label": label + ": " + t("u_add") }); return h("div", { class: "addr" }, s, b); }
/* the title of a page: h1, a line under it, the buttons at the right */
const head = (title, sub, ...btns) => h("div", { class: "a-head" }, h("div", null, h("h1", { tabindex: "-1" }, title), sub ? h("p", null, sub) : null), h("div", { class: "a-acts" }, btns));
const ago = x => (x ? fmtAgo(Date.now() - ts(x)) : t("m_never"));
const sumStrip = items => h("div", { class: "a-sum" }, items.map(([k, v, bad]) => h("div", null, h("span", null, k), h("b", { class: bad ? "bad" : null }, v))));
/* a search box that keeps its text in ADM.q / TM.q; Korean input is drawn again only when a word is done */
function searchBox(store, k, ph, label, redraw) {
  const i = h("input", { type: "search", value: store[k] || "", placeholder: ph, autocomplete: "off", "data-f": "q-" + k, "aria-label": label, on: { input: e => { store[k] = e.target.value; if (!e.isComposing) redraw(); }, compositionend: e => { store[k] = e.target.value; redraw(); } } });
  return h("label", { class: "a-srch" }, icon("search"), i);
}
const segBox = (id, label, items, cur, fn) => { const s = h("div", { class: "seg", role: "group", id, "aria-label": label }); segBtns(s, items, cur, fn); return s; };
const avBig = (x, dark) => h("span", { class: "av a-av", "aria-hidden": "true", style: { background: dark ? "var(--dark-btn)" : avColor(x.id || x.name), color: dark ? "var(--on-dark-btn)" : null } }, avInit(x.name));
const moreBtn = (label, fn, f) => h("button", { type: "button", class: "btn icon plain a-more", "aria-label": label, title: label, "data-f": f, on: { click: e => { e.stopPropagation(); fn(); } } }, aic("dots"));
/* a switch (role=switch); `fn(next)` */
function tgl(on, label, fn, f) {
  const b = h("button", { type: "button", class: "tg", role: "switch", "aria-checked": String(!!on), "aria-label": label, "data-f": f });
  b.addEventListener("click", e => { e.stopPropagation(); const v = b.getAttribute("aria-checked") !== "true"; if (fn) fn(v, b); }); return b;
}
const card = (cls, ...kids) => h("section", { class: "a-card " + (cls || "") }, kids);
const cardHead = (title, sub, ...right) => h("div", { class: "a-ch" }, h("div", null, h("h2", null, title), sub ? h("p", null, sub) : null), h("div", { class: "a-acts" }, right));
/* the header and the menu of the admin console and the group page */
function conHeader(label, k) {
  const dark = effectiveTheme() === "dark", B = (cls, ic, text, fn, f) => h("button", { type: "button", class: "btn " + cls, "aria-label": text, title: text, "data-f": f, on: { click: fn } }, ic, h("span", null, text));
  return h("header", { class: "top" }, h("div", { class: "top-in" }, h("div", { class: "lg" }, brandEl(), h("span", { class: "div", "aria-hidden": "true" }), h("span", { class: "a-sec" }, label)), DEMO_MODE ? h("span", { class: "tag" }, t("demo")) : null, h("span", { class: "sp" }),
    h("button", { type: "button", class: "btn back-b", "data-f": k + "b", on: { click: () => show("dash", true) } }, t("adm_to")),
    h("div", { class: "tic" }, B("lng", aic("globe"), t("lang"), () => $("#btnLang").click(), k + "l"), B("thm", icon(dark ? "sun" : "moon"), t(dark ? "theme_light" : "theme_dark"), () => $("#btnTheme").click(), k + "t"), h("div", { class: "bell menu-w" })), h("div", { class: "me menu-w" })));
}
const conNav = (label, top, items) => h("nav", { class: "adm-n", "aria-label": label }, top, items.map(([text, cur, n, f, fn]) => h("button", { type: "button", "aria-current": cur ? "page" : null, "data-f": f, on: { click: fn } }, h("span", null, text), n == null ? null : h("span", { class: "a-n" }, n))));
/* below 1200px the menu (and the tabs of the settings) is one row that scrolls sideways: a new drawing keeps where
   the row was, and a new section brings its item into view. Call before the box is cleared, run the answer after. */
let NAV_K = "";
const NAV_ROWS = [".adm-n", ".a-stabs"];
function rowShow(n, c) { if (n && c && n.scrollWidth > n.clientWidth + 1) { const nr = n.getBoundingClientRect(), cr = c.getBoundingClientRect(); n.scrollLeft += cr.left - nr.left - (nr.width - cr.width) / 2; } }
function navKeep(box, key) {
  const left = NAV_ROWS.map(q => { const o = box.querySelector(q); return o ? o.scrollLeft : null; }), same = NAV_K === key; NAV_K = key;
  return () => NAV_ROWS.forEach((q, i) => {
    const n = box.querySelector(q); if (!n || n.scrollWidth <= n.clientWidth + 1) return;
    if (same && left[i] != null) n.scrollLeft = left[i]; else rowShow(n, n.querySelector('[aria-current="page"],[aria-current="true"]'));
  });
}
/* a window that gets narrower (a phone turned, a window resized) brings the current items back into view */
let NAV_RZ = 0;
addEventListener("resize", () => { if (NAV_RZ) return; NAV_RZ = requestAnimationFrame(() => { NAV_RZ = 0; const box = document.getElementById("adm"); if (box && box.getClientRects().length) NAV_ROWS.forEach(q => { const n = box.querySelector(q); rowShow(n, n && n.querySelector('[aria-current="page"],[aria-current="true"]')); }); }); });
/* the shown part of a long list: "12개 더 보기" and "전체 보기" (6.3) */
function moreRow(total, shown, more, all, f) {
  if (shown >= total) return null;
  return h("div", { class: "a-morer" }, h("span", { class: "quiet" }, t("shown_n", total, shown)), h("div", { class: "a-acts" }, acBtn("", t("more_n", Math.min(SH_PAGE, total - shown)), more, { "data-f": f + "more" }), acBtn("strong", t("show_all"), all, { "data-f": f + "all" })));
}

/* ---- people ---- */
function admUsers() {
  if (ADM.user) return ADM.d["p:" + ADM.user] ? admUser(ADM.d["p:" + ADM.user]) : h("p", { class: "quiet" }, t("loading"));
  const L = k => t("c_" + k), open = u => admGo("users", { user: u.id }), inv = ADM.d.people.invites, s = ADM.d.settings, all = P(), mgr = u => (u.manages || []).length > 0;
  const q = (ADM.q.users || "").trim().toLowerCase(), list = all.filter(u => (ADM.uf === "all" || (ADM.uf === "admin" ? u.role === "admin" : mgr(u))) && (!q || (u.name + " " + u.email).toLowerCase().includes(q)));
  const nAdm = all.filter(u => u.role === "admin").length, nMgr = all.filter(mgr).length;
  const toInv = () => { const e = $("#admInv"); if (e) { e.scrollIntoView({ block: "start" }); const b = e.querySelector("button"); if (b) b.focus({ preventScroll: true }); } };
  const st = u => { const ok = u.state === "active"; return h("span", { class: "a-sd" + (ok ? (u.has_password ? "" : " off") : " bad") }, h("i", { "aria-hidden": "true" }), t(ok ? (u.has_password ? "u_active" : "u_nopw") : "u_sus")); };
  return [httpHint(), head(t("s_users"), t("u_sub"), inv.length ? acBtn("", t("u_invs_go"), toInv, { "data-f": "invl" }) : null, acBtn("primary", t("u_invite"), inviteDialog, { "data-f": "inv" })),
    s.shared_passwords && s.shared_view_configured ? h("div", { class: "a-note" }, h("span", null, t("sv_on")), linkBtn(t("sv_go"), () => { admGo("set", { setAt: "access" }); })) : null,
    sumStrip([[t("u_n_all"), t("n_ppl", all.length)], [t("role_admin"), t("n_ppl", nAdm)], [t("tm_mgr"), t("n_ppl", nMgr)], [t("u_n_inv"), t("n_inv", inv.length)]]),
    h("div", { class: "a-tb" }, searchBox(ADM.q, "users", t("u_q"), t("u_qL"), () => admRender()), segBox("auF", t("u_qL"), [["all", t("f_all_n", all.length)], ["admin", t("f_adm_n", nAdm)], ["mgr", t("f_mgr_n", nMgr)]], ADM.uf, v => { ADM.uf = v; admRender(); })),
    table([[L("name"), null, "28%"], [L("groups"), null, "22%"], [L("cansee"), null, "12%"], [L("regd"), null, "10%"], [L("state"), null, "10%"], [L("seen"), null, "11%"], ["", "r", "7%"]], list.map(u => h("tr", { class: "go", on: { click: () => open(u) } },
      h("td", null, h("div", { class: "a-pc" }, avBig(u, u.role === "admin"), h("div", null, h("div", { class: "a-pn" }, h("button", { type: "button", class: "nm-b", "data-f": "u:" + u.id, on: { click: e => { e.stopPropagation(); open(u); } } }, u.name), u.role === "admin" ? h("span", { class: "tag a-adm" }, t("role_admin")) : null), h("small", null, u.email)))),
      cell(L("groups"), u.groups.map(groupBy).filter(Boolean).map(g => g.name + ((u.manages || []).includes(g.id) ? " (" + t("tm_mgr") + ")" : "")).join(" · ") || t("none_")), cell(L("cansee"), u.role === "admin" ? t("all_accts") : t("cnt", u.shared_accounts)), cell(L("regd"), u.own_accounts ? t("cnt", u.own_accounts) : t("none_")),
      cell(L("state"), st(u)), cell(L("seen"), ago(u.last_seen_at)), h("td", { class: "r" }, moreBtn(t("more_of", u.name), () => open(u), "um:" + u.id)))), "a-users", q || ADM.uf !== "all" ? t("u_none_q") : t("none_"), 860),
    inv.length ? h("div", { class: "a-blk", id: "admInv" }, h("h2", { class: "a-h2" }, t("u_invs"), h("span", { class: "quiet" }, t("cnt", inv.length))), table([[t("si_mail")], [L("groups")], [L("exp")], ["", "r"]], inv.map(i => h("tr", null,
      h("td", null, i.email, i.role === "admin" ? h("span", { class: "tag a-adm", style: { marginLeft: "8px" } }, t("role_admin")) : null), cell(L("groups"), i.groups.map(groupBy).filter(Boolean).map(g => g.name).join(", ") || t("none_")), cell(L("exp"), i.expired ? h("span", { class: "tag warn" }, t("u_inv_exp")) : t("u_left", Math.ceil((ts(i.expires_at) - Date.now()) / DAY_MS))),
      h("td", { class: "r" }, h("div", { class: "a-ra" }, acBtn("sm", t("u_inv_new"), () => newInviteLink(i), { "data-f": "ir:" + i.id, "aria-label": i.email + ": " + t("u_inv_new") }), acBtn("sm danger", t("u_inv_cancel"), () => admDo(() => api("POST", "invites/" + enc(i.id) + "/delete")), { "data-f": "ic:" + i.id, "aria-label": i.email + ": " + t("u_inv_cancel") }))))), "", "", 640)) : null];
}
const renewInvite = (i, mail) => api("POST", "invites/" + enc(i.id) + "/renew", { send_mail: mail });
const showInvite = (i, link) => { const gs = i.group_names || (i.groups || []).map(groupBy).filter(Boolean).map(g => g.name); return ask(t("u_inv_made"), t("u_inv_made_p", i.email), [i.role !== "admin" && gs.length ? h("p", { class: "tm-into" }, t("tm_inv_into", gs.join(", "))) : null, linkBox(link, i.email, () => renewInvite(i, true))]); };
async function newInviteLink(i) { let r = null; if (await ask(t("u_inv_re_h"), t("u_inv_re_p", i.email), null, t("u_inv_go"), async () => { r = await renewInvite(i, false); })) { admLoad(); showInvite(i, r.link); } }
async function inviteDialog() {
  const m = field("ivM", t("si_mail"), "", { type: "email", autocomplete: "off", autocapitalize: "off" }), gs = new Set(); let role = "user", made = null;
  const seg = h("div", { class: "seg", role: "group", id: "ivR", "aria-label": t("c_role") }), grp = h("div"), draw = () => {
    segBtns(seg, [["user", t("role_user")], ["admin", t("role_admin")]], role, v => { role = v; draw(); });
    clear(grp).append(...(role === "admin" ? [h("p", { class: "quiet", style: { marginTop: "14px" } }, t("u_adminall"))] : G().length ? [h("div", { class: "fld" }, t("c_groups")), h("div", { class: "ckrow a-chips" }, G().map(g => check(h("span", null, g.name), gs.has(g.id), on => (on ? gs.add(g.id) : gs.delete(g.id)), null, "ig:" + g.id)))] : []));
  };
  draw();
  if (await ask(t("u_inv_h"), t(ME.d.mail ? "u_inv_p2" : "u_inv_p"), [m.row, h("div", { class: "fld" }, t("c_role")), seg, grp], t("u_inv_go"), async () => {
    const v = m.i.value.trim(); if (!/^\S+@\S+$/.test(v)) { m.i.focus(); return t("er_invalid_email"); }
    made = await api("POST", "invites", { email: v, role, groups: role === "admin" ? [] : [...gs], send_mail: false });
  })) { admLoad(); showInvite(made.invite, made.link); }
}
function admUser(u) {
  const own = u.own, lock = u.locked, dis = f => ({ disabled: !!lock, "data-f": f }), L = k => t("c_" + k), at = "people/" + enc(u.id), sus = u.state !== "active", adm = u.role === "admin";
  const role = h("select", { class: "sel", disabled: !!lock, "aria-label": t("c_role"), "data-f": "role", on: { change: e => admDo(() => api("PATCH", at, { role: e.target.value })) } }, ["user", "admin"].map(r => h("option", { value: r, selected: u.role === r }, t("role_" + r))));
  const suspend = async () => { if (sus) { admDo(() => api("POST", at + "/resume")); return; } if (await ask(t("u_sus_h", u.name), t("u_sus_p", own.length), null, t("u_suspend"), () => api("POST", at + "/suspend").then(() => null), true)) admDo(async () => null); };
  const del = async () => {
    const ok = await ask(t("u_del_h", u.name), own.length ? t("u_del_p", own.length) : t("u_del_p0"), own.length ? h("div", { class: "ac-pre", style: { marginTop: 0 } }, h("ul", null, own.map(a => h("li", null, provIcon(a.provider), h("span", { class: "nm" }, a.label), h("span", { class: "quiet" }, (live(a.account_id) || {}).email || ""))))) : null, own.length ? t("u_del_yes_n", own.length) : t("u_del_yes"), () => api("POST", at + "/delete", { keep_history: false }).then(() => null), true);
    if (ok) { admGo("users"); loadAccounts(true); }
  };
  const reset = async () => { try { const r = await api("POST", at + "/reset-link", { send_mail: false }); await ask(t("u_reset_h"), t("u_reset_p", u.name), linkBox(r.link, u.email, () => api("POST", at + "/reset-link", { send_mail: true }))); } catch (e) { tell(errText(e)); } };
  const grants = id => (allowed => admDo(() => api("POST", "grants", { person_id: u.id, kind: "account", id, allowed })));
  return [h("button", { type: "button", class: "back-l", "data-f": "back", on: { click: () => admGo("users") } }, icon("left"), t("u_back")),
    head(u.name, u.email, adm || sus ? null : acBtn("primary", t("u_view"), () => lookAs(u.id), { "data-f": "view" }), acBtn("", t(sus ? "u_resume" : "u_suspend"), suspend, dis("sus")), acBtn("danger", t("u_del"), del, dis("udel"))),
    card("a-pad", h("div", { class: "a-rows" }, srow(t("c_role"), null, role), srow(t("c_state"), t("c_seen") + " " + ago(u.last_seen_at), h("span", { class: "a-sd" + (sus ? " bad" : "") }, h("i", { "aria-hidden": "true" }), t(sus ? "u_sus" : "u_active"))),
      srow(t("si_pw"), u.has_password ? null : t("u_nopw_d"), h("button", { type: "button", class: "btn sm", "data-f": "reset", on: { click: reset } }, t("u_reset")))),
      lock ? h("p", { class: "quiet", style: { marginTop: "12px" } }, t(lock === "last_admin" ? "er_last_admin" : "er_self")) : null),
    adm ? card("a-pad", cardHead(t("u_see")), h("p", null, t("u_adminall"))) : [
      card("a-pad", cardHead(t("u_gr_h"), G().length ? t("u_gr_p") : t("u_gr0")), G().length ? h("div", { class: "ckrow a-chips" }, G().map(g => check(h("span", null, g.name), u.groups.includes(g.id), on => admDo(() => api("POST", "groups/" + enc(g.id) + "/people", { person_id: u.id, member: on })), null, "ug:" + g.id))) : null,
        u.groups.length ? [h("h3", { class: "a-h3" }, t("u_mgr_h")), h("p", { class: "quiet a-sm" }, t("u_mgr_p")), h("div", { class: "ckrow a-chips" }, G().filter(g => u.groups.includes(g.id)).map(g => check(h("span", null, g.name), (u.manages || []).includes(g.id), on => admDo(() => api("POST", "groups/" + enc(g.id) + "/managers", { person_id: u.id, manager: on })), null, "um:" + g.id)))] : null),
      card("a-pad", cardHead(t("u_see"), t("cnt", u.shared.length)),
        table([[L("acct"), null, "30%"], [L("weekly"), null, "30%"], [L("why")], ["", "r"]], u.shared.map(a => h("tr", null, acctCell(a), useCell(L("weekly"), a.account_id, "week"), cell(L("why"), whys(a.why)), h("td", { class: "r" }, a.why.some(w => w.direct) ? acBtn("sm", t("u_rm"), () => grants(a.account_id)(false), { "aria-label": a.label + ": " + t("u_rm") }) : null))), "", t("u_see0"), 640),
        pick(t("u_add_pick"), (state.data ? state.data.accounts : []).filter(a => a.shared && !u.shared.some(x => x.account_id === a.account_id)).sort(byName).map(a => [a.account_id, acctName(a) + " (" + provName(a.provider) + ")"]), id => grants(id)(true), "uadd"))],
    own.length ? card("a-pad", cardHead(t("u_own"), t("cnt", own.length)), table([[L("acct"), null, "35%"], [L("weekly"), null, "35%"], [L("state")]], own.map(a => h("tr", null, acctCell(a), useCell(L("weekly"), a.account_id, "week"), cell(L("state"), stateEl(a.account_id)))), "", "", 560)) : null,
    card("a-pad", cardHead(t("u_tok_h")), admTokens(u, h("div", { class: "au-adm" })))];
}
/* a new name; `save` sends it */
async function rename(cur, max, save, after) { const n = field("rnN", t("c_name"), "", { maxlength: max }); n.i.value = cur; if (await ask(t("nm_h"), null, n.row, t("ac_save"), async () => { const v = n.i.value.trim(); if (!v) return t("ac_e_empty"); if (v !== cur) await save(v); return null; })) (after || (() => admDo(async () => null)))(); }

/* ---- groups ---- */
async function newGroup() {
  const n = field("gN", t("g_new"), "", { maxlength: 40, autocomplete: "off", "data-f": "gnew" }); let id = null;
  if (await ask(t("g_new_h"), t("g_p"), n.row, t("g_make"), async () => { const v = n.i.value.trim(); if (!v) { n.i.focus(); return t("ac_e_empty"); } id = (await api("POST", "groups", { name: v })).id; return null; })) { ADM.group = id; await admLoad(); setUrl(); }
}
async function addMembers(g, at) {
  const left = users().filter(u => !g.people.includes(u.id));
  if (!left.length) { tell(t("g_add0")); return; }
  const s = h("select", { class: "sel", id: "gaS", "data-f": "gadd" }, h("option", { value: "" }, t("g_add_pick")), left.map(u => h("option", { value: u.id }, u.name + " (" + u.email + ")" + (u.state === "active" ? "" : ", " + t("u_sus")))));
  if (await ask(t("g_add_h", g.name), null, [h("label", { class: "fld", for: "gaS" }, t("g_add_pick")), s], t("u_add"), async () => { if (!s.value) { s.focus(); return t("g_add_pick"); } await api("POST", at + "/people", { person_id: s.value, member: true }); return null; })) admDo(async () => null);
}
function admGroups() {
  const g = groupBy(ADM.group) || G()[0], at = g && "groups/" + enc(g.id);
  const mgrs = x => P().filter(u => (x.managers || []).includes(u.id)).map(u => u.name), own = (g && g.accounts) || [];
  if (!g) return [head(t("s_groups"), t("g_p"), acBtn("primary", t("g_make2"), newGroup, { "data-f": "gmake" })), card("a-pad", h("p", { class: "quiet" }, t("g_none")))];
  const members = P().filter(u => g.people.includes(u.id)), pickable = S().filter(a => a.group !== g.id), on = pickable.filter(a => g.items.some(x => x.id === a.id));
  const setAll = v => admDo(async () => { for (const a of pickable) if (g.items.some(x => x.id === a.id) !== v) await api("POST", at + "/items", { kind: a.kind, id: a.id, member: v }); });
  const L = k => t("c_" + k);
  return [head(t("s_groups"), t("g_p"), acBtn("primary", t("g_make2"), newGroup, { "data-f": "gmake" })),
    h("div", { class: "a-gsplit" }, h("div", { class: "a-gl" }, G().map(x => h("button", { type: "button", class: "a-gcard", "aria-current": x === g ? "true" : null, "data-f": "g:" + x.id, on: { click: () => { ADM.group = x.id; admRender(); setUrl(); } } }, h("b", null, x.name), h("small", null, t("g_cnt", x.people.length, x.items.length + (x.accounts || []).length) + (mgrs(x).length ? " · " + t("g_mgrs", mgrs(x).join(", ")) : ""))))),
      h("div", { class: "a-gr" },
        card("a-pad a-gp", h("div", { class: "a-gh" }, h("h2", null, g.name), h("span", { class: "a-gs" }, t("g_sub", g.people.length, g.items.length + own.length)), h("span", { class: "sp" }), acBtn("sm", t("g_ren"), () => rename(g.name, 40, v => api("PATCH", at, { name: v })), { "data-f": "gren", "aria-label": g.name + ": " + t("g_ren") }), acBtn("sm danger", t("g_del"), async () => { if (await ask(t("g_del_h", g.name), t("g_del_p"), null, t("g_del"), () => api("POST", at + "/delete").then(() => null), true)) { ADM.group = null; admDo(async () => null); } }, { "data-f": "gdel", "aria-label": g.name + ": " + t("g_del") })),
          h("div", { class: "a-gsub" }, h("h3", null, t("g_people")), users().length ? acBtn("sm", t("g_add_p"), () => addMembers(g, at), { "data-f": "gaddp", "aria-label": t("g_add_h", g.name) }) : null),
          users().length || members.length ? table([[L("name"), null, "50%"], [L("role"), null, "34%"], ["", "r"]], members.map(u => h("tr", null,
            h("td", null, h("div", { class: "a-pc" }, avBig(u), h("div", null, h("div", { class: "a-pn" }, h("b", null, u.name), u.state === "active" ? null : h("span", { class: "tag warn" }, t("u_sus"))), h("small", null, u.email)))),
            h("td", null, u.role === "admin" ? h("span", { class: "quiet" }, t("role_admin")) : h("span", { class: "a-tgl" }, tgl((g.managers || []).includes(u.id), u.name + ": " + t("tm_mgr"), v => admDo(() => api("POST", at + "/managers", { person_id: u.id, manager: v })), "gm:" + u.id), h("span", null, t("tm_mgr")))),
            h("td", { class: "r" }, acBtn("sm", t("g_out"), () => admDo(() => api("POST", at + "/people", { person_id: u.id, member: false })), { "data-f": "gp:" + u.id, "aria-label": t("g_out_a", u.name) })))), "", t("g_nomember"), 520) : h("p", { class: "quiet" }, t("g_nobody")),
          h("p", { class: "quiet a-sm" }, t("g_mgr_p"))),
        card("a-pad a-gp", h("div", { class: "a-gsub" }, h("div", null, h("h3", null, t("g_vis")), h("small", { class: "quiet" }, t("g_vis_n", on.length, own.length))), pickable.length ? acBtn("sm", t(on.length ? "g_clear" : "sel_all"), () => setAll(!on.length), { "data-f": "gall" }) : null),
          own.length ? [h("div", { class: "a-lbl" }, t("g_own")), h("div", { class: "a-chips" }, own.map(id => { const a = S().find(x => x.id === id); return h("span", { class: "a-chip0" }, a ? [provIcon(a.provider), a.label || id] : id); }))] : null,
          pickable.length ? h("div", { class: "a-chips" }, pickable.map(a => { const og = a.group && groupBy(a.group), la = live(a.id); return h("label", { class: "a-chk", title: [og ? t("own_group", og.name) : "", la ? planText(la) : ""].filter(Boolean).join(" · ") || null }, h("input", { type: "checkbox", checked: g.items.some(x => x.id === a.id), "data-f": "gi:" + a.id, on: { change: e => admDo(() => api("POST", at + "/items", { kind: a.kind, id: a.id, member: e.target.checked })) } }), provIcon(a.provider), h("span", null, a.label || a.id), og ? h("small", null, og.name) : null); })) : h("p", { class: "quiet" }, t("g_noacct")))))];
}

/* ---- accounts ---- */
/* what is wrong with the collector as a whole */
function collectorNotes(D) {
  const out = [], name = id => { const m = D.accounts.find(x => x.account_id === id); return m ? acName(m) : id; }, two = D.other_senders || [], box = (...k) => out.push(h("div", { class: "a-note bad", role: "status" }, h("div", null, k)));
  if (D.collector === "offline" && D.accounts.length) box(t("ac_col_off"));
  if (two.length) box(t("ac_other", two.slice(0, 5).map(name).join(", ") + (two.length > 5 ? " +" + (two.length - 5) : "")), h("code", null, "docker compose up -d --remove-orphans"));
  if (D.two_supervisors) box(t("ac_two")); return out;
}
async function admBackup() { if (AC.busy) return; ADM.noteBad = false; ADM.note = t("ac_backup_run"); admRender(); await acBackup(); ADM.note = AC.msg; ADM.noteBad = AC.bad; AC.msg = ""; admRender(); }
const askDelete = (m, owner) => { AC.del = { account_id: m.account_id, provider: m.provider, label: m.label, owner }; openAccounts("del", "shared"); };
/* Change what accounts are: shared, or one person's. No new login is needed. */
async function kindDialog(list) {
  let left = list.map(a => ({ id: a.account_id || a.id, name: a.label || a.account_id || a.id, provider: a.provider, owner: a.owner || null, group: a.group ? a.group.id || a.group : null })), done = 0;
  if (!ADM.d.people || !ADM.d.groups) { try { await admNeed(["people", "groups"]); } catch (e) { tell(errText(e)); return; } }
  const one = left.length === 1 ? left[0] : null, from = one && one.owner, me = ME.person.id, people = P().filter(p => p.state === "active" && !(from && p.id === from.id)).sort((x, y) => (y.id === me) - (x.id === me) || x.name.localeCompare(y.name));
  const GS = G(), gNow = one && !from ? one.group : null;
  let to = from || gNow ? "shared" : "person";
  const sel = h("select", { class: "sel", "aria-label": t("kd_who"), "data-f": "kdw", on: { change: () => draw() } }, h("option", { value: "" }, t("kd_who")), people.map(p => h("option", { value: p.id }, p.name + (p.id === me ? " (" + t("us_me") + ")" : "")))), say = h("div", { class: "kd-s" }), who = h("div", { style: { margin: "8px 0 0 28px" } }, sel);
  const gsel = h("select", { class: "sel", "aria-label": t("kd_grp"), "data-f": "kdg", on: { change: () => draw() } }, h("option", { value: "" }, t("kd_grp")), GS.filter(g => g.id !== gNow).map(g => h("option", { value: g.id }, g.name))), grp = h("div", { style: { margin: "8px 0 0 28px" } }, gsel);
  /* "shared" = the whole installation's; already that (shared and in no group) is not offered */
  const opt = (v, k) => h("label", { class: "opt" }, h("input", { type: "radio", name: "kd", checked: to === v, disabled: (v === "shared" && !left.some(a => a.owner || a.group)) || (v === "group" && !GS.filter(g => g.id !== gNow).length), "data-f": "kd" + v, on: { change: () => { to = v; draw(); if (v === "person") sel.focus(); if (v === "group") gsel.focus(); } } }), h("span", null, t(k)));
  const draw = () => {
    who.hidden = to !== "person"; grp.hidden = to !== "group"; const p = people.find(x => x.id === sel.value), g = GS.find(x => x.id === gsel.value), n = from ? from.name : "";
    addKids(clear(say), [h("p", null, to === "shared" ? t("kd_to_shared") : to === "group" ? (g ? t("kd_to_group", g.name) : t("kd_to_anyg")) : p ? t(p.id === me ? "kd_to_me" : "kd_to_person", p.name) : t("kd_to_any")), from ? h("p", { class: "strong" }, t("kd_from", n)) : null, h("p", { class: "quiet" }, t(from ? "kd_keep_p" : to === "person" ? "kd_keep" : "kd_keep_g"))]);
  };
  draw();
  const kids = [one ? null : h("div", { class: "ac-pre", style: { marginTop: 0 } }, h("ul", null, left.map(a => h("li", null, provIcon(a.provider), h("span", { class: "nm" }, a.name))))), opt("shared", "k_shared_all"), opt("group", "k_group_pick"), grp, opt("person", "kd_person"), who, say];
  const ok = await ask(one ? t("kd_h", one.name) : t("kd_hn", left.length), null, kids, t("kd_go"), async () => {
    if (to === "person" && !sel.value) { sel.focus(); return t("kd_need"); }
    if (to === "group" && !gsel.value) { gsel.focus(); return t("kd_need_g"); }
    const bad = []; for (const a of left.slice()) try { await api("POST", "manage/accounts/" + enc(a.id) + "/owner", to === "person" ? { owner: sel.value } : to === "group" ? { owner: null, group: gsel.value } : { owner: null }); left = left.filter(x => x !== a); done++; } catch (e) { bad.push(a.name + ": " + errText(e)); if (e.status === 401 || !e.status) break; }
    return bad.length ? (done ? t("kd_some", done) + " " : "") + bad.join(" ") : null;
  });
  if (!ok && !done) return; if (ok) ADM.sel = null; ADM.item = null; WHO.at = 0;
  if (UI.screen === "admin") { setUrl(); admDo(async () => null); } else loadAccounts(true);
}
const endSharing = a => ask(t("sr_end_h", acctName(a)), t("sr_end_p", a.owner.name), null, t("sr_end"), () => api("POST", "manage/accounts/" + enc(a.account_id) + "/share", { all: false, groups: [] }).then(() => null), true).then(ok => { if (ok) admDo(async () => null); });
const pauseBtn = (id, on, name) => acBtn("sm", t(on ? "ac_pause" : "ac_resume"), () => admDo(() => api("PATCH", "manage/accounts/" + enc(id), { enabled: !on })), { "data-f": "ipau:" + id, "aria-label": t("ac_of", name, t(on ? "ac_pause" : "ac_resume")) });
const spentOf = la => !!(la && la.week && effUsed(la.week, Date.now()) >= 100);
function admShared() {
  const L = k => t("c_" + k), D = ADM.d.manage, leaving = D.accounts.filter(m => m.deleting && !m.owner_id), sel = ADM.sel || (ADM.sel = new Set()), all = S();
  const inG = (a, gid) => a.group === gid || a.groups.includes(gid), q = (ADM.q.shared || "").trim().toLowerCase();
  if (ADM.gf !== "all" && !groupBy(ADM.gf)) ADM.gf = "all";
  const list = all.filter(a => { const la = live(a.id); return (ADM.gf === "all" || inG(a, ADM.gf)) && (ADM.sf === "all" || (ADM.sf === "use" ? la && la.use && la.use.length : spentOf(la))) && (!q || (a.label || a.id).toLowerCase().includes(q)); });
  const oi = ADM.item ? list.findIndex(a => a.id === ADM.item) : -1; if (oi >= ADM.show) ADM.show = oi + 1;
  const shown = list.slice(0, ADM.show), nUse = all.filter(a => { const la = live(a.id); return la && la.use && la.use.length; }).length, nSpent = all.filter(a => spentOf(live(a.id))).length, nErr = all.filter(a => { const la = live(a.id), p = la && problemOf(la); return p && p !== "new"; }).length;
  const rows = shown.map(a => {
    const id = a.id, open = ADM.item === id, name = a.label || id, la = live(id), p = la && problemOf(la), direct = a.people.filter(u => a.direct.includes(u.id)), gs = a.groups.map(groupBy).filter(Boolean);
    const flip = () => { ADM.item = open ? null : id; ADM.dirty = false; ADM.said = ""; admRender(); setUrl(); }, tick = e => { e.stopPropagation(); sel.has(id) ? sel.delete(id) : sel.add(id); admRender(); };
    const og = a.group && groupBy(a.group), who = gs.length || a.people.length ? (gs.map(g => g.name).concat(direct.map(u => u.name)).join(", ") || t("why_direct")) + " · " + t("who_n", a.people.length) : h("span", { class: "quiet" }, t("who_none"));
    const tr = h("tr", { class: "go" + (open ? " open" : "") + (sel.has(id) ? " a-picked" : ""), on: { click: flip } }, h("td", { class: "a-cbx" }, h("input", { type: "checkbox", checked: sel.has(id), "aria-label": t("sel_one", name), "data-f": "sel:" + id, on: { click: e => e.stopPropagation(), change: tick } })),
      acctCell(Object.assign({}, a, { tag: og ? t("own_group", og.name) : null }), h("button", { type: "button", class: "nm-b", "aria-expanded": String(open), "data-f": "i:" + id, on: { click: e => { e.stopPropagation(); flip(); } } }, name)), useCell(L("weekly"), id, "week"), cell(L("cols"), stateEl(id)),
      cell(L("use"), la && la.use && la.use.length ? useEl(la, true) : h("span", { class: "quiet" }, t("use_none"))), cell(L("vis"), h("span", { class: "a-s13" }, who)), h("td", { class: "r" }, moreBtn(t("more_of", name), flip, "im:" + id)));
    if (!open) return tr;
    const grant = (pid, allowed) => admDo(() => api("POST", "grants", { person_id: pid, kind: a.kind, id, allowed })), login = la && (p === "auth" || p === "new") ? loginBtn(la) : null;
    return [tr, h("tr", { class: "open2" }, h("td", { class: "pan", colspan: 7 }, h("div", { class: "cols" },
      h("div", null, h("h4", null, t("sh_people")), h("ul", { class: "plist" }, a.people.map(u => h("li", null, linkBtn(u.name, () => admGo("users", { user: u.id })), h("small", null, whys(u.why))))), h("p", { class: "quiet a-sm" }, t("sh_admins"))),
      h("div", null, h("h4", null, t("sh_allow")), G().filter(g => g.id !== a.group).length ? h("div", { class: "ckrow a-chips" }, G().filter(g => g.id !== a.group).map(g => check(h("span", null, g.name), a.groups.includes(g.id), on => admDo(() => api("POST", "groups/" + enc(g.id) + "/items", { kind: a.kind, id, member: on })), null, "ig:" + g.id))) : h("p", { class: "quiet" }, t("u_gr0")),
        h("h4", null, t("sh_direct")), direct.map(u => h("div", { class: "ck" }, h("span", null, u.name), h("small", null, acBtn("sm", t("u_rm"), () => grant(u.id, false), { "aria-label": u.name + ": " + t("u_rm") })))), pick(t("sh_pick"), users().filter(u => !a.people.some(x => x.id === u.id)).map(u => [u.id, u.name]), x => grant(x, true), "iadd"))),
      useAdmin(a, la), h("div", null, h("h4", null, t("nf_acct")), noticeItem("i" + id, a.notices, ADM.d.plan.plan, t("nf_def"), b => admDo(() => api("PUT", "notices/shared/accounts/" + enc(id), b)))),
      h("div", { class: "acts" }, login, acBtn("sm", t("ac_rename"), () => rename(name, 64, v => api("PATCH", "manage/accounts/" + enc(id), { label: v })), { "data-f": "iren" }), pauseBtn(id, a.enabled, name), acBtn("sm", t("kd_btn"), () => kindDialog([a]), { "data-f": "ikind" }), acBtn("sm danger", t("ac_del"), () => askDelete({ account_id: id, provider: a.provider, label: name }), { "data-f": "idel" }))))];
  });
  const chosen = all.filter(a => sel.has(a.id)), many = fn => admDo(async () => { for (const a of chosen) await fn(a); });
  const bar = chosen.length ? h("div", { class: "a-selbar" }, h("b", { role: "status" }, t("sel_n", chosen.length)), acBtn("sm", t(chosen.length === all.length ? "sel_none" : "sel_all"), () => { ADM.sel = new Set(chosen.length === all.length ? [] : all.map(a => a.id)); admRender(); }, { "data-f": "selall" }),
    acBtn("sm primary", t("kd_btn"), () => kindDialog(chosen), { "data-f": "selkind" }), acBtn("sm", t("sel_pause"), () => many(a => a.enabled ? api("PATCH", "manage/accounts/" + enc(a.id), { enabled: false }) : null), { "data-f": "selpau" }), acBtn("sm", t("sel_resume"), () => many(a => a.enabled ? null : api("PATCH", "manage/accounts/" + enc(a.id), { enabled: true })), { "data-f": "selres" }), h("span", { class: "sp" }), acBtn("sm plain", t("sel_clear"), () => { ADM.sel = null; admRender(); focusF("q-shared"); }, { "data-f": "seloff" })) : null;
  const gCnt = gid => all.filter(a => inG(a, gid)).length;
  return [head(t("s_shared"), t("sh_p"), acBtn("", t("ac_backup"), admBackup, { title: t("ac_backup_t"), "data-f": "bak" }), acBtn("primary", t("sh_add"), () => openAccounts("add", "shared"), { "data-f": "iadd0" })), ADM.note ? h("div", { class: "a-note" + (ADM.noteBad ? " bad" : ""), role: "status" }, ADM.note) : null, collectorNotes(D),
    sumStrip([[t("s_shared"), t("cnt", all.length)], [t("sh_n_use"), t("cnt", nUse)], [t("sh_n_spent"), t("cnt", nSpent)], [t("sh_n_err"), t("cnt", nErr), nErr > 0]]),
    h("div", { class: "a-tb" }, searchBox(ADM.q, "shared", t("sh_q"), t("sh_qL"), () => { ADM.show = SH_PAGE; admRender(); }), G().length ? segBox("shG", t("c_vis"), [["all", t("f_all_n", all.length)]].concat(G().map(g => [g.id, g.name + " " + gCnt(g.id)])), ADM.gf, v => { ADM.gf = v; ADM.show = SH_PAGE; admRender(); }) : null,
      segBox("shS", t("c_state"), [["all", t("f_state_all")], ["use", t("us_h")], ["spent", t("spent")]], ADM.sf, v => { ADM.sf = v; ADM.show = SH_PAGE; admRender(); }), h("span", { class: "sp" }), chosen.length ? null : h("span", { class: "quiet a-s13" }, t("sel_hint"))), bar,
    table([["", "a-cbx", "4%"], [L("acct"), null, "22%"], [L("weekly"), null, "26%"], [L("cols"), null, "11%"], [L("use"), null, "15%"], [L("vis"), null, "14%"], ["", "r", "8%"]], rows.concat(ADM.show >= list.length ? leaving.map(m => h("tr", null, h("td"), acctCell(m), h("td"), cell(L("cols"), stateEl(m.account_id)), h("td"), h("td"), h("td"))) : []), "a-shared", q || ADM.gf !== "all" || ADM.sf !== "all" ? t("sh_empty_q") : t("ac_zero_a"), 860),
    moreRow(list.length, shown.length, () => { ADM.show += SH_PAGE; admRender(); focusF("shmore"); }, () => { ADM.show = Infinity; admRender(); }, "sh"), removedShared()];
}
/* deleted accounts whose history was kept: these people still see the past weeks */
function removedShared() {
  const L = (ADM.d.shared.removed || []).filter(a => a.groups.length || a.direct.length), name = id => (P().find(u => u.id === id) || {}).name || id; if (!L.length) return null;
  const off = a => admDo(() => Promise.all(a.groups.map(g => api("POST", "groups/" + enc(g) + "/items", { kind: a.kind, id: a.id, member: false })).concat(a.direct.map(p => api("POST", "grants", { person_id: p, kind: a.kind, id: a.id, allowed: false })))));
  return h("div", { class: "a-blk" }, h("h2", { class: "a-h2" }, t("rm_h")), h("p", { class: "quiet" }, t("rm_p")), table([[t("c_acct")], [t("rm_who")], ["", "r"]], L.map(a => h("tr", null, acctCell(a), cell(t("rm_who"), a.groups.map(groupBy).filter(Boolean).map(g => g.name).concat(a.direct.map(name)).join(", ")), h("td", { class: "r" }, acBtn("sm", t("u_rm"), () => off(a), { "data-f": "rm:" + a.id, "aria-label": (a.label || a.id) + ": " + t("u_rm") })))), "", "", 560));
}
/* in the detail of one team account: who is on, the mark on or off, the default or its own times */
function useAdmin(a, la) {
  const on = a.use.enabled, own = a.use.own_times, put = b => api("PATCH", "shared/use", Object.assign({ kind: a.kind, id: a.id }, b));
  return h("div", null, h("h4", null, t("se_acc")), on && la && la.use && la.use.length ? h("ul", { class: "plist" }, la.use.map(x => h("li", null, h("span", { class: "a-pc" }, avEl({ id: x.id, name: x.name }), h("b", null, x.name)), h("small", null, useLine(x), " ", acBtn("sm", t("us_off"), useClick("stop", a.id, x.id), { "aria-label": t("us_offn", x.name) }))))) : null,
    h("div", { class: "ckrow" }, check(h("span", null, t("se_use")), on, v => admDo(() => put({ enabled: v })), null, "uon"), on ? check(h("span", null, t("se_def"), own ? null : " (" + t("se_defv", ...timesText(a.use.times)) + ")"), !own, v => { ADM.said = ""; ADM.dirty = false; admDo(() => put({ times: v ? null : a.use.times })); }, null, "udef") : null),
    on && own ? h("div", { style: { marginTop: "8px" } }, useForm(a.use.times, v => put({ times: v }))) : null);
}
/* a number and its unit in one 132px box (6.4) */
function unitBox(f, label, v, unit, o) {
  const i = h("input", Object.assign({ class: "in", type: "number", inputmode: "numeric", value: v == null ? "" : v, "aria-label": label, "data-f": f, id: "u-" + f }, o));
  return { i, el: h("span", { class: "unit" }, i, h("span", { "aria-hidden": "true" }, unit)) };
}
/* a time in minutes, shown in hours when it is whole hours; the unit can be switched */
function timeBox(f, label, min) {
  const hrs = min % 60 === 0, i = h("input", { class: "in", type: "number", inputmode: "decimal", min: 0, step: "any", value: hrs ? min / 60 : min, "aria-label": label, "data-f": f, id: "u-" + f });
  const s = h("select", { class: "a-uu", "aria-label": label + ": " + t("s_unit"), "data-f": f + "u" }, h("option", { value: "60", selected: hrs }, t("se_hu")), h("option", { value: "1", selected: !hrs }, t("se_mu")));
  s.addEventListener("change", () => { const n = Number(i.value); if (i.value !== "" && Number.isFinite(n)) i.value = s.value === "60" ? String(+(n / 60).toFixed(2)) : String(Math.round(n * 60)); });
  return { i, s, get: () => { const n = Number(i.value); return i.value === "" || !Number.isFinite(n) ? NaN : Math.round(n * Number(s.value)); }, el: h("span", { class: "unit a-tu" }, i, s) };
}
/* one line of a settings card: label and hint at the left, the control at the right edge */
const srow = (label, hint, ctl, forId, wide) => h("div", { class: "a-sr" + (wide ? " a-col" : "") }, h("div", { class: "a-srl" }, forId ? h("label", { for: forId }, label) : h("span", null, label), hint ? h("small", null, hint) : null), h("div", { class: "a-src" + (wide ? " a-wide" : "") }, ctl));
/* the "in use" times: three times and "no limit" */
function useRows(c, o) {
  const k = o.k || "", A = timeBox(k + "se_on", t("se_on"), c.auto_off_min), B = timeBox(k + "se_ext", t("se_ext"), c.extend_min), C = timeBox(k + "se_max", t("se_max"), c.max_min == null ? 720 : c.max_min);
  let nolim = c.max_min == null; const lock = () => { C.i.disabled = C.s.disabled = nolim; };
  const sw = tgl(nolim, t("se_nolim_l"), (v, b) => { nolim = v; b.setAttribute("aria-checked", String(v)); ADM.dirty = true; lock(); }, k + "seno"); lock();
  const read = () => {
    const v = { auto_off_min: A.get(), extend_min: B.get(), max_min: nolim ? null : C.get() }, name = { auto_off_min: "se_on", extend_min: "se_ext", max_min: "se_max" };
    for (const x in v) if (v[x] !== null && !(v[x] >= 10 && v[x] <= 1440)) return [null, t("se_lim", t(name[x]))];
    if (v.max_min != null) for (const x of ["auto_off_min", "extend_min"]) if (v[x] > v.max_min) return [null, t("se_over", t(name[x]))];
    return [v];
  };
  return { rows: [srow(t("se_on"), t("se_on_d"), A.el, A.i.id), srow(t("se_ext"), t("se_ext_d"), B.el, B.i.id), srow(t("se_max"), t("se_max_d"), C.el, C.i.id), srow(t("se_nolim_l"), null, sw)], read };
}
/* the footer of a card with its save button and what happened */
function saveFoot(k, go) {
  const msg = h("span", { role: "status", class: "quiet" }, ADM.saidAt === k ? ADM.said : ""), b = acBtn("", t("ac_save"), async () => { b.disabled = true; msg.className = "quiet"; msg.textContent = ""; const e = await go(); b.disabled = false; if (e) { msg.className = "err"; msg.textContent = e; } }, { "data-f": "ssave-" + k });
  return h("div", { class: "a-sf" }, msg, b);
}
/* times of the "in use" mark for one account */
function useForm(c, save) {
  const U = useRows(c, { k: "a" });
  const go = async () => { const [v, bad] = U.read(); if (bad) return bad; try { await save(v); } catch (e) { return errText(e); } saved("use"); admLoad(); loadAccounts(true); return null; };
  return h("div", { class: "a-uf", on: { input: () => { ADM.dirty = true; } } }, h("div", { class: "a-rows" }, U.rows), h("p", { class: "quiet a-sm" }, t("se_when")), saveFoot("use", go));
}
function saved(where) { ADM.dirty = false; ADM.said = t("se_saved"); ADM.saidAt = where; }
function admUacc() {
  const L = k => t("c_" + k), A = (state.data ? state.data.accounts : []).filter(a => a.owner).sort((x, y) => x.owner.name.localeCompare(y.owner.name) || byName(x, y));
  const owners = new Set(A.map(a => a.owner.id)).size, nErr = A.filter(a => { const p = problemOf(a); return p && p !== "new"; }).length, nPause = A.filter(a => isPaused(a)).length;
  return [head(t("s_uacc"), t("ua_p")), collectorNotes(ADM.d.manage), sumStrip([[t("s_uacc"), t("cnt", A.length)], [t("c_owner"), t("n_ppl", owners)], [t("sh_n_err"), t("cnt", nErr), nErr > 0], [t("g_paused"), t("cnt", nPause)]]),
    table([[L("acct"), null, "15%"], [L("owner"), null, "11%"], [L("five"), null, "16%"], [L("weekly"), null, "16%"], [L("state"), null, "9%"], [L("check"), null, "9%"], ["", "r", "24%"]], A.map(a => h("tr", null, acctCell(a),
      cell(L("owner"), h("div", { class: "a-pc" }, avBig({ id: a.owner.id, name: a.owner.name }), h("div", null, linkBtn(a.owner.name, () => admGo("users", { user: a.owner.id })), a.sharing && (a.sharing.all || a.sharing.groups.length) ? h("small", null, shareText(a.sharing) + " ", h("button", { type: "button", class: "link", "data-f": "srx:" + a.account_id, "aria-label": t("ac_of", acctName(a), t("sr_end")), on: { click: () => endSharing(a) } }, t("sr_end"))) : null))),
      useCell(L("five"), a.account_id, "five"), useCell(L("weekly"), a.account_id, "week"), cell(L("state"), stateEl(a.account_id)), cell(L("check"), h("span", { class: "num a-s13" }, a.okMs ? fmtAgo(Date.now() - a.okMs) : t("m_never"))),
      h("td", { class: "r" }, h("div", { class: "a-ra" }, pauseBtn(a.account_id, a.enabled, acctName(a)), acBtn("sm", t("kd_btn"), () => kindDialog([a]), { "data-f": "ukind:" + a.account_id, "aria-label": t("ac_of", acctName(a), t("kd_btn")) }), acBtn("sm danger", t("ac_del"), () => askDelete(a, a.owner.name), { "data-f": "udel:" + a.account_id, "aria-label": t("ac_of", acctName(a), t("ac_del")) }))))), "a-uacc", t("ua_none"), 1000)];
}

/* ---- monitor links ---- */
function admMon() {
  const L = k => t("c_" + k), nm = h("input", { class: "in", id: "mnN", placeholder: t("m_ph"), maxlength: 40, "data-f": "mnew", autocomplete: "off" }), msg = h("div", { class: "err", role: "alert" });
  if (ADM.msc && !groupBy(ADM.msc)) ADM.msc = "";
  const given = r => ask(r.monitor.name, t("m_once"), [linkBox(r.link), h("p", { style: { marginTop: "12px" } }, h("a", { class: "btn", href: r.link.path, target: "_blank", rel: "noopener" }, icon("ext"), t("m_open")))]);
  const make = async () => { const v = nm.value.trim(); if (!v) { nm.focus(); return; } try { const sc = ADM.msc, r = await api("POST", "monitors", sc ? { name: v, scope: "groups", groups: [sc] } : { name: v, scope: "all" }); nm.value = ""; nm.blur(); admLoad(); given(r); } catch (e) { msg.textContent = errText(e); } };
  nm.addEventListener("keydown", e => { if (e.key === "Enter" && !e.isComposing) make(); });
  const scope = m => (m.scope === "all" ? t("m_all") : m.groups.map(groupBy).filter(Boolean).map(g => t("m_gr", g.name)).join(", ") || t("none_"));
  const M = ADM.d.monitors.monitors;
  return [head(t("s_mon"), t("m_p2")), h("div", { class: "a-note warn", role: "note" }, aic("shield"), h("span", null, t("m_warn"))),
    card("a-pad", h("h2", { class: "a-h2" }, t("m_new")), h("div", { class: "a-mform" }, h("div", { class: "a-mfn" }, h("label", { for: "mnN" }, t("m_name")), nm),
      h("div", { class: "a-mfs" }, h("span", null, t("c_scope")), segBox("msc", t("c_scope"), [["", t("m_all")]].concat(G().map(g => [g.id, t("m_gr", g.name)])), ADM.msc, v => { ADM.msc = v; admRender(); })), acBtn("primary", t("m_go"), make, { "data-f": "mgo" })), msg),
    table([[L("name"), null, "24%"], [L("scope"), null, "24%"], [L("made"), null, "16%"], [L("used"), null, "16%"], ["", "r", "20%"]], M.map(m => h("tr", null, h("td", null, h("b", null, m.name)), cell(L("scope"), scope(m), h("span", { class: "quiet" }, " · " + t("m_cnt", m.accounts))), cell(L("made"), fmtDay(ts(m.created_at))), cell(L("used"), ago(m.used_at)),
      h("td", { class: "r" }, h("div", { class: "a-ra" }, acBtn("sm", t("u_inv_new"), async () => { let r = null; if (await ask(t("m_re_h", m.name), t("m_re_p"), null, t("m_go"), async () => { r = await api("POST", "monitors/" + enc(m.id) + "/renew"); })) { admLoad(); given(r); } }, { "data-f": "mr:" + m.id, "aria-label": m.name + ": " + t("u_inv_new") }), acBtn("sm danger", t("m_rev"), async () => { if (await ask(t("m_rev_h", m.name), t("m_rev_p"), null, t("m_rev"), () => api("POST", "monitors/" + enc(m.id) + "/delete").then(() => null), true)) admLoad(); }, { "data-f": "mx:" + m.id, "aria-label": m.name + ": " + t("m_rev") }))))), "a-mon", h("div", { class: "a-emp" }, h("b", null, t("m_none")), h("span", null, t("m_none_p"))), 820)];
}

/* ---- notices for team accounts ---- */
const sharedPlan = () => ({ id: "sh", shared: true, plan: ADM.d.plan.plan, channels: ADM.d.plan.channels, mail: ADM.d.plan.mail_available, save: fn => { fn(); admRender(); putPlan("/api/v1/notices/shared", () => ADM.d.plan.plan, r => { ADM.d.plan = r; admRender(true); }, admLoad); } });
function admNotify() {
  const D = ADM.d.plan, diff = D.accounts.filter(a => a.off || a.windows);
  const o = { url: "/api/v1/notices/shared", shared: true, edit: ADM.chan, setEdit: v => { ADM.chan = v; ADM.dirty = false; if (v) admRender(); }, reload: () => { ADM.dirty = false; return admLoad(); }, dirty: () => { ADM.dirty = true; } };
  const icons = ADM.d.settings.icon_base !== "";
  return [head(t("s_notify"), t("n_top") + " " + t("n_now")), h("div", { class: "a-nfw" }, noticeForm(sharedPlan())), diff.length ? h("p", { class: "quiet" }, t("nf_diff", diff.map(a => a.label).join(", "))) : null,
    card("a-pad", cardHead(t("n_ch"), t("n_chp"), ADM.chan === "new" ? null : acBtn("", t("n_addsp"), () => { o.setEdit("new"); const i = $("#chNnew"); if (i) i.focus(); }, { "data-f": "spadd" })),
      h("div", { class: "chs a-chs" }, D.channels.map(c => chanBox(c, o)), ADM.chan === "new" ? chanBox(null, o) : null, mailBox())),
    card("a-pad", cardHead(t("n_ex"), t("n_ex_p"), h("span", { class: "a-tgl" }, iconSwitch(), h("span", null, t("n_icons")))), h("div", { class: "gcs a-gcs" }, chatMsg(example(1)), chatMsg(example(2))), h("p", { class: "quiet a-sm" }, t("ic_p")), icons ? iconFold() : null)];
}
/* where Google Chat gets the icons from: null = the built-in place, "" = none */
const iconSwitch = () => tgl(ADM.d.settings.icon_base !== "", t("ic_on"), v => admDo(() => api("PATCH", "settings", { icon_base: v ? null : "" })), "icon");
function iconFold() {
  const s = ADM.d.settings, i = h("input", { class: "in", type: "url", id: "icB", value: s.icon_base || "", placeholder: s.icon_base_default, autocomplete: "off", spellcheck: "false", "data-f": "set-icon_base" }), msg = h("span", { role: "status", class: "quiet" }, ADM.saidAt === "icon_base" ? ADM.said : "");
  const go = async () => { try { ADM.d.settings = await api("PATCH", "settings", { icon_base: i.value.trim() || null }); } catch (e) { msg.className = "err"; msg.textContent = errText(e); return; } saved("icon_base"); admLoad(); };
  i.addEventListener("input", () => { ADM.dirty = true; msg.textContent = ""; }); i.addEventListener("keydown", e => { if (e.key === "Enter") go(); });
  return nfFold("icbase", t("ic_more"), h("div", { class: "a-rows" }, srow(t("ic_h"), t("ic_d"), [i, h("div", { class: "a-sf0" }, msg, acBtn("sm", t("ac_save"), go, { "data-f": "save-icon_base" }))], "icB", true)));
}
const SEC = { starttls: ["STARTTLS", "587"], tls: ["TLS", "465"], none: [null, "25"] }, secName = k => SEC[k][0] || t("n_none");
/* the mail server: for notices by mail and for sending links */
function mailBox() {
  const c = ADM.d.settings.smtp, edit = !c || ADM.chan === "mail", say = h("div", { class: "err", role: "alert" }), box = h("section", { class: "box", "aria-label": t("n_mail") }, h("div", { class: "chh" }, h("h4", null, t("n_mail")), h("span", { class: "tag" }, t("n_mail_t"))), h("p", { class: "quiet" }, t("n_mail_d")));
  const put = b => api("PATCH", "settings", b).then(r => { ADM.d.settings = r; return meLoad().catch(() => null); });
  if (!edit) {
    const l = c.last, name = t("n_mail"), test = acBtn("sm", t("n_testm"), async () => { test.disabled = true; try { const r = await api("POST", "settings/smtp/test"); ADM.mailSaid = r.sent ? { ok: true } : { ok: false, text: sendErr(r) }; } catch (e) { await tell(errText(e)); } admLoad(); }, { "data-f": "ts:mail" }), s = ADM.mailSaid || (l ? { ok: !l.error, text: l.error ? lastErr(l.error) : "" } : null);
    addKids(box, [h("dl", { class: "facts2" }, h("dt", null, t("n_srv")), h("dd", null, h("span", { class: "mono" }, c.host + ":" + c.port), " · " + secName(c.security)), h("dt", null, t("n_auth")), h("dd", null, c.user ? c.user + (c.password_set ? "" : ", " + t("n_nopw")) : t("n_auth_no")), h("dt", null, t("n_sender")), h("dd", null, [c.from_name, c.from].filter(Boolean).join(", ")), h("dt", null, t("n_last")), h("dd", { role: "status", class: s && !s.ok ? "badt" : s ? "a-okt" : null }, !s ? t("n_unt") : s.ok ? (ADM.mailSaid ? t("n_okm", ME.person.email) : t("n_okl", ago(l.at))) : t("n_bad", ADM.mailSaid || !l ? "" : ago(l.at), s.text).trim())),
      h("div", { class: "acts-r" }, test, acBtn("sm", t("n_edit"), () => { ADM.chan = "mail"; admRender(); const i = $("#chhost"); if (i) i.focus(); }, { "data-f": "ed:mail", "aria-label": name + ": " + t("n_edit") }), acBtn("sm", t("n_moff"), async () => { if (await ask(t("n_moff_h"), t("n_moff_p"), null, t("n_moff"), () => put({ smtp: null }).then(() => null), true)) { ADM.mailSaid = null; admLoad(); } }, { "data-f": "mx:mail" }))]);
    return box;
  }
  const v0 = c || { port: 587, security: "starttls", user: "", from: "", from_name: "", host: "" }, F = {}, fld = (k, label, type, o) => { const f = F[k] = field("ch" + k, t(label), "", Object.assign({ type: type || "text", autocomplete: "off", spellcheck: "false", "data-f": "ch" + k }, o)); if (k !== "pw") f.i.value = v0[k] == null ? "" : v0[k]; return h("div", null, f.row); }, val = k => F[k].i.value.trim();
  let sec = v0.security; const seg = h("div", { class: "seg", role: "group", "aria-label": t("n_sec"), id: "ntS" }), plain = h("p", { class: "hintp bad" }, t("n_plain")), draw = () => { segBtns(seg, Object.keys(SEC).map(k => [k, secName(k)]), sec, k => { if (val("port") === SEC[sec][1]) F.port.i.value = SEC[k][1]; sec = k; ADM.dirty = true; draw(); }); plain.hidden = sec !== "none"; };
  const srv = h("div", { class: "two wide" }, fld("host", "n_srv"), fld("port", "n_port", "text", { inputmode: "numeric" })), who = h("div", { class: "two" }, fld("user", "n_user"), fld("pw", "n_pw", "password", { autocomplete: "new-password", placeholder: c && c.password_set ? t("n_keep") : null })), from = h("div", { class: "two" }, fld("from_name", "n_sname"), fld("from", "n_from", "email"));
  const au = check(h("span", null, t("n_auth")), !c || !!c.user, v => { who.hidden = !v; ADM.dirty = true; }, null, "mau"), auth = () => au.querySelector("input").checked; who.hidden = !auth(); draw();
  const save = acBtn("primary sm", t("ac_save"), async () => {
    if (!val("host") || !/^\d{1,5}$/.test(val("port")) || !/^\S+@\S+$/.test(val("from")) || (auth() && !val("user"))) { say.textContent = t("n_need_m"); return; }
    const pw = F.pw.i.value, user = auth() ? val("user") : null, same = c && c.host === val("host").toLowerCase() && c.port === Number(val("port")) && (c.user || null) === user; if (user && !pw && !(same && c.password_set)) { say.textContent = t("n_need_pw"); F.pw.i.focus(); return; }
    const b = { smtp: { host: val("host"), port: Number(val("port")), security: sec, from: val("from"), from_name: val("from_name") } }; if (user) b.smtp.user = user; if (sec === "none") b.smtp.allow_plain = true; if (user && pw) b.smtp_password = pw;
    save.disabled = true; say.textContent = ""; try { await put(b); ADM.chan = null; ADM.dirty = false; ADM.mailSaid = null; admLoad(); } catch (e) { say.textContent = errText(e); save.disabled = false; }
  }, { "data-f": "msave" });
  box.append(srv, h("div", { class: "fld" }, t("n_sec")), seg, plain, h("div", { style: { marginTop: "8px" } }, au), who, from, h("p", { class: "hintp" }, t("n_hid")), say, h("div", { class: "acts-r" }, save, c ? acBtn("sm", t("ac_cancel"), () => { ADM.chan = null; ADM.dirty = false; admRender(); }) : null));
  box.addEventListener("input", () => { ADM.dirty = true; }); box.addEventListener("keydown", e => { if (e.key === "Enter" && !e.isComposing && e.target.matches("input.in")) { e.preventDefault(); save.click(); } });
  return box;
}
/* a message as the hub writes it, with made-up accounts: title, then provider, name and text of each */
function example(n) {
  const en = ADM.d.settings.language === "en", at = d => { const x = new Date(Date.now() + d * HOUR), m = x.getMonth() + 1 + "/" + x.getDate(), w = x.toLocaleDateString(en ? "en-GB" : "ko-KR", { weekday: "short" }); return en ? w + " " + m + " 09:59" : m + " (" + w + ") 09:59"; };
  const rows = (title, ...L) => ({ title, rows: L, url: ADM.d.settings.public_url || ADM.d.settings.public_url_default });
  if (n === 1) return en ? rows("Needs attention", ["claude", "sandbox", ": the login has expired. Log in again on the page."], ["codex", "partner-demo", ": collection has stopped. Check the account on the page."]) : rows("확인이 필요합니다", ["claude", "sandbox", ": 로그인이 만료되었습니다. 화면에서 다시 로그인하세요."], ["codex", "partner-demo", ": 사용량 수집이 멈췄습니다. 화면에서 계정 상태를 확인하세요."]);
  return en ? rows("Usage notice", ["claude", "web-02", " weekly: used up, opens again " + at(24)], ["codex", "support", " weekly: 99% used, resets " + at(48)]) : rows("사용량 알림", ["claude", "web-02", " 주간 소진, " + at(24) + " 다시 열림"], ["codex", "support", " 주간 99% 사용, " + at(48) + " 초기화"]);
}
/* as it arrives in a Google Chat space: sender line, title, then one line for each account */
function chatMsg(m) {
  const icons = ADM.d.settings.icon_base !== "";
  return h("div", { class: "gc" }, h("span", { class: "gc-a", "aria-hidden": "true" }, sv("svg", { viewBox: "0 0 64 64" }, sv("path", { fill: "#1F5FD0", d: "M32 36.3A17.3 17.3 0 1 1 46.67 9.83L37.34 15.66A6.3 6.3 0 1 0 32 25.3Z" }), sv("path", { fill: "#1B2733", d: "M32 25.3A18.5 18.5 0 1 1 16.31 53.6L25.64 47.77A7.5 7.5 0 1 0 32 36.3Z" }))),
    h("div", null, h("div", { class: "gc-h" }, h("b", null, "aiscouter"), h("span", { class: "gc-t" }, t("n_gapp")), h("span", { class: "quiet" }, "09:24")), h("div", { class: "gc-m" }, h("b", null, "aiscouter: " + m.title)),
      h("div", { class: "gc-c" }, m.rows.map(([p, name, text]) => h("div", { class: "gc-r" }, icons ? provIcon(p) : null, h("div", null, name + text))), m.url ? h("div", { class: "gc-u" }, m.url) : null)));
}

/* ---- settings: every value on one page, in cards, with links to each card at the top ---- */
const SET_SECS = ["use", "forecast", "limit", "access", "api", "start", "board", "lang", "mail"];
function admSet() {
  const s = ADM.d.settings, own = S().filter(a => a.use.own_times && a.use.enabled), dirty = () => { ADM.dirty = true; };
  const sec = (k, title, text, rows, foot) => h("section", { class: "a-card a-ss", id: "ss-" + k, "aria-labelledby": "ssh-" + k, on: { input: dirty } }, h("div", { class: "a-ssb" }, h("div", { class: "a-ssl" }, h("h2", { id: "ssh-" + k }, title), text ? h("p", null, text) : null), h("div", { class: "a-ssr" }, rows)), foot || null);
  const range = (b, label, min, max) => { const v = Number(b.i.value); return b.i.value !== "" && Number.isInteger(v) && v >= min && v <= max ? [v] : [null, label + ": " + t("set_range", min, max)]; };
  const patch = async (k, body) => { try { ADM.d.settings = await api("PATCH", "settings", body); } catch (e) { return errText(e); } saved(k); admLoad(); loadAccounts(true); return null; };
  /* 1. the "in use" mark */
  const U = useRows(s.use_times, {}), ai = unitBox("set-auto_inuse_minutes", t("s_ai"), s.auto_inuse_minutes, t("se_mu"), { min: 5, max: 240 }), ai2 = unitBox("set-auto_inuse_max_hours", t("s_ai2"), s.auto_inuse_max_hours, t("se_hu"), { min: 1, max: 24 });
  const goUse = async () => { const [v, bad] = U.read(); if (bad) return bad; const a = range(ai, t("s_ai"), 5, 240), b = range(ai2, t("s_ai2"), 1, 24); if (a[1] || b[1]) return a[1] || b[1]; return patch("use", { use_times: v, auto_inuse_minutes: a[0], auto_inuse_max_hours: b[0] }); };
  /* 2. limits */
  const ol = unitBox("set-own_account_limit", t("ol_h"), s.own_account_limit, t("u_n"), { min: 0, max: 500 }), gl = unitBox("set-group_account_limit", t("gl_h"), s.group_account_limit, t("u_n"), { min: 0, max: 1000 });
  const goLim = async () => { const a = range(ol, t("ol_h"), 0, 500), b = range(gl, t("gl_h"), 0, 1000); if (a[1] || b[1]) return a[1] || b[1]; return patch("limit", { own_account_limit: a[0], group_account_limit: b[0] }); };
  const share = tgl(s.share_with_all, t("sa_on"), async on => { if (on || await ask(t("sa_off_h"), t("sa_off_p"), null, t("sa_off"), null, true)) admDo(() => api("PATCH", "settings", { share_with_all: on })); else admRender(); }, "sall");
  /* 3. access: addresses, the public address, the old view password */
  const url = h("input", { class: "in", type: "url", id: "seUrl", value: s.public_url || "", placeholder: s.public_url_default || "https://scouter.example.com", autocomplete: "off", spellcheck: "false", "data-f": "set-public_url" });
  const goAcc = async () => {
    const v = url.value.trim().replace(/\/+$/, ""); if (v && !/^https?:\/\/[^\s/]+$/i.test(v)) { url.focus(); return t("er_invalid_url"); }
    const rg = $("#rgT"), rgDirty = rg && rg.value !== rg.defaultValue;
    if ((v || null) !== (s.public_url || null)) { const e = await patch("access", { public_url: v || null }); if (e) return e; }
    if (rgDirty) { const b = $('[data-f="rgsave"]'); if (b) b.click(); } else { saved("access"); admRender(); }
    return null;
  };
  const sv0 = s.shared_view_configured ? srow(t("sv_h"), t(s.shared_passwords ? "sv_p1" : "sv_p0") + (s.client_addresses_shared ? " " + t("sv_addr") : ""), acBtn("", t(s.shared_passwords ? "sv_off" : "sv_onb"), async () => { if (await ask(t(s.shared_passwords ? "sv_off_h" : "sv_on_h"), t(s.shared_passwords ? "sv_off_p" : "sv_on_p"), null, t(s.shared_passwords ? "sv_off" : "sv_onb"), null, true)) admDo(() => api("PATCH", "settings", { shared_passwords: !s.shared_passwords })); }, { "data-f": "svsw" })) : null;
  /* 4. starting notices */
  const start = { id: "st", start: true, plan: s.notice_defaults, mail: !!s.smtp, save: fn => { fn(); admRender(); const n = ++PUTS.n, body = { notice_defaults: JSON.parse(JSON.stringify(s.notice_defaults)) }; PUTS.last = PUTS.last.then(async () => { try { const r = await api("PATCH", "settings", body); if (n === PUTS.n) { ADM.d.settings = r; admRender(true); } } catch (e) { await tell(errText(e)); admLoad(); } }); } };
  /* 5. language and history */
  let lg = s.language; const lseg = h("div", { class: "seg", role: "group", id: "seL", "aria-label": t("la_h") }), ldraw = () => segBtns(lseg, [["ko", "한국어"], ["en", "English"]], lg, v => { lg = v; ADM.dirty = true; ldraw(); }); ldraw();
  const au = unitBox("set-audit_days", t("s_au"), s.audit_days, t("u_d"), { min: 7, max: 3650 });
  const goLang = async () => { const a = range(au, t("s_au"), 7, 3650); if (a[1]) return a[1]; return patch("lang", { language: lg, audit_days: a[0] }); };
  /* 5b. the monitor wall */
  const bc = unitBox("set-board_columns", t("bc_h"), s.board_columns, t("bc_u"), { min: 0, max: 16 });
  const goBoard = async () => { const a = range(bc, t("bc_h"), 0, 16); if (a[1]) return a[1]; return patch("board", { board_columns: a[0] }); };
  /* 3b. where LiteLLM runs */
  const lu = h("input", { class: "in", type: "url", id: "seLite", value: s.litellm_url || "", placeholder: "https://litellm.example.com", autocomplete: "off", spellcheck: "false", "data-f": "set-litellm_url" });
  const goApi = async () => { const v = lu.value.trim(); if (v && !/^https?:\/\/[^\s?#@]+$/i.test(v)) { lu.focus(); return t("er_invalid_service_url"); } const e = await patch("api", { litellm_url: v || null }); if (!e) loadLoginCfg(); return e; };
  const fcs = tgl(s.forecast, t("fo_h"), on => admDo(() => api("PATCH", "settings", { forecast: on })), "sfc");
  const name = { forecast: "ss_fo", api: "ss_api", use: "ss_use", limit: "ss_limit", access: "ss_access", start: "st_h", board: "ss_board", lang: "ss_lang", mail: "ss_mail" };
  const go = k => { ADM.setAt = k; const e = $("#ss-" + k); if (e) { e.scrollIntoView({ block: "start", behavior: matchMedia("(prefers-reduced-motion:reduce)").matches ? "auto" : "smooth" }); e.setAttribute("tabindex", "-1"); e.focus({ preventScroll: true }); } for (const b of document.querySelectorAll(".a-stabs button")) b.setAttribute("aria-current", b.dataset.k === k ? "true" : "false"); const tb = $('.a-stabs button[data-k="' + k + '"]'); rowShow(tb && tb.parentElement, tb); };
  return [head(t("s_set"), t("set_sub")), h("nav", { class: "a-stabs", "aria-label": t("set_nav") }, SET_SECS.map(k => h("button", { type: "button", "data-k": k, "data-f": "st:" + k, "aria-current": ADM.setAt === k ? "true" : "false", on: { click: () => go(k) } }, t(name[k])))),
    sec("use", t("ss_use"), t("se_p"), [U.rows, srow(t("s_ai"), t("s_ai_d"), ai.el, ai.i.id), srow(t("s_ai2"), t("s_ai2_d"), ai2.el, ai2.i.id), h("p", { class: "quiet a-sm" }, t("se_when")), own.length ? h("p", { class: "quiet a-sm" }, t("se_diff", own.map(a => a.label).join(", "))) : null], saveFoot("use", goUse)),
    sec("forecast", t("ss_fo"), t("ss_fo_p"), [srow(t("fo_h"), t("fo_p"), fcs)]),
    sec("limit", t("ss_limit"), t("ss_limit_p"), [srow(t("ol_h"), t("ol_p"), ol.el, ol.i.id), srow(t("gl_h"), t("gl_p"), gl.el, gl.i.id), srow(t("sa_on"), t("sa_p"), share)], saveFoot("limit", goLim)),
    sec("access", t("ss_access"), t("ss_access_p"), [h("div", { class: "a-sr a-col a-rgw" }, rangesForm()), srow(t("ad_h"), null, [url, h("small", { class: "quiet" }, t("ad_p") + (s.public_url_default ? " " + t("ad_def", s.public_url_default) : ""))], "seUrl", true), sv0], saveFoot("access", goAcc)),
    sec("api", t("ss_api"), t("ss_api_p"), [srow(t("lu_h"), null, [lu, h("small", { class: "quiet" }, t("lu_p")), /^http:/i.test(s.litellm_url || "") ? h("small", { class: "bad" }, t("lu_http")) : null], "seLite", true)], saveFoot("api", goApi)),
    sec("start", t("st_h"), t("st_p"), h("div", { class: "a-nfw" }, noticeForm(start))),
    sec("board", t("ss_board"), t("ss_board_p"), [srow(t("bc_h"), t("bc_p"), bc.el, bc.i.id)], saveFoot("board", goBoard)),
    sec("lang", t("ss_lang"), t("ss_lang_p"), [srow(t("la_h"), t("la_p"), lseg), srow(t("s_au"), t("au_p"), au.el, au.i.id)], saveFoot("lang", goLang)),
    sec("mail", t("ss_mail"), t("ss_mail_p"), [h("div", { class: "chs a-chs a-one" }, mailBox()), srow(t("ic_on"), t("ic_p"), iconSwitch()), s.icon_base !== "" ? iconFold() : null])];
}
/* plain http to an address other than this computer: passwords travel readable. Dismissed for this browser. */
const HTTP_OK = "sw-http-ok";
function httpHint() {
  const plain = location.protocol === "http:" && !["localhost", "127.0.0.1", "[::1]", "::1"].includes(location.hostname);
  let off = false; try { off = localStorage.getItem(HTTP_OK) === "1"; } catch (e) { /* no storage: shown */ }
  if (off || !(plain || ME.d.show_http_hint)) return null;
  const ok = async () => { try { localStorage.setItem(HTTP_OK, "1"); } catch (e) { /* asked again next time */ } if (ME.d.show_http_hint) { ME.d.show_http_hint = false; try { await api("PATCH", "me", { http_hint_seen: true }); } catch (e) { /* asked again */ } } admRender(); focusF("inv"); };
  return h("div", { class: "a-hh", role: "status" }, h("span", { class: "a-hi" }, aic("shield")), h("div", null, h("strong", null, t("ht_h")), h("span", null, t("ht_p"))), h("div", { class: "a-acts" }, acBtn("sm a-hb", t("ht_ok"), ok, { "data-f": "htok" }), acBtn("sm a-hs", t("ht_set"), async () => { admGo("set", { setAt: "access" }); await admLoad(); const e = $('[data-f="set-public_url"]'); if (e) { e.scrollIntoView({ block: "center" }); e.focus(); } }, { "data-f": "htset" })));
}

/* ---- the log ---- */
const logUrl = before => "/api/v1/audit?limit=100" + (ADM.log === "all" ? "" : "&kind=" + ADM.log) + (before ? "&before=" + before : "");
async function admLog0() { const k = ADM.log, r = await apiGet(logUrl()); if (k !== ADM.log) return; if (ADM.more && ADM.entries) { const last = r.entries.length ? r.entries[r.entries.length - 1].id : 0; ADM.entries = r.entries.concat(ADM.entries.filter(x => x.id < last)); } else { ADM.entries = r.entries; ADM.before = r.next_before; } }
const LOG_TIMES = { use_times: 0, use_item_times: 1 };
function logText(x) {
  let a = x.args.slice(); const k = "x_" + x.action, i = LOG_TIMES[x.action];
  if (i != null) a = a.slice(0, i).concat(a.slice(i).map(v => (v === "" ? t("se_nolim") : fmtDur(Number(v)))));
  if (x.action === "role") a[1] = t("role_" + a[1]); if (x.action === "signin_failed") { a[0] = a[0] || t("x_unknown"); if (a[2] === "shared") a[1] = t("x_noaddr"); } if (x.action === "public_url" && !a[0]) a[0] = t("none_"); if (x.action === "language") a[0] = a[0] === "en" ? "English" : "한국어";
  if (x.action === "account_add" && a[1]) return t("x_account_add_" + a[1], a[0], a[2] || "");
  if (x.action === "account_owner") return t("x_account_owner", a[0], a[1] || (a[3] ? t("own_group", a[3]) : t("k_shared")), a[2] || (a[4] ? t("own_group", a[4]) : t("k_shared")));
  if (x.action === "account_group") return t("x_account_group", a[0], a[1] ? t("own_group", a[1]) : t("k_shared"), a[2] ? t("own_group", a[2]) : t("k_shared"));
  if (x.action === "account_share") return t("x_account_share_" + a[2], a[0], a[1], a[3]);
  return k in T.ko ? t(k, ...a) : [x.action, ...a].join(" ");
}
const LOG_KINDS = { signin: "lo_signin", perm: "lo_perm", acct: "lo_acct", system: "lo_system" };
/* one log line: time, who (with an avatar), kind, text; a failed sign-in is red */
const logRow = x => h("tr", null, h("td", { class: "nw" }, h("span", { class: "a-lt" }, fmtStamp(ts(x.at)))), h("td", null, h("div", { class: "a-pc" }, x.who ? avBig({ id: x.who, name: x.who }) : h("span", { class: "av a-av a-srv", "aria-hidden": "true" }, avInit(t("lo_server"))), h("span", null, x.who || t("lo_server")))),
  h("td", null, LOG_KINDS[x.kind] ? h("span", { class: "tag" }, t(LOG_KINDS[x.kind])) : null), h("td", null, h("span", { class: x.action === "signin_failed" ? "bad a-st" : null }, logText(x))));
const logMatch = (q, x) => !q || ((x.who || t("lo_server")) + " " + logText(x)).toLowerCase().includes(q);
/* the audit API pages with next_before; "전체 보기" keeps asking until the end, at most LOG_CAP entries or LOG_PAGES pages */
async function logAll() {
  if (ADM.all || !ADM.entries) return; const run = ADM.all = { n: 0, stop: false }; admRender(); focusF("lostop");
  try {
    while (ADM.before && !run.stop && ADM.entries.length < LOG_CAP && run.n < LOG_PAGES) {
      const k = ADM.log, r = await apiGet(logUrl(ADM.before)); if (run.stop || ADM.all !== run || k !== ADM.log) break;
      ADM.entries = ADM.entries.concat(r.entries); ADM.before = r.next_before; ADM.more = true; run.n++; admRender(true);
    }
  } catch (e) { tell(errText(e)); }
  if (ADM.all === run) { ADM.all = null; admRender(); focusF(ADM.before ? "loall" : "q-log"); }
}
function logCsv(E) {
  const q = v => '"' + String(v).replace(/"/g, '""') + '"', L = [[t("c_when"), t("c_by"), t("c_kind"), t("c_what")]].concat(E.map(x => [new Date(ts(x.at)).toISOString(), x.who || t("lo_server"), LOG_KINDS[x.kind] ? t(LOG_KINDS[x.kind]) : x.kind || "", logText(x)]));
  const url = URL.createObjectURL(new Blob(["\ufeff" + L.map(r => r.map(q).join(",")).join("\r\n")], { type: "text/csv;charset=utf-8" })), a = h("a", { href: url, download: "aiscouter-log-" + new Date().toISOString().slice(0, 10) + ".csv" });
  document.body.append(a); a.click(); a.remove(); setTimeout(() => URL.revokeObjectURL(url), 1000);
}
function admLog() {
  const L = k => t("c_" + k), q = (ADM.q.log || "").trim().toLowerCase(), E = ADM.entries ? ADM.entries.filter(x => logMatch(q, x)) : null, run = ADM.all;
  const seg = segBox("loS", t("s_log"), [["all", t("all")], ["signin", t("lo_signin")], ["perm", t("lo_perm")], ["acct", t("lo_acct")], ["system", t("lo_system")]], ADM.log, v => { ADM.log = v; ADM.entries = null; ADM.more = false; ADM.all = null; admRender(); admLoad(); });
  const more = async () => { try { const r = await apiGet(logUrl(ADM.before)); ADM.entries = ADM.entries.concat(r.entries); ADM.before = r.next_before; ADM.more = true; admRender(); focusF(ADM.before ? "lomore" : "q-log"); } catch (e) { tell(errText(e)); } };
  const capped = ADM.entries && ADM.entries.length >= LOG_CAP && ADM.before;
  const foot = run ? h("div", { class: "a-morer a-c" }, h("span", { role: "status", class: "quiet" }, t("lo_all_run", fmtNum(ADM.entries.length))), acBtn("", t("lo_stop"), () => { run.stop = true; ADM.all = null; admRender(); focusF("loall"); }, { "data-f": "lostop" }))
    : ADM.entries && ADM.before ? h("div", { class: "a-morer a-c" }, capped ? h("span", { class: "quiet" }, t("lo_cap", fmtNum(LOG_CAP))) : null, acBtn("", t("more_n", 100), more, { "data-f": "lomore" }), capped ? null : acBtn("strong", t("show_all"), logAll, { "data-f": "loall" })) : null;
  return [head(t("s_log"), t("lo_p") + " " + t("lo_keep"), acBtn("", t("lo_csv"), () => logCsv(E || []), { "data-f": "locsv", disabled: !E || !E.length })), h("div", { class: "a-tb" }, searchBox(ADM.q, "log", t("lo_q"), t("lo_qL"), () => admRender()), seg),
    !E ? h("p", { class: "quiet" }, t("loading")) : table([[L("when"), null, "16%"], [L("by"), null, "14%"], [L("kind"), null, "10%"], [L("what"), null, "60%"]], E.map(logRow), "a-log", q ? t("lo_none_q") : t("none_"), 820), foot];
}

/* `quiet`: a refresh that must not disturb somebody who is typing */
function admRender(quiet) {
  if (UI.screen !== "admin" || !isAdmin()) return;
  const box = $("#adm"), ae = document.activeElement, inside = ae && box.contains(ae); if (quiet && (ADM.dirty || (inside && (ae.matches("select[data-hold]") || (ae.matches("input.in") && ae.value !== ae.defaultValue))))) { meMenus(); return; }
  const f = inside ? ae.getAttribute("data-f") : null, y = scrollY;
  const ready = ADM_NEED[ADM.sec].every(k => ADM.d[k]) && state.data, typed = {}; for (const i of box.querySelectorAll(ADM.dirty ? "input.in[data-f],textarea[data-f]" : 'input.in[data-f="mnew"]')) if (i.value !== i.defaultValue) typed[i.getAttribute("data-f")] = i.value;
  const body = !ready ? [head(t("s_" + ADM.sec)), ADM.err ? null : h("p", { class: "quiet" }, t("loading"))] : ({ users: admUsers, groups: admGroups, shared: admShared, uacc: admUacc, report: () => reportView("report", t("rp_h"), true), mon: admMon, notify: admNotify, set: admSet, log: admLog })[ADM.sec]();
  const cnt = { users: ADM.d.people && P().length, groups: ADM.d.groups && G().length, shared: ADM.d.shared && S().length, uacc: state.data ? state.data.accounts.filter(a => a.owner).length : null, mon: ADM.d.monitors && ADM.d.monitors.monitors.length };
  const main = h("main"), nav = conNav(t("adm"), h("span", { class: "a-nl" }, t("adm_menu")), ADM_SECS.map(s => [t("s_" + s), s === ADM.sec, cnt[s] == null ? null : cnt[s], "n:" + s, () => admGo(s)]));
  addKids(main, [state.failing || ADM.err ? h("div", { class: "a-note bad", role: "alert" }, icon("wifioff"), h("div", null, ADM.err || t("er_net"))) : null, body]);
  const navFix = navKeep(box, "a:" + ADM.sec + ":" + ADM.setAt); clear(box).append(conHeader(t("adm"), "ad"), h("div", { class: "adm-b" }, nav, main)); navFix();
  for (const k in typed) { const i = box.querySelector('[data-f="' + k + '"]'); if (i && typed[k]) i.value = typed[k]; }
  meMenus(); if (f) { const e = box.querySelector('[data-f="' + CSS.escape(f) + '"]'); if (e) { e.focus({ preventScroll: true }); if (e.type === "search") { const n = e.value.length; e.setSelectionRange(n, n); } } }
  if (quiet || f) scrollTo(0, y);
  if (UI.reveal && ready) { UI.reveal = false; const e = box.querySelector(".t tr.open"); if (e) e.scrollIntoView({ block: "center" }); }
}
