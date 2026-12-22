/* ---------- 14. notices: one form, one's own settings, the bell ----------
   A plan has two parts: "action" (somebody has to do something) and "usage" (a limit comes close).
   `o` of the form: id, plan, shared (recipients are channels and people), start (the values for new
   people), channels, mail (available), save(fn): change the plan and store it. */
const NF = new Set(); /* opened details, by key */
const WINS = { weekly: "nl_week", five_hour: "nl_five", model_weekly: "nl_model" }, CAUSES = { login: "sh_auth", stopped: "sh_stale", vendor: "sh_error_s", worker: "nc_worker" };
const causesOf = o => Object.keys(CAUSES).filter(k => k !== "worker" || o.shared);
function actText(c, o) { const k = causesOf(o).filter(x => c[x]); return !k.length ? t("nf_act0") : [t("nf_act", c.after_min, k.map(x => t(CAUSES[x])).join(", ")), c.daily_reminder ? t("nf_daily") : "", t("nf_rec")].filter(Boolean).join(" "); }
/* the points at which one window is reported, spelled out; a long row is shortened in the middle */
function points(w) { const s = w.repeat === "every_n" ? w.every : 1, P = []; for (let v = w.threshold; v < 100; v += s) P.push(v + "%"); return (P.length > 6 ? P.slice(0, 3).join(", ") + t("nf_to_") + P[P.length - 1] : P.join(", ")) + (P.length ? ", " : "") + t("n_spent"); }
function limText(W, reset) {
  const L = Object.keys(WINS).filter(k => W[k].on); if (!L.length) return t("nf_lim0");
  return L.map(k => (W[k].repeat === "once" ? t("nf_pt1", t(WINS[k]), W[k].threshold) : t("nf_pts", t(WINS[k]), points(W[k])))).concat(reset ? t("nf_rs") : []).join(" ");
}
const nfFold = (id, label, ...kids) => { const d = h("details", { class: "nf-d", open: NF.has(id) }, h("summary", { "data-f": id }, label), kids); d.addEventListener("toggle", () => { if (d.isConnected) d.open ? NF.add(id) : NF.delete(id); }); return d; };
const nfCheck = (o, obj, k, text, hint, f, off) => { const e = check(h("span", null, text, hint ? h("span", { class: "quiet" }, " " + hint) : null), obj[k] && !off, v => o.save(() => { obj[k] = v; }), null, o.id + f); e.querySelector("input").disabled = !!off; return e; };
/* a number that is saved when left; a wrong one stays with its message */
function nfNum(o, get, set, min, max, label, bad, f) {
  const err = h("span", { class: "err", role: "alert" }), i = h("input", { class: "in", type: "number", min, max, value: get(), "aria-label": label, "data-f": o.id + f, on: { change: e => { const v = Number(e.target.value); if (!e.target.value || !Number.isInteger(v) || v < min || v > max) { err.textContent = bad; return; } err.textContent = ""; o.save(() => set(v)); } } });
  return [i, err];
}
/* one window: from which use, and how often after that */
function nfWindow(o, W, k) {
  const w = W[k], name = t(WINS[k]), N = w.every || 5, [i, err] = nfNum(o, () => w.threshold, v => { w.threshold = v; }, 50, 100, t("nf_at", name), t("nf_at_bad"), "at" + k), [n, err2] = nfNum(o, () => N, v => { w.every = v; }, 2, 50, name + " " + t("nf_after"), t("nf_n_bad"), "n" + k);
  i.disabled = !w.on; n.disabled = w.repeat !== "every_n";
  const rad = (v, ...text) => h("label", { class: "ck" }, h("input", { type: "radio", name: o.id + k, checked: w.repeat === v, "data-f": o.id + k + v, on: { change: () => o.save(() => { w.repeat = v; if (v === "every_n") w.every = N; else delete w.every; }) } }), h("span", null, text));
  return h("div", { class: "nf-win" }, h("div", { class: "nf-w" }, nfCheck(o, w, "on", name, "", "w" + k), i, t("nf_from"), err), w.on ? h("div", { class: "nf-w after", role: "radiogroup", "aria-label": name + " " + t("nf_after") }, h("span", { class: "lb" }, t("nf_after")), rad("every_1", t("nf_one")), rad("once", t("nf_once")), h("span", { class: "nf-n" }, rad("every_n", h("span", { class: "sr" }, "N" + t("nf_every"))), n, t("nf_every")), err2) : null);
}
const flipId = (list, id, on) => { const i = list.indexOf(id); if (on && i < 0) list.push(id); if (!on && i >= 0) list.splice(i, 1); };
function nfTo(o, to, p) {
  const chan = o.channels || [], tick = (list, id, text, f) => check(h("span", null, text), list.includes(id), v => o.save(() => flipId(list, id, v)), null, o.id + p + f);
  const ways = [nfCheck(o, to, "in_app", t("nf_page"), "", p + "page"), nfCheck(o, to, "mail", t("nf_mail"), o.mail ? "" : t("nf_mailoff"), p + "mail", !o.mail)];
  if (!o.shared) return h("div", { class: "nf-to" }, h("div", { class: "lb" }, t("nf_to")), h("div", { class: "ckrow" }, ways, o.start ? null : chan.map(c => tick(to.channels, c.id, c.name, c.id)), !o.start && !chan.length ? h("span", { class: "ck quiet" }, t("nf_chatoff")) : null));
  /* a group's plan: its members, and the group as a whole; never all admins */
  const P = o.people || (ADM.d.people ? ADM.d.people.people : []), G = o.group ? [o.group] : ADM.d.groups ? ADM.d.groups.groups : [];
  const some = to.admins || to.groups.length || to.people.length, names = chan.filter(c => to.channels.includes(c.id)).map(c => c.name).concat(to.admins ? t("nf_admins") : [], G.filter(g => to.groups.includes(g.id)).map(g => (o.group ? t("nf_members", g.name) : t("why_group", g.name))), P.filter(u => to.people.includes(u.id)).map(u => u.name)).join(", ");
  const none = !names || (some && !to.in_app && !(to.mail && o.mail) && !to.channels.length);
  return h("div", { class: "nf-to" }, h("div", null, h("span", { class: "lb" }, t("nf_to")), " ", none ? h("span", { class: "bad" }, t(names ? "nf_way0" : "nf_to0")) : names), nfFold(o.id + p + "to", t("nf_tochg"), chan.length ? h("div", { class: "ckrow" }, chan.map(c => tick(to.channels, c.id, c.name + " (" + kindName(c) + ")", c.id))) : null,
    h("div", { class: "ckrow" }, o.group ? null : nfCheck(o, to, "admins", t("nf_admins"), "", p + "adm"), G.map(g => tick(to.groups, g.id, o.group ? t("nf_members", g.name) : t("why_group", g.name), g.id))),
    P.filter(u => to.people.includes(u.id)).map(u => h("div", { class: "ck" }, h("span", null, u.name), acBtn("plain", "×", () => o.save(() => flipId(to.people, u.id, false)), { "aria-label": t("nf_rm", u.name) }))), pick(t("nf_pick"), P.filter(u => !to.people.includes(u.id)).map(u => [u.id, u.name]), id => o.save(() => to.people.push(id)), o.id + p + "pick"),
    h("div", { class: "ckrow" }, h("span", { class: "ck lb" }, t("nf_ways")), ways), h("p", { class: "hintp" }, t("nf_toh"))));
}
function noticeForm(o) {
  const a = o.plan.action, u = o.plan.usage, q = o.plan.quiet, W = u.windows;
  const part = (p, c, ...kids) => h("section", { class: "box nf", "aria-label": t("nt_h_" + p) }, h("div", { class: "chh" }, h("h4", null, t("nt_h_" + p)), nfCheck(o, c, "on", t("n_on"), "", p + "on")), c.on ? kids : h("p", { class: "quiet" }, t("nf_off")));
  const time = (k, label) => h("input", { class: "in tm", type: "time", value: q[k], "aria-label": t("nf_q") + " " + label, "data-f": o.id + "q" + k, on: { change: e => { const v = e.target.value; if (v && v !== q[k === "from" ? "to" : "from"]) o.save(() => { q[k] = v; }); else e.target.value = q[k]; } } });
  return h("div", { class: "chs" },
    part("act", a, h("p", { class: "say" }, actText(a, o)), nfTo(o, a.to, "a"), nfFold(o.id + "a", t("nf_more"), causesOf(o).map(k => nfCheck(o, a, k, t(CAUSES[k]), t("nd_" + k), "c" + k)), h("div", { class: "nf-w" }, h("span", null, t("n_delay") + " (" + t("se_mu") + ")"), nfNum(o, () => a.after_min, v => { a.after_min = v; }, 1, 1440, t("n_delay") + ", " + t("se_mu"), t("n_lim"), "dl")), h("p", { class: "hintp", style: { marginTop: 0 } }, t("n_delay_d")), nfCheck(o, a, "daily_reminder", t("n_daily"), "", "daily"))),
    part("lim", u, nfWindow(o, W, "weekly"), h("p", { class: "say" }, limText(W, u.reset) + (q.on ? " " + t("nf_quiet", q.from, q.to) : "")), nfTo(o, u.to, "l"), nfFold(o.id + "l", t("nf_more"), nfWindow(o, W, "five_hour"), nfWindow(o, W, "model_weekly"), nfCheck(o, u, "reset", t("nf_reset"), t("nf_reset_d"), "rst"), h("div", { class: "nf-w" }, nfCheck(o, q, "on", t("nf_q"), "", "quiet"), q.on ? [time("from", t("nf_q_a")), "~", time("to", t("nf_q_b"))] : null))));
}
/* One account: the default, or no notices at all, or its own limits. `put(body)` stores it. */
function noticeItem(id, item, plan, label, put) {
  const own = { off: item.off, windows: item.windows ? JSON.parse(JSON.stringify(item.windows)) : null }, def = !own.off && !own.windows;
  const o = { id, save: fn => { fn(); put({ off: own.off, windows: own.windows }); } };
  return [check(h("span", null, label), def, v => put(v ? {} : { windows: JSON.parse(JSON.stringify(plan.usage.windows)) }), null, id + "def"),
    def ? null : h("div", { class: "box nf nf-own" }, check(h("span", null, t("nf_item_off")), own.off, v => put(v ? { off: true, windows: own.windows } : { off: false, windows: own.windows || plan.usage.windows }), null, id + "off"), own.off ? null : [Object.keys(WINS).map(k => nfWindow(o, own.windows, k)), h("p", { class: "say" }, limText(own.windows, false))])];
}
/* Plans are stored whole. Quick changes one after the other are sent in order; only the last answer is taken. */
const PUTS = { n: 0, last: Promise.resolve() };
function putPlan(url, body, done, fail) {
  const n = ++PUTS.n, json = JSON.parse(JSON.stringify(body()));
  PUTS.last = PUTS.last.then(async () => { try { const r = await apiCall("PUT", url, json); if (n === PUTS.n) done(r); } catch (e) { if (n === PUTS.n) { await tell(errText(e)); fail(); } } });
}

