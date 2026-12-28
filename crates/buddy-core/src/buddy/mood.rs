//! Humor: carinho alegra, arremessos irritam e ficar acordado dá sono. Muda o ritmo, as pausas e as reações, e passa sozinho com o tempo.

use super::{Buddy, Rhythm};
use crate::config::Reaction;

/// Quanto cada coisa mexe na alegria (de -1 a 1).
const PET_JOY: f32 = 0.5;
const THROW_JOY: f32 = -0.35;
/// Solto mais devagar que isto (pixels lógicos/s), foi só posto no lugar.
pub(super) const THROW_SPEED: f32 = 800.0;
/// Quanto a alegria volta ao normal por segundo, e quantas vezes mais rápido
/// uma irritação passa dormindo.
const CALM_RATE: f32 = 0.01;
const SLEEP_CALM: f32 = 3.0;
/// Feliz daqui para cima.
const HAPPY: f32 = 0.3;
/// Fica emburrado ao chegar aqui (três arremessos seguidos), e só deixa de
/// ficar quando melhora até `FORGIVEN`.
const GRUMPY: f32 = -0.8;
const FORGIVEN: f32 = -0.3;
/// Cansaço (0 a 1) ao nascer, e quanto muda por segundo acordado e dormindo.
const RESTED: f32 = 1.0 / 3.0;
const TIRE_RATE: f32 = 1.0 / 300.0;
const REST_RATE: f32 = 1.0 / 25.0;

/// O que mexe na alegria.
#[derive(Debug, Clone, Copy)]
pub(super) enum Event {
    Petted,
    /// Solto a esta velocidade, em pixels lógicos/s.
    Released(f32),
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Mood {
    joy: f32,
    tired: f32,
    grumpy: bool,
    /// Emburrado há quantos segundos.
    sulk: f32,
}

impl Default for Mood {
    fn default() -> Self {
        Self { joy: 0.0, tired: RESTED, grumpy: false, sulk: 0.0 }
    }
}

impl Mood {
    fn tick(&mut self, dt: f32, sleeping: bool) {
        let calm = CALM_RATE * dt * if sleeping && self.joy < 0.0 { SLEEP_CALM } else { 1.0 };
        self.joy -= self.joy.clamp(-calm, calm);
        self.tired = (self.tired + dt * if sleeping { -REST_RATE } else { TIRE_RATE }).clamp(0.0, 1.0);
        self.sulk += dt;
        self.settle();
    }

    fn feel(&mut self, event: Event) {
        let change = match event {
            Event::Petted => PET_JOY,
            Event::Released(speed) if speed >= THROW_SPEED => THROW_JOY,
            Event::Released(_) => 0.0,
        };
        self.joy = (self.joy + change).clamp(-1.0, 1.0);
        self.settle();
    }

    fn settle(&mut self) {
        self.grumpy = self.joy <= if self.grumpy { FORGIVEN } else { GRUMPY };
        if !self.grumpy {
            self.sulk = 0.0;
        }
    }

    pub(super) fn sulking(&self) -> f32 {
        self.sulk
    }

    /// Cansaço que já se nota (0 a 1): só da metade para cima.
    fn weariness(&self) -> f32 {
        (self.tired * 2.0 - 1.0).max(0.0)
    }
}

impl Buddy {
    /// Um passo do humor. Desligado, volta ao normal.
    pub(super) fn tick_mood(&mut self, dt: f32, sleeping: bool) {
        if self.moody {
            self.mood.tick(dt, sleeping);
        } else {
            self.mood = Mood::default();
        }
    }

    pub(super) fn feel(&mut self, event: Event) {
        if self.moody {
            self.mood.feel(event);
        }
    }

    /// Emburrado: dá as costas ao cursor, não cumprimenta nem brinca.
    pub(super) fn grumpy(&self) -> bool {
        self.moody && self.mood.grumpy
    }

