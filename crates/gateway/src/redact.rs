//! Safety net: replace anything that looks like a bearer credential before CLI
//! output leaves the gateway. URLs pass through intact (authorize URLs carry
//! long `code_challenge` / `state` values and opaque path/query blobs) except for
//! token-named parameters and `sk-ant-` keys.

pub const REDACTED: &str = "[redacted]";

fn b64u(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'-' || c == b'_'
}

fn run_len(b: &[u8], from: usize) -> usize {
    b[from..].iter().take_while(|c| b64u(**c)).count()
}

/// Redact credentials in one piece of text.
pub fn redact(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = find_url(rest) {
        out.push_str(&redact_plain(&rest[..i]));
        let end = rest[i..].find(|c: char| c.is_whitespace() || "\"'<>`".contains(c)).map_or(rest.len(), |e| i + e);
        out.push_str(&redact_url(&rest[i..end]));
        rest = &rest[end..];
    }
    out.push_str(&redact_plain(rest));
    out
}

fn find_url(s: &str) -> Option<usize> {
    let a = s.find("https://");
    let b = s.find("http://");
    match (a, b) {
        (Some(x), Some(y)) => Some(x.min(y)),
        (x, y) => x.or(y),
    }
}

/// Inside a URL only token-named query/fragment parameters and `sk-ant-` keys
/// are redacted; everything else (opaque blobs, `state`, `code_challenge`) stays.
fn redact_url(u: &str) -> String {
    redact_sk_ant_url(&redact_url_params(u))
}

/// `sk-ant-` + 20 or more base64url characters, not in the middle of a longer
/// base64url run (so an opaque blob that happens to contain it is left alone).
fn redact_sk_ant_url(s: &str) -> String {
    let b = s.as_bytes();
    let mut ranges = Vec::new();
    let mut from = 0;
    while let Some(off) = s[from..].find("sk-ant-") {
        let i = from + off;
        let n = run_len(b, i + 7);
        if n >= 20 && (i == 0 || !b64u(b[i - 1])) {
            ranges.push((i, i + 7 + n));
            from = i + 7 + n;
        } else {
            from = i + 7;
        }
    }
    replace_ranges(s, &ranges)
}

fn redact_url_params(u: &str) -> String {
    const NAMES: [&str; 3] = ["access_token", "refresh_token", "id_token"];
    let mut out = String::with_capacity(u.len());
    let mut buf = String::new();
    let flush = |buf: &mut String, out: &mut String| {
        match buf.split_once('=') {
            Some((k, v)) if !v.is_empty() && NAMES.contains(&k.to_ascii_lowercase().as_str()) => {
                out.push_str(k);
                out.push('=');
                out.push_str(REDACTED);
            }
            _ => out.push_str(buf),
        }
        buf.clear();
    };
    let mut in_params = false;
    for c in u.chars() {
        if in_params && c != '&' && c != '#' {
            buf.push(c);
            continue;
        }
        if c == '?' || c == '#' || (in_params && c == '&') {
            flush(&mut buf, &mut out);
            out.push(c);
            in_params = true;
            continue;
        }
        out.push(c);
    }
    flush(&mut buf, &mut out);
    out
}

/// Replace byte ranges (sorted, non-overlapping, on ASCII boundaries).
fn replace_ranges(s: &str, ranges: &[(usize, usize)]) -> String {
    if ranges.is_empty() {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len());
    let mut last = 0;
    for &(a, b) in ranges {
        out.push_str(&s[last..a]);
        out.push_str(REDACTED);
        last = b;
    }
    out.push_str(&s[last..]);
    out
}

fn redact_plain(s: &str) -> String {
    let s = redact_sk_ant(s);
    let s = redact_jwt(&s);
    redact_after_keyword(&s)
}

/// `sk-ant-` followed by at least 20 base64url characters.
fn redact_sk_ant(s: &str) -> String {
    let b = s.as_bytes();
    let mut ranges = Vec::new();
    let mut from = 0;
    while let Some(off) = s[from..].find("sk-ant-") {
        let i = from + off;
        let n = run_len(b, i + 7);
        if n >= 20 {
            ranges.push((i, i + 7 + n));
            from = i + 7 + n;
        } else {
            from = i + 7;
        }
    }
    replace_ranges(s, &ranges)
}

