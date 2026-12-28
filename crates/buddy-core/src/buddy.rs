//! Comportamento de um buddy: anda alguns passos, para, anda de novo...
//! De vez em quando dorme, e acorda se for pego ou se o cursor passar nele.
//! Pode ser pego com o mouse, arrastado e arremessado, e tem um tempo de
//! vida: aparece aos poucos, vive um tempo e some aos poucos.
//!
//! ## Coordenadas da borda
//! Cada buddy vive numa borda (a "pista") de um monitor. Em vez de x/y da
//! tela, a lógica usa `u` = distância ao longo da borda e `v` = altura
//! acima dela. Assim andar, cair e quicar funcionam igual nas quatro
//! ancoragens: a "gravidade" sempre puxa `v` para 0 — no chão, no teto ou
//! nas paredes. [`Track`] converte entre os dois sistemas.
//!
//! Os outros comportamentos ficam nos submódulos: subir em janelas
//! (`climb`), reagir ao mouse (`react`), encontrar outros (`social`), correr
//! atrás da bolinha (`toys`), o humor (`mood`) e as amizades (`friends`).

mod climb;
pub mod friends;
mod mood;
mod react;
mod social;
pub mod toys;

use std::f32::consts::{PI, TAU};

use image::RgbaImage;
use rand::Rng;

use crate::art::Icon;
use crate::config::{Act, Anchor, Animation, BuddyDef, Facing, Feet, Head};
use crate::ledges::Ledge;
use crate::scene::Instance;
use crate::sound::Sound;

/// Quanto tempo fica parado entre uma caminhada e outra, em segundos.
const IDLE_SECS: std::ops::RangeInclusive<f32> = 1.0..=4.0;
/// Sem animação de dormir, o `idle` toca neste ritmo (fração do normal).
pub const SLEEP_FALLBACK_RATE: f32 = 0.25;
/// Feliz, às vezes sai andando com um pulinho.
const HAPPY_HOP_CHANCE: f64 = 0.4;
/// Duração do aparecer/sumir, em segundos.
const FADE_SECS: f32 = 0.6;
/// O mesmo, ao se esconder na brincadeira.
const VEIL_SECS: f32 = 0.4;
/// Quanto corre, sumindo, quem foge de vez.
const ESCAPE_SECS: f32 = 1.4;
/// Chance de fazer algo (`attack`, `action`) ao fim de cada pausa.
const ACT_CHANCE: f64 = 0.15;
/// De quanto em quanto tempo mostra um emote qualquer, em segundos.
const EMOTE_SECS: std::ops::RangeInclusive<f32> = 45.0..=90.0;
/// Modo de ataque: quanto da vida um golpe tira, quanto dura o susto, e quanto
/// dela volta por segundo depois de um tempo sem apanhar.
const STRIKE: f32 = 0.35;
const HURT_SECS: f32 = 0.5;
const HEAL_WAIT: f32 = 3.0;
const HEAL_RATE: f32 = 0.2;

// Física do arremesso (pixels e segundos).
const GRAVITY: f32 = 2600.0;
const MAX_THROW_SPEED: f32 = 4000.0;
/// Quanto da velocidade sobra ao bater no chão / nas laterais.
const FLOOR_BOUNCE: f32 = 0.35;
const WALL_BOUNCE: f32 = 0.5;
/// Atrito ao tocar o chão (fração da velocidade lateral que sobra).
const FLOOR_FRICTION: f32 = 0.6;
/// Abaixo desta velocidade vertical ele não quica mais: pousa.
const LAND_SPEED: f32 = 250.0;
const MAX_BOUNCES: u32 = 2;
/// Giro no ar: radianos por segundo para cada pixel/s de velocidade lateral.
const SPIN_PER_SPEED: f32 = 0.01;
/// Quão rápido o giro volta a zero depois de pousar (maior = mais rápido).
const UPRIGHT_RATE: f32 = 10.0;
/// Giro (radianos) pequeno demais para se ver: vira zero, e o buddy parado
/// deixa de mudar de um quadro para o outro.
const UPRIGHT_SNAP: f32 = 0.005;

/// Retângulo de um monitor na área de trabalho virtual.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

impl Rect {
    pub fn width(&self) -> f32 {
        self.right - self.left
    }

    pub fn height(&self) -> f32 {
        self.bottom - self.top
    }

    pub fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.left && x < self.right && y >= self.top && y < self.bottom
    }
}

/// A pista de um buddy: sua borda num monitor, com conversões tela <-> (u, v).
struct Track {
    anchor: Anchor,
    area: Rect,
    pad: f32,
    /// Tamanho do sprite ao longo da borda (`w`) e "em pé" (`h`).
    w: f32,
    h: f32,
}

impl Track {
    fn new(def: &BuddyDef, area: Rect) -> Self {
        Self {
            anchor: def.anchor,
            area,
            pad: def.padding.round(),
            w: (def.frames.width as f32 * def.scale).round(),
            h: (def.frames.height as f32 * def.scale).round(),
        }
    }

    /// Até onde `u` vai (0..=len).
    fn len(&self) -> f32 {
        let edge = match self.anchor {
            Anchor::Bottom | Anchor::Top => self.area.width(),
            Anchor::Left | Anchor::Right => self.area.height(),
        };
        (edge - self.w).max(0.0)
    }

    /// Até onde `v` vai (0 = na borda; o máximo encosta na borda oposta).
    fn ceiling(&self) -> f32 {
        let depth = match self.anchor {
            Anchor::Bottom | Anchor::Top => self.area.height(),
            Anchor::Left | Anchor::Right => self.area.width(),
        };
        (depth - self.pad - self.h).max(0.0)
    }

    /// Tamanho do quadrado na tela e quartos de volta do sprite.
    fn quad(&self) -> ([f32; 2], u32) {
        match self.anchor {
            Anchor::Bottom => ([self.w, self.h], 0),
            Anchor::Top => ([self.w, self.h], 2),
            Anchor::Left => ([self.h, self.w], 1),
            Anchor::Right => ([self.h, self.w], 3),
        }
    }

    /// (u, v) -> canto superior esquerdo do quadrado na tela.
    fn track_to_screen(&self, u: f32, v: f32) -> [f32; 2] {
        let a = &self.area;
        match self.anchor {
            Anchor::Bottom => [a.left + u, a.bottom - self.pad - self.h - v],
            Anchor::Top => [a.left + u, a.top + self.pad + v],
            Anchor::Left => [a.left + self.pad + v, a.top + u],
            Anchor::Right => [a.right - self.pad - self.h - v, a.top + u],
        }
    }

    /// Canto superior esquerdo na tela -> (u, v). Inverso de `track_to_screen`.
    fn screen_to_track(&self, p: [f32; 2]) -> (f32, f32) {
        let a = &self.area;
        match self.anchor {
            Anchor::Bottom => (p[0] - a.left, a.bottom - self.pad - self.h - p[1]),
            Anchor::Top => (p[0] - a.left, p[1] - a.top - self.pad),
            Anchor::Left => (p[1] - a.top, p[0] - a.left - self.pad),
            Anchor::Right => (p[1] - a.top, a.right - self.pad - self.h - p[0]),
        }
    }

    /// Velocidade na tela -> velocidade em (u, v).
    fn screen_velocity_to_track(&self, vel: [f32; 2]) -> (f32, f32) {
        match self.anchor {
            Anchor::Bottom => (vel[0], -vel[1]),
            Anchor::Top => (vel[0], vel[1]),
            Anchor::Left => (vel[1], vel[0]),
            Anchor::Right => (vel[1], -vel[0]),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum State {
    /// Andando; `secs` = tempo restante (passos x duração de um ciclo).
    Walking {
        secs: f32,
    },
    Idle {
        secs: f32,
    },
    Sleeping {
        secs: f32,
    },
    /// Preso ao mouse. `pos` = canto superior esquerdo na tela;
    /// `grab` = onde o mouse pegou, relativo a `pos`.
    Dragged {
        pos: [f32; 2],
        grab: [f32; 2],
    },
    /// No ar depois de arremessado; velocidade em (u, v).
    Flying {
        vel: (f32, f32),
        bounces: u32,
    },
    /// Cumprimentando (encontro ou carinho); `turn` = depois volta.
    Greeting {
        secs: f32,
        turn: bool,
    },
    /// Tocando inteira uma animação com imagem própria.
    Acting {
        act: Act,
        secs: f32,
    },
    /// Acabou de apanhar.
    Hurt {
        secs: f32,
    },
}

/// O que aparece em cima da cabeça.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Balloon {
    /// Um "!" ou "?", há `age` segundos.
    Cue { icon: Icon, age: f32 },
    /// Dormindo há `age` segundos.
    Zzz { age: f32 },
    /// Emburrado há `age` segundos: uma nuvenzinha de trovoada.
    Grumpy { age: f32 },
    /// Suando há `age` segundos.
    Sweat { age: f32 },
}

impl Balloon {
    const CUE_SECS: f32 = 1.1;

    /// Quanto dura um "!" ou "?": animado, pelo menos a animação inteira.
    pub fn cue_secs(icon: Icon) -> f32 {
        icon.secs(Self::CUE_SECS)
    }
}

/// Disposição conforme a hora: multiplica o que está no `buddy.json`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rhythm {
    pub sleep_chance: f32,
    pub sleep_secs: f32,
    /// Duração das paradas entre caminhadas.
    pub pause: f32,
}

impl Rhythm {
    pub const NORMAL: Self = Self { sleep_chance: 1.0, sleep_secs: 1.0, pause: 1.0 };

