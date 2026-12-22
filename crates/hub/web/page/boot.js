/* ---------- 12. boot ---------- */
/* what depends on the account data: the wall in monitor mode, else the page */
function renderData() {
  if (BD.on) { renderBoard(); return; }
  if (UI.screen === "admin") { admRender(true); renderLoginChrome(); return; }
  if (UI.screen === "team") { teamRender(true); renderLoginChrome(); return; }
  if (UI.screen === "help") return;
  if (UI.screen !== "dash") return;
  renderLead(); renderToolbar(); renderRows(); renderLoginChrome(); renderStale(); renderMoved();
}
let accLoading = false, accLastLoad = 0, discovered = false;
async function loadAccounts(manual) {
  if ((accLoading && !manual) || UI.lost || ME.access === "none" || AUTH.includes(UI.screen)) return;
  accLoading = true; const who = meKey();
  const btn = $("#btnRefresh"); btn.classList.add("spin");
  const wasDown = state.failing;
  try {
    const [me, j] = await Promise.all([apiGet("/api/v1/me"), apiGet("/api/v1/accounts"), BD.on ? null : loadLoginCfg()]); /* no login controls on the wall */
    if (who !== meKey() || !applyMe(me)) { accLoading = false; btn.classList.remove("spin"); return; } /* somebody else is looking by now, or may see other things */
    state.data = { accounts: (j.accounts || []).map(norm) };
    state.fetchedAt = Date.now(); state.failing = false; state.build = j.page_build; state.exported = j.exported_at || null; state.forecast = j.forecast !== false; state.boardCols = Number.isInteger(j.board_columns) ? j.board_columns : 0;
    renderData();
    if (!BD.on && !discovered) { discovered = true; lgDiscover(); }
    boardReload();
  } catch (e) {
    if (previewing() && (e.status === 403 || e.status === 404)) { accLoading = false; btn.classList.remove("spin"); if (VIEW.as) lookBack(errText(e)); return; } /* suspended or deleted meanwhile */
    if (e.status === 401 || e.status === 403) { accLoading = false; accLastLoad = Date.now(); btn.classList.remove("spin"); return; } /* see refused() */
    state.failing = true; if (BD.on) { if (!wasDown) renderBoard(); } else if (UI.screen === "admin") admRender(true); else if (!state.data) renderLead();
  }
  accLoading = false; accLastLoad = Date.now();
  if (DEMO_STATE === "offline" && !state.failing) { state.fetchedAt -= 7 * MIN; accLastLoad = 0; }
  btn.classList.remove("spin"); renderBanner();
}
/* While a login runs or an account is syncing after one, refresh every 3 s instead of 30 s. */
function accountsFast() { return lgAnyActive() || !!(state.data && state.data.accounts.some(a => a.login_state)); }
/* The only 1 s timer: text of visible countdowns; everything else runs on data or on a passed reset.
   Countdowns pause while the tab is hidden (resynced on return, see init). */
function tick() {
  const now = Date.now();
  if (!document.hidden && cdTick(false)) renderAfterReset();
  renderBanner(); lgReap(); renderLoginChrome();
  if (useExpire(now)) renderData();
  if (UI.retry && now - accLastLoad >= BD_RETRY_MS) { accLastLoad = now; openPage(); return; }
  if (UI.lost && now - accLastLoad >= BD_RETRY_MS) { accLastLoad = now; meLoad().catch(() => { /* tried again */ }); } /* signed in in another tab? */
  if (BD.on) boardTick(now);
  const every = BD.on && state.failing ? BD_RETRY_MS : accountsFast() ? 3000 : 30000;
  if (!accLoading && now - accLastLoad >= every) { loadAccounts(); if (UI.screen === "admin" && !document.hidden) admLoad(); if (UI.screen === "team" && !document.hidden) teamLoad(); }
}
function renderAfterReset() { if (BD.on) renderBoard(); else { renderLead(); renderRows(); } }
function renderAll() { renderChrome(); if (AUTH.includes(UI.screen)) { renderAuth(); return; } if (UI.screen === "admin") { admRender(); renderLoginChrome(); return; } if (UI.screen === "team") { teamRender(); renderLoginChrome(); return; } if (UI.screen === "help") { helpRender(); return; } renderLead(); renderToolbar(); renderRows(); renderStats(); renderBanner(); renderLoginChrome(); renderStale(); renderMoved(); }
/* normal page: the saved choice, else the system's; monitor mode keeps its own */
function applyTheme() {
  let th = BD.on ? boardTheme() : store("sw-theme");
  if (th !== "light" && th !== "dark") th = matchMedia("(prefers-color-scheme:dark)").matches ? "dark" : "light";
  document.documentElement.setAttribute("data-theme", th);
}