/// JWT-like `eyJ...`.`...`.`...` (each part at least 10 characters).
fn redact_jwt(s: &str) -> String {
    let b = s.as_bytes();
    let mut ranges = Vec::new();
    let mut from = 0;
    while let Some(off) = s[from..].find("eyJ") {
        let i = from + off;
        from = i + 3;
        if i > 0 && b64u(b[i - 1]) {
            continue;
        }
        let p1 = run_len(b, i);
        let mut j = i + p1;
        if p1 < 10 || b.get(j) != Some(&b'.') {
            continue;
        }
        let p2 = run_len(b, j + 1);
        j += 1 + p2;
        if p2 < 10 || b.get(j) != Some(&b'.') {
            continue;
        }
        let p3 = run_len(b, j + 1);
        if p3 < 10 {
            continue;
        }
        let end = j + 1 + p3;
        ranges.push((i, end));
        from = end;
    }
    replace_ranges(s, &ranges)
}

/// Keyword-triggered run: base64url plus `.` (opaque tokens, dotted forms).
fn secret_run_len(b: &[u8], from: usize) -> usize {
    b[from..].iter().take_while(|c| b64u(**c) || **c == b'.').count()
}

/// Shortest run redacted after a keyword.
const KEYWORD_MIN: usize = 24;

/// A run of 24+ base64url or `.` characters right after `token` / `refresh` /
/// `bearer` (`refresh_token: ...`, `"access_token":"..."`, `Bearer ...`).
fn redact_after_keyword(s: &str) -> String {
    let lower = s.to_ascii_lowercase();
    let b = s.as_bytes();
    let mut ranges: Vec<(usize, usize)> = Vec::new();
    for kw in ["token", "refresh", "bearer"] {
        let mut from = 0;
        while let Some(off) = lower[from..].find(kw) {
            let i = from + off;
            from = i + kw.len();
            let mut j = i + kw.len();
            // rest of the word (`_token`, `s`, ...)
            let mut k = 0;
            while j < b.len() && k < 20 && (b[j].is_ascii_alphabetic() || b[j] == b'_') {
                j += 1;
                k += 1;
            }
            let sep_start = j;
            while j < b.len() && j - sep_start < 8 && matches!(b[j], b' ' | b'\t' | b'"' | b'\'' | b':' | b'=') {
                j += 1;
            }
            if j == sep_start {
                continue;
            }
            let mut n = secret_run_len(b, j);
            // A sentence-ending dot is not part of the value.
            while n > 0 && b[j + n - 1] == b'.' {
                n -= 1;
            }
            if n >= KEYWORD_MIN {
                ranges.push((j, j + n));
            }
        }
    }
    ranges.sort_unstable();
    ranges.dedup_by(|b, a| b.0 < a.1);
    replace_ranges(s, &ranges)
}

#[cfg(test)]
mod tests {
    use super::*;

    const AUTH_URL: &str = "https://example.com/oauth/authorize?code=true&client_id=abc&response_type=code&redirect_uri=https%3A%2F%2Fexample.com%2Fcallback&scope=user%3Aprofile&code_challenge=Zx9yXq2Lm0Pp3Rr4Ss5Tt6Uu7Vv8Ww9Xx0Yy1Zz2Aa3B&code_challenge_method=S256&state=Qw1Er2Ty3Ui4Op5As6Df7Gh8Jk9Lz0Xc1Vb2Nm3Qw4E";

    #[test]
    fn authorize_url_is_untouched() {
        let line = format!("Browser didn't open? Use the url below to sign in: {AUTH_URL}");
        assert_eq!(redact(&line), line);
        assert_eq!(redact(AUTH_URL), AUTH_URL);
    }

    #[test]
    fn token_params_in_urls_are_redacted() {
        let u = "https://example.com/cb#access_token=abcdefghijklmnop&state=keepme123";
        assert_eq!(redact(u), "https://example.com/cb#access_token=[redacted]&state=keepme123");
        let u = "https://example.com/cb?id_token=x.y.z&refresh_token=r1&code=keep";
        assert_eq!(redact(u), "https://example.com/cb?id_token=[redacted]&refresh_token=[redacted]&code=keep");
    }