    /// Muito sono: de noite, ou com a bateria fraca.
    pub const SLEEPY: Self = Self { sleep_chance: 4.0, sleep_secs: 2.0, pause: 1.5 };

    /// Das 22h às 6h, sono; das 6h às 11h, energia.
    pub fn at(hour: u32) -> Self {
        match hour {
            22.. | 0..6 => Self::SLEEPY,
            6..11 => Self { sleep_chance: 0.25, sleep_secs: 0.6, pause: 0.5 },
            _ => Self::NORMAL,
        }
    }
}

/// Esperas e contadores das reações, em segundos.
#[derive(Default)]
struct Mind {
    react_wait: f32,
    pet_wait: f32,
    meet_wait: f32,
    /// Até estranhar o cursor de novo ("?").
    notice_wait: f32,
    /// Enjoou da bolinha por este tempo.
    play_wait: f32,
    /// Até poder atacar o cursor de novo.
    attack_wait: f32,
    /// "!" ou "?" à mostra, e há quanto tempo.
    cue: Option<(Icon, f32)>,
    /// Tempo restante do pulinho.
    hop: f32,
    /// Quanto o mouse já passeou em cima dele.
    petting: f32,
    /// Brincando com um amigo, por este tempo (renovado pela brincadeira).
    playing: f32,
    /// Escondido, do mesmo jeito.
    hidden: f32,
    /// Som a tocar.
    noise: Option<Sound>,
    /// Até o próximo emote; `None` = ainda não sorteado.
    emote_wait: Option<f32>,
    /// O número da frase que está dizendo, e por quanto tempo ainda.
    speech: Option<(usize, f32)>,
}

impl Mind {
    fn tick(&mut self, dt: f32) {
        let waits = [
            &mut self.react_wait,
            &mut self.pet_wait,
            &mut self.meet_wait,
            &mut self.notice_wait,
            &mut self.play_wait,
            &mut self.attack_wait,
            &mut self.hop,
            &mut self.playing,
            &mut self.hidden,
        ];
        for t in waits {
            *t = (*t - dt).max(0.0);
        }
        self.speech = self.speech.map(|(line, left)| (line, left - dt)).filter(|s| s.1 > 0.0);
        self.cue = self.cue.map(|(icon, age)| (icon, age + dt)).filter(|c| c.1 < Balloon::cue_secs(c.0));
    }
}

/// Aparecendo, vivo ou sumindo (para o fade).
#[derive(Debug, Clone, Copy, PartialEq)]
enum Phase {
    Appearing(f32),
    Alive,
    Leaving(f32),
}

pub struct Buddy {
    /// Índice do tipo (a pasta em `buddies/`).
    pub kind: usize,
    /// Dourado: um em cada cem.
    pub rare: bool,
    pub rhythm: Rhythm,
    /// Tem humor (o extra está ligado).
    pub moody: bool,
    mood: mood::Mood,
    /// Suando há quantos segundos, se está.
    sweat: Option<f32>,
    /// 0 = à vista, 1 = escondido.
    veil: f32,
    /// Área útil em coordenadas lógicas (pixels da tela / `zoom`). Toda a
    /// simulação é feita nelas, então velocidade, folga e física acompanham o
    /// tamanho do sprite; só a entrada (mouse) e o `sprite` convertem.
    area: Rect,
    /// A mesma área em pixels da tela.
    screen: Rect,
    /// Pixels da tela por pixel lógico (escala do monitor, ver [`zoom_for`]).
    zoom: f32,
    /// Posição ao longo da borda (`u`) e altura acima dela (`v`).
    along: f32,
    height: f32,
    /// +1 = sentido positivo da borda (direita/para baixo), -1 = negativo.
    dir: f32,
    state: State,
    /// Tempo desde o início da animação atual.
    anim_time: f32,
    /// Quantos quadros dela já passaram, contando as repetições.
    frames_seen: u32,
    /// Giro livre do sprite, em radianos.
    angle: f32,
    /// Tempo de vida restante; `None` = para sempre.
    life: Option<f32>,
    phase: Phase,
    /// Quanto leva para sumir, contando o que faz antes disso.
    exit_secs: f32,
    /// Tocando `die`; `die_secs` = quanto ela dura, se ele a tem.
    dying: bool,
    die_secs: Option<f32>,
    /// Nunca sai do lugar.
    rooted: bool,
    /// De 0 a 1, e há quanto tempo não apanha.
    health: f32,
    unhurt: f32,
    mind: Mind,
    /// Multiplica a velocidade e a animação de andar (fugindo).
    hurry: f32,
    /// Bordas de janelas visíveis, em pixels da tela.
    ledges: Vec<Ledge>,
    /// Janela em que está em pé; `None` = a borda do monitor.
    perch: Option<climb::Perch>,
    /// No ar por um pulo ou queda (não gira).
    jumping: bool,
    /// Janela que ele está deixando: não pousa nela de novo.
    skip_window: Option<usize>,
}

fn random_dir(rng: &mut impl Rng) -> f32 {
    if rng.random_bool(0.5) { 1.0 } else { -1.0 }
}

/// Ângulo equivalente em (-PI, PI], para voltar a zero pelo caminho mais curto.
fn wrap_angle(a: f32) -> f32 {
    let a = a.rem_euclid(TAU);
    if a > PI { a - TAU } else { a }
}

/// Quantos pixels da tela vale um pixel lógico, num monitor de escala `dpi`
/// (1.5 = 150%). Com `scale` inteiro, o tamanho final do sprite é arredondado
/// para um múltiplo inteiro do desenho (pixel art nítida): 3 x 150% = 4,5 vira
/// 5. Com `scale` quebrado (ou menor que 1) a arte já não é exata: usa `dpi`.
fn zoom_for(scale: f32, dpi: f32) -> f32 {
    if scale >= 1.0 && scale.fract() == 0.0 { (scale * dpi).round().max(1.0) / scale } else { dpi }
}

/// Pixels da tela -> coordenadas lógicas.
fn to_logical(r: Rect, zoom: f32) -> Rect {
    Rect { left: r.left / zoom, top: r.top / zoom, right: r.right / zoom, bottom: r.bottom / zoom }
}

impl Buddy {
    /// Muda quanto tempo ainda fica na tela; `None` = para sempre.
    pub fn set_life(&mut self, life: Option<f32>) {
        self.life = life;
    }

    pub fn spawn(kind: usize, def: &BuddyDef, area: Rect, life: Option<f32>, rng: &mut impl Rng) -> Self {
        let len = Track::new(def, area).len();
        Self {
            kind,
            rare: false,
            rhythm: Rhythm::NORMAL,
            moody: false,
            mood: mood::Mood::default(),
            sweat: None,
            veil: 0.0,
            area,
            screen: area,
            zoom: 1.0,
            along: if len > 0.0 { rng.random_range(0.0..len) } else { 0.0 },
            height: 0.0,
            dir: random_dir(rng),
            // Começa parado por um tempo aleatório, para não andarem todos juntos.
            state: State::Idle { secs: rng.random_range(0.0..=*IDLE_SECS.end()) },
            anim_time: 0.0,
            frames_seen: 0,
            angle: 0.0,
            life,
            phase: Phase::Appearing(0.0),
            exit_secs: FADE_SECS,
            dying: false,
            die_secs: def.acts.get(&Act::Die).map(|a| a.secs()),
            rooted: def.frames.rooted,
            health: 1.0,
            unhurt: HEAL_WAIT,
            mind: Mind::default(),
            hurry: 1.0,
            ledges: Vec::new(),
            perch: None,
            jumping: false,
            skip_window: None,
        }
    }

    /// Área útil do monitor em que ele vive, em pixels da tela.
    pub fn work_area(&self) -> Rect {
        self.screen
    }

    /// Ajusta o tamanho à escala do monitor em que ele está (`dpi`, 1.0 =
    /// 100%), mantendo o lugar proporcional na borda. Na mão, o mouse continua
    /// no mesmo ponto do desenho.
    pub fn set_dpi(&mut self, def: &BuddyDef, dpi: f32) {
        let zoom = zoom_for(def.scale, dpi);
        if zoom == self.zoom {
            return;
        }
        if let State::Dragged { pos, grab } = self.state {
            let ratio = self.zoom / zoom;
            self.state = State::Dragged { pos: pos.map(|c| c * ratio), grab };
        }
        self.zoom = zoom;
        self.set_area(def, to_logical(self.screen, zoom));
    }

    /// Troca a área lógica, na mesma posição proporcional da borda.
    fn set_area(&mut self, def: &BuddyDef, area: Rect) {
        let old_len = Track::new(def, self.area).len();
        let track = Track::new(def, area);
        let ratio = if old_len > 0.0 { self.along / old_len } else { 0.5 };
        self.area = area;
        self.along = (ratio * track.len()).clamp(0.0, track.len());
        self.height = self.height.clamp(0.0, track.ceiling());
    }

    /// Começa a sumir já, a partir da opacidade atual (removido pelo usuário).
    pub fn dismiss(&mut self) {
        match self.phase {
            Phase::Appearing(t) => self.phase = Phase::Leaving((FADE_SECS - t).max(0.0)),
            Phase::Alive => self.die(),
            Phase::Leaving(_) => {}
        }
    }

    /// Vai embora: com a animação `die`, se tem uma e está no chão à vista.
    fn die(&mut self) {
        self.phase = Phase::Leaving(0.0);
        if let Some(secs) = self.die_secs
            && self.on_ground()
            && self.veil == 0.0
        {
            self.set_state(State::Acting { act: Act::Die, secs });
            self.exit_secs = secs + FADE_SECS;
            self.dying = true;
            (self.mind.cue, self.mind.hop) = (None, 0.0);
        }
    }

