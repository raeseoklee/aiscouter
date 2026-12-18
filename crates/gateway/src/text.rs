//! Terminal output to plain text: strips ANSI/VT sequences, assembles lines
//! (`\r\n` = newline, a lone `\r` restarts the line so spinner redraws do not
//! pile up) and decides what is forwarded to the hub.

use crate::redact::redact;
use std::collections::VecDeque;
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Esc {
    Ground,
    Escape,
    Csi,
    /// OSC / DCS / SOS / PM / APC: string until BEL or ST (`ESC \`).
    Str,
    StrEnd,
    /// `ESC (` and friends take one more character.
    Charset,
}

/// Stateful ANSI stripper and line assembler (input may be split anywhere,
/// including inside UTF-8 sequences and escape sequences).
pub struct Term {
    esc: Esc,
    csi: String,
    utf8_tail: Vec<u8>,
    cur: String,
    pending_cr: bool,
}

impl Default for Term {
    fn default() -> Self {
        Self::new()
    }
}

const MAX_LINE: usize = 8192;

impl Term {
    pub fn new() -> Self {
        Term { esc: Esc::Ground, csi: String::new(), utf8_tail: Vec::new(), cur: String::new(), pending_cr: false }
    }

    /// Feed raw bytes; returns the lines completed by this input.
    pub fn feed(&mut self, bytes: &[u8]) -> Vec<String> {
        let mut buf = std::mem::take(&mut self.utf8_tail);
        buf.extend_from_slice(bytes);
        let mut lines = Vec::new();
        let mut rest: &[u8] = &buf;
        loop {
            match std::str::from_utf8(rest) {
                Ok(s) => {
                    for c in s.chars() {
                        self.step(c, &mut lines);
                    }
                    break;
                }
                Err(e) => {
                    let ok = e.valid_up_to();
                    // SAFETY-free: the prefix is valid UTF-8 by construction.
                    for c in std::str::from_utf8(&rest[..ok]).unwrap_or("").chars() {
                        self.step(c, &mut lines);
                    }
                    match e.error_len() {
                        Some(n) => {
                            self.step('\u{fffd}', &mut lines);
                            rest = &rest[ok + n..];
                        }
                        None => {
                            self.utf8_tail = rest[ok..].to_vec();
                            break;
                        }
                    }
                }
            }
        }
        lines
    }

    /// The current, not yet terminated line.
    /// (After a lone CR the old text is still shown until something replaces it.)
    pub fn partial(&self) -> &str {
        &self.cur
    }

    /// Take the unterminated line (end of output).
    pub fn take_partial(&mut self) -> String {
        self.pending_cr = false;
        std::mem::take(&mut self.cur)
    }

    fn resolve_cr(&mut self) {
        if self.pending_cr {
            self.cur.clear();
            self.pending_cr = false;
        }
    }

    fn push(&mut self, c: char) {
        self.resolve_cr();
        if self.cur.len() < MAX_LINE {
            self.cur.push(c);
        }
    }

