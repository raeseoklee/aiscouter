/* ---------- 10. web login (vendor CLI bridged through the login gateway) ----------
   Several sessions can run at once. Each session keeps its own output buffer, poll cursor and
   input draft; the dialog shows one of them at a time and a strip of chips switches between them.
   Hiding the dialog does not stop anything: sessions keep running (and polling) until they finish
   or are cancelled explicitly. */
const LOGIN_PROVIDERS = PROV_ORDER.filter(p => PROV[p].login);
const LG_ACTIVE = st => st === "starting" || st === "queued" || st === "running";
const LG_KEEP_MS = 10000; /* a finished session's chip stays this long */
const LGS = { map: new Map(), shown: null, ui: null, n: 0, queue: [], hidden: false };
const lgList = () => Array.from(LGS.map.values());
const lgBySid = sid => lgList().find(s => s.sid === sid) || null;
const lgActiveFor = id => lgList().find(s => s.acct === id && LG_ACTIVE(s.state)) || null;
const lgAnyActive = () => lgList().some(s => LG_ACTIVE(s.state));
function loginReady(a) {
  const c = state.loginCfg;
  return !!(c && c.enabled && c.gateway_online && !state.exported && LOGIN_PROVIDERS.includes(a.provider));
}
function acctById(id) { return state.data ? state.data.accounts.find(x => x.account_id === id) || null : null; }
/* URLs in CLI output; trailing punctuation is not part of the URL */
const URL_RE = /https?:\/\/[^\s<>"'`]+/g;
function trimUrl(u) { return u.replace(/[.,;:!?)\]}>]+$/, ""); }
function findUrls(text) {
  const out = [];
  for (const m of text.matchAll(URL_RE)) { const u = trimUrl(m[0]); if (/^https:\/\//i.test(u) && !out.includes(u)) out.push(u); }
  return out;
}
/* Device code (codex): an all-caps/digit token like ABCD-12345 printed within a few
   lines of a URL. Conservative: nothing found means no button. */
function findCode(text) {
  const lines = text.split("\n"), near = new Set();
  lines.forEach((l, i) => { if (/https:\/\//i.test(l)) for (let k = i - 3; k <= i + 6; k++) near.add(k); });
  let code = null;
  lines.forEach((l, i) => {
    if (!near.has(i)) return;
    const m = l.replace(URL_RE, " ").match(/(?:^|[^A-Za-z0-9-])([A-Z0-9]{4,5}-[A-Z0-9]{4,6})(?![A-Za-z0-9-])/);
    if (m && /[A-Z]/.test(m[1])) code = m[1];
  });
  return code;
}
/* Hosts the vendors' login flows use: exact host or a subdomain. Anything else gets a warning
   and no "open" button (the text link in the output pane stays). */
const LOGIN_HOSTS = ["claude.ai", "claude.com", "platform.claude.com", "console.anthropic.com", "auth.openai.com", "chatgpt.com", "openai.com"];
function urlHost(u) { try { return new URL(u).hostname.toLowerCase().replace(/\.$/, ""); } catch (e) { return "?"; } }
function hostAllowed(u) {
  const hn = urlHost(u);
  return LOGIN_HOSTS.some(d => hn === d || hn.endsWith("." + d));
}
function copyText(text) {
  if (navigator.clipboard && window.isSecureContext) return navigator.clipboard.writeText(text);
  /* plain http on the LAN is not a secure context: fall back to a hidden field */
  return new Promise((res, rej) => {
    const ta = h("textarea", { readonly: true, style: { position: "fixed", opacity: "0", top: "0", left: "0" } });
    ta.value = text; document.body.append(ta); ta.select();
    let ok = false; try { ok = document.execCommand("copy"); } catch (e) { ok = false; }
    ta.remove(); ok ? res() : rej(new Error("copy failed"));
  });
}
/* ---- unlock: the password is traded for a short-lived token; only the token is kept ---- */
function unlockMinutes() { const c = state.loginCfg; return Math.max(1, Math.round(((c && c.unlock_secs) || 600) / 60)); }
async function ensureUnlocked(err) {
  const c = state.loginCfg;
  if (isPerson()) return true; /* signed in: no separate login password */
  if ((c && (c.can_login || c.can_manage)) || unlockGet()) return true;
  let msg = err || "";
  for (;;) {
    const pw = await askLoginPassword(msg);
    if (pw === null) return false;
    try {
      const r = await apiPost("/api/v1/login/unlock", { password: pw });
      unlockSet(r.token, r.expires_in_secs);
      if (state.loginCfg) { state.loginCfg.can_login = !!state.loginCfg.enabled; state.loginCfg.can_manage = true; state.loginCfg.unlock_secs_left = r.expires_in_secs; }
      renderLoginChrome(); lgResume();
      return true;
    } catch (e) {
      msg = e.status === 403 ? t("lg_pw_bad") : e.status === 429 ? t("lg_err_throttle") : t("lg_err", e.status || "network");
    }
  }
}
async function lockNow() {
  try { await apiPost("/api/v1/login/lock"); } catch (e) { /* the token is dropped locally anyway */ }
  unlockClear(); cfgLocked(); closeAccounts();
  renderLoginChrome();
}
function lgAdd(acct, provider, name, sid, st) {
  const S = { key: "s" + (++LGS.n), sid: sid || null, acct, provider, name, state: st || "starting", seq: 0, text: "", message: null, note: "", draft: "", polling: false, endAt: 0 };
  LGS.map.set(S.key, S);
  return S;
}
function lgEnded(S) {
  if (!S.endAt) { S.endAt = Date.now() + LG_KEEP_MS; lgNext(); }
  if (S.state === "succeeded") loadAccounts();
}
function lgRemove(S) {
  LGS.map.delete(S.key);
  if (LGS.shown === S.key) {
    const next = lgList().find(x => LG_ACTIVE(x.state)) || lgList()[0];
    if (next && LGS.ui) lgShow(next.key); else { LGS.shown = null; if (LGS.ui) closeLogin(); }
  }
}
/* Begin (or re-open) the login of account `a`. */
async function beginLogin(a) {
  const run = lgActiveFor(a.account_id);
  if (run) { openLogin(run.key); return; }
  const other = isUser() ? lgList().find(S => LG_ACTIVE(S.state)) : null;
  if (other) { if (await ask(t("lg_one_h"), t("lg_one", other.name), null, t("lg_one_go", other.name))) openLogin(other.key); return; }
  if (!(await ensureUnlocked())) return;
  const again = lgActiveFor(a.account_id);
  if (again) { openLogin(again.key); return; }
  const S = lgAdd(a.account_id, a.provider, acctName(a));
  openLogin(S.key);
  lgStart(S);
}
/* Several accounts in a row: as many at once as the hub allows, the rest as places become free. */
function loginMany(ids) { LGS.queue = ids.slice(); lgNext(); }
async function lgNext() {
  const max = isUser() ? 1 : (state.loginCfg && state.loginCfg.max_sessions) || 1;
  while (LGS.queue.length && lgList().filter(S => LG_ACTIVE(S.state)).length < max) {
    const a = acctById(LGS.queue.shift());
    if (!a || !loginReady(a) || lgActiveFor(a.account_id)) continue;
    const S = lgAdd(a.account_id, a.provider, acctName(a));
    if (!LGS.ui && !LGS.hidden) openLogin(S.key); else if (!lgCur() || !LG_ACTIVE(lgCur().state)) lgShow(S.key);
    lgStart(S);
  }
  lgRefresh();
}
async function lgStart(S) {
  try {
    const r = await apiPost("/api/v1/login/start", { account_id: S.acct });
    S.sid = r.session_id; S.state = "queued";
  } catch (e) {
    const b = e.body || {};
    if (e.status === 409 && b.code === "account_busy" && b.session_id) {
      /* already running (another tab, or started before a reload): attach to it */
      const known = lgBySid(b.session_id);
      if (known && known !== S) { LGS.map.delete(S.key); if (LGS.shown === S.key) lgShow(known.key); lgRefresh(); return; }
      S.sid = b.session_id; S.state = "queued";
    } else if (e.status === 403 && b.code === "locked") {
      lgRemove(S); lgRefresh();
      const a = acctById(S.acct);
      if (a && await ensureUnlocked(t("lg_err_locked"))) beginLogin(a);
      return;
    } else if (b.code === "own_login_active") { /* started in another tab */
      const was = LGS.shown === S.key, o = acctById(b.account_id), name = o ? acctName(o) : b.account_id; lgRemove(S); lgRefresh(); if (was) closeLogin();
      if (await ask(t("lg_one_h"), t("lg_one", name), null, t("lg_one_go", name)) && b.session_id) { const run = lgBySid(b.session_id) || lgAdd(b.account_id, o ? o.provider : S.provider, name, b.session_id, "running"); lgPoll(run); openLogin(run.key); }
      return;
    } else {
      S.state = "failed";
      S.message = b.code === "exported" ? t("lg_err_moved") : b.code === "no_litellm_url" ? errText(e) : e.status === 409 ? t("lg_err_cap", b.max_sessions || (state.loginCfg && state.loginCfg.max_sessions) || "?") : e.status === 503 ? t("lg_err_gw") : t("lg_err", e.status || "network");
      lgEnded(S);
    }
  }
  lgRefresh();
  lgPoll(S);
}
async function lgPoll(S) {
  if (S.polling || !S.sid) return;
  S.polling = true;
  let fails = 0;
  try {
    while (LGS.map.get(S.key) === S && LG_ACTIVE(S.state)) {
      try {
        const v = await apiGet("/api/v1/login/sessions/" + encodeURIComponent(S.sid) + "?after=" + S.seq + "&state=" + encodeURIComponent(S.state), 30000);
        if (LGS.map.get(S.key) !== S) return;
        fails = 0;
        let grew = false;
        for (const c of v.chunks || []) { if (c.seq > S.seq) { S.text += String(c.text); S.seq = c.seq; grew = true; } }
        if (S.text.length > 300000) S.text = S.text.slice(-260000);
        const changed = v.state !== S.state;
        if (changed) S.note = "";
        S.state = v.state; S.message = v.message || null;
        if (S.provider == null) S.provider = v.provider;
        if (changed || grew) lgRefresh(S);
        if (!LG_ACTIVE(v.state)) { lgEnded(S); lgRefresh(); return; }
      } catch (e) {
        if (LGS.map.get(S.key) !== S) return;
        const b = e.body || {};
        if (e.status === 404) { S.state = "expired"; S.message = t("lg_err_gone"); lgEnded(S); lgRefresh(); return; }
        if (e.status === 403 && b.code === "locked") { S.note = t("lg_err_locked"); lgRefresh(S); return; }
        if (++fails > 1) { S.note = t("lg_err", e.status || "network"); lgRefresh(S); }
        await new Promise(r => setTimeout(r, 2000));
      }
    }
  } finally { S.polling = false; }
}
/* After an unlock: resume polls that stopped on a `locked` answer. */
function lgResume() { for (const S of lgList()) if (LG_ACTIVE(S.state) && S.sid && !S.polling) { S.note = ""; lgPoll(S); } }
/* Sessions started elsewhere (another tab, before a reload) and sessions that are gone. */
let lgDiscovering = false;
async function lgDiscover() {
  const c = state.loginCfg;
  if (lgDiscovering || !c || !c.enabled || !(c.can_login || unlockGet())) return;
  lgDiscovering = true;
  try {
    const r = await apiGet("/api/v1/login/sessions");
    const seen = new Set();
    for (const x of r.sessions || []) {
      seen.add(x.session_id);
      if (lgBySid(x.session_id) || !LG_ACTIVE(x.state) || lgActiveFor(x.account_id)) continue;
      const a = acctById(x.account_id);
      lgPoll(lgAdd(x.account_id, x.provider, a ? acctName(a) : x.account_id, x.session_id, x.state));
    }
    for (const S of lgList()) if (S.sid && LG_ACTIVE(S.state) && !seen.has(S.sid)) { S.state = "expired"; S.message = t("lg_err_gone"); lgEnded(S); }
    lgRefresh();
  } catch (e) { /* the next round tries again */ }
  finally { lgDiscovering = false; }
}
/* Once a second: drop finished sessions after LG_KEEP_MS (a failed one stays while it is shown). */
function lgReap() {
  const now = Date.now();
  let gone = false;
  for (const S of lgList()) {
    if (!S.endAt || now < S.endAt) continue;
    if (LGS.ui && LGS.shown === S.key && S.state !== "succeeded") continue;
    lgRemove(S); gone = true;
  }
  if (gone) lgRefresh();
}
function lgCur() { return LGS.shown ? LGS.map.get(LGS.shown) || null : null; }
function lgShow(key) {
  const ui = LGS.ui;
  const prev = lgCur();
  if (prev && ui) prev.draft = isKeyProv(prev.provider) ? "" : ui.input.value; /* a key is not kept */
  LGS.shown = key;
  const S = lgCur();
  if (ui && S) { ui.input.value = S.draft || ""; ui.confirm.hidden = true; ui.jump = true; lgRefresh(); }
}
function trapKeys(modal, onEsc) {
  return e => {
    const top = [...document.querySelectorAll(".back")].pop(); if (!modal.isConnected || (top && !top.contains(modal))) return; /* only the dialog on top */
    if (e.key === "Escape") { e.preventDefault(); e.stopPropagation(); onEsc(); return; }
    if (e.key !== "Tab") return;
    const f = Array.from(modal.querySelectorAll("a[href],button,input,select,textarea,summary,[tabindex=\"0\"]")).filter(x => !x.disabled && x.offsetParent !== null), i = f.indexOf(document.activeElement);
    if (i < 0 || (e.shiftKey ? i === 0 : i === f.length - 1)) { e.preventDefault(); (e.shiftKey ? f[f.length - 1] : f[0]).focus(); }
  };
}
/* the page behind does not scroll while any dialog is open */
function holdScroll() { document.body.style.overflow = $(".back") ? "hidden" : ""; }
function askLoginPassword(err) {
  return new Promise(resolve => {
    const prev = document.activeElement, input = h("input", { type: "password", autocomplete: "off", "aria-label": t("lg_pw_label"), "aria-describedby": "pwI" });
    const ok = h("button", { type: "button", class: "btn primary" }, t("lg_pw_ok")), no = h("button", { type: "button", class: "btn" }, t("lg_no_pw"));
    const dlg = h("div", { class: "dlg small", role: "dialog", "aria-modal": "true", "aria-labelledby": "pwT" }, h("div", { class: "dlg-h" }, h("h2", { id: "pwT" }, t("lg_pw_title")), h("p", { id: "pwI" }, t("lg_pw_instr", unlockMinutes()))), h("div", { class: "dlg-b" }, h("div", { class: "inr" }, input), h("div", { class: "err", role: "alert" }, err)), h("div", { class: "dlg-f" }, no, ok));
    const back = h("div", { class: "back", id: "pwBack" }, dlg), done = v => { input.value = ""; document.removeEventListener("keydown", onKey, true); back.remove(); holdScroll(); if (prev && prev.isConnected) prev.focus({ preventScroll: true }); resolve(v); };
    const onKey = trapKeys(dlg, () => done(null)), submit = () => (input.value ? done(input.value) : input.focus());
    back.addEventListener("mousedown", e => { if (e.target === back) done(null); });
    ok.addEventListener("click", submit); no.addEventListener("click", () => done(null)); input.addEventListener("keydown", e => { if (e.key === "Enter" && !e.isComposing) { e.preventDefault(); submit(); } });
    document.addEventListener("keydown", onKey, true); document.body.append(back); holdScroll(); input.focus();
  });
}
function lgChip(S) {
  const bad = S.state === "failed" || S.state === "expired";
  return h("button", { type: "button", class: "lgc" + (bad ? " bad" : ""), "aria-current": String(!!LGS.ui && LGS.shown === S.key), on: { click: () => openLogin(S.key) } }, LG_ACTIVE(S.state) ? h("span", { class: "pulse", "aria-hidden": "true" }) : icon(bad ? "alert" : "check"), provIcon(S.provider), h("span", { class: "nm" }, S.name), t("lg_st_" + S.state));
}
let chromeSig = "";
function renderLoginChrome() {
  const list = lgList(), u = unlockGet(), min = u ? Math.max(1, Math.ceil((u.exp - Date.now()) / MIN)) : 0, sig = [lang, !!LGS.ui, min, ...list.map(S => S.key + S.state)].join();
  if (sig === chromeSig) return; chromeSig = sig; /* no DOM work on ticks that change nothing */
  const badge = clear($("#lgBadge")); badge.hidden = !list.length || !!LGS.ui; badge.setAttribute("aria-label", t("lg_strip")); if (!badge.hidden) badge.append(...list.map(lgChip));
  for (const b of [$("#lgLock"), LGS.ui && LGS.ui.lock]) if (b) { b.hidden = !u; b.title = t("lg_lock_t"); b.replaceChildren(icon("lock"), h("span", null, t("lg_lock", min))); }
}
function lgRefresh(S) {
  if (LGS.ui) { const list = lgList(), q = LGS.queue.length; clear(LGS.ui.strip); if (list.length > 1 || q) LGS.ui.strip.append(...list.map(lgChip)); if (q) LGS.ui.strip.append(h("button", { type: "button", class: "btn plain", title: t("lg_queue_t"), on: { click: () => { LGS.queue = []; lgRefresh(); LGS.ui.close.focus(); } } }, t("lg_queue", q))); if (!S || S.key === LGS.shown) lgSync(); }
  renderLoginChrome(); if (!S) renderRows();
}
function lgSync() {
  const ui = LGS.ui, S = lgCur(); if (!ui || !S) return;
  const key = isKeyProv(S.provider), codex = S.provider === "codex", act = LG_ACTIVE(S.state), run = S.state === "running" && !!S.sid, urls = findUrls(S.text).slice(-3), url = urls.filter(hostAllowed).pop();
  const bad = [...new Set(urls.filter(u => !hostAllowed(u)).map(urlHost))], code = codex ? findCode(S.text) : null;
  clear(ui.title).append(provIcon(S.provider), h("span", null, t(key ? "lk_title" : "lg_dtitle", S.name))); ui.sub.textContent = t(key ? "lk_sub" : "lg_dsub");
  /* an API key: nothing but the field, and what happens to the key */
  for (const e of ui.cli) e.hidden = key; ui.two.classList.toggle("solo", key); ui.cancel.textContent = t(key ? "ac_cancel" : "lg_cancel"); ui.keyNote.hidden = !key; ui.plain.hidden = !(key && S.provider === "litellm" && state.loginCfg && state.loginCfg.litellm === "http");
  ui.keyNote.textContent = key ? t(S.provider === "litellm" ? "lk_note_l" : "lk_note_o") : ""; ui.input.type = key ? "password" : "text"; ui.input.setAttribute("aria-label", t(key ? "lk_key" : "lg_input_l")); ui.send.textContent = t(key ? "lk_save" : "lg_send");
  /* rebuilt only when they change, so focus and the "copied" label survive new output */
  const sig = [S.key, url, bad, code].join("|");
  if (ui.sig !== sig) {
    ui.sig = sig;
    clear(ui.links).append(url ? h("a", { class: "btn primary big", href: url, target: "_blank", rel: "noopener noreferrer", title: url }, icon("ext"), t("lg_open_big", urlHost(url))) : h("div", { class: "ph" }, t("lg_wait_link")));
    for (const hn of bad) ui.links.append(h("div", { class: "lwarn", role: "alert" }, t("lg_warn_host", hn)));
    clear(ui.code).hidden = !codex;
    if (codex) { const b = h("button", { type: "button", class: "btn", on: { click: () => copyText(code).then(() => { b.textContent = t("lg_copied"); setTimeout(() => { b.textContent = t("lg_copy"); }, 1500); }).catch(() => { /* the code stays visible */ }) } }, t("lg_copy")); ui.code.append(...(code ? [h("b", null, code), b] : [h("span", { class: "quiet" }, t("lg_wait_code"))])); }
  }
  ui.s2.textContent = t(key ? "lk_s" : codex ? "lg_s2_dev" : "lg_s2");
  /* codex needs no pasted code; the input stays reachable under "type directly" in case the CLI asks */
  const home = codex ? ui.raw : ui.slot; if (ui.inr.parentNode !== home) home.append(ui.inr);
  ui.raw.hidden = !codex; ui.input.placeholder = t(key ? "lk_ph" : codex ? "lg_raw_ph" : "lg_input_ph");
  /* input is only possible while the CLI is actually running (the hub refuses input while queued) */
  const off = ui.input.disabled; ui.input.disabled = ui.send.disabled = !run;
  if (run && off && !codex && (!ui.dlg.contains(document.activeElement) || document.activeElement === ui.close)) ui.input.focus();
  ui.cancel.hidden = !act; if (!act) ui.ask.hidden = true;
  lgState(S); lgOutput(S);
}
function lgState(S) {
  const bad = S.state === "failed" || S.state === "expired", msg = S.note || (S.state === "queued" ? t("lg_st_queued_d") : S.state === "succeeded" ? t(isKeyProv(S.provider) ? "lk_done" : "lg_done") : bad && S.message ? t("lg_st_" + S.state) + ": " + S.message : "");
  const el = clear(LGS.ui.state); el.className = "lst" + (bad ? " bad" : ""); el.append(LG_ACTIVE(S.state) ? h("span", { class: "pulse", "aria-hidden": "true" }) : icon(bad ? "alert" : S.state === "cancelled" ? "pause" : "check"), msg || t("lg_st_" + S.state));
}
function lgOutput(S) {
  const ui = LGS.ui, pane = ui.term, atBottom = pane.scrollTop + pane.clientHeight >= pane.scrollHeight - 30; let last = 0;
  clear(pane);
  if (!S.text) pane.append(h("span", { class: "quiet" }, LG_ACTIVE(S.state) ? t("lg_wait_out") : ""));
  for (const m of S.text.matchAll(URL_RE)) { const u = trimUrl(m[0]); pane.append(S.text.slice(last, m.index), /^https:\/\//i.test(u) ? h("a", { href: u, target: "_blank", rel: "noopener noreferrer" }, u) : u); last = m.index + u.length; }
  pane.append(S.text.slice(last)); if (atBottom || ui.jump) { pane.scrollTop = pane.scrollHeight; ui.jump = false; }
}
/* Open the dialog (if closed) on session `key`. */
function openLogin(key) {
  if (LGS.ui) { lgShow(key); return; }
  const btn = (cls, k) => h("button", { type: "button", class: "btn " + cls }, t(k)), step = (n, head, ...kids) => h("div", { class: "step" }, h("span", { class: "no", "aria-hidden": "true" }, n), h("div", null, head, kids));
  const ui = { prev: document.activeElement, title: h("h2", { id: "lgT" }), sub: h("p"), strip: h("div", { class: "strip", role: "group", "aria-label": t("lg_strip") }), links: h("div"), slot: h("div"), raw: h("details", { class: "more", hidden: true }, h("summary", null, t("lg_raw"))), jump: true, s2: h("h3"), code: h("div", { class: "dcode" }), state: h("span"), term: h("pre", { class: "term", tabindex: "0", "aria-label": t("lg_out") }),
    input: h("input", { type: "text", autocomplete: "off", autocapitalize: "off", spellcheck: "false", "aria-label": t("lg_input_l"), placeholder: t("lg_input_ph"), disabled: true }), send: btn("", "lg_send"), cancel: btn("", "lg_cancel"), close: btn("", "lg_close"), lock: btn("plain l", "lg_lock"), yes: btn("fix", "lg_yes"), no: btn("", "lg_no") };
  ui.inr = h("div", { class: "inr" }, ui.input, ui.send); ui.ask = h("div", { class: "ask", role: "alertdialog", "aria-label": t("lg_confirm"), hidden: true }, h("span", null, t("lg_confirm")), ui.no, ui.yes); ui.confirm = ui.ask; ui.close.title = t("lg_close_t");
  ui.keyNote = h("p", { class: "quiet", hidden: true }); ui.plain = h("div", { class: "lwarn", role: "note", hidden: true }, t("lk_http"));
  const one = step(1, h("h3", null, t("lg_s1")), h("p", null, t("lg_s1_hint")), ui.links), two = step(2, ui.s2, ui.slot, ui.code), outT = h("b", null, t("lg_out"));
  ui.cli = [one, two.firstChild, outT, ui.term]; ui.two = two;
  ui.dlg = ui.modal = h("div", { class: "dlg", role: "dialog", "aria-modal": "true", "aria-labelledby": "lgT" }, h("div", { class: "dlg-h" }, ui.title, ui.sub), ui.strip,
    h("div", { class: "dlg-b" }, one, two, ui.keyNote, ui.plain, h("div", { class: "cli-h" }, outT, h("span", { role: "status", "aria-live": "polite" }, ui.state)), ui.term, ui.raw),
    h("div", { class: "dlg-f" }, ui.ask, ui.lock, ui.cancel, ui.close));
  ui.back = h("div", { class: "back", id: "lgBack" }, ui.dlg);
  const send = async () => {
    const S = lgCur(); if (!S || !S.sid || ui.input.disabled) return;
    const line = ui.input.value; ui.input.value = ""; S.draft = "";
    try { await apiPost("/api/v1/login/sessions/" + encodeURIComponent(S.sid) + "/input", { line }); S.note = t(isKeyProv(S.provider) ? "lk_sent" : "lg_sent"); }
    catch (e) { const b = e.body || {}; S.note = e.status === 403 && b.code === "locked" ? t("lg_err_locked") : t("lg_err", e.status || "network"); }
    if (LGS.ui && LGS.shown === S.key) lgState(S);
  };
  ui.input.addEventListener("input", () => { const S = lgCur(); if (S && !isKeyProv(S.provider)) S.draft = ui.input.value; });
  ui.send.addEventListener("click", send); ui.input.addEventListener("keydown", e => { if (e.key === "Enter" && !e.isComposing) { e.preventDefault(); send(); } });
  ui.cancel.addEventListener("click", () => { const S = lgCur(); if (S && isKeyProv(S.provider)) { ui.yes.click(); return; } ui.ask.hidden = false; ui.no.focus(); }); ui.no.addEventListener("click", () => { ui.ask.hidden = true; ui.cancel.focus(); });
  ui.yes.addEventListener("click", async () => {
    ui.ask.hidden = true; const S = lgCur(); if (!S) return;
    ui.close.focus();
    if (S.sid) { try { await apiPost("/api/v1/login/sessions/" + encodeURIComponent(S.sid) + "/cancel"); } catch (e) { /* the poll shows the outcome */ } }
    else { S.state = "cancelled"; S.message = null; lgEnded(S); lgRefresh(); }
  });
  ui.close.addEventListener("click", closeLogin); ui.lock.addEventListener("click", lockNow); ui.back.addEventListener("mousedown", e => { if (e.target === ui.back) closeLogin(); });
  LGS.hidden = false; const trap = trapKeys(ui.dlg, () => { if (ui.ask.hidden) closeLogin(); else ui.ask.hidden = true; }); ui.onKey = e => { if (!$("#pwBack")) trap(e); };
  document.addEventListener("keydown", ui.onKey, true); LGS.ui = ui; document.body.append(ui.back); holdScroll(); chromeSig = ""; lgShow(key);
  if (!ui.dlg.contains(document.activeElement)) ui.close.focus();
}
/* "Hide" only hides the dialog: sessions keep running. */
function closeLogin() {
  const ui = LGS.ui; if (!ui) return; const S = lgCur(); if (S) S.draft = isKeyProv(S.provider) ? "" : ui.input.value; ui.input.value = "";
  document.removeEventListener("keydown", ui.onKey, true); ui.back.remove(); LGS.ui = null; LGS.hidden = true; holdScroll(); lgReap(); lgRefresh();
  const f = ui.prev && ui.prev.getAttribute && ui.prev.getAttribute("data-f"); if (ui.prev && ui.prev.isConnected) ui.prev.focus({ preventScroll: true }); else if (f) focusF(f);
}

async function loadLoginCfg() {
  if (!isPerson() && !oldWay()) { state.loginCfg = null; return; }
  try { state.loginCfg = await apiGet("/api/v1/login/config"); } catch (e) { state.loginCfg = null; }
  /* the hub no longer knows the stored token (expired, revoked, hub restarted) */
  if (state.loginCfg && (state.loginCfg.enabled || state.loginCfg.manage_enabled) && unlockGet() && state.loginCfg.unlock_secs_left == null) unlockClear();
  else if (state.loginCfg && state.loginCfg.unlock_secs_left) unlockSync(state.loginCfg.unlock_secs_left);
}

