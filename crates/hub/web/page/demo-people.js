/* ---------- 4b. demo: people, sharing, notices (client-side only, ?demo=1) ----------
   Answers like the hub (docs/api.md) from made-up data. &net=one (all clients have one address), first (nobody else was here yet) or open (some get past aiscouter-front), &as=admin (default), user, new, monitor, signin,
   shared (the old view password), setup (no admin yet), invite, expired, reset. */
const DEMO_P = (() => {
  const N = Date.now(), H = HOUR, D = DAY_MS, iso = ms => new Date(ms).toISOString(), copy = x => JSON.parse(JSON.stringify(x));
  const person = (id, name, email, seen, o) => Object.assign({ id: "p-" + id, name, email, role: "user", state: "active", seen: N - seen, items: [], mail_copies: true }, o);
  const users = [person("jungmin", "이정민", "jungmin@example.com", 2 * MIN, { role: "admin" }), person("haneul", "김하늘", "haneul@example.com", 14 * MIN, { items: ["claude-11"] }), person("seojun", "박서준", "seojun@example.com", 3 * H), person("daniel", "Daniel Reed", "daniel@example.com", 50 * MIN), person("yuna", "최유나", "yuna@example.com", 26 * H), person("emma", "Emma Clarke", "emma@example.com", 5 * H, { items: ["claude-08"] }), person("doyun", "정도윤", "doyun@example.com", 12 * D, { state: "suspended" }), person("jiwoo", "오지우", "jiwoo@example.com", 9 * MIN)];
  const P = (...l) => l.map(x => "p-" + x);
  const groups = [
    { id: "g-dev", name: "개발팀", people: P("haneul", "seojun", "daniel"), items: ["claude-03", "claude-04", "claude-05", "claude-13", "claude-06", "codex-21"], managers: P("seojun") },
    { id: "g-design", name: "디자인팀", people: P("yuna", "emma"), items: ["claude-02", "claude-14", "codex-22", "codex-23", "claude-09", "claude-15"], managers: P("yuna") },
    { id: "g-data", name: "데이터팀", people: P("haneul", "doyun", "seojun"), items: ["claude-01", "claude-10", "claude-18", "codex-21"], managers: P("seojun") },
  ];
  /* team accounts that belong to a group (managed by its managers) */
  const owned = new Map([["claude-16", "g-dev"], ["claude-17", "g-dev"]]);
  const groupOf = a => (a && !a.owner ? owned.get(a.id) || null : null), managesG = (u, g) => !!u && !!g && (u.role === "admin" || (groups.find(x => x.id === g) || { managers: [] }).managers.includes(u.id));
  const times0 = { auto_off_min: 180, extend_min: 180, max_min: 720 }, uses = new Map(), useOwn = new Map(), useOff = new Set(), toks = new Map([["p-jungmin", [{ id: "t-home", name: "회사 노트북", created_at: iso(N - 12 * D), used_at: iso(N - 15 * MIN), ping_at: iso(N - 3 * MIN), ping_client: "claude-code", hook_version: 4, ping: { result: "on", label: "research", email: "j***n@example.com", provider: "claude" } }]]]), shares = new Map([["claude-24", { all: false, groups: ["g-dev"] }], ["claude-26", { all: true, groups: [] }]]);
  const on = (id, p, since, left, auto) => uses.set(id, (uses.get(id) || []).concat({ p: "p-" + p, since: N - since * MIN, until: N + left * MIN, auto: !!auto }));
  on("claude-03", "daniel", 100, 80); on("claude-03", "seojun", 25, 155); on("codex-21", "haneul", 50, 22, true); on("claude-06", "seojun", 70, 110); on("claude-02", "yuna", 40, 140); on("claude-18", "jungmin", 15, 27, true); on("codex-22", "emma", 130, 50); on("claude-17", "daniel", 200, 160); on("claude-01", "jungmin", 36, 84); on("claude-04", "jungmin", 22, 38); on("claude-04", "yuna", 10, 100);
  const rule = (o, th) => ({ on: o, threshold: th || 95, repeat: "every_1" }), to = o => Object.assign({ admins: true, channels: [], groups: [], in_app: true, mail: false, people: [] }, o);
  const plan = (a, u) => ({ action: { on: true, after_min: 10, daily_reminder: true, login: true, stopped: true, vendor: true, worker: true, to: to(a) }, usage: { on: true, reset: true, to: to(u), windows: { weekly: rule(true), five_hour: rule(false), model_weekly: rule(false) } }, quiet: { on: false, from: "22:00", to: "08:00" } });
  const chan = (id, name, last) => ({ id, kind: "google_chat", name, enabled: true, allow_private: false, url_set: true, url_hint: "https://chat.googleapis.com/...", last_at: last ? iso(N - last) : null, last_error: null, plain_text: false });
  const plans = new Map([["", { plan: plan({ channels: ["c-ops"] }, { channels: ["c-dev"], groups: ["g-dev"] }), channels: [chan("c-ops", "운영", 26 * H), Object.assign(chan("c-dev", "개발팀 잡담", 25 * H), { groups: ["g-dev"], kind: "slack", url_hint: "https://hooks.slack.com/..." })] }]]), items = new Map();
  const own = id => { if (!plans.has(id)) plans.set(id, { plan: copy(set.notice_defaults), channels: [] }); return plans.get(id); };
  const set = { audit_days: 365, forecast: true, board_columns: 10, auto_inuse_minutes: 30, auto_inuse_max_hours: 12, language: lang, notice_defaults: plan({ mail: true }, {}), own_account_limit: 10, group_account_limit: 30, public_url: null, public_url_default: null, icon_base: null, icon_base_default: "https://cdn.jsdelivr.net/npm/@lobehub/icons-static-png@2.13.0/light/", share_with_all: true, shared_login_configured: true, shared_passwords: false, shared_view_configured: true, use_times: times0,
    smtp: { host: "smtp.example.com", port: 587, security: "starttls", allow_plain: false, user: "aiscouter", from: "aiscouter@example.com", from_name: "aiscouter", password_set: true, last: { at: iso(N - 50 * H), error: null } } };
  const invites = [{ id: "i-1", email: "sofia@example.com", role: "user", groups: ["g-design"], exp: N + 5 * D }, { id: "i-2", email: "mark@example.com", role: "user", groups: ["g-dev"], exp: N - 2 * D }];
  const monitors = [{ id: "m-1", name: "벽면 모니터", scope: "all", groups: [], at: N - 20 * D, used: N - MIN }, { id: "m-2", name: "디자인팀 자리", scope: "groups", groups: ["g-design"], at: N - 6 * D, used: N - 4 * H }];
  const log = []; let uid = 100, hint = false, setup = false;
  const at = (ago, who, kind, action, ...args) => log.push({ id: 1000 - log.length, at: iso(N - ago), who, kind, action, args });
  at(2 * MIN, "이정민", "signin", "signin"); at(14 * MIN, "김하늘", "signin", "signin"); at(50 * MIN, "Daniel Reed", "signin", "signin"); at(2 * H, "이정민", "perm", "invite", "sofia@example.com"); at(5 * H, "이정민", "perm", "grant_add", "Emma Clarke", "docs"); at(25 * H, "이정민", "system", "channel_add", "개발팀 잡담"); at(26 * H, "최유나", "signin", "signin"); at(27 * H, "최유나", "acct", "account_add", "유나 연구용"); at(49 * H, "이정민", "perm", "suspend", "정도윤"); at(3 * D, "이정민", "perm", "group_add", "데이터팀", "김하늘"); at(4 * D, "김하늘", "acct", "account_add", "하늘 Codex"); at(6 * D, "이정민", "perm", "monitor_create", "디자인팀 자리"); at(8 * D, "이정민", "acct", "account_add", "studio"); at(9 * D, "이정민", "system", "shared_passwords_off"); at(20 * D, "이정민", "perm", "setup");
  /* an older, longer past, so that the history pages ("더 보기", "전체 보기") */
  for (let i = 0; i < 220; i++) { const who = ["이정민", "김하늘", "박서준", "Daniel Reed", "최유나", "Emma Clarke"][i % 6]; if (i % 37 === 5) at(21 * D + i * 3 * H, "", "signin", "signin_failed", "오지우", "192.0.2.77"); else at(21 * D + i * 3 * H, who, "signin", "signin"); }
  const start = params.get("as") || "admin", session = { admin: "p-jungmin", user: "p-haneul", new: "p-jiwoo", manager: "p-seojun" };
  let me = ["signin", "shared", "setup", "invite", "expired", "reset", "monitor"].includes(start) ? null : session[start] || "p-jungmin"; if (start === "setup") setup = true;
  const user = id => users.find(u => u.id === id) || null, raw = () => DEMO.raw().filter(a => !a.deleting), shared = () => raw().filter(a => !a.owner), byOwner = id => raw().filter(a => a.owner === id);
  /* who the page shows: an admin may look as somebody else */
  const viewer = () => user(VIEW.as || me), mon = () => !!VIEW.monitor, old = () => !me && (start === "shared" || setup) && !mon();
  const why = (u, id) => groups.filter(g => g.people.includes(u.id) && (g.items.includes(id) || owned.get(id) === g.id)).map(g => ({ group_id: g.id, group: g.name })).concat(u.items.includes(id) ? [{ direct: true }] : []);
  /* whose own account `v` may look at, and why: groups, null = everybody */
  const given = (v, a) => { const s = shares.get(a.id), o = user(a.owner); if (!s || !o || o.state !== "active" || o.id === v.id) return []; return (s.all ? [null] : []).concat(groups.filter(g => s.groups.includes(g.id) && g.people.includes(v.id)).map(g => g.name)); };
  const open = a => !isKeyProv(a.provider) && (!a.owner || (shares.has(a.id) && (shares.get(a.id).all || shares.get(a.id).groups.length > 0)));
  const sees = a => { if (mon() || old()) return !a.owner; const v = viewer(); return !!v && (v.role === "admin" || a.owner === v.id || (a.owner ? given(v, a).length : why(v, a.id).length) > 0); };
  const bad = (status, code, more) => Object.assign(new Error("HTTP " + status), { status, body: Object.assign({ code, error: code }, more) });
  const note = (kind, action, ...args) => log.unshift({ id: 1000 + ++uid, at: iso(Date.now()), who: me ? user(me).name : "", kind, action, args: args.map(String) });
  const flip = (l, x, o) => { const i = l.indexOf(x); if (o && i < 0) l.push(x); if (!o && i >= 0) l.splice(i, 1); }, drop = (l, x) => { const i = l.indexOf(x); if (i >= 0) l.splice(i, 1); };
  const find = (l, id) => l.find(x => x.id === id) || (() => { throw bad(404, "unknown_item"); })();
  const times = id => useOwn.get(id) || set.use_times, usesOf = id => (uses.get(id) || []).filter(x => { const u = user(x.p), a = raw().find(y => y.id === id); return x.until > Date.now() && u && u.state === "active" && (u.role === "admin" || (a && a.owner ? a.owner === u.id || given(u, a).length : why(u, id).length)); }).sort((a, b) => a.since - b.since);
  const useView = id => {
    if (useOff.has(id)) return null; const c = times(id), ac = raw().find(x => x.id === id) || {}, adm = me && !VIEW.as && (user(me).role === "admin" || ac.owner === me || managesG(user(me), groupOf(ac)));
    return { times: c, users: usesOf(id).map(x => { const mine = !VIEW.as && x.p === me, room = c.max_min == null ? c.extend_min * MIN : Math.max(0, Math.min(c.extend_min * MIN, x.since + c.max_min * MIN - x.until)); return Object.assign({ name: user(x.p).name, me: mine, started_at: iso(x.since), ends_at: iso(x.until), auto: !!x.auto, work: x.auto && x.work != null ? x.work : null }, mine ? { extend_secs: Math.floor(room / 1000), max_ends_at: c.max_min == null ? null : iso(x.since + c.max_min * MIN) } : null, adm ? { person_id: x.p } : null); }).sort((a, b) => b.me - a.me) };
  };
  const meJson = u => ({ id: u.id, name: u.name, email: u.email, role: u.role, mail_copies: u.mail_copies });
  const locked = u => (u.role === "admin" && users.filter(x => x.role === "admin" && x.state === "active").length < 2 ? "last_admin" : u.id === me ? "self" : null);
  const sharedFor = u => (u.role === "admin" ? shared() : shared().filter(a => why(u, a.id).length));
  const pView = u => ({ id: u.id, name: u.name, email: u.email, role: u.role, state: u.state, has_password: true, created_at: iso(N - 30 * D), last_seen_at: iso(u.id === me ? Date.now() : u.seen), groups: groups.filter(g => g.people.includes(u.id)).map(g => g.id), manages: groups.filter(g => g.managers.includes(u.id)).map(g => g.id), locked: locked(u), shared_accounts: sharedFor(u).length, own_accounts: byOwner(u.id).length });
  const iView = i => ({ id: i.id, email: i.email, role: i.role, groups: i.groups, by: "이정민", by_id: "p-jungmin", expired: i.exp < Date.now(), expires_at: iso(i.exp), created_at: iso(i.exp - 7 * D) });
  const link = page => { const token = Array.from(crypto.getRandomValues(new Uint8Array(32)), b => b.toString(16).padStart(2, "0")).join(""); return { token, path: "/" + page + "#" + token, url: "http://scouter.example.com:8080/" + page + "#" + token }; };
  const mailed = b => (b && b.send_mail ? { sent: true } : null);
  const mView = m => ({ id: m.id, name: m.name, scope: m.scope, groups: m.groups, accounts: m.scope === "all" ? shared().length : shared().filter(a => groups.some(g => m.groups.includes(g.id) && g.items.includes(a.id))).length, created_at: iso(m.at), used_at: m.used ? iso(m.used) : null });
  const item = id => Object.assign({ off: false, windows: null }, items.get(id));
  const planView = o => ({ plan: own(o).plan, channels: own(o).channels, mail_available: !!set.smtp, max_channels: o ? 3 : 50, accounts: (o ? byOwner(o) : shared()).map(a => Object.assign({ account_id: a.id, provider: a.provider, label: a.label }, item(a.id))) });
  /* a short, believable history of notices for the accounts somebody sees */
  const told = (() => {
    const L = (id, o) => Object.assign({ account_id: id }, o), use = (ago, id, u, w) => [ago, "usage", [L(id, { window: w || "weekly", used_percent: u })]];
    return [use(.4, "claude-11", 99), use(1.2, "claude-10", 97), [2, "problem", [L("claude-06", { cause: "login" })]], use(3, "claude-09", 96), [3.7, "problem", [L("claude-20", { cause: "stopped" })]], [4, "recovered", [L("claude-08", { cause: "stopped" })]], use(5, "claude-13", 100), [6, "problem", [L("claude-28", { cause: "login" })]], use(8, "claude-17", 100), [21, "recovered", [L("codex-25", { cause: "login" })]], [41, "usage", [L("codex-21", { window: "weekly" })]]].map(([ago, event, lines], i) => ({ id: 60 - i, at: iso(N - ago * H), event, lines }));
  })();
  const readTo = new Map([["p-haneul", 52], ["p-jungmin", 54]]);
  function inbox() { const all = DEMO.raw(); return told.map(n => Object.assign({}, n, { read: n.id <= (readTo.get(me) || 0), title: "", text: "", lines: n.lines.filter(l => { const a = all.find(x => x.id === l.account_id); return a && !a.deleting && sees(a); }).map(l => Object.assign({ name: all.find(x => x.id === l.account_id).label }, l)) })).filter(n => n.lines.length); }
  function enter(u) { me = u.id; u.seen = Date.now(); setup = false; return { person: meJson(u) }; }
  function whoami() {
    const v = mon() ? null : viewer(), acc = mon() ? "monitor" : v ? (VIEW.as ? "preview" : "person") : old() ? "shared_view" : "none";
    return { access: acc, person: v ? meJson(v) : null, manages: acc === "person" && v.role !== "admin" ? groups.filter(g => g.managers.includes(v.id)).map(g => ({ id: g.id, name: g.name })) : [], board_session: (() => { try { return acc === "person" && !!sessionStorage.getItem("sw-board-from"); } catch (e) { return false; } })(), monitor: mon() ? { name: "벽면 모니터" } : null, https: false, insecure: true, show_http_hint: acc === "person" && v.role === "admin" && !hint && DEMO_STATE === "hint", mail: !!set.smtp, setup_needed: setup, setup_possible: setup, shared_passwords: set.shared_passwords || old(), unread: acc === "person" ? inbox().filter(n => !n.read).length : 0, own_accounts: v ? byOwner(v.id).length : 0, own_account_limit: set.own_account_limit, password_min: 10, page_build: PAGE_BUILD };
  }
  function notices(o, p, method, b) {
    const X = own(o), m = p.match(/\/(accounts|channels)(?:\/([^/]+))?(?:\/(delete|test))?$/);
    if (!m) { if (method === "PUT") { X.plan = copy(b); if (!o) note("system", "notices_shared"); } return planView(o); }
    if (m[1] === "accounts") { if (b.off || b.windows) items.set(m[2], copy(b)); else items.delete(m[2]); return null; }
    if (!m[2]) { const F = { google_chat: [/^https:\/\/chat\.googleapis\.com\/v1\/spaces\/\S+key=/, "invalid_chat_url"], slack: [/^https:\/\/hooks\.slack(-gov)?\.com\/services\/\w+\/\w+\/\w+$/, "invalid_slack_url"], teams: [/^https:\/\/[\w.-]+\.(api\.powerplatform|logic\.azure)\.com(:443)?\/\S*\/triggers\/\S+[?&]sig=/, "invalid_teams_url"] }[b.kind]; if (F && !F[0].test(b.url)) throw bad(422, F[1]); const c = Object.assign(chan("c-" + ++uid, b.name), { kind: b.kind, allow_private: !!b.allow_private, url_hint: new URL(b.url).origin + "/..." }); X.channels.push(c); return c; }
    const c = find(X.channels, m[2]);
    if (m[3] === "delete") { drop(X.channels, c); for (const t2 of [X.plan.action.to, X.plan.usage.to]) flip(t2.channels, c.id, false); return null; }
    if (m[3] === "test") { c.last_at = iso(Date.now()); c.last_error = null; return { sent: true }; }
    for (const k of ["name", "enabled", "allow_private", "groups"]) if (b[k] !== undefined) c[k] = b[k]; return c;
  }
  /* from where the page can be reached */
  const open0 = params.get("net") === "open", net = open0 ? null : params.get("net"), here = net === "one" ? "198.51.100.15" : "192.0.2.31"; let ranges = net ? [] : [{ range: "192.0.2.0/24", note: "내부망" }, { range: "198.51.100.0/24", note: "VPN" }];
  const rangesView = () => ({ ranges: copy(ranges), own_address: here, told_apart: net === "one" ? "no" : net === "first" ? "unknown" : "yes", reason: net === "one" ? "one_address" : net === "first" ? "one_browser" : "front", front_configured: !net, direct: open0 ? { count: 8, last_at: iso(N - 3 * MIN) } : null, seen: [{ address: here, last_at: iso(Date.now()), browsers: net === "one" ? 5 : 1, shared: false }].concat(net ? [] : [{ address: "192.0.2.58", last_at: iso(N - 6 * MIN), browsers: 2, shared: false }, { address: "198.51.100.4", last_at: iso(N - 3 * H), browsers: 1, shared: false }]), refused: { since: iso(N - 4 * D), total: net ? 0 : 17, last: net ? [] : [{ address: "203.0.113.20", count: 12, last_at: iso(N - 2 * H) }, { address: "203.0.113.40", count: 5, last_at: iso(N - 30 * H) }] } });
  const bits = s => (/^\d{1,3}(\.\d{1,3}){3}$/.test(s) && s.split(".").every(x => x < 256) ? s.split(".").map(x => Number(x).toString(2).padStart(8, "0")).join("") : null), v6 = s => /^[0-9a-f:]{2,39}$/i.test(s) && s.includes(":") && (s.match(/::/g) || []).length < 2;
  function setRanges(L) {
    const wrong = [], out = []; let all = !L.length, mine = false;
    L.forEach(({ range, note: text }, index) => {
      const [ip, n] = range.split("/"), four = bits(ip), max = four ? 32 : 128, len = n === undefined ? max : /^\d{1,3}$/.test(n) ? Number(n) : 999, code = !four && !v6(ip) ? "invalid_range" : len > max ? "invalid_prefix" : text.length > 60 ? "invalid_note" : out.some(o => o.range === range) ? "duplicate" : null;
      if (code) { wrong.push({ index, code }); return; }
      if (len === 0 || ip === "0.0.0.0" || ip === "::") all = true; if (four && bits(here).startsWith(four.slice(0, len))) mine = true; out.push({ range, note: text });
    });
    if (wrong.length) throw bad(422, "invalid_ranges", { lines: wrong }); if (!all && net) throw bad(409, "addresses_unclear"); if (!all && !mine) throw bad(409, "own_address_outside", { address: here });
    ranges = out; all ? note("system", "ranges_off") : note("system", "ranges_set", out.map(r => r.range).join(", ")); return rangesView();
  }
  /* the usage report: of everything, or of what one group sees */
  function report(only, q) {
    const GS = groups.filter(g => !only || g.id === only), by = a => (a.owner ? [] : GS.filter(g => owned.get(a.id) === g.id || g.items.includes(a.id)).map(g => g.id));
    const L = raw().filter(a => !a.deleting).map(a => ({ account_id: a.id, provider: a.provider, label: a.label, owner: a.owner ? user(a.owner).name : null, groups: by(a), spend: a.spend })).filter(a => !only || a.groups.length);
    return demoReport(L, GS, Number(q.get("weeks")) || 4, q.get("format") === "csv");
  }
  /* the group console: the same rules as the hub's /team routes */
  function team(p, method, b, q) {
    const parts = p.split("/").map(decodeURIComponent), gid = parts[1] && parts[1].split("?")[0], g = gid && groups.find(x => x.id === gid), u = user(me);
    /* several of one's groups at once: every one has to be one's own */
    const mineG = () => groups.filter(x => managesG(u, x.id)), pickG = () => { const gs = [...new Set(b.groups || [])]; if (!gs.length) throw bad(422, "no_groups"); if (gs.some(x => !managesG(u, x))) throw bad(403, "forbidden"); return gs.map(x => groups.find(y => y.id === x)); };
    if (gid === "invites" && !parts[2]) { if (b.role && b.role !== "user") throw bad(403, "not_allowed"); const gs = pickG(), email = b.email.trim().toLowerCase(); if (users.some(x => x.email === email) || invites.some(i => i.email === email)) throw bad(409, u.role === "admin" ? "email_taken" : "invite_refused"); const i = { id: "i-" + ++uid, email, role: "user", groups: gs.map(x => x.id), exp: Date.now() + 7 * D }; invites.unshift(i); gs.forEach(x => note("perm", "invite_group", email, x.name)); return { invite: Object.assign(iView(i), { group_names: gs.map(x => x.name) }), link: link("invite"), mail: mailed(b) }; }
    if (gid === "people" && !parts[2]) { const gs = pickG(), x = user(b.person_id); gs.forEach(y => { flip(y.people, x.id, true); note("perm", "group_add", y.name, x.name); }); return null; }
    if (!gid) return { groups: groups.filter(x => u.role === "admin" || x.managers.includes(me)).map(x => ({ id: x.id, name: x.name, members: x.people.length, accounts: shared().filter(a => owned.get(a.id) === x.id).length, limit: 50 })) };
    if (!g || !managesG(u, gid)) throw bad(403, "forbidden");
    const what = parts[2] && parts[2].split("?")[0], gplan = () => { const k = "grp:" + gid; if (!plans.has(k)) plans.set(k, { plan: plan({ admins: false, groups: [gid] }, { admins: false, groups: [gid] }), channels: [] }); return plans.get(k); };
    const allowed = () => plans.get("").channels.filter(c => (c.groups || []).includes(gid));
    if (!what) return { id: g.id, name: g.name, members: users.filter(x => g.people.includes(x.id)).map(x => u.role === "admin" ? { id: x.id, name: x.name, email: x.email, state: x.state, manager: g.managers.includes(x.id), last_seen_at: iso(x.seen) } : { id: x.id, name: x.name, state: x.state, manager: g.managers.includes(x.id) }), candidates: users.filter(x => x.state === "active" && x.role !== "admin" && !g.people.includes(x.id)).map(x => ({ id: x.id, name: x.name, in: mineG().filter(y => y.people.includes(x.id)).map(y => y.id) })),
      invites: invites.filter(i => i.groups.includes(gid) && i.role === "user").map(i => { const sh = mineG().filter(y => i.groups.includes(y.id)); return Object.assign(iView(i), { groups: sh.map(y => y.id), group_names: sh.map(y => y.name), all_mine: sh.length === i.groups.length }); }), channels: allowed().map(c => ({ id: c.id, name: c.name, kind: c.kind, enabled: c.enabled })), accounts: shared().filter(a => owned.get(a.id) === gid).map(a => a.id), counted: shared().filter(a => owned.get(a.id) === gid).length, limit: 50, mail: !!set.smtp };
    if (what === "people") { const x = user(b.person_id); if (!b.member && g.managers.includes(x.id) && u.role !== "admin") throw bad(403, "not_allowed"); flip(g.people, x.id, b.member); if (!b.member) flip(g.managers, x.id, false); note("perm", b.member ? "group_add" : "group_remove", g.name, x.name); return null; }
    if (what === "invites") {
      if (!parts[3]) { if (b.role && b.role !== "user") throw bad(403, "not_allowed"); const email = b.email.trim().toLowerCase(); if (users.some(x => x.email === email) || invites.some(i => i.email === email)) throw bad(409, u.role === "admin" ? "email_taken" : "invite_refused"); const i = { id: "i-" + ++uid, email, role: "user", groups: [gid], exp: Date.now() + 7 * D }; invites.unshift(i); note("perm", "invite_group", email, g.name); return { invite: Object.assign(iView(i), { group_names: [g.name] }), link: link("invite"), mail: mailed(b) }; }
      const i = find(invites, parts[3]); if (parts[4] === "delete") { drop(invites, i); note("perm", "invite_cancel", i.email); return null; } i.exp = Date.now() + 7 * D; note("perm", "invite_renew", i.email); return { invite: Object.assign(iView(i), { group_names: i.groups.map(x => (groups.find(y => y.id === x) || {}).name).filter(Boolean) }), link: link("invite"), mail: mailed(b) };
    }
    if (what === "notices") {
      const X = gplan(), view = () => ({ plan: X.plan, channels: allowed(), mail_available: !!set.smtp, max_channels: 0, accounts: shared().filter(a => owned.get(a.id) === gid).map(a => Object.assign({ account_id: a.id, provider: a.provider, label: a.label }, item(a.id))) });
      if (parts[3] === "accounts") { if (b.off || b.windows) items.set(parts[4], copy(b)); else items.delete(parts[4]); return null; }
      if (method === "PUT") { X.plan = copy(b); note("system", "notices_group", g.name); } return view();
    }
    if (what === "report") return report(gid, q);
    if (what === "audit") return { entries: log.filter(x => (x.args || []).includes(g.name)), next_before: null };
    throw bad(404, "unknown_item");
  }
  function handle(path, method, b, q) {
    const p = path.replace(/^\/api\/v1\//, ""), [a, id, act] = p.split("/").map(decodeURIComponent), v = viewer();
    if (p === "me" && method === "GET") return whoami();
    if (p === "signin") { const u = users.find(x => x.email === String(b.email).trim().toLowerCase()); if (!u || b.password === "wrong") throw bad(401, "bad_credentials"); if (u.state !== "active") throw bad(403, "suspended"); note("signin", "signin"); return enter(u); }
    if (p === "signout") { me = null; return null; }
    if (p === "setup") { if (b.login_password === "wrong") throw bad(403, "bad_password"); const u = users[0]; u.name = b.name; u.email = b.email; return enter(u); }
    if (a === "invite" || a === "reset") {
      if (start === "expired" || b.token === "expired") throw bad(410, "link_gone", { by: "이정민" });
      const i = invites[0];
      if (id === "open") return a === "invite" ? { by: "이정민", email: i ? i.email : "new@example.com", role: "user", groups: ["디자인팀"], shared_accounts: 6, expires_at: iso(N + 5 * D) } : { email: "haneul@example.com", name: "김하늘", expires_at: iso(N + D) };
      if (a === "reset") return null;
      const u = person("j" + ++uid, b.name, i ? i.email : "new@example.com", 0); users.push(u); groups[1].people.push(u.id); if (i) drop(invites, i); return enter(u);
    }
    if (p === "accounts" && !v && !mon() && !old()) throw bad(401, "signed_out");
    if (["accounts", "history", "stats", "login", "manage"].includes(a)) return undefined;
    if (VIEW.as) throw bad(403, "read_only"); if (!me) throw bad(401, "signed_out");
    if (a === "me") {
      if (id === "notices") { if (act === "read") { readTo.set(me, b.up_to); return null; } const L = inbox(); return { notices: L, unread: L.filter(n => !n.read).length, next_before: null }; }
      if (id === "sessions") return act ? null : { sessions: [{ id: "s-1", current: true, agent: navigator.userAgent, ip: "192.0.2.31", used_at: iso(Date.now()), created_at: iso(N - D) }, { id: "s-2", current: false, agent: "Mozilla/5.0 (iPhone; CPU iPhone OS 18_0 like Mac OS X) Safari/604.1", ip: "192.0.2.58", used_at: iso(N - 5 * H), created_at: iso(N - 9 * D) }] };
      if (id === "tokens") {
        const L = toks.get(me) || []; toks.set(me, L);
        if (method === "POST" && !act) { if (L.length >= 5) throw bad(409, "too_many_tokens"); const x = { id: "t-" + ++uid, name: String(b.name).trim(), created_at: iso(Date.now()), used_at: null, ping_at: null, ping_client: null }; L.push(x); note("signin", "token_create", x.name); let k = "asc_"; for (let i = 0; i < 64; i++) k += "0123456789abcdef"[Math.floor(Math.random() * 16)]; return { token: x, secret: k }; }
        if (act) { const x = L.find(t => t.id === act) || (() => { throw bad(404, "unknown_token"); })(); drop(L, x); note("signin", "token_revoke", x.name); return null; }
        return { tokens: L, max: 5, hook_version: 4, board: false, hook_sha256: { sh: "0".repeat(64), ps1: "0".repeat(64) } };
      }
      if (id === "password") { if (b.old === "wrong") throw bad(403, "bad_password"); note("signin", "password"); return null; }
      if (b.mail_copies !== undefined) v.mail_copies = b.mail_copies; if (b.http_hint_seen) hint = true; return { person: meJson(v) };
    }
    if (a === "use") {
      if (!raw().some(x => x.id === b.id && open(x) && sees(x))) throw bad(404, "unknown_item"); const L = usesOf(b.id), mine = L.find(x => x.p === me), c = times(b.id);
      if (id === "start" && !mine) uses.set(b.id, L.concat({ p: me, since: Date.now(), until: Date.now() + c.auto_off_min * MIN }));
      if (id === "start" && mine && mine.auto) { mine.auto = false; mine.until = Math.max(mine.until, Date.now() + c.auto_off_min * MIN); }
      if (id === "extend" && mine) mine.until += Math.min(c.extend_min * MIN, c.max_min == null ? Infinity : Math.max(0, mine.since + c.max_min * MIN - mine.until));
      if (id === "stop") { if (b.person_id) note("acct", "use_cleared", user(b.person_id).name, raw().find(x => x.id === b.id).label); uses.set(b.id, L.filter(x => x.p !== (b.person_id || me))); }
      return { use: useView(b.id) };
    }
    if (a === "notices" && id === "own") return notices(me, p, method, b);
    if (a === "team") return team(p, method, b, q);
    if (v.role !== "admin") throw bad(403, "forbidden");
    if (a === "notices") return notices("", p, method, b);
    if (a === "people") {
      if (!id) return { people: users.map(pView), invites: invites.map(iView) };
      if (act === "tokens") { const L = toks.get(id) || []; const tid = p.split("/")[3]; if (tid) { const x = L.find(y => y.id === tid); if (!x) throw bad(404, "unknown_token"); drop(L, x); note("signin", "token_revoke_of", x.name, find(users, id).name); return null; } return { tokens: L.map(x => Object.assign({}, x, { ping: x.ping && { result: x.ping.result } })), max: 5, hook_version: 4 }; }
      const u = find(users, id), mine = byOwner(id);
      if (act === "suspend" || act === "resume") { u.state = act === "suspend" ? "suspended" : "active"; for (const x of mine) x.enabled = act === "resume"; note("perm", act, u.name); }
      else if (act === "delete") { const all = DEMO.raw(); for (const x of mine) drop(all, x); for (const g of groups) flip(g.people, id, false); drop(users, u); note("perm", "person_delete", u.name, mine.length); return { deleted_accounts: mine.length }; }
      else if (act === "reset-link") { note("perm", "reset_link", u.name); return { link: link("reset"), expires_at: iso(Date.now() + D), mail: mailed(b) }; }
      else if (method === "PATCH") { u.role = b.role; note("perm", "role", u.name, b.role); }
      return Object.assign(pView(u), { notices: { action: true, usage: true }, own: mine.map(x => ({ account_id: x.id, provider: x.provider, label: x.label, enabled: x.enabled })), shared: sharedFor(u).map(x => ({ account_id: x.id, provider: x.provider, label: x.label, why: why(u, x.id) })) });
    }
    if (a === "invites") {
      if (!id) { const email = b.email.trim().toLowerCase(); if (users.some(u => u.email === email)) throw bad(409, "email_taken"); if (invites.some(i => i.email === email)) throw bad(409, "already_invited"); const i = { id: "i-" + ++uid, email, role: b.role, groups: b.groups || [], exp: Date.now() + 7 * D }; invites.unshift(i); note("perm", "invite", email); return { invite: iView(i), link: link("invite"), mail: mailed(b) }; }
      const i = find(invites, id); if (act === "delete") { drop(invites, i); note("perm", "invite_cancel", i.email); return null; } i.exp = Date.now() + 7 * D; note("perm", "invite_renew", i.email); return { invite: iView(i), link: link("invite"), mail: mailed(b) };
    }
    if (a === "groups") {
      if (!id && method === "GET") return { groups: groups.map(g => ({ id: g.id, name: g.name, people: g.people.slice(), managers: g.managers.slice(), accounts: shared().filter(x => owned.get(x.id) === g.id).map(x => x.id), items: g.items.filter(x => shared().some(y => y.id === x)).map(x => ({ kind: "account", id: x })) })) };
      if (b.name !== undefined && groups.some(g => g.name === b.name && g.id !== id)) throw bad(409, "name_taken");
      if (!id) { const g = { id: "g-" + ++uid, name: b.name, people: [], items: [], managers: [] }; groups.push(g); note("perm", "group_create", g.name); return { id: g.id }; }
      const g = find(groups, id);
      if (act === "managers") { const u = user(b.person_id); if (b.manager && !g.people.includes(u.id)) throw bad(409, "not_member"); flip(g.managers, u.id, b.manager); note("perm", b.manager ? "manager_add" : "manager_remove", g.name, u.name); return null; }
      if (act === "delete" && shared().some(x => owned.get(x.id) === g.id)) throw bad(409, "group_has_accounts");
      if (act === "delete") { drop(groups, g); note("perm", "group_delete", g.name); } else if (act === "people") { flip(g.people, b.person_id, b.member); note("perm", b.member ? "group_add" : "group_remove", g.name, user(b.person_id).name); } else if (act === "items") { flip(g.items, b.id, b.member); note("perm", b.member ? "group_add" : "group_remove", g.name, raw().find(x => x.id === b.id).label); } else { note("perm", "group_rename", g.name, b.name); g.name = b.name; }
      return null;
    }
    if (p.startsWith("report")) {
      if (method === "PUT") { const x = raw().find(y => y.id === p.split("/")[2]); if (b.price) DEMO_PRICE.set(x.id, b.price); else DEMO_PRICE.delete(x.id); note("acct", b.price ? "price_set" : "price_clear", x.label, ...(b.price ? [b.price.amount, b.price.currency] : [])); return { price: b.price }; }
      return report(null, q);
    }
    if (a === "grants") { const u = user(b.person_id); flip(u.items, b.id, b.allowed); note("perm", b.allowed ? "grant_add" : "grant_remove", u.name, raw().find(x => x.id === b.id).label); return null; }
    if (a === "shared") {
      if (id === "use") { const n = raw().find(x => x.id === b.id).label; if (b.enabled !== undefined) { if (b.enabled) useOff.delete(b.id); else { useOff.add(b.id); uses.delete(b.id); } note("acct", b.enabled ? "use_on" : "use_off", n); } if (b.times === null) { useOwn.delete(b.id); note("acct", "use_item_default", n); } else if (b.times) { useOwn.set(b.id, b.times); note("acct", "use_item_times", n, b.times.auto_off_min, b.times.extend_min, b.times.max_min == null ? "" : b.times.max_min); } return {}; }
      const plain = users.filter(u => u.role !== "admin");
      return { items: shared().map(x => ({ kind: "account", id: x.id, provider: x.provider, label: x.label, enabled: x.enabled, group: owned.get(x.id) || null, groups: groups.filter(g => g.items.includes(x.id)).map(g => g.id), direct: plain.filter(u => u.items.includes(x.id)).map(u => u.id), people: plain.map(u => ({ id: u.id, name: u.name, state: u.state, why: why(u, x.id) })).filter(u => u.why.length), notices: item(x.id), use: { enabled: !useOff.has(x.id), own_times: useOwn.has(x.id), times: times(x.id) } })) };
    }
    if (a === "monitors") {
      if (!id && method === "GET") return { monitors: monitors.map(mView) };
      if (!id) { const m = { id: "m-" + ++uid, name: b.name, scope: b.scope, groups: b.groups || [], at: Date.now(), used: null }; monitors.unshift(m); note("perm", "monitor_create", m.name); return { monitor: mView(m), link: Object.assign(link("monitor"), { path: "/?demo=1&as=monitor" }) }; }
      const m = find(monitors, id); if (act === "delete") { drop(monitors, m); note("perm", "monitor_revoke", m.name); return null; } note("perm", "monitor_renew", m.name); return { monitor: mView(m), link: Object.assign(link("monitor"), { path: "/?demo=1&as=monitor" }) };
    }
    if (a === "audit") { const k = q.get("kind"), n = Number(q.get("limit")) || 100, b = Number(q.get("before")) || Infinity, L = log.filter(x => (!k || x.kind === k) && x.id < b).sort((x, y) => y.id - x.id), e = L.slice(0, n); return { entries: e, next_before: L.length > n ? e[e.length - 1].id : null }; }
    if (a === "settings") {
      if (id === "ranges") return method === "PUT" ? setRanges(b.ranges) : rangesView();
      if (id) { set.smtp.last = { at: iso(Date.now()), error: null }; return { sent: true }; }
      if (method === "PATCH") { for (const k in b) if (k === "smtp") set.smtp = b.smtp && Object.assign({ user: null, allow_plain: false, password_set: !!b.smtp.user, last: null }, b.smtp); else if (k !== "smtp_password") set[k] = b[k]; if ("forecast" in b) note("system", b.forecast ? "forecast_on" : "forecast_off"); if ("share_with_all" in b) { note("system", b.share_with_all ? "share_all_on" : "share_all_off"); if (!b.share_with_all) for (const s of shares.values()) s.all = false; } for (const k of ["own_account_limit", "audit_days", "public_url", "language", "icon_base"]) if (k in b) note("system", { own_account_limit: "own_limit" }[k] || k, b[k] || ""); if (b.use_times) note("acct", "use_times", b.use_times.auto_off_min, b.use_times.extend_min, b.use_times.max_min == null ? "" : b.use_times.max_min); if ("shared_passwords" in b) note("system", b.shared_passwords ? "shared_passwords_on" : "shared_passwords_off"); }
      return copy(set);
    }
    throw bad(404, "unknown_item");
  }
  return {
    handle, sees, note,
    /* what the hub adds to an account of /accounts */
    fields: a => { const v = viewer(), o = a.owner && user(a.owner), g = v && a.owner && v.role !== "admin" && a.owner !== v.id, gr = groupOf(a); return Object.assign({ shared: !a.owner, group: gr ? { id: gr, name: groups.find(x => x.id === gr).name } : null, owner: o ? { id: g ? undefined : o.id, name: o.name } : null, sharing: a.owner && !g ? DEMO_P.sharing(a) : null, mine: !!v && a.owner === v.id, can_manage: DEMO_P.manages(a), can_use: !!me && !VIEW.as && !mon() && open(a) && !useOff.has(a.id), via: g ? given(v, a) : v && v.role !== "admin" && !a.owner ? why(v, a.id).map(r => r.group || null) : [], use: open(a) ? useView(a.id) : null }); },
    /* address and error text are for the owner and admins; team accounts show them to everybody who signed in */
    hides: a => { const v = viewer(); return mon() || old() && !setup || (!!a.owner && !!v && v.role !== "admin" && a.owner !== v.id); },
    sharing: a => { const s = shares.get(a.id) || { all: false, groups: [] }; return { all: s.all, groups: groups.filter(g => s.groups.includes(g.id)).map(g => ({ id: g.id, name: g.name })) }; },
    forecast: () => set.forecast,
    shareOptions: () => ({ all: set.share_with_all, groups: groups.filter(g => me && (user(me).role === "admin" || g.people.includes(me))).map(g => ({ id: g.id, name: g.name })) }),
    inScope: (a, s, g) => (s === "own" ? a.owner === me : s === "shared" ? !a.owner : s === "group" ? groupOf(a) === g : true),
    setGroup: (a, g) => { if (g) owned.set(a.id, g); else owned.delete(a.id); },
    change(a, owner, b) {
      if (!owner) { shares.set(a.id, { all: b.all, groups: b.groups }); note("perm", "account_share", a.label, user(a.owner).name, b.all ? "all" : b.groups.length ? "groups" : "nobody", groups.filter(g => b.groups.includes(g.id)).map(g => g.name).join(", ")); return; }
      const old = a.owner ? user(a.owner).name : ""; a.owner = b.owner; shares.delete(a.id); uses.delete(a.id); items.delete(a.id); for (const x of groups.concat(users)) flip(x.items, a.id, false); note("acct", "account_owner", a.label, old, b.owner ? user(b.owner).name : "");
    },
    manages: a => !VIEW.as && !mon() && (old() ? setup && !a.owner : !!me && (user(me).role === "admin" || a.owner === me || managesG(user(me), groupOf(a)))),
    newOwner: s => (me && s !== "group" && (s === "own" || user(me).role !== "admin") ? me : null), maxOwn: (n, s) => (me && (s === "own" || user(me).role !== "admin") ? set.own_account_limit : n),
    added(list, gids, s, grp) { for (const a of list) { if (s === "group") { owned.set(a.id, grp); note("acct", "account_add", a.label, "group", find(groups, grp).name); continue; } note("acct", "account_add", a.label, s === "own" || user(me).role !== "admin" ? "own" : "shared"); for (const g of gids || []) flip(find(groups, g).items, a.id, true); } },
    forget(a) { shares.delete(a.id); note("acct", "account_delete", a.label); for (const x of groups.concat(users)) flip(x.items, a.id, false); },
  };
})();
