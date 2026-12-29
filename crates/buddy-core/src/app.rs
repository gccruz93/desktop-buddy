//! Estado da aplicação e loop de eventos.
//!
//! ## Ritmo de quadros (igual ao desktop-rain)
//! Cada monitor tem o seu prazo (`Overlay::next_frame`): `max_fps` do
//! `config.json` (padrão 30), ou a taxa dele se for menor. O loop
//! dorme até o prazo mais próximo, atualiza os buddies e desenha só os
//! monitores que estão no prazo e em que algo mudou desde o último quadro
//! (buddy parado ou dormindo troca de desenho poucas vezes por segundo).
//!
//! ## Rotação de buddies
//! Cada buddy ocupa um "espaço" ([`Slot`]). Quando o tempo de vida acaba ele
//! some, e o espaço espera `respawn_delay` antes de nascer outro (tipo e
//! monitor sorteados). A cada saída a quantidade-alvo é sorteada de novo
//! entre `min_buddies` e `max_buddies`, então a população varia nessa faixa.
//! Chamar ou remover alguém pela janela de configurações fixa a quantidade no
//! valor escolhido (os tipos continuam alternando) até mudar a faixa ou
//! restaurar o padrão, inclusive nas próximas vezes que o app abrir
//! ([`state`]).
//!
//! ## Pausar e esconder
//! Pausado, ninguém se mexe e nada é desenhado (só um quadro quando algo muda
//! na tela): o loop acorda uma vez por segundo para olhar monitores e tela
//! cheia. Escondido pelo usuário, o loop só acorda com eventos.
//!
//! ## Configurações
//! A janela ([`settings`]) manda a configuração inteira a cada mudança, e ela
//! vale na hora ([`App::configure`]). O `config.json` não é alterado: o que
//! foi escolhido fica no `state.json`.
//!
//! ## Editor e pacotes
//! O editor ([`editor`](crate::editor)) e os pacotes ([`pack`]) gravam em
//! `buddies/`, e o app relê a pasta. Perguntas e resultados dos pacotes
//! aparecem na janela de configurações ([`Message`]).
//!
//! ## Extras
//! Bateria, processador e Não Perturbe são lidos a cada 2 segundos
//! ([`computer`]).
//!
//! ## Interação
//! As janelas deixam o mouse atravessar. Quando o cursor passa por cima de
//! um pixel visível de um buddy, a janela daquele monitor passa a receber o mouse; assim o
//! clique vai para nós e não para a janela de baixo. Ao arrastar, todas
//! recebem, para o buddy poder trocar de monitor.
//!
//! ## Mudanças nos monitores
//! Uma vez por segundo, a lista de monitores ([`monitors`]) é comparada com as
//! janelas: monitor novo ganha janela, monitor desligado perde a sua, e
//! resolução ou barra de tarefas alterada reposiciona tudo. Os buddies vão
//! junto, sem sobrar ninguém fora da tela. Sem nenhum monitor (suspensão,
//! acesso remoto), nada muda até algum voltar.
//!
//! ## GPU
//! Se ela cai (driver atualizado ou reiniciado, acesso remoto), as janelas
//! continuam, os buddies ficam parados e outra é criada assim que possível.
//!
//! ## Janelas dos outros programas
//! Lidas uma vez por segundo, ou cinco quando algum buddy está em cima de uma
//! ou no ar ([`windows`]). A mesma leitura serve para eles subirem
//! ([`ledges`]) e para a tela cheia. A janela em que alguém está é seguida a
//! cada quadro: arrastada, ele vai junto.
//!
//! ## Tela cheia
//! A cada leitura das janelas ([`fullscreen`]), a janela de cada monitor coberto por
//! um app em tela cheia é escondida e deixa de ser desenhada. Com todos
//! escondidos, os buddies ficam parados até algum voltar.

use std::borrow::Cow;
use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use image::RgbaImage;
use rand::rngs::StdRng;
use rand::{Rng, SeedableRng};
use winit::application::ApplicationHandler;
use winit::event::{ElementState, MouseButton, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoopProxy};
use winit::window::WindowId;

use crate::AppInfo;
use crate::art;
use crate::behaviors::{Actor, Behaviors};
use crate::buddy::toys::Edge;
use crate::buddy::{Buddy, Rect, Rhythm};
use crate::collection::{Collection, Progress};
use crate::computer::Computer;
use crate::config::{self, Act, Anchor, AppConfig, BuddyKind};
use crate::cursors;
use crate::debug;
use crate::decor;
use crate::dialogs::{self, Ask};
use crate::editor::{Editor, Unfinished};
use crate::fullscreen;
use crate::gpu::Gpu;
use crate::input;
use crate::lang;
use crate::ledges::{self, Ledge};
use crate::library::{self, Bundle};
use crate::maps::{self, Map};
use crate::monitors::{self, Monitor};
use crate::music::{Music, Wish};
use crate::overlay::{self, Overlay};
use crate::pack;
use crate::pane::Pane;
use crate::perf::{Part, Perf};
use crate::sayings::Talker;
use crate::scene::{Scene, Sheet};
use crate::settings::{Message, Place, Settings, View};
use crate::sound::{Player, Sounds};
use crate::state::{self, Choices};
use crate::system::{self, LocalTime};
use crate::text;
use crate::theme::theme;
use crate::tray::Tray;
use crate::windows::{self, WindowInfo};

/// Limite do passo de tempo, para não "pular" depois de uma pausa.
const MAX_DT: f32 = 0.1;
/// Sem nada na tela (todos esperando renascer): acorda só de vez em quando.
const IDLE_WAKE: Duration = Duration::from_millis(50);
/// De quanto em quanto tempo confere se os monitores mudaram.
const MONITOR_CHECK: Duration = Duration::from_secs(1);
/// De quanto em quanto tempo lê as janelas dos outros programas.
const WINDOW_CHECK: Duration = Duration::from_secs(1);
/// O mesmo, com algum buddy em cima de uma janela ou no ar.
const WINDOW_CHECK_BUSY: Duration = Duration::from_millis(200);
/// Espera entre as tentativas de recriar a GPU.
const GPU_RETRY: Duration = Duration::from_secs(2);
/// Janela de tempo usada para medir a velocidade do arremesso.
const THROW_WINDOW: Duration = Duration::from_millis(80);
/// Até quantos buddies dá para escolher (ou `max_buddies` do arquivo, se maior).
pub const MAX_ADDED: usize = 20;
/// Um buddy em cada quantos nasce dourado.
const RARE_ONE_IN: u32 = 100;

/// Sorteio fixo do `--bench`, para as medições serem comparáveis.
const BENCH_SEED: u64 = 7;
/// Mês sem chapéu e hora sem sono, pelo mesmo motivo.
const BENCH_TIME: LocalTime = LocalTime { month: 3, hour: 15 };

/// Opções da linha de comando.
#[derive(Clone, Copy)]
pub struct Options {
    /// Imprime os quadros por segundo de cada monitor.
    pub fps_log: bool,
    /// Um buddy de cada tipo, sorteio fixo, e o gasto de cada parte no log.
    pub bench: bool,
    /// Já abre mostrando a área clicável.
    pub show_areas: bool,
    /// Já abre com a janela de configurações.
    pub settings: bool,
    /// Já abre com o editor de buddies.
    pub editor: bool,
    /// No lugar do relógio do computador.
    pub fixed_time: Option<LocalTime>,
}

/// Eventos enviados de outras threads para o loop principal.
#[derive(Debug)]
pub enum UserEvent {
    TogglePause,
    ToggleHidden,
    ToggleAreas,
    ThrowBall,
    /// Alguém diz uma frase agora.
    Talk,
    /// Mais um buddy do tipo com este índice.
    Add(usize),
    /// Só os do mapa com este índice, ou todos.
    ChooseMap(Option<usize>),
    /// Liga ou desliga o modo história.
    ToggleStory,
    /// A configuração inteira, com o que mudou.
    Configure(Box<AppConfig>),
    /// Relê `config.json` e `buddies/`.
    Reload,
    /// O mesmo, esquecendo o que foi escolhido.
    Restore,
    OpenFolder,
    /// Clicaram no ícone da bandeja que está neste ponto.
    OpenSettings(Option<[f32; 2]>),
    CloseSettings,
    OpenEditor,
    CloseEditor,
    /// Escolher a imagem do editor, e a escolhida.
    PickImage,
    ImagePicked(PathBuf),
    /// O editor gravou o buddy desta pasta.
    BuddySaved(PathBuf),
    /// Escolher onde gravar o pacote do buddy desta pasta.
    PickExport(PathBuf),
    Export {
        folder: PathBuf,
        to: PathBuf,
    },
    /// Escolher um pacote para instalar.
    PickPack,
    InstallPack(PathBuf),
    /// O que fazer com os buddies do pacote que já existem.
    ResolvePack {
        replace: bool,
    },
    DismissMessage,
    Exit,
}

/// Um lugar para um buddy: ocupado, ou esperando o próximo nascer.
enum Slot {
    /// `dismissed` = sobrava (o usuário baixou o máximo ou trocou de mapa): está sumindo e o espaço não volta.
    Alive {
        id: u64,
        buddy: Box<Buddy>,
        dismissed: bool,
    },
    Waiting {
        secs: f32,
    },
}

/// Quantos espaços contam (os removidos que ainda estão sumindo não).
fn population(slots: &[Slot]) -> usize {
    slots.iter().filter(|s| !matches!(s, Slot::Alive { dismissed: true, .. })).count()
}

/// Remove um buddy: o último que está na tela; sem nenhum, uma espera.
fn remove_one(slots: &mut Vec<Slot>) {
    let alive = slots.iter_mut().rev().find_map(|s| match s {
        Slot::Alive { buddy, dismissed, .. } if !*dismissed => Some((buddy, dismissed)),
        _ => None,
    });
    if let Some((buddy, dismissed)) = alive {
        buddy.dismiss();
        *dismissed = true;
    } else if let Some(i) = slots.iter().rposition(|s| matches!(s, Slot::Waiting { .. })) {
        slots.remove(i);
    }
}

/// O que está na mão do usuário.
#[derive(Clone, Copy, PartialEq)]
enum Held {
    Buddy(u64),
    Ball,
}

/// O que está sendo arrastado e as últimas posições do mouse (para a velocidade).
struct Drag {
    held: Held,
    samples: VecDeque<(Instant, [f32; 2])>,
}

impl Drag {
    /// Velocidade do mouse nos últimos instantes, em pixels por segundo.
    fn velocity(&self) -> [f32; 2] {
        let (Some((t0, p0)), Some((t1, p1))) = (self.samples.front(), self.samples.back()) else {
            return [0.0, 0.0];
        };
        let dt = t1.duration_since(*t0).as_secs_f32();
        if dt < 0.005 {
            return [0.0, 0.0];
        }
        [(p1[0] - p0[0]) / dt, (p1[1] - p0[1]) / dt]
    }
}

