//! Leitura da configuração geral (`config.json`) e dos buddies (`buddies/*/buddy.json`).
//!
//! Estrutura esperada, ao lado do executável (ou na pasta atual, com `cargo run`; ver [`base_dir`]):
//!
//! ```text
//! config.json            ← opcional: quantidade, tempo de vida, interação, limite de fps
//! buddies/
//!   blob/
//!     buddy.json         ← nome, ancoragem, velocidade, passos, quadros
//!     sheet.png          ← sprite sheet (uma animação por linha)
//!   outro/
//!     ...
//! ```

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use image::{ImageFormat, ImageReader};
use serde::{Deserialize, Serialize};

use crate::lang::{self, Language};
use crate::sound::{self, Sound, SoundClip, Sounds, Wav};

/// Intervalo de tempo em segundos; o valor é sorteado entre `min` e `max`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SecsRange {
    pub min: f32,
    pub max: f32,
}

impl SecsRange {
    pub fn sample(self, rng: &mut impl rand::Rng) -> f32 {
        rng.random_range(self.min..=self.max)
    }
}

/// `config.json`, e o que a janela de configurações muda por cima dele
/// ([`crate::state`]). Todos os campos são opcionais.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct AppConfig {
    /// Quantidade mínima de buddies na tela.
    pub min_buddies: u32,
    /// Quantidade máxima de buddies na tela.
    pub max_buddies: u32,
    /// Quanto tempo cada buddy fica na tela; `null` = para sempre.
    pub lifetime: Option<SecsRange>,
    /// Espera entre um buddy sumir e o próximo aparecer no lugar.
    pub respawn_delay: SecsRange,
    /// Permite pegar, arrastar e arremessar os buddies com o mouse.
    pub interactive: bool,
    /// Esconde os buddies do monitor que está com um app em tela cheia.
    pub hide_on_fullscreen: bool,
    /// Aumenta tamanho, velocidade, folga e física conforme a escala de cada
    /// monitor (150% = tudo maior).
    pub dpi_scaling: bool,
    /// Limite de quadros por segundo; `null` = taxa de atualização de cada monitor.
    pub max_fps: Option<f32>,
    /// Liga e desliga os comportamentos extras.
    pub behaviors: BehaviorsConfig,
    /// Brincadeiras e enfeites.
    pub extras: Extras,
    /// Volume dos sons, de 0 a 1.
    pub volume: f32,
    /// A música de fundo dos mapas.
    pub music: MusicConfig,
    /// O pomodoro não existe mais. Lido e ignorado, para os arquivos de antes
    /// ainda valerem.
    #[serde(skip_serializing, deserialize_with = "ignore")]
    pub pomodoro: (),
    /// O idioma das janelas, dos avisos e dos nomes.
    pub language: Language,
}

/// `music` do `config.json`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct MusicConfig {
    pub on: bool,
    /// De 0 a 1, separado do volume dos sons.
    pub volume: f32,
}

impl Default for MusicConfig {
    fn default() -> Self {
        Self { on: true, volume: 0.3 }
    }
}

/// Aceita qualquer valor e não guarda nada.
fn ignore<'de, D: serde::Deserializer<'de>>(value: D) -> Result<(), D::Error> {
    serde::de::IgnoredAny::deserialize(value).map(|_| ())
}

/// `extras` do `config.json`. Todos ligados por padrão, menos os sons, os nomes
/// e o ataque.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Extras {
    /// "zzz", "!" e "?".
    pub balloons: bool,
    /// Bolinha para chutar.
    pub ball: bool,
    /// Mais sono à noite, mais energia de manhã.
    pub bedtime: bool,
    /// Um buddy dourado de vez em quando.
    pub rare: bool,
    /// Chapéus de junho, outubro e dezembro.
    pub costumes: bool,
    /// Carinho, sono e arremessos mudam o jeito de cada um.
    pub mood: bool,
    /// Quem se cumprimenta muito passa a brincar junto.
    pub friends: bool,
    /// Bateria fraca, processador ocupado e Não Perturbe.
    pub system: bool,
    /// Sons curtinhos.
    pub sounds: bool,
    /// O nome de quem está sob o cursor.
    pub names: bool,
    /// De vez em quando alguém diz uma das frases do app.
    pub talk: bool,
    /// Clicar tira vida no lugar de pegar (só de quem tem a animação `die`).
    pub attack: bool,
}

impl Default for Extras {
    fn default() -> Self {
        Self {
            balloons: true,
            ball: true,
            bedtime: true,
            rare: true,
            costumes: true,
            mood: true,
            friends: true,
            system: true,
            sounds: false,
            names: false,
            talk: true,
            attack: false,
        }
    }
}

/// `behaviors` do `config.json`. Todos ligados por padrão.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct BehaviorsConfig {
    /// Reagir ao cursor por perto (olhar, chegar perto ou fugir).
    pub cursor: bool,
    /// Carinho ao passear o mouse em cima.
    pub petting: bool,
    /// Subir e andar nas janelas de outros programas.
    pub climb: bool,
    /// Cumprimentar outros buddies.
    pub social: bool,
}

impl Default for BehaviorsConfig {
    fn default() -> Self {
        Self { cursor: true, petting: true, climb: true, social: true }
    }
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            min_buddies: 1,
            max_buddies: 3,
            lifetime: Some(SecsRange { min: 60.0, max: 180.0 }),
            respawn_delay: SecsRange { min: 3.0, max: 15.0 },
            interactive: true,
            hide_on_fullscreen: true,
            dpi_scaling: true,
            max_fps: Some(30.0),
            behaviors: BehaviorsConfig::default(),
            extras: Extras::default(),
            volume: 0.5,
            music: MusicConfig::default(),
            pomodoro: (),
            language: Language::Auto,
        }
    }
}

