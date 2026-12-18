/* ---------- 15c. automatic in-use (me menu → "자동 사용 표시") ----------
   Personal tokens, and what to put on one's own machine: a hook for Claude Code and Codex that tells the hub which
   account is in use, and the MCP endpoint. Nothing is changed on the machine from here; the panel shows commands. */
const AU = { list: null, max: 5, secret: "", made: null, os: "", said: "" };
const auOs = () => { const p = ((navigator.userAgentData && navigator.userAgentData.platform) || navigator.platform || navigator.userAgent || "").toLowerCase(); return /win/.test(p) ? "win" : /mac|iphone|ipad/.test(p) ? "mac" : "linux"; };
/* the snippets for this hub and this system. No token is in them: the setup asks for it (hidden input), and MCP reads it
   from the environment variable AISCOUTER_TOKEN. The setup checks the script against the hash the hub worked out. */
function auSnips(os) {
  const U = DEMO_MODE ? "https://aiscouter.example.com" : location.origin, /* the demo shows a documentation address */ win = os === "win", H = AU.hash || { sh: "", ps1: "" };
  /* download, check against the hub's hash, then let the script itself do the rest (token, settings file, and, if one
     says yes, the Claude Code and Codex settings) */
  const setup = win
    ? `$u = '${U}'; $d = Join-Path $HOME '.aiscouter'; New-Item -ItemType Directory -Force $d | Out-Null; $s = Join-Path $d 'aiscouter-hook.ps1'; [Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor 3072; Invoke-WebRequest -UseBasicParsing "$u/hook/aiscouter-hook.ps1" -OutFile "$s.new"; if ((Get-FileHash -Algorithm SHA256 -LiteralPath "$s.new").Hash -ne '${H.ps1}') { Remove-Item -LiteralPath "$s.new"; 'aiscouter: the downloaded script does not match; nothing installed' } else { Move-Item -Force -LiteralPath "$s.new" $s; & (Get-Process -Id $PID).Path -NoProfile -ExecutionPolicy Bypass -File $s setup $u }`
    : `mkdir -p ~/.aiscouter && curl -fsS '${U}/hook/aiscouter-hook.sh' -o ~/.aiscouter/hook.new && if [ "$( (sha256sum ~/.aiscouter/hook.new 2>/dev/null || shasum -a 256 ~/.aiscouter/hook.new) | cut -d ' ' -f 1)" = '${H.sh}' ]; then mv ~/.aiscouter/hook.new ~/.aiscouter/aiscouter-hook.sh && sh ~/.aiscouter/aiscouter-hook.sh setup '${U}'; else rm -f ~/.aiscouter/hook.new; echo 'aiscouter: the downloaded script does not match; nothing installed'; fi`;
  const uninstall = win ? `& (Get-Process -Id $PID).Path -NoProfile -ExecutionPolicy Bypass -File "$HOME\\.aiscouter\\aiscouter-hook.ps1" uninstall` : "sh ~/.aiscouter/aiscouter-hook.sh uninstall";
  /* the Claude Code plugin: from the public repository */
  const plugin = "/plugin marketplace add raeseoklee/aiscouter\n/plugin install aiscouter@aiscouter";
  const cmd = win ? "powershell -NoProfile -NonInteractive -ExecutionPolicy Bypass -File \"$USERPROFILE/.aiscouter/aiscouter-hook.ps1\"" : "sh ~/.aiscouter/aiscouter-hook.sh";
  const claude = JSON.stringify({ hooks: { UserPromptSubmit: [{ hooks: [{ type: "command", command: cmd + " claude", timeout: 5 }] }], Stop: [{ hooks: [{ type: "command", command: cmd + " claude stop", timeout: 5 }] }], SessionEnd: [{ hooks: [{ type: "command", command: cmd + " claude end", timeout: 5 }] }] } }, null, 2);
  /* Codex with hooks: the same events as Claude Code in hooks.json (and Interrupt for Esc); the end of a session gets
     3 seconds at most. On Windows Codex runs the command through PowerShell or cmd.exe, so it carries the full path,
     which only the setup knows: the panel shows the shape with the path part marked */
  const PH = "\u0000";
  const xcmd = win ? "powershell.exe -NoProfile -NonInteractive -ExecutionPolicy Bypass -File \"" + PH + "\" codex" : "sh ~/.aiscouter/aiscouter-hook.sh codex";
  const xe = (c, s) => [{ hooks: [{ type: "command", command: xcmd + " " + c, timeout: s }] }];
  const xjson = JSON.stringify({ hooks: { UserPromptSubmit: xe("start", 5), Stop: xe("stop", 5), Interrupt: xe("stop", 3), SessionEnd: xe("end", 3) } }, null, 2);
  const codexHooks = win ? xjson.split(PH.replace(/./, "\\u0000")).flatMap((x, i) => (i ? [t("ax_path"), x] : [x])) : xjson;
  /* Codex runs notify without a shell and adds one JSON argument at the end */
  /* on Windows the line needs the full path, which only the setup knows: it prints the line and copies it to the clipboard.
     The panel shows the shape with the path part marked, and offers no copy button for it */
  const codex = win ? ["notify = ['powershell.exe', '-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', '", t("ax_path"), "', 'codex']"] : "notify = [\"sh\", \"-c\", \"sh \\\"$HOME/.aiscouter/aiscouter-hook.sh\\\" codex \\\"$1\\\"\", \"aiscouter\"]";
  /* single quotes: the shell leaves ${AISCOUTER_TOKEN} alone and Claude Code expands it when it connects */
  const mcpClaude = `claude mcp add --transport http aiscouter ${U}/mcp --header 'Authorization: Bearer \${AISCOUTER_TOKEN}'`;
  const mcpCodex = `[mcp_servers.aiscouter]\nurl = "${U}/mcp"\nbearer_token_env_var = "AISCOUTER_TOKEN"`;
  return { setup, uninstall, plugin, claude, codexHooks, codex, mcpClaude, mcpCodex };
}
/* a block to copy; the button says "복사", not "링크 복사" */
function auCode(text, k) {
  const b = acBtn("", t("ax_copy"), () => copyText(text).then(() => { b.textContent = t("copied"); setTimeout(() => { b.textContent = t("ax_copy"); }, 1500); }).catch(() => { /* the text stays visible */ }), { "data-f": "auk:" + k, "aria-label": t("ax_copy") });
  return h("div", { class: "au-c" }, h("pre", { class: "au-pre", tabindex: "0", "data-f": "auc:" + k }, text), b);
}
/* a shape to follow, not to copy: the odd parts are placeholders, marked as such */
function auShape(parts, k) {
  return h("div", { class: "au-c" }, h("pre", { class: "au-pre", tabindex: "0", "data-f": "auc:" + k }, ...parts.map((x, i) => (i % 2 ? h("span", { class: "au-ph" }, x) : x))));
}
/* the script version a token last reported with, and whether a newer one is served: an old script (no version sent)
   that still reports counts as old too */