pub struct App {
    proxy: EventLoopProxy<UserEvent>,
    instance: wgpu::Instance,
    /// O que vale agora: o do arquivo, ou o escolhido nas configurações.
    config: AppConfig,
    /// O que está no `config.json`.
    file: AppConfig,
    kinds: Vec<BuddyKind>,
    maps: Vec<Map>,
    /// O mapa escolhido; `None` = todos os buddies.
    map: Option<usize>,
    /// Mobs do mapa esperando para renascer: o tipo e quantos segundos faltam.
    cooling: Vec<(usize, f32)>,
    /// Quem é o app e de onde se recarrega a configuração.
    info: AppInfo,

    gpu: Option<Gpu>,
    overlays: Vec<Overlay>,
    tray: Option<Tray>,
    settings: Option<Settings>,
    /// Abrir as configurações assim que houver GPU.
    open_settings: Option<Place>,
    /// O que ela mostra no lugar da aba.
    message: Option<Message>,
    /// Pacote esperando a resposta sobre os buddies que já existem.
    pack: Vec<Bundle>,
    editor: Option<Editor>,
    /// Abrir o editor assim que houver GPU, com o que estava sendo feito.
    open_editor: bool,
    unfinished: Option<Unfinished>,
    slots: Vec<Slot>,
    next_id: u64,
    drag: Option<Drag>,
    /// O buddy sob o cursor.
    hovered: Option<u64>,
    /// O tamanho de cada nome já escrito, pelo tipo e pela escala.
    name_sizes: HashMap<(usize, u32), [f32; 2]>,
    talker: Talker,
    /// O tamanho do quadro de cada frase já dita, em cada escala.
    speech_sizes: HashMap<(usize, u32), [f32; 2]>,
    fixed_time: Option<LocalTime>,
    /// Desenhar por cima onde cada buddy pode ser clicado ([`debug`]).
    show_areas: bool,
    paused: bool,
    /// Escondido pelo usuário (a tela cheia esconde só o monitor dela).
    hidden: bool,
    /// A faixa mudou: chamar ou tirar buddies para caber nela.
    refit: bool,
    /// O que foi escolhido nas configurações, guardado entre execuções ([`state`]).
    choices: Choices,
    /// Quem já apareceu e quem foi capturado no modo história.
    collection: Collection,
    /// O último clique num buddy, e quando.
    last_click: Option<(u64, Instant)>,
    scene: Scene,
    behaviors: Behaviors,
    computer: Computer,
    /// Escondidos pelo Não Perturbe.
    quiet: bool,
    sounds: Player,
    music: Music,
    rng: StdRng,

    last_tick: Instant,
    next_wake: Instant,
    next_gpu_try: Instant,
    next_monitor_check: Instant,
    /// Janelas dos outros programas e quando foram lidas (`None` = ler já).
    windows: Vec<WindowInfo>,
    windows_read: Option<Instant>,
    /// As bordas delas onde dá para subir.
    ledges: Vec<Ledge>,
    /// O último quadro desenhado já estava vazio (dá para parar de desenhar).
    drew_empty: bool,
    /// Pausado: algo mudou na tela e falta desenhar o quadro parado.
    redraw: bool,
    /// `--fps-log`: imprime os quadros por segundo de cada monitor.
    fps_log: Option<Instant>,
    bench: bool,
    perf: Perf,
}

/// Quando um buddy sai, o espaço dele é descartado? Nunca o último: sem
/// nenhum espaço a rotação pararia de vez (acontece com `min_buddies: 0`).
fn frees_slot(others: usize, target: usize) -> bool {
    others >= target.max(1)
}

/// Até quantos buddies dá para ter escolhendo.
fn max_count(config: &AppConfig) -> usize {
    MAX_ADDED.max(config.max_buddies as usize)
}

/// Escala a aplicar aos buddies do monitor com área útil `area`.
fn dpi_of(overlays: &[Overlay], config: &AppConfig, area: Rect) -> f32 {
    let monitor = overlays.iter().find(|o| o.monitor.work == area);
    monitor.filter(|_| config.dpi_scaling).map_or(1.0, |o| o.monitor.scale)
}

/// Altura das letras do nome, em pixels a 100%.
const NAME_HEIGHT: f32 = 13.0;
/// Espaço entre o que fica em cima da cabeça, e o tamanho da barra de vida.
/// As letras das falas, e até onde vai uma linha.
const SPEECH_HEIGHT: f32 = 12.0;
const SPEECH_WIDTH: f32 = 210.0;
const PLATE_GAP: f32 = 4.0;
const HEALTH_SCALE: f32 = 1.0;

/// Faz a imagem de uma das texturas da cena.
fn picture<'a>(kinds: &'a [BuddyKind], talker: &Talker, sheet: Sheet) -> Cow<'a, RgbaImage> {
    let act_pixels = |kind: usize, act| {
        let pixels = kinds[kind].acts.get(&act).map(|art| art.pixels());
        // Conferida ao carregar: só faltaria com o arquivo embutido estragado.
        pixels.and_then(Result::ok).unwrap_or_else(|| RgbaImage::new(1, 1))
    };
    match sheet {
        Sheet::Kind { kind, golden: false } => Cow::Borrowed(&kinds[kind].sheet),
        Sheet::Kind { kind, golden: true } => Cow::Owned(art::golden(&kinds[kind].sheet)),
        Sheet::Act { kind, act, golden: false } => Cow::Owned(act_pixels(kind, act)),
        Sheet::Act { kind, act, golden: true } => Cow::Owned(art::golden(&act_pixels(kind, act))),
        Sheet::Icons => Cow::Owned(art::icon_sheet()),
        Sheet::Outline(kind) => Cow::Owned(debug::outline_sheet(&kinds[kind])),
        Sheet::Pill(kind) => Cow::Owned(debug::pill_sheet(&kinds[kind])),
        Sheet::Name { kind, scale } => Cow::Owned(name_plate(&kinds[kind], scale)),
        Sheet::Speech { line, scale } => Cow::Owned(speech_plate(talker.line(line), scale)),
        Sheet::Health(filled) => Cow::Owned(text::health_bar(filled)),
    }
}

fn name_plate(kind: &BuddyKind, scale: u32) -> RgbaImage {
    let height = (NAME_HEIGHT * scale as f32 / 100.0).round() as i32;
    text::label(kind.def.label(), theme().font.face, height)
}

fn speech_plate(line: &str, scale: u32) -> RgbaImage {
    let [height, width] = [SPEECH_HEIGHT, SPEECH_WIDTH].map(|v| (v * scale as f32 / 100.0).round() as i32);
    text::speech(line, theme().font.face, height, width, &theme().speech)
}

/// Os buddies vivos, para os comportamentos.
fn actors<'a>(
    slots: &'a mut [Slot],
    kinds: &'a [BuddyKind],
    overlays: &[Overlay],
    config: &AppConfig,
) -> Vec<Actor<'a>> {
    slots
        .iter_mut()
        .filter_map(|s| match s {
            Slot::Alive { id, buddy, .. } => {
                let dpi = dpi_of(overlays, config, buddy.work_area());
                Some(Actor { id: *id, kind: &kinds[buddy.kind], buddy, dpi })
            }
            Slot::Waiting { .. } => None,
        })
        .collect()
}

/// O índice do mapa com este nome.
fn find_map(maps: &[Map], name: Option<&str>) -> Option<usize> {
    name.and_then(|name| maps.iter().position(|m| m.name == name))
}

/// Quantos do tipo `kind` ocupam lugar no mapa: vivos ou esperando para renascer.
fn taken(slots: &[Slot], cooling: &[(usize, f32)], kind: usize) -> usize {
    let alive = slots.iter().filter(|s| matches!(s, Slot::Alive { buddy, .. } if buddy.kind == kind)).count();
    alive + cooling.iter().filter(|c| c.0 == kind).count()
}

/// Troca de mapa: quem não é do novo vai embora, e as esperas do antigo acabam.
fn leave_map(slots: &mut Vec<Slot>, new: &Map) {
    slots.retain(|s| matches!(s, Slot::Alive { .. }));
    for slot in slots {
        if let Slot::Alive { buddy, dismissed, .. } = slot
            && !new.has(buddy.kind)
        {
            buddy.dismiss();
            *dismissed = true;
        }
    }
}

/// Cria um buddy do tipo `kind` num monitor sorteado, para ficar `life` segundos.
fn spawn_kind(
    kind: usize,
    kinds: &[BuddyKind],
    overlays: &[Overlay],
    life: impl FnOnce(&mut StdRng) -> Option<f32>,
    rng: &mut StdRng,
) -> Buddy {
    // De preferência num monitor que está aparecendo.
    let mut areas: Vec<Rect> = overlays.iter().filter(|o| !o.hidden).map(|o| o.monitor.work).collect();
    if areas.is_empty() {
        areas = overlays.iter().map(|o| o.monitor.work).collect();
    }
    let area = areas[rng.random_range(0..areas.len())];
    let life = life(rng);
    Buddy::spawn(kind, &kinds[kind].def, area, life, rng)
}

impl App {
    pub fn new(
        proxy: EventLoopProxy<UserEvent>,
        instance: wgpu::Instance,
        info: AppInfo,
        file: AppConfig,
        kinds: Vec<BuddyKind>,
        sounds: Sounds,
        options: Options,
    ) -> Self {
        let choices = if options.bench { Choices::default() } else { state::load(&file) };
        let config = choices.config.unwrap_or(file);
        lang::set(config.language);
        let (maps, errors) = info.content.maps(&kinds);
        if !errors.is_empty() {
            system::warn_async(config::map_message(&errors));
        }
        let talker = Talker::new(&info.content.sayings());
        Self {
            map: find_map(&maps, choices.map.as_deref()),
            maps,
            cooling: Vec::new(),
            proxy,
            instance,
            fixed_time: if options.bench { Some(BENCH_TIME) } else { options.fixed_time },
            refit: false,
            collection: if info.story && !options.bench { Collection::load() } else { Collection::default() },
            last_click: None,
            choices,
            config,
            file,
            kinds,
            info,
            show_areas: options.show_areas,
            paused: false,
            hidden: false,
            redraw: false,
            gpu: None,
            overlays: Vec::new(),
            tray: None,
            settings: None,
            open_settings: options.settings.then_some(Place::Near([f32::MAX; 2])),
            message: None,
            pack: Vec::new(),
            editor: None,
            open_editor: options.editor,
            unfinished: None,
            slots: Vec::new(),
            next_id: 0,
            drag: None,
            hovered: None,
            name_sizes: HashMap::new(),
            talker,
            speech_sizes: HashMap::new(),
            scene: Scene::default(),
            behaviors: Behaviors::default(),
            computer: Computer::default(),
            quiet: false,
            sounds: Player::new(sounds),
            music: Music::default(),
            rng: if options.bench { StdRng::seed_from_u64(BENCH_SEED) } else { StdRng::from_os_rng() },
            last_tick: Instant::now(),
            next_wake: Instant::now(),
            next_gpu_try: Instant::now(),
            next_monitor_check: Instant::now(),
            windows: Vec::new(),
            windows_read: None,
            ledges: Vec::new(),
            drew_empty: false,
            fps_log: (options.fps_log || options.bench).then(Instant::now),
            bench: options.bench,
            perf: if options.bench { Perf::start() } else { Perf::default() },
        }
    }

