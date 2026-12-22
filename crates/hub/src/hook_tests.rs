//! The hook scripts' own setup and uninstall, run in throwaway home folders:
//! they change only the aiscouter entries of the Claude Code and Codex
//! settings, keep a backup, and leave a file alone that they cannot change
//! safely. The sh script runs under `sh` (and `dash` where there is one), the
//! PowerShell script under `pwsh` where there is one.

use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const TOKEN: &str = "asc_aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

fn script(ext: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("web/hook/aiscouter-hook.{ext}"))
}

fn have(prog: &str) -> bool {
    Command::new("sh").arg("-c").arg(format!("command -v {prog}")).stdout(Stdio::null()).status().is_ok_and(|s| s.success())
}

/// A home folder with the script installed where the setup puts it.
struct Home(PathBuf);

impl Home {
    fn new(ext: &str) -> Home {
        let d = std::env::temp_dir().join(format!("aiscouter-home-{}-{}", std::process::id(), aiscouter_hub::random_hex(6).unwrap()));
        std::fs::create_dir_all(d.join(".aiscouter")).unwrap();
        std::fs::copy(script(ext), d.join(format!(".aiscouter/aiscouter-hook.{ext}"))).unwrap();
        Home(d)
    }
    fn p(&self, rel: &str) -> PathBuf {
        self.0.join(rel)
    }
    fn put(&self, rel: &str, text: &str) {
        let f = self.p(rel);
        std::fs::create_dir_all(f.parent().unwrap()).unwrap();
        std::fs::write(f, text).unwrap();
    }
    fn get(&self, rel: &str) -> String {
        std::fs::read_to_string(self.p(rel)).unwrap_or_default()
    }
    fn json(&self, rel: &str) -> Value {
        serde_json::from_str(&self.get(rel)).unwrap_or_else(|e| panic!("{rel} is not JSON ({e}): {}", self.get(rel)))
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Runs the installed script with `args`, the answers on standard input, and
/// nothing of this machine's environment but PATH.
fn run(shell: &str, h: &Home, args: &[&str], input: &str, wire: &str) -> String {
    run_with(shell, h, args, input, wire, false)
}

/// [`run`], for a Codex that runs hooks (`codex_hooks`) or not; Codex itself
/// is never asked.
fn run_with(shell: &str, h: &Home, args: &[&str], input: &str, wire: &str, codex_hooks: bool) -> String {
    let ps = shell == "pwsh";
    let mut c = Command::new(shell);
    if ps {
        c.args(["-NoProfile", "-File"]).arg(h.p(".aiscouter/aiscouter-hook.ps1"));
    } else {
        c.arg(h.p(".aiscouter/aiscouter-hook.sh"));
    }
    c.args(args).env_clear().env("HOME", &h.0).env("PATH", std::env::var("PATH").unwrap_or_default());
    c.env("AISCOUTER_CODEX_HOOKS", if codex_hooks { "yes" } else { "no" });
    if !wire.is_empty() {
        c.env("AISCOUTER_WIRE", wire);
    }
    let mut ch = c.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    use std::io::Write;
    // A script that refuses its arguments ends without reading the input.
    if let Err(e) = ch.stdin.take().unwrap().write_all(input.as_bytes()) {
        assert_eq!(e.kind(), std::io::ErrorKind::BrokenPipe, "{e}");
    }
    let o = ch.wait_with_output().unwrap();
    format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr))
}

fn shells() -> Vec<&'static str> {
    let mut v = vec!["sh"];
    if have("dash") {
        v.push("dash");
    }
    if have("pwsh") {
        v.push("pwsh");
    }
    v
}

fn ext(shell: &str) -> &'static str {
    if shell == "pwsh" { "ps1" } else { "sh" }
}

const SETTINGS: &str = ".claude/settings.json";
const TOML: &str = ".codex/config.toml";

fn ours(v: &Value, ev: &str) -> usize {
    v["hooks"][ev].as_array().map(|a| a.iter().filter(|e| e.to_string().contains("aiscouter-hook")).count()).unwrap_or(0)
}

