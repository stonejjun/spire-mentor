//! Which runs a model file plays, and the name it answers under.
//!
//! A model is trained on one character; its file says which:
//! `silent_<version>.onnx` plays the Silent, `fool_<version>.onnx` the Fool.
//! A file named otherwise (`--alphadefect-model PATH` only) plays both.

use std::path::{Path, PathBuf};

use serde_json::{json, Value};
use sts2_advisor::py::{self, get};
use sts2_core::GameVersion;

use crate::backend::{self, Env};

/// Where the models are, relative to the data root.
pub const MODEL_DIR: &str = "data/alphadefect";
/// The Silent's model, relative to the data root, preferred over any other
/// `silent_*.onnx` beside it.
pub const SILENT_MODEL_RELPATH: &str = "data/alphadefect/silent_v2600.onnx";

/// A character the brain plays.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Seat {
    Fool,
    Silent,
}

impl Seat {
    pub const ALL: [Self; 2] = [Self::Fool, Self::Silent];

    /// The seat of `state`'s run; `None` for a character no model plays.
    #[must_use]
    pub fn of(state: &Value) -> Option<Self> {
        let c = get(get(state, "run_state"), "character");
        let name = sts2_advisor::headless::character_display_name(c)
            .map_or_else(|| py::str_of(c), str::to_string);
        Self::ALL
            .into_iter()
            .find(|s| s.name().eq_ignore_ascii_case(name.trim()))
    }

    /// The character, as `capabilities.instinct` names it.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Fool => "Fool",
            Self::Silent => "Silent",
        }
    }

    /// The character in a model's file name and in `advice.model`.
    #[must_use]
    pub fn key(self) -> &'static str {
        match self {
            Self::Fool => "fool",
            Self::Silent => "silent",
        }
    }

    /// The game builds its models play, the one they were trained on first.
    #[must_use]
    pub fn builds(self) -> &'static [GameVersion] {
        match self {
            Self::Fool => &[GameVersion::V0_114_0, GameVersion::V0_115_0],
            Self::Silent => &[GameVersion::V0_115_0],
        }
    }

    /// The build `state` is rebuilt on: the one its game plays, else (a
    /// state that names none of [`Self::builds`]) the model's own.
    #[must_use]
    pub fn build_of(self, state: &Value) -> GameVersion {
        build_named(state)
            .filter(|b| self.builds().contains(b))
            .unwrap_or(self.builds()[0])
    }

    /// Whether the live advisor plays this character by its policy alone
    /// unless the environment asks for more: no combat rule, no search.
    #[must_use]
    pub fn policy_only(self) -> bool {
        self == Self::Silent
    }

    /// The model looked for first, relative to the data root.
    fn relpath(self) -> &'static str {
        match self {
            Self::Fool => backend::MODEL_RELPATH,
            Self::Silent => SILENT_MODEL_RELPATH,
        }
    }
}

/// The build `state`'s game reports (a hotfix as its base build).
fn build_named(state: &Value) -> Option<GameVersion> {
    sts2_advisor::headless::game_version(state)
        .ok()
        .flatten()?
        .parse()
        .ok()
}

/// The build `state`'s run is rebuilt on ([`Seat::build_of`]; the Fool's for
/// a character no model plays).
#[must_use]
pub fn build_of(state: &Value) -> GameVersion {
    Seat::of(state).unwrap_or(Seat::Fool).build_of(state)
}

/// Whether the live advisor answers `seat`'s fights with the model's greedy
/// move alone under `env`: every rule and the AD search off.
#[must_use]
pub fn pure_policy(seat: Seat, env: Env<'_>) -> bool {
    let r35 = crate::rules35::Cfg::live_from(env);
    seat.policy_only()
        && !backend::live_rules_cfg_for(seat, env).any()
        && !(r35.veto || r35.overblock)
        && crate::rule_noop_select::Cfg::live_from(env).is_none()
        && !crate::ad_live::Live::of(seat, env).on
}

/// A model file and the character it names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModelFile {
    pub path: PathBuf,
    /// The character it plays; `None` when its name says none (both).
    pub seat: Option<Seat>,
    /// Its version: the file name without the character and the extension.
    pub version: String,
}