    /// Cria uma janela por monitor e a GPU compartilhada por todas.
    fn create_overlays(&mut self, event_loop: &ActiveEventLoop) -> Result<(), Box<dyn std::error::Error>> {
        let mut windows = Vec::new();
        for monitor in monitors::enumerate() {
            let name = monitor.name.clone();
            match overlay::open_window(event_loop, monitor) {
                Ok(w) => windows.push(w),
                Err(e) => eprintln!("não foi possível criar janela no monitor {name}: {e}"),
            }
        }
        if windows.is_empty() {
            return Err(t!("nenhum monitor disponível", "no monitor available").into());
        }

        self.overlays = windows.into_iter().map(Overlay::new).collect();
        self.attach_gpu()
    }

    /// Cria a GPU e liga as janelas a ela. As que ela não aceita são fechadas.
    fn attach_gpu(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        let surfaces = self
            .overlays
            .iter()
            .map(|o| self.instance.create_surface(o.window.clone()))
            .collect::<Result<Vec<_>, _>>()?;
        let gpu = Gpu::new(&self.instance, surfaces.first().ok_or(t!("nenhuma janela", "no window"))?)?;
        for (overlay, surface) in self.overlays.iter_mut().zip(surfaces) {
            overlay.attach(&gpu, surface);
        }
        if !self.overlays.iter().any(Overlay::is_attached) {
            return Err(t!("a GPU não aceita nenhuma das janelas", "the GPU does not accept any of the windows").into());
        }
        self.overlays.retain(Overlay::is_attached);
        self.gpu = Some(gpu);
        Ok(())
    }

    /// Se a GPU caiu, cria outra. Durante uma atualização de driver isso pode
    /// demorar: tenta de novo a cada [`GPU_RETRY`]. `false` = ainda sem GPU.
    fn recover_gpu(&mut self, event_loop: &ActiveEventLoop, now: Instant) -> bool {
        if self.gpu.as_ref().is_some_and(|g| !g.is_lost()) {
            return true;
        }
        if now < self.next_gpu_try {
            return false;
        }
        self.next_gpu_try = now + GPU_RETRY;
        // Tudo da GPU antiga sai antes de criar a nova.
        if let Some(settings) = self.settings.take() {
            self.open_settings = Some(settings.place());
        }
        if let Some(editor) = self.editor.take() {
            (self.unfinished, self.open_editor) = (Some(editor.suspend()), true);
        }
        self.overlays.iter_mut().for_each(Overlay::detach);
        self.gpu = None;
        self.instance = crate::gpu::create_instance(event_loop.owned_display_handle());
        match self.attach_gpu() {
            Ok(()) => eprintln!("GPU recriada"),
            Err(e) => {
                eprintln!("ainda sem GPU: {e}");
                return false;
            }
        }
        self.last_tick = now;
        self.next_monitor_check = now;
        self.overlays.iter_mut().for_each(|o| o.next_frame = now);
        self.invalidate();
        true
    }

    // ---- monitores ----

    /// Cria a janela e a superfície de um monitor ligado com o app aberto.
    fn add_overlay(
        &self,
        event_loop: &ActiveEventLoop,
        gpu: &Gpu,
        monitor: Monitor,
    ) -> Result<Overlay, Box<dyn std::error::Error>> {
        let window = overlay::open_window(event_loop, monitor)?;
        let surface = self.instance.create_surface(window.window.clone())?;
        let mut overlay = Overlay::new(window);
        if !overlay.attach(gpu, surface) {
            return Err(t!("a GPU não aceita a janela", "the GPU does not accept the window").into());
        }
        Ok(overlay)
    }

    /// Ajusta janelas e buddies aos monitores de agora.
    fn update_monitors(&mut self, event_loop: &ActiveEventLoop, now: Instant) {
        if now < self.next_monitor_check {
            return;
        }
        self.next_monitor_check = now + MONITOR_CHECK;
        if let Some(gpu) = &self.gpu {
            gpu.check();
        }
        let current = monitors::enumerate();
        // Sem monitores (suspensão, acesso remoto): espera algum voltar.
        let Some(gpu) = self.gpu.as_ref().filter(|_| !current.is_empty()) else { return };

        let old: Vec<Monitor> = self.overlays.iter().map(|o| o.monitor.clone()).collect();
        if current.len() != old.len() || current.iter().any(|m| !old.contains(m)) {
            let added: Vec<Overlay> = current
                .iter()
                .filter(|m| !old.iter().any(|o| o.name == m.name))
                .filter_map(|m| {
                    self.add_overlay(event_loop, gpu, m.clone())
                        .inspect_err(|e| eprintln!("não foi possível criar janela no monitor {}: {e}", m.name))
                        .ok()
                })
                .collect();
            // Nunca fica sem nenhuma janela: se nada serve, tenta de novo depois.
            if added.is_empty() && !old.iter().any(|o| current.iter().any(|m| m.name == o.name)) {
                return;
            }
            // Atualiza as que continuam e fecha as dos monitores desligados.
            self.overlays.retain_mut(|o| match current.iter().find(|m| m.name == o.monitor.name) {
                Some(m) => {
                    o.monitor = m.clone();
                    true
                }
                None => false,
            });
            self.overlays.extend(added);
        }
        let mut moved = false;
        for o in &mut self.overlays {
            moved |= o.fit(gpu);
        }
        let new: Vec<Monitor> = self.overlays.iter().map(|o| o.monitor.clone()).collect();
        // Nada mudou (ou a janela do monitor novo falhou): não mexe em ninguém.
        if !moved && new == old {
            return;
        }
        eprintln!("monitores atualizados: {new:?}");
        self.behaviors.refresh();
        for slot in &mut self.slots {
            if let Slot::Alive { buddy, .. } = slot {
                let area = monitors::new_home(buddy.work_area(), &old, &new);
                buddy.relocate(&self.kinds[buddy.kind].def, area);
                buddy.set_dpi(&self.kinds[buddy.kind].def, dpi_of(&self.overlays, &self.config, area));
            }
        }
        let (overlays, config) = (&self.overlays, &self.config);
        self.behaviors.toys.relocate(|area| {
            let area = monitors::new_home(area, &old, &new);
            (area, dpi_of(overlays, config, area))
        });
        // A janela que recebia o mouse pode ter sumido, e o "soltar" com ela:
        // larga o buddy (sem arremessar) num lugar válido.
        if let Some(drag) = &mut self.drag {
            drag.samples.clear();
            self.end_drag();
        }
        for o in &mut self.overlays {
            o.next_frame = now;
        }
        self.invalidate();
        self.windows_read = None;
    }

    /// O que está na tela ficou velho: desenhar de novo.
    fn invalidate(&mut self) {
        self.drew_empty = false;
        self.redraw = true;
        self.overlays.iter_mut().for_each(Overlay::invalidate);
    }

    // ---- população ----

    fn current_map(&self) -> Option<&Map> {
        self.map.and_then(|i| self.maps.get(i))
    }

    fn population_range(&self) -> (usize, usize) {
        maps::population_range(&self.config, self.current_map())
    }

    fn target_count(&mut self) -> usize {
        let (min, max) = self.population_range();
        self.rng.random_range(min..=max)
    }

    fn respawn_delay(&mut self) -> f32 {
        let delay = self.current_map().map_or(self.config.respawn_delay, |m| m.respawn);
        delay.sample(&mut self.rng)
    }

    /// Alguém do tipo `kind` saiu: quanto o lugar dele espera pelo próximo.
    fn vacate(&mut self, kind: usize) -> f32 {
        let Some(map) = self.map.and_then(|i| self.maps.get(i)) else { return self.respawn_delay() };
        let (own, place) = map.respawn(kind, &mut self.rng);
        self.cooling.push((kind, own));
        place
    }

    /// Alguém sorteado. Com todos do mapa no limite, o lugar continua esperando.
    fn new_slot(&mut self) -> Slot {
        let kind = match self.map.and_then(|i| self.maps.get(i)) {
            Some(map) => map.draw(|kind| taken(&self.slots, &self.cooling, kind), &mut self.rng),
            None => Some(self.rng.random_range(0..self.kinds.len())),
        };
        kind.map_or(Slot::Waiting { secs: 0.0 }, |kind| self.new_slot_of(kind))
    }

    /// Escolhido pelo usuário: só os do mapa `map`, ou todos.
    fn choose_map(&mut self, map: Option<usize>) {
        let map = map.filter(|&i| i < self.maps.len());
        if map == self.map {
            return;
        }
        self.map = map;
        self.open_map();
        self.choices.map = self.current_map().map(|m| m.name.clone());
        if let Some(map) = map {
            // Quem está na mão pode ter de ir embora.
            self.end_drag();
            leave_map(&mut self.slots, &self.maps[map]);
        }
        self.renew_lives();
        self.refit = true;
        self.save_choices();
        self.invalidate();
    }

    /// Sorteia de novo quanto tempo cada um ainda fica.
    fn renew_lives(&mut self) {
        let map = self.map.and_then(|i| self.maps.get(i));
        for slot in &mut self.slots {
            let Slot::Alive { buddy, .. } = slot else { continue };
            buddy.set_life(match map {
                Some(map) => map.life(buddy.kind, &mut self.rng),
                None => self.config.lifetime.map(|r| r.sample(&mut self.rng)),
            });
        }
    }

    fn new_slot_of(&mut self, kind: usize) -> Slot {
        let map = self.map.and_then(|i| self.maps.get(i));
        let life = |rng: &mut StdRng| match map {
            Some(map) => map.life(kind, rng),
            None => self.config.lifetime.map(|r| r.sample(rng)),
        };
        let mut buddy = spawn_kind(kind, &self.kinds, &self.overlays, life, &mut self.rng);
        let dpi = dpi_of(&self.overlays, &self.config, buddy.work_area());
        buddy.set_dpi(&self.kinds[buddy.kind].def, dpi);
        buddy.set_ledges(&self.kinds[buddy.kind].def, &self.ledges);
        buddy.rare = !self.bench && self.rng.random_ratio(1, RARE_ONE_IN);
        self.next_id += 1;
        Slot::Alive { id: self.next_id, buddy: Box::new(buddy), dismissed: false }
    }

