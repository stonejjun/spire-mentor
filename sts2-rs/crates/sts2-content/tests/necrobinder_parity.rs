//! Necrobinder fights against C#: what the lockstep runs of the character
//! turned up (Doom, Misery), with the same scenes for another character, whose
//! recorded handling must not move.
//!
//! Source of truth: `cs_v0.114.0` / `cs_v0.115.0` (identical here).

use std::num::NonZeroU32;

use sts2_content::monster_dispatch::MonsterSpawnArgs;
use sts2_content::run_bridge::enter_combat_from_roster;
use sts2_content::run_callbacks::{initialize_run_setup, new_run_manager_for_character};
use sts2_core::card_effects::{apply_power_to_creature, apply_power_to_creature_with_applier};
use sts2_core::cards::CardId;
use sts2_core::potions::CharacterId;
use sts2_core::runstate::RoomType;
use sts2_core::{CombatState, CreatureUid, GameVersion, MonsterKind, PowerKind, RelicKind};

/// A v0.115.0 fight of `who` (50 of 80 HP, no block) against `foe` at `hp` HP, with an empty hand.
fn fight(who: CharacterId, foe: MonsterKind, hp: i32) -> (CombatState, CreatureUid) {
    sts2_core::relic_effects::ensure_installed();
    let mut rm = new_run_manager_for_character(7, who).with_game_version(GameVersion::V0_115_0);
    initialize_run_setup(&mut rm);
    let mut rs = rm.run_state;
    (rs.max_hp, rs.current_hp) = (80, 50);
    let mut state = enter_combat_from_roster(&rs, &[(foe, MonsterSpawnArgs::None, hp)], RoomType::Monster);
    assert_eq!(state.player.character, Some(who));
    state.player.hand.clear();
    state.player.block = 0;
    let uid = state.enemy_uids[0];
    (state, uid)
}

fn add_relic(state: &mut CombatState, kind: RelicKind) {
    state.relics.push(sts2_core::Relic {
        id: NonZeroU32::new(900).expect("nz"),
        kind,
        counter: kind.initial_counter(),
        is_wax: false,
        is_melted: false,
    });
}

fn power(state: &CombatState, of: CreatureUid, kind: PowerKind) -> i32 {
    let c = state.creatures.iter().find(|c| c.id == of.0).expect("present");
    c.powers
        .iter()
        .filter_map(|u| state.powers.get_by_id(u.0))
        .filter(|p| p.kind == kind)
        .map(|p| p.amount)
        .sum()
}

/// `BookRepairKnife.AfterDiedToDoom` counts the doomed enemies
/// `DoomPower.DoomKill` was given, so the Waterfall Giant that stands up again
/// (Steam Eruption) heals too.
#[test]
fn book_repair_knife_counts_a_giant_that_stands_up_again() {
    for (who, healed) in [(CharacterId::Necrobinder, 53), (CharacterId::Fool, 50)] {
        let (mut state, giant) = fight(who, MonsterKind::WaterfallGiant, 20);
        add_relic(&mut state, RelicKind::BookRepairKnife);
        apply_power_to_creature(&mut state, giant, PowerKind::SteamEruption, 15);
        apply_power_to_creature(&mut state, giant, PowerKind::Doom, 30);
        state.doom_kill_doomed_enemies();
        let hp = state.creatures.iter().find(|c| c.id == giant.0).unwrap().current_hp;
        assert!(hp > 250, "{who:?}: the giant is about to blow, hp {hp}");
        assert_eq!(state.player.current_hp, healed, "{who:?}");
    }
}

/// `UndyingSigil.ModifyDamageMultiplicative` asks for a powered attack: the
/// Thorns of a doomed enemy are not halved.
#[test]
fn undying_sigil_leaves_the_thorns_of_a_doomed_enemy_alone() {
    use sts2_core::hooks::{modify_damage, CreatureRef, DamageCtx, ValueProps};
    for (who, thorns) in [(CharacterId::Necrobinder, 6), (CharacterId::Regent, 3)] {
        let (mut state, foe) = fight(who, MonsterKind::Nibbit, 20);
        add_relic(&mut state, RelicKind::UndyingSigil);
        apply_power_to_creature(&mut state, foe, PowerKind::Doom, 30);
        let hit = |props| {
            let ctx = DamageCtx { dealer: CreatureRef::Enemy(foe), target: CreatureRef::Player, props };
            modify_damage(&state, 6, &ctx)
        };
        assert_eq!(hit(ValueProps::MOVE), 3, "{who:?}: an attack is halved");
        assert_eq!(hit(ValueProps::UNPOWERED), thorns, "{who:?}");
    }
}

