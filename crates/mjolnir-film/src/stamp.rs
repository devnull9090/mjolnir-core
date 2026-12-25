//! What a film does not record: the match's game type and host settings, and
//! the runtime pack it was played with. A film runs its inputs again, so it
//! only matches under the same rules.
//!
//! The stamp sits beside the film as `<film>.match.json`. A copy that leaves
//! the machine or is unpacked carries it as one line after the film's end
//! marker, where the game does not read, so it needs nothing from the Hub.
//! MJOLNIRLevelLoader reads both forms (Scripts/match_stamp.lua).
use serde::{Deserialize, Serialize};
use std::{
    fs::File,
    io::{Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
};

/// The longest stamp, as JSON. Longer is not one of ours.
pub const MAX_STAMP_BYTES: usize = 2048;
const MARK: &str = "\n#MJOLNIR-MATCH ";
const RUNTIME: &str = "mjolnir-ce-runtime";

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct Stamp {
    pub v: u32,
    pub map: String,
    pub game_type: String,
    /// The host's settings line, `key=value;key=value`.
    pub settings: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub runtime: Option<String>,
}

fn word(s: &str, max: usize) -> bool {
    (1..=max).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

fn version(s: &str) -> bool {
    (1..=32).contains(&s.len())
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b".-+".contains(&b))
}

impl Stamp {
    /// A stamp may come from another player's film. Only take what the loader
    /// itself would write.
    fn valid(&self) -> bool {
        self.v == 1
            && word(&self.map, 32)
            && word(&self.game_type, 64)
            && self
                .settings
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"_.=;-".contains(&b))
            && self.runtime.as_deref().is_none_or(version)
            // Whatever is saved can be read back.
            && serde_json::to_string(self).is_ok_and(|json| json.len() <= MAX_STAMP_BYTES)
    }

    /// From the loader's `MAP<TAB>game type<TAB>settings` line.
    pub fn from_line(line: &str, runtime: Option<String>) -> Option<Self> {
        let mut parts = line.trim_end_matches(['\r', '\n']).split('\t');
        let stamp = Stamp {
            v: 1,
            map: parts.next()?.into(),
            game_type: parts.next()?.into(),
            settings: parts.next()?.into(),
            runtime,
        };
        (parts.next().is_none() && stamp.valid()).then_some(stamp)
    }

    fn parse(text: &str) -> Option<Self> {
        if text.len() > MAX_STAMP_BYTES {
            return None;
        }
        serde_json::from_str::<Stamp>(text)
            .ok()
            .filter(Stamp::valid)
    }

    /// Write the stamp beside its film, never over one already there.
    pub fn save(&self, film: &Path) -> std::io::Result<()> {
        let json = serde_json::to_string(self)?;
        let path = sidecar(film);
        let mut file = File::options().write(true).create_new(true).open(&path)?;
        file.write_all(json.as_bytes()).inspect_err(|_| {
            // Half a stamp would stop the next try.
            let _ = std::fs::remove_file(&path);
        })
    }
}

pub fn sidecar(film: &Path) -> PathBuf {
    let mut name = film.as_os_str().to_owned();
    name.push(".match.json");
    name.into()
}

/// A film's stamp: the file beside it, else the line after its end marker.
pub fn load(film: &Path) -> Option<Stamp> {
    let mut text = String::new();
    if let Ok(file) = File::open(sidecar(film)) {
        file.take(MAX_STAMP_BYTES as u64 + 1)
            .read_to_string(&mut text)
            .ok()?;
        return Stamp::parse(&text);
    }
    let mut file = File::open(film).ok()?;
    let len = file.metadata().ok()?.len();
    let tail = len.min((MAX_STAMP_BYTES + MARK.len() + 1) as u64);
    file.seek(SeekFrom::Start(len - tail)).ok()?;
    let mut bytes = Vec::new();
    file.take(tail).read_to_end(&mut bytes).ok()?;
    let at = bytes
        .windows(MARK.len())
        .rposition(|w| w == MARK.as_bytes())?;
    Stamp::parse(
        std::str::from_utf8(&bytes[at + MARK.len()..])
            .ok()?
            .trim_end(),
    )
}