    /// Chamado pelo usuário, os limites de cada mob do mapa não contam, e um que
    /// não é dele também vem. É um a mais: quando sai, a quantidade volta à faixa.
    fn add_buddy(&mut self, kind: usize) {
        let limit = max_count(&self.config);
        if kind >= self.kinds.len() || population(&self.slots) >= limit {
            return;
        }
        // No modo história, só se escolhe quem já foi capturado.
        if self.collection.story && self.progress(kind) != Progress::Caught {
            return;
        }
        let slot = self.new_slot_of(kind);
        self.slots.push(slot);
    }

    /// Leva a quantidade para dentro da faixa, depois que ela mudou.
    fn fit_population(&mut self) {
        if !std::mem::take(&mut self.refit) || self.kinds.is_empty() {
            return;
        }
        let (min, max) = self.population_range();
        while population(&self.slots) > max {
            remove_one(&mut self.slots);
        }
        // Pelo menos um, para a rotação não parar.
        while population(&self.slots) < min.max(1).min(max) {
            let slot = self.new_slot();
            self.slots.push(slot);
        }
    }

    /// O mapa acabou de abrir: as esperas recomeçam, com as dos raros dele.
    fn open_map(&mut self) {
        let map = self.map.and_then(|i| self.maps.get(i));
        self.cooling = map.map(|m| m.opening(&mut self.rng)).unwrap_or_default();
    }

    /// Primeira leva de buddies, ao iniciar.
    fn spawn_initial(&mut self) {
        self.open_map();
        if self.kinds.is_empty() || self.config.max_buddies == 0 {
            return;
        }
        if self.bench {
            for kind in 0..self.kinds.len() {
                let slot = self.new_slot_of(kind);
                self.slots.push(slot);
            }
            return;
        }
        // Pelo menos um, senão a rotação nunca começaria.
        let count = self.target_count().max(1);
        for _ in 0..count {
            let slot = self.new_slot();
            self.slots.push(slot);
        }
    }

    /// Avança buddies e esperas; troca quem sumiu por uma espera.
    fn update_slots(&mut self, dt: f32) {
        self.fit_population();
        let mut gone = Vec::new();
        let rhythm = if self.config.extras.system && self.computer.low_battery() {
            Rhythm::SLEEPY
        } else if self.config.extras.bedtime {
            Rhythm::at(self.time().hour)
        } else {
            Rhythm::NORMAL
        };
        let sweating = self.config.extras.system && self.computer.busy();
        for (i, slot) in self.slots.iter_mut().enumerate() {
            match slot {
                Slot::Alive { buddy, .. } => {
                    buddy.rhythm = rhythm;
                    buddy.set_sweating(sweating);
                    buddy.moody = self.config.extras.mood;
                    buddy.update(dt, &self.kinds[buddy.kind].def, &mut self.rng);
                    if self.config.extras.balloons {
                        buddy.maybe_emote(dt, art::emotes(), &mut self.rng);
                    }
                    if buddy.is_gone() {
                        gone.push(i);
                    }
                }
                Slot::Waiting { secs } => *secs -= dt,
            }
        }

        self.cooling.retain_mut(|(_, secs)| {
            *secs -= dt;
            *secs > 0.0
        });

        // Esperas que acabaram: nasce alguém.
        for i in 0..self.slots.len() {
            if matches!(self.slots[i], Slot::Waiting { secs } if secs <= 0.0) {
                self.slots[i] = self.new_slot();
            }
        }

        // Quem sumiu: sorteia de novo quantos deve haver. Se sobra espaço,
        // este vira uma espera; se falta, abre esperas novas. Quem foi
        // removido pelo usuário só sai.
        let mut remove = Vec::new();
        let mut freed = 0;
        for i in gone {
            let Slot::Alive { buddy, dismissed, .. } = &self.slots[i] else { continue };
            if *dismissed {
                remove.push(i);
                continue;
            }
            let secs = self.vacate(buddy.kind);
            let target = self.target_count();
            let others = population(&self.slots) - freed - 1;
            if frees_slot(others, target) {
                remove.push(i);
                freed += 1;
            } else {
                self.slots[i] = Slot::Waiting { secs };
                for _ in others + 1..target {
                    let secs = self.respawn_delay();
                    self.slots.push(Slot::Waiting { secs });
                }
            }
        }
        for i in remove.into_iter().rev() {
            self.slots.remove(i);
        }
    }

    // ---- comportamentos ----

    /// Mouse e encontros (ver [`behaviors`]).
    fn update_behaviors(&mut self, dt: f32) {
        let (overlays, config) = (&self.overlays, &self.config);
        let mut actors = actors(&mut self.slots, &self.kinds, overlays, config);

        // Arrastando, ou sobre um monitor escondido, o mouse não conta.
        let cursor = input::cursor_position().filter(|c| {
            self.drag.is_none() && !overlays.iter().any(|o| o.hidden && o.monitor.rect.contains(c[0], c[1]))
        });
        self.behaviors.tick(&config.behaviors, self.config.extras.friends, dt, cursor, &mut actors, &mut self.rng);
    }

    // ---- extras ----

    /// De vez em quando, um dos que estão à vista diz uma frase.
    fn chat(&mut self, dt: f32) {
        if !self.config.extras.talk || self.bench || !self.talker.tick(dt, &mut self.rng) {
            return;
        }
        self.say_something();
    }

    /// Um dos que estão à vista e desocupados diz uma frase, se houver algum.
    fn say_something(&mut self) {
        if self.talker.is_empty() {
            return;
        }
        let overlays = &self.overlays;
        let seen = |b: &Buddy| overlays.iter().any(|o| !o.hidden && o.monitor.work == b.work_area());
        let free = |s: &Slot| matches!(s, Slot::Alive { buddy, .. } if buddy.can_chat() && seen(buddy));
        let free: Vec<usize> = (0..self.slots.len()).filter(|&i| free(&self.slots[i])).collect();
        if free.is_empty() {
            return;
        }
        let who = free[self.rng.random_range(0..free.len())];
        if let Slot::Alive { buddy, .. } = &mut self.slots[who] {
            let (line, secs) = self.talker.pick(&mut self.rng);
            buddy.say(line, secs);
        }
    }

    /// Bateria, processador e Não Perturbe. Medindo, o computador não conta.
    fn check_computer(&mut self, now: Instant) {
        if self.config.extras.system && !self.bench {
            self.computer.check(now);
        }
        let quiet = self.config.extras.system && self.computer.quiet();
        if quiet != self.quiet {
            self.quiet = quiet;
            self.update_visibility(now);
            if let Some(tray) = &self.tray {
                tray.set_tooltip(&self.tooltip());
            }
        }
    }

    /// Toca o que os buddies fizeram neste quadro (os de um monitor escondido,
    /// não).
    fn play_noises(&mut self) {
        for slot in &mut self.slots {
            let Slot::Alive { buddy, .. } = slot else { continue };
            let Some(sound) = buddy.take_noise() else { continue };
            let seen = self.overlays.iter().any(|o| !o.hidden && o.monitor.work == buddy.work_area());
            if self.config.extras.sounds && seen {
                self.sounds.play(sound, Some(&self.kinds[buddy.kind].sounds), self.config.volume);
            }
        }
    }

    /// A música do mapa, enquanto se pode ver quem está nele.
    fn update_music(&mut self) {
        let away = self.paused || self.overlays.iter().all(|o| o.hidden) || self.bench;
        let song = self.current_map().and_then(|m| m.music.clone());
        let volume = if self.config.music.on && !away { self.config.music.volume } else { 0.0 };
        self.music.set(Wish { song, volume });
    }

    // ---- modo história ----

    fn progress(&self, kind: usize) -> Progress {
        self.collection.progress(&self.kinds[kind].def.name)
    }

    /// Anota quem está à vista pela primeira vez.
    fn notice_new(&mut self) {
        if !self.collection.story {
            return;
        }
        let mut new = false;
        for slot in &self.slots {
            let Slot::Alive { buddy, .. } = slot else { continue };
            let seen = self.overlays.iter().any(|o| !o.hidden && o.monitor.work == buddy.work_area());
            new |= seen && self.collection.see(&self.kinds[buddy.kind].def.name);
        }
        if new {
            self.collection.save();
        }
    }

    /// Clique duplo no buddy `id`: tenta a captura.
    fn try_catch(&mut self, id: u64, cursor: [f32; 2]) {
        let Some(kind) = self.buddy_mut(id).map(|b| b.kind) else { return };
        if self.progress(kind) == Progress::Caught {
            return;
        }
        let def = &self.kinds[kind].def;
        let caught = self.rng.random_bool(def.catch.into());
        if caught {
            self.collection.catch(&def.name);
            self.collection.save();
        }
        let buddy = self.slots.iter_mut().find_map(|s| match s {
            Slot::Alive { id: sid, buddy, .. } if *sid == id => Some(buddy),
            _ => None,
        });
        match buddy {
            Some(buddy) if caught => buddy.rejoice(),
            Some(buddy) => buddy.escape(def, cursor),
            None => {}
        }
    }

    /// O relógio do computador (ou o de `--now`).
    fn time(&self) -> LocalTime {
        self.fixed_time.unwrap_or_else(LocalTime::now)
    }

    /// Desligar a bolinha tira a que está na tela.
    fn clear_disabled_toys(&mut self) {
        if !self.config.extras.ball {
            if self.drag.as_ref().is_some_and(|d| d.held == Held::Ball) {
                self.drag = None;
            }
            self.behaviors.toys.clear_ball();
        }
    }

    /// Joga a bolinha, só para quem está num monitor à mostra.
    fn throw_ball(&mut self) {
        if self.paused || self.hidden || !self.config.extras.ball {
            return;
        }
        let Some(home) = self.overlays.iter().find(|o| !o.hidden).map(|o| o.monitor.work) else { return };
        let (overlays, config) = (&self.overlays, &self.config);
        let mut actors = actors(&mut self.slots, &self.kinds, overlays, config);
        actors.retain(|a| overlays.iter().any(|o| !o.hidden && o.monitor.work == a.buddy.work_area()));
        let fallback = Edge { anchor: Anchor::Bottom, area: home, dpi: dpi_of(overlays, config, home), pad: 0.0 };
        // A bolinha pode estar na mão: sai dela.
        self.drag.take_if(|d| d.held == Held::Ball);
        self.behaviors.throw_ball(&mut actors, fallback, &mut self.rng);
    }

