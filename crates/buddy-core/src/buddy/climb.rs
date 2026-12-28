//! Subir nas janelas: pousar, andar, pular para cima e cair das bordas
//! ([`Ledge`]). Só para quem anda no chão (`anchor: bottom`), onde a borda de
//! uma janela fica "em cima" no sentido da gravidade.

use rand::Rng;

use super::{Buddy, GRAVITY, MAX_BOUNCES, State, Track};
use crate::art::Icon;
use crate::config::{Anchor, BuddyDef};
use crate::ledges::Ledge;
use crate::sound::Sound;

/// Bordas mais baixas que isto (acima do chão) são ignoradas.
const MIN_HEIGHT: f32 = 12.0;
/// Quanto o pulo passa acima da borda antes de descer nela.
const JUMP_MARGIN: f32 = 40.0;
/// Distância lateral máxima de um pulo.
const MAX_REACH: f32 = 450.0;
/// Chance de pular para fora ao chegar na ponta da janela.
const STEP_OFF_CHANCE: f64 = 0.2;
/// Chance de descer da janela ao terminar uma caminhada.
const HOP_DOWN_CHANCE: f64 = 0.12;

/// A janela em que o buddy está em pé.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Perch {
    window: usize,
    origin: [f32; 2],
}

impl Perch {
    fn is(&self, l: &Ledge) -> bool {
        l.window == self.window && l.origin == self.origin
    }

    fn on(l: &Ledge) -> Self {
        Self { window: l.window, origin: l.origin }
    }
}

/// Uma borda nas coordenadas da pista: altura `v` e os `u` onde dá para ficar
/// em pé (o meio do sprite em cima da janela).
#[derive(Debug, Clone, Copy)]
pub(super) struct Surface {
    ledge: Ledge,
    v: f32,
    min: f32,
    max: f32,
}

impl Surface {
    fn holds(&self, u: f32) -> bool {
        u >= self.min - 0.5 && u <= self.max + 0.5
    }
}

impl Buddy {
    fn surface(&self, track: &Track, ledge: Ledge) -> Option<Surface> {
        if track.anchor != Anchor::Bottom {
            return None;
        }
        let a = &self.area;
        let v = a.bottom - track.pad - ledge.top() / self.zoom;
        let half = track.w / 2.0;
        let min = (ledge.left / self.zoom - a.left - half).max(0.0);
        let max = (ledge.right / self.zoom - a.left - half).min(track.len());
        (min <= max && v >= MIN_HEIGHT && v <= track.ceiling()).then_some(Surface { ledge, v, min, max })
    }

    /// A borda da janela em que ele está, no trecho sob os pés.
    fn standing_on(&self, track: &Track) -> Option<Surface> {
        let perch = self.perch?;
        self.ledges
            .iter()
            .filter(|l| perch.is(l))
            .filter_map(|&l| self.surface(track, l))
            .find(|s| s.holds(self.along) && (s.v - self.height).abs() <= 2.0)
    }

    /// A janela em que está em pé.
    pub fn perched_on(&self) -> Option<usize> {
        self.perch.map(|p| p.window)
    }

    /// A janela em que está andou `shift` pixels da tela, e o canto dela agora
    /// é `origin`: vai junto. As bordas novas vêm em seguida ([`Self::set_ledges`]).
    pub fn carry(&mut self, shift: [f32; 2], origin: [f32; 2]) {
        if let Some(perch) = &mut self.perch {
            perch.origin = origin;
            self.along += shift[0] / self.zoom;
            self.height -= shift[1] / self.zoom;
        }
    }

    /// Bordas lidas agora (vazio = sem janelas ou função desligada). Quem
    /// estava numa janela que saiu do lugar cai.
    pub fn set_ledges(&mut self, def: &BuddyDef, ledges: &[Ledge]) {
        self.ledges.clear();
        self.ledges.extend_from_slice(ledges);
        if self.perch.is_none() || !self.on_ground() {
            return;
        }
        let track = Track::new(def, self.area);
        // Levado contra a lateral do monitor, desliza em cima dela.
        self.along = self.along.clamp(0.0, track.len());
        match self.standing_on(&track) {
            // Tira o erro de arredondamento de ter ido junto com ela.
            Some(s) => self.height = s.v,
            None => {
                self.height = self.height.clamp(0.0, track.ceiling());
                self.start_jump((0.0, 0.0), None);
                self.cue(Icon::Alert);
                self.noise(Sound::Scare);
            }
        }
    }

    /// Sai do apoio atual para o ar, sem girar nem quicar. `skip` = janela que
    /// não o segura na descida (a que ele está deixando).
    fn start_jump(&mut self, vel: (f32, f32), skip: Option<usize>) {
        self.perch = None;
        self.set_state(State::Flying { vel, bounces: MAX_BOUNCES });
        self.jumping = true;
        self.skip_window = skip;
    }