    #[test]
    fn bearer_credentials_are_redacted() {
        let key = format!("sk-ant-oat01-{}", "A1b2C3d4E5".repeat(4));
        assert_eq!(redact(&format!("token is {key} ok")), "token is [redacted] ok");
        assert_eq!(redact("sk-ant-short"), "sk-ant-short");

        let jwt = "eyJhbGciOiJSUzI1NiJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.c2lnbmF0dXJlLXNpZ25hdHVyZQ";
        assert_eq!(redact(&format!("id: {jwt}.")), "id: [redacted].");

        let raw = "Zm9vYmFyYmF6cXV4Zm9vYmFyYmF6cXV4Zm9vYmFyYmF6cXV4";
        assert_eq!(redact(&format!("refresh_token: {raw}")), "refresh_token: [redacted]");
        assert_eq!(redact(&format!(r#"{{"access_token":"{raw}"}}"#)), r#"{"access_token":"[redacted]"}"#);
        assert_eq!(redact(&format!("Authorization: Bearer {raw}")), "Authorization: Bearer [redacted]");
        // Short values after the keyword are left alone.
        assert_eq!(redact("token: ABCD-1234"), "token: ABCD-1234");
    }

    #[test]
    fn sk_ant_inside_urls_is_redacted() {
        let key = format!("sk-ant-oat01-{}", "A1b2C3d4E5".repeat(4));
        assert_eq!(
            redact(&format!("https://example.com/cb?key={key}&state=keepme123")),
            "https://example.com/cb?key=[redacted]&state=keepme123"
        );
        assert_eq!(redact(&format!("see https://example.com/{key}/x now")), "see https://example.com/[redacted]/x now");
        assert_eq!(redact(&format!("https://example.com/cb#{key}")), "https://example.com/cb#[redacted]");
        // Too short, or inside a longer opaque run, stays.
        assert_eq!(redact("https://example.com/sk-ant-short"), "https://example.com/sk-ant-short");
        let blob = format!("https://example.com/a?x=Zq{}", "sk-ant-abcdefghijklmnopqrstuvwxyz");
        assert_eq!(redact(&blob), blob);
    }

    #[test]
    fn opaque_authorize_urls_pass_through() {
        let blob = "abcdefghijklmnopqrstuvwxyz0123456789ABCDEFG";
        assert_eq!(blob.len(), 43);
        let line = format!("Visit https://claude.ai/oauth/authorize?{blob}");
        assert_eq!(redact(&line), line);
        let line = format!("https://claude.ai/oauth/authorize/{blob}.{blob}?state={blob}&code_challenge={blob}");
        assert_eq!(redact(&line), line);
        let line = format!("Browser didn't open? Use the url below to sign in (token {blob}): https://auth.openai.com/oauth/authorize?{blob}");
        // the URL part is untouched even next to a keyword
        assert!(redact(&line).ends_with(&format!("https://auth.openai.com/oauth/authorize?{blob}")));
    }

    #[test]
    fn keyword_threshold_is_24_and_allows_dots() {
        let v24 = "Abcdefghij0123456789abcd";
        assert_eq!(v24.len(), 24);
        assert_eq!(redact(&format!("refresh_token: {v24}")), "refresh_token: [redacted]");
        assert_eq!(redact(&format!("refresh_token: {}", &v24[..23])), format!("refresh_token: {}", &v24[..23]));
        let dotted = "abcdefghij.klmnopqrst.uvwxyz0123";
        assert_eq!(redact(&format!("Bearer {dotted}")), "Bearer [redacted]");
        assert_eq!(redact(&format!("access_token={dotted}.")), "access_token=[redacted].", "trailing dot kept");
        assert_eq!(redact("the token expired. Please log in again, then retry the request"), "the token expired. Please log in again, then retry the request");
    }

    #[test]
    fn device_code_and_plain_text_survive() {
        let s = "Open https://example.com/device and enter the code ABCD-12345 (expires in 15 minutes)";
        assert_eq!(redact(s), s);
        assert_eq!(redact("한글 텍스트 token 없음"), "한글 텍스트 token 없음");
    }
}
