/* ---------- 15b. group console (/team) ----------
   For the managers of a group, in the shape of the admin console and limited to their groups: the group's own
   accounts, its members and invites, its notices and the part of the log about it. Admins use the console. */
const TM = { group: null, sec: "acct", d: null, plan: null, log: null, item: null, err: "", n: 0, dirty: false, q: {} };
const TM_SECS = ["acct", "people", "report", "notify", "log"];
const myTeams = () => ME.d.manages || [];
const tmUrl = (p) => "team/" + enc(TM.group) + (p || "");
function teamGo(sec, o) {
  Object.assign(TM, { sec: sec || TM.sec, item: null, err: "", dirty: false }, o || {});
  if (UI.screen !== "team") { show("team", true); return; }
  setUrl(true); teamRender(); scrollTo(0, 0); teamLoad(); const h1 = $("#adm h1"); if (h1) h1.focus({ preventScroll: true });
}
function readTeamHash(x) { const [g, sec] = decodeURIComponent(x || "").split("/"); if (g) TM.group = g; if (TM_SECS.includes(sec)) TM.sec = sec; }
async function teamLoad() {
  if (!isPerson() || UI.lost) return;
  if (!myTeams().some(g => g.id === TM.group)) TM.group = myTeams().length ? myTeams()[0].id : null;
  if (!TM.group) { teamRender(); return; }
  const n = ++TM.n, g = TM.group;
  try {
    const [d, plan, log] = await Promise.all([api("GET", tmUrl()), TM.sec === "notify" || TM.sec === "acct" ? api("GET", tmUrl("/notices")) : null, TM.sec === "log" ? api("GET", tmUrl("/audit?limit=100")) : null, TM.sec === "report" ? repLoad(tmUrl("/report")) : null]);
    if (n !== TM.n || g !== TM.group) return;
    TM.d = d; if (plan) TM.plan = plan; if (log) TM.log = log; TM.err = "";
  } catch (e) { TM.err = errText(e); if (e.status === 403) { await meLoad().catch(() => null); if (!myTeams().length) { UI.note = t("tm_gone"); show("dash"); return; } } }
  if (n === TM.n) teamRender(true);
}
/* a change: send it, say what went wrong, show the result */
async function tmDo(fn) {
  let r = null, ok = true;
  try { r = await fn(); } catch (e) { ok = false; await tell(errText(e)); }
  await Promise.all([teamLoad(), loadAccounts(true)]); return ok ? r || true : null;
}
const tmAccts = () => (state.data ? state.data.accounts : []).filter(a => a.group && a.group.id === TM.group).sort(byName);

/* ---- accounts of the group ---- */
function tmAccounts() {
  const L = k => t("c_" + k), D = TM.d, A = tmAccts(), items = new Map(((TM.plan && TM.plan.accounts) || []).map(x => [x.account_id, x]));
  const add = () => { AC.group = TM.group; openAccounts("add", "group"); };
  const rows = A.map(a => {
    const id = a.account_id, open = TM.item === id, name = acctName(a), flip = () => { TM.item = open ? null : id; teamRender(); };
    const tr = h("tr", { class: "go" + (open ? " open" : ""), on: { click: flip } }, acctCell({ account_id: id, provider: a.provider, label: name }, h("button", { type: "button", class: "nm-b", "aria-expanded": String(open), "data-f": "ti:" + id, on: { click: e => { e.stopPropagation(); flip(); } } }, name)),
      useCell(L("weekly"), id, "week"), cell(L("state"), stateEl(id)), cell(t("us_h"), a.use && a.use.length ? useEl(a, true) : h("span", { class: "quiet" }, t("use_none"))), h("td", { class: "r" }, moreBtn(t("more_of", name), flip, "tm:" + id)));
    if (!open) return tr;
    const it = items.get(id), login = canAct(a) && (problemOf(a) === "auth" || problemOf(a) === "new") ? loginBtn(a) : null;
    const del = () => { AC.group = TM.group; AC.del = { account_id: id, provider: a.provider, label: name }; openAccounts("del", "group"); };
    return [tr, h("tr", { class: "open2" }, h("td", { class: "pan", colspan: 5 }, h("div", { class: "cols" },
      h("div", null, h("h4", null, t("us_h")), a.use && a.use.length ? h("ul", { class: "plist" }, a.use.map(x => h("li", null, h("span", { class: "a-pc" }, avEl({ id: x.id, name: x.name }), h("b", { class: x.me ? "own-n" : null }, x.name + (x.me ? " (" + t("us_me") + ")" : ""))), h("small", null, x.until ? useLine(x) : "", " ", x.id ? acBtn("sm", t("us_off"), useClick("stop", id, x.id), { "aria-label": t("us_offn", x.name) }) : null)))) : h("p", { class: "quiet" }, t("tm_nouse"))),
      it && TM.plan ? h("div", null, h("h4", null, t("nf_acct")), noticeItem("t" + id, it, TM.plan.plan, t("nf_def"), b => tmDo(() => api("PUT", tmUrl("/notices/accounts/" + enc(id)), b)))) : null),
      h("div", { class: "acts" }, login, acBtn("sm", t("ac_rename"), () => rename(name, 64, v => api("PATCH", "manage/accounts/" + enc(id), { label: v }), () => tmDo(async () => null)), { "data-f": "tren" }), acBtn("sm", t(a.enabled ? "ac_pause" : "ac_resume"), () => tmDo(() => api("PATCH", "manage/accounts/" + enc(id), { enabled: !a.enabled })), { "data-f": "tpau:" + id }), acBtn("sm danger", t("ac_del"), del, { "data-f": "tdel" }))))];
  });
  return [head(t("tm_acct_h", D.name), t("tm_acct_p", D.counted, D.limit), acBtn("primary", t("tm_add"), add, { "data-f": "tadd", disabled: D.counted >= D.limit })),
    sumStrip([[t("s_shared"), t("cnt", A.length)], [t("sh_n_use"), t("cnt", A.filter(a => a.use && a.use.length).length)], [t("sh_n_spent"), t("cnt", A.filter(spentOf).length)], [t("tm_limit"), D.counted + " / " + D.limit]]),
    table([[L("acct"), null, "26%"], [L("weekly"), null, "28%"], [L("state"), null, "14%"], [t("us_h"), null, "24%"], ["", "r", "8%"]], rows, "a-team", t("tm_none"), 760)];
}