impl ModelFile {
    #[must_use]
    pub fn new(path: PathBuf) -> Self {
        let stem = path
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        let named = Seat::ALL.into_iter().find_map(|s| {
            let (head, rest) = stem.split_at_checked(s.key().len())?;
            let rest = rest.strip_prefix('_')?;
            head.eq_ignore_ascii_case(s.key())
                .then(|| (s, rest.to_string()))
        });
        let (seat, version) = match named {
            Some((s, v)) => (Some(s), v),
            None => (None, stem),
        };
        Self {
            path,
            seat,
            version,
        }
    }

    /// Whether it plays `seat`.
    #[must_use]
    pub fn plays(&self, seat: Seat) -> bool {
        self.seat.is_none_or(|s| s == seat)
    }

    /// Its name on the wire (`advice.model`) when it answers `seat`:
    /// `alphadefect-silent-v2600`.
    #[must_use]
    pub fn wire_name(&self, seat: Seat) -> String {
        format!("alphadefect-{}-{}", seat.key(), self.version)
    }

    /// Its `capabilities.instinct` rows.
    #[must_use]
    pub fn capabilities(&self) -> Vec<Value> {
        Seat::ALL
            .into_iter()
            .filter(|&s| self.plays(s))
            .flat_map(|s| {
                s.builds()
                    .iter()
                    .map(move |b| json!({"character": s.name(), "game_version": b.as_str()}))
            })
            .collect()
    }
}

/// The models a SimAdvisor plays: the command line's alone, else each
/// character's under the data root ([`Seat::relpath`], else the newest
/// `<character>_*.onnx` in [`MODEL_DIR`]). Only files that exist.
#[must_use]
pub fn find(root: &Path, explicit: Option<&Path>) -> Vec<ModelFile> {
    if let Some(p) = explicit {
        return p
            .is_file()
            .then(|| ModelFile::new(p.to_path_buf()))
            .into_iter()
            .collect();
    }
    Seat::ALL
        .into_iter()
        .filter_map(|s| {
            let pinned = root.join(s.relpath());
            if pinned.is_file() {
                return Some(ModelFile::new(pinned));
            }
            newest(&root.join(MODEL_DIR), s)
        })
        .collect()
}

/// The last `<character>_*.onnx` of `dir` by version, its numbers compared
/// as numbers (`v2600` before `v10000`).
fn newest(dir: &Path, seat: Seat) -> Option<ModelFile> {
    std::fs::read_dir(dir)
        .ok()?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| {
            p.is_file()
                && p.extension()
                    .is_some_and(|x| x.eq_ignore_ascii_case("onnx"))
        })
        .map(ModelFile::new)
        .filter(|f| f.seat == Some(seat))
        .max_by_key(|f| version_key(&f.version))
}