function init() {
  state.hs = loadHs();
  /* installable as an app (manifest in head.html): browsers want a service worker, which runs on HTTPS and localhost only */
  if (window.isSecureContext && "serviceWorker" in navigator) navigator.serviceWorker.register("/sw.js").catch(() => { /* not installable here */ });
  mountIcons(); $("#brandTop").replaceChildren(brandEl());
  $("#btnTheme").addEventListener("click", () => {
    const next = effectiveTheme() === "dark" ? "light" : "dark";
    document.documentElement.setAttribute("data-theme", next); store("sw-theme", next); renderChrome(); if (UI.screen === "admin") admRender(); if (UI.screen === "team") teamRender(); if (UI.screen === "team") teamRender();
  });
  matchMedia("(prefers-color-scheme:dark)").addEventListener("change", () => { applyTheme(); renderChrome(); if (UI.screen === "admin") admRender(true); if (UI.screen === "team") teamRender(true); });
  $("#btnLang").addEventListener("click", () => { lang = lang === "ko" ? "en" : "ko"; store("sw-lang", lang); renderAll(); });
  $("#btnRefresh").addEventListener("click", () => { loadAccounts(true); loadStats(); });
  $("#q").addEventListener("input", e => { state.q = e.target.value; renderRows(); });
  $("#lgLock").addEventListener("click", lockNow);
  $("#btnAccts").addEventListener("click", () => openAccounts());
  $("#btnAdmin").addEventListener("click", () => admGo("users")); $("#btnTeam").addEventListener("click", () => teamGo("acct")); $("#btnSign").addEventListener("click", () => show("signin", true));
  addEventListener("popstate", openPage);
  document.addEventListener("click", e => { if (state.addOpen && !e.target.closest(".menu-w")) { state.addOpen = false; renderStrip(); } });
  document.addEventListener("keydown", e => { if (e.key === "Escape" && state.addOpen) { state.addOpen = false; renderStrip(); focusF("add"); } });
  if (DEMO_MODE && params.get("login") && params.get("board") !== "1") { /* ?demo=1&login=<id>[,<id>...] starts logins for review */
    const ids = params.get("login").split(",").filter(Boolean);
    const wait = setInterval(async () => {
      if (!state.data || !state.loginCfg) return;
      clearInterval(wait);
      for (const id of ids) { const a = acctById(id); if (a) await beginLogin(a); }
    }, 100);
    setTimeout(() => clearInterval(wait), 5000);
  }
  /* another tab unlocked or locked */
  addEventListener("storage", e => {
    if (e.key !== UNLOCK_KEY || BD.on) return;
    if (unlockGet()) { if (state.loginCfg) { state.loginCfg.can_login = !!state.loginCfg.enabled; state.loginCfg.can_manage = true; } renderLoginChrome(); lgResume(); lgDiscover(); }
    else loadLoginCfg().then(renderLoginChrome);
  });
  setInterval(() => { if (LGS.map.size && !BD.on) lgDiscover(); }, 15000);
  renderChrome(); initBoard(); openPage();
  setInterval(() => { if (state.stats.offset === 0 && !BD.on && UI.screen === "dash" && !UI.lost) loadStats(); }, 300000);
  setInterval(tick, 1000);
  document.addEventListener("visibilitychange", () => { if (!document.hidden && cdTick(true)) renderAfterReset(); });
}
init();