/// Haunt kills the marked giant while the Soul's `AfterCardPlayed` listeners
/// run; the Oblivion it loses is on the list already and marks it again.
#[test]
fn an_oblivion_lost_in_the_walk_still_grants_its_doom() {
    for (who, doom) in [(CharacterId::Necrobinder, 4), (CharacterId::Silent, 0)] {
        let (mut state, giant) = fight(who, MonsterKind::WaterfallGiant, 5);
        let me = state.player.creature_uid;
        apply_power_to_creature(&mut state, giant, PowerKind::SteamEruption, 15);
        apply_power_to_creature_with_applier(&mut state, giant, PowerKind::Oblivion, 4, me);
        apply_power_to_creature(&mut state, me.unwrap(), PowerKind::Haunt, 7);
        let uid = sts2_core::CardUid::new(u32::try_from(state.cards.len()).unwrap() + 1).expect("nz");
        let mut soul =
            sts2_content::cards::v0111::card_pod_for(CardId::Soul, false, state.game_version).expect("spec");
        soul.uid = uid;
        state.cards.push(soul);
        state.player.hand.push(uid);
        let _ = sts2_core::combat_loop::play_card(&mut state, 0, None);
        assert_eq!(power(&state, giant, PowerKind::Oblivion), 0, "{who:?}: it died");
        assert_eq!(power(&state, giant, PowerKind::Doom), doom, "{who:?}");
    }
}

/// `DoomPower.DoomKill` goes through `CreatureCmd.Kill`: Buffer does not stop
/// it, and the revived player has no damage in the combat history.
#[test]
fn doom_takes_the_player_past_buffer_and_off_the_damage_log() {
    use sts2_core::event_log::{EventLogEntry, LogCreature};
    for (who, buffer, hits) in [(CharacterId::Necrobinder, 1, 0), (CharacterId::Fool, 0, 0)] {
        let (mut state, _) = fight(who, MonsterKind::Nibbit, 20);
        add_relic(&mut state, RelicKind::LizardTail);
        let me = state.player.creature_uid.expect("seated");
        apply_power_to_creature(&mut state, me, PowerKind::Buffer, 1);
        sts2_core::hooks::doom_kill(&mut state, sts2_core::hooks::CreatureRef::Player);
        let hp = if who == CharacterId::Necrobinder { 40 } else { 50 };
        assert_eq!(state.player.current_hp, hp, "{who:?}: revived by the tail or saved by Buffer");
        assert_eq!(power(&state, me, PowerKind::Buffer), buffer, "{who:?}");
        let lost = state
            .combat_log
            .event_log
            .rows()
            .iter()
            .filter(|r| {
                matches!(r.entry, EventLogEntry::DamageReceived { receiver: LogCreature::Player(_), unblocked, .. } if unblocked > 0)
            })
            .count();
        assert_eq!(lost, hits, "{who:?}");
    }
}

/// Misery copies the debuffs in the order they stand in: the Strength lost to
/// Enfeebling Touch, the touch itself, then the Hang put on after them.
#[test]
fn misery_copies_the_debuffs_in_their_order() {
    use PowerKind::{EnfeeblingTouch, Hang, Strength};
    for (who, want) in [
        (CharacterId::Necrobinder, [Strength, EnfeeblingTouch, Hang]),
        (CharacterId::Fool, [Hang, Strength, EnfeeblingTouch]),
    ] {
        let mut rm = new_run_manager_for_character(7, who).with_game_version(GameVersion::V0_115_0);
        initialize_run_setup(&mut rm);
        let knight = (MonsterKind::FlailKnight, MonsterSpawnArgs::None, 100);
        let mut state = enter_combat_from_roster(&rm.run_state, &[knight, knight], RoomType::Elite);
        let (target, other) = (state.enemy_uids[0], state.enemy_uids[1]);
        sts2_core::card_effects::apply_temporary_strength_debuff(&mut state, target, EnfeeblingTouch, 11);
        apply_power_to_creature(&mut state, target, Hang, 2);
        state.player.hand.clear();
        let uid = sts2_core::CardUid::new(u32::try_from(state.cards.len()).unwrap() + 1).expect("nz");
        let mut misery =
            sts2_content::cards::v0111::card_pod_for(CardId::Misery, false, state.game_version).expect("spec");
        misery.uid = uid;
        state.cards.push(misery);
        state.player.hand.push(uid);
        let _ = sts2_core::combat_loop::play_card(&mut state, 0, Some(0));
        let copy = state.creatures.iter().find(|c| c.id == other.0).expect("present");
        let got: Vec<PowerKind> =
            copy.powers.iter().filter_map(|u| state.powers.get_by_id(u.0)).map(|p| p.kind).collect();
        assert_eq!(got, want, "{who:?}");
        assert_eq!(power(&state, other, Strength), -11, "{who:?}");
    }
}
