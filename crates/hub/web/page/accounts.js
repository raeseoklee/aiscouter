/* ---------- 10b. account management ----------
   One dialog with four views: the list, adding, "added, log in now?", and the question before deleting. */
const AC = { ui: null, view: "list", data: null, q: "", edit: null, del: null, made: [], prov: "claude", groups: new Set(), draft: "", msg: "", bad: false, busy: false, timer: 0 };
/* whose accounts the dialog is about: "own", "shared" (opened from the admin console), "group" (AC.group's, from the group console), "all" (before the set-up) */
const acOwn = () => isPerson() && AC.scope === "own", tm = (k, ...a) => t(acOwn() && !isUser() && k + "_u" in T.ko ? k + "_u" : k, ...a);
const acName = m => m.label || m.account_id;
function acError(e) {
  const c = (e.body && e.body.code) || "";
  return { too_many_accounts: t("ac_e_max"), label_too_long: t("ac_long"), invalid_label: t("ac_e_label"), empty_label: t("ac_e_empty"), unknown_account: t("ac_e_gone"), not_configured: t("ac_off") }[c] || errText(e);
}
/* Run a request; when the unlock has expired ask for the password and try once more. */
async function acCall(method, path, body, ms) {
  try { return await apiCall(method, path, body, ms); }
  catch (e) {
    if (!(e.status === 403 && e.body && e.body.code === "locked") || !(await ensureUnlocked(t("lg_err_locked")))) throw e;
    return apiCall(method, path, body, ms);
  }
}
async function acLoad() {
  try { AC.data = await acCall("GET", "/api/v1/manage/accounts" + (AC.scope === "all" || !isPerson() ? "" : "?scope=" + AC.scope + (AC.scope === "group" ? "&group=" + encodeURIComponent(AC.group) : ""))); }
  catch (e) { if (AC.ui && !AC.data) { AC.msg = acError(e); AC.bad = true; } }
  if (AC.ui && AC.view === "list" && !AC.edit) acRender();
}
/* One change: buttons wait, then the list and the page show the result. */
async function acDo(method, path, body) {
  if (AC.busy) return null;
  AC.busy = true; AC.msg = ""; AC.bad = false;
  try { return (await acCall(method, "/api/v1/manage/accounts" + path, body)) || true; }
  catch (e) { AC.msg = acError(e); AC.bad = true; return null; }
  finally { AC.busy = false; }
}
const acAfter = async () => { await Promise.all([acLoad(), loadAccounts(true)]); };

