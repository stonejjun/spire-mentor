//! The engine counter behind a relic's used-up mark and status, as the
//! game's board shows them.
//!
//! C# keeps "this relic is spent" in a field of its own on each relic
//! (`RelicModel.IsUsedUp`, with `Status = RelicStatus.Disabled`); the engine
//! packs it into the relic's counter, the number the observation encoder
//! reads it back from. A board that shows only the displayed number cannot
//! tell a Lizard Tail that has revived you from a fresh one (it never shows
//! a number), so the mod sends both fields on every relic:
//! `is_used_up` (bool) and `status` (`Normal`, `Active`, `Disabled`).

use sts2_core::{GameVersion, RelicId};

use super::shop_event::{toy_box_relics, TOY_BOX_COMBATS};

/// A relic's state as the board shows it, its number aside.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct BoardState<'a> {
    /// C# `RelicModel.IsUsedUp`; `None` on a board that does not say.
    pub used_up: Option<bool>,
    /// C# `RelicModel.Status` by name; `None` on a board that does not say.
    pub status: Option<&'a str>,
    /// C# `RelicModel.IsMelted`: melting disables a relic too
    /// (`Player.MeltRelicInternal`), which says nothing of its use.
    pub melted: bool,
}

impl BoardState<'_> {
    fn disabled(&self) -> bool {
        self.status == Some("Disabled") && !self.melted
    }

    /// The relic is spent: the game says so, or (a board without the field)
    /// shows it disabled.
    #[must_use]
    pub fn spent(&self) -> bool {
        self.used_up.unwrap_or_else(|| self.disabled())
    }

    /// The engine counter this state stands for, where the relic's displayed
    /// number does not say it; `None` when the state says nothing the
    /// counter keeps. `shown`: the board shows a number on the relic.
    #[must_use]
    pub fn engine_counter(&self, id: RelicId, version: GameVersion, shown: bool) -> Option<i32> {
        if self.spent() {
            if let Some(n) = spent_counter(id, version) {
                return Some(n);
            }
        }
        match id {
            // Fired once, after the Act 1 boss. No `IsUsedUp` of its own.
            RelicId::LavaRock if self.disabled() => Some(1),
            // A rest site was entered: the next fight starts with more energy.
            RelicId::VenerableTeaSet | RelicId::FakeVenerableTeaSet
                if self.status == Some("Active") =>
            {
                Some(1)
            }
            // Known unspent, with no number shown: their counter counts down
            // to the 0 an undisclosed counter otherwise reads as.
            RelicId::BoneTea | RelicId::TeaOfDiscourtesy if self.used_up == Some(false) => Some(1),
            // Its three uses are gone, and no chest has been opened since.
            RelicId::SilverCrucible if self.used_up == Some(false) && !shown => Some(3),
            _ => None,
        }
    }
}

/// The engine counter of a spent relic, for every relic that overrides C#
/// `IsUsedUp` (v0.114.0 and v0.115.0 name the same eleven); `None` for any
/// other relic.
#[must_use]
pub fn spent_counter(id: RelicId, version: GameVersion) -> Option<i32> {
    Some(match id {
        // A used latch.
        RelicId::LizardTail | RelicId::BathRobes | RelicId::SilkenTress | RelicId::MawBank => 1,
        // Fights left.
        RelicId::BoneTea | RelicId::EmberTea | RelicId::TeaOfDiscourtesy => 0,
        // Times used.
        RelicId::WingedBoots => 3,
        // Three rewards upgraded (low byte) and a chest room entered.
        RelicId::SilverCrucible => 3 | (1 << 8),
        // Fights seen: every wax relic melted.
        RelicId::ToyBox => {
            TOY_BOX_COMBATS * i32::try_from(toy_box_relics(version)).unwrap_or(i32::MAX)
        }
        // Paid out after its five fights (`-(fights + 1)`).
        RelicId::WongosMysteryTicket => -6,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const V: GameVersion = GameVersion::V0_115_0;

    fn counter(id: RelicId, used_up: Option<bool>, status: Option<&str>) -> Option<i32> {
        let s = BoardState {
            used_up,
            status,
            melted: false,
        };
        s.engine_counter(id, V, false)
    }

    #[test]
    fn a_spent_relic_is_its_engine_counter() {
        for (id, want) in [
            (RelicId::LizardTail, 1),
            (RelicId::BathRobes, 1),
            (RelicId::SilkenTress, 1),
            (RelicId::MawBank, 1),
            (RelicId::BoneTea, 0),
            (RelicId::EmberTea, 0),
            (RelicId::TeaOfDiscourtesy, 0),
            (RelicId::WingedBoots, 3),
            (RelicId::SilverCrucible, 0x103),
            (RelicId::ToyBox, 15),
            (RelicId::WongosMysteryTicket, -6),
        ] {
            assert_eq!(
                counter(id, Some(true), Some("Disabled")),
                Some(want),
                "{id:?}"
            );
            // A board without the field: the status says it.
            assert_eq!(counter(id, None, Some("Disabled")), Some(want), "{id:?}");
        }
        assert_eq!(counter(RelicId::BurningBlood, Some(true), None), None);
    }

    #[test]
    fn an_unspent_relic_is_not_read_as_spent() {
        for status in [None, Some("Normal"), Some("Active")] {
            assert_eq!(counter(RelicId::LizardTail, None, status), None);
            assert_eq!(counter(RelicId::LizardTail, Some(false), status), None);
        }
        // The field decides over the status.
        assert_eq!(
            counter(RelicId::LizardTail, Some(false), Some("Disabled")),
            None
        );
        assert_eq!(counter(RelicId::BoneTea, Some(false), None), Some(1));
        assert_eq!(counter(RelicId::BoneTea, None, None), None);
        // Melted, not used.
        let melted = BoardState {
            used_up: None,
            status: Some("Disabled"),
            melted: true,
        };
        assert_eq!(melted.engine_counter(RelicId::LizardTail, V, false), None);
        assert_eq!(melted.engine_counter(RelicId::LavaRock, V, false), None);
    }

    #[test]
    fn a_status_says_what_no_number_does() {
        assert_eq!(
            counter(RelicId::LavaRock, Some(false), Some("Disabled")),
            Some(1)
        );
        assert_eq!(
            counter(RelicId::VenerableTeaSet, Some(false), Some("Active")),
            Some(1)
        );
        assert_eq!(
            counter(RelicId::VenerableTeaSet, Some(false), Some("Normal")),
            None
        );
        assert_eq!(counter(RelicId::SilverCrucible, Some(false), None), Some(3));
    }
}
