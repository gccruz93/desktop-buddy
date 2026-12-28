//! Bolinha: cai na borda de alguém, com a mesma gravidade dele, e quem anda
//! nela vai atrás.

use rand::Rng;

use super::{
    Buddy, GRAVITY, MAX_THROW_SPEED, Rect, State, Track, WALL_BOUNCE, random_dir, social::HOP_SECS, to_logical,
    zoom_for,
};
use crate::art::Icon;
use crate::config::{Anchor, BuddyDef};
use crate::decor::ICON_SCALE;
use crate::scene::Instance;
use crate::sound::Sound;

/// Correndo atrás de algo: quanto mais rápido que andando.
const CHASE_HURRY: f32 = 1.8;
/// Quanto a bolinha quica, e quão rápido para de rolar.
const BOUNCE: f32 = 0.65;
const ROLL_DRAG: f32 = 0.7;
/// Altura máxima de onde ela cai, em pixels lógicos.
const DROP_HEIGHT: f32 = 500.0;
/// Chance de enjoar da bolinha a cada chute, e por quanto tempo.
const BORED_CHANCE: f64 = 0.3;
const BORED_SECS: std::ops::RangeInclusive<f32> = 15.0..=40.0;
/// Devagar assim, em pixels/s, já conta como parado.
const REST_SPEED: f32 = 8.0;
/// Batida mais fraca que isto não quica.
const REST_BOUNCE: f32 = 150.0;

/// Um objeto solto numa borda, em coordenadas da pista (ver [`Track`]).
struct Body {
    anchor: Anchor,
    screen: Rect,
    zoom: f32,
    pad: f32,
    /// Lado do quadrado que ele ocupa, em pixels lógicos.
    side: f32,
    u: f32,
    v: f32,
    vel: (f32, f32),
    angle: f32,
}

/// Uma borda de um monitor, onde algo pode cair.
#[derive(Clone, Copy)]
pub struct Edge {
    pub anchor: Anchor,
    pub area: Rect,
    pub dpi: f32,
    pub pad: f32,
}

impl Body {
    fn new(icon: Icon, edge: Edge) -> Self {
        let [w, h] = icon.size();
        Self {
            anchor: edge.anchor,
            screen: edge.area,
            zoom: zoom_for(ICON_SCALE, edge.dpi),
            pad: edge.pad.round(),
            side: w.max(h) * ICON_SCALE,
            u: 0.0,
            v: 0.0,
            vel: (0.0, 0.0),
            angle: 0.0,
        }
    }

    fn track(&self) -> Track {
        let area = to_logical(self.screen, self.zoom);
        Track { anchor: self.anchor, area, pad: self.pad, w: self.side, h: self.side }
    }

    /// Põe com o meio em `u` (pixels da tela ao longo da borda), lá no alto.
    fn drop_at(&mut self, u: f32) {
        let track = self.track();
        self.u = (u / self.zoom - self.side / 2.0).clamp(0.0, track.len());
        self.v = track.ceiling().min(DROP_HEIGHT);
    }

    /// Meio dele ao longo da borda, em pixels da tela.
    fn center(&self) -> f32 {
        (self.u + self.side / 2.0) * self.zoom
    }

    fn on_floor(&self) -> bool {
        self.v <= 0.0 && self.vel.1 == 0.0
    }

    /// Um passo da física.
    fn step(&mut self, dt: f32) {
        let track = self.track();
        let (mut vu, mut vv) = self.vel;
        if self.on_floor() {
            vu *= (-ROLL_DRAG * dt).exp();
            if vu.abs() < REST_SPEED {
                vu = 0.0;
            }
        } else {
            vv -= GRAVITY * dt;
        }
        self.u += vu * dt;
        self.v += vv * dt;
        if self.u < 0.0 || self.u > track.len() {
            self.u = self.u.clamp(0.0, track.len());
            vu = -vu * WALL_BOUNCE;
        }
        if self.v > track.ceiling() {
            self.v = track.ceiling();
            vv = -vv.abs() * WALL_BOUNCE;
        }
        if self.v <= 0.0 && vv < 0.0 {
            self.v = 0.0;
            vv = if vv > -REST_BOUNCE { 0.0 } else { -vv * BOUNCE };
        }
        // Rola sem escorregar; no teto e na direita, o chão está do outro lado.
        let sense = if matches!(self.anchor, Anchor::Bottom | Anchor::Left) { 1.0 } else { -1.0 };
        self.angle = super::wrap_angle(self.angle + sense * vu * dt / (self.side / 2.0));
        self.vel = (vu, vv);
    }

