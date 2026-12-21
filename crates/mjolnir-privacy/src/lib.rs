//! Privacy checks shared by the desktop packers. The Hub checks independently.
//! Diagnostics intentionally contain a category only. Even a filename can be private.
use regex::bytes::{Regex, RegexBuilder};
use std::{borrow::Cow, collections::BTreeMap, sync::LazyLock};

const RULES: &str = include_str!("../../../hub/src/lib/asset-privacy-rules.json");

fn pattern(source: &str) -> Regex {
    RegexBuilder::new(source)
        .unicode(false)
        .case_insensitive(true)
        .build()
        .expect("valid privacy rule")
}

static CHECKS: LazyLock<Vec<(&'static str, Regex)>> = LazyLock::new(|| {
    let rules: BTreeMap<&str, String> = serde_json::from_str(RULES).expect("privacy rules");
    let order = [
        "profile",
        "path",
        "editor",
        "account",
        "email",
        "binaryEmail",
        "metadata",
    ];
    assert_eq!(order.len(), rules.len());
    order
        .into_iter()
        .map(|name| (name, pattern(&rules[name])))
        .collect()
});

static WIDE: LazyLock<Regex> = LazyLock::new(|| pattern(r"(?:[\x20-\x7e]\x00){4,}[\x20-\x7e]?"));
static ESCAPE: LazyLock<Regex> = LazyLock::new(|| pattern(r"\\u00[0-9a-f]{2}|%[0-9a-f]{2}|\\/"));
static LOCAL: LazyLock<Vec<Regex>> = LazyLock::new(|| {
    let mut terms = Vec::new();
    for var in ["USERNAME", "USER", "COMPUTERNAME", "HOSTNAME"] {
        if let Ok(value) = std::env::var(var) {
            // Common words are also account names. Require a complete binary
            // string for automatic local terms. Paths are checked separately.
            if value.len() >= 3 {
                terms.push(pattern(&format!(
                    r"(?:^|\x00){}(?:\x00|$)",
                    regex::escape(&value)
                )));
            }
        }
    }
    if let Ok(list) = std::env::var("MJOLNIR_PRIVATE_TERMS") {
        for term in list.split('|').map(str::trim).filter(|s| !s.is_empty()) {
            terms.push(pattern(&regex::escape(term)));
        }
    }
    terms
});

fn check(bytes: &[u8], media: bool) -> Option<&'static str> {
    for (key, rule) in CHECKS.iter() {
        if matches!(*key, "metadata" | "binaryEmail") && !media || *key == "email" && media {
            continue;
        }
        if rule.is_match(bytes) {
            return Some(if *key == "binaryEmail" { "email" } else { key });
        }
    }
    LOCAL
        .iter()
        .any(|rule| rule.is_match(bytes))
        .then_some("local identifier")
}

fn narrow(bytes: &[u8], media: bool) -> Option<&'static str> {
    if let Some(issue) = check(bytes, media) {
        return Some(issue);
    }
    let mut decoded = Cow::Borrowed(bytes);
    for _ in 0..2 {
        let clean = ESCAPE.replace_all(&decoded, |m: &regex::bytes::Captures<'_>| {
            let s = &m[0];
            if s.len() == 2 {
                return [b'/'].to_vec();
            }
            let hex = std::str::from_utf8(&s[s.len() - 2..]).unwrap();
            vec![u8::from_str_radix(hex, 16).unwrap()]
        });
        let Cow::Owned(new) = clean else { break };
        if let Some(issue) = check(&new, media) {
            return Some(issue);
        }
        decoded = Cow::Owned(new);
    }
    None
}

/// Check both byte orders of UTF-16 embedded at arbitrary offsets. Bound
/// temporary decoding memory even when inspecting a large container.
pub fn issue(name: &str, bytes: &[u8]) -> Option<&'static str> {
    if let Some(issue) = narrow(name.as_bytes(), false) {
        return Some(issue);
    }
    let media = matches!(
        name.rsplit('.')
            .next()
            .unwrap_or("")
            .to_ascii_lowercase()
            .as_str(),
        "png"
            | "jpg"
            | "jpeg"
            | "webp"
            | "mp4"
            | "mov"
            | "webm"
            | "wav"
            | "exr"
            | "film"
            | "bnk"
            | "ucas"
            | "uasset"
            | "utoc"
            | "bin"
    );
    const WINDOW: usize = 64 * 1024;
    for start in (0..bytes.len()).step_by(WINDOW) {
        let part = &bytes[start.saturating_sub(2048)..(start + WINDOW).min(bytes.len())];
        if let Some(issue) = narrow(part, media) {
            return Some(issue);
        }
        for m in WIDE.find_iter(part) {
            let plain: Vec<_> = m.as_bytes().iter().step_by(2).copied().collect();
            if let Some(issue) = narrow(&plain, media) {
                return Some(issue);
            }
        }
    }
    None
}

pub fn validate(name: &str, bytes: &[u8]) -> Result<(), String> {
    match issue(name, bytes) {
        Some(kind) => Err(format!(
            "Private metadata ({kind}). Remove local details and rebuild before sharing."
        )),
        None => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_in_unaligned_binary_and_escaped_json() {
        let path = ["D:", "Users", "fixture", "source.wav"].join("\\");
        for le in [true, false] {
            let mut bytes = vec![255; 65527];
            bytes.extend(path.encode_utf16().flat_map(|u| {
                if le {
                    u.to_le_bytes()
                } else {
                    u.to_be_bytes()
                }
            }));
            assert_eq!(issue("c.ucas", &bytes), Some("profile"));
        }
        let encoded = path.replace('\\', r"\u005c");
        assert!(validate("data.json", encoded.as_bytes()).is_err());
        assert!(validate("asset", b"file%3a%2f%2f%2fasset.wav").is_err());
        assert!(validate("a.ucas", b"/Game/_Prototyping/Users/Artist/Asset").is_ok());
    }

    #[test]
    fn generic_errors_cover_names_and_metadata() {
        let stamp = ["Tue_01012030_123000", "x64", "fixture", "workstation"].join("@");
        for (name, data) in [
            ("notes", "fixture@example.org"),
            ("a.jpg", "Exif\0\0fixture"),
            ("c.ucas", "MovieSceneMetaData_Author"),
            ("c.ucas", "username=fixture"),
            ("a.film", stamp.as_str()),
            ("fixture@example.org", "content"),
        ] {
            let error = validate(name, data.as_bytes()).unwrap_err();
            assert!(!error.contains("fixture"));
        }
    }
}
