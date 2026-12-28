//! Amizades: tipos que se cumprimentam muito viram amigos, e daí em diante um
//! encontro às vezes acaba num passeio juntos, numa corrida ou num
//! esconde-esconde.
//!
//! A amizade é entre tipos (a Nina e o Blob), e não entre um buddy e outro:
//! cada um fica poucos minutos na tela. Vale até o app fechar.

use std::collections::HashMap;

use rand::Rng;

use super::{Buddy, State, Track};
use crate::art::Icon;
use crate::config::BuddyDef;
use crate::sound::Sound;

/// Cumprimentos até virarem amigos.
const FRIENDS_AFTER: u32 = 3;
/// Chance de brincarem ao se encontrar.
const PLAY_CHANCE: f64 = 0.8;
/// Nenhuma brincadeira passa disto, em segundos.
const MAX_SECS: f32 = 30.0;
/// Corrida: quanto mais rápido que andando, e a distância (pixels da tela).
const RACE_HURRY: f32 = 2.2;
const RACE_LENGTH: std::ops::RangeInclusive<f32> = 250.0..=1100.0;
/// A sorte de cada corredor muda com este intervalo.
const LUCK_SECS: f32 = 0.5;
/// Esconde-esconde: a corrida até o esconderijo, e a contagem de quem procura
/// depois dela.
const HIDE_HURRY: f32 = 1.8;
const HIDE_SECS: f32 = 2.5;
const COUNT_SECS: f32 = 1.5;
/// Distância que mantém das pontas da pista (pixels da tela), onde ele viraria.
const MARGIN: f32 = 6.0;

/// Quantas vezes cada par de tipos já se cumprimentou.
#[derive(Default)]
pub struct Bonds(HashMap<(usize, usize), u32>);

impl Bonds {
    /// Mais um cumprimento. `true` se já são amigos.
    pub fn greeted(&mut self, a: usize, b: usize) -> bool {
        let times = self.0.entry((a.min(b), a.max(b))).or_default();
        *times += 1;
        *times > FRIENDS_AFTER
    }
}

/// Um dos que brincam.
pub struct Playmate<'a> {
    pub buddy: &'a mut Buddy,
    pub def: &'a BuddyDef,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Kind {
    /// Lado a lado; `secs` = quanto ainda passeiam.
    Stroll { secs: f32 },
    /// Até `finish` (pixels da tela), sorteado quando largam.
    Race { finish: Option<(f32, f32)>, luck: [f32; 2], luck_secs: f32 },
    /// O primeiro se esconde, o segundo procura; `secs` desde a largada.
    Hide { secs: f32, dir: f32 },
}

/// Como ficou a brincadeira depois de um passo.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Outcome {
    Playing,
    /// Interrompida, ou só acabou.
    Over,
    /// Corrida: quem venceu (0 ou 1).
    Won(usize),
    /// O escondido foi achado.
    Found,
}

/// Uma brincadeira de dois buddies, identificados por quem chama.
pub struct Game {
    pub players: [u64; 2],
    kind: Kind,
    age: f32,
}

impl Buddy {
    /// Meio dele ao longo da borda, em pixels da tela.
    fn middle(&self, def: &BuddyDef) -> f32 {
        (self.along + Track::new(def, self.area).w / 2.0) * self.zoom
    }

    fn width(&self, def: &BuddyDef) -> f32 {
        Track::new(def, self.area).w * self.zoom
    }

    /// Até onde o meio dele vai para cada lado, com uma folga.
    fn reach(&self, def: &BuddyDef) -> (f32, f32) {
        let track = Track::new(def, self.area);
        let (min, max) = self.walk_bounds(&track);
        let middle = |along: f32| (along + track.w / 2.0) * self.zoom;
        (middle(min) + MARGIN, middle(max) - MARGIN)
    }

    /// Andando no seu passo, em pixels da tela por segundo.
    fn cruise(&self, def: &BuddyDef) -> f32 {
        def.speed * self.pace() * self.zoom
    }

    /// Anda para `dir` a `speed` pixels da tela por segundo.
    fn stride(&mut self, def: &BuddyDef, dir: f32, speed: f32) {
        self.keep_walking(0.3);
        self.dir = dir;
        self.hurry = speed / self.cruise(def);
    }

