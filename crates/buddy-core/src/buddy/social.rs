//! Encontros: dois buddies que se cruzam param, dão um pulinho e cada um volta
//! por onde veio.

use rand::Rng;

use super::{Buddy, State, Track};
use crate::config::BuddyDef;
use crate::sound::Sound;

/// Chance de se cumprimentarem ao se cruzar.
const CHANCE: f64 = 0.7;
/// Espera até poder encontrar alguém de novo (cumprimentando ou não).
const COOLDOWN: f32 = 30.0;
const IGNORED_COOLDOWN: f32 = 8.0;
const GREET_SECS: f32 = 1.4;
/// Duração e altura do pulinho.
pub(super) const HOP_SECS: f32 = 0.35;
const HOP_HEIGHT: f32 = 14.0;

impl Buddy {
    /// Para, dá um pulinho e depois continua (`turn` = voltando).
    pub(super) fn greet(&mut self, secs: f32, turn: bool) {
        self.set_state(State::Greeting { secs, turn });
        self.mind.hop = HOP_SECS;
    }

    /// Altura do pulinho neste instante.
    pub(super) fn hop_offset(&self) -> f32 {
        let t = (self.mind.hop / HOP_SECS).clamp(0.0, 1.0);
        4.0 * t * (1.0 - t) * HOP_HEIGHT
    }

    fn can_meet(&self, def: &BuddyDef) -> bool {
        def.social
            && !self.leaving()
            && !self.grumpy()
            && self.mind.meet_wait <= 0.0
            && self.mind.playing <= 0.0
            && matches!(self.state, State::Walking { .. } | State::Idle { .. })
    }

    /// Encostou em `other` na mesma borda? Se sim (e der vontade), os dois se
    /// cumprimentam.
    pub fn meet(&mut self, def: &BuddyDef, other: &mut Buddy, other_def: &BuddyDef, rng: &mut impl Rng) -> bool {
        let walking = |b: &Buddy| matches!(b.state, State::Walking { .. });
        if !(self.can_meet(def) && other.can_meet(other_def))
            || !(walking(self) || walking(other))
            || def.anchor != other_def.anchor
            || self.screen != other.screen
            || (self.height - other.height).abs() > 1.0
        {
            return false;
        }
        let (w, other_w) = (Track::new(def, self.area).w, Track::new(other_def, other.area).w);
        // Centros, em pixels da tela (cada um pode ter o seu zoom).
        let center = (self.along + w / 2.0) * self.zoom;
        let other_center = (other.along + other_w / 2.0) * other.zoom;
        if (center - other_center).abs() > (w * self.zoom + other_w * other.zoom) * 0.4 {
            return false;
        }
        if !rng.random_bool(CHANCE) {
            self.mind.meet_wait = IGNORED_COOLDOWN;
            other.mind.meet_wait = IGNORED_COOLDOWN;
            return false;
        }
        let toward = if other_center < center { -1.0 } else { 1.0 };
        (self.dir, other.dir) = (toward, -toward);
        self.noise(Sound::Greet);
        for b in [self, other] {
            b.greet(GREET_SECS, true);
            b.mind.meet_wait = COOLDOWN;
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::buddy::tests::{AREA, def};
    use rand::SeedableRng;
    use rand::rngs::StdRng;

    fn walker(d: &BuddyDef, u: f32, rng: &mut StdRng) -> Buddy {
        let mut b = Buddy::spawn(0, d, AREA, None, rng);
        b.along = u;
        b.state = State::Walking { secs: 5.0 };
        b
    }

    #[test]
    fn greets_then_both_turn_back() {
        let d = def("bottom");
        let mut rng = StdRng::seed_from_u64(1);
        let met = (0..50).find_map(|_| {
            let (mut a, mut b) = (walker(&d, 100.0, &mut rng), walker(&d, 120.0, &mut rng));
            a.meet(&d, &mut b, &d, &mut rng).then_some((a, b))
        });
        let (mut a, mut b) = met.expect("nunca se cumprimentaram");
        assert_eq!((a.dir, b.dir), (1.0, -1.0));
        a.update(HOP_SECS / 2.0, &d, &mut rng);
        assert!(a.hop_offset() > 10.0);
        a.update(GREET_SECS, &d, &mut rng);
        b.update(GREET_SECS, &d, &mut rng);
        assert_eq!((a.dir, b.dir), (-1.0, 1.0));
        assert!(matches!(a.state, State::Walking { .. }) && a.hop_offset() == 0.0);
        // Não se cumprimentam de novo logo em seguida.
        assert!(!a.meet(&d, &mut b, &d, &mut rng));
    }

    #[test]
    fn a_dismissed_buddy_does_not_interact() {
        let mut d = def("bottom");
        d.climb.chance = 1.0;
        let mut rng = StdRng::seed_from_u64(3);
        let (mut a, mut b) = (walker(&d, 100.0, &mut rng), walker(&d, 110.0, &mut rng));
        a.dismiss();
        for _ in 0..20 {
            assert!(!a.meet(&d, &mut b, &d, &mut rng));
            assert!(!b.meet(&d, &mut a, &d, &mut rng));
        }
        a.state = State::Idle { secs: 1.0 };
        assert!(!a.pet(true, 500.0));
        a.react(&d, [0.0, 1030.0], 0.0);
        assert!(matches!(a.state, State::Idle { .. }));
    }

    #[test]
    fn no_meeting_when_apart_on_another_edge_or_shy() {
        let (d, top) = (def("bottom"), def("top"));
        let mut shy = d.clone();
        shy.social = false;
        let mut rng = StdRng::seed_from_u64(2);
        for (u, other) in [(400.0, &d), (110.0, &top), (110.0, &shy)] {
            for _ in 0..20 {
                let (mut a, mut b) = (walker(&d, 100.0, &mut rng), walker(other, u, &mut rng));
                assert!(!a.meet(&d, &mut b, other, &mut rng));
            }
        }
    }
}