    fn step(&mut self, c: char, lines: &mut Vec<String>) {
        match self.esc {
            Esc::Ground => match c {
                '\x1b' => self.esc = Esc::Escape,
                '\u{9b}' => {
                    self.csi.clear();
                    self.esc = Esc::Csi;
                }
                '\u{9d}' | '\u{90}' => self.esc = Esc::Str,
                '\n' => {
                    self.pending_cr = false;
                    lines.push(std::mem::take(&mut self.cur));
                }
                '\r' => self.pending_cr = true,
                '\x08' => {
                    self.resolve_cr();
                    self.cur.pop();
                }
                '\t' => self.push('\t'),
                c if c.is_control() => {}
                c => self.push(c),
            },
            Esc::Escape => {
                self.esc = match c {
                    '[' => {
                        self.csi.clear();
                        Esc::Csi
                    }
                    ']' | 'P' | 'X' | '^' | '_' => Esc::Str,
                    '(' | ')' | '*' | '+' | '-' | '.' | '/' | '#' | '%' | ' ' => Esc::Charset,
                    _ => Esc::Ground,
                }
            }
            Esc::Csi => {
                if ('\x40'..='\x7e').contains(&c) {
                    self.esc = Esc::Ground;
                    if c == 'C' {
                        // Cursor forward: some TUIs use it instead of spaces.
                        let n = self.csi.parse::<usize>().unwrap_or(1).clamp(1, 200);
                        for _ in 0..n {
                            self.push(' ');
                        }
                    }
                } else if self.csi.len() < 32 {
                    self.csi.push(c);
                }
            }
            Esc::Str => match c {
                '\x07' | '\u{9c}' => self.esc = Esc::Ground,
                '\x1b' => self.esc = Esc::StrEnd,
                _ => {}
            },
            Esc::StrEnd => self.esc = if c == '\\' { Esc::Ground } else { Esc::Str },
            Esc::Charset => self.esc = Esc::Ground,
        }
    }
}

fn spinner_or_space(c: char) -> bool {
    c.is_whitespace() || ('\u{2800}'..='\u{28ff}').contains(&c) || "·✢✳✶✻✽*|/-\\◐◓◑◒".contains(c)
}

/// Key for de-duplication: spinner glyphs at either end are ignored.
fn dedupe_key(line: &str) -> String {
    line.trim_matches(spinner_or_space).to_string()
}

/// Decides what is forwarded: completed lines (redacted, de-duplicated against
/// recent redraws), prompts that stay on screen without a newline, a byte cap.
pub struct Forwarder {
    term: Term,
    out: String,
    /// Part of the current line already forwarded (a prompt without newline).
    emitted_partial: Option<String>,
    /// Recently forwarded lines and when they were last seen (redraw suppression).
    recent: VecDeque<(String, Instant)>,
    last_blank: bool,
    masks: Vec<String>,
    sent: usize,
    cap: usize,
    truncated: bool,
    partial_seen: (String, Instant),
}

/// A line seen again within this window is a redraw and is dropped.
const REDRAW_WINDOW: Duration = Duration::from_secs(5);
const RECENT_MAX: usize = 64;
/// Minimum length of an input line that is masked when the CLI echoes it.
const MASK_MIN: usize = 6;
/// Minimum length of a `#`/whitespace separated segment of an input line.
const SEGMENT_MIN: usize = 8;
/// Shortest prefix of a pending mask that holds a partial line back.
const HOLD_MIN: usize = 3;
pub const MASK: &str = "••••••";

impl Forwarder {
    pub fn new(cap: usize) -> Self {
        Forwarder {
            term: Term::new(),
            out: String::new(),
            emitted_partial: None,
            recent: VecDeque::new(),
            last_blank: false,
            masks: Vec::new(),
            sent: 0,
            cap,
            truncated: false,
            partial_seen: (String::new(), Instant::now()),
        }
    }

    /// Hide echoes of a line typed by the user (e.g. a pasted code): the whole
    /// line and each `#`- or whitespace-separated segment of 8+ characters
    /// (Claude's `code#state` paste), wherever they appear in later output.
    pub fn add_mask(&mut self, line: &str) {
        let l = line.trim();
        let mut add = |m: &str| {
            if !self.masks.iter().any(|x| x == m) {
                self.masks.push(m.to_string());
            }
        };
        if l.chars().count() >= MASK_MIN {
            add(l);
        }
        for seg in l.split(|c: char| c == '#' || c.is_whitespace()) {
            if seg.chars().count() >= SEGMENT_MIN {
                add(seg);
            }
        }
        // Longest first, so a whole line is replaced before its segments.
        self.masks.sort_by_key(|m| std::cmp::Reverse(m.len()));
    }