    /// Vai embora correndo do cursor, que está em `cursor` na tela.
    pub fn escape(&mut self, def: &BuddyDef, cursor: [f32; 2]) {
        if self.leaving() {
            return;
        }
        let track = Track::new(def, self.area);
        let ([w, h], _) = track.quad();
        let c = cursor.map(|c| c / self.zoom);
        let (u, _) = track.screen_to_track([c[0] - w / 2.0, c[1] - h / 2.0]);
        self.cue(Icon::Sweat);
        self.noise(Sound::Scare);
        self.phase = Phase::Leaving(0.0);
        self.exit_secs = ESCAPE_SECS;
        if self.on_ground() {
            // Na ponta da pista, foge para o lado que tem espaço.
            let (min, max) = self.walk_bounds(&track);
            let away = if u < self.along { 1.0 } else { -1.0 };
            let room = if away > 0.0 { max - self.along } else { self.along - min };
            self.dir = if room < track.w { -away } else { away };
            self.set_state(State::Walking { secs: ESCAPE_SECS * 2.0 });
            self.hurry = 2.5;
        }
    }

    /// Só apanha quem tem como morrer.
    pub fn can_be_struck(&self) -> bool {
        self.die_secs.is_some()
    }

    /// Um golpe (modo de ataque).
    pub fn strike(&mut self) {
        if self.leaving() {
            return;
        }
        self.health = (self.health - STRIKE).max(0.0);
        self.unhurt = 0.0;
        self.noise(Sound::Grab);
        if self.health == 0.0 {
            self.dismiss();
        } else if self.on_ground() {
            self.set_state(State::Hurt { secs: HURT_SECS });
        }
    }

    /// A vida, de 0 a 1, se há o que mostrar.
    pub fn health(&self) -> Option<f32> {
        (self.health < 1.0 && !self.leaving()).then_some(self.health)
    }

    /// De vez em quando, um dos `count` emotes do app.
    pub fn maybe_emote(&mut self, dt: f32, count: usize, rng: &mut impl Rng) {
        let wait = self.mind.emote_wait.get_or_insert_with(|| rng.random_range(EMOTE_SECS));
        *wait -= dt;
        if *wait > 0.0 || count == 0 {
            return;
        }
        self.mind.emote_wait = None;
        if self.can_chat() {
            self.cue(Icon::Emote(rng.random_range(0..count) as u8));
        }
    }

    /// Andando ou parado, de bom humor e sem nada a mostrar.
    pub fn can_chat(&self) -> bool {
        let free = matches!(self.state, State::Walking { .. } | State::Idle { .. });
        let quiet = self.mind.cue.is_none() && self.mind.speech.is_none() && self.mind.hidden <= 0.0;
        free && quiet && self.phase == Phase::Alive && !self.grumpy()
    }

    /// Para e diz a frase `line` por `secs` segundos.
    pub fn say(&mut self, line: usize, secs: f32) {
        self.mind.speech = Some((line, secs));
        self.set_state(State::Idle { secs });
    }

    pub fn hush(&mut self) {
        self.mind.speech = None;
    }

    /// A frase que está dizendo. Cala quem é pego, leva um susto, dorme ou vai embora.
    pub fn speech(&self) -> Option<usize> {
        let calm = matches!(self.state, State::Walking { .. } | State::Idle { .. } | State::Greeting { .. });
        self.mind.speech.filter(|_| calm && self.phase == Phase::Alive && self.mind.cue.is_none()).map(|s| s.0)
    }

    /// Comemora ter sido capturado.
    pub fn rejoice(&mut self) {
        self.cue(Icon::Heart);
        self.noise(Sound::Greet);
        self.celebrate(1.5);
    }

    /// Pula o aparecimento gradual (quando o app está pausado).
    pub fn show_now(&mut self) {
        self.phase = Phase::Alive;
    }

    /// Já sumiu por completo: pode ser removido.
    pub fn is_gone(&self) -> bool {
        matches!(self.phase, Phase::Leaving(t) if t >= self.exit_secs)
    }

    fn on_ground(&self) -> bool {
        !matches!(self.state, State::Dragged { .. } | State::Flying { .. })
    }

    /// Sumindo (fim da vida ou removido): não reage, não sobe nem cumprimenta.
    pub fn leaving(&self) -> bool {
        matches!(self.phase, Phase::Leaving(_))
    }

    /// Em cima de uma janela, ou no ar e podendo pousar numa: precisa saber
    /// logo se alguma se mexeu.
    pub fn depends_on_windows(&self, def: &BuddyDef) -> bool {
        def.anchor == Anchor::Bottom && (self.perch.is_some() || matches!(self.state, State::Flying { .. }))
    }

    /// Se estiver dormindo, acorda e fica um pouco parado.
    pub fn wake(&mut self, rng: &mut impl Rng) {
        if matches!(self.state, State::Sleeping { .. }) {
            self.set_state(State::Idle { secs: rng.random_range(IDLE_SECS) });
        }
    }

    /// Fica parado por `secs`, sem reiniciar a animação se já estava.
    fn stay(&mut self, secs: f32) {
        if matches!(self.state, State::Idle { .. }) {
            self.state = State::Idle { secs };
        } else {
            self.set_state(State::Idle { secs });
        }
    }

    /// Anda por `secs`, do mesmo jeito.
    fn keep_walking(&mut self, secs: f32) {
        if matches!(self.state, State::Walking { .. }) {
            self.state = State::Walking { secs };
        } else {
            self.set_state(State::Walking { secs });
        }
    }

    /// Um pulinho de alegria, se estiver no chão.
    fn celebrate(&mut self, secs: f32) {
        if self.on_ground() {
            self.greet(secs, false);
        }
    }

    pub fn set_sweating(&mut self, sweating: bool) {
        self.sweat = sweating.then(|| self.sweat.unwrap_or(0.0));
    }

    fn noise(&mut self, sound: Sound) {
        self.mind.noise = Some(sound);
    }

    /// O som a tocar agora, uma vez só.
    pub fn take_noise(&mut self) -> Option<Sound> {
        self.mind.noise.take()
    }

    /// Mostra "!" ou "?" em cima da cabeça.
    fn cue(&mut self, icon: Icon) {
        self.mind.cue = Some((icon, 0.0));
    }

    /// O balão deste instante.
    pub fn balloon(&self, def: &BuddyDef) -> Option<Balloon> {
        match (self.mind.cue, self.state) {
            _ if self.dying => None,
            (Some((icon, age)), _) => Some(Balloon::Cue { icon, age }),
            (None, State::Sleeping { .. }) if def.sleep.zzz => Some(Balloon::Zzz { age: self.anim_time }),
            (None, State::Sleeping { .. }) => None,
            _ if self.grumpy() => Some(Balloon::Grumpy { age: self.mood.sulking() }),
            _ => self.sweat.map(|age| Balloon::Sweat { age }),
        }
    }

    pub fn update(&mut self, dt: f32, def: &BuddyDef, rng: &mut impl Rng) {
        self.step(dt, def, rng);
        self.animation_noise(def);
    }

    /// O som da animação, quando ela passa pelo quadro dele. Os outros sons
    /// têm preferência.
    fn animation_noise(&mut self, def: &BuddyDef) {
        let (sound, count, sound_frame, fps, once) = match self.state {
            State::Acting { act, .. } => {
                let Some(a) = def.acts.get(&act) else { return };
                (act.sound(), a.count, a.sound_frame, a.fps, true)
            }
            _ => {
                let (sound, anim, rate) = self.animation(def);
                (sound, anim.count, anim.sound_frame, anim.fps * rate, anim.once)
            }
        };
        if fps == 0.0 {
            return; // desenho parado
        }
        let mut seen = ((self.anim_time * fps) as u32).saturating_add(1);
        if once {
            seen = seen.min(count);
        }
        // Quantas vezes o quadro do som aparece entre os primeiros `n`.
        let times = |n: u32| (n + (count - 1 - sound_frame)) / count;
        let passed = times(seen) > times(self.frames_seen);
        self.frames_seen = seen;
        if passed && self.mind.noise.is_none() && self.veil < 0.5 && (self.dying || !self.leaving()) {
            self.noise(sound);
        }
    }