#[test]
fn setup_writes_settings_where_there_were_none_and_again_changes_nothing() {
    for sh in shells() {
        let h = Home::new(ext(sh));
        let out = run(sh, &h, &["setup", "https://aiscouter.example.com/"], &format!("{TOKEN}\n"), "yes");
        let conf = h.get(".aiscouter-hook");
        assert!(conf.contains("AISCOUTER_URL=https://aiscouter.example.com\n") && conf.contains(TOKEN), "{sh}: {out}");
        let v = h.json(SETTINGS);
        assert_eq!((ours(&v, "UserPromptSubmit"), ours(&v, "Stop"), ours(&v, "SessionEnd")), (1, 1, 1), "{sh}");
        assert!(v["hooks"]["SessionEnd"].to_string().contains("claude end"), "{sh}");
        assert!(v["hooks"]["Stop"].to_string().contains("claude stop"), "{sh}");
        let first = h.get(TOML).lines().next().unwrap_or("").to_string();
        assert!(first.starts_with("notify = ") && first.contains("aiscouter-hook"), "{sh}: {first}");
        if sh == "pwsh" {
            assert!(first.contains(&h.p(".aiscouter/aiscouter-hook.ps1").display().to_string()), "the real path: {first}");
            assert!(!h.get(SETTINGS).starts_with('\u{feff}'), "no byte order mark");
        }
        // Again, keeping the token (an empty answer): nothing asked for a token, nothing changes.
        let (s1, t1) = (h.get(SETTINGS), h.get(TOML));
        let out = run(sh, &h, &["setup", "https://aiscouter.example.com"], "\n", "yes");
        assert!(out.contains("Keep it") && !out.contains("aiscouter token"), "{sh}: {out}");
        assert!(h.get(".aiscouter-hook").contains(TOKEN));
        assert_eq!((h.get(SETTINGS), h.get(TOML)), (s1, t1), "{sh}: idempotent");
    }
}

#[test]
fn setup_merges_into_existing_settings_and_uninstall_takes_out_only_its_own() {
    for sh in shells() {
        let h = Home::new(ext(sh));
        let before = r#"{
  "model": "x",
  "hooks": {
    "UserPromptSubmit": [ { "hooks": [ { "type": "command", "command": "echo \"hi\" [x] {y}" } ] } ],
    "PreToolUse": [ { "matcher": "Bash", "hooks": [ { "type": "command", "command": "true" } ] } ]
  },
  "env": { "A": "b\\\"c" }, "n": -1.5e3, "t": true, "z": null
}
"#;
        h.put(SETTINGS, before);
        h.put(TOML, "model = \"o3\"\n\n[mcp_servers.x]\nurl = \"https://x.example.com\"\n");
        run(sh, &h, &["setup", "https://aiscouter.example.com"], &format!("{TOKEN}\n"), "yes");
        let v = h.json(SETTINGS);
        assert_eq!(v["model"], "x", "{sh}");
        assert_eq!(v["env"]["A"], "b\\\"c", "{sh}");
        assert_eq!(v["hooks"]["UserPromptSubmit"].as_array().unwrap().len(), 2, "{sh}: one of theirs, one of ours");
        assert_eq!(v["hooks"]["PreToolUse"][0]["matcher"], "Bash", "{sh}");
        assert_eq!((ours(&v, "UserPromptSubmit"), ours(&v, "Stop"), ours(&v, "SessionEnd")), (1, 1, 1), "{sh}");
        assert_eq!(h.get(&format!("{SETTINGS}.bak-aiscouter")), before, "{sh}: backup");
        assert!(h.get(TOML).starts_with("notify = ") && h.get(TOML).contains("[mcp_servers.x]"), "{sh}");
        // Uninstall: theirs stay, ours go, and so do the script and the settings file.
        let out = run(sh, &h, &["uninstall"], "", "");
        let v = h.json(SETTINGS);
        assert_eq!((ours(&v, "UserPromptSubmit"), ours(&v, "Stop"), ours(&v, "SessionEnd")), (0, 0, 0), "{sh}: {out}");
        assert!(v["hooks"]["UserPromptSubmit"].to_string().contains("hi"), "{sh}");
        assert!(v["hooks"].get("SessionEnd").is_none() && v["hooks"].get("Stop").is_none(), "{sh}: an event left empty goes");
        assert!(!h.get(TOML).contains("aiscouter") && h.get(TOML).contains("[mcp_servers.x]"), "{sh}");
        assert!(!h.p(".aiscouter").exists() && !h.p(".aiscouter-hook").exists(), "{sh}");
        assert!(out.contains("Revoke the token"), "{sh}: {out}");
        // Again, with everything gone: still fine.
        std::fs::create_dir_all(h.p(".aiscouter")).unwrap();
        std::fs::copy(script(ext(sh)), h.p(&format!(".aiscouter/aiscouter-hook.{}", ext(sh)))).unwrap();
        std::fs::remove_file(h.p(SETTINGS)).unwrap();
        run(sh, &h, &["uninstall"], "", "");
        assert!(!h.p(".aiscouter").exists() && !h.p(SETTINGS).exists(), "{sh}");
    }
}