    /// True if `part` ends with a proper prefix (HOLD_MIN+ chars) of a mask: an
    /// echo of typed input may still be arriving.
    fn echo_in_progress(&self, part: &str) -> bool {
        self.masks.iter().any(|m| {
            m.char_indices().skip(HOLD_MIN).any(|(i, _)| part.ends_with(&m[..i]))
        })
    }

    fn clean(&self, s: &str) -> String {
        let mut s = s.to_string();
        for m in &self.masks {
            if s.contains(m.as_str()) {
                s = s.replace(m.as_str(), MASK);
            }
        }
        redact(&s)
    }

    fn push(&mut self, s: &str) {
        if self.truncated {
            return;
        }
        if self.sent + s.len() > self.cap {
            self.truncated = true;
            self.out.push_str("\n[output truncated]\n");
            return;
        }
        self.sent += s.len();
        self.out.push_str(s);
    }

    fn seen_recently(&mut self, key: &str, now: Instant) -> bool {
        self.recent.retain(|(_, t)| now.duration_since(*t) < REDRAW_WINDOW);
        if let Some(e) = self.recent.iter_mut().find(|(k, _)| k == key) {
            e.1 = now;
            return true;
        }
        if self.recent.len() >= RECENT_MAX {
            self.recent.pop_front();
        }
        self.recent.push_back((key.to_string(), now));
        false
    }

    fn emit_line(&mut self, raw: &str, now: Instant) {
        let line = self.clean(raw);
        if let Some(p) = self.emitted_partial.take() {
            if let Some(rest) = line.strip_prefix(p.as_str()) {
                let rest = rest.to_string();
                self.push(&rest);
                self.push("\n");
                let key = dedupe_key(&line);
                self.seen_recently(&key, now);
                self.last_blank = line.trim().is_empty();
                return;
            }
            self.push("\n");
        }
        if line.trim().is_empty() {
            if !self.last_blank {
                self.last_blank = true;
                self.push("\n");
            }
            return;
        }
        let key = dedupe_key(&line);
        if !key.is_empty() && self.seen_recently(&key, now) {
            return;
        }
        self.last_blank = false;
        self.push(&line);
        self.push("\n");
    }

    pub fn feed(&mut self, bytes: &[u8], now: Instant) {
        for l in self.term.feed(bytes) {
            self.emit_line(&l, now);
        }
        if self.term.partial() != self.partial_seen.0 {
            self.partial_seen = (self.term.partial().to_string(), now);
        }
    }

    /// Text to forward now, if any. A line without newline (a prompt) is
    /// forwarded once it has stayed unchanged for `stable`.
    pub fn take(&mut self, now: Instant, stable: Duration) -> Option<String> {
        let part = self.term.partial().to_string();
        if !part.trim().is_empty() && now.duration_since(self.partial_seen.1) >= stable && !self.echo_in_progress(&part) {
            self.emit_partial(&part);
        }
        (!self.out.is_empty()).then(|| std::mem::take(&mut self.out))
    }

    fn emit_partial(&mut self, raw: &str) {
        let part = self.clean(raw);
        match self.emitted_partial.take() {
            Some(p) if p == part => {
                self.emitted_partial = Some(p);
                return;
            }
            Some(p) => match part.strip_prefix(p.as_str()) {
                Some(rest) => {
                    let rest = rest.to_string();
                    self.push(&rest);
                }
                None => {
                    self.push("\n");
                    self.push(&part);
                }
            },
            None => self.push(&part),
        }
        self.last_blank = false;
        self.emitted_partial = Some(part);
    }

    /// End of output: forward whatever is left.
    pub fn finish(&mut self, now: Instant) -> Option<String> {
        let part = self.term.take_partial();
        if !part.trim().is_empty() {
            self.emit_line(&part, now);
        } else if self.emitted_partial.take().is_some() {
            self.push("\n");
        }
        (!self.out.is_empty()).then(|| std::mem::take(&mut self.out))
    }

    pub fn truncated(&self) -> bool {
        self.truncated
    }
}