/* kind of a channel: its name, where its address comes from, how that looks */
const KINDS = { google_chat: ["n_g", "n_where", "https://chat.googleapis.com/v1/spaces/…"], slack: ["n_slack", "n_slack_h", "https://hooks.slack.com/services/…"], teams: ["n_teams", "n_teams_h", "https://….api.powerplatform.com/…"], generic: ["n_gen", "n_gen_h", "https://"] };
const kindName = c => (KINDS[c.kind] ? t(KINDS[c.kind][0]) : c.kind);
/* ---- where notices go: Google Chat, Slack, Teams or (admins) another address ----
   c: the channel or null for a new one; o: url, shared, edit, setEdit(id), reload() */
function chanBox(c, o) {
  const name = c ? c.name : t("n_addsp"), id = c ? c.id : "new", edit = o.edit === id || (c && !c.url_set), box = h("section", { class: "box", "aria-label": name }), at = o.url + "/channels" + (c ? "/" + encodeURIComponent(c.id) : ""), say = h("div", { class: "err", role: "alert" });
  const run = async fn => { try { await fn(); await o.reload(); } catch (e) { await tell(errText(e)); await o.reload(); } };
  let kind = c ? c.kind : "google_chat";
  addKids(box, [h("div", { class: "chh" }, h("h4", null, name), c ? check(h("span", null, t("n_on")), c.enabled, v => run(() => apiCall("PATCH", at, { enabled: v })), null, "on:" + id) : null), c ? h("p", { class: "quiet" }, kindName(c)) : null]);
  if (!edit) {
    const test = acBtn("", t("n_test"), async () => { test.disabled = true; try { await apiPost(at + "/test"); } catch (e) { await tell(errText(e)); } await o.reload(); }, { "data-f": "ts:" + id, "aria-label": name + ": " + t("n_test") });
    const GS = o.shared && ADM.d.groups ? ADM.d.groups.groups : [], cg = c.groups || [];
    const allow = GS.length && c.kind !== "generic" ? h("div", { style: { marginTop: "12px" } }, h("div", { class: "quiet" }, t("n_cgrp")), h("div", { class: "ckrow" }, GS.map(g => check(h("span", null, g.name), cg.includes(g.id), on => run(() => apiCall("PATCH", at, { groups: on ? cg.concat(g.id) : cg.filter(x => x !== g.id) })), null, "cg:" + id + ":" + g.id)))) : null;
    addKids(box, [h("dl", { class: "facts2" }, h("dt", null, t("n_url")), h("dd", null, c.url_hint), h("dt", null, t("n_last")), h("dd", { role: "status", class: c.last_error ? "badt" : null }, c.last_at ? (c.last_error ? t("n_bad", fmtAgo(Date.now() - ts(c.last_at)), lastErr(c.last_error)) : t(c.plain_text ? "n_ok_plain" : "n_ok", fmtAgo(Date.now() - ts(c.last_at)))) : t("n_unt"))),
      allow, h("div", { class: "acts-r", style: { marginTop: "14px" } }, test, acBtn("plain", t("n_edit"), () => o.setEdit(id), { "data-f": "ed:" + id, "aria-label": name + ": " + t("n_edit") }), acBtn("plain", t("n_delsp"), async () => { if (await ask(t("n_delsp_h", name), t("n_delsp_p"), null, t("n_delsp"), null, true)) run(() => apiPost(at + "/delete")); }, { "aria-label": name + ": " + t("n_delsp") }))]);
    return box;
  }
  const nm = field("chN" + id, t("n_sp"), "", { autocomplete: "off", maxlength: 40 }), u = field("chU" + id, t("n_url"), "", { autocomplete: "off", spellcheck: "false", "data-f": "chU" + id }), hint = h("p", { class: "hintp" }), pv = h("input", { type: "checkbox", checked: !!(c && c.allow_private) }), priv = h("label", { class: "ck" }, pv, h("span", null, t("n_priv")));
  const kinds = c ? null : h("div", { role: "radiogroup", "aria-label": t("n_kind") }, h("div", { class: "quiet" }, t("n_kind")), h("div", { class: "ckrow" }, Object.keys(KINDS).filter(k => k !== "generic" || o.shared).map(k => h("label", { class: "ck" }, h("input", { type: "radio", name: "chK", checked: k === kind, "data-f": "chK:" + k, on: { change: () => { kind = k; say.textContent = ""; draw(); } } }), h("span", null, t(KINDS[k][0]))))));
  nm.i.value = c ? c.name : ""; nm.i.setAttribute("data-f", "chN" + id);
  const draw = () => { const K = KINDS[kind] || KINDS.generic; hint.textContent = t(K[1]); priv.hidden = kind !== "generic"; u.i.placeholder = c && c.url_set ? t("n_keep") : K[2]; }; draw();
  const save = acBtn("primary", t("ac_save"), async () => {
    const n = nm.i.value.trim(), url = u.i.value.trim(); if (!n) { say.textContent = t("n_need_n"); nm.i.focus(); return; } if (!url && !(c && c.url_set)) { say.textContent = t("n_need_url"); u.i.focus(); return; }
    const b = { name: n }; if (url) b.url = url; if (kind === "generic") b.allow_private = pv.checked; if (!c) b.kind = kind;
    save.disabled = true; say.textContent = "";
    try { const r = await apiCall(c ? "PATCH" : "POST", at, b); o.setEdit(null); await o.reload(c ? null : r); } catch (e) { say.textContent = errText(e); save.disabled = false; }
  });
  if (kinds) box.append(kinds); box.append(h("div", null, nm.row), h("div", null, u.row), hint, priv, h("p", { class: "hintp" }, t("n_hid"))); if (c && !c.url_set) box.prepend(h("p", { class: "bad" }, t("n_again")));
  box.append(say, h("div", { class: "acts-r" }, save, !c || c.url_set ? acBtn("", t("ac_cancel"), () => { o.setEdit(null); o.reload(); }) : null));
  box.addEventListener("input", () => { if (o.dirty) o.dirty(); }); box.addEventListener("keydown", e => { if (e.key === "Enter" && !e.isComposing && e.target.matches("input.in")) { e.preventDefault(); save.click(); } });
  return box;
}
/* "timeout" or "http_error (403)" as the hub keeps it */
const lastErr = s => { const m = /^(\w+)(?: \((\d+)\))?$/.exec(s); return m ? sendErr({ error: m[1], status: m[2] }) : s; };