/* ---- members and invites ---- */
function tmPeople() {
  const L = k => t("c_" + k), D = TM.d, me = ME.person.id;
  const out = p => tmDo(() => api("POST", tmUrl("/people"), { person_id: p.id, member: false }));
  // Addresses and last visits come only to admins; a manager sees names.
  const full = D.members.some(p => "email" in p);
  const members = table([[L("name")], full ? [t("si_mail")] : null, [L("state")], full ? [L("seen")] : null, ["", "r"]].filter(Boolean), D.members.map(p => h("tr", null,
    h("td", null, h("div", { class: "a-pc" }, avBig(p), h("div", { class: "a-pn" }, h("b", null, p.name), p.manager ? h("span", { class: "tag own" }, t("tm_mgr")) : null, p.id === me ? h("span", { class: "quiet" }, t("us_me")) : null))), full ? cell(t("si_mail"), p.email || "") : null, cell(L("state"), h("span", { class: "a-sd" + (p.state === "active" ? "" : " bad") }, h("i", { "aria-hidden": "true" }), t(p.state === "active" ? "u_active" : "u_sus"))), full ? cell(L("seen"), ago(p.last_seen_at)) : null,
    h("td", { class: "r" }, p.manager ? h("small", { class: "quiet" }, t("tm_mgr_keep")) : acBtn("sm", t("tm_out"), async () => { if (await ask(t("tm_out_h", p.name), t("tm_out_p"), null, t("tm_out"), null, true)) out(p); }, { "data-f": "tout:" + p.id, "aria-label": p.name + ": " + t("tm_out") })))), "a-tmem", t("tm_nomembers"), 560);
  /* an invite names only the requester's groups; a new link only for one that puts into their groups alone */
  const inv = D.invites, invRows = inv.map(i => h("tr", null, h("td", null, i.email), cell(L("groups"), (i.group_names || []).join(", ")), cell(L("exp"), i.expired ? t("u_inv_exp") : t("u_left", Math.ceil((ts(i.expires_at) - Date.now()) / DAY_MS))),
    h("td", { class: "r" }, h("div", { class: "a-ra" }, i.all_mine === false ? null : acBtn("sm", t("u_inv_new"), () => tmNewLink(i), { "data-f": "tir:" + i.id, "aria-label": i.email + ": " + t("u_inv_new") }), acBtn("sm danger", t("u_inv_cancel"), () => tmDo(() => api("POST", tmUrl("/invites/" + enc(i.id) + "/delete"))), { "data-f": "tic:" + i.id, "aria-label": i.email + ": " + t("u_inv_cancel") })))));
  return [head(t("tm_people_h", D.name), t("tm_people_p"), acBtn("primary", t("u_invite"), tmInvite, { "data-f": "tinv" })),
    sumStrip([[t("g_people"), t("n_ppl", D.members.length)], [t("tm_mgr"), t("n_ppl", D.members.filter(p => p.manager).length)], [t("u_n_inv"), t("n_inv", inv.length)]]), members,
    card("a-pad", cardHead(t("tm_add_h"), t("tm_add_p")), D.candidates.length ? pick(t("tm_pick"), D.candidates.map(p => [p.id, p.name]), id => tmAdd(D.candidates.find(p => p.id === id)), "tpick") : h("p", { class: "quiet" }, t("tm_nocand"))),
    inv.length ? h("div", { class: "a-blk" }, h("h2", { class: "a-h2" }, t("u_invs"), h("span", { class: "quiet" }, t("cnt", inv.length))), table([[t("si_mail")], [L("groups")], [L("exp")], ["", "r"]], invRows, "", "", 640)) : null];
}
/* the requester's groups as checkboxes, all ticked; with one group a sentence instead. `keep` lists the chosen ids. */
function tmGroupBox(groups, keep, k) {
  if (groups.length === 1) return h("p", { class: "quiet", "data-f": k + "1" }, t("tm_inv_one", groups[0].name));
  return [h("div", { class: "fld", id: k + "L" }, t("tm_inv_gs")), h("div", { class: "ckrow a-chips", role: "group", "aria-labelledby": k + "L" }, groups.map(g => check(h("span", null, g.name), keep.has(g.id), on => (on ? keep.add(g.id) : keep.delete(g.id)), null, k + ":" + g.id)))];
}
/* add somebody who has joined: to this group, or with several groups to any of those they are not in yet */
async function tmAdd(p) {
  const left = myTeams().filter(g => g.id === TM.group || !(p.in || []).includes(g.id));
  if (left.length < 2) { tmDo(() => api("POST", "team/people", { person_id: p.id, groups: [TM.group] })); return; }
  const keep = new Set(left.map(g => g.id));
  if (await ask(t("tm_add_dh", p.name), t("tm_add_dp"), tmGroupBox(left, keep, "tag"), t("u_add"), async () => {
    if (!keep.size) return t("tm_need_g");
    await api("POST", "team/people", { person_id: p.id, groups: [...keep] });
  })) tmDo(async () => null);
}
const tmRenew = (i, mail) => api("POST", tmUrl("/invites/" + enc(i.id) + "/renew"), { send_mail: mail });
/* the card with a new link says which groups it puts the person into */
const tmMade = (i, link) => ask(t("u_inv_made"), t("u_inv_made_p", i.email), [h("p", { class: "tm-into", "data-f": "tinto" }, t("tm_inv_into", (i.group_names || []).join(", "))), linkBox(link, i.email, () => tmRenew(i, true))]);
async function tmNewLink(i) { let r = null; if (await ask(t("u_inv_re_h"), t("u_inv_re_p", i.email), null, t("u_inv_go"), async () => { r = await tmRenew(i, false); })) { teamLoad(); tmMade(r.invite, r.link); } }
async function tmInvite() {
  const m = field("tvM", t("si_mail"), "", { type: "email", autocomplete: "off", autocapitalize: "off" }), G = myTeams(), keep = new Set(G.map(g => g.id)); let made = null;
  const one = G.length < 2, head = one ? t("tm_inv_h", TM.d.name) : t("tm_inv_hn"), sub = t(one ? (ME.d.mail ? "tm_inv_p2" : "tm_inv_p") : (ME.d.mail ? "tm_inv_pn2" : "tm_inv_pn"));
  if (await ask(head, sub, [m.row, tmGroupBox(one ? [{ id: TM.group, name: TM.d.name }] : G, keep, "tig")], t("u_inv_go"), async () => {
    const v = m.i.value.trim(); if (!/^\S+@\S+$/.test(v)) { m.i.focus(); return t("er_invalid_email"); }
    const groups = one ? [TM.group] : [...keep]; if (!groups.length) { const c = $('[data-f^="tig:"]'); if (c) c.focus(); return t("tm_need_g"); }
    made = await api("POST", "team/invites", { email: v, groups });
  })) { teamLoad(); tmMade(made.invite, made.link); }
}