    /// Passa para outra área (o monitor mudou), no mesmo lugar proporcional.
    fn relocate(&mut self, area: Rect, dpi: f32) {
        let old = self.track().len();
        let ratio = if old > 0.0 { self.u / old } else { 0.5 };
        (self.screen, self.zoom) = (area, zoom_for(ICON_SCALE, dpi));
        let track = self.track();
        self.u = ratio * track.len();
        self.v = self.v.min(track.ceiling());
    }

    fn sprite(&self, icon: Icon, alpha: f32) -> Instance {
        let track = self.track();
        let (_, turns) = track.quad();
        let corner = track.track_to_screen(self.u, self.v);
        // Encosta o desenho na borda, mesmo que ele não seja quadrado.
        let [w, h] = icon.size().map(|c| c * ICON_SCALE);
        let (gap, size) = ((self.side - h) / 2.0, if turns % 2 == 0 { [w, h] } else { [h, w] });
        let down = crate::decor::up(self.anchor).map(|c| -c * gap);
        let pos = std::array::from_fn(|i| ((corner[i] + (self.side - size[i]) / 2.0 + down[i]) * self.zoom).round());
        let size = size.map(|c| (c * self.zoom).round());
        Instance { pos, size, uv: icon.uv(), turns, flip: 0, angle: 0.0, alpha }
    }
}

struct Ball {
    body: Body,
    /// Na mão do usuário: o centro dela, em pixels da tela.
    held: Option<[f32; 2]>,
    /// Espera até poder ser chutada de novo.
    kick_wait: f32,
}

/// Como está quem foi atrás de algo.
#[derive(Debug, PartialEq)]
enum Chase {
    /// Não pode ou não quer ir.
    No,
    Coming,
    There,
}

impl Buddy {
    /// Corre até `body`, se estiver livre e na mesma borda.
    fn chase(&mut self, def: &BuddyDef, body: &Body) -> Chase {
        let free = matches!(self.state, State::Walking { .. } | State::Idle { .. }) && !self.rooted;
        let fleeing = self.hurry > CHASE_HURRY;
        if !free || fleeing || self.leaving() || def.speed <= 0.0 || !self.shares_edge(def, body) {
            return Chase::No;
        }
        let track = Track::new(def, self.area);
        let away = body.center() / self.zoom - (self.along + track.w / 2.0);
        let toward = if away < 0.0 { -1.0 } else { 1.0 };
        if self.perch.is_some() {
            self.dir = toward;
            self.leave_perch();
            return Chase::Coming;
        }
        if away.abs() <= (track.w + body.side * body.zoom / self.zoom) * 0.4 {
            self.dir = toward;
            return Chase::There;
        }
        self.dir = toward;
        self.keep_walking(0.3); // renovado a cada quadro
        self.hurry = CHASE_HURRY;
        Chase::Coming
    }

    fn shares_edge(&self, def: &BuddyDef, body: &Body) -> bool {
        def.anchor == body.anchor && self.screen == body.screen
    }

    /// A borda em que ele anda, para algo cair nela.
    fn edge(&self, def: &BuddyDef, dpi: f32) -> Edge {
        Edge { anchor: def.anchor, area: self.screen, dpi, pad: def.padding }
    }
}

/// Um buddy que pode brincar: ele, a definição e a escala do monitor.
pub struct Player<'a> {
    pub buddy: &'a mut Buddy,
    pub def: &'a BuddyDef,
    pub dpi: f32,
}

#[derive(Default)]
pub struct Toys {
    ball: Option<Ball>,
}

impl Toys {
    pub fn is_empty(&self) -> bool {
        self.ball.is_none()
    }

    pub fn clear_ball(&mut self) {
        self.ball = None;
    }

    /// Joga a bolinha (a mesma, se já houver uma) na borda de alguém, de
    /// preferência no chão. Sem ninguém, em `fallback`.
    pub fn throw_ball(&mut self, players: &[Player], fallback: Edge, rng: &mut impl Rng) {
        let floor = players.iter().any(|p| p.def.anchor == Anchor::Bottom);
        let choices: Vec<&Player> = players.iter().filter(|p| !floor || p.def.anchor == Anchor::Bottom).collect();
        let edge = match choices.len() {
            0 => fallback,
            n => {
                let p = choices[rng.random_range(0..n)];
                p.buddy.edge(p.def, p.dpi)
            }
        };
        let mut body = Body::new(Icon::Ball, edge);
        let len = body.track().len();
        body.drop_at(rng.random_range(0.0..=1.0) * len * body.zoom);
        body.vel.0 = random_dir(rng) * rng.random_range(150.0..500.0);
        self.ball = Some(Ball { body, held: None, kick_wait: 0.0 });
    }