/* ---- "my notices": the person's own accounts; for team accounts only the mail copies ---- */
async function myNotices() {
  const url = "/api/v1/notices/own", prev = document.activeElement, body = h("div", { class: "dlg-b" }, h("p", { class: "quiet" }, t("loading"))); let D = null, edit = null, dirty = false;
  const dlg = h("div", { class: "dlg wide", role: "dialog", "aria-modal": "true", "aria-labelledby": "mnT" }, h("div", { class: "dlg-h" }, h("h2", { id: "mnT", tabindex: "-1" }, t("nt_mine"))), body, h("div", { class: "dlg-f" }, acBtn("", t("ac_close"), () => done()))), back = h("div", { class: "back" }, dlg), key = trapKeys(dlg, () => done());
  const done = () => { document.removeEventListener("keydown", key, true); back.remove(); holdScroll(); if (prev && prev.isConnected) prev.focus({ preventScroll: true }); else focusF("me"); };
  const load = async made => { try { D = await apiGet(url); } catch (e) { clear(body).append(h("p", { class: "bad" }, errText(e))); return; } dirty = false; if (made) NF.add("my" + made.id); draw(); };
  const save = fn => { fn(); draw(); putPlan(url, () => D.plan, r => { D = r; if (!dirty) draw(); }, load); };
  function draw() {
    if (!back.isConnected) return;
    const ae = document.activeElement, f = body.contains(ae) ? ae.getAttribute("data-f") : null, y = body.scrollTop, kids = []; clear(body);
    if (!D.accounts.length) kids.push(h("p", null, t("my_none")));
    else {
      const o = { url, shared: false, edit, setEdit: v => { edit = v; if (v) draw(); }, reload: load, dirty: () => { dirty = true; } };
      kids.push(h("p", { class: "quiet", style: { marginBottom: "12px" } }, t("my_p")), noticeForm({ id: "my", plan: D.plan, channels: D.channels, mail: D.mail_available, save }));
      kids.push(h("div", { class: "adm-h" }, h("h3", { style: { marginRight: "auto" } }, t("my_hook")), edit !== "new" && D.channels.length < D.max_channels ? acBtn("", t("n_addsp"), () => { edit = "new"; draw(); const i = $("#chNnew"); if (i) i.focus(); }, { "data-f": "myadd" }) : null), h("p", { class: "quiet", style: { marginBottom: "10px" } }, t("my_hook_p")), h("div", { class: "chs" }, D.channels.map(c => chanBox(c, o)), edit === "new" ? chanBox(null, o) : null));
      kids.push(h("h3", null, t("my_per")), D.accounts.map(a => noticeItem("my" + a.account_id, a, D.plan, a.label + ": " + t("nf_def"), async b => { try { await apiCall("PUT", url + "/accounts/" + encodeURIComponent(a.account_id), b); } catch (e) { await tell(errText(e)); } load(); })));
    }
    if (!isAdmin() || ME.d.mail) kids.push(h("h3", null, t("my_sh")), h("p", null, t(isAdmin() ? "my_sh_a" : "my_sh_n")), check(h("span", null, t("my_copy")), ME.person.mail_copies && ME.d.mail, async on => { try { const r = await apiCall("PATCH", "/api/v1/me", { mail_copies: on }); ME.person.mail_copies = r.person.mail_copies; } catch (e) { await tell(errText(e)); } draw(); }, null, "mycp"));
    addKids(body, kids); const cp = body.querySelector('[data-f="mycp"]'); if (cp && !ME.d.mail) { cp.disabled = true; cp.parentNode.append(h("small", null, t("nf_mailoff"))); }
    body.scrollTop = y; if (f) { const e = body.querySelector('[data-f="' + CSS.escape(f) + '"]'); if (e) e.focus({ preventScroll: true }); }
  }
  back.addEventListener("mousedown", e => { if (e.target === back && !dirty) done(); }); document.addEventListener("keydown", key, true); document.body.append(back); holdScroll(); $("#mnT").focus({ preventScroll: true }); load();
}