    pub(super) fn happy(&self) -> bool {
        self.moody && self.mood.joy >= HAPPY
    }

    /// Multiplica a velocidade ao andar.
    pub(super) fn pace(&self) -> f32 {
        if !self.moody {
            return 1.0;
        }
        let joy = if self.happy() {
            1.2
        } else if self.grumpy() {
            0.85
        } else {
            1.0
        };
        joy * (1.0 - 0.35 * self.mood.weariness())
    }

    /// O ritmo da hora, ajustado pelo humor.
    pub(super) fn current_rhythm(&self) -> Rhythm {
        if !self.moody {
            return self.rhythm;
        }
        let pause = if self.happy() {
            0.6
        } else if self.grumpy() {
            1.5
        } else {
            1.0
        };
        Rhythm {
            // Descansado, metade do sono de sempre; exausto, o dobro.
            sleep_chance: self.rhythm.sleep_chance * (0.5 + 1.5 * self.mood.tired),
            pause: self.rhythm.pause * pause * (1.0 + 0.5 * self.mood.weariness()),
            ..self.rhythm
        }
    }

    /// Feliz, quem só olhava chega perto e o arisco perde o medo; emburrado,
    /// ninguém vai até o cursor.
    pub(super) fn reaction(&self, usual: Reaction) -> Reaction {
        match usual {
            Reaction::Look if self.happy() => Reaction::Approach,
            Reaction::Flee if self.happy() => Reaction::Look,
            Reaction::Approach if self.grumpy() => Reaction::Look,
            usual => usual,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::art::Icon;
    use crate::buddy::tests::{AREA, def};
    use crate::buddy::{Balloon, State};
    use crate::config::BuddyDef;
    use rand::SeedableRng;
    use rand::rngs::StdRng;

    const THROW: [f32; 2] = [1500.0, -500.0];

    fn moody(d: &BuddyDef, rng: &mut StdRng) -> Buddy {
        let mut b = Buddy::spawn(0, d, AREA, None, rng);
        b.show_now();
        (b.moody, b.along, b.dir) = (true, 500.0, 1.0);
        b.state = State::Idle { secs: 9.0 };
        b
    }

    fn throw(b: &mut Buddy, d: &BuddyDef, vel: [f32; 2]) {
        b.grab(d, [500.0, 1030.0]);
        b.release(d, AREA, vel);
    }

    fn sulking(d: &BuddyDef, rng: &mut StdRng) -> Buddy {
        let mut b = moody(d, rng);
        for _ in 0..3 {
            throw(&mut b, d, THROW);
        }
        assert!(b.grumpy());
        (b.along, b.height, b.dir) = (500.0, 0.0, 1.0);
        b.state = State::Idle { secs: 9.0 };
        b.mind.cue = None;
        b
    }

    #[test]
    fn only_many_real_throws_make_it_grumpy() {
        let (d, mut rng) = (def("bottom"), StdRng::seed_from_u64(1));
        let mut b = moody(&d, &mut rng);
        for _ in 0..10 {
            throw(&mut b, &d, [100.0, 0.0]); // só mudou de lugar
        }
        assert_eq!(b.mood.joy, 0.0);
        throw(&mut b, &d, THROW);
        throw(&mut b, &d, THROW);
        assert!(!b.grumpy());
        throw(&mut b, &d, THROW);
        assert!(b.grumpy());
        b.mind.cue = None;
        assert_eq!(b.balloon(&d), Some(Balloon::Grumpy { age: 0.0 }));
        b.state = State::Idle { secs: 9.0 };
        b.update(0.5, &d, &mut rng);
        assert_eq!(b.balloon(&d), Some(Balloon::Grumpy { age: 0.5 }));

        // Com o extra desligado, nem acontece nem continua.
        b.moody = false;
        assert!(!b.grumpy() && b.balloon(&d).is_none());
        b.update(0.01, &d, &mut rng);
        assert_eq!(b.mood, Mood::default());
        for _ in 0..5 {
            throw(&mut b, &d, THROW);
        }
        assert_eq!(b.mood, Mood::default());
    }

    #[test]
    fn grumpiness_passes_with_time_and_faster_asleep() {
        let secs = |sleeping: bool| {
            let mut m = Mood { joy: -1.0, tired: 0.0, grumpy: true, sulk: 0.0 };
            (1..).find(|_| {
                m.tick(1.0, sleeping);
                !m.grumpy
            })
        };
        let (awake, asleep) = (secs(false).unwrap(), secs(true).unwrap());
        assert!((60..=80).contains(&awake) && asleep < awake / 2, "{awake} {asleep}");
        let mut m = Mood { joy: 0.004, ..Mood::default() };
        m.tick(1.0, false);
        assert_eq!(m.joy, 0.0); // não passa do ponto
    }

    #[test]
    fn a_grumpy_buddy_turns_its_back_and_greets_nobody() {
        let (mut d, mut rng) = (def("bottom"), StdRng::seed_from_u64(2));
        for reaction in [Reaction::Look, Reaction::Approach] {
            d.cursor.reaction = reaction;
            let mut b = sulking(&d, &mut rng);
            b.react(&d, [600.0, 1030.0], 0.0);
            assert_eq!((b.dir, b.mind.cue), (-1.0, None));
            assert!(matches!(b.state, State::Idle { .. }));
        }
        for _ in 0..20 {
            let (mut a, mut b) = (sulking(&d, &mut rng), moody(&d, &mut rng));
            b.state = State::Walking { secs: 5.0 };
            assert!(!a.meet(&d, &mut b, &d, &mut rng) && !b.meet(&d, &mut a, &d, &mut rng));
        }
    }

    #[test]
    fn petting_wins_it_back_and_the_heart_comes_with_forgiveness() {
        let (d, mut rng) = (def("bottom"), StdRng::seed_from_u64(3));
        let mut b = sulking(&d, &mut rng);
        assert!(!b.pet(true, 500.0) && b.grumpy()); // ainda sem coração
        b.mind.pet_wait = 0.0;
        assert!(b.pet(true, 500.0) && !b.grumpy());
    }

    #[test]
    fn a_happy_buddy_is_faster_and_trusts_the_cursor() {
        let (d, mut rng) = (def("bottom"), StdRng::seed_from_u64(4));
        let mut b = moody(&d, &mut rng);
        assert_eq!((b.pace(), b.reaction(Reaction::Flee)), (1.0, Reaction::Flee));
        assert!(b.pet(true, 500.0) && b.happy());
        assert!(b.pace() > 1.0 && b.current_rhythm().pause < 1.0);
        assert_eq!(b.reaction(Reaction::Flee), Reaction::Look);
        assert_eq!(b.reaction(Reaction::Ignore), Reaction::Ignore);
        b.state = State::Idle { secs: 9.0 };
        b.react(&d, [600.0, 1030.0], 0.0); // `look` vira `approach`
        assert!(matches!(b.state, State::Walking { .. }));
        assert_eq!(b.mind.cue.map(|c| c.0), Some(Icon::Question));
    }

    #[test]
    fn staying_awake_tires_and_sleep_restores() {
        let (mut d, mut rng) = (def("bottom"), StdRng::seed_from_u64(5));
        d.sleep.chance = 0.0;
        let mut b = moody(&d, &mut rng);
        assert_eq!(b.current_rhythm(), Rhythm::NORMAL);
        for _ in 0..3000 {
            b.update(0.1, &d, &mut rng);
        }
        assert!(b.pace() < 0.8 && b.current_rhythm().sleep_chance > 1.5);
        b.set_state(State::Sleeping { secs: 99.0 });
        for _ in 0..300 {
            b.update(0.1, &d, &mut rng);
        }
        assert!(b.pace() == 1.0 && b.current_rhythm().sleep_chance < 1.0);
    }
}