    /// Um passo: a bolinha cai e rola, e os buddies vão atrás.
    pub fn tick(&mut self, dt: f32, players: &mut [Player], rng: &mut impl Rng) {
        let Some(ball) = &mut self.ball else { return };
        ball.kick_wait = (ball.kick_wait - dt).max(0.0);
        if ball.held.is_none() {
            ball.body.step(dt);
        }
        for p in players {
            play(p, ball, rng);
        }
    }

    /// Os monitores mudaram: `home` diz a nova área e escala de cada um.
    pub fn relocate(&mut self, home: impl Fn(Rect) -> (Rect, f32)) {
        if let Some(Ball { body, .. }) = &mut self.ball {
            let (area, dpi) = home(body.screen);
            body.relocate(area, dpi);
        }
    }

    pub fn sprites(&self) -> impl Iterator<Item = Instance> {
        self.ball.iter().map(Ball::sprite)
    }

    // ---- a bolinha na mão ----

    pub fn ball_hit(&self, cursor: [f32; 2]) -> bool {
        self.ball.as_ref().is_some_and(|b| {
            let s = b.sprite();
            let [dx, dy]: [f32; 2] = std::array::from_fn(|i| cursor[i] + 0.5 - s.pos[i] - s.size[i] * 0.5);
            dx.hypot(dy) <= s.size[0] * 0.5 + 1.0
        })
    }

    /// Leva a bolinha até o cursor, num monitor de escala `dpi`.
    pub fn hold_ball(&mut self, cursor: [f32; 2], dpi: f32) {
        if let Some(ball) = &mut self.ball {
            ball.held = Some(cursor);
            ball.body.zoom = zoom_for(ICON_SCALE, dpi);
        }
    }

    /// Solta no monitor `area`, com a velocidade do mouse (pixels/s na tela).
    pub fn release_ball(&mut self, area: Rect, dpi: f32, vel: [f32; 2]) {
        let Some(ball) = &mut self.ball else { return };
        let Some(center) = ball.held.take() else { return };
        let body = &mut ball.body;
        (body.screen, body.zoom) = (area, zoom_for(ICON_SCALE, dpi));
        let track = body.track();
        let (u, v) = track.screen_to_track(center.map(|c| c / body.zoom - body.side / 2.0));
        (body.u, body.v) = (u.clamp(0.0, track.len()), v.clamp(0.0, track.ceiling()));
        let vel = vel.map(|c| c / body.zoom);
        let slow = (MAX_THROW_SPEED / vel[0].hypot(vel[1]).max(1.0)).min(1.0);
        body.vel = track.screen_velocity_to_track(vel.map(|c| c * slow));
    }
}

impl Ball {
    fn sprite(&self) -> Instance {
        let sprite = Instance { angle: self.body.angle, ..self.body.sprite(Icon::Ball, 1.0) };
        match self.held {
            Some(c) => Instance { pos: std::array::from_fn(|i| (c[i] - sprite.size[i] * 0.5).round()), ..sprite },
            None => sprite,
        }
    }
}