    // ---- interação ----

    /// Buddy (o de cima) com um pixel visível sob o ponto `p`.
    fn buddy_at(&self, p: [f32; 2]) -> Option<u64> {
        self.slots
            .iter()
            .filter_map(|s| match s {
                Slot::Alive { id, buddy, .. } => {
                    let kind = &self.kinds[buddy.kind];
                    buddy.hit(&kind.def, &kind.sheet, p).then_some(*id)
                }
                _ => None,
            })
            // A cena desenha na ordem dos espaços: o de cima é o último.
            .next_back()
    }

    /// O que o mouse pegaria no ponto `p`. A bolinha fica por cima de todos.
    fn thing_at(&self, p: [f32; 2]) -> Option<Held> {
        if self.behaviors.toys.ball_hit(p) {
            return Some(Held::Ball);
        }
        self.buddy_at(p).map(Held::Buddy)
    }

    /// Área útil do monitor que contém o ponto, ou do mais próximo dele.
    fn monitor_at(&self, p: [f32; 2]) -> Rect {
        monitors::nearest(p, self.overlays.iter().map(|o| (o.monitor.rect, o.monitor.work)))
            .expect("há pelo menos um monitor")
    }

    /// O botão do mouse desceu em cima de alguém.
    fn press(&mut self) {
        let Some(cursor) = input::cursor_position() else { return };
        if let Some(Held::Buddy(id)) = self.thing_at(cursor) {
            let now = Instant::now();
            let last = self.last_click.replace((id, now));
            let double = last.is_some_and(|(old, at)| old == id && now - at < system::double_click_time());
            if double && self.collection.story {
                self.last_click = None;
                return self.try_catch(id, cursor);
            }
            if self.config.extras.attack
                && let Some(buddy) = self.buddy_mut(id)
                && buddy.can_be_struck()
            {
                return buddy.strike();
            }
        }
        self.start_drag();
    }

    fn buddy_mut(&mut self, id: u64) -> Option<&mut Buddy> {
        self.slots.iter_mut().find_map(|s| match s {
            Slot::Alive { id: sid, buddy, .. } if *sid == id => Some(&mut **buddy),
            _ => None,
        })
    }

    fn start_drag(&mut self) {
        let (Some(cursor), None) = (input::cursor_position(), &self.drag) else { return };
        let Some(held) = self.thing_at(cursor) else { return };
        let drag = Drag { held, samples: VecDeque::from([(Instant::now(), cursor)]) };
        let Held::Buddy(id) = held else {
            self.behaviors.toys.hold_ball(cursor, dpi_of(&self.overlays, &self.config, self.monitor_at(cursor)));
            self.drag = Some(drag);
            return;
        };
        let kinds = &self.kinds;
        if let Some(Slot::Alive { buddy, .. }) =
            self.slots.iter_mut().find(|s| matches!(s, Slot::Alive { id: sid, .. } if *sid == id))
        {
            buddy.grab(&kinds[buddy.kind].def, cursor);
            self.drag = Some(drag);
        }
    }

    fn end_drag(&mut self) {
        let Some(drag) = self.drag.take() else { return };
        let vel = drag.velocity();
        let area = self.monitor_at(input::cursor_position().unwrap_or([0.0, 0.0]));
        let dpi = dpi_of(&self.overlays, &self.config, area);
        let kinds = &self.kinds;
        let Held::Buddy(held) = drag.held else {
            self.behaviors.toys.release_ball(area, dpi, vel);
            return;
        };
        if let Some(Slot::Alive { buddy, .. }) =
            self.slots.iter_mut().find(|s| matches!(s, Slot::Alive { id, .. } if *id == held))
        {
            buddy.set_dpi(&kinds[buddy.kind].def, dpi);
            buddy.release(&kinds[buddy.kind].def, area, vel);
        }
    }

    /// Move o que está sendo arrastado até o mouse.
    fn follow_cursor(&mut self, now: Instant, dt: f32) {
        let (Some(cursor), Some(drag)) = (input::cursor_position(), &mut self.drag) else { return };
        drag.samples.push_back((now, cursor));
        while drag.samples.len() > 2 && now.duration_since(drag.samples[0].0) > THROW_WINDOW {
            drag.samples.pop_front();
        }
        let (held, vel) = (drag.held, drag.velocity());
        // Cruzou para um monitor de outra escala: muda de tamanho na mão.
        let dpi = dpi_of(&self.overlays, &self.config, self.monitor_at(cursor));
        let Held::Buddy(id) = held else {
            self.behaviors.toys.hold_ball(cursor, dpi);
            return;
        };
        let kinds = &self.kinds;
        if let Some(Slot::Alive { buddy, .. }) =
            self.slots.iter_mut().find(|s| matches!(s, Slot::Alive { id: sid, .. } if *sid == id))
        {
            buddy.set_dpi(&kinds[buddy.kind].def, dpi);
            buddy.drag(cursor, vel, dt);
        }
    }

    /// Dá para pegar os buddies com o mouse agora?
    fn clickable(&self) -> bool {
        self.config.interactive && !self.paused && !self.hidden
    }

    /// Decide quais janelas recebem o mouse neste quadro.
    fn update_hittest(&mut self) {
        let clickable = self.clickable();
        let cursor = input::cursor_position();
        let dragging = self.drag.is_some();
        // Num monitor escondido não há buddy para pegar.
        let visible = |c: [f32; 2]| !self.overlays.iter().any(|o| o.hidden && o.monitor.rect.contains(c[0], c[1]));
        let hovered = cursor.filter(|&c| clickable && visible(c)).and_then(|c| self.thing_at(c));
        let hovering = hovered.is_some();
        // Com o clique atacando, a espada em cima de quem pode apanhar.
        let strikes = self.config.extras.attack
            && matches!(hovered, Some(Held::Buddy(id)) if self.buddy_mut(id).is_some_and(|b| b.can_be_struck()));
        let pointer = match (dragging, strikes) {
            (true, _) => cursors::Kind::GrabDown,
            (false, true) => cursors::Kind::Sword,
            (false, false) => cursors::Kind::Grab,
        };
        self.hovered = hovered.and_then(|h| if let Held::Buddy(id) = h { Some(id) } else { None });
        // O cursor em cima acorda quem está dormindo.
        if let Some(Held::Buddy(id)) = hovered {
            let buddy = self.slots.iter_mut().find_map(|s| match s {
                Slot::Alive { id: sid, buddy, .. } if *sid == id => Some(buddy),
                _ => None,
            });
            // Sem `buddy_mut`: o sorteio também é do `self`.
            if let Some(buddy) = buddy {
                buddy.wake(&mut self.rng);
            }
        }
        for o in &mut self.overlays {
            let over_this = cursor.is_some_and(|c| o.monitor.rect.contains(c[0], c[1]));
            // Antes: soltando fora de um buddy, a janela já não recebe o mouse.
            o.set_cursor(pointer);
            o.set_hittest(clickable && (dragging || (hovering && over_this)));
        }
    }

    // ---- janelas dos outros programas ----

    /// Quem está em cima de uma janela arrastada vai junto. Só a posição dessas
    /// janelas é lida, mas a cada quadro, para o movimento ser suave.
    fn follow_windows(&mut self) {
        if self.paused {
            return;
        }
        let mut windows = Vec::new();
        for slot in &self.slots {
            if let Slot::Alive { buddy, .. } = slot
                && let Some(id) = buddy.perched_on()
                && let Some(frame) = windows::frame(id)
                && self.windows.iter().any(|w| w.id == id && w.frame != frame)
            {
                if windows.is_empty() {
                    windows = self.windows.clone();
                }
                windows.iter_mut().filter(|w| w.id == id).for_each(|w| w.frame = frame);
            }
        }
        if !windows.is_empty() {
            self.set_windows(windows);
        }
    }

    /// Troca a lista de janelas: quem está numa que andou vai junto, e todos
    /// ficam sabendo das bordas novas.
    fn set_windows(&mut self, windows: Vec<WindowInfo>) {
        let old = std::mem::replace(&mut self.windows, windows);
        self.ledges = if self.config.behaviors.climb { ledges::visible(&self.windows) } else { Vec::new() };
        // Pausado ninguém cai: ao voltar, as janelas são lidas de novo.
        if self.paused {
            return;
        }
        for slot in &mut self.slots {
            let Slot::Alive { buddy, .. } = slot else { continue };
            if let Some(id) = buddy.perched_on() {
                let frame = |list: &[WindowInfo]| list.iter().find(|w| w.id == id).map(|w| w.frame);
                if let (Some(from), Some(to)) = (frame(&old), frame(&self.windows))
                    && let Some(shift) = ledges::carry(from, to)
                {
                    buddy.carry(shift, [to.left, to.top]);
                }
            }
            buddy.set_ledges(&self.kinds[buddy.kind].def, &self.ledges);
        }
    }

    /// Lê as janelas, se for a hora, e passa adiante o que mudou.
    fn update_windows(&mut self, now: Instant) {
        self.follow_windows();
        let climb = self.config.behaviors.climb && !self.paused;
        let busy = climb
            && self.slots.iter().any(|s| match s {
                Slot::Alive { buddy, .. } => buddy.depends_on_windows(&self.kinds[buddy.kind].def),
                Slot::Waiting { .. } => false,
            });
        let interval = if busy { WINDOW_CHECK_BUSY } else { WINDOW_CHECK };
        if self.windows_read.is_some_and(|t| now < t + interval) {
            return;
        }
        self.read_windows(now);
        self.update_visibility(now);
    }

    fn read_windows(&mut self, now: Instant) {
        self.windows_read = Some(now);
        let needed = self.config.behaviors.climb || self.config.hide_on_fullscreen;
        self.set_windows(if needed { windows::scan(&self.own_windows()) } else { Vec::new() });
    }

    /// As nossas janelas em que os buddies também sobem.
    fn own_windows(&self) -> Vec<usize> {
        let panes = [self.settings.as_ref().map(|s| &s.pane), self.editor.as_ref().map(|e| &e.pane)];
        panes.into_iter().flatten().filter_map(Pane::handle).collect()
    }

    /// Com tudo parado ou escondido: quando olhar monitores e janelas de novo.
    fn next_check(&self) -> Instant {
        self.windows_read.map_or(self.next_monitor_check, |t| self.next_monitor_check.min(t + WINDOW_CHECK))
    }

    // ---- tela cheia ----