    fn can_play(&self, def: &BuddyDef) -> bool {
        let free = matches!(self.state, State::Walking { .. } | State::Idle { .. } | State::Greeting { .. });
        free && !self.leaving() && !self.grumpy() && !self.rooted && def.speed > 0.0
    }
}

impl Game {
    /// Dois amigos acabaram de se cumprimentar: brincam?
    pub fn start(players: [u64; 2], rng: &mut impl Rng) -> Option<Self> {
        if !rng.random_bool(PLAY_CHANCE) {
            return None;
        }
        let kind = match rng.random_range(0..4) {
            0 => Kind::Race { finish: None, luck: [1.0; 2], luck_secs: 0.0 },
            1 => Kind::Hide { secs: 0.0, dir: 0.0 },
            _ => Kind::Stroll { secs: rng.random_range(8.0..18.0) },
        };
        Some(Self { players, kind, age: 0.0 })
    }

    /// Um passo, depois de os dois se moverem.
    pub fn tick(&mut self, dt: f32, a: &mut Playmate, b: &mut Playmate, rng: &mut impl Rng) -> Outcome {
        self.age += dt;
        let together = a.def.anchor == b.def.anchor
            && a.buddy.screen == b.buddy.screen
            && (a.buddy.height - b.buddy.height).abs() <= 1.0;
        if self.age > MAX_SECS || !together || !a.buddy.can_play(a.def) || !b.buddy.can_play(b.def) {
            return Outcome::Over;
        }
        // Reconhecida pelo buddy: enquanto isso ele não se distrai.
        (a.buddy.mind.playing, b.buddy.mind.playing) = (0.3, 0.3);
        // Ainda se cumprimentando, ou parou para um carinho.
        if [&a.buddy, &b.buddy].iter().any(|p| matches!(p.state, State::Greeting { .. })) {
            return Outcome::Playing;
        }
        match &mut self.kind {
            Kind::Stroll { secs } => {
                *secs -= dt;
                if *secs <= 0.0 {
                    return Outcome::Over;
                }
                stroll(a, b);
                Outcome::Playing
            }
            Kind::Race { finish, luck, luck_secs } => {
                *luck_secs -= dt;
                if *luck_secs <= 0.0 {
                    *luck_secs = LUCK_SECS;
                    *luck = std::array::from_fn(|_| rng.random_range(0.8..1.2));
                }
                race(finish, *luck, a, b, rng)
            }
            Kind::Hide { secs, dir } => {
                *secs += dt;
                hide_and_seek(*secs, dir, a, b)
            }
        }
    }
}

/// `a` vai na frente, no passo do mais lento, e `b` acompanha do lado em que
/// está.
fn stroll(a: &mut Playmate, b: &mut Playmate) {
    let speed = a.buddy.cruise(a.def).min(b.buddy.cruise(b.def));
    let (here, there) = (a.buddy.middle(a.def), b.buddy.middle(b.def));
    let gap = (a.buddy.width(a.def) + b.buddy.width(b.def)) * 0.4;
    let dir = a.buddy.dir;
    a.buddy.stride(a.def, dir, speed);
    let (min, max) = b.buddy.reach(b.def);
    let target = (here + if there < here { -gap } else { gap }).clamp(min, max.max(min));
    let catch_up = speed + 2.0 * (target - there) * dir;
    // Perto da ponta não há para onde ir: espera o outro voltar.
    let blocked = if dir > 0.0 { there >= max } else { there <= min };
    b.buddy.stride(b.def, dir, if blocked { 0.0 } else { catch_up.clamp(0.0, speed * 2.2) });
}

