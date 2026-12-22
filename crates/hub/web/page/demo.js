/* ---------- 4. demo generator (client-side only, ?demo=1) ---------- */
const DEMO = (() => {
  function rng(seed) { let a = seed >>> 0; return () => { a |= 0; a = (a + 0x6D2B79F5) | 0; let x = Math.imul(a ^ (a >>> 15), 1 | a); x = (x + Math.imul(x ^ (x >>> 7), 61 | x)) ^ x; return ((x ^ (x >>> 14)) >>> 0) / 4294967296; }; }
  const HR = HOUR, DAY = DAY_MS, iso = ms => new Date(ms).toISOString();
  let ACC = null, calls = 0;
  const scenario = DEMO_STATE;
  /* label, mailbox, plan, weekly %, weekly reset (days from now), Fable %, 5h % (null = no 5h limit), 5h reset (hours) */
  const BASE = [
    ["research", "research", "Ultra", 38, 4.62, 21, 42, 3.2],
    ["design-02", "design", "Team", 57, 2.31, 40, 0, null],
    ["platform-02", "platform", "Ultra", 66, 5.4, 52, 71, 1.35],
    ["platform-01", "platform", "Team", 84, 1.2, 33, null, null],
    ["web-01", "web", "Team", 91, 3.05, 40, 0, null],
    ["sandbox", "sandbox", "Team", 73, 2.9, 30, 0, null, "auth"],
    ["qa", "qa", "Team", 100, 0.7, 12, 0, null],
    ["docs", "docs", "Team", 100, 4.1, 8, null, null],
    ["mobile-02", "mobile", "Ultra", 100, 2.36, 64, 0, null],
    ["data-01", "data01", "Ultra", 97, 5.9, 71, 0, null],
    ["support", "support", "Team", 100, 1.9, 5, 0, null],
    ["ops-night", "ops", "Ultra", 92, 3.4, 47, 100, 0.94],
    ["web-02", "web", "Ultra", 100, 0.21, 88, 0, null],
    ["design-01", "design", "Ultra", 100, 0.83, 76, 0, null],
    ["mobile-01", "mobile", "Team", 100, 1.24, 40, 0, null],
    ["backend-02", "backend02", "Team", 100, 2.33, 58, 0, null],
    ["backend-01", "backend01", "Ultra", 100, 2.38, 100, 0, null],
    ["data-02", "data02", "Ultra", 100, 3.72, 35, 0, null],
    ["release", "release", "Team", 100, 6.44, 61, null, null],
    ["partner-demo", "partner", "Team", 90, 3.8, 22, 0, null, "stale"],
    /* Codex: only a weekly window, no 5h window and no per-model limit */
    ["research", "research", "pro", 16, 5.3, null, null, null, null, "codex", [10]],
    ["design", "design", "pro", 50, 2.8, null, null, null, null, "codex"],
    ["studio", "studio", "pro", 100, 4.4, null, null, null, null, "codex", [2, 9]], /* spent, two usage-reset credits */
    /* added by users; the last value is the owner */
    ["하늘 개인", "haneul", "pro", 34, 3.6, 12, 18, 2.4, null, "claude", null, "p-haneul"],
    ["하늘 Codex", "haneul", "plus", 62, 1.8, null, null, null, null, "codex", null, "p-haneul"],
    ["서준 Max", "seojun", "max_5x", 71, 2.2, 48, 55, 1.1, null, "claude", null, "p-seojun"],
    ["daniel-side", "daniel", "pro", 8, 6.1, 3, 0, null, null, "claude", null, "p-daniel"],
    ["유나 연구용", "yuna", "pro", 45, 4.9, 20, 0, null, "auth", "claude", null, "p-yuna"],
    ["정민 개인", "jungmin", "max_5x", 27, 5.2, 14, 9, 3.4, null, "claude", null, "p-jungmin"],
  ];
  /* API keys: service, name, amounts, days until the budget starts again */
  const API = [["openrouter", "chatbot", { day: 1.84, week: 9.2, month: 46.31, total: 212.4, period: 46.31, limit: 50 }, 9.4], ["openrouter", "eval", { day: .42, week: 3.1, month: 12.75, total: 96.02 }], ["litellm", "backend", { period: 61.7, limit: 200 }, 3.2], ["litellm", "batch", { period: 30.4, limit: 30 }, .6]];
  function build() {
    const now = Date.now(), r = rng(20261201);
    let rows = BASE.map(x => x.slice());
    if (scenario === "empty") rows = [];
    if (scenario === "spent") rows = rows.map((x, i) => { if (x[8]) return x; if (x[3] < 100) { x[3] = 100; x[4] = 0.3 + ((i * 1.37) % 6.2); } return x; });
    if (scenario === "faults") {
      const bad = { "design-02": "auth", docs: "auth", "data-01": "auth", "mobile-01": "auth", studio: "auth", "web-01": "stale", "backend-02": "stale", support: "error", "qa": "rate" };
      rows.forEach(x => { if (bad[x[0]]) x[8] = bad[x[0]]; });
    }
    if (scenario === "many" || Number(params.get("n")) > rows.length) {
      for (let i = 22; i < 38; i++) { const spent = r() < .5; rows.push(["team-" + pad2(i - 21), "team" + pad2(i - 21), r() < .5 ? "Ultra" : "Team", spent ? 100 : Math.round(88 + r() * 11), .3 + r() * 6.5, Math.round(r() * 90), 0, null]); }
      for (let i = 1; i <= 21; i++) rows.push(["codex-" + pad2(i), "codex" + pad2(i), "pro", r() < .4 ? 100 : Math.round(r() * 99), .2 + r() * 6.7, null, null, null, i === 7 ? "auth" : null, "codex"]);
    }
    if (Number(params.get("n"))) rows = rows.slice(0, Number(params.get("n")));
    const keys = scenario === "empty" || Number(params.get("n")) ? [] : API;
    ACC = rows.map((x, n) => {
      const [label, box, plan, uw, dw, fable, u5, h5, fault, prov, credits, owner] = x, wk = iso(now + dw * DAY);
      const a = { owner: owner || null, id: (prov || "claude") + "-" + pad2(n + 1), provider: prov || "claude", label, email: box + "@example.com", plan, status: "ok", error: null, stale: false, lastOkAgo: 0, credits: credits || null, collAgo: ((n * 37) % 170) * 1000,
        enabled: true, windows: [u5 == null ? null : { kind: "five_hour", label: "5h", used_percent: u5, resets_at: h5 == null ? null : iso(now + h5 * HR) }, { kind: "weekly", label: "7d", used_percent: uw, resets_at: wk }].filter(Boolean) };
      if (fable != null) a.windows.push({ kind: "weekly_model:fable", label: "7d Fable", used_percent: fable, resets_at: wk });
      if (fault === "auth") { a.status = "auth_error"; a.error = "401 unauthorized: session expired"; a.lastOkAgo = (2 + n % 5) * HR; }
      if (fault === "error") { a.status = "error"; a.error = "usage endpoint returned HTTP 502 three times in a row"; a.lastOkAgo = 40 * MIN; }
      if (fault === "rate") { a.status = "rate_limited"; a.error = "usage endpoint throttled (429)"; }
      if (fault === "stale") { a.stale = true; a.collAgo = a.lastOkAgo = (52 + n * 9) * MIN; }
      return a;
    }).concat(keys.map(([provider, label, spend, days, fault]) => { const s = Object.assign({ currency: "USD" }, spend); if (s.limit != null) s.remaining = s.limit - s.period;
      return { owner: null, id: provider + "-" + label, provider, label, email: null, plan: null, status: fault ? "auth_error" : "ok", error: fault ? "the API key was rejected (401): enter the key again" : null, stale: false, lastOkAgo: fault ? 3 * HR : 0, credits: null, collAgo: 40000, enabled: true, spend: s,
        windows: s.limit != null ? [{ kind: "budget", label: "", used_percent: Math.round(s.period / s.limit * 1000) / 10, resets_at: days ? iso(now + days * DAY) : null }] : [] }; }));
    return ACC;
  }
  let seeded = false;
  /* the hub's forecast, here from the average pace since the window began */
  function runsOut(a, w, now) {
    const len = w.kind === "five_hour" ? 5 * HR : w.kind === "weekly" ? 7 * DAY : w.kind === "budget" ? 30 * DAY : 0, rs = ts(w.resets_at);
    if (!DEMO_P.forecast() || !len || !rs || rs <= now || now - rs + len < (w.kind === "five_hour" ? HR / 2 : DAY) || a.status !== "ok" || a.stale || !a.enabled || !w.used_percent || a.windows.some(x => x.used_percent >= 100)) return w;
    const at = now + (100 - w.used_percent) / w.used_percent * (now - rs + len);
    return at < rs ? Object.assign({}, w, { runs_out_at: iso(at) }) : w;
  }
  function accounts() {
    const now = Date.now(), list = ACC || build();
    /* one watch already set, on the second account to open */
    if (!seeded && watchOk()) { seeded = true; const w = list.filter(a => DEMO_P.sees(a) && a.windows.some(x => x.kind === "weekly" && x.used_percent >= 100)).sort((x, y) => Date.parse(x.windows.find(w => w.kind === "weekly").resets_at) - Date.parse(y.windows.find(w => w.kind === "weekly").resets_at))[1]; if (w) WATCH.set(w.id, { at: now - 40 * MIN, until: Date.parse(w.windows.find(x => x.kind === "weekly").resets_at) }); }
    return { exported_at: movedAt ? iso(movedAt) : undefined, generated_at: iso(now), stale_after_secs: 900, /* ?demo=1&stale=1 simulates a newer deployment */
      page_build: params.get("stale") === "1" ? "demo-newer-build" : PAGE_BUILD, forecast: DEMO_P.forecast(), board_columns: params.has("cols") ? Number(params.get("cols")) : 10,
      accounts: list.filter(a => !a.deleting && DEMO_P.sees(a)).map(a => Object.assign(DEMO_P.fields(a), watchOk() ? { watched: WATCH.has(a.id) } : {}, { login_state: loginState(a, now), account_id: a.id, provider: a.provider, label: a.label, email: DEMO_P.hides(a) ? null : a.email, plan: a.plan, status: a.status, error: DEMO_P.hides(a) ? null : a.error,
        collected_at: iso(now - a.collAgo), last_ok_at: a.never ? null : iso(now - (a.lastOkAgo || a.collAgo)), stale: a.stale && a.enabled, spend: a.spend, enabled: a.enabled, agent_version: "0.1.0", windows: a.windows.map(w => runsOut(a, w, now)),
        reset_credits: a.credits ? { available: a.credits.length, expires_at: a.credits.map(d => iso(now + d * DAY + 3 * HR)) } : undefined })) };
  }
  function history(id, kind) {
    const a = (ACC || build()).find(x => x.id === id), w = a && a.windows.find(x => x.kind === kind);
    if (!w) return { points: [] };
    const now = Date.now(), r = rng(id.split("").reduce((s, c) => s * 31 + c.charCodeAt(0), 7)), pts = [], start = now - 7 * DAY, step = kind !== "five_hour" ? HR : 10 * MIN;
    const put = (tt, u) => pts.push({ t: Math.floor(tt / 1000), used_percent: Math.round(clamp(u, 0, 100) * 10) / 10, resets_at: null });
    const work = tt => { const d = new Date(tt), hh = d.getHours(), we = d.getDay() % 6 === 0 ? .25 : 1; return we * (hh < 8 ? .04 : hh < 19 ? 1 : .4); };
    if (kind !== "five_hour") {
      const rs = w.resets_at ? Math.min(ts(w.resets_at), now + 3 * DAY) : now + DAY, s0 = rs - 7 * DAY, acc = []; let s = 0, before = 0;
      for (let tt = s0 - 7 * DAY; tt < s0; tt += step) { before += work(tt); acc.push([tt, before]); }
      for (const [tt, v] of acc) if (tt >= start) put(tt, 100 * Math.min(1, v / before * 1.12));
      const cur = []; for (let tt = s0; tt <= now; tt += step) { s += work(tt) * (.5 + r()); cur.push([tt, s]); }
      const full = w.used_percent >= 100 ? 1.25 : 1; for (const [tt, v] of cur) put(tt, w.used_percent * full * v / (s || 1));
      return { points: pts };
    }
    const busy = .35 + r() * .5; let tt = start;
    const curStart = w.resets_at ? ts(w.resets_at) - 5 * HR : now;
    while (tt < curStart) {
      if (r() < work(tt) * busy * .12) { const peak = 25 + r() * 85, end = Math.min(tt + 5 * HR, curStart); for (let k = tt; k < end; k += step) put(k, peak * Math.pow((k - tt) / (5 * HR), .8)); put(end, 0); tt = end + step; } else { put(tt, 0); tt += step; }
    }
    if (w.resets_at) for (let k = curStart; k <= now; k += step) put(k, w.used_percent * Math.pow((k - curStart) / Math.max(1, now - curStart), .8)); else put(now, 0);
    return { points: pts };
  }
  function weekStats(offset) {
    const list = ACC || build();
    const weeksBack = Math.max(0, offset * WEEK_PAST_DIR); /* weeks back, >= 0 */
    const n = new Date(); n.setHours(0, 0, 0, 0);
    const monday = new Date(n); monday.setDate(n.getDate() - ((n.getDay() + 6) % 7) - 7 * weeksBack);
    const days = [], dts = [];
    for (let d = 0; d < 7; d++) { const x = new Date(monday); x.setDate(monday.getDate() + d); dts.push(x); days.push(x.getFullYear() + "-" + pad2(x.getMonth() + 1) + "-" + pad2(x.getDate())); }
    const nowMs = Date.now(), r = rng(991 + weeksBack * 17);
    const dayF = [1.0, 1.15, 1.1, 1.2, 0.95, 0.35, 0.25];
    const hourCurve = h => (h < 7 ? 0.06 : h < 9 ? 0.5 : h < 12 ? 1 : h < 14 ? 0.7 : h < 19 ? 1.1 : h < 22 ? 0.55 : 0.2);
    const fleet = { weekly_consumed: Array(7).fill(0), five_hour_consumed: Array(7).fill(0), five_hour_limit_hits: Array(7).fill(0), hourly_five_hour_consumed: Array.from({ length: 7 }, () => Array(24).fill(0)) };
    const accounts = list.concat(gone).filter(a => a.windows.some(w => w.kind === "weekly") && DEMO_P.sees(a)).map(a => {
      const intensity = (0.6 + r() * 3.2) * (a.status === "auth_error" ? 0.3 : 1);
      const hourly = Array.from({ length: 7 }, (_, d) => Array.from({ length: 24 }, (_, h) => {
        const slotMs = dts[d].getTime() + h * HR;
        if (slotMs > nowMs) return 0;
        return Math.round(Math.max(0, intensity * dayF[d] * hourCurve(h) * (1.4 + r() * 3.2) * (r() < 0.12 ? 0 : 1)) * 10) / 10;
      }));
      const five = hourly.map(row => Math.round(row.reduce((s, v) => s + v, 0) * 10) / 10);
      const weekly = five.map(v => Math.round(v * (0.07 + r() * 0.04) * 10) / 10);
      if (!a.windows.some(w => w.kind === "five_hour")) { five.fill(0); hourly.forEach(row => row.fill(0)); } /* no 5h window */
      const hits = five.map(v => (v > 120 ? Math.floor(v / 130 + r() * 1.6) : 0));
      for (let d = 0; d < 7; d++) {
        fleet.five_hour_consumed[d] += five[d]; fleet.weekly_consumed[d] += weekly[d]; fleet.five_hour_limit_hits[d] += hits[d];
        for (let h = 0; h < 24; h++) fleet.hourly_five_hour_consumed[d][h] += hourly[d][h];
      }
      const peak = weeksBack ? Math.round(55 + r() * 45) : a.windows.find(w => w.kind === "weekly").used_percent;
      return { account_id: a.id, provider: a.provider, label: a.label, shared: !a.owner, weekly_consumed: weekly, five_hour_consumed: five, five_hour_limit_hits: hits, weekly_peak: peak, removed: gone.includes(a), samples: Math.round(700 + r() * 140) };
    });
    const rd = x => Math.round(x * 10) / 10;
    fleet.weekly_consumed = fleet.weekly_consumed.map(rd); fleet.five_hour_consumed = fleet.five_hour_consumed.map(rd);
    fleet.hourly_five_hour_consumed = fleet.hourly_five_hour_consumed.map(row => row.map(rd));
    const end = new Date(monday); end.setDate(monday.getDate() + 7);
    return { week_start: Math.floor(monday.getTime() / 1000), week_end: Math.floor(end.getTime() / 1000), utc_offset_min: -new Date().getTimezoneOffset(), days, accounts, fleet };
  }
  /* simulated web login: scripted CLI output, no backend. Up to 4 sessions at once, one per
     account; a success goes through ~5 s of "syncing" before the account shows usage. */
  const LOGIN = { n: 0, s: {}, tok: null };
  const DEMO_URL = "https://claude.ai/oauth/authorize?code=true&client_id=demo&response_type=code&redirect_uri=https%3A%2F%2Fexample.com%2Fcallback&scope=user%3Aprofile+user%3Ainference&code_challenge=Zx9yXq2Lm0Pp3Rr4Ss5Tt6Uu7Vv8Ww9Xx0Yy1Zz2Aa3B&code_challenge_method=S256&state=Qw1Er2Ty3Ui4Op5As6Df7Gh8Jk9Lz0Xc1Vb2Nm3Qw4E";
  const SCRIPTS = {
    claude: [[500, "Opening browser to sign in…\n"], [900, "Browser didn't open? Use the url below to sign in (c to copy)\n\n" + DEMO_URL + "\n\n"], [1200, "Paste code here if prompted > "]],
    codex: [[500, "Welcome to Codex [demo]\n\nFollow these steps to sign in with ChatGPT using device code authorization:\n\n1. Open this link in your browser and sign in to your account\n   https://auth.openai.com/codex/device\n\n"], [800, "2. Enter this one-time code (expires in 15 minutes)\n   ABCD-12345\n\nDevice codes are a common phishing target. Never share this code.\n\n"]],
  };
  const UNLOCK_SECS = 600, MAX_SESSIONS = 4;
  const active = x => x.state === "queued" || x.state === "running";
  function loginErr(status, msg, extra) { const e = new Error("HTTP " + status); e.status = status; e.body = Object.assign({ error: msg }, extra || {}); return e; }
  function tokOk(token, extend) {
    if (!oldWay()) return UNLOCK_SECS; /* signed in */
    const T = LOGIN.tok, now = Date.now();
    if (!T || token !== T.token || now >= T.exp) return null;
    if (extend) T.exp = now + UNLOCK_SECS * 1000;
    return Math.ceil((T.exp - now) / 1000);
  }
  function loginStart(body) {
    const a = (ACC || build()).find(x => x.id === (body && body.account_id));
    if (!a) throw loginErr(404, "unknown account");
    const same = Object.entries(LOGIN.s).find(([, x]) => active(x) && x.account_id === a.id);
    if (same) throw loginErr(409, "a login for this account is already in progress", { code: "account_busy", account_id: a.id, session_id: same[0] });
    if (Object.values(LOGIN.s).filter(active).length >= MAX_SESSIONS) throw loginErr(409, "too many logins", { code: "too_many_sessions", max_sessions: MAX_SESSIONS });
    const sid = "demo" + (++LOGIN.n);
    LOGIN.s[sid] = { a, account_id: a.id, provider: a.provider, t0: Date.now(), state: "queued", chunks: [], seq: 0, step: 0, message: null };
    return { session_id: sid };
  }
  function push(x, text) { x.chunks.push({ seq: ++x.seq, text }); }
  function finish(x, ok, msg) {
    x.state = ok ? "succeeded" : "failed"; x.message = msg;
    if (ok) { x.a.syncUntil = Date.now() + 5000; x.a.pendingOk = true; }
  }
  function advance(x) {
    if (!active(x)) return;
    const el = Date.now() - x.t0, sc = SCRIPTS[x.provider] || [];
    if (x.state === "queued" && el > 300) x.state = "running";
    while (x.step < sc.length && el >= sc[x.step][0]) push(x, sc[x.step++][1]);
    if (x.provider === "codex" && el > 14000) { push(x, "Successfully logged in\n"); finish(x, true, "logged in: the credential file was written"); }
  }
  async function loginPoll(sid, after) {
    const x = LOGIN.s[sid]; if (!x) throw loginErr(404, "no such login session");
    const before = x.state;
    for (let i = 0; i < 10; i++) { advance(x); if (x.chunks.some(c => c.seq > after) || x.state !== before) break; await new Promise(r => setTimeout(r, 300)); }
    return { state: x.state, account_id: x.account_id, provider: x.provider, started_at: iso(x.t0), chunks: x.chunks.filter(c => c.seq > after), message: x.message };
  }
  function loginInput(sid, line) {
    const x = LOGIN.s[sid]; if (!x) throw loginErr(404, "no such login session");
    if (x.state !== "running") throw loginErr(409, "the login session is not running");
    if (isKeyProv(x.provider)) { if (/^wrong/i.test(line) || line.trim().length < 8) finish(x, false, "this does not look like an API key"); else finish(x, true, "the key was saved"); return null; }
    push(x, (line.length >= 6 ? "••••••" : line) + "\n");
    if (x.provider === "claude" && line.trim()) {
      if (/^wrong/i.test(line)) { push(x, "OAuth error: Invalid code\n"); finish(x, false, "the login command exited with code 1"); }
      else { push(x, "Login successful.\n"); finish(x, true, "logged in: the credential file was written"); }
    }
    return null;
  }
  function loginCancel(sid) {
    const x = LOGIN.s[sid]; if (!x) throw loginErr(404, "no such login session");
    if (active(x)) { x.state = "cancelled"; x.message = "cancelled"; }
    return null;
  }
  function loginState(a, now) {
    if (Object.values(LOGIN.s).some(x => active(x) && x.account_id === a.id)) return "running";
    if (a.pendingOk && now < a.syncUntil) return "syncing";
    if (a.pendingOk && isKeyProv(a.provider)) { if (a.never) { a.never = false; a.spend = { currency: "USD", period: 4.2, limit: 25, remaining: 20.8 }; a.windows = [{ kind: "budget", label: "", used_percent: 16.8, resets_at: iso(now + 9 * DAY) }]; } a.pendingOk = false; a.status = "ok"; a.error = null; a.lastOkAgo = a.collAgo = 0; }
    if (a.pendingOk) {
      if (a.never) { a.never = false; a.plan = a.provider === "codex" ? "pro" : "Team"; a.email = a.id + "@example.com"; a.windows = [{ kind: "weekly", label: "7d", used_percent: 12, resets_at: iso(now + 4.2 * DAY) }]; if (a.provider === "claude") a.windows.unshift({ kind: "five_hour", label: "5h", used_percent: 6, resets_at: iso(now + 3.1 * HR) }); }
      a.pendingOk = false; a.status = "ok"; a.error = null; a.lastOkAgo = 0; a.collAgo = 0; }
    return null;
  }
  /* simulated account management: the same rules as the hub */
  let movedAt = scenario === "exported" ? Date.now() - 26 * HR : 0;
  const gone = []; /* deleted with their history kept */
  function demoId(p, label) {
    const ids = new Set((ACC || build()).concat(gone).map(a => a.id)), sl = /[^\x00-\x7f]/.test(label) ? "" : label.toLowerCase().replace(/[^a-z0-9]+/g, "-").replace(/^-|-$/g, "").slice(0, 40);
    for (let n = 1; ; n++) { const id = sl ? p + "-" + sl + (n > 1 ? "-" + n : "") : p + "-" + pad2(n); if (!ids.has(id)) return id; }
  }
  const mview = a => ({ account_id: a.id, provider: a.provider, label: a.label, enabled: a.enabled, created_at: iso(Date.now()), deleting: !!a.deleting, owner_id: a.owner || null, worker: a.enabled ? { state: "running", restarts: 0 } : null });
  function manage(p, method, body, q) {
    const list = ACC || build(), bad = code => loginErr(422, code, { code });
    if (p.endsWith("/manage/resume")) { movedAt = 0; return null; }
    if (p.endsWith("/manage/backup")) return { blob: new Blob(["demo backup"]), name: "aiscouter-history-demo.aisb" };
    if (p.endsWith("/manage/accounts") && method === "GET") return { share_options: DEMO_P.shareOptions(), accounts: list.filter(a => DEMO_P.manages(a) && DEMO_P.inScope(a, q.get("scope"), q.get("group"))).map(a => Object.assign(mview(a), a.owner ? { sharing: DEMO_P.sharing(a) } : null)), collector: "online", other_senders: scenario === "twice" ? list.slice(0, 2).map(a => a.id) : [], two_supervisors: false, open_ingest: false, exported_at: movedAt ? iso(movedAt) : null, max_accounts: q.get("scope") === "group" ? 50 : DEMO_P.maxOwn(500, q.get("scope")) };
    if (p.endsWith("/manage/accounts/bulk")) {
      const made = (body.accounts || []).map(x => {
        const a = { owner: DEMO_P.newOwner(body.scope), id: demoId(x.provider, x.label), provider: x.provider, label: x.label, email: null, plan: null, status: "auth_error", error: "not logged in yet", stale: false, never: true, enabled: true, lastOkAgo: 0, collAgo: 0, credits: null, windows: [] };
        list.push(a); return a;
      });
      DEMO_P.added(made, body.groups, body.scope, body.group); return { created: made.map(mview) };
    }
    const m = p.match(/\/manage\/accounts\/([^/]+)(\/(?:delete|owner|share))?$/), a = m && list.find(x => x.id === decodeURIComponent(m[1]));
    if (!a || !DEMO_P.manages(a)) throw loginErr(404, "unknown account", { code: "unknown_account" });
    if (m[2] === "/owner" && body.owner === null && body.group !== undefined) { if (a.owner) DEMO_P.change(a, true, { owner: null }); DEMO_P.setGroup(a, body.group); DEMO_P.note("acct", "account_group", a.label, "", ""); return mview(a); }
    if (m[2] === "/owner" || m[2] === "/share") { if (m[2] === "/owner") DEMO_P.setGroup(a, null); DEMO_P.change(a, m[2] === "/owner", body); return m[2] === "/owner" ? mview(a) : { sharing: DEMO_P.sharing(a) }; }
    if (m[2]) {
      for (const x of Object.values(LOGIN.s)) if (active(x) && x.account_id === a.id) x.state = "cancelled";
      DEMO_P.forget(a); a.deleting = true; setTimeout(() => { list.splice(list.indexOf(a), 1); if (body.keep_history) gone.push(a); }, 1500);
      return null;
    }
    if (body.label !== undefined) { if (!body.label.trim()) throw bad("empty_label"); if (body.label.trim().length > 64) throw bad("label_too_long"); if (body.label.trim() !== a.label) DEMO_P.note("acct", "account_rename", a.label, body.label.trim()); a.label = body.label.trim(); }
    if (body.enabled !== undefined) { DEMO_P.note("acct", body.enabled ? "account_resume" : "account_pause", a.label); a.enabled = body.enabled; }
    return mview(a);
  }
  /* "열리면 알림": the signed-in person's watches (account id -> created, waits for) */
  const WATCH = new Map(), MAX_WATCH = 20, watchOk = () => typeof isPerson === "function" && isPerson() && !previewing() && !isMon();
  const wView = (id, x) => ({ account_id: id, created_at: iso(x.at), waits_for: x.until ? iso(x.until) : null });
  function watch(method, id) {
    if (!watchOk()) throw loginErr(403, "forbidden", { code: "forbidden" });
    if (method === "GET" && !id) return { watches: [...WATCH].map(([k, x]) => wView(k, x)) };
    const a = (ACC || build()).find(x => x.id === id);
    if (method === "DELETE") { WATCH.delete(id); return null; }
    if (!a || !DEMO_P.sees(a)) throw loginErr(403, "forbidden", { code: "forbidden" });
    const now = Date.now(), spent = a.windows.filter(w => (w.kind === "weekly" || w.kind === "five_hour") && w.used_percent >= 100 && (!w.resets_at || Date.parse(w.resets_at) > now));
    if (!spent.length) throw loginErr(409, "not_waiting", { code: "not_waiting" });
    if (!WATCH.has(id) && WATCH.size >= MAX_WATCH) throw loginErr(429, "too_many", { code: "too_many" });
    const x = WATCH.get(id) || { at: now, until: Math.max(...spent.map(w => Date.parse(w.resets_at) || 0)) || null }; WATCH.set(id, x); return wView(id, x);
  }
  async function handle(path, method, body, token) {
    await new Promise(res => setTimeout(res, 120));
    const u = new URL(path, "http://demo.invalid"), p = u.pathname, q = u.searchParams;
    /* ?demo=1&state=offline: one good answer, then the hub is gone */
    if (scenario === "offline" && (p.endsWith("/login/config") || (p.endsWith("/accounts") && ++calls > 1)) && calls > 0) throw new Error("demo: offline");
    const wm = p.match(/\/api\/v1\/watches(?:\/([^/]+))?$/); if (wm) return watch(method, wm[1] && decodeURIComponent(wm[1]));
    const answer = DEMO_P.handle(p, method, body, q); if (answer !== undefined) return answer;
    /* simulated login password: any value except "wrong" is accepted */
    if (p.endsWith("/login/config")) { const left = tokOk(token, false); return { enabled: true, manage_enabled: true, gateway_online: true, litellm: "https", can_login: left != null, can_manage: left != null, max_sessions: MAX_SESSIONS, unlock_secs: UNLOCK_SECS, unlock_secs_left: left }; }
    if (p.endsWith("/login/unlock")) {
      if (!body || !body.password || body.password === "wrong") throw loginErr(403, "the login password is not correct", { code: "bad_password" });
      const tk = Array.from(crypto.getRandomValues(new Uint8Array(32)), b => b.toString(16).padStart(2, "0")).join("");
      LOGIN.tok = { token: tk, exp: Date.now() + UNLOCK_SECS * 1000 };
      return { token: tk, expires_in_secs: UNLOCK_SECS };
    }
    if (p.endsWith("/login/lock")) { if (LOGIN.tok && LOGIN.tok.token === token) LOGIN.tok = null; return null; }
    if (/\/(login|manage)\//.test(p) && tokOk(token, !/\/(login\/sessions|manage\/accounts)$/.test(p) || method !== "GET") == null) throw loginErr(403, "login password required", { code: "locked" });
    if (p.includes("/manage/")) return manage(p, method, body, q);
    if (p.endsWith("/login/start")) return loginStart(body);
    if (p.endsWith("/login/sessions")) return { sessions: Object.entries(LOGIN.s).map(([sid, x]) => ({ session_id: sid, account_id: x.account_id, provider: x.provider, state: x.state, started_at: iso(x.t0) })) };
    let m = p.match(/\/login\/sessions\/([^/]+)(\/(input|cancel))?$/);
    if (m && !m[2]) return loginPoll(decodeURIComponent(m[1]), Number(q.get("after")) || 0);
    if (m && m[3] === "input") return loginInput(decodeURIComponent(m[1]), String((body && body.line) || ""));
    if (m && m[3] === "cancel") return loginCancel(decodeURIComponent(m[1]));
    if (p.endsWith("/accounts")) return accounts();
    if (p.endsWith("/history")) return history(q.get("account_id"), q.get("kind"));
    if (p.endsWith("/stats/week")) return weekStats(Number(q.get("offset")) || 0);
    throw new Error("demo: unknown " + p);
  }
  return { handle, raw: () => ACC || build() };
})();