async function openAccounts(view, scope) {
  if (AC.ui || BD.on) return;
  const prev = document.activeElement, on = !state.loginCfg || state.loginCfg.manage_enabled !== false;
  if (on && !(await ensureUnlocked())) return;
  if (AC.ui) return;
  const ui = { prev, title: h("h2", { id: "acT", tabindex: "-1" }), sub: h("p"), body: h("div", { class: "dlg-b" }), foot: h("div", { class: "dlg-f" }) };
  ui.dlg = h("div", { class: "dlg acd", role: "dialog", "aria-modal": "true", "aria-labelledby": "acT" }, h("div", { class: "dlg-h" }, ui.title, ui.sub), ui.body, ui.foot);
  ui.back = h("div", { class: "back", id: "acBack" }, ui.dlg);
  const trap = trapKeys(ui.dlg, () => { if (AC.edit) { const f = "ren:" + AC.edit; AC.edit = null; acRender(f); } else if (AC.view === "del") acShow("list", "del:" + AC.del.account_id); else if (AC.view === "add") acShow("list"); else if (AC.view === "share") acShow("list", "sh:" + AC.share); else closeAccounts(); });
  ui.onKey = e => { if (!$("#pwBack") && !LGS.ui) trap(e); };
  ui.back.addEventListener("mousedown", e => { if (e.target === ui.back && AC.view !== "add" && AC.view !== "share") closeAccounts(); });
  document.addEventListener("keydown", ui.onKey, true);
  Object.assign(AC, { ui, q: "", edit: null, msg: "", bad: false, draft: "", data: null, groups: new Set(), scope: scope || (isPerson() ? "own" : "all") });
  document.body.append(ui.back); holdScroll();
  acShow(on ? view || "list" : "off");
  if (on && AC.scope === "shared") admNeed(["groups"]).then(() => { if (AC.ui && AC.view === "add") acRender("names"); });
  if (on) { acLoad().then(() => { if (AC.ui && (AC.view === "add" || AC.view === "share") && acOwn()) acRender(AC.view === "add" ? "names" : true); }); AC.timer = setInterval(() => { if (AC.view === "list" && !AC.edit && !AC.busy && !document.hidden && !LGS.ui) acLoad(); }, 4000); }
}
function closeAccounts() {
  const ui = AC.ui; if (!ui) return;
  clearInterval(AC.timer); document.removeEventListener("keydown", ui.onKey, true); ui.back.remove(); AC.ui = null; holdScroll(); if (UI.screen === "admin") admLoad(); if (UI.screen === "team") teamLoad();
  const f = ui.prev && ui.prev.getAttribute && ui.prev.getAttribute("data-f");
  if (ui.prev && ui.prev.isConnected) ui.prev.focus({ preventScroll: true }); else if (!f || !$('[data-f="' + f + '"]')) $("#btnAccts").focus({ preventScroll: true }); else focusF(f);
}
function acShow(view, focus) { if (view === "list" && (AC.scope === "shared" || AC.scope === "group")) { closeAccounts(); return; } /* back to the console */ AC.view = view; AC.edit = null; if (view !== "list") { AC.msg = ""; AC.bad = false; } acRender(focus || true); }
const acBtn = (cls, text, click, attrs) => h("button", Object.assign({ type: "button", class: "btn " + cls, on: { click } }, attrs || {}), text);
/* Redraw the view. `focus`: a data-f key, or true for the view's first field; otherwise focus stays where it is. */
function acRender(focus) {
  const ui = AC.ui; if (!ui) return;
  const ae = document.activeElement, keep = !focus && ui.dlg.contains(ae) ? ae.getAttribute("data-f") : null, top = ui.body.scrollTop;
  clear(ui.body); clear(ui.foot); ui.sub.textContent = ""; ui.sub.hidden = false; ui.dlg.setAttribute("role", AC.view === "del" ? "alertdialog" : "dialog");
  ({ list: acList, add: acAdd, share: acShare, made: acMade, del: acDelete, off: acOff })[AC.view](ui);
  ui.sub.hidden = !ui.sub.textContent; if (!focus) ui.body.scrollTop = top;
  const want = typeof focus === "string" ? focus : keep, el = want && ui.dlg.querySelector('[data-f="' + CSS.escape(want) + '"]');
  if (el && !el.disabled) el.focus({ preventScroll: !focus });
  else if (focus || keep) (ui.dlg.querySelector("[data-first]") || ui.title).focus({ preventScroll: true });
}
const acMsg = () => h("div", { class: "ac-msg" + (AC.bad ? " bad" : ""), role: AC.bad ? "alert" : "status", hidden: !AC.msg }, AC.msg);
function acOff(ui) { ui.title.textContent = tm("ac_btn"); ui.body.append(h("p", null, t("ac_off"))); ui.foot.append(acBtn("", t("ac_close"), closeAccounts, { "data-first": true })); }
/* what the account is doing, from the registry, the worker and its last snapshot: [text, is a fault] */
function acState(m, D) {
  D = D || AC.data;
  if (m.deleting) return D && D.open_ingest ? [t("ac_deleting_open"), true] : [t(D && D.collector === "offline" ? "ac_deleting_off" : "ac_deleting"), false];
  if (!m.enabled) return [t("sh_paused"), false];
  const w = m.worker, a = acctById(m.account_id), p = a && problemOf(a);
  if (w && w.state === "error") return [t("ac_werr", w.error || "?"), true];
  if (w && w.state === "backoff") return [t("ac_retry"), true];
  if (!a) return [t("ac_wait"), false];
  if (a.login_state === "running" || lgActiveFor(m.account_id)) return [t("lg_running"), false];
  if (a.login_state === "syncing") return [t("sh_sync"), false];
  return p ? [t("sh_" + p), p !== "new"] : [t(a.status === "rate_limited" ? "sh_rate" : "ac_ok"), false];
}
function acRow(m) {
  const id = m.account_id, name = acName(m), lab = k => ({ "aria-label": t("ac_of", name, t(k)) });
  if (AC.edit === id) {
    const inp = h("input", { type: "text", maxlength: 64, "aria-label": t("ac_name"), "data-f": "edit", autocomplete: "off" }); inp.value = AC.draftName;
    const save = async () => { AC.draftName = inp.value; if (inp.value.trim() === name) { AC.edit = null; acRender("ren:" + id); return; } const ok = await acDo("PATCH", "/" + encodeURIComponent(id), { label: inp.value }); if (!ok) { acRender("edit"); return; } AC.edit = null; await acAfter(); acRender("ren:" + id); };
    inp.addEventListener("input", () => { AC.draftName = inp.value; });
    inp.addEventListener("keydown", e => { if (e.key === "Enter" && !e.isComposing) { e.preventDefault(); save(); } });
    return h("li", { class: "ac-row" }, provIcon(m.provider), h("div", { class: "inr" }, inp, acBtn("primary", t("ac_save"), save), acBtn("", t("ac_cancel"), () => { AC.edit = null; AC.msg = ""; acRender("ren:" + id); })));
  }
  const [text, bad] = acState(m), a = acctById(id), p = a && problemOf(a), ops = h("div", { class: "ops" });
  if (!m.deleting) {
    if (a && m.enabled && (p === "new" || p === "auth") && loginReady(a) && !lgActiveFor(id)) ops.append(acBtn("", t(metered(a) ? "lk_enter" : "lg_login"), () => { closeAccounts(); beginLogin(a); }, Object.assign({ "data-f": "in:" + id }, lab(metered(a) ? "lk_enter" : "lg_login"))));
    if (acOwn()) ops.append(acBtn("plain", t("sr_btn"), () => { AC.share = id; AC.pickShare = null; acShow("share"); }, Object.assign({ "data-f": "sh:" + id }, lab("sr_btn"))));
    ops.append(
      acBtn("plain", t("ac_rename"), () => { AC.edit = id; AC.draftName = name; AC.msg = ""; acRender("edit"); }, Object.assign({ "data-f": "ren:" + id }, lab("ac_rename"))),
      acBtn("plain", t(m.enabled ? "ac_pause" : "ac_resume"), async () => { if (await acDo("PATCH", "/" + encodeURIComponent(id), { enabled: !m.enabled })) await acAfter(); acRender("pau:" + id); }, Object.assign({ "data-f": "pau:" + id }, lab(m.enabled ? "ac_pause" : "ac_resume"))),
      acBtn("plain", t("ac_del"), () => { AC.del = m; acShow("del"); }, Object.assign({ "data-f": "del:" + id }, lab("ac_del"))));
  }
  return h("li", { class: "ac-row" + (m.enabled ? "" : " off") }, provIcon(m.provider), h("div", { style: { minWidth: 0 } }, h("div", { class: "nm", title: name }, name), h("div", { class: "sta" + (bad ? " bad" : "") }, text, acOwn() && m.sharing && !m.deleting ? h("span", { class: "sh-w" }, shareText(m.sharing)) : null)), ops);
}
function acList(ui) {
  ui.title.textContent = tm("ac_btn");
  const D = AC.data, all = D ? D.accounts : [];
  if (D) ui.sub.textContent = t("ac_count", all.filter(m => !m.deleting).length);
  if (D && D.collector === "offline" && all.length) ui.body.append(h("div", { class: "ac-msg bad", role: "status" }, t("ac_col_off")));
  const twice = ((D && D.other_senders) || []).map(id => { const m = all.find(x => x.account_id === id); return m ? acName(m) : id; });
  if (twice.length) ui.body.append(h("div", { class: "ac-msg bad ac-twice", role: "status" }, t("ac_other", twice.slice(0, 5).join(", ") + (twice.length > 5 ? " +" + (twice.length - 5) : "")), h("code", null, "docker compose up -d --remove-orphans")));
  if (D && D.two_supervisors) ui.body.append(h("div", { class: "ac-msg bad", role: "status" }, t("ac_two")));
  ui.body.append(acMsg());
  const box = h("ul", { class: "ac-rows", style: { listStyle: "none", margin: 0, padding: 0 } });
  const fill = () => {
    const q = AC.q.trim().toLowerCase(), L = all.filter(m => !q || [m.label, m.account_id, provName(m.provider)].some(x => x && x.toLowerCase().includes(q)));
    clear(box).append(...L.map(acRow)); if (D && !L.length) box.append(h("li", { class: "quiet", style: { padding: "18px 0" } }, all.length ? t("ac_none") : tm("ac_zero")));
  };
  const long = all.length > 8, find = h("input", { type: "search", autocomplete: "off", placeholder: t("ac_search"), "aria-label": t("ac_search"), "data-f": "acq" }); find.value = AC.q;
  find.addEventListener("input", () => { AC.q = find.value; fill(); });
  ui.body.append(h("div", { class: "ac-top" }, long ? h("div", { class: "search" }, icon("search"), find) : h("span"), acBtn("primary", tm("ac_add"), () => acShow("add"), { "data-f": "ac-add", "data-first": true })), D ? box : h("p", { class: "quiet" }, AC.bad ? "" : t("loading")));
  fill();
  if (oldWay()) ui.foot.append(acBtn("plain l", t("ac_backup"), acBackup, { title: t("ac_backup_t"), "data-f": "bak", disabled: AC.busy }));
  ui.foot.append(acBtn("", t("ac_close"), closeAccounts, { "data-f": "close" }));
}
async function acBackup() {
  if (AC.busy) return;
  AC.busy = true; AC.bad = false; AC.msg = t("ac_backup_run"); acRender("close");
  try {
    const r = await acCall("GET", "/api/v1/manage/backup", undefined, 300000), url = URL.createObjectURL(r.blob), a = h("a", { href: url, download: r.name || "aiscouter-history.aisb", hidden: true });
    document.body.append(a); a.click(); a.remove(); setTimeout(() => URL.revokeObjectURL(url), 60000); AC.msg = t("ac_backup_ok");
  } catch (e) { AC.msg = acError(e); AC.bad = true; }
  AC.busy = false; acRender("bak");
}
/* names typed so far: what will be created, with a warning per line */
function acDraft() {
  const key = x => AC.prov + "\n" + x.toLowerCase(), have = new Set(((AC.data && AC.data.accounts) || []).filter(m => !m.deleting).map(m => m.provider + "\n" + acName(m).toLowerCase())), seen = new Set();
  return AC.draft.split("\n").map(x => x.trim()).filter(Boolean).map(name => { const k = key(name), r = { name, no: [...name].length > 64, why: "" }; r.why = r.no ? "ac_long" : seen.has(k) ? "ac_dup2" : have.has(k) ? "ac_dup" : ""; seen.add(k); return r; });
}
function acAdd(ui) {
  ui.title.textContent = AC.scope === "shared" ? t("sh_add") : AC.scope === "group" ? t("tm_add") : tm("ac_add");
  const gs = AC.groups, G = AC.scope === "shared" && ADM.d.groups ? ADM.d.groups.groups : [], cap = (acOwn() || AC.scope === "group") && AC.data ? AC.data.max_accounts : Infinity, have = AC.data ? AC.data.accounts.length : 0, leaving = AC.data ? AC.data.accounts.filter(m => m.deleting).length : 0;
  const notice = h("div", { class: "box", style: { marginBottom: "18px" } }, h("h3", null, t("no_h")), h("ul", null, ["no_1", isAdmin() ? "no_2a" : "no_2", "no_3"].map(k => h("li", null, t(k)))));
  const ta = h("textarea", { class: "ac-new", id: "acNames", rows: 5, "data-first": true, "data-f": "names", spellcheck: "false", autocapitalize: "off", placeholder: t("ac_ph"), "aria-describedby": "acPre" }), pre = h("div", { class: "ac-pre", id: "acPre" }), go = acBtn("primary", "", submit, { "data-f": "go" }), seg = h("div", { class: "seg", role: "group", "aria-label": t("ac_prov"), id: "acSeg" });
  ta.value = AC.draft;
  const draw = () => {
    const L = acDraft(), over = have + L.length > cap, many = L.length > 200 || over;
    clear(pre).append(h("p", { role: "status" }, over ? t("ac_over", cap, have) + (leaving ? " " + t("ac_over_del") : "") : many ? t("ac_many") : L.length ? tm("ac_pre", L.length) : tm("ac_pre0")), h("ul", null, L.slice(0, 200).map(x => h("li", { class: x.no ? "no" : null }, provIcon(AC.prov), h("span", { class: "nm" }, x.name), x.why ? h("small", null, t(x.why)) : null))));
    go.textContent = L.length ? tm("ac_go", L.length) : tm("ac_go0"); go.disabled = AC.busy || !L.length || many || L.some(x => x.no);
  };
  /* LiteLLM runs somewhere of one's own: without its address (admin settings) there is nothing to add */
  const lite = !!(state.loginCfg && state.loginCfg.litellm), offer = LOGIN_PROVIDERS.filter(p => p !== "litellm" || lite), about = h("p", { class: "hintp" }); if (!offer.includes(AC.prov)) AC.prov = "claude";
  const pick = () => { about.textContent = isKeyProv(AC.prov) ? t("lk_one") : !lite && isAdmin() ? t("lk_nourl") : ""; about.hidden = !about.textContent; segBtns(seg, offer.map(p => [p, [provIcon(p), provName(p)]]), AC.prov, p => { AC.prov = p; pick(); draw(); }); };
  async function submit() {
    const names = acDraft().map(x => x.name); if (!names.length) return;
    const req = acDo("POST", "/bulk", Object.assign({ accounts: names.map(label => ({ provider: AC.prov, label })) }, AC.scope === "shared" ? { scope: "shared", groups: [...gs] } : AC.scope === "group" ? { scope: "group", group: AC.group } : acOwn() ? { scope: "own" } : null)); draw();
    const r = await req; if (!r) { acRender("names"); return; }
    AC.made = r.created; AC.draft = ""; await acAfter(); acShow("made");
  }
  ta.addEventListener("input", () => { AC.draft = ta.value; draw(); });
  pick(); draw();
  if (isPerson()) ui.sub.textContent = AC.scope === "group" ? t("ac_is_group", ((ME.d.manages || []).find(g => g.id === AC.group) || { name: (TM.d && TM.d.name) || "" }).name) : t(acOwn() ? "ac_is_own" : "ac_is_shared");
  ui.body.append(acMsg(), acOwn() ? notice : "", h("div", { class: "fld", style: { marginTop: 0 } }, t("ac_prov")), seg, about, h("label", { class: "fld", for: "acNames" }, t("ac_names"), " ", h("span", null, t("ac_names_h"))), ta, pre);
  if (G.length) ui.body.append(h("div", { class: "fld" }, t("sh_grp"), " ", h("span", null, "(" + t("sh_grp_h") + ")")), h("div", { class: "ckrow" }, G.map(g => check(h("span", null, g.name), gs.has(g.id), on => (on ? gs.add(g.id) : gs.delete(g.id)), null, "ag:" + g.id))));
  ui.foot.append(acBtn("", t("ac_back"), () => acShow("list")), go);
}
/* Who may look at one of my accounts. The view only: the login stays where it is. */
function acShare(ui) {
  const m = AC.data && AC.data.accounts.find(x => x.account_id === AC.share), O = AC.data && AC.data.share_options;
  ui.title.textContent = t("sr_h", m ? acName(m) : ""); ui.sub.textContent = t("sr_p");
  if (!m) { ui.body.append(h("p", { class: "quiet" }, AC.data ? t("er_unknown") : t("loading"))); ui.foot.append(acBtn("", t("ac_back"), () => acShow("list"))); return; }
  const cur = m.sharing, P = AC.pickShare = AC.pickShare || { how: cur.all ? "all" : cur.groups.length ? "groups" : "none", groups: new Set(cur.groups.map(g => g.id)) }, err = h("div", { class: "err", role: "alert" });
  const opt = (v, k, off) => h("label", { class: "opt" + (off ? " off" : "") }, h("input", { type: "radio", name: "acShare", value: v, checked: P.how === v, disabled: off, "data-f": "sr:" + v, "data-first": P.how === v, on: { change: () => { P.how = v; acRender("sr:" + v); } } }), h("span", null, t(k)), h("small", null, t(off ? k + "_x" : k + "_d")));
  ui.body.append(acMsg(), h("div", { role: "radiogroup", "aria-labelledby": "acT" }, opt("none", "sr_none"), opt("groups", "sr_groups", !O.groups.length),
    P.how === "groups" ? h("div", { class: "ckrow sr-g" }, O.groups.map(g => check(h("span", null, g.name), P.groups.has(g.id), on => (on ? P.groups.add(g.id) : P.groups.delete(g.id)), null, "srg:" + g.id))) : null, opt("all", "sr_all", !O.all && !cur.all)), h("p", { class: "hintp", style: { marginTop: "14px" } }, t("sr_login")), err);
  const save = acBtn("primary", t("ac_save"), async () => {
    const gs = P.how === "groups" ? O.groups.filter(g => P.groups.has(g.id)).map(g => g.id) : []; if (P.how === "groups" && !gs.length) { err.textContent = t("sr_need"); return; }
    save.disabled = true; if (!(await acDo("POST", "/" + encodeURIComponent(m.account_id) + "/share", { all: P.how === "all", groups: gs }))) { acRender("srs"); return; }
    AC.pickShare = null; await acAfter(); acShow("list", "sh:" + m.account_id);
  }, { "data-f": "srs" });
  ui.foot.append(acBtn("", t("ac_cancel"), () => { AC.pickShare = null; acShow("list", "sh:" + m.account_id); }), save);
}
function acMade(ui) {
  const L = AC.made, can = L.map(m => acctById(m.account_id)).filter(a => a && loginReady(a));
  ui.title.textContent = tm("ac_made", L.length);
  const keys = L.length && L.every(m => isKeyProv(m.provider));
  ui.body.append(h("p", null, t(keys ? "lk_made_p" : "ac_made_p")), can.length ? "" : h("p", { class: "quiet", style: { marginTop: "8px" } }, t("ac_nologin")), h("div", { class: "ac-pre" }, h("ul", null, L.map(m => h("li", null, provIcon(m.provider), h("span", { class: "nm" }, acName(m)))))));
  ui.foot.append(acBtn("", t(can.length ? "ac_later" : "ac_close"), () => acShow("list"), can.length ? {} : { "data-first": true }));
  if (can.length) ui.foot.append(acBtn("primary", t(keys ? "lk_now" : "ac_login"), async () => { if (!(await ensureUnlocked())) return; closeAccounts(); LGS.hidden = false; loginMany(can.map(a => a.account_id)); }, { "data-first": true }));
}
function acDelete(ui) {
  const m = AC.del, opt = (v, k, on) => { const i = h("input", { type: "radio", name: "acKeep", value: v, checked: on }); return h("label", { class: "opt" }, i, h("span", null, t(k)), h("small", null, t(k + "_d"))); };
  clear(ui.title).append(provIcon(m.provider), h("span", null, m.owner ? t("ac_del_hu", m.owner, acName(m)) : t("ac_del_h", acName(m)))); ui.title.id = "acT"; ui.sub.textContent = t("ac_del_p");
  const keep = opt("keep", "ac_keep", true), drop = opt("drop", "ac_drop", false), yes = acBtn("fix", t("ac_del"), async () => {
    yes.disabled = true; const ok = await acDo("POST", "/" + encodeURIComponent(m.account_id) + "/delete", { keep_history: keep.firstChild.checked });
    if (!ok) { acRender(true); return; }
    state.expanded.delete(m.account_id); await acAfter(); acShow("list"); loadStats();
  });
  ui.body.append(acMsg(), h("div", { role: "radiogroup", "aria-labelledby": "acT" }, keep, drop));
  ui.foot.append(acBtn("", t("ac_cancel"), () => acShow("list", "del:" + m.account_id), { "data-first": true }), yes);
}
/* after an export: confirm, then collect here again */
async function resumeHere() {
  if (!(await ensureUnlocked()) || !(await askYesNo(t("mv_h"), t("mv_p"), t("mv_yes"), t("ac_cancel")))) return;
  try { await acCall("POST", "/api/v1/manage/resume", {}); state.exported = null; renderMoved(); loadAccounts(true); $("#btnAccts").focus({ preventScroll: true }); }
  catch (e) { const d = $("#moved div"); if (d) d.textContent = acError(e); $("#moved").removeAttribute("data-s"); }
}
function askYesNo(head, text, yes, no) {
  return new Promise(resolve => {
    const prev = document.activeElement, done = v => { document.removeEventListener("keydown", onKey, true); back.remove(); holdScroll(); if (prev && prev.isConnected) prev.focus({ preventScroll: true }); resolve(v); };
    const n = acBtn("", no, () => done(false)), dlg = h("div", { class: "dlg small", role: "alertdialog", "aria-modal": "true", "aria-labelledby": "ynT", "aria-describedby": "ynP" }, h("div", { class: "dlg-h" }, h("h2", { id: "ynT" }, head), h("p", { id: "ynP" }, text)), h("div", { class: "dlg-f" }, n, acBtn("fix", yes, () => done(true))));
    const back = h("div", { class: "back" }, dlg), onKey = trapKeys(dlg, () => done(false));
    back.addEventListener("mousedown", e => { if (e.target === back) done(false); });
    document.addEventListener("keydown", onKey, true); document.body.append(back); holdScroll(); n.focus();
  });
}