/// Vai atrás da bolinha e chuta quando alcança, até enjoar. Emburrado, nem vai.
fn play(p: &mut Player, ball: &mut Ball, rng: &mut impl Rng) {
    let bored = p.buddy.mind.play_wait > 0.0 || p.buddy.grumpy();
    if ball.held.is_some() || bored || p.buddy.chase(p.def, &ball.body) != Chase::There {
        return;
    }
    p.buddy.stay(0.3);
    let height = Track::new(p.def, p.buddy.area).h * p.buddy.zoom;
    if ball.kick_wait > 0.0 || ball.body.v * ball.body.zoom > height * 0.6 {
        return;
    }
    ball.body.vel = (p.buddy.dir * rng.random_range(350.0..900.0), rng.random_range(300.0..800.0));
    ball.kick_wait = 0.3;
    p.buddy.mind.hop = HOP_SECS;
    p.buddy.noise(Sound::Kick);
    p.buddy.mind.play_wait = if rng.random_bool(BORED_CHANCE) { rng.random_range(BORED_SECS) } else { 0.4 };
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::buddy::tests::{AREA, def};
    use rand::SeedableRng;
    use rand::rngs::StdRng;

    const DT: f32 = 1.0 / 30.0;
    const ANCHORS: [&str; 4] = ["bottom", "top", "left", "right"];

    fn awake(d: &BuddyDef, rng: &mut StdRng) -> Buddy {
        let mut b = Buddy::spawn(0, d, AREA, None, rng);
        b.show_now();
        b.along = 500.0;
        b.state = State::Idle { secs: 9.0 };
        b
    }

    /// Um quadro inteiro, como no app.
    fn frame(toys: &mut Toys, d: &BuddyDef, b: &mut Buddy, rng: &mut StdRng) {
        b.update(DT, d, rng);
        toys.tick(DT, &mut [Player { buddy: b, def: d, dpi: 1.0 }], rng);
    }

    #[test]
    fn a_sleeping_buddy_ignores_the_ball() {
        let mut rng = StdRng::seed_from_u64(3);
        let d = def("bottom");
        let mut b = awake(&d, &mut rng);
        b.state = State::Sleeping { secs: 999.0 };
        let mut toys = Toys::default();
        let edge = b.edge(&d, 1.0);
        toys.throw_ball(&[], edge, &mut rng);
        for _ in 0..600 {
            frame(&mut toys, &d, &mut b, &mut rng);
            assert_eq!(toys.ball.as_ref().unwrap().kick_wait, 0.0);
        }
        assert!(matches!(b.state, State::Sleeping { .. }));
    }

    #[test]
    fn the_ball_is_kicked_stays_in_the_track_and_stops() {
        let mut rng = StdRng::seed_from_u64(4);
        let fallback = Edge { anchor: Anchor::Bottom, area: AREA, dpi: 1.0, pad: 0.0 };
        for anchor in ANCHORS {
            let d = def(anchor);
            let mut b = awake(&d, &mut rng);
            let mut toys = Toys::default();
            toys.throw_ball(&[Player { buddy: &mut b, def: &d, dpi: 1.0 }], fallback, &mut rng);
            let mut kicked = false;
            for _ in 0..3000 {
                frame(&mut toys, &d, &mut b, &mut rng);
                let ball = toys.ball.as_ref().unwrap();
                kicked |= ball.kick_wait > 0.0;
                let track = ball.body.track();
                assert!((0.0..=track.len()).contains(&ball.body.u) && (0.0..=track.ceiling()).contains(&ball.body.v));
            }
            assert!(kicked, "{anchor}");
            // Sozinha, para de vez: a tela deixa de ser redesenhada.
            for _ in 0..600 {
                toys.tick(DT, &mut [], &mut rng);
            }
            let still = toys.ball.as_ref().unwrap().sprite();
            toys.tick(DT, &mut [], &mut rng);
            assert_eq!(toys.ball.as_ref().unwrap().sprite(), still, "{anchor}");
        }
    }

    #[test]
    fn the_ball_can_be_picked_up_and_thrown() {
        let mut rng = StdRng::seed_from_u64(5);
        let edge = Edge { anchor: Anchor::Bottom, area: AREA, dpi: 1.0, pad: 0.0 };
        let mut toys = Toys::default();
        assert!(!toys.ball_hit([0.0, 0.0]));
        toys.throw_ball(&[], edge, &mut rng);
        toys.hold_ball([600.0, 400.0], 1.0);
        toys.tick(DT, &mut [], &mut rng); // na mão não cai
        assert!(toys.ball_hit([600.0, 400.0]) && !toys.ball_hit([630.0, 400.0]));
        toys.release_ball(AREA, 1.0, [500.0, -500.0]);
        assert!(toys.ball_hit([600.0, 400.0]));
        toys.tick(DT, &mut [], &mut rng);
        assert!(!toys.ball.as_ref().unwrap().body.on_floor());
        assert!(toys.ball_hit([616.0, 386.0])); // foi para cima e para a direita
    }

    #[test]
    fn toys_follow_their_monitor() {
        let mut rng = StdRng::seed_from_u64(6);
        let mut toys = Toys::default();
        toys.throw_ball(&[], Edge { anchor: Anchor::Bottom, area: AREA, dpi: 1.0, pad: 0.0 }, &mut rng);
        let small = Rect { left: -800.0, top: 0.0, right: 0.0, bottom: 300.0 };
        toys.relocate(|_| (small, 2.0));
        let s = toys.sprites().next().unwrap();
        assert!(s.pos[0] >= small.left && s.pos[0] + s.size[0] <= small.right);
        assert!(s.pos[1] >= small.top && s.pos[1] + s.size[1] <= small.bottom);
    }
}