/// Em qual borda da tela o buddy anda. Os pés ficam virados para essa borda.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Anchor {
    /// Em cima da barra de tarefas / borda de baixo.
    #[default]
    Bottom,
    /// De cabeça para baixo, no teto.
    Top,
    /// Subindo e descendo pela borda esquerda.
    Left,
    /// Subindo e descendo pela borda direita.
    Right,
}

/// Para que lado o desenho do sprite sheet olha. O outro lado é espelhado.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Facing {
    #[default]
    Right,
    Left,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Steps {
    pub min: u32,
    pub max: u32,
}

/// O ponto do quadro que fica apoiado na borda, em pixels do quadro a partir do
/// canto superior esquerdo: `y` igual à altura é a base dele.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Feet {
    pub x: f32,
    pub y: f32,
}

/// O alto da cabeça, em pixels do quadro: ali vão balões, corações e chapéus.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Head {
    pub x: f32,
    /// Sem ela, a altura é achada pelo desenho, em cada quadro.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub y: Option<f32>,
}

/// Uma animação: `count` quadros seguidos numa linha do sheet.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Animation {
    /// Linha do sheet (começa em 0).
    pub row: u32,
    /// Coluna do primeiro quadro (começa em 0).
    #[serde(default, skip_serializing_if = "is_default")]
    pub start: u32,
    /// Quantos quadros.
    pub count: u32,
    /// Quadros por segundo.
    pub fps: f32,
    /// O quadro em que toca o som dela, se houver um em `sounds` (o primeiro é 0).
    #[serde(default, skip_serializing_if = "is_default")]
    pub sound_frame: u32,
    /// Toca uma vez e fica no último quadro, em vez de repetir.
    #[serde(default, skip_serializing_if = "is_default")]
    pub once: bool,
    /// Os pés e a cabeça só desta animação, no lugar dos do buddy.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub feet: Option<Feet>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub head: Option<Head>,
}

impl Animation {
    /// Duração de um ciclo completo, em segundos.
    pub fn cycle_secs(&self) -> f32 {
        self.count as f32 / self.fps
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(try_from = "FramesFile", into = "FramesFile")]
pub struct Frames {
    /// Tamanho de cada quadro no sheet, em pixels.
    pub width: u32,
    pub height: u32,
    pub facing: Facing,
    /// Animação ao andar; para quem não anda, a de parado.
    pub walk: Animation,
    /// Animação parado; sem ela, usa o primeiro quadro de `walk`.
    pub idle: Option<Animation>,
    /// No ar, depois de arremessado; sem ela, usa `walk`.
    pub fall: Option<Animation>,
    /// Preso ao mouse; sem ela, usa `walk`.
    pub drag: Option<Animation>,
    /// Dormindo; sem ela, usa `idle` bem devagar (ou o primeiro quadro de `walk`).
    pub sleep: Option<Animation>,
    /// Sem `walk` no arquivo: nunca sai do lugar (uma planta, um gato deitado).
    pub rooted: bool,
}

/// [`Frames`] como está no arquivo.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct FramesFile {
    width: u32,
    height: u32,
    #[serde(default)]
    facing: Facing,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    walk: Option<Animation>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    idle: Option<Animation>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    fall: Option<Animation>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    drag: Option<Animation>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    sleep: Option<Animation>,
}

impl TryFrom<FramesFile> for Frames {
    type Error = &'static str;

    fn try_from(f: FramesFile) -> Result<Self, Self::Error> {
        let FramesFile { width, height, facing, walk, idle, fall, drag, sleep } = f;
        let rooted = walk.is_none();
        let walk = walk.or(idle).ok_or(t!(
            "frames precisa de walk, ou de idle para quem não anda",
            "frames needs walk, or idle for a buddy that never walks"
        ))?;
        Ok(Self { width, height, facing, walk, idle, fall, drag, sleep, rooted })
    }
}

impl From<Frames> for FramesFile {
    fn from(f: Frames) -> Self {
        let Frames { width, height, facing, walk, idle, fall, drag, sleep, rooted } = f;
        Self { width, height, facing, walk: (!rooted).then_some(walk), idle, fall, drag, sleep }
    }
}

/// Uma animação que toca inteira, uma vez, com imagem e tamanho de quadro só dela.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Act {
    /// Ao ir embora.
    Die,
    /// De vez em quando, parado, ou com o cursor por perto (ver [`Cursor`]), e ao apanhar.
    Attack,
    /// De vez em quando, parado.
    Action,
}

impl Act {
    pub fn sound(self) -> Sound {
        match self {
            Self::Die => Sound::Die,
            Self::Attack => Sound::Attack,
            Self::Action => Sound::Action,
        }
    }

    /// O nome do arquivo que nós gravamos.
    pub fn file(self) -> &'static str {
        match self {
            Self::Die => "die.png",
            Self::Attack => "attack.png",
            Self::Action => "action.png",
        }
    }
}

/// Um dos `acts` do `buddy.json`. Os quadros vão da esquerda para a direita e
/// continuam na linha de baixo.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ActDef {
    /// A imagem, na pasta do buddy.
    pub sheet: String,
    pub width: u32,
    pub height: u32,
    pub count: u32,
    pub fps: f32,
    /// O quadro em que toca o som dela, se houver um em `sounds`.
    #[serde(default, skip_serializing_if = "is_default")]
    pub sound_frame: u32,
    /// Os pés neste quadro; sem eles, no meio da base.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub feet: Option<Feet>,
}

impl ActDef {
    pub fn secs(&self) -> f32 {
        self.count as f32 / self.fps
    }