    /// Esconde ou mostra a janela de cada monitor, conforme o usuário pediu
    /// e haja tela cheia.
    fn update_visibility(&mut self, now: Instant) {
        let monitors: Vec<Rect> = self.overlays.iter().map(|o| o.monitor.rect).collect();
        let hide_all = self.hidden || self.quiet;
        let covered = if self.config.hide_on_fullscreen && !hide_all {
            fullscreen::covered_monitors(&self.windows, &monitors)
        } else {
            vec![false; monitors.len()]
        };
        for (i, covered) in covered.into_iter().enumerate() {
            let hide = hide_all || covered;
            if self.overlays[i].hidden == hide {
                continue;
            }
            if hide {
                // A janela escondida não recebe o "soltar" do mouse.
                self.end_drag();
            }
            self.overlays[i].set_hidden(hide);
            if !hide {
                self.behaviors.refresh();
            }
            self.overlays[i].next_frame = now;
            // A janela que volta guarda o quadro antigo: desenhar de novo.
            self.invalidate();
        }
    }

    // ---- bandeja ----

    fn tooltip(&self) -> String {
        if self.kinds.is_empty() {
            tf!("{}: nenhum buddy encontrado", "{}: no buddies found", self.info.name)
        } else if self.quiet {
            tf!("{}: escondidos pelo Não Perturbe", "{}: hidden by Do Not Disturb", self.info.name)
        } else {
            format!("{}: {}", self.info.name, self.kind_names().join(", "))
        }
    }

    fn kind_names(&self) -> Vec<&str> {
        self.kinds.iter().map(|k| k.def.label()).collect()
    }

    // ---- configurações ----

    fn view(&self) -> View {
        let homes = |kind| (0..self.maps.len()).filter(|&m| self.maps[m].has(kind)).collect();
        View {
            config: self.config,
            paused: self.paused,
            hidden: self.hidden,
            areas: self.show_areas,
            count: population(&self.slots),
            max_count: max_count(&self.config),
            message: self.message.clone(),
            folder: self.info.content.folder().is_some(),
            maps: self.maps.iter().map(|m| (m.label().to_owned(), m.max)).collect(),
            map: self.map,
            music: self.maps.iter().any(|m| m.music.is_some()),
            story: self.info.story.then_some(self.collection.story),
            progress: if self.info.story {
                (0..self.kinds.len()).map(|k| self.progress(k)).collect()
            } else {
                Vec::new()
            },
            homes: if self.info.story { (0..self.kinds.len()).map(homes).collect() } else { Vec::new() },
            talk: !self.talker.is_empty(),
            attack: self.kinds.iter().any(|k| k.def.acts.contains_key(&Act::Die)),
        }
    }

    /// Área útil e escala do monitor deste ponto.
    fn screen_at(&self, point: [f32; 2]) -> (Rect, f32) {
        let work = self.monitor_at(point);
        (work, self.overlays.iter().find(|o| o.monitor.work == work).map_or(1.0, |o| o.monitor.scale))
    }

    /// Abre a janela pedida, se já dá. Sem GPU, ela espera a próxima.
    fn show_settings(&mut self, event_loop: &ActiveEventLoop) {
        let Some(gpu) = self.gpu.as_ref().filter(|g| !g.is_lost()) else { return };
        let Some(place) = self.open_settings.take() else { return };
        let (work, scale) = self.screen_at(place.point());
        let (instance, info) = (&self.instance, &self.info);
        match Settings::open(event_loop, instance, gpu, info, &self.kinds, self.view(), place, (work, scale)) {
            Ok(settings) => self.settings = Some(settings),
            Err(e) => system::warn_async(tf!(
                "Não foi possível abrir as configurações:\n\n{e}",
                "Could not open the settings:\n\n{e}"
            )),
        }
        self.windows_read = None;
    }

    /// O mesmo para o editor.
    fn show_editor(&mut self, event_loop: &ActiveEventLoop) {
        let Some(gpu) = self.gpu.as_ref().filter(|g| !g.is_lost()) else { return };
        let Some(base) = self.info.content.folder().filter(|_| std::mem::take(&mut self.open_editor)) else { return };
        // No monitor em que ele estava, ou no das configurações (de onde se abre).
        let settings = self.settings.as_ref().map(|s| s.pane.corner().map(|v| v as f32));
        let point = self.unfinished.as_ref().map(Unfinished::point).or(settings).or_else(input::cursor_position);
        let screen = self.screen_at(point.unwrap_or_default());
        let (instance, info, back) = (&self.instance, &self.info, &mut self.unfinished);
        match Editor::open(event_loop, instance, gpu, info, &self.kinds, base, back, screen) {
            Ok(editor) => self.editor = Some(editor),
            Err(e) => {
                system::warn_async(tf!("Não foi possível abrir o editor:\n\n{e}", "Could not open the editor:\n\n{e}"))
            }
        }
        self.windows_read = None;
    }

    /// Abre as janelas pedidas e deixa as que estão abertas em dia com o app.
    fn update_panes(&mut self, event_loop: &ActiveEventLoop) {
        self.show_settings(event_loop);
        self.show_editor(event_loop);
        if self.settings.is_some() {
            let view = self.view();
            self.settings.iter_mut().for_each(|s| s.set_view(view.clone()));
        }
        let now = Instant::now();
        let panes = [self.settings.as_mut().map(|s| &mut s.pane), self.editor.as_mut().map(|e| &mut e.pane)];
        // O loop acorda para o próximo desenho delas, se vier antes do resto.
        if let Some(at) = panes.into_iter().flatten().filter_map(|p| p.next_repaint(now)).min()
            && !matches!(event_loop.control_flow(), ControlFlow::WaitUntil(t) if t <= at)
        {
            event_loop.set_control_flow(ControlFlow::WaitUntil(at));
        }
    }

    // ---- editor e pacotes ----

    /// Pergunta por um arquivo, com a janela `owner` parada até a resposta.
    fn ask_file(
        &self,
        owner: Option<&Pane>,
        (title, extension): (&'static str, &'static str),
        ask: Ask,
        then: impl FnOnce(PathBuf) -> UserEvent + Send + 'static,
    ) {
        dialogs::ask(self.proxy.clone(), owner.and_then(Pane::handle), title, extension, ask, then);
    }

    /// Mostra nas configurações, abrindo-as se for preciso.
    fn tell(&mut self, message: Message) {
        self.message = Some(message);
        match &self.settings {
            Some(settings) => settings.pane.focus(),
            None => self.open_settings = Some(Place::Near([f32::MAX; 2])),
        }
    }

    fn open_pack(&mut self, path: &Path) {
        let Some(base) = self.info.content.folder().map(Path::to_path_buf) else { return };
        let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        self.pack.clear();
        match pack::read(path) {
            Err(e) => self.tell(Message::Failed(format!("{name}: {e}"))),
            Ok(found) => {
                self.pack = found;
                let conflicts = pack::conflicts(&base, &self.pack);
                if conflicts.is_empty() {
                    self.install_pack(false);
                } else {
                    self.tell(Message::Conflict(conflicts));
                }
            }
        }
    }

    fn install_pack(&mut self, replace: bool) {
        let Some(base) = self.info.content.folder().map(Path::to_path_buf) else { return };
        let pack = std::mem::take(&mut self.pack);
        let (folders, errors) = pack::install(&base, &pack, replace);
        if !folders.is_empty() {
            self.reload(false);
            folders.iter().for_each(|f| self.show_off(f));
        }
        self.tell(if errors.is_empty() {
            let names: Vec<&str> = pack.iter().map(|b| b.def.name.as_str()).collect();
            Message::Done(tf!("Na sua coleção: {}.", "In your collection: {}.", names.join(", ")))
        } else {
            Message::Failed(errors.join("\n\n"))
        });
    }

    /// O buddy desta pasta, novo ou mudado, entra no lugar de um dos que
    /// acabaram de ser sorteados: é ele que se quer ver.
    fn show_off(&mut self, folder: &Path) {
        let Some(kind) = self.kinds.iter().position(|k| k.folder.as_deref() == Some(folder)) else { return };
        let shown = |s: &Slot| matches!(s, Slot::Alive { buddy, .. } if buddy.kind == kind);
        if self.slots.iter().any(shown) {
            return;
        }
        // O primeiro sai: um pacote com vários vai trocando um de cada vez.
        if self.slots.is_empty() {
            return;
        }
        let mut slot = self.new_slot_of(kind);
        if let (true, Slot::Alive { buddy, .. }) = (self.paused, &mut slot) {
            buddy.show_now();
        }
        self.slots.remove(0);
        self.slots.push(slot);
        self.invalidate();
    }

    /// Passa a valer `config`, escolhida pelo usuário.
    fn configure(&mut self, config: AppConfig) {
        let old = std::mem::replace(&mut self.config, config);
        self.choices.config = (config != self.file).then_some(config);
        if lang::set(config.language) {
            self.translate();
        }
        if !config.interactive {
            self.end_drag();
            self.update_hittest();
        }
        self.clear_disabled_toys();
        if (old.min_buddies, old.max_buddies) != (config.min_buddies, config.max_buddies) {
            self.refit = true;
        }
        // No mapa, os tempos são os dele.
        if old.lifetime != config.lifetime && self.map.is_none() {
            self.renew_lives();
        }
        for slot in &mut self.slots {
            let Slot::Alive { buddy, .. } = slot else { continue };
            if old.dpi_scaling != config.dpi_scaling {
                let dpi = dpi_of(&self.overlays, &config, buddy.work_area());
                buddy.set_dpi(&self.kinds[buddy.kind].def, dpi);
            }
        }
        if old.dpi_scaling != config.dpi_scaling {
            let overlays = &self.overlays;
            self.behaviors.toys.relocate(|area| (area, dpi_of(overlays, &config, area)));
        }
        if old.behaviors.climb != config.behaviors.climb || old.hide_on_fullscreen != config.hide_on_fullscreen {
            self.windows_read = None;
        }
        self.save_choices();
        self.invalidate();
    }

    /// O idioma mudou: refaz o que guarda nomes e textos.
    fn translate(&mut self) {
        self.forget_names();
        if let Some(tray) = &self.tray {
            tray.translate(&self.tooltip());
        }
        if let Some(settings) = &mut self.settings {
            settings.set_kinds(&self.kinds);
        }
        if let Some(editor) = &mut self.editor {
            editor.set_kinds(&self.kinds);
        }
    }

    fn forget_names(&mut self) {
        self.gpu.iter_mut().for_each(Gpu::forget_sheets);
        self.name_sizes.clear();
        self.speech_sizes.clear();
        // As frases são de um idioma só.
        self.talker = Talker::new(&self.info.content.sayings());
        for slot in &mut self.slots {
            if let Slot::Alive { buddy, .. } = slot {
                buddy.hush();
            }
        }
    }

