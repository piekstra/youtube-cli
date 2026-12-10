//! The repository carries no personal data and no credential; runtime output
//! may carry the channel's names, ids and comments.
//!
//! Walks every tracked file (`git ls-files`) for the shapes such data takes,
//! rather than a list of real values, which would publish what it exists to
//! keep out: email addresses outside the reserved example domains, long
//! digit runs (project numbers, phone numbers), YouTube channel ids and
//! Google tokens that are not invented ones, API keys and client secrets.

use std::process::Command;

fn tracked_files() -> Vec<String> {
    let out = Command::new("git")
        .args(["ls-files"])
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .expect("git ls-files");
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .map(str::to_string)
        .collect()
}

/// Email domains reserved for documentation (RFC 2606), and GitHub's
/// no-reply addresses.
fn is_dummy_domain(domain: &str) -> bool {
    let domain = domain.trim_start_matches('.');
    ["example.com", "example.org", "example.net"]
        .iter()
        .any(|d| domain == *d || domain.ends_with(&format!(".{d}")))
        || domain.ends_with(".example")
        || domain.ends_with(".invalid")
        || domain.ends_with("users.noreply.github.com")
}

/// A digit run is a dummy when it is one digit repeated, zeros then digits
/// counting up from 1 (`000000000001`), or the counting run `1234567890`'s
/// prefix.
fn is_dummy_number(n: &str) -> bool {
    let first = n.as_bytes()[0];
    let trimmed = n.trim_start_matches('0');
    n.bytes().all(|b| b == first)
        || (trimmed.len() <= 3 && n.len() > trimmed.len())
        || "12345678901234567890".starts_with(n)
}

fn digit_runs(s: &str, min: usize) -> Vec<&str> {
    s.split(|c: char| !c.is_ascii_digit())
        .filter(|r| r.len() >= min)
        .collect()
}

/// The line with hex digests (32+ hex characters with a letter, such as a
/// pinned action commit) blanked, so their digits are not read as numbers.
fn blank_digests(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut run = String::new();
    let flush = |run: &mut String, out: &mut String| {
        if run.len() >= 32 && run.bytes().any(|b| b.is_ascii_alphabetic()) {
            out.extend(std::iter::repeat_n(' ', run.len()));
        } else {
            out.push_str(run);
        }
        run.clear();
    };
    for c in line.chars() {
        if c.is_ascii_hexdigit() {
            run.push(c);
        } else {
            flush(&mut run, &mut out);
            out.push(c);
        }
    }
    flush(&mut run, &mut out);
    out
}

fn words(line: &str) -> impl Iterator<Item = &str> {
    line.split(|c: char| !(c.is_ascii_alphanumeric() || "_-./".contains(c)))
        .filter(|w| !w.is_empty())
}

fn scan_line(line: &str) -> Vec<String> {
    let mut findings = Vec::new();
    for n in digit_runs(&blank_digests(line), 7) {
        if !is_dummy_number(n) {
            findings.push(format!("number {n}"));
        }
    }
    for w in words(line) {
        // A channel id (UC…) or its uploads playlist (UU…): 24 characters.
        if w.len() == 24
            && (w.starts_with("UC") || w.starts_with("UU"))
            && !w.to_ascii_lowercase().contains("test")
            && !w.contains("xxxx")
        {
            findings.push(format!("channel id {w}"));
        }
        if let Some(rest) = w.strip_prefix(concat!("ya", "29.")) {
            if !rest.starts_with("test") && rest.len() >= 20 {
                findings.push("a Google access token".into());
            }
        }
        if let Some(rest) = w.strip_prefix(concat!("1/", "/0")) {
            if rest.len() >= 20 {
                findings.push("a Google refresh token".into());
            }
        }
    }
    for word in line.split(|c: char| c.is_whitespace() || "\"'<>(),;`[]{}=".contains(c)) {
        if let Some((local, domain)) = word.split_once('@') {
            let domain =
                domain.trim_end_matches(|c: char| !(c.is_ascii_alphanumeric() || c == '-'));
            let looks_like_address = !local.is_empty()
                && domain.contains('.')
                && !domain.contains('@')
                && local
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || "._+-".contains(c));
            if looks_like_address && !is_dummy_domain(domain) {
                findings.push(format!("email {word}"));
            }
        }
    }
    let secret_prefix = concat!("GOC", "SPX-");
    if line.contains(secret_prefix) {
        findings.push("a client secret's prefix".into());
    }
    let key_prefix = concat!("AI", "za");
    if let Some(i) = line.find(key_prefix) {
        let rest = &line[i + 4..];
        if rest
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || "_-".contains(*c))
            .count()
            >= 30
        {
            findings.push("a Google API key".into());
        }
    }
    findings
}

#[test]
fn scanner_catches_the_shapes() {
    let email = format!("{}@{}", "someone", "gmail.com");
    assert!(!scan_line(&email).is_empty());
    assert!(scan_line("owner@example.com").is_empty());
    assert!(scan_line(&format!("projectNumber {}{}", "9046", "11111111")).len() == 1);
    assert!(scan_line("projectNumber 000000000001").is_empty());
    let key = format!("{}{}", concat!("AI", "za"), "B".repeat(35));
    assert!(!scan_line(&key).is_empty());
    let secret = format!("{}{}", concat!("GOC", "SPX-"), "x".repeat(28));
    assert!(!scan_line(&secret).is_empty());
    assert!(
        scan_line("uses: actions/checkout@3d3c42e5aac5ba805825da76410c181273ba90b1 # v7.0.1")
            .is_empty()
    );
    let channel = format!("{}{}", "UC", "aBcDeFgHiJkLmNoPqRsTuV");
    assert!(!scan_line(&channel).is_empty());
    assert!(scan_line("UCtestchannel00000000001").is_empty());
    let token = format!("{}{}", concat!("ya", "29."), "a0B1c2D3e4F5g6H7i8J9k0L1");
    assert!(!scan_line(&token).is_empty());
    assert!(scan_line("ya29.test-access-token").is_empty());
}

#[test]
fn tracked_files_hold_no_personal_data() {
    let mut problems = Vec::new();
    for path in tracked_files() {
        if path == "LICENSE" || path == "Cargo.lock" {
            continue;
        }
        let full = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(&path);
        let Ok(text) = std::fs::read_to_string(&full) else {
            continue;
        };
        for (i, line) in text.lines().enumerate() {
            for f in scan_line(line) {
                problems.push(format!("{path}:{}: {f}", i + 1));
            }
        }
    }
    assert!(
        problems.is_empty(),
        "personal data shapes in tracked files:\n{}",
        problems.join("\n")
    );
}