/* ---- notices: the same form as the admins', recipients limited to members and the group's channels ---- */
function tmNotify() {
  const D = TM.plan, G = TM.d; if (!D) return h("p", { class: "quiet" }, t("loading"));
  const o = { id: "tm", shared: true, group: { id: G.id, name: G.name }, people: G.members.map(p => ({ id: p.id, name: p.name })), plan: D.plan, channels: D.channels, mail: D.mail_available,
    save: fn => { fn(); teamRender(); putPlan("/api/v1/" + tmUrl("/notices"), () => TM.plan.plan, r => { TM.plan = r; teamRender(true); }, teamLoad); } };
  const diff = D.accounts.filter(a => a.off || a.windows);
  return [head(t("tm_notify_h", G.name), t("tm_notify_p")), h("div", { class: "a-nfw" }, noticeForm(o)), diff.length ? h("p", { class: "quiet" }, t("nf_diff", diff.map(a => a.label).join(", "))) : null,
    card("a-pad", cardHead(t("tm_ch_h"), t(D.channels.length ? "tm_ch_p" : "tm_ch0")), D.channels.length ? h("ul", { class: "a-chl" }, D.channels.map(c => h("li", null, h("b", null, c.name), h("span", { class: "tag" }, t(c.kind === "google_chat" ? "n_g" : "n_gen"))))) : null)];
}