    fn check(&self, (sheet_w, sheet_h): (u32, u32)) -> Result<(), String> {
        if self.width == 0 || self.height == 0 || self.count == 0 {
            return Err(t!(
                "width, height e count precisam ser maiores que 0",
                "width, height and count must be greater than 0"
            )
            .into());
        }
        if !(self.fps > 0.0 && self.fps <= 1000.0) {
            return Err(t!("fps vai de 0 a 1000", "fps goes from 0 to 1000").into());
        }
        if self.sound_frame >= self.count {
            return Err(tf!("sound_frame vai de 0 a {}", "sound_frame goes from 0 to {}", self.count - 1));
        }
        if sheet_w > MAX_SHEET_SIDE || sheet_h > MAX_SHEET_SIDE {
            return Err(tf!(
                "a imagem tem {sheet_w}x{sheet_h} px; o máximo é {MAX_SHEET_SIDE} px por lado",
                "the image is {sheet_w}x{sheet_h} px; the limit is {MAX_SHEET_SIDE} px per side"
            ));
        }
        let room = (sheet_w / self.width) * (sheet_h / self.height);
        if room < self.count {
            return Err(tf!(
                "cabem {room} quadros na imagem, e não {}",
                "the image holds {room} frames, not {}",
                self.count
            ));
        }
        let inside = |p: Feet| (0.0..=self.width as f32).contains(&p.x) && (0.0..=self.height as f32).contains(&p.y);
        if !self.feet.is_none_or(inside) {
            return Err(t!("feet precisa ficar dentro do quadro", "feet must be inside the frame").into());
        }
        Ok(())
    }
}

/// A imagem de um [`Act`], aberta só quando ele aparece.
pub struct ActArt {
    png: Cow<'static, [u8]>,
    pub size: (u32, u32),
}

impl ActArt {
    pub fn new(def: &ActDef, png: Cow<'static, [u8]>) -> Result<Self, String> {
        let reader = ImageReader::with_format(std::io::Cursor::new(&png[..]), ImageFormat::Png);
        let size = reader.into_dimensions().map_err(|e| e.to_string())?;
        def.check(size)?;
        Ok(Self { png, size })
    }

    pub fn pixels(&self) -> Result<image::RgbaImage, String> {
        crate::library::decode_sheet(&self.png)
    }
}

/// Os nomes das animações no `buddy.json`, na ordem de [`Frames::anims`].
pub const ANIM_NAMES: [&str; 5] = ["walk", "idle", "fall", "drag", "sleep"];

impl Frames {
    /// Todas as animações; só a primeira (`walk`) existe sempre.
    pub fn anims(&self) -> [Option<Animation>; 5] {
        [Some(self.walk), self.idle, self.fall, self.drag, self.sleep]
    }
}

/// De vez em quando, ao terminar de andar, o buddy dorme.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Sleep {
    /// Chance (0 a 1) de dormir ao fim de cada caminhada; 0 = nunca dorme.
    pub chance: f32,
    /// Duração do sono, em segundos.
    pub min: f32,
    pub max: f32,
    /// Mostrar o balão "zzz"; `false` para quem já tem um "Z" no desenho.
    pub zzz: bool,
}

impl Default for Sleep {
    fn default() -> Self {
        Self { chance: 0.08, min: 15.0, max: 40.0, zzz: true }
    }
}

/// O que o buddy faz com o cursor por perto.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Reaction {
    /// Parado, vira para o cursor.
    #[default]
    Look,
    /// Curioso: vai até perto dele.
    Approach,
    /// Arisco: corre se o cursor chegar rápido.
    Flee,
    Ignore,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Cursor {
    pub reaction: Reaction,
    /// Distância em que percebe o cursor, em pixels.
    pub radius: f32,
    /// Chance (0 a 1) de atacar quando ele chega perto; acima de 0, o buddy
    /// não ataca mais à toa.
    #[serde(skip_serializing_if = "is_default")]
    pub attack: f32,
}

impl Default for Cursor {
    fn default() -> Self {
        Self { reaction: Reaction::Look, radius: 160.0, attack: 0.0 }
    }
}

/// Pular para cima das janelas (só com `anchor: bottom`).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Climb {
    /// Chance (0 a 1) de pular ao fim de cada pausa; 0 = nunca pula.
    pub chance: f32,
    /// Altura máxima do pulo, em pixels.
    pub jump: f32,
}

impl Default for Climb {
    fn default() -> Self {
        Self { chance: 0.12, jump: 600.0 }
    }
}

fn half() -> f32 {
    0.5
}

fn is_half(value: &f32) -> bool {
    *value == half()
}

fn yes() -> bool {
    true
}

fn is_yes(value: &bool) -> bool {
    *value
}

/// O que está no padrão não precisa ir para o arquivo.
fn is_default<T: Default + PartialEq>(value: &T) -> bool {
    *value == T::default()
}

/// Área clicável em forma de pílula: um retângulo com as pontas do lado menor
/// totalmente redondas (quadrado = círculo). Em pixels do quadro no sheet, a
/// partir do canto superior esquerdo; pode passar das bordas do quadro.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Hitbox {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl Hitbox {
    pub fn contains(&self, p: [f32; 2]) -> bool {
        // Distância até o segmento central da pílula, comparada ao raio.
        let radius = self.width.min(self.height) / 2.0;
        let beyond = |p: f32, start: f32, len: f32| ((p - start - len / 2.0).abs() - (len / 2.0 - radius)).max(0.0);
        let (dx, dy) = (beyond(p[0], self.x, self.width), beyond(p[1], self.y, self.height));
        dx * dx + dy * dy <= radius * radius
    }
}

fn one() -> f32 {
    1.0
}

