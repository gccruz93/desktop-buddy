//! Comportamentos além de andar: liga os buddies ao mouse e uns aos outros, e
//! cuida dos coraçõezinhos e da bolinha. (As janelas chegam a eles pelo
//! `App`.) A lógica de cada um fica em `buddy/`; cada função pode ser desligada
//! em `behaviors` ou `extras` no `config.json`.

use rand::Rng;

use crate::art::Icon;
use crate::buddy::Buddy;
use crate::buddy::friends::{Bonds, Game, Outcome, Playmate};
use crate::buddy::toys::{Edge, Player, Toys};
use crate::config::{Anchor, BehaviorsConfig, BuddyKind};
use crate::decor::{ICON_SCALE, head_on_screen, up};
use crate::scene::Instance;

/// Duração do coração parado, em segundos (animado, dura pelo menos a animação),
/// e quanto ele sobe (pixels a 100%).
const HEART_SECS: f32 = 1.2;
const HEART_RISE: f32 = 26.0;

struct Heart {
    /// Centro inicial, em pixels da tela.
    at: [f32; 2],
    /// Direção em que sobe (para longe da borda do buddy).
    up: [f32; 2],
    scale: f32,
    age: f32,
}

impl Heart {
    /// Em cima da cabeça, que está em `head` na tela, deslocado `shift` pixels
    /// na direção do centro do outro (para o coração de um encontro).
    fn above(head: [f32; 2], anchor: Anchor, scale: f32, shift: [f32; 2]) -> Self {
        let up = up(anchor);
        let clear = Icon::Heart.overhang().map(|c| c * ICON_SCALE);
        let at = std::array::from_fn(|i| head[i] + up[i] * (8.0 + clear[i]) * scale + shift[i]);
        Self { at, up, scale, age: 0.0 }
    }

    fn over(a: &Actor) -> Self {
        let sprite = a.buddy.sprite(&a.kind.def, a.kind.sheet.dimensions());
        Self::above(head_on_screen(a.kind, &sprite, a.buddy.head(&a.kind.def)), a.kind.def.anchor, a.dpi, [0.0, 0.0])
    }

    /// No meio dos dois, na altura do primeiro.
    fn between(a: &Actor, b: &Actor) -> Self {
        let sa = a.buddy.sprite(&a.kind.def, a.kind.sheet.dimensions());
        let sb = b.buddy.sprite(&b.kind.def, b.kind.sheet.dimensions());
        let half = std::array::from_fn(|i| (sb.pos[i] + sb.size[i] * 0.5 - sa.pos[i] - sa.size[i] * 0.5) * 0.5);
        Self::above(head_on_screen(a.kind, &sa, a.buddy.head(&a.kind.def)), a.kind.def.anchor, a.dpi, half)
    }

    fn instance(&self) -> Instance {
        let (secs, scale) = (Self::secs(), ICON_SCALE * self.scale);
        let t = self.age / secs;
        let center = std::array::from_fn(|i| self.at[i] + self.up[i] * HEART_RISE * self.scale * t);
        // Some só no fim.
        let alpha = ((secs - self.age) / 0.48).clamp(0.0, 1.0);
        Icon::Heart.once(self.age, center, scale, alpha)
    }

    fn secs() -> f32 {
        Icon::Heart.secs(HEART_SECS)
    }
}

/// Um buddy vivo, com o seu tipo e a escala do monitor dele.
pub struct Actor<'a> {
    /// Não muda enquanto ele vive.
    pub id: u64,
    pub buddy: &'a mut Buddy,
    pub kind: &'a BuddyKind,
    pub dpi: f32,
}

#[derive(Default)]
pub struct Behaviors {
    last_cursor: Option<[f32; 2]>,
    hearts: Vec<Heart>,
    bonds: Bonds,
    games: Vec<Game>,
    pub toys: Toys,
}

fn players<'a>(actors: &'a mut [Actor]) -> Vec<Player<'a>> {
    actors.iter_mut().map(|a| Player { buddy: a.buddy, def: &a.kind.def, dpi: a.dpi }).collect()
}