    /// Limites para andar: a janela em que está, ou a pista toda.
    pub(super) fn walk_bounds(&self, track: &Track) -> (f32, f32) {
        self.standing_on(track).map_or((0.0, track.len()), |s| (s.min, s.max))
    }

    /// Chegou na ponta da janela: às vezes pula para fora. `true` se pulou.
    pub(super) fn maybe_step_off(&mut self, track: &Track, rng: &mut impl Rng) -> bool {
        let Some(s) = self.standing_on(track) else { return false };
        // Encostado no canto do monitor não há "fora".
        let at_wall = (self.dir < 0.0 && s.min <= 0.0) || (self.dir > 0.0 && s.max >= track.len());
        if at_wall || !rng.random_bool(STEP_OFF_CHANCE) {
            return false;
        }
        self.start_jump((self.dir * 140.0, 250.0), Some(s.ledge.window));
        true
    }

    /// Ao terminar de andar numa janela, às vezes desce. `true` se desceu.
    pub(super) fn maybe_hop_down(&mut self, track: &Track, rng: &mut impl Rng) -> bool {
        if self.standing_on(track).is_none() || !rng.random_bool(HOP_DOWN_CHANCE) {
            return false;
        }
        self.leave_perch();
        true
    }

    /// Desce da janela para o lado em que está virado.
    pub(super) fn leave_perch(&mut self) {
        let window = self.perched_on();
        self.start_jump((self.dir * 120.0, 350.0), window);
    }

    /// Parado no chão, às vezes pula para uma janela ao alcance.
    pub(super) fn maybe_jump_up(&mut self, def: &BuddyDef, track: &Track, rng: &mut impl Rng) -> bool {
        if self.leaving() || self.perch.is_some() || def.climb.chance <= 0.0 {
            return false;
        }
        let reachable: Vec<Surface> = self
            .ledges
            .iter()
            .filter_map(|&l| self.surface(track, l))
            .filter(|s| s.v <= def.climb.jump && s.v + JUMP_MARGIN <= track.ceiling())
            .filter(|s| s.min - MAX_REACH <= self.along && self.along <= s.max + MAX_REACH)
            .collect();
        if reachable.is_empty() || !rng.random_bool(def.climb.chance.into()) {
            return false;
        }
        let s = reachable[rng.random_range(0..reachable.len())];
        let low = s.min.max(self.along - MAX_REACH);
        let high = s.max.min(self.along + MAX_REACH);
        let target = rng.random_range(low..=high);
        let up = (2.0 * GRAVITY * (s.v + JUMP_MARGIN)).sqrt();
        let secs = up / GRAVITY + (2.0 * JUMP_MARGIN / GRAVITY).sqrt();
        let across = (target - self.along) / secs;
        if across.abs() > 1.0 {
            self.dir = across.signum();
        }
        self.start_jump((across, up), None);
        true
    }