/// `buddies/<pasta>/buddy.json`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BuddyDef {
    pub name: String,
    /// Imagem do sheet, relativa à pasta do buddy. Ausente = o único `.png` da pasta.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sheet: Option<String>,
    #[serde(default)]
    pub anchor: Anchor,
    /// Distância da borda, em pixels (ex.: altura da barra de tarefas).
    #[serde(default, skip_serializing_if = "is_default")]
    pub padding: f32,
    /// Velocidade ao andar, em pixels por segundo.
    pub speed: f32,
    /// Quantos passos dar antes de parar. Um passo = um ciclo da animação `walk`.
    pub steps: Steps,
    /// Multiplicador do tamanho do sprite (útil para pixel art pequena).
    #[serde(default = "one")]
    pub scale: f32,
    #[serde(default, skip_serializing_if = "is_default")]
    pub sleep: Sleep,
    /// Onde o buddy pode ser clicado; sem ela, vale o desenho (pixels visíveis).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hitbox: Option<Hitbox>,
    #[serde(default, skip_serializing_if = "is_default")]
    pub cursor: Cursor,
    #[serde(default, skip_serializing_if = "is_default")]
    pub climb: Climb,
    /// Cumprimenta outros buddies.
    #[serde(default = "yes", skip_serializing_if = "is_yes")]
    pub social: bool,
    /// Onde ficam os pés; sem eles, no meio da base do quadro.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub feet: Option<Feet>,
    /// Onde fica a cabeça; sem ela, no meio do quadro, na altura do desenho.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub head: Option<Head>,
    /// WAVs da pasta do buddy no lugar dos sons do app; `null` = nenhum som.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub sounds: BTreeMap<Sound, Option<String>>,
    pub frames: Frames,
    /// Animações com imagem própria: morrer, atacar...
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub acts: BTreeMap<Act, ActDef>,
    /// Chance (0 a 1) de ser capturado, no modo história.
    #[serde(default = "half", skip_serializing_if = "is_half")]
    pub catch: f32,
    /// O que a coleção mostra dele: pares de título e texto.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub info: Vec<(String, String)>,
    /// O nome e o `info` em inglês; sem eles, valem os de cima.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub en: Option<English>,
}

/// O `en` do `buddy.json`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct English {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub info: Vec<(String, String)>,
}

impl BuddyDef {
    /// O nome no idioma do app. Para saber quem é quem, só vale o `name`.
    pub fn label(&self) -> &str {
        let english = self.en.as_ref().filter(|_| lang::english()).and_then(|en| en.name.as_deref());
        english.unwrap_or(&self.name)
    }

    /// O `info` no idioma do app.
    pub fn facts(&self) -> &[(String, String)] {
        let english = self.en.as_ref().filter(|en| lang::english() && !en.info.is_empty());
        english.map_or(&self.info, |en| &en.info)
    }
}

/// Buddy pronto para uso: definição validada + pixels do sheet.
pub struct BuddyKind {
    pub def: BuddyDef,
    pub sheet: image::RgbaImage,
    /// Os sons só dele.
    pub sounds: Sounds,
    pub acts: BTreeMap<Act, ActArt>,
    /// A pasta de onde veio; `None` = embutido no executável.
    pub folder: Option<PathBuf>,
}

/// Pasta onde ficam `config.json` e `buddies/`: a do executável se tiver
/// `buddies/` (app instalado, aberto de qualquer lugar), senão a atual
/// (caso do `cargo run`).
pub fn base_dir() -> PathBuf {
    let cwd = std::env::current_dir().unwrap_or_default();
    let exe_dir = std::env::current_exe().ok().and_then(|exe| exe.parent().map(Path::to_path_buf));
    pick_base_dir(exe_dir, cwd)
}

/// Sem `buddies/` em nenhuma das duas, fica a do executável (para o aviso).
fn pick_base_dir(exe_dir: Option<PathBuf>, cwd: PathBuf) -> PathBuf {
    match exe_dir {
        Some(exe) if exe.join("buddies").is_dir() || !cwd.join("buddies").is_dir() => exe,
        _ => cwd,
    }
}

pub fn load_app_config(base: &Path) -> Result<AppConfig, String> {
    let path = base.join("config.json");
    match fs::read_to_string(&path) {
        Ok(text) => parse_app_config(&text, &path.display().to_string()),
        Err(_) => Ok(AppConfig::default()), // arquivo opcional
    }
}

/// Lê e confere o texto de um `config.json`; `source` identifica-o nos erros.
pub fn parse_app_config(text: &str, source: &str) -> Result<AppConfig, String> {
    let config = serde_json::from_str(text).map_err(|e| format!("{source}: {e}"))?;
    check_app_config(&config, source)?;
    Ok(config)
}

/// Os valores fazem sentido?
pub fn check_app_config(config: &AppConfig, source: &str) -> Result<(), String> {
    if config.min_buddies > config.max_buddies {
        let (min, max) = (config.min_buddies, config.max_buddies);
        return Err(tf!(
            "{source}: min_buddies ({min}) maior que max_buddies ({max})",
            "{source}: min_buddies ({min}) is greater than max_buddies ({max})"
        ));
    }
    let ranges = [("lifetime", config.lifetime), ("respawn_delay", Some(config.respawn_delay))];
    for (name, range) in ranges {
        if let Some(r) = range
            && !(r.min >= 0.0 && r.min <= r.max)
        {
            return Err(tf!("{source}: {name} precisa ter 0 <= min <= max", "{source}: {name} needs 0 <= min <= max"));
        }
    }
    if config.lifetime.is_some_and(|r| r.max <= 0.0) {
        return Err(tf!(
            "{source}: lifetime.max precisa ser maior que 0",
            "{source}: lifetime.max must be greater than 0"
        ));
    }
    if config.max_fps.is_some_and(|f| f <= 0.0) {
        return Err(tf!("{source}: max_fps precisa ser maior que 0", "{source}: max_fps must be greater than 0"));
    }
    if !(0.0..=1.0).contains(&config.volume) {
        return Err(tf!("{source}: volume vai de 0 a 1", "{source}: volume goes from 0 to 1"));
    }
    if !(0.0..=1.0).contains(&config.music.volume) {
        return Err(tf!("{source}: music.volume vai de 0 a 1", "{source}: music.volume goes from 0 to 1"));
    }
    Ok(())
}