    fn step(&mut self, dt: f32, def: &BuddyDef, rng: &mut impl Rng) {
        self.tick_mood(dt, matches!(self.state, State::Sleeping { .. }));
        let pace = if matches!(self.state, State::Walking { .. }) { self.hurry * self.pace() } else { self.hurry };
        self.anim_time += dt * pace;
        self.mind.tick(dt);
        self.sweat = self.sweat.map(|age| age + dt);
        let veil = if self.mind.hidden > 0.0 { dt } else { -dt };
        self.veil = (self.veil + veil / VEIL_SECS).clamp(0.0, 1.0);
        self.unhurt += dt;
        if self.unhurt > HEAL_WAIT {
            self.health = (self.health + HEAL_RATE * dt).min(1.0);
        }
        self.update_phase(dt);
        if self.dying {
            return;
        }

        let track = Track::new(def, self.area);
        match self.state {
            State::Walking { secs } => {
                let (min, max) = self.walk_bounds(&track);
                self.along += self.dir * def.speed * pace * dt;
                // Bateu no canto (ou na ponta da janela): vira para o outro lado.
                if self.along <= min || self.along >= max {
                    self.along = self.along.clamp(min, max);
                    if self.maybe_step_off(&track, rng) {
                        return;
                    }
                    self.dir = if self.along <= min { 1.0 } else { -1.0 };
                }
                self.state = State::Walking { secs: secs - dt };
                if secs - dt <= 0.0 && !self.maybe_hop_down(&track, rng) {
                    let (sleep, rhythm) = (def.sleep, self.current_rhythm());
                    // O ritmo dá mais sono, mas nunca a certeza de dormir.
                    let chance = (sleep.chance * rhythm.sleep_chance).min(sleep.chance.max(0.8));
                    self.set_state(if rng.random_bool(chance.into()) {
                        State::Sleeping { secs: rng.random_range(sleep.min..=sleep.max) * rhythm.sleep_secs }
                    } else {
                        State::Idle { secs: rng.random_range(IDLE_SECS) * rhythm.pause }
                    });
                }
            }
            State::Sleeping { secs } => {
                self.state = State::Sleeping { secs: secs - dt };
                if secs - dt <= 0.0 {
                    self.wake(rng);
                }
            }
            State::Idle { secs } => {
                self.state = State::Idle { secs: secs - dt };
                if secs - dt <= 0.0 && (self.rooted || !self.maybe_jump_up(def, &track, rng)) {
                    if self.maybe_act(def, rng) {
                        return;
                    }
                    if self.rooted {
                        self.stay(rng.random_range(IDLE_SECS));
                        return;
                    }
                    self.dir = random_dir(rng);
                    self.walk_a_while(def, rng);
                    if self.happy() && rng.random_bool(HAPPY_HOP_CHANCE) {
                        self.mind.hop = social::HOP_SECS;
                    }
                }
            }
            State::Greeting { secs, turn } => {
                self.state = State::Greeting { secs: secs - dt, turn };
                if secs - dt <= 0.0 {
                    if turn && !self.rooted {
                        self.dir = -self.dir;
                        self.walk_a_while(def, rng);
                    } else {
                        self.set_state(State::Idle { secs: rng.random_range(IDLE_SECS) });
                    }
                }
            }
            State::Flying { vel, bounces } => self.fly(dt, &track, vel, bounces, rng),
            State::Acting { act, secs } => {
                self.state = State::Acting { act, secs: secs - dt };
                if secs - dt <= 0.0 {
                    self.set_state(State::Idle { secs: rng.random_range(IDLE_SECS) });
                }
            }
            State::Hurt { secs } => {
                self.state = State::Hurt { secs: secs - dt };
                if secs - dt <= 0.0 {
                    // Revida, se sabe.
                    self.set_state(match def.acts.get(&Act::Attack) {
                        Some(a) => State::Acting { act: Act::Attack, secs: a.secs() },
                        None => State::Idle { secs: rng.random_range(IDLE_SECS) },
                    });
                }
            }
            State::Dragged { .. } => {}
        }

        // No chão, o giro volta suavemente para "em pé".
        if self.on_ground() {
            self.angle = wrap_angle(self.angle) * (-UPRIGHT_RATE * dt).exp();
            if self.angle.abs() < UPRIGHT_SNAP {
                self.angle = 0.0;
            }
        }
    }

    fn set_state(&mut self, state: State) {
        self.state = match state {
            State::Walking { secs } if self.rooted => State::Idle { secs },
            state => state,
        };
        self.anim_time = 0.0;
        self.frames_seen = 0;
        self.hurry = 1.0;
    }

    /// Às vezes faz uma das animações com imagem própria.
    fn maybe_act(&mut self, def: &BuddyDef, rng: &mut impl Rng) -> bool {
        let known: Vec<_> = def.acts.iter().filter(|(act, _)| **act != Act::Die).collect();
        if known.is_empty() || self.leaving() || !rng.random_bool(ACT_CHANCE) {
            return false;
        }
        let (&act, a) = known[rng.random_range(0..known.len())];
        if act == Act::Attack && def.cursor.attack > 0.0 {
            return false; // só ataca o cursor
        }
        self.set_state(State::Acting { act, secs: a.secs() });
        true
    }

    fn walk_a_while(&mut self, def: &BuddyDef, rng: &mut impl Rng) {
        let steps = rng.random_range(def.steps.min..=def.steps.max);
        self.set_state(State::Walking { secs: steps as f32 * def.frames.walk.cycle_secs() });
    }

    fn update_phase(&mut self, dt: f32) {
        self.phase = match self.phase {
            Phase::Appearing(t) if t + dt >= FADE_SECS => Phase::Alive,
            Phase::Appearing(t) => Phase::Appearing(t + dt),
            Phase::Leaving(t) => Phase::Leaving(t + dt),
            Phase::Alive => {
                // O tempo de vida só corre com ele no chão: ninguém some
                // da mão do usuário nem no meio do voo.
                if self.on_ground()
                    && let Some(life) = &mut self.life
                {
                    *life -= dt;
                    if *life <= 0.0 {
                        return self.die();
                    }
                }
                Phase::Alive
            }
        };
    }

    /// Um passo da física do arremesso, em coordenadas da borda.
    fn fly(&mut self, dt: f32, track: &Track, (mut vu, mut vv): (f32, f32), mut bounces: u32, rng: &mut impl Rng) {
        vv -= GRAVITY * dt;
        let from = self.height;
        self.along += vu * dt;
        self.height += vv * dt;

        // Laterais e borda oposta: rebate.
        let (len, ceiling) = (track.len(), track.ceiling());
        if self.along < 0.0 || self.along > len {
            self.along = self.along.clamp(0.0, len);
            vu = -vu * WALL_BOUNCE;
        }
        if self.height > ceiling {
            self.height = ceiling;
            vv = -vv.abs() * WALL_BOUNCE;
        }

        // Chão (a própria borda) ou, descendo, a borda de uma janela.
        let (floor, perch) = if vv < 0.0 { self.landing(track, from) } else { (0.0, None) };
        if self.height <= floor {
            self.height = floor;
            vu *= FLOOR_FRICTION;
            if vv.abs() < LAND_SPEED || bounces >= MAX_BOUNCES {
                // Pousou: fica um pouco parado, "zonzo".
                self.perch = perch;
                if !self.jumping {
                    self.noise(Sound::Land);
                }
                (self.jumping, self.skip_window) = (false, None);
                self.set_state(State::Idle { secs: rng.random_range(IDLE_SECS) });
                return;
            }
            vv = -vv * FLOOR_BOUNCE;
            bounces += 1;
        }

        if vu.abs() > 10.0 {
            self.dir = vu.signum();
        }
        if !self.jumping {
            self.angle += vu * SPIN_PER_SPEED * dt;
        }
        self.state = State::Flying { vel: (vu, vv), bounces };
    }

    /// Canto superior esquerdo, tamanho e quartos de volta na tela agora.
    fn screen_rect(&self, def: &BuddyDef) -> ([f32; 2], [f32; 2], u32) {
        let track = Track::new(def, self.area);
        let (size, turns) = track.quad();
        let pos = match self.state {
            State::Dragged { pos, .. } => pos,
            // Arredonda no chão para a pixel art não "tremer".
            _ if self.on_ground() => track.track_to_screen(self.along.round(), self.height + self.hop_offset()),
            _ => track.track_to_screen(self.along, self.height),
        };
        (pos, size, turns)
    }

    /// O cursor está na área clicável deste buddy (a `hitbox` ou, sem ela, os
    /// pixels visíveis) e ele pode ser pego?
    pub fn hit(&self, def: &BuddyDef, sheet: &RgbaImage, cursor: [f32; 2]) -> bool {
        if self.leaving() || self.veil > 0.5 {
            return false;
        }
        let sprite = self.sprite(def, sheet.dimensions());
        match def.hitbox {
            Some(area) => sprite.hit_pill(area, [def.frames.width as f32, def.frames.height as f32], cursor),
            None => sprite.hit(sheet, cursor),
        }
    }

    /// Pega com o mouse em `cursor`.
    pub fn grab(&mut self, def: &BuddyDef, cursor: [f32; 2]) {
        let (pos, _, _) = self.screen_rect(def);
        let cursor = cursor.map(|c| c / self.zoom);
        (self.perch, self.jumping, self.skip_window) = (None, false, None);
        self.cue(Icon::Alert);
        self.noise(Sound::Grab);
        self.set_state(State::Dragged { pos, grab: [cursor[0] - pos[0], cursor[1] - pos[1]] });
    }

    /// Segue o mouse; `vel` (pixels/s na tela) inclina o sprite.
    pub fn drag(&mut self, cursor: [f32; 2], vel: [f32; 2], dt: f32) {
        let [cursor, vel] = [cursor, vel].map(|p| p.map(|c| c / self.zoom));
        if let State::Dragged { grab, .. } = self.state {
            self.state = State::Dragged { pos: [cursor[0] - grab[0], cursor[1] - grab[1]], grab };
            // Balança para o lado do movimento, como se estivesse pendurado.
            let target = (-vel[0] * 0.0006).clamp(-0.7, 0.7);
            self.angle += (target - self.angle) * (1.0 - (-12.0 * dt).exp());
        }
    }

    /// A área do monitor mudou (resolução, barra de tarefas, monitor
    /// desligado): passa para `area`, na mesma posição proporcional da borda.
    /// Na mão do usuário, continua seguindo o mouse.
    pub fn relocate(&mut self, def: &BuddyDef, area: Rect) {
        if area == self.screen {
            return;
        }
        self.screen = area;
        self.set_area(def, to_logical(area, self.zoom));
    }