/// Split a command line on whitespace into argv (no shell, no quoting).
pub fn split_cmd(s: &str) -> Result<Vec<String>, String> {
    let v: Vec<String> = s.split_whitespace().map(str::to_string).collect();
    if v.is_empty() {
        Err("empty command".into())
    } else {
        Ok(v)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn strip(b: &[u8]) -> (Vec<String>, String) {
        let mut t = Term::new();
        let l = t.feed(b);
        (l, t.partial().to_string())
    }

    #[test]
    fn strips_csi_osc_and_single_escapes() {
        let (l, p) = strip(b"\x1b[1;32mGreen\x1b[0m text\x1b[2K\x1b[1A\n\x1b]0;title\x07after\x1b]8;;https://x\x1b\\link\x1b]8;;\x1b\\\n\x1b(Bok\x1b7\x1b8!\n");
        assert_eq!(l, vec!["Green text", "afterlink", "ok!"]);
        assert_eq!(p, "");
    }

    #[test]
    fn escape_split_across_reads_and_utf8_split() {
        let mut t = Term::new();
        assert!(t.feed(b"abc\x1b[3").is_empty());
        let mut lines = t.feed(b"8;5;12mdef \xea\xb8");
        lines.extend(t.feed(b"\x80\r\n"));
        assert_eq!(lines, vec!["abcdef 글"]);
    }

    #[test]
    fn cursor_forward_becomes_spaces() {
        let (l, _) = strip(b"a\x1b[3Cb\n");
        assert_eq!(l, vec!["a   b"]);
    }

    #[test]
    fn cr_handling() {
        // CRLF is a newline; lone CR restarts the line (spinner redraw).
        let (l, p) = strip(b"one\r\ntwo\r\n|\r/\r-\rWaiting...");
        assert_eq!(l, vec!["one", "two"]);
        assert_eq!(p, "Waiting...");
        // CR at a read boundary followed by LF is still CRLF.
        let mut t = Term::new();
        assert!(t.feed(b"line\r").is_empty());
        assert_eq!(t.feed(b"\nnext"), vec!["line"]);
        assert_eq!(t.partial(), "next");
        // Backspace removes a character.
        let (l, _) = strip(b"abx\x08c\n");
        assert_eq!(l, vec!["abc"]);
    }

    #[test]
    fn spinner_redraws_do_not_flood() {
        let mut f = Forwarder::new(1 << 20);
        let t0 = Instant::now();
        for i in 0..200 {
            let frame = ['⠋', '⠙', '⠹', '⠸'][i % 4];
            f.feed(format!("\r{frame} Waiting for login").as_bytes(), t0 + Duration::from_millis(i as u64 * 10));
            // Redrawn full frames (cursor-up + repaint) are suppressed too.
            f.feed(format!("\x1b[1A\x1b[2K\rBrowser didn't open? Use the url below\n{frame} status\n").as_bytes(), t0);
        }
        let out = f.take(t0 + Duration::from_millis(2000), Duration::from_secs(1)).unwrap();
        assert_eq!(out.matches("Browser didn't open").count(), 1, "{out}");
        assert!(out.len() < 200, "{out}");
    }

    #[test]
    fn stable_prompt_is_forwarded_then_completed() {
        let mut f = Forwarder::new(1 << 20);
        let t0 = Instant::now();
        f.feed(b"Visit https://example.com/a\nPaste code here if prompted > ", t0);
        let a = f.take(t0, Duration::from_millis(500)).unwrap();
        assert_eq!(a, "Visit https://example.com/a\n");
        let b = f.take(t0 + Duration::from_millis(600), Duration::from_millis(500)).unwrap();
        assert_eq!(b, "Paste code here if prompted > ");
        assert!(f.take(t0 + Duration::from_millis(1200), Duration::from_millis(500)).is_none(), "not repeated");
        // Echo of the typed code is masked; the line completes in place.
        f.add_mask("secret-code-123");
        f.feed(b"secret-code-123\r\nLogin successful\r\n", t0 + Duration::from_millis(1300));
        let c = f.take(t0 + Duration::from_millis(1400), Duration::from_millis(500)).unwrap();
        assert_eq!(c, format!("{MASK}\nLogin successful\n"));
    }

    #[test]
    fn segments_of_the_input_are_masked_anywhere() {
        let mut f = Forwarder::new(1 << 20);
        let t0 = Instant::now();
        f.add_mask("AbCdEfGh1234567890#StAtE-xyz-9876543210");
        f.add_mask("short one"); // no 8+ segment, whole line 9 chars
        f.feed(b"code part AbCdEfGh1234567890 and state StAtE-xyz-9876543210 seen\n", t0);
        f.feed(b"whole AbCdEfGh1234567890#StAtE-xyz-9876543210 end\n", t0);
        f.feed(b"echo: short one!\n", t0);
        let out = f.take(t0, Duration::from_secs(1)).unwrap();
        assert!(!out.contains("AbCdEfGh") && !out.contains("StAtE"), "{out}");
        assert_eq!(out.matches(MASK).count(), 4, "{out}");
        assert!(out.contains(&format!("echo: {MASK}!")), "{out}");
        // Short segments are left alone.
        let mut g = Forwarder::new(1 << 20);
        g.add_mask("abcdefg#hijklmn");
        g.feed(b"abcdefg#hijklmn\n", t0);
        assert_eq!(g.take(t0, Duration::from_secs(1)).unwrap(), format!("{MASK}\n"), "whole line (15 chars) masked only as a whole");
    }

    #[test]
    fn partial_echo_is_held_back() {
        let mut f = Forwarder::new(1 << 20);
        let t0 = Instant::now();
        let stable = Duration::from_millis(500);
        f.add_mask("AbCdEfGh1234567890#StAtE-xyz");
        // The echo arrives slowly: the prompt plus the first characters.
        f.feed(b"Paste code here > AbCdEfGh12", t0);
        assert!(f.take(t0 + Duration::from_secs(5), stable).is_none(), "prefix of the typed line is held");
        f.feed(b"34567890#StAtE", t0 + Duration::from_secs(5));
        assert!(f.take(t0 + Duration::from_secs(10), stable).is_none(), "still in progress");
        f.feed(b"-xyz\r\nLogin successful\r\n", t0 + Duration::from_secs(10));
        let out = f.take(t0 + Duration::from_secs(11), stable).unwrap();
        assert!(!out.contains("AbCdEf") && !out.contains("StAtE"), "{out}");
        assert!(out.contains("Login successful"), "{out}");
        // A stable prompt that is not a prefix of the input is still forwarded.
        let mut g = Forwarder::new(1 << 20);
        g.add_mask("AbCdEfGh1234567890");
        g.feed(b"Paste code here > ", t0);
        assert_eq!(g.take(t0 + Duration::from_secs(1), stable).unwrap(), "Paste code here > ");
    }

    #[test]
    fn output_cap() {
        let mut f = Forwarder::new(100);
        let t0 = Instant::now();
        for i in 0..50 {
            f.feed(format!("line number {i}\n").as_bytes(), t0);
        }
        let out = f.take(t0, Duration::from_secs(1)).unwrap();
        assert!(f.truncated());
        assert!(out.ends_with("[output truncated]\n"));
        assert!(out.len() < 130);
    }

    #[test]
    fn argv_split() {
        assert_eq!(split_cmd("claude auth login").unwrap(), vec!["claude", "auth", "login"]);
        assert_eq!(split_cmd("  codex   login\t--device-auth ").unwrap(), vec!["codex", "login", "--device-auth"]);
        assert_eq!(split_cmd("/x/fake;rm -rf").unwrap(), vec!["/x/fake;rm", "-rf"], "no shell semantics");
        assert!(split_cmd("   ").is_err());
    }
}