/// Aviso com as pastas de buddies que ficaram de fora.
pub fn ignored_message(errors: &[String]) -> String {
    tf!("Buddies ignorados:\n\n{}", "Buddies skipped:\n\n{}", errors.join("\n\n"))
}

/// O mesmo para os mapas.
pub fn map_message(errors: &[String]) -> String {
    tf!("Problemas nos mapas:\n\n{}", "Problems in the maps:\n\n{}", errors.join("\n\n"))
}

/// Lê todas as pastas de `buddies/`. Pastas com problema são puladas e o
/// motivo volta na lista de erros.
pub fn load_buddies(base: &Path) -> (Vec<BuddyKind>, Vec<String>) {
    let dir = base.join("buddies");
    let mut kinds = Vec::new();
    let mut errors = Vec::new();

    let mut folders: Vec<PathBuf> = match fs::read_dir(&dir) {
        Ok(entries) => entries.filter_map(|e| e.ok().map(|e| e.path())).filter(|p| p.is_dir()).collect(),
        Err(e) => {
            errors.push(format!("{}: {e}", dir.display()));
            return (kinds, errors);
        }
    };
    folders.sort();

    for folder in folders {
        match load_buddy(&folder) {
            Ok(kind) => kinds.push(kind),
            Err(e) => errors.push(format!("{}: {e}", folder.display())),
        }
    }
    (kinds, errors)
}

pub fn load_buddy(folder: &Path) -> Result<BuddyKind, String> {
    let json = fs::read_to_string(folder.join("buddy.json")).map_err(|e| format!("buddy.json: {e}"))?;
    let def: BuddyDef = serde_json::from_str(&json).map_err(|e| format!("buddy.json: {e}"))?;

    let sheet_path = sheet_path(folder, &def)?;
    let sheet = image::open(&sheet_path).map_err(|e| format!("{}: {e}", sheet_path.display()))?.to_rgba8();

    validate(&def, sheet.width(), sheet.height())?;
    let sounds = load_sounds(folder, &def)?;
    let acts = load_acts(&def, |name| {
        let path = folder.join(name);
        fs::read(&path).map(Cow::Owned).map_err(|e| format!("{}: {e}", path.display()))
    })?;
    // Estragadas, elas só seriam notadas na hora de aparecer.
    for (act, art) in &acts {
        art.pixels().map_err(|e| format!("acts.{act:?}: {e}"))?;
    }
    Ok(BuddyKind { def, sheet, sounds, acts, folder: Some(folder.to_path_buf()) })
}

/// `read` acha a imagem com este nome.
fn load_acts(
    def: &BuddyDef,
    read: impl Fn(&str) -> Result<Cow<'static, [u8]>, String>,
) -> Result<BTreeMap<Act, ActArt>, String> {
    let load = |(&act, a): (&Act, &ActDef)| {
        let art = read(&a.sheet).and_then(|png| ActArt::new(a, png));
        art.map(|art| (act, art)).map_err(|e| format!("acts.{}: {e}", act.file().trim_end_matches(".png")))
    };
    def.acts.iter().map(load).collect()
}

/// O sprite sheet de um buddy desta pasta.
pub fn sheet_path(folder: &Path, def: &BuddyDef) -> Result<PathBuf, String> {
    def.sheet.as_ref().map_or_else(|| find_single_png(folder), |name| Ok(folder.join(name)))
}

fn load_sounds(folder: &Path, def: &BuddyDef) -> Result<Sounds, String> {
    let load = |name: &String| {
        let path = folder.join(name);
        let fail = |e: String| format!("{}: {e}", path.display());
        Wav::parse(&fs::read(&path).map_err(|e| fail(e.to_string()))?).map_err(fail)
    };
    let mut sounds = Sounds::new();
    for (&sound, name) in &def.sounds {
        let wav = name.as_ref().map_or_else(|| Ok(Wav::default()), load)?;
        sounds.insert(sound, Arc::new(wav));
    }
    Ok(sounds)
}

/// Um buddy já na memória: o texto do `buddy.json`, o PNG, os sons e as imagens
/// dos `acts`, pelo nome.
pub fn parse_buddy(
    json: &str,
    png: &[u8],
    clips: &[SoundClip],
    images: &[(&str, &'static [u8])],
) -> Result<BuddyKind, String> {
    let def: BuddyDef = serde_json::from_str(json).map_err(|e| format!("buddy.json: {e}"))?;
    let sheet = image::load_from_memory(png).map_err(|e| format!("sheet: {e}"))?.to_rgba8();
    validate(&def, sheet.width(), sheet.height())?;
    let acts = load_acts(&def, |name| {
        let found = images.iter().find(|(n, _)| *n == name);
        found
            .map(|&(_, png)| Cow::Borrowed(png))
            .ok_or_else(|| tf!("falta a imagem {name}", "the image {name} is missing"))
    })?;
    Ok(BuddyKind { def, sheet, sounds: sound::load(clips)?, acts, folder: None })
}

fn find_single_png(folder: &Path) -> Result<PathBuf, String> {
    let mut pngs: Vec<PathBuf> = fs::read_dir(folder)
        .map_err(|e| e.to_string())?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("png")))
        .collect();
    match pngs.len() {
        1 => Ok(pngs.remove(0)),
        0 => Err(t!("nenhum .png na pasta", "no .png in the folder").into()),
        _ => Err(t!(
            "mais de um .png na pasta; indique qual em \"sheet\"",
            "more than one .png in the folder; say which one in \"sheet\""
        )
        .into()),
    }
}

/// Maior lado de textura que a GPU aceita (limite padrão do wgpu); acima
/// disso o envio do sheet derrubaria o app.
pub const MAX_SHEET_SIDE: u32 = 8192;

