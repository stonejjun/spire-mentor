//! The Silent on v0.115.0 through the live advisor's brain: one run's
//! requests as the mod sends them, answered by the policy alone.
//!
//! `tests/fixtures/silent_v0115_requests.jsonl` (`examples/fidelity.rs
//! --character silent --fight board --dump`, seed LS00101): Neow, the map,
//! a fight's first board and the one its Survivor is played from, Survivor's
//! discard, the card reward, a campfire, its upgrade screen, a shop, and a
//! chest added by hand. From the map on the run holds Neow's Sacrifice,
//! which has no combat side and once cost the brain every fight of the run.
//!
//! The model is not in the repository: `STS2_SILENT_MODEL` names the `.onnx`
//! for the test that reads it, and the routing test stands a tiny graph of
//! the same inputs in for it.

#[path = "support/signature_onnx.rs"]
mod signature_onnx;

use std::path::{Path, PathBuf};

use serde_json::{json, Value};
use sts2_advisor::display_names::Names;
use sts2_advisor::instinct_advisor::{Context, ExternalBrain};
use sts2_alphadefect::backend::AlphaDefect;
use sts2_alphadefect::model::Model;

const REQUESTS: &str = include_str!("fixtures/silent_v0115_requests.jsonl");

fn requests() -> Vec<Value> {
    REQUESTS
        .lines()
        .map(|l| serde_json::from_str(l).expect("a request"))
        .collect()
}

/// The brain's answer to each request in order, with its surface.
fn answers(brain: &AlphaDefect) -> Vec<(String, Value, Value)> {
    let names = Names::default();
    requests()
        .into_iter()
        .map(|state| {
            let advice_for = state["advice_for"]
                .as_str()
                .expect("advice_for")
                .to_string();
            assert!(brain.plays(&state), "{advice_for}");
            let ctx = Context {
                names: &names,
                cfg: None,
                mirror: None,
                session: None,
                sims: None,
            };
            let advice = brain
                .advise(&state, &advice_for, ctx, &mut Vec::new())
                .unwrap_or_else(|e| panic!("{advice_for}: {e}"));
            if let Some((pick, read)) = brain.last() {
                assert!(
                    read.out.logits.iter().all(|x| x.is_finite()) && read.out.value.is_finite(),
                    "{advice_for}"
                );
                let top = pick.probs.iter().copied().fold(0.0, f64::max);
                assert_eq!(pick.probs[pick.best], top, "{advice_for}: greedy");
            }
            (advice_for, state, advice)
        })
        .collect()
}

/// Nothing but the policy had a part in `advice`.
fn assert_policy_only(surface: &str, advice: &Value) {
    for k in ["rules", "rule", "search"] {
        assert!(advice.get(k).is_none_or(Value::is_null), "{surface}: {k}");
    }
    assert!(advice["best"].is_object(), "{surface}: {advice}");
}

/// Whether the environment leaves the defaults alone.
fn default_switches() -> bool {
    std::env::vars().all(|(k, _)| !k.starts_with("STS2_RULES") && k != "STS2_AD_SEARCH")
}

/// A directory of its own, removed on drop.
struct TempDir(PathBuf);

impl TempDir {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("sts2ad-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("the directory");
        Self(dir)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn a_silent_model_plays_the_silent_alone_by_its_policy() {
    if !default_switches() {
        eprintln!("skipped: the environment turns rules or the search on");
        return;
    }
    let dir = TempDir::new("silent-live");
    let graph = signature_onnx::write(signature_onnx::Graph::DcTc);
    let path = dir.0.join("silent_v1.onnx");
    std::fs::copy(graph.path(), &path).expect("the model");
    let brain = AlphaDefect::new(path);
    assert_eq!(
        brain.capabilities(&mut Vec::new()),
        [json!({"character": "Silent", "game_version": "v0.115.0"})]
    );
    for (character, build, plays) in [
        ("SILENT", "v0.115.0", true),
        ("SILENT", "v0.114.0", false),
        ("FOOL", "v0.115.0", false),
        ("FOOL", "v0.114.0", false),
        ("IRONCLAD", "v0.115.0", false),
    ] {
        let state = json!({"run_state": {"character": character}, "game_version": build});
        assert_eq!(brain.plays(&state), plays, "{character} {build}");
    }
    // A model that asks for the tactical block is fed it: the frame lane,
    // whose frames carry none, stays off.
    let model = brain.model(&mut Vec::new()).expect("the model");
    assert!(model.tactical_calc());
    assert_eq!(brain.frame_lane(), None);
    for (surface, _, advice) in answers(&brain) {
        assert_policy_only(&surface, &advice);
        assert_eq!(advice["model"], "alphadefect-silent-v1", "{surface}");
        let note = advice["note"].as_str().expect("a note");
        assert!(note.starts_with("AlphaDefect v1 (policy only)"), "{note}");
    }
}

#[test]
fn the_silents_model_answers_every_screen() {
    let Some(path) = std::env::var_os("STS2_SILENT_MODEL") else {
        eprintln!("skipped: STS2_SILENT_MODEL is not set");
        return;
    };
    assert!(default_switches(), "unset STS2_RULES* and STS2_AD_SEARCH");
    let path = Path::new(&path);
    let model = Model::load(path).expect("the model loads");
    assert!(model.tactical_calc());
    let version = path
        .file_stem()
        .and_then(|s| s.to_str())
        .and_then(|s| s.strip_prefix("silent_"))
        .expect("silent_<version>.onnx");
    let brain = AlphaDefect::new(path.to_path_buf());
    let mut seen = Vec::new();
    for (surface, state, advice) in answers(&brain) {
        assert_policy_only(&surface, &advice);
        assert_eq!(advice["model"], format!("alphadefect-silent-{version}"));
        let e = &advice["estimate"];
        eprintln!("{surface}: {} | {} | {e}", advice["best"], advice["note"]);
        let num = |k: &str| {
            e[k].as_f64()
                .filter(|x| x.is_finite())
                .unwrap_or_else(|| panic!("{surface}: estimate.{k}: {e}"))
        };
        assert!((0.0..1.0).contains(&num("p_run")) && num("p_run") > 0.0);
        assert!((0.0..=1.0).contains(&num("p_run_hazard")));
        assert!((1.0..=60.0).contains(&num("expected_floor")));
        num("v_pub");
        for k in ["act1_boss", "act2_boss", "act3_boss1", "win"] {
            let p = e["milestones"][k].as_f64().expect("a milestone");
            assert!((0.0..=1.0).contains(&p), "{surface}: {k}");
        }
        assert_eq!(e["milestones"]["win"], e["p_run"]);
        // The fight heads are read in a fight only, but always stated.
        let fight = surface == "combat_action" || state["combat"].is_object();
        for k in ["p_fight", "hp_loss_mean"] {
            assert_eq!(e[k].is_f64(), fight, "{surface}: {k}");
            assert!(e.get(k).is_some(), "{surface}: {k}");
        }
        seen.push(surface);
    }
    seen.sort();
    seen.dedup();
    assert_eq!(
        seen,
        [
            "card_reward",
            "card_select",
            "combat_action",
            "event",
            "map_select",
            "rest_site",
            "shop",
            "treasure"
        ]
    );
}