    /// Descendo de `from` até `self.height`: a borda mais alta que ele cruzou.
    /// Sem nenhuma, o chão (0).
    pub(super) fn landing(&self, track: &Track, from: f32) -> (f32, Option<Perch>) {
        self.ledges
            .iter()
            .filter(|l| Some(l.window) != self.skip_window)
            .filter_map(|&l| self.surface(track, l))
            .filter(|s| s.v <= from && s.v >= self.height && s.holds(self.along))
            .max_by(|a, b| a.v.total_cmp(&b.v))
            .map_or((0.0, None), |s| (s.v, Some(Perch::on(&s.ledge))))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::buddy::Rect;
    use crate::buddy::tests::{AREA, def};
    use rand::SeedableRng;
    use rand::rngs::StdRng;

    fn ledge(left: f32, top: f32, right: f32) -> Ledge {
        Ledge { window: 7, origin: [left, top], left, right }
    }

    /// Buddy caindo sobre uma janela em y=600 (o chão é y=1040).
    fn perched(d: &BuddyDef, rng: &mut StdRng) -> Buddy {
        let mut b = Buddy::spawn(0, d, AREA, None, rng);
        b.set_ledges(d, &[ledge(400.0, 600.0, 900.0)]);
        (b.along, b.height) = (600.0, 800.0);
        b.state = State::Flying { vel: (0.0, 0.0), bounces: 0 };
        for _ in 0..600 {
            if b.on_ground() {
                break;
            }
            b.update(1.0 / 120.0, d, rng);
        }
        b
    }

    fn feet(b: &Buddy, d: &BuddyDef) -> f32 {
        let s = b.sprite(d, (128, 16));
        s.pos[1] + s.size[1]
    }

    fn land(b: &mut Buddy, d: &BuddyDef, rng: &mut StdRng) {
        for _ in 0..1000 {
            if b.on_ground() {
                return;
            }
            b.update(1.0 / 120.0, d, rng);
        }
        panic!("não pousou");
    }

    #[test]
    fn falls_onto_a_window_and_stays_on_it() {
        let d = def("bottom");
        let mut rng = StdRng::seed_from_u64(1);
        let mut b = perched(&d, &mut rng);
        assert_eq!(feet(&b, &d), 600.0);
        for _ in 0..20_000 {
            b.update(0.03, &d, &mut rng);
            if b.perch.is_none() {
                break; // pulou para fora
            }
            assert!((400.0 - 16.0..=900.0 - 16.0).contains(&b.along), "{}", b.along);
        }
        // Sai uma hora, e aí vai até o chão sem voltar para a mesma janela.
        land(&mut b, &d, &mut rng);
        assert_eq!(feet(&b, &d), 1040.0);
    }

    #[test]
    fn falls_when_the_window_moves_closes_or_is_covered() {
        let d = def("bottom");
        let mut rng = StdRng::seed_from_u64(2);
        for now in
            [vec![], vec![ledge(410.0, 600.0, 910.0)], vec![Ledge { right: 500.0, ..ledge(400.0, 600.0, 900.0) }]]
        {
            let mut b = perched(&d, &mut rng);
            b.set_ledges(&d, &now);
            assert!(!b.on_ground() && b.perch.is_none(), "{now:?}");
        }
        let mut b = perched(&d, &mut rng);
        b.set_ledges(&d, &[ledge(400.0, 600.0, 900.0)]);
        assert!(b.on_ground() && b.perch.is_some());
    }

    #[test]
    fn rides_a_dragged_window_until_it_leaves_the_monitor() {
        let d = def("bottom");
        let mut rng = StdRng::seed_from_u64(5);
        let mut b = perched(&d, &mut rng);
        let u = b.along;
        b.carry([50.0, -30.0], [450.0, 570.0]);
        b.set_ledges(&d, &[ledge(450.0, 570.0, 950.0)]);
        assert!(b.on_ground() && b.perched_on() == Some(7));
        assert_eq!((b.along, feet(&b, &d)), (u + 50.0, 570.0));
        // Contra a lateral do monitor: desliza enquanto há janela embaixo.
        b.carry([-900.0, 0.0], [-450.0, 570.0]);
        b.set_ledges(&d, &[ledge(-450.0, 570.0, 50.0)]);
        assert!(b.on_ground() && b.along == 0.0);
        // Acabou a janela: cai, sem sair do monitor.
        b.carry([-50.0, 0.0], [-500.0, 570.0]);
        b.set_ledges(&d, &[ledge(-500.0, 570.0, 0.0)]);
        assert!(!b.on_ground() && b.along == 0.0);
        land(&mut b, &d, &mut rng);
        assert_eq!(feet(&b, &d), 1040.0);
    }

    #[test]
    fn jumps_up_to_a_window_in_reach_at_any_scale() {
        let mut d = def("bottom");
        d.climb.chance = 1.0;
        let mut rng = StdRng::seed_from_u64(3);
        for dpi in [1.0, 1.5] {
            let mut b = Buddy::spawn(0, &d, AREA, None, &mut rng);
            b.set_dpi(&d, dpi);
            b.along = 100.0;
            b.set_ledges(&d, &[ledge(300.0, 700.0, 800.0)]);
            b.state = State::Idle { secs: 0.0 };
            b.update(0.001, &d, &mut rng);
            assert!(!b.on_ground(), "{dpi}");
            land(&mut b, &d, &mut rng);
            assert_eq!(feet(&b, &d), 700.0, "{dpi}");
        }
    }

    #[test]
    fn only_floor_buddies_climb_and_only_within_their_monitor() {
        let mut rng = StdRng::seed_from_u64(4);
        let top = def("top");
        let b = Buddy::spawn(0, &top, AREA, None, &mut rng);
        assert!(b.surface(&Track::new(&top, AREA), ledge(400.0, 600.0, 900.0)).is_none());

        let d = def("bottom");
        let right = Rect { left: 1920.0, right: 3840.0, ..AREA };
        let b = Buddy::spawn(0, &d, right, None, &mut rng);
        let track = Track::new(&d, right);
        assert!(b.surface(&track, ledge(400.0, 600.0, 900.0)).is_none());
        // Colada no topo não cabe ninguém em cima.
        assert!(b.surface(&track, ledge(2000.0, 4.0, 2500.0)).is_none());
    }
}
