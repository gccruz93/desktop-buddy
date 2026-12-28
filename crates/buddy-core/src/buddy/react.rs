//! Reações ao mouse: olhar, chegar perto ou fugir do cursor (conforme o
//! `cursor` do `buddy.json`), atacá-lo e receber carinho.

use rand::Rng;

use super::mood::Event;
use super::social::HOP_SECS;
use super::{Buddy, State, Track};
use crate::art::Icon;
use crate::config::{Act, BuddyDef, Reaction};
use crate::sound::Sound;

/// Cursor mais rápido que isto (pixels lógicos/s) assusta os ariscos.
const FAST: f32 = 700.0;
/// Depois de reagir, espera antes de reagir de novo, em segundos.
const APPROACH_COOLDOWN: f32 = 12.0;
const FLEE_COOLDOWN: f32 = 3.0;
const PET_COOLDOWN: f32 = 6.0;
/// Só estranha o cursor ("?") se ele ficou longe por este tempo.
const NOTICE_COOLDOWN: f32 = 15.0;
/// Só pensa em atacar de novo se o cursor ficou longe por este tempo.
const ATTACK_COOLDOWN: f32 = 8.0;
/// Quanto o mouse precisa passear em cima dele para valer como carinho.
const PET_TRAVEL: f32 = 90.0;

impl Buddy {
    /// Quanto falta até o cursor, na pista: comparável ao (`along`, `height`).
    fn offset_to(&self, track: &Track, cursor: [f32; 2]) -> (f32, f32) {
        let ([w, h], _) = track.quad();
        let c = cursor.map(|c| c / self.zoom);
        let (u, v) = track.screen_to_track([c[0] - w / 2.0, c[1] - h / 2.0]);
        (u - self.along, v - self.height)
    }

    /// Quando o cursor chega perto, às vezes o ataca (`cursor.attack`). Um
    /// sorteio por visita: parado ali, o cursor não provoca de novo.
    pub fn maybe_attack(&mut self, def: &BuddyDef, cursor: [f32; 2], rng: &mut impl Rng) {
        let Some(attack) = def.acts.get(&Act::Attack).filter(|_| def.cursor.attack > 0.0) else { return };
        let (du, dv) = self.offset_to(&Track::new(def, self.area), cursor);
        if du.hypot(dv) > def.cursor.radius {
            return;
        }
        let arrived = self.mind.attack_wait <= 0.0;
        self.mind.attack_wait = ATTACK_COOLDOWN;
        let free = matches!(self.state, State::Walking { .. } | State::Idle { .. });
        let busy = self.leaving() || self.mind.playing > 0.0 || self.mind.speech.is_some();
        if arrived && free && !busy && rng.random_bool(def.cursor.attack.into()) {
            self.dir = if du < 0.0 { -1.0 } else { 1.0 };
            self.mind.notice_wait = NOTICE_COOLDOWN; // já o viu: nada de "?" depois
            self.set_state(State::Acting { act: Act::Attack, secs: attack.secs() });
        }
    }

    /// O cursor está em `cursor` (pixels da tela), a `speed` pixels/s.
    pub fn react(&mut self, def: &BuddyDef, cursor: [f32; 2], speed: f32) {
        let walking = matches!(self.state, State::Walking { .. });
        let idle = matches!(self.state, State::Idle { .. });
        if self.leaving() || self.mind.playing > 0.0 || !(walking || idle) || def.cursor.reaction == Reaction::Ignore {
            return;
        }
        let track = Track::new(def, self.area);
        let (du, dv) = self.offset_to(&track, cursor);
        if du.hypot(dv) > def.cursor.radius {
            return;
        }
        let toward = if du < 0.0 { -1.0 } else { 1.0 };
        let fast = speed / self.zoom > FAST;
        let ready = self.mind.react_wait <= 0.0;
        // Encostado não mexe: assim dá para pegá-lo e fazer carinho.
        let beside = du.abs() < track.w;
        if idle {
            if self.mind.notice_wait <= 0.0 && !self.grumpy() {
                self.cue(Icon::Question);
            }
            self.mind.notice_wait = NOTICE_COOLDOWN;
        }

        match self.reaction(def.cursor.reaction) {
            Reaction::Flee if fast && ready => {
                self.dir = -toward;
                self.set_state(State::Walking { secs: 0.8 });
                self.hurry = 2.5;
                self.mind.react_wait = FLEE_COOLDOWN;
                self.cue(Icon::Alert);
                self.noise(Sound::Scare);
            }
            Reaction::Approach if idle && ready && !fast && !beside && def.speed > 0.0 => {
                self.dir = toward;
                let secs = ((du.abs() - track.w * 0.8) / (def.speed * self.pace())).clamp(0.1, 3.0);
                self.set_state(State::Walking { secs });
                self.mind.react_wait = APPROACH_COOLDOWN;
            }
            // Emburrado, dá as costas.
            _ if idle && du.abs() > track.w * 0.25 => self.dir = if self.grumpy() { -toward } else { toward },
            _ => {}
        }
    }