    fn save_choices(&self) {
        // A medição não pode mudar nada do usuário.
        if !self.bench {
            state::save(self.choices.clone(), &self.file);
        }
    }

    fn set_paused(&mut self, paused: bool) {
        self.paused = paused;
        if paused {
            self.end_drag();
            self.update_hittest();
            // Garante o quadro parado nas janelas.
            self.redraw = true;
        } else {
            // Mouse e janelas mudaram enquanto isso.
            self.behaviors.refresh();
            self.windows_read = None;
        }
    }

    fn set_hidden(&mut self, hidden: bool) {
        self.hidden = hidden;
        let now = Instant::now();
        if !hidden {
            // Janelas e monitores podem ter mudado enquanto isso.
            self.read_windows(now);
            self.next_monitor_check = now;
            self.last_tick = now;
        }
        self.update_visibility(now);
    }

    /// Relê `config.json` e `buddies/`. As escolhas do usuário continuam, a não
    /// ser que `forget` ou que o `config.json` tenha mudado. Buddy quebrado fica de fora, com um aviso; se nada serve, nada muda.
    fn reload(&mut self, forget: bool) {
        let (file, kinds, errors) = match self.info.content.reload() {
            Ok(loaded) => loaded,
            Err(e) => {
                system::warn_async(tf!(
                    "Não foi possível recarregar; nada mudou.\n\n{e}",
                    "Could not reload; nothing changed.\n\n{e}"
                ));
                return;
            }
        };
        if !errors.is_empty() {
            system::warn_async(config::ignored_message(&errors));
        }
        self.drag = None;
        self.slots.clear();
        if forget || file != self.file {
            self.choices = Choices::default();
        }
        self.file = file;
        self.config = self.choices.config.unwrap_or(file);
        lang::set(self.config.language);
        self.refit = false;
        self.kinds = kinds;
        let (maps, errors) = self.info.content.maps(&self.kinds);
        if !errors.is_empty() {
            system::warn_async(config::map_message(&errors));
        }
        (self.map, self.maps) = (find_map(&maps, self.choices.map.as_deref()), maps);
        // Sem ninguém arrastando, uma bolinha na mão ficaria parada no ar.
        self.behaviors.toys = Default::default();
        self.save_choices();
        self.behaviors.refresh();
        self.behaviors.forget_friends();
        self.ledges.clear();
        self.windows_read = None;
        self.spawn_initial();
        if self.paused {
            // Parados, eles nunca terminariam de aparecer.
            for slot in &mut self.slots {
                if let Slot::Alive { buddy, .. } = slot {
                    buddy.show_now();
                }
            }
        }
        self.translate();
        let now = Instant::now();
        self.next_monitor_check = now;
        for o in &mut self.overlays {
            o.next_frame = now;
        }
        self.invalidate();
        eprintln!("configuração recarregada: {} buddy(s)", self.kinds.len());
    }

    // ---- quadros ----

    /// Tempo entre quadros de um monitor.
    fn frame_interval(&self, refresh_hz: f32) -> Duration {
        let fps = self.config.max_fps.map_or(refresh_hz, |max| max.min(refresh_hz));
        Duration::from_secs_f32(1.0 / fps)
    }

    fn build_scene(&mut self) {
        self.scene.clear();
        let icons = Sheet::Icons;
        let hat = decor::hat_of(self.time().month).filter(|_| self.config.extras.costumes);
        // Por cima de todos os buddies: marcas da área clicável e balões.
        let mut above = Vec::new();
        for slot in &self.slots {
            let Slot::Alive { id, buddy, .. } = slot else { continue };
            let (index, kind) = (buddy.kind, &self.kinds[buddy.kind]);
            let sprite = buddy.sprite(&kind.def, kind.sheet.dimensions());
            let golden = buddy.rare && self.config.extras.rare;
            let act = buddy.act_sprite(&kind.def, |act| Some(kind.acts.get(&act)?.size));
            match act {
                Some((act, sprite)) => self.scene.push(Sheet::Act { kind: index, act, golden }, sprite),
                None => self.scene.push(Sheet::Kind { kind: index, golden }, sprite),
            }
            // O chapéu segue a cabeça do sheet, que não é a dessas animações.
            if let Some(hat) = hat.filter(|_| act.is_none()) {
                self.scene.push(icons, decor::hat(hat, kind, &sprite, buddy.head(&kind.def)));
            }
            if self.show_areas {
                above.extend(debug::marks(index, &kind.def, sprite));
            }
            let balloon = buddy.balloon(&kind.def).filter(|_| self.config.extras.balloons);
            let health = buddy.health().filter(|_| self.config.extras.attack);
            let named = self.config.extras.names && self.hovered == Some(*id) && self.drag.is_none();
            let speech = buddy.speech();
            if balloon.is_none() && health.is_none() && !named && speech.is_none() {
                continue;
            }
            // De baixo para cima: a vida, o nome e o balão.
            let dpi = dpi_of(&self.overlays, &self.config, buddy.work_area());
            let head = decor::head_on_screen(kind, &sprite, buddy.head(&kind.def));
            let anchor = kind.def.anchor;
            let mut lift = if hat.is_some() { decor::HAT_LIFT } else { 0.0 };
            // Nas paredes, "para cima" é a largura.
            let tall = |size: [f32; 2]| if decor::up(anchor)[0] == 0.0 { size[1] } else { size[0] } / dpi + PLATE_GAP;
            let mut plate = |sheet, size: [f32; 2]| {
                above.push((sheet, decor::plate(size, head, anchor, sprite.alpha, dpi, lift + PLATE_GAP)));
                lift += tall(size);
            };
            if let Some(health) = health {
                let filled = (health * text::HEALTH_STEPS as f32).ceil() as u32;
                let pixel = (HEALTH_SCALE * dpi).round().max(1.0);
                let size = [text::HEALTH_STEPS as f32 * 2.0 + 2.0, 5.0].map(|s| s * pixel);
                plate(Sheet::Health(filled), size);
            }
            if named {
                let scale = (dpi * 100.0).round() as u32;
                let size = self.name_sizes.entry((index, scale)).or_insert_with(|| {
                    let (w, h) = name_plate(kind, scale).dimensions();
                    [w as f32, h as f32]
                });
                plate(Sheet::Name { kind: index, scale }, *size);
            }
            if let Some(line) = speech {
                let scale = (dpi * 100.0).round() as u32;
                let size = self.speech_sizes.entry((line, scale)).or_insert_with(|| {
                    let (w, h) = speech_plate(self.talker.line(line), scale).dimensions();
                    [w as f32, h as f32]
                });
                plate(Sheet::Speech { line, scale }, *size);
                // Perto do canto, o quadro inteiro continua na tela.
                if let Some((_, speech)) = above.last_mut() {
                    decor::keep_inside(speech, buddy.work_area());
                }
            } else if let Some(balloon) = balloon {
                let balloon = decor::balloon(balloon, head, anchor, sprite.alpha, dpi, lift);
                above.extend(balloon.into_iter().map(|i| (icons, i)));
            }
        }
        for toy in self.behaviors.toys.sprites() {
            self.scene.push(icons, toy);
        }
        for (sheet, sprite) in above {
            self.scene.push(sheet, sprite);
        }
        for heart in self.behaviors.hearts() {
            self.scene.push(icons, heart);
        }
        if let Some(gpu) = &mut self.gpu {
            gpu.prepare(&self.scene, Instant::now(), |sheet| picture(&self.kinds, &self.talker, sheet));
        }
    }

    /// Desenha o quadro atual em todas as janelas visíveis. `false` se alguma
    /// pulou o quadro.
    fn render_all(&mut self) -> bool {
        self.build_scene();
        let Some(gpu) = &self.gpu else { return true };
        let mut all = true;
        for o in self.overlays.iter_mut().filter(|o| !o.hidden) {
            all &= o.render(gpu, &self.scene);
        }
        all
    }

    /// Desenha os monitores no prazo. `false` se algum pulou o quadro.
    fn render_due(&mut self, now: Instant) -> bool {
        let Some(gpu) = &self.gpu else { return true };
        let mut all = true;
        let intervals: Vec<Duration> =
            self.overlays.iter().map(|o| self.frame_interval(o.monitor.refresh_hz)).collect();
        for (overlay, interval) in self.overlays.iter_mut().zip(intervals) {
            if overlay.hidden || now < overlay.next_frame {
                continue;
            }
            all &= overlay.render(gpu, &self.scene);
            let next = overlay.next_frame + interval;
            // Se ficou muito atrás, recomeça daqui em vez de "recuperar" quadros.
            overlay.next_frame = if next + interval < now { now + interval } else { next };
        }
        all
    }

    fn log_fps(&mut self, now: Instant) {
        let Some(since) = self.fps_log else { return };
        let secs = now.duration_since(since).as_secs_f32();
        if secs < 1.0 {
            return;
        }
        let report: Vec<String> = self
            .overlays
            .iter_mut()
            .enumerate()
            .map(|(i, o)| {
                let fps = o.frames as f32 / secs;
                o.frames = 0;
                format!("monitor {} ({:.0} Hz): {fps:.1} fps", i + 1, o.monitor.refresh_hz)
            })
            .collect();
        let alive = self.slots.iter().filter(|s| matches!(s, Slot::Alive { .. })).count();
        eprintln!("{} | buddies: {alive} vivos, {} esperando", report.join(" | "), self.slots.len() - alive);
        if self.bench {
            eprintln!("bench {}", self.perf.report());
            self.perf = Perf::start();
        }
        self.fps_log = Some(now);
    }
}

