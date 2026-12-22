/* ---------- 3. data path (real API) ---------- */
const params = new URLSearchParams(location.search);
const DEMO_MODE = params.get("demo") === "1";
/* ?demo=1&state=faults|empty|many|offline|spent and &n=<count> vary the demo data */
const DEMO_STATE = DEMO_MODE ? params.get("state") || "" : "";
/* Build id of this page, filled in by the hub when it serves "/"; compared with `page_build`
   from /api/v1/accounts to notice a newer deployment. */
const PAGE_BUILD = "__PAGE_BUILD__";
const PAGE_BUILD_SET = !PAGE_BUILD.startsWith("__");
const WEEK_PAST_DIR = -1; /* week offset: 0 = current week, -1 = previous week */

/* Every request carries X-Aiscouter-Request (a cross-site page cannot send it without a CORS
   preflight, which the hub never allows). The value 2 keeps a 401 from opening the browser's own
   password dialog. Who is asking is an HttpOnly session cookie; the page never sees it. */
/* Only while there is no admin yet, login actions are unlocked with a short-lived token from POST /login/unlock. The login password
   itself is never stored: only the token and its expiry, in localStorage (shared by the tabs of
   this origin), removed when it expires, when the hub answers `locked`, or on "lock". */
/* Key name predates the rename; kept so an existing unlock survives the upgrade. */
const UNLOCK_KEY = "subwatch.login-unlock.v1";
let UNLOCK_MEM = null; /* used only if localStorage is unavailable */
function unlockGet() {
  let u = UNLOCK_MEM;
  try { const raw = localStorage.getItem(UNLOCK_KEY); u = raw ? JSON.parse(raw) : null; } catch (e) { /* memory fallback */ }
  if (u && typeof u.token === "string" && /^[0-9a-f]{64}$/i.test(u.token) && Number(u.exp) > Date.now()) return u;
  if (u) unlockClear();
  return null;
}
function unlockSave(u) { UNLOCK_MEM = u; try { localStorage.setItem(UNLOCK_KEY, JSON.stringify(u)); UNLOCK_MEM = null; } catch (e) { /* memory fallback */ } }
function unlockSet(token, secs) { unlockSave({ token: String(token), exp: Date.now() + Number(secs) * 1000 }); }
function unlockSync(secsLeft) { const u = unlockGet(); if (u) unlockSave({ token: u.token, exp: Date.now() + Number(secsLeft) * 1000 }); }
/* a successful login action slides the expiry on the hub; mirror it */
function unlockTouch() { const u = unlockGet(), c = state.loginCfg; if (u && c && c.unlock_secs) unlockSave({ token: u.token, exp: Math.max(u.exp, Date.now() + c.unlock_secs * 1000) }); }
function unlockClear() { UNLOCK_MEM = null; try { localStorage.removeItem(UNLOCK_KEY); } catch (e) { /* ignore */ } }
const isLoginPath = path => /\/api\/v1\/(login|manage)\//.test(path);
const extendsUnlock = (method, path) => isLoginPath(path) && !/\/login\/(config|sessions|unlock|lock)(\?|$)/.test(path) && !(method === "GET" && /\/manage\/accounts$/.test(path));
function cfgLocked() { const c = state.loginCfg; if (c) { c.can_login = c.can_manage = false; c.unlock_secs_left = null; } }
async function apiCall(method, path, body, timeoutMs) {
  const u = oldWay() && isLoginPath(path) && !/\/login\/unlock(\?|$)/.test(path) ? unlockGet() : null;
  try {
    const r = await apiRaw(method, path, body, timeoutMs, u ? u.token : null);
    if (u && extendsUnlock(method, path)) unlockTouch();
    return r;
  } catch (e) {
    if (e.status === 401 && oldWay() && isLoginPath(path)) { e.status = 403; e.body = { code: "locked" }; } /* the unlock has run out */
    refused(e, path);
    if (e.status === 403 && e.body && e.body.code === "locked") {
      unlockClear();
      cfgLocked(); setTimeout(renderLoginChrome, 0);
    }
    throw e;
  }
}
async function apiRaw(method, path, body, timeoutMs, token) {
  if (DEMO_MODE) return DEMO.handle(path, method, body, token);
  const ctl = new AbortController();
  const timer = setTimeout(() => ctl.abort(), timeoutMs || 12000);
  const headers = { Accept: "application/json", "X-Aiscouter-Request": "2" };
  /* signing in on a monitor link is somebody signing in, not the link */
  const sign = /\/sign(in|out)$/.test(path);
  if (VIEW.monitor) { if (!sign) headers["X-Aiscouter-Monitor"] = VIEW.monitor; } else if (VIEW.as && !sign) headers["X-Aiscouter-View-As"] = VIEW.as;
  if (method !== "GET") { headers["Content-Type"] = "application/json"; if (body === undefined) body = {}; }
  if (token) headers["X-Aiscouter-Unlock"] = token;
  try {
    const r = await fetch(path, { method, signal: ctl.signal, headers, cache: "no-store", body: body === undefined ? undefined : JSON.stringify(body) });
    if (!r.ok) {
      let j = null; try { j = await r.json(); } catch (e) { /* not json */ }
      const err = new Error("HTTP " + r.status); err.status = r.status; err.body = j; err.wait = Number(r.headers.get("retry-after")) || 0; throw err;
    }
    if (/octet-stream|text\/csv/.test(r.headers.get("content-type") || "")) return { blob: await r.blob(), name: ((r.headers.get("content-disposition") || "").match(/filename="([\w.-]+)"/) || [])[1] };
    return r.status === 204 ? null : await r.json();
  } finally { clearTimeout(timer); }
}
const apiGet = (path, timeoutMs) => apiCall("GET", path, undefined, timeoutMs);
const apiPost = (path, body) => apiCall("POST", path, body || {});