const auVer = (x, cur) => (x.hook_version ? t("ax_ver", x.hook_version) : x.ping_at ? t("ax_ver_no") : "");
const auOld = (x, cur) => !!x.ping_at && !!cur && (!x.hook_version || x.hook_version < cur);
/* what came of the last report, in plain words: "Claude · l***8@example.com → …". The owner sees the account and the
   (masked) address; an admin only the outcome */
function auResult(x) {
  const o = x.ping; if (!o || !o.result) return "";
  const known = ["on", "extended", "working", "work_done", "switched", "other_session", "own_private", "ended", "manual_mark_kept", "marks_off_for_account", "auto_paused", "no_matching_account", "several_match", "not_claude_or_codex"];
  const k = known.includes(o.result) ? o.result : "other", nf = k === "no_matching_account" && o.provider === "codex" ? "ax_r_no_matching_account_x" : "ax_r_" + k;
  const who = [o.provider === "codex" ? "Codex" : o.provider === "claude" ? "Claude" : "", o.email || ""].filter(Boolean).join(" \u00b7 ");
  return t("ax_r", (who ? who + " \u2192 " : "") + t(nf, o.label || t("ax_r_acct")));
}
function auRow(x, cur, btn) {
  const v = auVer(x, cur), r = auResult(x), bad = x.ping && /^(no_matching_account|several_match|not_claude_or_codex|marks_off_for_account)$/.test(x.ping.result);
  return h("li", null, h("div", null, h("b", null, x.name), h("small", null, t("ax_row", fmtDay(ts(x.created_at)), auWhen(x.used_at), auWhen(x.ping_at)) + (v ? " \u00b7 " + v : "")),
    r ? h("small", { class: bad ? "au-old" : "au-res" }, r) : null,
    auOld(x, cur) ? h("small", { class: "au-old", role: "note" }, t("ax_old")) : null), btn);
}
async function auLoad() { const r = await apiGet("/api/v1/me/tokens"); AU.list = r.tokens; AU.max = r.max; AU.hash = r.hook_sha256; AU.ver = r.hook_version || 0; AU.board = !!r.board; }
/* plain http outside this machine: the setup downloads code, so say where it is safe to run */
const auPlain = () => location.protocol !== "https:" && !/^(localhost|127\.\d+\.\d+\.\d+|\[::1\])$/.test(location.hostname);
const auWhen = s => (s ? fmtAgo(Date.now() - ts(s)) : t("ax_never"));
function auBody(redraw) {
  const L = AU.list || [], S = auSnips(AU.os), full = L.length >= AU.max;
  const name = field("auN", t("ax_name"), "", { maxlength: 40, value: t("ax_name_def") }), pw = field("auP", t("ax_pw"), "", { type: "password", autocomplete: "current-password" });
  const make = async () => {
    const v = name.i.value.trim(); if (!v) { name.i.focus(); return; } if (!pw.i.value) { pw.i.focus(); return; }
    try { const r = await api("POST", "me/tokens", { name: v, password: pw.i.value }); AU.secret = r.secret; AU.made = r.token.id; AU.err = ""; await auLoad(); } catch (e) { AU.err = errText(e); }
    redraw(AU.err ? "auP" : "aum");
  };
  const drop = async x => { if (!(await ask(t("ax_drop_h", x.name), t("ax_drop_p"), null, t("ax_drop"), null, true))) return; try { await api("POST", "me/tokens/" + enc(x.id) + "/delete"); if (AU.made === x.id) { AU.secret = ""; AU.made = null; } await auLoad(); } catch (e) { tell(errText(e)); } redraw(); };
  /* the last report the hub has seen from any of one's tokens */
  const test = async () => { try { await auLoad(); const x = AU.list.filter(x => x.ping_at).sort((a, b) => ts(b.ping_at) - ts(a.ping_at))[0]; AU.said = x ? t("ax_seen", auWhen(x.ping_at), x.ping_client === "codex" ? "Codex" : x.ping_client === "claude-code" ? "Claude Code" : "?", x.name) + (auResult(x) ? " " + auResult(x) : "") : t("ax_none"); } catch (e) { AU.said = errText(e); } redraw("aut"); };
  const rows = L.map(x => auRow(x, AU.ver, acBtn("plain", t("ax_drop"), () => drop(x), { "data-f": "aud:" + x.id, "aria-label": x.name + ": " + t("ax_drop") })));
  const os = h("div", { class: "seg", role: "group", id: "auO", "aria-label": t("ax_os") }); segBtns(os, [["win", "Windows"], ["mac", "macOS"], ["linux", "Linux"]], AU.os, v => { AU.os = v; redraw("auO" + v); });
  return [
    h("p", { class: "adm-s" }, t("ax_intro")),
    h("h3", null, t("ax_tokens")), rows.length ? h("ul", { class: "plist au-l" }, rows) : h("p", { class: "quiet" }, t("ax_notok")),
    h("p", { class: "quiet" }, t("ax_life")),
    AU.board ? h("p", { class: "quiet" }, t("ax_board")) : full ? h("p", { class: "quiet" }, t("ax_full", AU.max)) : h("div", { class: "au-new", on: { keydown: e => { if (e.key === "Enter" && e.target.matches("input")) make(); } } }, h("div", { class: "au-f2" }, h("div", null, name.row), h("div", null, pw.row)), acBtn("primary", t("ax_make"), make, { "data-f": "aum" }), AU.err ? h("div", { class: "err", role: "alert" }, AU.err) : null),
    AU.secret ? h("div", { class: "au-sec", role: "status" }, h("p", null, h("b", null, t("ax_once"))), auCode(AU.secret, "sec")) : null,
    h("h3", null, t("ax_setup")), auPlain() ? h("p", { class: "au-warn", role: "note" }, t("ax_http")) : null, h("div", { class: "au-os" }, h("span", { class: "quiet" }, t("ax_os")), os),
    h("p", null, t(AU.os === "win" ? "ax_s1w" : "ax_s1")), auCode(S.setup, "setup"), h("p", { class: "quiet" }, t("ax_s1n")),
    h("div", { class: "au-t" }, acBtn("", t("ax_test"), test, { "data-f": "aut" }), h("span", { role: "status", class: "quiet" }, AU.said)),
    h("details", { class: "au-man" }, h("summary", null, t("ax_man")),
      h("p", null, t(AU.os === "win" ? "ax_s2w" : "ax_s2", AU.os === "win" ? "%USERPROFILE%\\.claude\\settings.json" : "~/.claude/settings.json")), auCode(S.claude, "claude"),
      h("p", null, t("ax_s3h", AU.os === "win" ? "%USERPROFILE%\\.codex\\hooks.json" : "~/.codex/hooks.json")), Array.isArray(S.codexHooks) ? auShape(S.codexHooks, "codexh") : auCode(S.codexHooks, "codexh"),
      h("p", null, t(AU.os === "win" ? "ax_s3w" : "ax_s3", AU.os === "win" ? "%USERPROFILE%\\.codex\\config.toml" : "~/.codex/config.toml")), Array.isArray(S.codex) ? auShape(S.codex, "codex") : auCode(S.codex, "codex")),
    h("h3", null, t("ax_plug")), h("p", null, t("ax_plug_p")), auCode(S.plugin, "plug"), h("p", { class: "quiet" }, t("ax_plug_n")),
    h("h3", null, t("ax_mcp")), h("p", null, t("ax_mcp_p")), auCode(S.mcpClaude, "mc"), h("p", null, t("ax_mcp_x")), auCode(S.mcpCodex, "mx"), h("p", { class: "quiet" }, t("ax_mcp_n")),
    h("h3", null, t("ax_un")), h("p", null, t(AU.os === "win" ? "ax_un_pw" : "ax_un_p")), auCode(S.uninstall, "un"),
    h("p", { class: "quiet au-f" }, t("ax_safe")),
  ];
}
async function autoDialog() {
  AU.os = AU.os || auOs(); AU.secret = ""; AU.made = null; AU.said = ""; AU.err = "";
  try { await auLoad(); } catch (e) { tell(errText(e)); return; }
  const prev = document.activeElement, body = h("div", { class: "dlg-b" });
  const redraw = k => { const f = k || (document.activeElement && body.contains(document.activeElement) ? document.activeElement.getAttribute("data-f") : null), y = body.scrollTop; clear(body); addKids(body, auBody(redraw)); body.scrollTop = y; if (f) { const e = body.querySelector('[data-f="' + CSS.escape(f) + '"]'); if (e) e.focus({ preventScroll: true }); } };
  const close = () => { document.removeEventListener("keydown", key, true); back.remove(); AU.secret = ""; if (prev && prev.isConnected) prev.focus({ preventScroll: true }); };
  const dlg = h("div", { class: "dlg au-d", role: "dialog", "aria-modal": "true", "aria-labelledby": "auT" }, h("div", { class: "dlg-h" }, h("h2", { id: "auT" }, t("ax_h"))), body, h("div", { class: "dlg-f" }, acBtn("primary", t("ac_close"), close, { "data-f": "aux" })));
  const back = h("div", { class: "back" }, dlg), key = trapKeys(dlg, close);
  document.addEventListener("keydown", key, true); document.body.append(back); redraw(); $("#auN") ? $("#auN").focus() : dlg.querySelector("[data-f=aux]").focus();
}
/* admins: somebody's tokens in their detail, without secrets */
function admTokens(u, box) {
  const draw = async () => {
    let r; try { r = await api("GET", "people/" + enc(u.id) + "/tokens"); } catch (e) { clear(box).append(h("p", { class: "quiet" }, errText(e))); return; }
    clear(box).append(r.tokens.length ? h("ul", { class: "plist" }, r.tokens.map(x => auRow(x, r.hook_version || 0,
      acBtn("plain", t("ax_drop"), async () => { if (await ask(t("ax_drop_h", x.name), t("ax_drop_pa", u.name), null, t("ax_drop"), null, true)) { try { await api("POST", "people/" + enc(u.id) + "/tokens/" + enc(x.id) + "/delete"); } catch (e) { tell(errText(e)); } draw(); } }, { "data-f": "atd:" + x.id, "aria-label": x.name + ": " + t("ax_drop") })))) : h("p", { class: "quiet" }, t("ax_notok_a")));
  };
  draw(); return box;
}