    /// Solta no monitor `area` com a velocidade do mouse `vel` (pixels/s).
    pub fn release(&mut self, def: &BuddyDef, area: Rect, vel: [f32; 2]) {
        let State::Dragged { pos, .. } = self.state else { return };
        self.screen = area;
        self.area = to_logical(area, self.zoom);
        let vel = vel.map(|c| c / self.zoom);
        let track = Track::new(def, self.area);
        let (u, v) = track.screen_to_track(pos);
        self.along = u.clamp(0.0, track.len());
        self.height = v.clamp(0.0, track.ceiling());

        let speed = (vel[0] * vel[0] + vel[1] * vel[1]).sqrt();
        self.feel(mood::Event::Released(speed));
        if speed >= mood::THROW_SPEED {
            self.noise(Sound::Throw);
        }
        let vel = if speed > MAX_THROW_SPEED { vel.map(|c| c * MAX_THROW_SPEED / speed) } else { vel };
        self.set_state(State::Flying { vel: track.screen_velocity_to_track(vel), bounces: 0 });
    }

    /// A animação de agora, com o som dela, e em que ritmo; as opcionais caem em
    /// `idle` ou `walk`.
    fn animation(&self, def: &BuddyDef) -> (Sound, Animation, f32) {
        let frames = &def.frames;
        let walk = (Sound::Walk, frames.walk, 1.0);
        let still = |a: Option<Animation>| a.map_or((Sound::Walk, frames.walk, 0.0), |a| (Sound::Idle, a, 1.0));
        match self.state {
            State::Walking { .. } => walk,
            // Quem tem imagem própria é clicado como se estivesse parado.
            State::Idle { .. } | State::Greeting { .. } | State::Acting { .. } => still(frames.idle),
            State::Sleeping { .. } => match frames.sleep {
                Some(sleep) => (Sound::Sleep, sleep, 1.0),
                None => {
                    let (sound, anim, rate) = still(frames.idle);
                    (sound, anim, rate * SLEEP_FALLBACK_RATE)
                }
            },
            State::Dragged { .. } => frames.drag.map_or(walk, |a| (Sound::Drag, a, 1.0)),
            State::Flying { .. } => frames.fall.map_or(walk, |a| (Sound::Fall, a, 1.0)),
            State::Hurt { .. } => frames.fall.map_or(still(frames.idle), |a| (Sound::Fall, a, 1.0)),
        }
    }

    /// A cabeça marcada para a animação de agora, se houver.
    pub fn head(&self, def: &BuddyDef) -> Option<Head> {
        self.animation(def).1.head.or(def.head)
    }

    /// Sprite do quadro atual, já posicionado e girado.
    pub fn sprite(&self, def: &BuddyDef, sheet_size: (u32, u32)) -> Instance {
        let frames = &def.frames;
        let (_, anim, rate) = self.animation(def);
        let frame = (self.anim_time * anim.fps * rate) as u32;
        let frame = if anim.once { frame.min(anim.count - 1) } else { frame % anim.count };
        let col = anim.start + frame;
        let (sw, sh) = (sheet_size.0 as f32, sheet_size.1 as f32);
        let (fw, fh) = (frames.width as f32, frames.height as f32);
        // Recuo mínimo para o filtro "nearest" não pegar a borda do quadro vizinho.
        let inset = 0.01;
        let uv = [
            (col as f32 * fw + inset) / sw,
            (anim.row as f32 * fh + inset) / sh,
            ((col + 1) as f32 * fw - inset) / sw,
            ((anim.row + 1) as f32 * fh - inset) / sh,
        ];

        // Depois de girar, "andar no sentido positivo" (direita/baixo) só
        // corresponde ao lado direito do sprite em baixo e na esquerda.
        let positive_is_sprite_right = matches!(def.anchor, Anchor::Bottom | Anchor::Left);
        let looking_right = (self.dir > 0.0) == positive_is_sprite_right;
        // A animação de dormir nunca é espelhada: o "Z" sairia ao contrário.
        let own_sleep = matches!(self.state, State::Sleeping { .. }) && frames.sleep.is_some();
        let flip = !own_sleep && looking_right != (frames.facing == Facing::Right);
        self.place(def, [fw, fh], anim.feet.or(def.feet), uv, flip)
    }

    /// O desenho da animação com imagem própria (`size` = a dela), se é uma
    /// que ele está fazendo. Fica no lugar do [`Self::sprite`].
    pub fn act_sprite(&self, def: &BuddyDef, size: impl Fn(Act) -> Option<(u32, u32)>) -> Option<(Act, Instance)> {
        let State::Acting { act, .. } = self.state else { return None };
        let (a, (sw, sh)) = (def.acts.get(&act)?, size(act)?);
        // No último quadro, fica nele.
        let frame = ((self.anim_time * a.fps) as u32).min(a.count - 1);
        let columns = sw / a.width;
        let (col, row) = ((frame % columns) as f32, (frame / columns) as f32);
        let (fw, fh, sw, sh) = (a.width as f32, a.height as f32, sw as f32, sh as f32);
        let inset = 0.01;
        let uv = [
            (col * fw + inset) / sw,
            (row * fh + inset) / sh,
            ((col + 1.0) * fw - inset) / sw,
            ((row + 1.0) * fh - inset) / sh,
        ];
        let flip = self.sprite(def, (1, 1)).flip != 0;
        Some((act, self.place(def, [fw, fh], a.feet, uv, flip)))
    }

    /// Um quadro de `[fw, fh]` pixels no lugar em que ele está, com os pés na borda.
    fn place(&self, def: &BuddyDef, [fw, fh]: [f32; 2], feet: Option<Feet>, uv: [f32; 4], flip: bool) -> Instance {
        let (pos, size, turns) = self.screen_rect(def);
        // De outro tamanho, o meio da base continua no mesmo ponto.
        let (pos, size) = if [fw, fh] == [def.frames.width as f32, def.frames.height as f32] {
            (pos, size)
        } else {
            let up = crate::decor::up(def.anchor);
            let (w, h) = ((fw * def.scale).round(), (fh * def.scale).round());
            let grow = (h - (def.frames.height as f32 * def.scale).round()) / 2.0;
            let new = if turns % 2 == 0 { [w, h] } else { [h, w] };
            (std::array::from_fn(|i| pos[i] + (size[i] - new[i]) / 2.0 + up[i] * grow), new)
        };

        // O resto do app põe o meio da base do quadro na borda: leva os pés
        // para lá, e assim ele também vira de lado em torno deles.
        let pos = feet.map_or(pos, |feet| {
            let x = (fw * 0.5 - feet.x) * def.scale * if flip { -1.0 } else { 1.0 };
            let y = (fh - feet.y) * def.scale;
            let up = crate::decor::up(def.anchor);
            [pos[0] - up[1] * x - up[0] * y, pos[1] + up[0] * x - up[1] * y]
        });

        let alpha = match self.phase {
            Phase::Appearing(t) => t / FADE_SECS,
            Phase::Alive => 1.0,
            // Só os últimos instantes somem.
            Phase::Leaving(t) => (self.exit_secs - t) / FADE_SECS,
        }
        .clamp(0.0, 1.0)
            * (1.0 - self.veil);

        // Lógico -> tela, sempre em pixels inteiros.
        let [pos, size] = [pos, size].map(|p| p.map(|c| (c * self.zoom).round()));

        Instance { pos, size, uv, turns, flip: flip as u32, angle: self.angle, alpha }
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::config::Sleep;
    use rand::SeedableRng;
    use rand::rngs::StdRng;

    pub fn def(anchor: &str) -> BuddyDef {
        serde_json::from_str(&format!(
            r#"{{
                "name": "Teste", "anchor": "{anchor}", "padding": 40, "speed": 100,
                "steps": {{ "min": 1, "max": 1 }},
                "frames": {{ "width": 32, "height": 16, "walk": {{ "row": 0, "count": 4, "fps": 4 }} }}
            }}"#
        ))
        .unwrap()
    }

    pub const AREA: Rect = Rect { left: 0.0, top: 0.0, right: 1920.0, bottom: 1080.0 };
    const ANCHORS: [&str; 4] = ["bottom", "top", "left", "right"];

    #[test]
    fn stays_inside_track_and_turns_around() {
        let d = def("bottom");
        let mut rng = StdRng::seed_from_u64(1);
        let mut b = Buddy::spawn(0, &d, AREA, None, &mut rng);
        for _ in 0..100_000 {
            b.update(0.016, &d, &mut rng);
            assert!((0.0..=1920.0 - 32.0).contains(&b.along));
        }
    }

    /// Os pés encostam na borda, no mesmo lugar para os dois lados, e um ponto
    /// da animação ganha do ponto do buddy.
    #[test]
    fn the_feet_stay_on_the_edge_when_turning() {
        use crate::config::{Feet, Hitbox};
        let mut rng = StdRng::seed_from_u64(1);
        for anchor in ANCHORS {
            let mut d = def(anchor);
            d.scale = 2.0;
            for of_walk in [false, true] {
                let feet = if of_walk { Feet { x: 25.0, y: 12.0 } } else { Feet { x: 10.0, y: 14.0 } };
                if of_walk {
                    d.frames.walk.feet = Some(feet)
                } else {
                    d.feet = Some(feet)
                }
                let mut b = Buddy::spawn(0, &d, AREA, None, &mut rng);
                b.along = 300.0;
                for dir in [-1.0, 1.0] {
                    b.dir = dir;
                    let dot = Hitbox { x: feet.x - 0.5, y: feet.y - 0.5, width: 1.0, height: 1.0 };
                    let dot = b.sprite(&d, (128, 16)).over(dot, [32.0, 16.0]);
                    let at = [dot.pos[0] + dot.size[0] / 2.0, dot.pos[1] + dot.size[1] / 2.0];
                    let want = match anchor {
                        "bottom" => [332.0, 1040.0],
                        "top" => [332.0, 40.0],
                        "left" => [40.0, 332.0],
                        _ => [1880.0, 332.0],
                    };
                    assert!((at[0] - want[0]).abs() < 0.01 && (at[1] - want[1]).abs() < 0.01, "{anchor} {dir}: {at:?}");
                }
            }
        }
    }