/// Os pés e a cabeça ficam dentro do quadro?
fn check_points(owner: &str, feet: Option<Feet>, head: Option<Head>, f: &Frames) -> Result<(), String> {
    let inside = |x: f32, y: f32| (0.0..=f.width as f32).contains(&x) && (0.0..=f.height as f32).contains(&y);
    let bad = [("feet", feet.map(|p| (p.x, p.y))), ("head", head.map(|p| (p.x, p.y.unwrap_or(0.0))))]
        .into_iter()
        .find(|(_, point)| point.is_some_and(|(x, y)| !inside(x, y)));
    bad.map_or(Ok(()), |(name, _)| {
        Err(tf!(
            "{owner}{name} precisa ficar dentro do quadro de {}x{} px",
            "{owner}{name} must be inside the {}x{} px frame",
            f.width,
            f.height
        ))
    })
}

/// Confere os números e se as animações cabem dentro da imagem.
pub fn validate(def: &BuddyDef, sheet_w: u32, sheet_h: u32) -> Result<(), String> {
    let f = &def.frames;
    if sheet_w > MAX_SHEET_SIDE || sheet_h > MAX_SHEET_SIDE {
        return Err(tf!(
            "a imagem tem {sheet_w}x{sheet_h} px; o máximo é {MAX_SHEET_SIDE} px por lado",
            "the image is {sheet_w}x{sheet_h} px; the limit is {MAX_SHEET_SIDE} px per side"
        ));
    }
    if f.width == 0 || f.height == 0 {
        return Err(t!(
            "frames.width e frames.height precisam ser maiores que 0",
            "frames.width and frames.height must be greater than 0"
        )
        .into());
    }
    // Fora destes limites nada se veria, e alguns valores derrubariam o app.
    let s = def.sleep;
    let numbers = [
        ("speed", def.speed, 10_000.0),
        ("padding", def.padding, 10_000.0),
        ("scale", def.scale, 64.0),
        ("sleep.max", s.max, 86_400.0),
        ("cursor.radius", def.cursor.radius, 10_000.0),
        ("climb.jump", def.climb.jump, 10_000.0),
    ];
    if let Some((name, _, most)) = numbers.iter().find(|(_, value, most)| value > most) {
        return Err(tf!("{name}: o máximo é {most}", "{name}: the limit is {most}"));
    }
    if def.steps.min == 0 || def.steps.min > def.steps.max {
        return Err(t!("steps precisa ter 1 <= min <= max", "steps needs 1 <= min <= max").into());
    }
    if def.speed < 0.0 || def.padding < 0.0 || def.scale <= 0.0 {
        return Err(t!(
            "speed e padding não podem ser negativos, e scale precisa ser maior que 0",
            "speed and padding cannot be negative, and scale must be greater than 0"
        )
        .into());
    }
    if !((0.0..=1.0).contains(&s.chance) && s.min > 0.0 && s.min <= s.max) {
        return Err(t!(
            "sleep precisa ter 0 <= chance <= 1 e 0 < min <= max",
            "sleep needs 0 <= chance <= 1 and 0 < min <= max"
        )
        .into());
    }

    let c = def.climb;
    if !(def.cursor.radius >= 0.0 && (0.0..=1.0).contains(&c.chance) && c.jump >= 0.0) {
        return Err(t!(
            "cursor.radius e climb.jump não podem ser negativos, e climb.chance vai de 0 a 1",
            "cursor.radius and climb.jump cannot be negative, and climb.chance goes from 0 to 1"
        )
        .into());
    }

    if !(0.0..=1.0).contains(&def.cursor.attack) {
        return Err(t!("cursor.attack vai de 0 a 1", "cursor.attack goes from 0 to 1").into());
    }

    if !(0.0..=1.0).contains(&def.catch) {
        return Err(t!("catch vai de 0 a 1", "catch goes from 0 to 1").into());
    }

    check_points("", def.feet, def.head, f)?;

    if let Some(h) = def.hitbox {
        if [h.x, h.y, h.width, h.height].iter().any(|v| v.abs() > MAX_SHEET_SIDE as f32) {
            return Err(tf!("hitbox: o máximo é {MAX_SHEET_SIDE} px", "hitbox: the limit is {MAX_SHEET_SIDE} px"));
        }
        if h.width <= 0.0 || h.height <= 0.0 {
            return Err(t!(
                "hitbox: width e height precisam ser maiores que 0",
                "hitbox: width and height must be greater than 0"
            )
            .into());
        }
        let (w, h_frame) = (f.width as f32, f.height as f32);
        if h.x >= w || h.y >= h_frame || h.x + h.width <= 0.0 || h.y + h.height <= 0.0 {
            return Err(tf!(
                "hitbox está toda fora do quadro de {}x{} px",
                "hitbox is entirely outside the {}x{} px frame",
                f.width,
                f.height
            ));
        }
    }

    for (name, anim) in ANIM_NAMES.into_iter().zip(f.anims()) {
        let Some(a) = anim else { continue };
        if a.count == 0 || a.fps <= 0.0 {
            return Err(tf!(
                "frames.{name}: count e fps precisam ser maiores que 0",
                "frames.{name}: count and fps must be greater than 0"
            ));
        }
        if a.sound_frame >= a.count {
            return Err(tf!(
                "frames.{name}: sound_frame vai de 0 a {}",
                "frames.{name}: sound_frame goes from 0 to {}",
                a.count - 1
            ));
        }
        check_points(&format!("frames.{name}."), a.feet, a.head, f)?;
        if a.fps > 1000.0 {
            return Err(tf!("frames.{name}: o máximo de fps é 1000", "frames.{name}: the fps limit is 1000"));
        }
        // Em 64 bits: um número enorme no arquivo não pode dar a volta.
        let right = (u64::from(a.start) + u64::from(a.count)) * u64::from(f.width);
        let bottom = (u64::from(a.row) + 1) * u64::from(f.height);
        if right > sheet_w.into() || bottom > sheet_h.into() {
            return Err(tf!(
                "frames.{name} vai até {right}x{bottom} px, mas a imagem tem {sheet_w}x{sheet_h} px",
                "frames.{name} reaches {right}x{bottom} px, but the image is {sheet_w}x{sheet_h} px"
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn def(json: &str) -> BuddyDef {
        serde_json::from_str(json).unwrap()
    }

    const MINIMAL: &str = r#"{
        "name": "Teste",
        "speed": 50,
        "steps": { "min": 2, "max": 5 },
        "frames": { "width": 32, "height": 32, "walk": { "row": 1, "count": 6, "fps": 10 } }
    }"#;

    #[test]
    fn absurd_numbers_are_rejected_without_overflow() {
        for (good, bad) in [
            ("\"count\": 6", "\"start\": 4294967295, \"count\": 6"),
            ("\"row\": 1", "\"row\": 4294967295"),
            ("\"count\": 6", "\"count\": 6, \"sound_frame\": 6"),
            ("\"fps\": 10", "\"fps\": 1e30"),
            ("\"speed\": 50", "\"speed\": 1e30"),
            ("\"speed\": 50", "\"scale\": 1000, \"speed\": 50"),
            ("\"speed\": 50", "\"cursor\": { \"attack\": 1.5 }, \"speed\": 50"),
            ("\"speed\": 50", "\"sleep\": { \"max\": 1e30 }, \"speed\": 50"),
        ] {
            assert!(validate(&def(&MINIMAL.replace(good, bad)), 192, 64).is_err(), "{bad}");
        }
    }

    #[test]
    fn defaults_are_applied() {
        let d = def(MINIMAL);
        assert_eq!(d.anchor, Anchor::Bottom);
        assert_eq!(d.frames.facing, Facing::Right);
        assert_eq!(d.scale, 1.0);
        assert!(d.frames.idle.is_none());
        assert!((d.frames.walk.cycle_secs() - 0.6).abs() < 1e-6);
    }

    #[test]
    fn animation_must_fit_in_sheet() {
        let d = def(MINIMAL);
        assert!(validate(&d, 192, 64).is_ok()); // 6 x 32 = 192, linha 1 vai até 64
        assert!(validate(&d, 160, 64).is_err());
        assert!(validate(&d, 192, 32).is_err());
    }

    #[test]
    fn sleep_settings_are_optional_and_checked() {
        assert_eq!(def(MINIMAL).sleep, Sleep::default());
        let with = |sleep: &str| def(&MINIMAL.replace("\"speed\"", &format!("\"sleep\": {sleep}, \"speed\"")));
        let never = with(r#"{ "chance": 0 }"#);
        assert_eq!(never.sleep, Sleep { chance: 0.0, ..Sleep::default() });
        assert!(validate(&never, 192, 64).is_ok());
        for bad in [r#"{ "chance": 1.5 }"#, r#"{ "min": 0 }"#, r#"{ "min": 9, "max": 8 }"#] {
            assert!(validate(&with(bad), 192, 64).is_err(), "{bad}");
        }
    }

    #[test]
    fn hitbox_is_optional_and_checked() {
        assert_eq!(def(MINIMAL).hitbox, None);
        let with = |x: f32, w: f32| {
            let hitbox = format!(r#""hitbox": {{ "x": {x}, "y": 4, "width": {w}, "height": 10 }}, "speed""#);
            def(&MINIMAL.replace("\"speed\"", &hitbox))
        };
        assert!(validate(&with(-8.0, 48.0), 192, 64).is_ok()); // passa dos dois lados
        for (x, w) in [(0.0, 0.0), (0.0, -5.0), (32.0, 10.0), (-10.0, 10.0)] {
            assert!(validate(&with(x, w), 192, 64).is_err(), "x {x}, width {w}");
        }
    }

    #[test]
    fn hitbox_has_round_ends() {
        for (h, tip) in [
            (Hitbox { x: 0.0, y: 0.0, width: 30.0, height: 10.0 }, [0.5, 5.0]), // deitada
            (Hitbox { x: 0.0, y: 0.0, width: 10.0, height: 30.0 }, [5.0, 0.5]), // em pé
            (Hitbox { x: 0.0, y: 0.0, width: 10.0, height: 10.0 }, [0.5, 5.0]), // círculo
        ] {
            assert!(h.contains(tip) && h.contains([h.width / 2.0, h.height / 2.0]), "{h:?}");
            assert!(!h.contains([1.0, 1.0]) && !h.contains([h.width - 1.0, h.height - 1.0]), "{h:?}");
        }
    }

    #[test]
    fn optional_animations_must_fit_too() {
        let d = def(&MINIMAL.replace("\"walk\"", r#""sleep": { "row": 2, "count": 4, "fps": 2 }, "walk""#));
        assert!(validate(&d, 192, 96).is_ok());
        assert!(validate(&d, 192, 64).is_err());
    }

    #[test]
    fn unknown_fields_are_rejected() {
        for (good, bad) in [("\"speed\"", "\"sped\""), ("\"walk\"", "\"wlak\": null, \"walk\"")] {
            assert!(serde_json::from_str::<BuddyDef>(&MINIMAL.replace(good, bad)).is_err());
        }
    }

    #[test]
    fn without_a_walk_it_never_leaves_its_place() {
        let plant = def(&MINIMAL.replace("\"walk\"", "\"idle\""));
        assert!(plant.frames.rooted && !def(MINIMAL).frames.rooted);
        assert_eq!(plant.frames.idle, Some(plant.frames.walk));
        // Gravado de novo, continua sem ela.
        let again = serde_json::to_string(&plant).unwrap();
        assert!(!again.contains("walk") && def(&again).frames.rooted);
        let none = MINIMAL.replace("\"walk\"", "\"fall\"");
        assert!(serde_json::from_str::<BuddyDef>(&none).unwrap_err().to_string().contains("idle"));
    }

    #[test]
    fn acts_have_their_own_picture_and_frame_size() {
        let act = |json: &str| {
            let acts = format!(r#""acts": {{ "die": {json} }}, "speed""#);
            let json =
                MINIMAL.replace("\"speed\"", &acts).replace("\"row\": 1, \"count\": 6", "\"row\": 0, \"count\": 2");
            let png: &'static [u8] = crate::library::tests::png(64, 32).leak();
            parse_buddy(&json, png, &[], &[("die.png", png)])
                .map(|k| (k.acts[&Act::Die].size, k.def.acts[&Act::Die].secs()))
        };
        // 64x32: três quadros de 20x15 numa linha e três na outra.
        let good = r#"{ "sheet": "die.png", "width": 20, "height": 15, "count": 6, "fps": 3 }"#;
        assert_eq!(act(good), Ok(((64, 32), 2.0)));
        for (from, to) in [
            ("\"count\": 6", "\"count\": 7"),
            ("\"count\": 6", "\"count\": 0"),
            ("\"fps\": 3", "\"fps\": 0"),
            ("\"fps\": 3", "\"fps\": 3, \"sound_frame\": 6"),
            ("\"fps\": 3", "\"fps\": 3, \"feet\": { \"x\": 21, \"y\": 1 }"),
            ("die.png", "outra.png"),
        ] {
            assert!(act(&good.replace(from, to)).unwrap_err().contains("die"), "{to}");
        }
    }

    #[test]
    fn app_config_defaults() {
        let c: AppConfig = serde_json::from_str("{}").unwrap();
        assert_eq!((c.min_buddies, c.max_buddies, c.max_fps), (1, 3, Some(30.0)));
        assert!(c.interactive && c.hide_on_fullscreen && c.dpi_scaling);
        assert_eq!(c.lifetime, Some(SecsRange { min: 60.0, max: 180.0 }));
    }

    #[test]
    fn extras_can_be_switched_one_by_one() {
        let c: AppConfig = serde_json::from_str(r#"{ "extras": { "ball": false } }"#).unwrap();
        assert_eq!(c.extras, Extras { ball: false, ..Extras::default() });
        assert!(!c.extras.sounds); // só os sons vêm desligados
    }

    #[test]
    fn volume_is_optional_and_checked() {
        let parse = |text: &str| parse_app_config(text, "teste");
        // Um arquivo de quando havia pomodoro ainda vale.
        assert_eq!(parse(r#"{ "pomodoro": { "work": 50 } }"#).unwrap(), AppConfig::default());
        assert_eq!(parse(r#"{ "music": { "on": false } }"#).unwrap().music, MusicConfig { on: false, volume: 0.3 });
        for bad in [r#"{ "volume": 1.5 }"#, r#"{ "volume": -1 }"#, r#"{ "music": { "volume": 2 } }"#] {
            assert!(parse(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_buddy_folder_can_have_its_own_sounds() {
        let folder = std::env::temp_dir().join(format!("desktop-buddy-sounds-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("oi.wav"), sound::tests::sample()).unwrap();
        let with = |sounds: &str| def(&MINIMAL.replace("\"speed\"", &format!("\"sounds\": {sounds}, \"speed\"")));
        let sounds = load_sounds(&folder, &with(r#"{ "pet": "oi.wav", "land": null }"#)).unwrap();
        assert_eq!(*sounds[&Sound::Pet], Wav::parse(&sound::tests::sample()).unwrap());
        assert_eq!(*sounds[&Sound::Land], Wav::default());
        let error = load_sounds(&folder, &with(r#"{ "pet": "outro.wav" }"#)).unwrap_err();
        assert!(error.contains("outro.wav"), "{error}");
        fs::remove_dir_all(&folder).unwrap();
        let unknown = MINIMAL.replace("\"speed\"", r#""sounds": { "miau": null }, "speed""#);
        assert!(serde_json::from_str::<BuddyDef>(&unknown).is_err());
    }

    #[test]
    fn feet_and_head_must_be_inside_the_frame() {
        let check = |json: String| validate(&def(&json), 192, 64);
        let buddy = |point: &str| check(MINIMAL.replace("\"speed\"", &format!("{point}, \"speed\"")));
        let walk = |point: &str| check(MINIMAL.replace("\"row\"", &format!("{point}, \"row\"")));
        for good in [r#""feet": { "x": 9, "y": 32 }"#, r#""head": { "x": 9 }"#, r#""head": { "x": 9, "y": 0 }"#] {
            assert_eq!((buddy(good), walk(good)), (Ok(()), Ok(())), "{good}");
        }
        for bad in [r#""feet": { "x": 9, "y": 33 }"#, r#""head": { "x": -1 }"#, r#""head": { "x": 9, "y": 40 }"#] {
            assert!(buddy(bad).is_err(), "{bad}");
            assert!(walk(bad).unwrap_err().starts_with("frames.walk."), "{bad}");
        }
    }

    #[test]
    fn base_dir_prefers_the_executable_folder() {
        let root = std::env::temp_dir().join(format!("desktop-buddy-base-{}", std::process::id()));
        let (exe, cwd, empty) = (root.join("exe"), root.join("cwd"), root.join("empty"));
        fs::create_dir_all(exe.join("buddies")).unwrap();
        fs::create_dir_all(cwd.join("buddies")).unwrap();
        fs::create_dir_all(&empty).unwrap();

        assert_eq!(pick_base_dir(Some(exe.clone()), cwd.clone()), exe); // instalado
        assert_eq!(pick_base_dir(Some(exe.clone()), empty.clone()), exe); // atalho, autostart
        assert_eq!(pick_base_dir(Some(empty.clone()), cwd.clone()), cwd); // cargo run
        assert_eq!(pick_base_dir(Some(empty.clone()), root.clone()), empty); // em nenhuma
        assert_eq!(pick_base_dir(None, cwd.clone()), cwd);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn lifetime_null_means_forever() {
        let c: AppConfig = serde_json::from_str(r#"{ "lifetime": null }"#).unwrap();
        assert_eq!(c.lifetime, None);
    }
}