/// The bytes to add to a raw copy of `film`. Empty without a stamp beside it:
/// a film that already ends in one keeps it when its bytes are copied.
pub fn trailer(film: &Path) -> Vec<u8> {
    if !sidecar(film).is_file() {
        return Vec::new();
    }
    load(film)
        .and_then(|s| serde_json::to_string(&s).ok())
        .map(|json| format!("{MARK}{json}\n").into_bytes())
        .unwrap_or_default()
}

/// The CE runtime pack the launcher has installed, from its own state file.
pub fn installed_runtime() -> Option<String> {
    #[derive(Deserialize)]
    struct State {
        installed: Vec<Installed>,
    }
    #[derive(Deserialize)]
    struct Installed {
        slug: String,
        version: String,
    }
    let path = Path::new(&std::env::var_os("APPDATA")?)
        .join("com.devnull9090.mjolnir-launcher")
        .join("hub_state.json");
    let state: State = serde_json::from_slice(&std::fs::read(path).ok()?).ok()?;
    state
        .installed
        .into_iter()
        .find(|m| m.slug == RUNTIME)
        .map(|m| m.version)
        .filter(|v| version(v))
}

#[cfg(test)]
mod tests {
    use super::*;

    const LINE: &str = "BGL\tteam_slayer\tscore.slayer=25;trait.primary_weapon=11\n";

    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("mjolnir-stamp-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn stamp_follows_a_film_into_its_shared_copy() {
        let dir = folder("copy");
        let (film, copy) = (dir.join("a.filmhce"), dir.join("copy.film"));
        std::fs::write(&film, b"film").unwrap();
        assert!(trailer(&film).is_empty());
        let stamp = Stamp::from_line(LINE, Some("1.36.1".into())).unwrap();
        stamp.save(&film).unwrap();
        assert!(stamp.save(&film).is_err(), "an existing stamp is kept");
        assert_eq!(load(&film), Some(stamp.clone()));

        let mut shared = b"_blf film bytes".to_vec();
        shared.extend(trailer(&film));
        std::fs::write(&copy, &shared).unwrap();
        assert_eq!(load(&copy), Some(stamp));
        assert!(trailer(&copy).is_empty(), "never stamped twice");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn only_the_loaders_own_values_are_taken() {
        for line in [
            "",
            "BGL\tslayer",
            "BGL\t\t",
            "BGL\t../slayer\t",
            "BGL\tslayer\ta=1\textra",
            "BGL\tslayer\ta=\"1\"",
        ] {
            assert_eq!(Stamp::from_line(line, None), None, "{line:?}");
        }
        assert!(Stamp::from_line("BGL\tslayer\t", None).is_some());
        assert!(Stamp::from_line(LINE, Some("1.0 beta".into())).is_none());
        assert!(Stamp::from_line(&format!("BGL\tslayer\t{}", "a".repeat(3000)), None).is_none());
        // The limit is on the whole JSON, as it is for every reader.
        assert!(Stamp::from_line(&format!("BGL\tslayer\t{}", "a".repeat(2040)), None).is_none());
        let long = Stamp::from_line(&format!("BGL\tslayer\t{}", "a".repeat(1900)), None).unwrap();
        assert_eq!(
            Stamp::parse(&serde_json::to_string(&long).unwrap()),
            Some(long)
        );
        for json in [
            "{}",
            r#"{"v":2,"map":"BGL","game_type":"slayer","settings":""}"#,
            r#"{"v":1,"map":"BGL","game_type":"a\\b","settings":""}"#,
        ] {
            assert_eq!(Stamp::parse(json), None, "{json}");
        }
    }

    #[test]
    fn a_film_without_a_stamp_has_none() {
        let dir = folder("none");
        let film = dir.join("old.film");
        std::fs::write(&film, b"_blf").unwrap();
        assert_eq!(load(&film), None);
        assert_eq!(load(&dir.join("missing.film")), None);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