    #[test]
    fn sprite_touches_the_anchor_edge() {
        let mut rng = StdRng::seed_from_u64(2);
        for (anchor, check) in [
            ("bottom", (|i: &Instance| i.pos[1] + i.size[1] == 1080.0 - 40.0) as fn(&Instance) -> bool),
            ("top", |i: &Instance| i.pos[1] == 40.0),
            ("left", |i: &Instance| i.pos[0] == 40.0),
            ("right", |i: &Instance| i.pos[0] + i.size[0] == 1920.0 - 40.0),
        ] {
            let d = def(anchor);
            let b = Buddy::spawn(0, &d, AREA, None, &mut rng);
            let s = b.sprite(&d, (128, 16));
            assert!(check(&s), "{anchor}: {s:?}");
        }
    }

    #[test]
    fn only_visible_pixels_can_be_grabbed() {
        let mut rng = StdRng::seed_from_u64(6);
        for anchor in ANCHORS {
            let d = def(anchor);
            let b = Buddy::spawn(0, &d, AREA, None, &mut rng);
            let (pos, size, _) = b.screen_rect(&d);
            let center = [pos[0] + size[0] / 2.0, pos[1] + size[1] / 2.0];
            assert!(!b.hit(&d, &RgbaImage::new(128, 16), center), "{anchor}");
            let opaque = RgbaImage::from_pixel(128, 16, image::Rgba([0, 0, 0, 255]));
            assert!(b.hit(&d, &opaque, center), "{anchor}");
        }
    }

    /// Com `hitbox`, o desenho não conta: só a pílula, já na escala da tela.
    #[test]
    fn hitbox_replaces_the_silhouette() {
        for anchor in ["bottom", "top", "left", "right"] {
            let mut d = def(anchor);
            let (w, h) = (d.frames.width as f32, d.frames.height as f32);
            d.hitbox = Some(crate::config::Hitbox { x: w / 4.0, y: h / 4.0, width: w / 2.0, height: h / 2.0 });
            let b = Buddy::spawn(0, &d, AREA, None, &mut StdRng::seed_from_u64(5));
            let (pos, size, _) = b.screen_rect(&d);
            let center = [pos[0] + size[0] / 2.0, pos[1] + size[1] / 2.0];
            assert!(b.hit(&d, &RgbaImage::new(128, 16), center), "{anchor}");
            let opaque = RgbaImage::from_pixel(128, 16, image::Rgba([0, 0, 0, 255]));
            assert!(!b.hit(&d, &opaque, [pos[0] + 1.0, pos[1] + 1.0]), "{anchor}");
        }
    }

    #[test]
    fn one_step_lasts_one_walk_cycle() {
        let d = def("bottom");
        let mut rng = StdRng::seed_from_u64(3);
        let mut b = Buddy::spawn(0, &d, AREA, None, &mut rng);
        b.state = State::Idle { secs: 0.0 };
        b.update(0.001, &d, &mut rng); // começa a andar
        assert_eq!(b.state, State::Walking { secs: 1.0 }); // 4 quadros a 4 fps
    }

    fn with_acts(anchor: &str) -> BuddyDef {
        let mut d = def(anchor);
        let act =
            r#"{ "sheet": "a.png", "width": 64, "height": 48, "count": 6, "fps": 6, "feet": { "x": 20, "y": 40 } }"#;
        d.acts = [Act::Die, Act::Attack].map(|a| (a, serde_json::from_str(act).unwrap())).into();
        d
    }

    #[test]
    fn it_dies_before_fading_away() {
        let (d, mut rng) = (with_acts("bottom"), StdRng::seed_from_u64(1));
        let mut b = Buddy::spawn(0, &d, AREA, Some(0.5), &mut rng);
        b.show_now();
        for _ in 0..7 {
            b.update(0.1, &d, &mut rng);
        }
        assert!(b.leaving() && b.dying && b.balloon(&d).is_none());
        let shown = |b: &Buddy| b.act_sprite(&d, |_| Some((192, 96))).map(|(act, s)| (act, s.alpha));
        assert_eq!(shown(&b), Some((Act::Die, 1.0)));
        for _ in 0..12 {
            b.update(0.1, &d, &mut rng); // a animação dura 1 s
        }
        assert!(!b.is_gone() && shown(&b).unwrap().1 < 1.0);
        for _ in 0..5 {
            b.update(0.1, &d, &mut rng);
        }
        assert!(b.is_gone());
        // No ar, só some.
        let mut b = Buddy::spawn(0, &d, AREA, None, &mut rng);
        b.show_now();
        b.state = State::Flying { vel: (0.0, 0.0), bounces: 0 };
        b.dismiss();
        assert!(!b.dying);
    }

    /// Um quadro de outro tamanho apoia os pés no mesmo ponto da borda.
    #[test]
    fn acts_stand_on_the_same_feet() {
        use crate::config::{Feet, Hitbox};
        for anchor in ANCHORS {
            let mut d = with_acts(anchor);
            (d.scale, d.feet) = (2.0, Some(Feet { x: 10.0, y: 14.0 }));
            let mut b = Buddy::spawn(0, &d, AREA, None, &mut StdRng::seed_from_u64(1));
            b.set_state(State::Acting { act: Act::Attack, secs: 1.0 });
            for dir in [-1.0, 1.0] {
                b.dir = dir;
                let at = |s: Instance, feet: [f32; 2], frame| {
                    let dot = Hitbox { x: feet[0] - 0.5, y: feet[1] - 0.5, width: 1.0, height: 1.0 };
                    let dot = s.over(dot, frame);
                    std::array::from_fn::<f32, 2, _>(|i| dot.pos[i] + dot.size[i] / 2.0)
                };
                let still = at(b.sprite(&d, (128, 16)), [10.0, 14.0], [32.0, 16.0]);
                let acting = b.act_sprite(&d, |_| Some((192, 96))).unwrap().1;
                let acting = at(acting, [20.0, 40.0], [64.0, 48.0]);
                assert!((0..2).all(|i| (still[i] - acting[i]).abs() < 1.0), "{anchor} {dir}: {still:?} {acting:?}");
            }
        }
    }

    #[test]
    fn strikes_hurt_then_heal_or_kill() {
        let (d, mut rng) = (with_acts("bottom"), StdRng::seed_from_u64(1));
        let mut b = Buddy::spawn(0, &d, AREA, None, &mut rng);
        b.show_now();
        b.strike();
        assert!(b.health().is_some_and(|h| h < 0.7) && matches!(b.state, State::Hurt { .. }));
        b.update(HURT_SECS, &d, &mut rng);
        assert!(matches!(b.state, State::Acting { act: Act::Attack, .. })); // revidou
        for _ in 0..60 {
            b.update(0.1, &d, &mut rng);
        }
        assert_eq!(b.health(), None);
        for _ in 0..3 {
            b.strike();
        }
        assert!(b.dying);
    }

    #[test]
    fn a_rooted_one_never_moves() {
        let mut d = with_acts("bottom");
        d.frames.rooted = true;
        let mut rng = StdRng::seed_from_u64(1);
        let mut b = Buddy::spawn(0, &d, AREA, None, &mut rng);
        let start = b.along;
        let mut acted = false;
        for _ in 0..20_000 {
            b.update(0.05, &d, &mut rng);
            b.react(&d, [start + 60.0, 1030.0], 5000.0);
            acted |= matches!(b.state, State::Acting { .. });
            assert_eq!(b.along, start);
        }
        assert!(acted);
    }

    #[test]
    fn escaping_runs_from_the_cursor_and_vanishes() {
        let (d, mut rng) = (def("bottom"), StdRng::seed_from_u64(1));
        let mut b = Buddy::spawn(0, &d, AREA, None, &mut rng);
        b.show_now();
        b.along = 500.0;
        b.escape(&d, [490.0, 1030.0]);
        for _ in 0..14 {
            b.update(0.1, &d, &mut rng);
        }
        assert!(b.along > 600.0 && b.leaving(), "{}", b.along);
        b.update(0.1, &d, &mut rng);
        assert!(b.is_gone());
    }

    #[test]
    fn an_emote_shows_up_once_in_a_while() {
        let (d, mut rng) = (def("bottom"), StdRng::seed_from_u64(1));
        let mut b = Buddy::spawn(0, &d, AREA, None, &mut rng);
        b.show_now();
        let mut shown = 0;
        for _ in 0..3000 {
            b.state = State::Idle { secs: 9.0 };
            b.update(0.1, &d, &mut rng);
            b.maybe_emote(0.1, 3, &mut rng);
            shown += u32::from(matches!(b.mind.cue, Some((Icon::Emote(n), 0.0)) if n < 3));
        }
        assert!((3..=7).contains(&shown), "{shown}"); // 300 s
    }