    /// Cursor passeando em cima (`over`), tendo andado `travel` pixels da tela.
    /// `true` no momento em que o carinho "pega". Emburrado, ele aceita sem
    /// dar o braço a torcer (só um pulinho), até fazer as pazes.
    pub fn pet(&mut self, over: bool, travel: f32) -> bool {
        if !over || !self.on_ground() || self.leaving() {
            self.mind.petting = 0.0;
            return false;
        }
        self.mind.petting += travel / self.zoom;
        if self.mind.petting < PET_TRAVEL || self.mind.pet_wait > 0.0 {
            return false;
        }
        self.mind.petting = 0.0;
        self.mind.pet_wait = PET_COOLDOWN;
        self.feel(Event::Petted);
        if self.grumpy() {
            self.mind.hop = HOP_SECS;
            return false;
        }
        self.greet(1.0, false);
        self.noise(Sound::Pet);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::buddy::Phase;
    use crate::buddy::tests::{AREA, def};
    use rand::SeedableRng;
    use rand::rngs::StdRng;

    /// Parado em u=500 (o chão é y=1040; o meio dele fica em 516, 1032).
    fn still(reaction: Reaction) -> (Buddy, BuddyDef) {
        let mut d = def("bottom");
        d.cursor.reaction = reaction;
        let mut rng = StdRng::seed_from_u64(1);
        let mut b = Buddy::spawn(0, &d, AREA, None, &mut rng);
        (b.along, b.dir, b.phase) = (500.0, 1.0, Phase::Alive);
        b.state = State::Idle { secs: 9.0 };
        (b, d)
    }

    #[test]
    fn looks_at_a_near_cursor_only() {
        let (mut b, d) = still(Reaction::Look);
        b.react(&d, [100.0, 1030.0], 0.0); // longe
        assert_eq!(b.dir, 1.0);
        b.react(&d, [420.0, 1030.0], 0.0);
        assert_eq!(b.dir, -1.0);
        assert!(matches!(b.state, State::Idle { .. }));
    }

    #[test]
    fn approaches_once_and_then_waits() {
        let (mut b, d) = still(Reaction::Approach);
        b.react(&d, [420.0, 1030.0], 0.0);
        assert!(matches!(b.state, State::Walking { .. }) && b.dir == -1.0);
        b.state = State::Idle { secs: 9.0 };
        b.react(&d, [420.0, 1030.0], 0.0);
        assert!(matches!(b.state, State::Idle { .. }));
    }

    #[test]
    fn flees_only_from_a_fast_cursor() {
        let (mut b, d) = still(Reaction::Flee);
        b.react(&d, [480.0, 1030.0], 100.0); // devagar: dá para pegar
        assert!(matches!(b.state, State::Idle { .. }));
        b.react(&d, [480.0, 1030.0], 2000.0);
        assert!(matches!(b.state, State::Walking { .. }));
        assert_eq!((b.dir, b.hurry), (1.0, 2.5));
    }

    #[test]
    fn attacks_the_cursor_once_per_visit_and_never_idly() {
        let (mut b, mut d) = still(Reaction::Look);
        let act = r#"{ "sheet": "a.png", "width": 8, "height": 8, "count": 4, "fps": 4 }"#;
        d.acts = [(Act::Attack, serde_json::from_str(act).unwrap())].into();
        let mut rng = StdRng::seed_from_u64(1);
        let attacking = |b: &Buddy| matches!(b.state, State::Acting { act: Act::Attack, .. });
        let (near, far) = ([420.0, 1030.0], [100.0, 1030.0]);
        b.maybe_attack(&d, near, &mut rng); // desligado
        assert!(!attacking(&b));

        d.cursor.attack = 1.0;
        b.maybe_attack(&d, far, &mut rng);
        assert!(!attacking(&b));
        b.maybe_attack(&d, near, &mut rng);
        assert!(attacking(&b) && b.dir == -1.0);
        for _ in 0..200 {
            b.state = State::Idle { secs: 9.0 };
            b.mind.tick(0.1);
            b.maybe_attack(&d, near, &mut rng); // continua por perto
            assert!(!attacking(&b));
        }
        b.mind.tick(ATTACK_COOLDOWN); // foi embora por um tempo
        b.maybe_attack(&d, near, &mut rng);
        assert!(attacking(&b));

        for _ in 0..500 {
            b.state = State::Idle { secs: 0.0 };
            b.update(0.01, &d, &mut rng);
            assert!(!attacking(&b));
        }
    }

    #[test]
    fn wonders_at_the_cursor_once_and_is_startled_by_a_fast_one() {
        let shown = |b: &Buddy| b.mind.cue.map(|c| c.0);
        let (mut b, d) = still(Reaction::Look);
        b.react(&d, [100.0, 1030.0], 0.0); // longe
        assert_eq!(shown(&b), None);
        b.react(&d, [420.0, 1030.0], 0.0);
        assert_eq!(shown(&b), Some(Icon::Question));
        b.mind.cue = None;
        b.react(&d, [430.0, 1030.0], 0.0); // continua por perto
        assert_eq!(shown(&b), None);

        let (mut b, d) = still(Reaction::Flee);
        b.react(&d, [480.0, 1030.0], 2000.0);
        assert_eq!(shown(&b), Some(Icon::Alert));
    }

    #[test]
    fn ignoring_and_sleeping_buddies_stay_put() {
        for (reaction, state) in
            [(Reaction::Ignore, State::Idle { secs: 9.0 }), (Reaction::Approach, State::Sleeping { secs: 9.0 })]
        {
            let (mut b, d) = still(reaction);
            b.state = state;
            b.react(&d, [420.0, 1030.0], 0.0);
            assert_eq!((b.state, b.dir), (state, 1.0));
        }
    }

    #[test]
    fn petting_needs_movement_on_top_and_has_a_cooldown() {
        let (mut b, _) = still(Reaction::Look);
        assert!(!b.pet(true, 0.0)); // parado em cima não conta
        assert!(!b.pet(true, 60.0));
        assert!(!b.pet(false, 60.0)); // saiu: recomeça
        assert!(!b.pet(true, 60.0));
        assert!(b.pet(true, 60.0));
        assert!(matches!(b.state, State::Greeting { .. }));
        assert!(!b.pet(true, 500.0));
    }
}