fn race(
    finish: &mut Option<(f32, f32)>,
    luck: [f32; 2],
    a: &mut Playmate,
    b: &mut Playmate,
    rng: &mut impl Rng,
) -> Outcome {
    let at = [a.buddy.middle(a.def), b.buddy.middle(b.def)];
    let (dir, line) = match *finish {
        Some(f) => f,
        None => {
            // Para o lado com mais espaço, até onde os dois alcançam.
            let (ra, rb) = (a.buddy.reach(a.def), b.buddy.reach(b.def));
            let (min, max) = (ra.0.max(rb.0), ra.1.min(rb.1));
            let (left, right) = (at[0].min(at[1]) - min, max - at[0].max(at[1]));
            let (dir, room) = if left > right { (-1.0, left) } else { (1.0, right) };
            if room < *RACE_LENGTH.start() {
                return Outcome::Over;
            }
            let length = rng.random_range(RACE_LENGTH).min(room);
            let lead = if dir > 0.0 { at[0].max(at[1]) } else { at[0].min(at[1]) };
            *finish.insert((dir, lead + dir * length))
        }
    };
    let past = at.map(|p| (p - line) * dir);
    if past[0] >= 0.0 || past[1] >= 0.0 {
        let winner = usize::from(past[1] > past[0]);
        let (first, second) = if winner == 0 { (&mut *a.buddy, &mut *b.buddy) } else { (&mut *b.buddy, &mut *a.buddy) };
        first.celebrate(1.4);
        first.noise(Sound::Greet);
        second.stay(1.0);
        return Outcome::Won(winner);
    }
    let speed = (a.buddy.cruise(a.def) + b.buddy.cruise(b.def)) / 2.0 * RACE_HURRY;
    a.buddy.stride(a.def, dir, speed * luck[0]);
    b.buddy.stride(b.def, dir, speed * luck[1]);
    Outcome::Playing
}