    /// Linha do sheet que está sendo desenhada (sheet de 5 linhas).
    fn row(b: &Buddy, d: &BuddyDef) -> u32 {
        (b.sprite(d, (128, 80)).uv[1] * 80.0 / 16.0) as u32
    }

    #[test]
    fn each_state_uses_its_animation_or_a_fallback() {
        let plain = def("bottom");
        let mut full = plain.clone();
        let anim = |row| Some(Animation { row, count: 2, fps: 4.0, ..Default::default() });
        (full.frames.idle, full.frames.fall) = (anim(1), anim(2));
        (full.frames.drag, full.frames.sleep) = (anim(3), anim(4));

        let mut rng = StdRng::seed_from_u64(10);
        let mut b = Buddy::spawn(0, &plain, AREA, None, &mut rng);
        let states = [
            (State::Idle { secs: 1.0 }, 1),
            (State::Flying { vel: (0.0, 0.0), bounces: 0 }, 2),
            (State::Dragged { pos: [0.0, 0.0], grab: [0.0, 0.0] }, 3),
            (State::Sleeping { secs: 1.0 }, 4),
        ];
        for (state, own_row) in states {
            b.state = state;
            assert_eq!(row(&b, &full), own_row, "{state:?}");
            assert_eq!(row(&b, &plain), 0, "{state:?}");
        }
    }

    #[test]
    fn an_animation_can_stop_on_its_last_frame() {
        let mut d = def("bottom");
        let mut rng = StdRng::seed_from_u64(10);
        let mut column = |once: bool, secs: f32| {
            d.frames.drag = Some(Animation { count: 4, fps: 4.0, once, ..Default::default() });
            let mut b = Buddy::spawn(0, &d, AREA, None, &mut rng);
            b.grab(&d, [0.0, 0.0]);
            b.update(secs, &d, &mut rng);
            (b.sprite(&d, (128, 16)).uv[0] * 4.0) as u32
        };
        assert_eq!([0.1, 0.6, 1.1, 5.3].map(|secs| column(true, secs)), [0, 2, 3, 3]);
        assert_eq!([0.1, 0.6, 1.1, 5.3].map(|secs| column(false, secs)), [0, 2, 0, 1]);
    }

    #[test]
    fn sleeps_after_walking_and_wakes_up() {
        let mut d = def("bottom");
        d.sleep = Sleep { chance: 1.0, min: 5.0, max: 5.0, zzz: true };
        let mut rng = StdRng::seed_from_u64(11);
        let mut b = Buddy::spawn(0, &d, AREA, None, &mut rng);
        let nap = |b: &mut Buddy, rng: &mut StdRng| {
            b.state = State::Walking { secs: 0.0 };
            b.update(0.001, &d, rng);
            assert_eq!(b.state, State::Sleeping { secs: 5.0 });
        };

        nap(&mut b, &mut rng);
        b.update(4.9, &d, &mut rng);
        assert!(matches!(b.state, State::Sleeping { .. }));
        b.update(0.2, &d, &mut rng); // o sono acaba sozinho
        assert!(matches!(b.state, State::Idle { .. }));

        nap(&mut b, &mut rng);
        b.wake(&mut rng); // cursor em cima
        assert!(matches!(b.state, State::Idle { .. }));

        nap(&mut b, &mut rng);
        b.grab(&d, [0.0, 0.0]);
        assert!(matches!(b.state, State::Dragged { .. }));
        b.wake(&mut rng); // não solta da mão
        assert!(matches!(b.state, State::Dragged { .. }));
    }

    #[test]
    fn the_hour_changes_how_much_they_sleep() {
        let d = def("bottom");
        let mut rng = StdRng::seed_from_u64(13);
        let mut naps = |hour: u32| {
            let mut b = Buddy::spawn(0, &d, AREA, None, &mut rng);
            b.rhythm = Rhythm::at(hour);
            (0..2000)
                .filter(|_| {
                    b.state = State::Walking { secs: 0.0 };
                    b.update(0.001, &d, &mut rng);
                    matches!(b.state, State::Sleeping { .. })
                })
                .count()
        };
        let (night, morning, day) = (naps(23), naps(8), naps(15));
        assert!(night > 2 * day && day > 2 * morning, "{night} {day} {morning}");
        assert_eq!([2, 5, 22].map(Rhythm::at), [Rhythm::at(23); 3]);
        assert_eq!([11, 21].map(Rhythm::at), [Rhythm::NORMAL; 2]);
    }

    #[test]
    fn balloons_show_sleep_and_fright_and_go_away() {
        let mut d = def("bottom");
        let mut rng = StdRng::seed_from_u64(14);
        let mut b = Buddy::spawn(0, &d, AREA, None, &mut rng);
        assert_eq!(b.balloon(&d), None);
        b.set_state(State::Sleeping { secs: 99.0 });
        for age in [0.0, 1.0, 2.0] {
            assert_eq!(b.balloon(&d), Some(Balloon::Zzz { age }));
            b.update(1.0, &d, &mut rng);
        }
        d.sleep.zzz = false; // já tem o Z no desenho
        assert_eq!(b.balloon(&d), None);
        b.grab(&d, [0.0, 0.0]);
        assert_eq!(b.balloon(&d), Some(Balloon::Cue { icon: Icon::Alert, age: 0.0 }));
        b.update(Balloon::CUE_SECS, &d, &mut rng);
        assert_eq!(b.balloon(&d), None);
    }

    #[test]
    fn sweat_shows_when_nothing_else_does() {
        let (d, mut rng) = (def("bottom"), StdRng::seed_from_u64(16));
        let mut b = Buddy::spawn(0, &d, AREA, None, &mut rng);
        b.set_sweating(true);
        b.update(0.5, &d, &mut rng);
        b.set_sweating(true); // continua, não recomeça
        assert_eq!(b.balloon(&d), Some(Balloon::Sweat { age: 0.5 }));
        b.grab(&d, [0.0, 0.0]);
        assert!(matches!(b.balloon(&d), Some(Balloon::Cue { .. })));
        b.update(5.0, &d, &mut rng);
        b.set_sweating(false);
        assert_eq!(b.balloon(&d), None);
    }

    #[test]
    fn throwing_makes_noise_once_per_event() {
        let (d, mut rng) = (def("bottom"), StdRng::seed_from_u64(17));
        let mut b = Buddy::spawn(0, &d, AREA, None, &mut rng);
        b.grab(&d, [500.0, 500.0]);
        assert_eq!((b.take_noise(), b.take_noise()), (Some(Sound::Grab), None));
        b.release(&d, AREA, [100.0, 0.0]);
        assert_eq!(b.take_noise(), None); // só posto no lugar
        b.grab(&d, [500.0, 500.0]);
        b.release(&d, AREA, [1500.0, 0.0]);
        assert_eq!(b.take_noise(), Some(Sound::Throw));
        let landed: Vec<_> = (0..300)
            .filter_map(|_| {
                b.update(0.02, &d, &mut rng);
                b.take_noise()
            })
            .filter(|s| *s != Sound::Walk) // o da animação, que aqui também faz as vezes de `fall`
            .collect();
        assert_eq!(landed, [Sound::Land]);
    }

    /// Uma vez por volta da animação, no quadro certo, seja qual for o intervalo
    /// entre as atualizações.
    #[test]
    fn the_animation_sounds_on_its_frame() {
        let mut d = def("bottom"); // 4 quadros a 4 fps
        let mut rng = StdRng::seed_from_u64(18);
        for frame in 0..4 {
            d.frames.walk.sound_frame = frame;
            for dt in [0.01, 0.13, 0.35] {
                let mut b = Buddy::spawn(0, &d, AREA, None, &mut rng);
                b.set_state(State::Walking { secs: 100.0 });
                let (mut time, mut heard) = (0.0, Vec::new());
                while time + dt < 3.99 {
                    b.update(dt, &d, &mut rng);
                    time += dt;
                    if let Some(sound) = b.take_noise() {
                        assert_eq!(sound, Sound::Walk);
                        heard.push(time);
                    }
                }
                assert_eq!(heard.len(), 4, "quadro {frame}, {dt} s: {heard:?}");
                for (turn, at) in heard.iter().enumerate() {
                    let late = at - (turn as f32 + frame as f32 / 4.0);
                    assert!((-0.001..=dt + 0.001).contains(&late), "quadro {frame}, {dt} s: {heard:?}");
                }
            }
        }

        // Parado no primeiro quadro de `walk`, ou escondido: nada.
        d.frames.walk.sound_frame = 0;
        let mut b = Buddy::spawn(0, &d, AREA, None, &mut rng);
        b.state = State::Idle { secs: 100.0 };
        b.update(0.01, &d, &mut rng);
        assert_eq!(b.take_noise(), None);
        b.set_state(State::Walking { secs: 100.0 });
        (b.veil, b.mind.hidden) = (1.0, 100.0);
        b.update(0.01, &d, &mut rng);
        assert_eq!(b.take_noise(), None);
        // Um acontecimento ganha dela.
        b.veil = 0.0;
        b.grab(&d, [500.0, 500.0]);
        b.update(0.01, &d, &mut rng);
        assert_eq!(b.take_noise(), Some(Sound::Grab));
    }

    #[test]
    fn never_sleeps_with_zero_chance() {
        let mut d = def("bottom");
        d.sleep.chance = 0.0;
        let mut rng = StdRng::seed_from_u64(12);
        let mut b = Buddy::spawn(0, &d, AREA, None, &mut rng);
        b.rhythm = Rhythm::at(23); // nem à noite
        for _ in 0..100_000 {
            b.update(0.05, &d, &mut rng);
            assert!(!matches!(b.state, State::Sleeping { .. }));
        }
    }