/* ---- the bell ---- */
const BELL = { list: null, next: null, n: -1, busy: false, err: false };
const BELL_KNOWN = ["problem", "reminder", "recovered", "usage", "usage_summary", "usage_present", "ownership", "test"];
/* a notice without lines (a kind with args only) still gets one line */
const bellLines = x => (x.lines && x.lines.length ? x.lines : [{ name: (x.args || [])[1] || "", provider: (x.args || [])[0] }]);
async function bellLoad(more) {
  if (BELL.busy) return; BELL.busy = true;
  try { const r = await apiGet("/api/v1/me/notices?limit=30" + (more ? "&before=" + BELL.next : "")); BELL.list = more ? BELL.list.concat(r.notices) : r.notices; BELL.next = r.next_before; BELL.n = ME.d.unread = r.unread; BELL.err = false; } catch (e) { BELL.err = true; }
  BELL.busy = false; meMenus();
}
/* one line of a notice: the account and what happened to it, in the language of the page */
function bellItem(n, x) {
  const a = x.account_id ? acctById(x.account_id) : null, old = n.event === "recovered" || (x.window && x.used_percent == null), ago = h("small", null, fmtAgo(Date.now() - ts(n.at)));
  const name = x.account_id ? h("button", { type: "button", class: "nm-b", on: { click: () => { UI.bell = false; meMenus(); if (UI.screen === "admin" && a && a.shared) admGo("shared", { item: a.account_id }); else { if (UI.screen !== "dash") show("dash", true); if (state.data && a) revealAccount(a.account_id); else if (a) state.expanded.add(a.account_id); } } } }, x.name) : h("b", null, t("nc_worker_n"));
  const li = (cls, ...k) => h("li", { class: cls + (n.read ? "" : " new") }, a ? provIcon(a.provider) : icon(x.window ? "clock" : "alert"), k);
  /* an account one waited for is open again; args, if any, are [provider, account label] */
  const args = n.args || [], kind = n.kind || n.event, prov = x.provider || (a && a.provider) || args[0], label = x.name || args[1] || "";
  const pic = () => (prov && PROV_ICONS[prov] ? provIcon(prov) : icon("bell")), nm = () => (x.account_id ? name : h("b", { class: "nm-t" }, label));
  if (kind === "watch_open") return h("li", { class: "lm open" + (n.read ? "" : " new"), "aria-label": t("n_watch_open", label) }, pic(), h("div", null, nm(), h("span", { class: "lv" }, t("nt_open"))), ago);
  /* a kind this page does not know yet: its own text if there is one, else what the hub wrote */
  if (!BELL_KNOWN.includes(kind) && !x.window && !x.moved) { const k = "n_" + kind, said = k in T.ko ? t(k, ...(args.length ? args.slice(1) : [label])) : n.title || n.text || ""; return h("li", { class: "lm" + (n.read ? "" : " new") }, pic(), h("div", null, label ? nm() : null, said ? h("span", { class: "lv" }, said) : null), ago); }
  if (x.moved) return h("li", { class: "lm" + (n.read ? "" : " new") }, a ? provIcon(a.provider) : icon("people"), h("div", null, x.account_id ? name : h("b", { class: "nm-t" }, x.name), h("span", { class: "lv" }, t("mv_" + x.moved, x.by)), x.moved === "to_you" && a && problemOf(a) ? h("small", null, t("sh_" + problemOf(a)) + ". " + t(doText(a, problemOf(a)))) : null), ago);
  if (x.window) {
    const win = x.model ? t("nl_mod", x.model) : t(WINS[x.window === "five_hour" ? "five_hour" : /^weekly_/.test(x.window) ? "model_weekly" : "weekly"]), u = x.used_percent;
    return li("lm" + (old ? " old" : ""), h("div", null, name, h("span", { class: "lv" + (!old && u < 100 ? " near" : "") }, t(old ? "nl_reset" : u >= 100 ? "nl_full" : "nl_at", win, Math.floor(u)))), ago);
  }
  if (old) return li("lm old", h("div", null, name, h("span", { class: "lv" }, t("nt_back", x.cause ? t(CAUSES[x.cause]) : ""))), ago);
  const now = a ? problemOf(a) : x.cause, can = now === "auth" && x.cause === "login" && a && canAct(a) && loginReady(a);
  return li("", h("div", null, name, h("div", { class: "what" }, t(CAUSES[x.cause] || "sh_error")), h("small", null, (n.event === "reminder" ? t("nt_still") + ", " : "") + fmtAgo(Date.now() - ts(n.at))), can || !now ? null : h("small", null, t(x.cause === "worker" ? "nc_worker_do" : a && now !== "new" ? doText(a, now) : "do_new"))), can ? acBtn("", t("lg_relogin"), () => { UI.bell = false; meMenus(); beginLogin(a); }) : null);
}
function bellMenu(box) {
  const top = box.querySelector(".nt-l"), y = top ? top.scrollTop : 0, sig = box.contains(document.activeElement) ? document.activeElement.getAttribute("data-f") : null; clear(box); if (!isPerson()) return;
  const n = ME.d.unread || 0, lab = t("nt") + (n ? ", " + t("nt_n", n) : "");
  box.append(h("button", { type: "button", class: "btn plain", title: lab, "aria-label": lab, "aria-expanded": String(UI.bell), "data-f": "bell", on: { click: e => { e.stopPropagation(); UI.bell = !UI.bell; UI.menu = false; meMenus(); focusF("bell"); if (UI.bell) bellLoad(); } } }, icon("bell"), n ? h("b", { class: "cnt" }, n > 99 ? "99+" : n) : null));
  if (UI.bell) {
    if (BELL.list && BELL.n !== n && !BELL.busy) setTimeout(bellLoad, 0);
    const L = { act: [], lim: [], own: [] }; for (const x of BELL.list || []) for (const l of bellLines(x)) L[x.event === "ownership" ? "own" : /^usage/.test(x.event) || (x.kind || x.event) === "watch_open" ? "lim" : "act"].push(bellItem(x, l));
    const none = !BELL.list ? t(BELL.err ? "er_net" : "loading") : t("nt_none");
    const l = h("div", { class: "nt-l" }, ["own", "act", "lim"].filter(p => L[p].length).map(p => [h("h4", null, t("nt_h_" + p)), h("ul", null, L[p])]), L.own.length + L.act.length + L.lim.length ? null : h("p", null, none), BELL.list && BELL.next ? h("p", null, h("button", { type: "button", class: "link", "data-f": "ntm", on: { click: e => { e.stopPropagation(); bellLoad(true); } } }, t("nt_more"))) : null);
    const read = async e => { e.stopPropagation(); try { await apiPost("/api/v1/me/notices/read", { up_to: Math.max(0, ...BELL.list.map(x => x.id)) }); await bellLoad(); focusF("bell"); } catch (x) { tell(errText(x)); } };
    box.append(h("div", { class: "menu nt", role: "region", "aria-label": t("nt") }, h("div", { class: "nt-h" }, h("b", null, t("nt")), n && BELL.list ? h("button", { type: "button", class: "link", "data-f": "ntr", on: { click: read } }, t("nt_read")) : null), l, h("p", null, h("button", { type: "button", class: "link", "data-f": "nts", on: { click: () => { UI.bell = false; meMenus(); focusF("bell"); myNotices(); } } }, t("nt_set"))))); l.scrollTop = y;
  }
  if (sig) { const e = box.querySelector('[data-f="' + CSS.escape(sig) + '"]'); if (e) e.focus({ preventScroll: true }); }
}