#[test]
fn setup_leaves_alone_what_it_cannot_change_safely() {
    for sh in shells() {
        let h = Home::new(ext(sh));
        let broken = "{ \"hooks\": { \"UserPromptSubmit\": [ }\n";
        h.put(SETTINGS, broken);
        // A notify line over several lines cannot be kept safely: it stays, and the line to use is printed.
        let multi = "notify = [\n  \"other\",\n]\n";
        h.put(TOML, multi);
        let out = run(sh, &h, &["setup", "https://aiscouter.example.com"], &format!("{TOKEN}\n"), "yes");
        assert_eq!(h.get(SETTINGS), broken, "{sh}: malformed JSON is not touched");
        assert!(out.contains("not valid JSON") || out.contains("not a valid JSON"), "{sh}: {out}");
        assert_eq!(h.get(TOML), multi, "{sh}: a notify of another program stays");
        assert!(out.contains("another program") && out.lines().any(|l| l.starts_with("notify = ") && l.contains("aiscouter-hook")), "{sh}: {out}");
        assert!(!h.p(".aiscouter/codex-notify-next.json").exists(), "{sh}");
        if sh != "pwsh" {
            // hooks of another shape (PowerShell reads it as an object and refuses the same way)
            h.put(SETTINGS, "{\"hooks\": \"x\"}");
            let out = run(sh, &h, &["setup", "https://aiscouter.example.com"], "\n", "yes");
            assert_eq!(h.get(SETTINGS), "{\"hooks\": \"x\"}", "{sh}: {out}");
        }
        // An empty object takes them.
        h.put(SETTINGS, "{}");
        run(sh, &h, &["setup", "https://aiscouter.example.com"], "\n", "claude");
        assert_eq!(ours(&h.json(SETTINGS), "UserPromptSubmit"), 1, "{sh}");
    }
}

#[test]
fn setup_without_wiring_or_with_a_wrong_token_changes_nothing() {
    for sh in shells() {
        let h = Home::new(ext(sh));
        let out = run(sh, &h, &["setup", "https://aiscouter.example.com"], &format!("{TOKEN}\n"), "no");
        assert!(!h.p(".claude").exists() && !h.p(".codex").exists(), "{sh}: {out}");
        assert!(h.p(".aiscouter-hook").exists(), "{sh}");
        let h = Home::new(ext(sh));
        run(sh, &h, &["setup", "https://aiscouter.example.com"], "not-a-token\n", "yes");
        assert!(!h.p(".aiscouter-hook").exists() && !h.p(".claude").exists(), "{sh}");
        run(sh, &h, &["setup", "ftp://x"], &format!("{TOKEN}\n"), "yes");
        assert!(!h.p(".aiscouter-hook").exists(), "{sh}: only an http(s) hub address");
    }
}

#[test]
fn the_plugin_ships_the_served_scripts() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../integrations/claude-code-plugin");
    for e in ["sh", "ps1"] {
        assert_eq!(std::fs::read_to_string(root.join(format!("scripts/aiscouter-hook.{e}"))).unwrap(), std::fs::read_to_string(script(e)).unwrap(), "copy the served {e} script into the plugin");
    }
    let hooks: Value = serde_json::from_str(&std::fs::read_to_string(root.join("hooks/hooks.json")).unwrap()).unwrap();
    for (ev, arg) in [("UserPromptSubmit", "claude;"), ("Stop", "claude stop;"), ("SessionEnd", "claude end;")] {
        let c = hooks["hooks"][ev][0]["hooks"][0]["command"].as_str().unwrap();
        assert_eq!(c.matches(arg).count(), 2, "{ev}: {c}");
        assert!(c.contains("${CLAUDE_PLUGIN_ROOT}/scripts/aiscouter-hook.sh") && c.contains("${CLAUDE_PLUGIN_ROOT}/scripts/aiscouter-hook.ps1"), "{c}");
    }
    let mcp: Value = serde_json::from_str(&std::fs::read_to_string(root.join(".mcp.json")).unwrap()).unwrap();
    assert_eq!(mcp["mcpServers"]["aiscouter"]["url"], "${user_config.hub_url}/mcp");
}