    #[test]
    fn track_screen_conversion_round_trips() {
        for anchor in ANCHORS {
            let t = Track::new(&def(anchor), AREA);
            let p = t.track_to_screen(123.0, 45.0);
            assert_eq!(t.screen_to_track(p), (123.0, 45.0), "{anchor}");
        }
    }

    #[test]
    fn relocating_keeps_the_buddy_on_screen() {
        let mut rng = StdRng::seed_from_u64(7);
        // Resolução menor, e um monitor à esquerda e acima da origem.
        let small = Rect { left: -800.0, top: -600.0, right: 0.0, bottom: -40.0 };
        for anchor in ANCHORS {
            let d = def(anchor);
            let mut b = Buddy::spawn(0, &d, AREA, None, &mut rng);
            // No fim da borda e lá no alto, como no meio de um arremesso.
            b.along = Track::new(&d, AREA).len();
            b.height = Track::new(&d, AREA).ceiling();
            b.relocate(&d, small);
            let (pos, size, _) = b.screen_rect(&d);
            assert!(small.contains(pos[0], pos[1]), "{anchor}: {pos:?}");
            assert!(pos[0] + size[0] <= small.right && pos[1] + size[1] <= small.bottom, "{anchor}: {pos:?}");
        }
    }

    #[test]
    fn relocating_keeps_the_proportional_position() {
        let d = def("bottom");
        let mut rng = StdRng::seed_from_u64(8);
        let mut b = Buddy::spawn(0, &d, AREA, None, &mut rng);
        b.along = (1920.0 - 32.0) / 4.0;
        // Barra de tarefas maior: o chão sobe, o lugar na borda não muda.
        b.relocate(&d, Rect { bottom: 1000.0, ..AREA });
        assert_eq!(b.along, (1920.0 - 32.0) / 4.0);
        assert_eq!(b.screen_rect(&d).0[1], 1000.0 - 40.0 - 16.0);
        b.relocate(&d, Rect { right: 960.0, ..AREA });
        assert_eq!(b.along, (960.0 - 32.0) / 4.0);
    }

    #[test]
    fn relocating_does_not_take_the_buddy_from_the_hand() {
        let d = def("bottom");
        let mut rng = StdRng::seed_from_u64(9);
        let mut b = Buddy::spawn(0, &d, AREA, None, &mut rng);
        b.grab(&d, [10.0, 10.0]);
        let held = b.screen_rect(&d).0;
        b.relocate(&d, Rect { right: 800.0, bottom: 600.0, ..AREA });
        assert_eq!(b.screen_rect(&d).0, held);
    }

    #[test]
    fn zoom_keeps_whole_pixel_multiples() {
        assert_eq!(zoom_for(3.0, 1.0), 1.0);
        assert_eq!(zoom_for(3.0, 1.25), 4.0 / 3.0); // 3,75 -> 4
        assert_eq!(zoom_for(3.0, 1.5), 5.0 / 3.0); // 4,5 -> 5
        assert_eq!(zoom_for(3.0, 2.0), 2.0);
        assert_eq!(zoom_for(1.0, 1.25), 1.0);
        assert_eq!(zoom_for(2.5, 1.5), 1.5);
        assert_eq!(zoom_for(0.5, 1.5), 1.5);
    }

    #[test]
    fn size_padding_and_hit_follow_the_monitor_scale() {
        let mut rng = StdRng::seed_from_u64(10);
        let opaque = RgbaImage::from_pixel(128, 16, image::Rgba([0, 0, 0, 255]));
        for anchor in ANCHORS {
            let d = def(anchor);
            let mut b = Buddy::spawn(0, &d, AREA, None, &mut rng);
            b.phase = Phase::Alive;
            let small = b.sprite(&d, (128, 16));
            b.set_dpi(&d, 2.0);
            let big = b.sprite(&d, (128, 16));
            assert_eq!(big.size, small.size.map(|c| c * 2.0), "{anchor}");
            assert_eq!(b.work_area(), AREA);
            let gap = match anchor {
                "bottom" => 1080.0 - (big.pos[1] + big.size[1]),
                "top" => big.pos[1],
                "left" => big.pos[0],
                _ => 1920.0 - (big.pos[0] + big.size[0]),
            };
            assert_eq!(gap, 80.0, "{anchor}");
            // O clique vale exatamente no que é desenhado.
            let last = [big.pos[0] + big.size[0] - 1.0, big.pos[1] + big.size[1] - 1.0];
            assert!(b.hit(&d, &opaque, big.pos) && b.hit(&d, &opaque, last), "{anchor}");
            assert!(!b.hit(&d, &opaque, [last[0] + 3.0, last[1]]), "{anchor}");
        }
    }

    #[test]
    fn speed_and_fall_follow_the_monitor_scale() {
        let d = def("bottom");
        let mut rng = StdRng::seed_from_u64(11);
        let mut moved = |dpi: f32, state: State| {
            let mut b = Buddy::spawn(0, &d, AREA, None, &mut rng);
            b.set_dpi(&d, dpi);
            (b.along, b.height, b.dir, b.state) = (100.0, 300.0 / b.zoom, 1.0, state);
            let before = b.sprite(&d, (128, 16)).pos;
            b.update(0.1, &d, &mut rng);
            let after = b.sprite(&d, (128, 16)).pos;
            [after[0] - before[0], after[1] - before[1]]
        };
        let walk = State::Walking { secs: 5.0 };
        assert_eq!(moved(1.0, walk)[0], 10.0);
        assert_eq!(moved(2.0, walk)[0], 20.0);
        let fall = State::Flying { vel: (0.0, 0.0), bounces: 0 };
        assert_eq!(moved(1.0, fall)[1], 26.0);
        assert_eq!(moved(2.0, fall)[1], 52.0);
    }

    #[test]
    fn crossing_monitors_while_held_keeps_the_grab_point() {
        let d = def("bottom");
        let mut rng = StdRng::seed_from_u64(12);
        let mut b = Buddy::spawn(0, &d, AREA, None, &mut rng);
        let start = b.sprite(&d, (128, 16)).pos;
        b.grab(&d, [start[0] + 8.0, start[1] + 4.0]);
        b.set_dpi(&d, 2.0);
        b.drag([500.0, 500.0], [0.0, 0.0], 0.016);
        assert_eq!(b.sprite(&d, (128, 16)).pos, [500.0 - 16.0, 500.0 - 8.0]);
    }

    #[test]
    fn velocity_points_away_from_edge_when_thrown_up() {
        // "Para longe da borda" na tela, em cada ancoragem.
        for (anchor, vel) in
            [("bottom", [0.0, -1.0]), ("top", [0.0, 1.0]), ("left", [1.0, 0.0]), ("right", [-1.0, 0.0])]
        {
            let t = Track::new(&def(anchor), AREA);
            assert_eq!(t.screen_velocity_to_track(vel).1, 1.0, "{anchor}");
        }
    }

    #[test]
    fn thrown_buddy_lands_upright_in_every_anchor() {
        let mut rng = StdRng::seed_from_u64(4);
        for anchor in ANCHORS {
            let d = def(anchor);
            let mut b = Buddy::spawn(0, &d, AREA, None, &mut rng);
            b.phase = Phase::Alive;
            let (pos, _, _) = b.screen_rect(&d);
            b.grab(&d, pos);
            b.drag([pos[0] + 300.0, pos[1] + 0.0], [0.0, 0.0], 0.016);
            b.release(&d, AREA, [2500.0, -1800.0]);
            assert!(matches!(b.state, State::Flying { .. }));

            let mut t = 0.0;
            while !b.on_ground() {
                b.update(1.0 / 240.0, &d, &mut rng);
                t += 1.0 / 240.0;
                assert!(t < 10.0, "{anchor}: não pousou");
                assert!((0.0..=Track::new(&d, AREA).ceiling()).contains(&b.height));
            }
            assert_eq!(b.height, 0.0);
            // Depois de um tempo parado, volta a ficar em pé.
            for _ in 0..120 {
                b.update(1.0 / 60.0, &d, &mut rng);
            }
            assert!(b.angle.abs() < 0.01, "{anchor}: ângulo {}", b.angle);
        }
    }

    #[test]
    fn lifetime_only_runs_on_the_ground_and_then_fades_out() {
        let d = def("bottom");
        let mut rng = StdRng::seed_from_u64(5);
        let mut b = Buddy::spawn(0, &d, AREA, Some(1.0), &mut rng);
        b.grab(&d, [0.0, 0.0]);
        for _ in 0..600 {
            b.update(0.01, &d, &mut rng); // 6 s na mão
        }
        assert!(!b.is_gone() && !matches!(b.phase, Phase::Leaving(_)));

        b.release(&d, AREA, [0.0, 0.0]);
        for _ in 0..300 {
            b.update(0.01, &d, &mut rng); // pousa, vive 1 s e some
        }
        assert!(b.is_gone());
    }

    #[test]
    fn dismissing_fades_out_even_in_the_air() {
        let d = def("bottom");
        let mut rng = StdRng::seed_from_u64(6);
        let mut b = Buddy::spawn(0, &d, AREA, None, &mut rng);
        b.show_now();
        b.release(&d, AREA, [0.0, -2000.0]);
        b.dismiss();
        assert!(!b.is_gone());
        for _ in 0..100 {
            b.update(0.01, &d, &mut rng);
        }
        assert!(b.is_gone());
    }
}