impl Behaviors {
    /// Um passo, depois de os buddies se moverem. `friends` = amigos brincam.
    pub fn tick(
        &mut self,
        config: &BehaviorsConfig,
        friends: bool,
        dt: f32,
        cursor: Option<[f32; 2]>,
        actors: &mut [Actor],
        rng: &mut impl Rng,
    ) {
        for heart in &mut self.hearts {
            heart.age += dt;
        }
        self.hearts.retain(|h| h.age < Heart::secs());

        let previous = std::mem::replace(&mut self.last_cursor, cursor);
        let travel = match (previous, cursor) {
            (Some(a), Some(b)) => (b[0] - a[0]).hypot(b[1] - a[1]),
            _ => 0.0,
        };
        if let Some(c) = cursor {
            let speed = if dt > 0.0 { travel / dt } else { 0.0 };
            for a in actors.iter_mut() {
                let def = &a.kind.def;
                if config.petting && a.buddy.pet(a.buddy.hit(def, &a.kind.sheet, c), travel) {
                    self.hearts.push(Heart::over(a));
                }
                if config.cursor {
                    a.buddy.maybe_attack(def, c, rng);
                    a.buddy.react(def, c, speed);
                }
            }
        }

        if config.social {
            for i in 1..actors.len() {
                let (before, rest) = actors.split_at_mut(i);
                let a = &mut rest[0];
                for b in before {
                    if a.buddy.meet(&a.kind.def, b.buddy, &b.kind.def, rng) {
                        self.hearts.push(Heart::between(a, b));
                        if self.bonds.greeted(a.buddy.kind, b.buddy.kind) && friends && self.toys.is_empty() {
                            self.games.extend(Game::start([a.id, b.id], rng));
                        }
                    }
                }
            }
        }

        if !friends || !self.toys.is_empty() {
            self.games.clear(); // a bolinha é mais interessante
        }
        self.play_games(dt, actors, rng);
        if !self.toys.is_empty() {
            self.toys.tick(dt, &mut players(actors), rng);
        }
    }

    fn play_games(&mut self, dt: f32, actors: &mut [Actor], rng: &mut impl Rng) {
        let Self { games, hearts, .. } = self;
        games.retain_mut(|game| {
            let find = |id: u64| actors.iter().position(|a| a.id == id);
            let [Some(i), Some(j)] = game.players.map(find) else { return false };
            let Ok([a, b]) = actors.get_disjoint_mut([i, j]) else { return false };
            let outcome = game.tick(
                dt,
                &mut Playmate { buddy: a.buddy, def: &a.kind.def },
                &mut Playmate { buddy: b.buddy, def: &b.kind.def },
                rng,
            );
            match outcome {
                Outcome::Playing => return true,
                Outcome::Over => {}
                Outcome::Won(winner) => hearts.push(Heart::over(if winner == 0 { a } else { b })),
                Outcome::Found => hearts.push(Heart::between(a, b)),
            }
            false
        });
    }

    pub fn throw_ball(&mut self, actors: &mut [Actor], fallback: Edge, rng: &mut impl Rng) {
        self.toys.throw_ball(&players(actors), fallback, rng);
    }

    /// Algo mudou de repente (monitores, volta de pausa, recarga): esquece o
    /// mouse, os corações e as brincadeiras. A bolinha fica.
    pub fn refresh(&mut self) {
        self.last_cursor = None;
        self.hearts.clear();
        self.games.clear();
    }

    /// Os tipos de buddy são outros: as amizades recomeçam.
    pub fn forget_friends(&mut self) {
        self.bonds = Bonds::default();
    }

    pub fn hearts(&self) -> impl Iterator<Item = Instance> {
        self.hearts.iter().map(Heart::instance)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn heart_rises_away_from_the_edge_and_fades() {
        for (anchor, axis, sign) in
            [(Anchor::Bottom, 1, -1.0), (Anchor::Top, 1, 1.0), (Anchor::Left, 0, 1.0), (Anchor::Right, 0, -1.0)]
        {
            let mut heart = Heart::above([100.0, 100.0], anchor, 1.0, [0.0, 0.0]);
            let start = heart.instance();
            heart.age = HEART_SECS * 0.9;
            let end = heart.instance();
            assert!((end.pos[axis] - start.pos[axis]) * sign > 0.0, "{anchor:?}");
            assert_eq!(start.alpha, 1.0);
            assert!(end.alpha < 0.5);
        }
    }
}