/// Settings from a version 2 setup (no Stop hook): setup again adds Stop only.
#[test]
fn setup_again_adds_the_stop_hook_to_older_settings() {
    for sh in shells() {
        let h = Home::new(ext(sh));
        let cmd = "sh ~/.aiscouter/aiscouter-hook.sh";
        let old = format!(r#"{{"hooks":{{"UserPromptSubmit":[{{"hooks":[{{"type":"command","command":"{cmd} claude","timeout":5}}]}}],"SessionEnd":[{{"hooks":[{{"type":"command","command":"{cmd} claude end","timeout":5}}]}}]}}}}"#);
        h.put(SETTINGS, &old);
        let out = run(sh, &h, &["setup", "https://aiscouter.example.com"], &format!("{TOKEN}\n"), "claude");
        let v = h.json(SETTINGS);
        assert_eq!((ours(&v, "UserPromptSubmit"), ours(&v, "Stop"), ours(&v, "SessionEnd")), (1, 1, 1), "{sh}: {out}");
        let out = run(sh, &h, &["setup", "https://aiscouter.example.com"], "\n", "claude");
        assert!(out.contains("already"), "{sh}: {out}");
    }
}

/// The line the Codex desktop app's computer-use helper writes (Windows).
const CUA: &str = r#"notify = [ "C:\\Users\\you\\AppData\\Local\\OpenAI\\Codex\\runtimes\\cua_node\\0a1b2c3d\\bin\\node_modules\\@oai\\sky\\bin\\windows\\codex-computer-use.exe", "turn-ended" ]"#;

#[test]
fn setup_chains_a_notify_program_that_was_there_and_uninstall_puts_it_back() {
    for sh in shells() {
        let h = Home::new(ext(sh));
        let toml = format!("{CUA}\nmodel = \"o3\"\n");
        h.put(TOML, &toml);
        let out = run(sh, &h, &["setup", "https://aiscouter.example.com"], &format!("{TOKEN}\n"), "codex");
        let next: Value = serde_json::from_str(&h.get(".aiscouter/codex-notify-next.json")).unwrap_or_else(|_| panic!("{sh}: {out}"));
        assert_eq!(next, serde_json::json!([r"C:\Users\you\AppData\Local\OpenAI\Codex\runtimes\cua_node\0a1b2c3d\bin\node_modules\@oai\sky\bin\windows\codex-computer-use.exe", "turn-ended"]), "{sh}");
        let first = h.get(TOML).lines().next().unwrap_or("").to_string();
        assert!(first.contains("aiscouter-hook") && h.get(TOML).contains("model = \"o3\""), "{sh}: {first}");
        // Again: nothing changes.
        let t1 = h.get(TOML);
        run(sh, &h, &["setup", "https://aiscouter.example.com"], "\n", "codex");
        assert_eq!(h.get(TOML), t1, "{sh}");
        run(sh, &h, &["uninstall"], "", "");
        assert_eq!(h.get(TOML).trim_end(), toml.trim_end(), "{sh}: the line is back as it was");
    }
}

#[test]
fn setup_asks_before_chaining_and_no_leaves_the_line() {
    for sh in shells() {
        let h = Home::new(ext(sh));
        h.put(TOML, "notify = [\"other\"]\n");
        // token, "add the hooks?" (yes), "keep it and chain?" (no)
        let out = run(sh, &h, &["setup", "https://aiscouter.example.com"], &format!("{TOKEN}\ny\nn\n"), "");
        assert_eq!(h.get(TOML), "notify = [\"other\"]\n", "{sh}: {out}");
        assert!(out.contains("run it after each aiscouter report") && !h.p(".aiscouter/codex-notify-next.json").exists(), "{sh}: {out}");
    }
}

/// After the report the chained program runs with its own arguments and the
/// event as the last one, as Codex would run it, never through a shell string.
#[test]
fn the_chained_program_gets_its_arguments_and_the_event() {
    use std::os::unix::fs::PermissionsExt;
    for sh in shells() {
        let h = Home::new(ext(sh));
        let prog = h.p("bin/other");
        h.put("bin/other", &format!("#!/bin/sh\nfor a in \"$@\"; do printf '[%s]\\n' \"$a\"; done > '{}.tmp'\nmv '{0}.tmp' '{0}'\n", h.p("ran").display()));
        std::fs::set_permissions(&prog, std::fs::Permissions::from_mode(0o755)).unwrap();
        h.put(TOML, &format!("notify = [\"{}\", 'a b; $(touch x)', \"q\\\"x\"]\n", prog.display()));
        let out = run(sh, &h, &["setup", "https://aiscouter.example.com"], &format!("{TOKEN}\n"), "codex");
        assert!(h.p(".aiscouter/codex-notify-next.json").exists(), "{sh}: {out}");
        let event = r#"{"type":"agent-turn-complete","thread-id":"th-1","last-assistant-message":"it's \"done\" $(x)"}"#;
        // Without the settings file nothing is sent anywhere; the chained program runs all the same.
        std::fs::remove_file(h.p(".aiscouter-hook")).unwrap();
        run(sh, &h, &["codex", event], "", "");
        for _ in 0..100 {
            if h.p("ran").exists() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        assert_eq!(h.get("ran"), format!("[a b; $(touch x)]\n[q\"x]\n[{event}]\n"), "{sh}");
        assert!(!h.p("x").exists() && !h.p(".aiscouter/x").exists(), "{sh}: no shell ran the arguments");
    }
}

/// Runs the hook as Claude Code or Codex would, with a hub on this machine
/// that takes the one report; the report's body, or None.
fn report(shell: &str, args: &[&str], stdin: Option<&str>) -> Option<Value> {
    use std::io::{Read, Write};
    let h = Home::new(ext(shell));
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    h.put(".aiscouter-hook", &format!("AISCOUTER_URL=http://127.0.0.1:{port}\nAISCOUTER_TOKEN={TOKEN}\n"));
    h.put(".claude.json", r#"{"oauthAccount":{"emailAddress":"a@mail.test","organizationUuid":"org-1"}}"#);
    h.put(".codex/auth.json", r#"{"tokens":{"account_id":"acct-1"}}"#);
    let ps = shell == "pwsh";
    let mut c = Command::new(shell);
    if ps {
        c.args(["-NoProfile", "-NonInteractive", "-File"]).arg(h.p(".aiscouter/aiscouter-hook.ps1"));
    } else {
        c.arg(h.p(".aiscouter/aiscouter-hook.sh"));
    }
    c.args(args).env_clear().env("HOME", &h.0).env("PATH", std::env::var("PATH").unwrap_or_default());
    let t0 = std::time::Instant::now();
    match stdin {
        Some(text) => {
            let mut ch = c.stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().unwrap();
            ch.stdin.take().unwrap().write_all(text.as_bytes()).unwrap();
            assert!(ch.wait().unwrap().success());
        }
        None => assert!(c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status().unwrap().success()),
    }
    assert!(t0.elapsed() < std::time::Duration::from_secs(if ps { 8 } else { 3 }), "{shell}: the hook returns at once");
    l.set_nonblocking(true).unwrap();
    for _ in 0..100 {
        if let Ok((mut s, _)) = l.accept() {
            s.set_nonblocking(false).unwrap();
            s.set_read_timeout(Some(std::time::Duration::from_secs(5))).unwrap();
            let mut buf = Vec::new();
            let mut chunk = [0u8; 4096];
            loop {
                let n = s.read(&mut chunk).unwrap_or(0);
                buf.extend_from_slice(&chunk[..n]);
                let text = String::from_utf8_lossy(&buf).to_string();
                if let Some(i) = text.find("\r\n\r\n") {
                    let len = text.lines().find_map(|l| l.to_ascii_lowercase().strip_prefix("content-length:").map(|v| v.trim().parse::<usize>().unwrap_or(0))).unwrap_or(0);
                    if buf.len() >= i + 4 + len || n == 0 {
                        let _ = s.write_all(b"HTTP/1.1 204 No Content\r\nConnection: close\r\n\r\n");
                        return serde_json::from_slice(&buf[i + 4..]).ok();
                    }
                }
                if n == 0 {
                    return None;
                }
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    None
}

#[test]
fn the_hook_sends_the_session_and_the_work_and_never_waits_for_input() {
    let input = r#"{"session_id":"5d1c-ab_9","transcript_path":"/x","hook_event_name":"UserPromptSubmit","prompt":"hi \"there\""}"#;
    for sh in shells() {
        let b = report(sh, &["claude"], Some(input)).unwrap_or_else(|| panic!("{sh}: no report"));
        assert_eq!((b["session"].as_str(), b["work"].as_str(), b["email"].as_str(), b["hook_version"].as_i64()), (Some("5d1c-ab_9"), Some("start"), Some("a@mail.test"), Some(4)), "{sh}: {b}");
        assert!(!b.to_string().contains("there"), "{sh}: only the session id is taken");
        let b = report(sh, &["claude", "stop"], Some(input)).unwrap();
        assert_eq!((b["session"].as_str(), b["work"].as_str()), (Some("5d1c-ab_9"), Some("stop")), "{sh}: {b}");
        let b = report(sh, &["claude", "end"], Some(input)).unwrap();
        assert_eq!((b["session"].as_str(), b["end"].as_bool()), (Some("5d1c-ab_9"), Some(true)), "{sh}: {b}");
        // No input, empty input, a session id of another shape: no session, and no wait.
        for i in [None, Some(""), Some(r#"{"session_id":"a b;c"}"#)] {
            let b = report(sh, &["claude"], i).unwrap_or_else(|| panic!("{sh}: no report for {i:?}"));
            assert!(b.get("session").is_none(), "{sh}: {b}");
        }
        // Codex: the thread from the event, the work done.
        let b = report(sh, &["codex", r#"{"type":"agent-turn-complete","thread-id":"019a-th","turn-id":"t1"}"#], None).unwrap();
        assert_eq!((b["session"].as_str(), b["work"].as_str(), b["account_id"].as_str()), (Some("019a-th"), Some("stop"), Some("acct-1")), "{sh}: {b}");
        // Codex hooks: the session on standard input, as for Claude Code.
        let input = r#"{"session_id":"019b-ses","hook_event_name":"Stop","turn_id":"t2","last_assistant_message":"x"}"#;
        for (arg, work, end) in [("start", Some("start"), None), ("stop", Some("stop"), None), ("end", None, Some(true))] {
            let b = report(sh, &["codex", arg], Some(input)).unwrap_or_else(|| panic!("{sh}: no report for codex {arg}"));
            assert_eq!((b["session"].as_str(), b["work"].as_str(), b["end"].as_bool(), b["account_id"].as_str()), (Some("019b-ses"), work, end, Some("acct-1")), "{sh} codex {arg}: {b}");
        }
        let b = report(sh, &["codex", "start"], None).unwrap();
        assert!(b.get("session").is_none() && b["work"] == "start", "{sh}: {b}");
    }
}

fn codex_hooks(v: &Value) -> [usize; 4] {
    ["UserPromptSubmit", "Stop", "Interrupt", "SessionEnd"].map(|e| ours(v, e))
}

#[test]
fn with_codex_hooks_setup_writes_hooks_json_and_uninstall_takes_them_out() {
    for sh in shells() {
        let h = Home::new(ext(sh));
        let out = run_with(sh, &h, &["setup", "https://aiscouter.example.com"], &format!("{TOKEN}\n"), "codex", true);
        let v = h.json(".codex/hooks.json");
        assert_eq!(codex_hooks(&v), [1, 1, 1, 1], "{sh}: {out}");
        let all = v.to_string();
        assert!(all.contains("codex start") && all.contains("codex stop") && all.contains("codex end"), "{sh}: {all}");
        assert_eq!(v["hooks"]["SessionEnd"][0]["hooks"][0]["timeout"], 3, "{sh}: Codex allows 3 seconds at the end");
        if sh == "pwsh" {
            assert!(all.contains(&h.p(".aiscouter/aiscouter-hook.ps1").display().to_string()), "{sh}: the full path");
        }
        assert!(!h.p(TOML).exists(), "{sh}: no notify line");
        assert!(out.contains("/hooks"), "{sh}: says to trust the hooks: {out}");
        // Again: nothing changes.
        let before = h.get(".codex/hooks.json");
        run_with(sh, &h, &["setup", "https://aiscouter.example.com"], "\n", "codex", true);
        assert_eq!(h.get(".codex/hooks.json"), before, "{sh}");
        // Other hooks stay; uninstall takes out only ours.
        let h = Home::new(ext(sh));
        let theirs = r#"{"description":"mine","hooks":{"PreToolUse":[{"matcher":"Bash","hooks":[{"type":"command","command":"x"}]}],"Stop":[{"hooks":[{"type":"command","command":"y"}]}]}}"#;
        h.put(".codex/hooks.json", theirs);
        run_with(sh, &h, &["setup", "https://aiscouter.example.com"], &format!("{TOKEN}\n"), "codex", true);
        let v = h.json(".codex/hooks.json");
        assert_eq!((codex_hooks(&v), v["hooks"]["Stop"].as_array().unwrap().len(), v["description"].as_str()), ([1, 1, 1, 1], 2, Some("mine")), "{sh}: {v}");
        assert_eq!(h.get(".codex/hooks.json.bak-aiscouter"), theirs, "{sh}: backup");
        run(sh, &h, &["uninstall"], "", "");
        let v = h.json(".codex/hooks.json");
        assert_eq!(codex_hooks(&v), [0, 0, 0, 0], "{sh}: {v}");
        assert_eq!((v["hooks"]["PreToolUse"][0]["matcher"].as_str(), v["hooks"]["Stop"][0]["hooks"][0]["command"].as_str()), (Some("Bash"), Some("y")), "{sh}: {v}");
    }
}

#[test]
fn with_codex_hooks_setup_takes_out_an_earlier_notify_line_and_puts_back_the_one_before() {
    for sh in shells() {
        // Our own plain line: it goes, the rest of the file stays.
        let h = Home::new(ext(sh));
        h.put(TOML, "model = \"o3\"\n");
        run(sh, &h, &["setup", "https://aiscouter.example.com"], &format!("{TOKEN}\n"), "codex");
        assert!(h.get(TOML).contains("aiscouter-hook"), "{sh}");
        let out = run_with(sh, &h, &["setup", "https://aiscouter.example.com"], "\n", "codex", true);
        assert_eq!(h.get(TOML).trim_end(), "model = \"o3\"", "{sh}: {out}");
        assert_eq!(codex_hooks(&h.json(".codex/hooks.json")), [1, 1, 1, 1], "{sh}");
        // Chained to the computer-use helper of the Codex app: its line comes back byte for byte.
        let h = Home::new(ext(sh));
        let toml = format!("{CUA}\nmodel = \"o3\"\n");
        h.put(TOML, &toml);
        run(sh, &h, &["setup", "https://aiscouter.example.com"], &format!("{TOKEN}\n"), "codex");
        assert!(h.p(".aiscouter/codex-notify-next.json").exists(), "{sh}: chained first");
        let out = run_with(sh, &h, &["setup", "https://aiscouter.example.com"], "\n", "codex", true);
        assert_eq!(h.get(TOML).trim_end(), toml.trim_end(), "{sh}: {out}");
        assert!(!h.p(".aiscouter/codex-notify-next.json").exists() && !h.p(".aiscouter/codex-notify-line").exists(), "{sh}: nothing chained any more");
        assert_eq!(codex_hooks(&h.json(".codex/hooks.json")), [1, 1, 1, 1], "{sh}");
        // A notify line of another program that aiscouter never touched stays as it is.
        let h = Home::new(ext(sh));
        h.put(TOML, &toml);
        run_with(sh, &h, &["setup", "https://aiscouter.example.com"], &format!("{TOKEN}\n"), "codex", true);
        assert_eq!(h.get(TOML), toml, "{sh}");
        // Uninstall after that: the notify line is not touched either.
        run(sh, &h, &["uninstall"], "", "");
        assert_eq!(h.get(TOML), toml, "{sh}");
    }
}

#[test]
fn with_codex_hooks_a_malformed_hooks_json_is_left_alone() {
    for sh in shells() {
        let h = Home::new(ext(sh));
        let broken = "{ \"hooks\": { \"Stop\": [ }\n";
        h.put(".codex/hooks.json", broken);
        h.put(TOML, "model = \"o3\"\n");
        run(sh, &h, &["setup", "https://aiscouter.example.com"], &format!("{TOKEN}\n"), "codex");
        let with_notify = h.get(TOML);
        let out = run_with(sh, &h, &["setup", "https://aiscouter.example.com"], "\n", "codex", true);
        assert_eq!(h.get(".codex/hooks.json"), broken, "{sh}: {out}");
        assert!(out.contains("not valid JSON") || out.contains("not a valid JSON"), "{sh}: {out}");
        assert!(out.contains("codex stop"), "{sh}: prints the hooks to merge: {out}");
        assert_eq!(h.get(TOML), with_notify, "{sh}: the notify line keeps working until the hooks are in");
    }
}