/// `version` split into its texts and numbers, then itself (two spellings of
/// one number still have an order).
fn version_key(version: &str) -> (Vec<(String, u64)>, String) {
    let mut parts = Vec::new();
    let mut rest = version;
    while !rest.is_empty() {
        let digits = rest
            .find(|c: char| c.is_ascii_digit())
            .unwrap_or(rest.len());
        let (text, tail) = rest.split_at(digits);
        let end = tail
            .find(|c: char| !c.is_ascii_digit())
            .unwrap_or(tail.len());
        let (number, tail) = tail.split_at(end);
        parts.push((text.to_string(), number.parse().unwrap_or(0)));
        rest = tail;
    }
    (parts, version.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(character: &str, build: &str) -> Value {
        json!({"run_state": {"character": character}, "game_version": build})
    }

    #[test]
    fn a_file_name_says_whom_it_plays() {
        let f = |name: &str| ModelFile::new(PathBuf::from("/models").join(name));
        let silent = f("silent_v2600.onnx");
        assert_eq!(
            (silent.seat, silent.version.as_str()),
            (Some(Seat::Silent), "v2600")
        );
        assert_eq!(silent.wire_name(Seat::Silent), "alphadefect-silent-v2600");
        assert_eq!(
            silent.capabilities(),
            [json!({"character": "Silent", "game_version": "v0.115.0"})]
        );
        let fool = f("fool_v4_v5000.onnx");
        assert_eq!(fool.seat, Some(Seat::Fool));
        assert_eq!(fool.wire_name(Seat::Fool), backend::MODEL_NAME);
        assert_eq!(
            fool.capabilities(),
            [
                json!({"character": "Fool", "game_version": "v0.114.0"}),
                json!({"character": "Fool", "game_version": "v0.115.0"}),
            ]
        );
        // Neither prefix: both characters.
        for name in ["model.onnx", "silent.onnx", "foolish_v1.onnx"] {
            let any = f(name);
            assert_eq!(any.seat, None, "{name}");
            assert!(any.plays(Seat::Fool) && any.plays(Seat::Silent));
            assert_eq!(any.capabilities().len(), 3);
        }
    }

    #[test]
    fn a_run_is_rebuilt_on_its_own_build() {
        use GameVersion as V;
        assert_eq!(build_of(&run("SILENT", "v0.115.0")), V::V0_115_0);
        assert_eq!(build_of(&run("SILENT", "v0.115.3")), V::V0_115_0);
        assert_eq!(build_of(&run("FOOL", "v0.115.0")), V::V0_115_0);
        assert_eq!(build_of(&run("FOOL", "v0.114.0")), V::V0_114_0);
        // Unnamed: the build the model was trained on.
        assert_eq!(
            build_of(&json!({"run_state": {"character": "FOOL"}})),
            V::V0_114_0
        );
        assert_eq!(
            build_of(&json!({"run_state": {"character": "Silent"}})),
            V::V0_115_0
        );
        assert_eq!(Seat::of(&run("IRONCLAD", "v0.115.0")), None);
        assert_eq!(Seat::of(&run(" silent ", "v0.115.0")), Some(Seat::Silent));
    }

    #[test]
    fn the_data_root_gives_each_character_its_model() {
        let root = std::env::temp_dir().join(format!("sts2ad-seat-{}", std::process::id()));
        let dir = root.join(MODEL_DIR);
        std::fs::create_dir_all(&dir).expect("the directory");
        let put = |name: &str| std::fs::write(dir.join(name), b"x").expect("a file");
        let names = |explicit: Option<&Path>| -> Vec<String> {
            find(&root, explicit)
                .iter()
                .map(|f| f.path.file_name().unwrap().to_string_lossy().into_owned())
                .collect()
        };
        assert!(names(None).is_empty());
        put("silent_v900.onnx");
        put("silent_v10000.onnx");
        put("silent_v9999.manifest.json");
        put("other_v1.onnx");
        assert_eq!(names(None), ["silent_v10000.onnx"], "the newest, by number");
        put("silent_v2600.onnx");
        put("fool_v36500.onnx");
        assert_eq!(names(None), ["fool_v36500.onnx", "silent_v2600.onnx"]);
        put("fool_v4_v5000.onnx");
        put("fool_v4_v5200.onnx");
        assert_eq!(names(None), ["fool_v4_v5000.onnx", "silent_v2600.onnx"]);
        // The command line's model alone, if it is there.
        assert_eq!(
            names(Some(&dir.join("silent_v900.onnx"))),
            ["silent_v900.onnx"]
        );
        assert!(names(Some(&dir.join("gone.onnx"))).is_empty());
        std::fs::remove_dir_all(&root).expect("removed");
    }

    /// The Silent is played by the policy alone; any rule or the search is
    /// asked for by name. The Fool's defaults are not a policy's alone.
    #[test]
    fn the_silent_is_policy_only_until_asked() {
        let env = |pairs: &'static [(&str, &str)]| {
            move |k: &str| {
                pairs
                    .iter()
                    .find(|(key, _)| *key == k)
                    .map(|(_, v)| (*v).to_string())
            }
        };
        assert!(pure_policy(Seat::Silent, &env(&[])));
        assert!(!pure_policy(Seat::Fool, &env(&[])));
        for off in [
            &[("STS2_RULES", "off")][..],
            &[("STS2_AD_SEARCH", "off")],
            &[("STS2_AD_SEARCH", "")],
            &[("STS2_RULES_LETHAL", "off")],
        ] {
            assert!(pure_policy(Seat::Silent, &env(off)), "{off:?}");
        }
        for on in [
            &[("STS2_AD_SEARCH", "on")][..],
            &[("STS2_AD_SEARCH", "1")],
            &[("STS2_RULES", "all")],
            &[("STS2_RULES_LETHAL", "on")],
            &[("STS2_RULES_REORDER", "on")],
            &[("STS2_RULES_SWAP", "on")],
            &[("STS2_RULES35", "veto")],
            &[("STS2_NOOP_SELECT", "on")],
        ] {
            assert!(!pure_policy(Seat::Silent, &env(on)), "{on:?}");
        }
    }
}