/* ---- the log: entries about the group ---- */
function tmLog() {
  const L = k => t("c_" + k), E = TM.log ? TM.log.entries : null;
  const q = (TM.q.log || "").trim().toLowerCase(), F = E ? E.filter(x => logMatch(q, x)) : null;
  return [head(t("tm_log_h", TM.d.name), t("tm_log_p")), h("div", { class: "a-tb" }, searchBox(TM.q, "log", t("lo_q"), t("lo_qL"), () => teamRender())),
    !F ? h("p", { class: "quiet" }, t("loading")) : table([[L("when"), null, "16%"], [L("by"), null, "14%"], [t("c_kind"), null, "10%"], [L("what"), null, "60%"]], F.map(logRow), "a-log", q ? t("lo_none_q") : t("none_"), 820)];
}

function teamRender(quiet) {
  if (UI.screen !== "team" || !isPerson()) return;
  const box = $("#adm"), ae = document.activeElement, inside = ae && box.contains(ae);
  if (quiet && (TM.dirty || (inside && (ae.matches("select[data-hold]") || (ae.matches("input.in") && ae.value !== ae.defaultValue))))) { meMenus(); return; }
  const f = inside ? ae.getAttribute("data-f") : null, y = scrollY;
  const teams = myTeams(), ready = TM.d && TM.d.id === TM.group && state.data;
  const body = !teams.length ? [head(t("tm")), h("p", null, t("tm_gone"))] : !ready ? [head(t("tm")), TM.err ? null : h("p", { class: "quiet" }, t("loading"))] : ({ acct: tmAccounts, people: tmPeople, report: () => reportView(tmUrl("/report"), t("rp_hg", TM.d.name), false), notify: tmNotify, log: tmLog })[TM.sec]();
  const pickG = teams.length > 1 ? h("label", { class: "tm-g" }, h("span", { class: "a-nl" }, t("tm_which")), h("select", { class: "sel", "data-f": "tmg", "data-hold": true, on: { change: e => teamGo(TM.sec, { group: e.target.value, d: null, plan: null, log: null }) } }, teams.map(g => h("option", { value: g.id, selected: g.id === TM.group }, g.name)))) : teams.length ? h("div", { class: "tm-g" }, h("span", { class: "a-nl" }, t("tm_which")), h("b", null, teams[0].name)) : null;
  const cnt = { acct: ready ? tmAccts().length : null, people: ready ? TM.d.members.length : null };
  const nav = conNav(t("tm"), pickG, TM_SECS.map(s2 => [t("tm_s_" + s2), s2 === TM.sec, cnt[s2], "tn:" + s2, () => teamGo(s2)]));
  const main = h("main"); addKids(main, [state.failing || TM.err ? h("div", { class: "a-note bad", role: "alert" }, icon("wifioff"), h("div", null, TM.err || t("er_net"))) : null, body]);
  const navFix = navKeep(box, "t:" + TM.sec); clear(box).append(conHeader(t("tm"), "tm"), h("div", { class: "adm-b" }, nav, main)); navFix();
  meMenus(); if (f) { const e = box.querySelector('[data-f="' + CSS.escape(f) + '"]'); if (e) { e.focus({ preventScroll: true }); if (e.type === "search") { const n = e.value.length; e.setSelectionRange(n, n); } } }
  if (quiet || f) scrollTo(0, y);
}