fn hide_and_seek(secs: f32, dir: &mut f32, hider: &mut Playmate, seeker: &mut Playmate) -> Outcome {
    let (here, (min, max)) = (hider.buddy.middle(hider.def), hider.buddy.reach(hider.def));
    let there = seeker.buddy.middle(seeker.def);
    if *dir == 0.0 {
        if max - min < *RACE_LENGTH.start() {
            return Outcome::Over;
        }
        *dir = if here - min > max - here { -1.0 } else { 1.0 };
        seeker.buddy.dir = -*dir; // de costas, contando
        seeker.buddy.cue(Icon::Question);
    }
    let near = (hider.buddy.width(hider.def) + seeker.buddy.width(seeker.def)) * 0.4;
    let at_end = if *dir > 0.0 { here >= max } else { here <= min };
    if secs < HIDE_SECS && !at_end {
        let speed = hider.buddy.cruise(hider.def) * HIDE_HURRY;
        hider.buddy.stride(hider.def, *dir, speed);
    } else {
        hider.buddy.stay(0.3);
    }
    if secs >= HIDE_SECS {
        hider.buddy.mind.hidden = 0.3;
    }
    if secs < HIDE_SECS + COUNT_SECS {
        seeker.buddy.stay(0.3);
        return Outcome::Playing;
    }
    let away = here - there;
    if away.abs() > near {
        let speed = seeker.buddy.cruise(seeker.def);
        seeker.buddy.stride(seeker.def, away.signum(), speed);
        return Outcome::Playing;
    }
    hider.buddy.mind.hidden = 0.0;
    hider.buddy.cue(Icon::Alert);
    hider.buddy.noise(Sound::Greet);
    hider.buddy.celebrate(1.4);
    seeker.buddy.celebrate(1.4);
    Outcome::Found
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::buddy::tests::{AREA, def};
    use rand::SeedableRng;
    use rand::rngs::StdRng;

    const DT: f32 = 1.0 / 30.0;

    fn pair(d: &BuddyDef, at: [f32; 2], rng: &mut StdRng) -> [Buddy; 2] {
        at.map(|u| {
            let mut b = Buddy::spawn(0, d, AREA, None, rng);
            b.show_now();
            b.along = u;
            b.state = State::Idle { secs: 9.0 };
            b
        })
    }

    fn game(kind: Kind) -> Game {
        Game { players: [1, 2], kind, age: 0.0 }
    }

    /// Um quadro, como no app: eles se movem e depois brincam.
    fn step(g: &mut Game, d: [&BuddyDef; 2], p: &mut [Buddy; 2], rng: &mut StdRng) -> Outcome {
        let [a, b] = p;
        a.update(DT, d[0], rng);
        b.update(DT, d[1], rng);
        g.tick(DT, &mut Playmate { buddy: a, def: d[0] }, &mut Playmate { buddy: b, def: d[1] }, rng)
    }

    #[test]
    fn friendship_takes_a_few_meetings_of_the_same_kinds() {
        let mut bonds = Bonds::default();
        assert!(!bonds.greeted(0, 1) && !bonds.greeted(1, 0) && !bonds.greeted(0, 1));
        assert!(!bonds.greeted(0, 2));
        assert!(bonds.greeted(1, 0));
    }

    #[test]
    fn friends_stroll_side_by_side_even_with_different_speeds_and_corners() {
        let mut rng = StdRng::seed_from_u64(1);
        for anchor in ["bottom", "top", "left", "right"] {
            let (slow, mut fast) = (def(anchor), def(anchor));
            fast.speed = 170.0;
            for d in [[&slow, &fast], [&fast, &slow]] {
                let mut p = pair(d[0], [900.0, 930.0], &mut rng);
                let mut g = game(Kind::Stroll { secs: 28.0 });
                let (mut frames, mut start) = (0, p[0].along);
                while step(&mut g, d, &mut p, &mut rng) == Outcome::Playing {
                    let gap = (p[0].middle(d[0]) - p[1].middle(d[1])).abs();
                    // Um segundo para se ajeitarem.
                    assert!(frames < 30 || gap < 70.0, "{anchor}: {gap}");
                    start = start.max(p[0].along);
                    frames += 1;
                }
                assert!(frames > 800, "{anchor}: {frames}");
            }
        }
    }

    #[test]
    fn a_race_has_a_winner_who_celebrates() {
        let (d, mut wins) = (def("bottom"), [0, 0]);
        for seed in 0..40 {
            let mut rng = StdRng::seed_from_u64(seed);
            let mut p = pair(&d, [900.0, 905.0], &mut rng);
            let mut g = game(Kind::Race { finish: None, luck: [1.0; 2], luck_secs: 0.0 });
            let winner = loop {
                match step(&mut g, [&d, &d], &mut p, &mut rng) {
                    Outcome::Playing => {}
                    Outcome::Won(i) => break i,
                    other => panic!("{other:?}"),
                }
            };
            assert!(matches!(p[winner].state, State::Greeting { .. }));
            assert!((p[winner].along - 900.0).abs() > 200.0);
            wins[winner] += 1;
        }
        assert!(wins[0] > 5 && wins[1] > 5, "{wins:?}");
    }

    #[test]
    fn the_hider_vanishes_and_is_found() {
        let (d, mut rng) = (def("bottom"), StdRng::seed_from_u64(2));
        let mut p = pair(&d, [300.0, 320.0], &mut rng);
        let mut g = game(Kind::Hide { secs: 0.0, dir: 0.0 });
        let sheet = image::RgbaImage::from_pixel(128, 16, image::Rgba([0, 0, 0, 255]));
        let mut unseen = 0;
        while step(&mut g, [&d, &d], &mut p, &mut rng) == Outcome::Playing {
            let sprite = p[0].sprite(&d, (128, 16));
            if sprite.alpha == 0.0 {
                unseen += 1;
                // Invisível, o mouse também não acha.
                assert!(!p[0].hit(&d, &sheet, [sprite.pos[0] + 5.0, sprite.pos[1] + 5.0]));
            }
        }
        assert!(unseen > 30 && p[0].along > 500.0);
        assert!(g.age < MAX_SECS && matches!(p[1].state, State::Greeting { .. }));
        p[0].update(1.0, &d, &mut rng);
        assert_eq!(p[0].sprite(&d, (128, 16)).alpha, 1.0);
    }

    #[test]
    fn any_interruption_ends_the_game_and_nobody_stays_hidden() {
        let (d, mut rng) = (def("bottom"), StdRng::seed_from_u64(3));
        let mut p = pair(&d, [300.0, 320.0], &mut rng);
        let mut g = game(Kind::Hide { secs: 0.0, dir: 0.0 });
        for _ in 0..105 {
            assert_eq!(step(&mut g, [&d, &d], &mut p, &mut rng), Outcome::Playing);
        }
        assert_eq!(p[0].sprite(&d, (128, 16)).alpha, 0.0);
        p[1].grab(&d, [320.0, 1030.0]);
        assert_eq!(step(&mut g, [&d, &d], &mut p, &mut rng), Outcome::Over);
        for _ in 0..40 {
            p[0].update(DT, &d, &mut rng);
        }
        assert_eq!(p[0].sprite(&d, (128, 16)).alpha, 1.0);
    }
}