impl ApplicationHandler<UserEvent> for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        // No Windows, `resumed` só acontece uma vez, logo no início.
        if !self.overlays.is_empty() {
            return;
        }
        if let Err(e) = self.create_overlays(event_loop) {
            crate::system::warn(&tf!("Não foi possível iniciar:\n\n{e}", "Could not start:\n\n{e}"));
            event_loop.exit();
            return;
        }
        self.spawn_initial();

        match Tray::new(self.proxy.clone(), &self.info, &self.tooltip()) {
            Ok(t) => self.tray = Some(t),
            // Sem a bandeja não há como sair: precisa avisar.
            Err(e) => crate::system::warn(&tf!(
                "Não foi possível criar o ícone da bandeja:\n\n{e}",
                "Could not create the tray icon:\n\n{e}"
            )),
        }
        self.last_tick = Instant::now();
        self.next_wake = self.last_tick;
    }

    fn user_event(&mut self, event_loop: &ActiveEventLoop, event: UserEvent) {
        match event {
            UserEvent::TogglePause => self.set_paused(!self.paused),
            UserEvent::ToggleHidden => self.set_hidden(!self.hidden),
            UserEvent::ToggleAreas => {
                self.show_areas = !self.show_areas;
                self.invalidate();
            }
            UserEvent::ThrowBall => self.throw_ball(),
            UserEvent::Talk => self.say_something(),
            UserEvent::Add(kind) => self.add_buddy(kind),
            UserEvent::ChooseMap(map) => self.choose_map(map),
            UserEvent::ToggleStory => {
                self.collection.story = !self.collection.story;
                self.collection.save();
            }
            UserEvent::Configure(config) => self.configure(*config),
            UserEvent::Reload => self.reload(false),
            UserEvent::Restore => self.reload(true),
            UserEvent::OpenFolder => {
                if let Some(folder) = self.info.content.folder() {
                    system::open_folder(folder);
                }
            }
            UserEvent::OpenSettings(at) => match &self.settings {
                Some(settings) => settings.pane.focus(),
                None => self.open_settings = Some(Place::Near(at.unwrap_or([f32::MAX; 2]))),
            },
            UserEvent::CloseSettings => {
                self.settings = None;
                self.message = None;
                self.pack.clear();
                self.windows_read = None;
            }
            UserEvent::OpenEditor => match &self.editor {
                Some(editor) => editor.pane.focus(),
                None => self.open_editor = true,
            },
            UserEvent::CloseEditor => {
                self.editor = None;
                self.windows_read = None;
            }
            UserEvent::PickImage => {
                let owner = self.editor.as_ref().map(|e| &e.pane);
                self.ask_file(owner, (t!("Imagem do buddy", "Buddy image"), "png"), Ask::Open, UserEvent::ImagePicked);
            }
            UserEvent::ImagePicked(path) => {
                if let Some(editor) = &mut self.editor {
                    editor.take_image(&path);
                }
            }
            UserEvent::BuddySaved(folder) => {
                self.reload(false);
                self.show_off(&folder);
            }
            UserEvent::PickExport(folder) => {
                let owner = self.editor.as_ref().map(|e| &e.pane);
                let name = library::read_def(&folder).map_or_else(|_| "buddy".into(), |d| library::slug(&d.name));
                let then = move |to| UserEvent::Export { folder, to };
                self.ask_file(
                    owner,
                    (t!("Exportar buddy", "Export buddy"), "zip"),
                    Ask::Save(format!("{name}.zip")),
                    then,
                );
            }
            UserEvent::Export { folder, to } => {
                let result = pack::export(&folder, &to)
                    .map(|()| format!("Exportado: {}", to.file_name().unwrap_or_default().display()));
                match (&mut self.editor, result) {
                    (Some(editor), result) => editor.tell(result),
                    (None, Ok(text)) => self.tell(Message::Done(text)),
                    (None, Err(text)) => self.tell(Message::Failed(text)),
                }
            }
            UserEvent::PickPack => {
                let owner = self.settings.as_ref().map(|s| &s.pane);
                self.ask_file(
                    owner,
                    (t!("Instalar buddies", "Install buddies"), "zip"),
                    Ask::Open,
                    UserEvent::InstallPack,
                );
            }
            UserEvent::InstallPack(path) => self.open_pack(&path),
            UserEvent::ResolvePack { replace } => self.install_pack(replace),
            UserEvent::DismissMessage => {
                self.message = None;
                self.pack.clear();
            }
            UserEvent::Exit => event_loop.exit(),
        }
        self.next_wake = Instant::now();
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        if let Some(settings) = self.settings.as_mut().filter(|s| s.pane.id() == id) {
            for request in settings.on_event(self.gpu.as_ref(), &event) {
                self.user_event(event_loop, request);
            }
            return;
        }
        if let Some(editor) = self.editor.as_mut().filter(|e| e.pane.id() == id) {
            for request in editor.on_event(self.gpu.as_ref(), &event) {
                self.user_event(event_loop, request);
            }
            return;
        }
        match event {
            // Um pacote solto em cima de um buddy (só aí a janela recebe).
            WindowEvent::DroppedFile(path) => self.open_pack(&path),
            // O winit redimensiona a janela quando a escala muda: confere já.
            WindowEvent::ScaleFactorChanged { .. } => self.next_monitor_check = Instant::now(),
            WindowEvent::MouseInput { state, button: MouseButton::Left, .. } if self.clickable() => match state {
                ElementState::Pressed => self.press(),
                ElementState::Released => self.end_drag(),
            },
            // Perdeu o mouse no meio do arrasto (ex.: Alt+Tab): solta.
            WindowEvent::Focused(false) => self.end_drag(),
            WindowEvent::Resized(_) => {
                if let Some(gpu) = &self.gpu
                    && let Some(o) = self.overlays.iter_mut().find(|o| o.window.id() == id)
                {
                    o.resize(gpu);
                }
            }
            _ => {}
        }
    }

    /// Chamado quando a fila de eventos esvazia.
    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        if self.overlays.is_empty() {
            return;
        }
        self.tick(event_loop);
        self.update_music();
        self.update_panes(event_loop);
    }
}

impl App {
    /// Um passo de tudo, se for a hora, e quando será o próximo.
    fn tick(&mut self, event_loop: &ActiveEventLoop) {
        // Escondido pelo usuário, ou nada para animar e a tela já limpa: dorme
        // até chegar um evento.
        let nothing = self.slots.is_empty() && self.behaviors.toys.is_empty() && !self.refit;
        // A não ser que uma das nossas janelas precise de outra GPU.
        let panes =
            self.settings.is_some() || self.open_settings.is_some() || self.editor.is_some() || self.open_editor;
        let mending = panes && self.gpu.as_ref().is_none_or(Gpu::is_lost);
        if !mending && (self.hidden || (!self.paused && nothing && self.drew_empty)) {
            event_loop.set_control_flow(ControlFlow::Wait);
            return;
        }
        // Dorme até o prazo. Eventos podem acordar antes: aí só volta a dormir.
        event_loop.set_control_flow(ControlFlow::WaitUntil(self.next_wake));
        if Instant::now() < self.next_wake {
            return;
        }

        let now = Instant::now();
        if !self.recover_gpu(event_loop, now) {
            self.next_wake = self.next_gpu_try;
            event_loop.set_control_flow(ControlFlow::WaitUntil(self.next_wake));
            return;
        }
        let dt = (now - self.last_tick).as_secs_f32().min(MAX_DT);
        self.last_tick = now;
        self.perf.begin();

        self.update_monitors(event_loop, now);
        self.check_computer(now);
        self.perf.end(Part::Checks);
        self.update_windows(now);
        self.perf.end(Part::Windows);
        if self.overlays.iter().all(|o| o.hidden) {
            // Nada à vista: só volta a olhar na próxima verificação.
            self.log_fps(now);
            self.next_wake = self.next_check();
            event_loop.set_control_flow(ControlFlow::WaitUntil(self.next_wake));
            return;
        }

        if self.paused {
            if self.redraw {
                self.redraw = !self.render_all();
            }
            self.log_fps(now);
            self.next_wake = if self.redraw { now + IDLE_WAKE } else { self.next_check() };
            event_loop.set_control_flow(ControlFlow::WaitUntil(self.next_wake));
            return;
        }

        self.follow_cursor(now, dt);
        self.update_slots(dt);
        self.chat(dt);
        self.update_behaviors(dt);
        self.play_noises();
        self.notice_new();
        self.update_hittest();
        self.build_scene();
        self.perf.end(Part::Simulation);

        let empty = self.scene.is_empty();
        if empty && self.drew_empty {
            // Todos esperando renascer e a tela já está limpa.
            self.next_wake = now + IDLE_WAKE;
            event_loop.set_control_flow(ControlFlow::WaitUntil(self.next_wake));
            return;
        }
        if empty {
            // O quadro que limpa a tela vai para todos os monitores de uma vez.
            self.overlays.iter_mut().for_each(|o| o.next_frame = now);
        }
        let drawn = self.render_due(now);
        self.perf.end(Part::Render);
        self.drew_empty = empty && drawn;
        self.log_fps(now);

        self.next_wake = self.overlays.iter().filter(|o| !o.hidden).map(|o| o.next_frame).min().unwrap_or(now);
        event_loop.set_control_flow(ControlFlow::WaitUntil(self.next_wake));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_last_slot_is_never_freed() {
        assert!(!frees_slot(0, 0));
        assert!(frees_slot(1, 0));
        assert!(frees_slot(2, 2));
        assert!(!frees_slot(1, 2));
    }

    #[test]
    fn changing_maps_sends_the_others_away() {
        let map = maps::tests::geffen(); // tipos 1 a 3; o 0 é de fora
        let def = serde_json::from_str(
            r#"{ "name": "T", "speed": 1, "steps": { "min": 1, "max": 1 },
                 "frames": { "width": 8, "height": 8, "walk": { "row": 0, "count": 1, "fps": 1 } } }"#,
        )
        .unwrap();
        let area = Rect { left: 0.0, top: 0.0, right: 800.0, bottom: 600.0 };
        let alive = |kind| {
            let buddy = Box::new(Buddy::spawn(kind, &def, area, None, &mut rand::rng()));
            Slot::Alive { id: kind as u64, buddy, dismissed: false }
        };
        let mut slots = vec![alive(0), Slot::Waiting { secs: 9.0 }, alive(3), alive(3)];
        leave_map(&mut slots, &map);
        assert_eq!((slots.len(), population(&slots)), (3, 2)); // o de fora ainda está sumindo
        assert!(matches!(&slots[0], Slot::Alive { buddy, dismissed: true, .. } if buddy.leaving()));
        assert_eq!([1, 3].map(|kind| taken(&slots, &[(1, 5.0), (3, 5.0)], kind)), [1, 3]);
    }

    #[test]
    fn removing_prefers_a_visible_buddy_and_shrinks_the_population() {
        let def = serde_json::from_str(
            r#"{ "name": "T", "speed": 1, "steps": { "min": 1, "max": 1 },
                 "frames": { "width": 8, "height": 8, "walk": { "row": 0, "count": 1, "fps": 1 } } }"#,
        )
        .unwrap();
        let area = Rect { left: 0.0, top: 0.0, right: 800.0, bottom: 600.0 };
        let buddy = Box::new(Buddy::spawn(0, &def, area, None, &mut rand::rng()));
        let mut slots = vec![Slot::Alive { id: 1, buddy, dismissed: false }, Slot::Waiting { secs: 1.0 }];
        remove_one(&mut slots);
        assert!(matches!(slots[0], Slot::Alive { dismissed: true, .. }));
        assert_eq!((slots.len(), population(&slots)), (2, 1));
        remove_one(&mut slots);
        assert_eq!((slots.len(), population(&slots)), (1, 0));
        remove_one(&mut slots);
        assert_eq!(slots.len(), 1);
    }
}
