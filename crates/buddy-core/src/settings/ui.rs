//! O que aparece na janela de configurações: abas, linhas e controles. Recebe
//! o estado do app ([`View`]) e devolve o que foi pedido ([`Request`]); não
//! sabe nada de janela nem de GPU.

use egui::{Align2, Rect, Sense, Stroke, Ui, UiBuilder, Vec2, pos2, vec2};

use crate::Feature;
use crate::app::UserEvent;
use crate::collection::Progress;
use crate::config::{AppConfig, Extras, SecsRange};
use crate::lang::{self, Language};
use crate::library::slug;
use crate::widgets::*;

/// Tamanho da janela, em pontos (pixels a 100%). Mais alta que isto, os
/// buddies não alcançariam o topo dela.
pub const SIZE: [f32; 2] = [440.0, 584.0];

const TABS_HEIGHT: f32 = 40.0;
const FOOTER_HEIGHT: f32 = 38.0;
const MARGIN: f32 = 16.0;
/// Altura que sobra para o conteúdo de uma aba.
pub fn body_height() -> f32 {
    SIZE[1] - theme().title_height - TABS_HEIGHT - FOOTER_HEIGHT - 2.0 * MARGIN
}
/// O controle de quadros vai de 5 em 5; o último passo é a taxa do monitor.
const FPS_STEP: f32 = 5.0;
const FPS_FIRST: usize = 2;
const FPS_LAST: usize = 13;
const VOLUME_STEPS: usize = 20;
/// Quantos mapas ficam à vista; o resto rola.
const MAPS_SHOWN: usize = 7;
/// Altura de cada buddy na lista.
const TILE_HEIGHT: f32 = 98.0;
/// Até quantos buddies aparecem de uma vez no início; com mais, a lista rola.
const ALL_AT_ONCE: usize = 8;
/// O menor que a lista de quem chamar fica.
const LIST_HEIGHT: f32 = 120.0;
const COLLECTION_HEIGHT: f32 = 300.0;
/// Limites que a janela oferece; valores fora deles vêm do `config.json`.
const MIN_LIFE: f32 = 10.0;
const MAX_SECS: f32 = 24.0 * 3600.0;

/// O que a janela mostra do app.
#[derive(Clone, PartialEq)]
pub struct View {
    pub config: AppConfig,
    pub paused: bool,
    pub hidden: bool,
    pub areas: bool,
    /// Quantos buddies há, com os que ainda vão aparecer.
    pub count: usize,
    pub max_count: usize,
    /// O que dizer ou perguntar no lugar da aba.
    pub message: Option<Message>,
    /// Há uma pasta do usuário para abrir e reler.
    pub folder: bool,
    /// Nome de cada mapa, e quantos cabem nele.
    pub maps: Vec<(String, usize)>,
    /// O escolhido; `None` = todos.
    pub map: Option<usize>,
    /// Algum mapa tem música.
    pub music: bool,
    /// Há o que os buddies digam.
    pub talk: bool,
    /// Alguém pode apanhar (tem a animação `die`).
    pub attack: bool,
    /// O modo história está ligado; `None` = este app não o tem.
    pub story: Option<bool>,
    /// Com ele, o que se sabe de cada tipo, e os mapas em que vive.
    pub progress: Vec<Progress>,
    pub homes: Vec<Vec<usize>>,
}

impl View {
    /// O que se sabe do tipo `i`, para mostrar. Fora do modo história, tudo.
    fn known(&self, i: usize) -> Progress {
        let progress = self.progress.get(i).copied().unwrap_or(Progress::Caught);
        if self.story == Some(true) { progress } else { Progress::Caught }
    }
}

/// Algo sobre os pacotes ([`crate::pack`]).
#[derive(Debug, Clone, PartialEq)]
pub enum Message {
    Done(String),
    Failed(String),
    /// Estes buddies do pacote já existem: trocar ou ficar com os dois?
    Conflict(Vec<String>),
}

pub enum Request {
    App(UserEvent),
    /// O botão do mouse desceu na barra de título, ou continua nela.
    Drag,
    Close,
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum Tab {
    #[default]
    Home,
    Buddies,
    Collection,
    Behavior,
    System,
}

impl Tab {
    /// As deste app; `story` = há uma coleção.
    fn all(story: bool) -> Vec<(Tab, &'static str)> {
        let mut tabs = vec![(Tab::Home, t!("Início", "Home")), (Tab::Buddies, theme().words().many)];
        if story {
            tabs.push((Tab::Collection, t!("Coleção", "Collection")));
        }
        // Com uma aba a mais, o nome comprido não caberia.
        tabs.extend([
            (Tab::Behavior, if story { t!("Ações", "Actions") } else { t!("Comportamento", "Behavior") }),
            (Tab::System, t!("Sistema", "System")),
        ]);
        tabs
    }
}

pub struct Panel {
    pub tab: Tab,
    pub kinds: Vec<Kind>,
    pub name: &'static str,
    pub version: &'static str,
    /// O que este app não tem.
    pub hide: &'static [Feature],
    /// O último tempo na tela, para voltar a ele ao religar o rodízio.
    pub life: SecsRange,
    /// O que se procura na lista de quem chamar.
    pub search: String,
    /// De quem é a ficha aberta na coleção.
    pub open: Option<usize>,
    /// Falta rolar a lista de mapas até o escolhido.
    pub find_map: bool,
}

// ---- texto ----

/// Tempo como se fala: "15 s", "3 min", "1,5 min".
fn secs_label(secs: f32) -> String {
    let (value, unit) = if secs < 60.0 { (secs, "s") } else { (secs / 60.0, "min") };
    let value = (value * 10.0).round() / 10.0;
    if lang::english() { format!("{value} {unit}") } else { format!("{value} {unit}").replace('.', ",") }
}

// ---- valores ----

/// O próximo valor "redondo" depois de `value`, para cima ou para baixo.
fn step(value: f32, up: bool, size: f32) -> f32 {
    if up { (value / size).floor() * size + size } else { (value / size).ceil() * size - size }
}

/// Passo de um tempo: segundos até um minuto, minutos depois.
fn step_secs(value: f32, up: bool, small: f32) -> f32 {
    let size = if value < 60.0 || (value == 60.0 && !up) { small } else { 60.0 };
    step(value, up, size)
}

/// Mexe numa ponta da faixa e leva a outra junto se elas se cruzarem.
fn set_min(range: &mut SecsRange, min: f32) {
    range.min = min;
    range.max = range.max.max(min);
}

fn set_max(range: &mut SecsRange, max: f32) {
    range.max = max;
    range.min = range.min.min(max);
}

fn fps_position(max_fps: Option<f32>) -> usize {
    max_fps.map_or(FPS_LAST, |fps| ((fps / FPS_STEP).round() as usize).clamp(FPS_FIRST, FPS_LAST - 1))
}

fn fps_at(position: usize) -> Option<f32> {
    (position < FPS_LAST).then_some(position as f32 * FPS_STEP)
}

// ---- a janela ----

impl Panel {
    /// Monta a janela inteira em `ui`.
    pub fn show(&mut self, ui: &mut Ui, view: &View, requests: &mut Vec<Request>) {
        scroll_look(ui);
        let area = ui.max_rect();
        let (title, rest) = area.split_top_bottom_at_y(area.top() + theme().title_height);
        let (tabs, rest) = rest.split_top_bottom_at_y(rest.top() + TABS_HEIGHT);
        let (body, footer) = rest.split_top_bottom_at_y(rest.bottom() - FOOTER_HEIGHT);
        // Sob as imagens do tema não: os cantos delas são transparentes.
        let painted = images(ui).map_or(area, |_| Rect::from_min_max(tabs.min, body.max));
        ui.painter().rect_filled(painted, 0.0, colors().background);
        if painted != area {
            for x in [painted.left() + 0.5, painted.right() - 0.5] {
                ui.painter().vline(x, painted.y_range(), Stroke::new(1.0, colors().line));
            }
        }
        let (drag, close) = title_bar(ui, title, self.kinds.first(), self.name);
        if drag {
            requests.push(Request::Drag);
        }
        if close {
            requests.push(Request::Close);
        }
        if self.tabs(ui, tabs, view.story.is_some()) && view.message.is_some() {
            requests.push(Request::App(UserEvent::DismissMessage));
        }
        self.footer(ui, footer, requests);

        if view.folder && ui.input(|i| !i.raw.hovered_files.is_empty()) {
            return drop_hint(ui, body, t!("Solte o .zip para instalar", "Drop the .zip to install"));
        }
        let mut child = ui.new_child(UiBuilder::new().id_salt("corpo").max_rect(body));
        // Só rola em telas baixas demais para a janela inteira.
        egui::ScrollArea::vertical().id_salt(self.tab as usize).auto_shrink(false).show(&mut child, |ui| {
            let frame = egui::Frame::new().inner_margin(MARGIN);
            frame.show(ui, |ui| match &view.message {
                Some(message) => show_message(ui, message, requests),
                None => self.body(ui, view, requests),
            });
        });
    }

    /// `true` se alguma foi clicada.
    fn tabs(&mut self, ui: &mut Ui, rect: Rect, story: bool) -> bool {
        let mut clicked = false;
        ui.painter().hline(rect.x_range(), rect.bottom() - 0.5, Stroke::new(1.0, colors().line));
        let mut left = rect.left() + 14.0;
        for (tab, name) in Tab::all(story) {
            let on = self.tab == tab;
            // Reserva a largura do texto grosso: trocar de aba não empurra as outras.
            let width = ui.painter().layout_no_wrap(name.to_owned(), semibold(14.0), colors().ink).size().x + 24.0;
            let place = Rect::from_min_max(pos2(left, rect.top()), pos2(left + width, rect.bottom()));
            left = place.right() + 4.0;
            let response = hot(ui, place, name, true);
            if let Some(images) = images(ui) {
                if on { &images.tab_on } else { &images.tab }.fill(ui, place.with_min_y(place.top() + 6.0));
            }
            let ink = if on || response.hovered() { colors().ink } else { colors().muted };
            let font = if on { semibold(14.0) } else { font(14.0) };
            ui.painter().text(place.center(), Align2::CENTER_CENTER, name, font, ink);
            if on && theme().skin.is_none() {
                ui.painter().rect_filled(place.with_min_y(place.bottom() - 3.0), 0.0, colors().accent);
            }
            focus_ring(ui, &response, place.shrink2(vec2(4.0, 6.0)), 4.0);
            if response.clicked() {
                self.tab = tab;
                self.open = None;
                self.find_map = true;
                clicked = true;
            }
        }
        clicked
    }

    fn footer(&self, ui: &mut Ui, rect: Rect, requests: &mut Vec<Request>) {
        if let Some(images) = images(ui) {
            images.footer.fill(ui, rect);
        }
        ui.painter().hline(rect.x_range(), rect.top() + 0.5, Stroke::new(1.0, colors().line));
        let inner = rect.shrink2(vec2(MARGIN, 0.0));
        let version = tf!("Versão {}", "Version {}", self.version);
        ui.painter().text(inner.left_center(), Align2::LEFT_CENTER, version, font(12.5), colors().muted);
        let text = ui.painter().text(
            inner.right_center(),
            Align2::RIGHT_CENTER,
            t!("Sair do app", "Quit the app"),
            semibold(12.5),
            colors().danger,
        );
        let response = hot(ui, text.expand2(vec2(6.0, 5.0)), "sair", true);
        if response.hovered() {
            ui.painter().hline(text.x_range(), text.bottom(), Stroke::new(1.0, colors().danger));
        }
        focus_ring(ui, &response, text.expand(2.0), 4.0);
        if response.clicked() {
            requests.push(Request::App(UserEvent::Exit));
        }
    }

    pub fn body(&mut self, ui: &mut Ui, view: &View, requests: &mut Vec<Request>) {
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        let mut config = view.config;
        match self.tab {
            Tab::Home => self.home(ui, view, &mut config, requests),
            Tab::Buddies => self.buddies(ui, view, &mut config, requests),
            Tab::Collection => self.collection(ui, view, requests),
            Tab::Behavior => behavior(ui, &mut config, self.hide, view),
            Tab::System => system(ui, view, &mut config, requests),
        }
        if config != view.config {
            requests.push(Request::App(UserEvent::Configure(Box::new(config))));
        }
    }

    /// Quem se pode chamar: tudo de uma vez, se forem poucos; senão, uma lista
    /// que rola, com uma busca, até o fim da janela.
    fn summon(&mut self, ui: &mut Ui, view: &View, room: bool, requests: &mut Vec<Request>) {
        if self.kinds.is_empty() {
            card(ui, |ui| _ = row_rect(ui, &tf!("Nenhum {} encontrado", "No {} found", theme().words().one), ""));
            return;
        }
        let many = self.kinds.len() > ALL_AT_ONCE;
        let top = ui.min_rect().top();
        if many {
            search_box(ui, &mut self.search);
            ui.add_space(SMALL_GAP);
        }
        let wanted = slug(&self.search);
        // Não dá para procurar o nome de quem ainda não se conhece.
        let fits = |i: &usize| {
            !many
                || self.search.trim().is_empty()
                || (view.known(*i) != Progress::Unknown && slug(&self.kinds[*i].name).contains(&wanted))
        };
        let found: Vec<usize> = (0..self.kinds.len()).filter(fits).collect();
        let kinds = &self.kinds;
        let mut rows = |ui: &mut Ui| {
            if found.is_empty() {
                card(ui, |ui| _ = row_rect(ui, t!("Nenhum com esse nome", "None with that name"), ""));
            }
            grid(
                ui,
                kinds,
                &found,
                view,
                |i| room && view.known(i) == Progress::Caught,
                |i| {
                    requests.push(Request::App(UserEvent::Add(i)));
                },
            );
        };
        if many {
            let used = ui.next_widget_position().y - top;
            let height = (body_height() - used).max(LIST_HEIGHT);
            ui.allocate_ui(vec2(ui.available_width(), height), |ui| {
                egui::ScrollArea::vertical().id_salt("chamar").auto_shrink(false).max_height(height).show(ui, |ui| {
                    ui.spacing_mut().item_spacing = Vec2::ZERO;
                    rows(ui);
                });
            });
        } else {
            rows(ui);
        }
    }

    fn collection(&mut self, ui: &mut Ui, view: &View, requests: &mut Vec<Request>) {
        if let Some(i) = self.open.filter(|&i| i < self.kinds.len()) {
            if card_of(ui, &self.kinds[i], i, view) {
                self.open = None;
            }
            return;
        }
        let mut on = view.story == Some(true);
        let old = on;
        card(ui, |ui| {
            toggle(
                ui,
                t!("Modo história", "Story mode"),
                t!("Clique duplo tenta capturar", "Double-click tries to catch"),
                &mut on,
            )
        });
        if on != old {
            requests.push(Request::App(UserEvent::ToggleStory));
        }
        ui.add_space(GAP);

        let of = |p: Progress| view.progress.iter().filter(|&&q| q == p).count();
        let (caught, seen) = (of(Progress::Caught), of(Progress::Seen));
        heading(
            ui,
            &tf!(
                "{caught} de {} capturados, {seen} só vistos",
                "{caught} of {} caught, {seen} only seen",
                self.kinds.len()
            ),
        );
        let all: Vec<usize> = (0..self.kinds.len()).collect();
        // Aqui o progresso aparece mesmo com o modo desligado.
        let shown = View { story: Some(true), ..view.clone() };
        let mut open = None;
        egui::ScrollArea::vertical().id_salt("coleção").auto_shrink(false).max_height(COLLECTION_HEIGHT).show(
            ui,
            |ui| {
                ui.spacing_mut().item_spacing = Vec2::ZERO;
                grid(ui, &self.kinds, &all, &shown, |i| shown.known(i) != Progress::Unknown, |i| open = Some(i));
            },
        );
        self.open = open;
    }

    fn home(&mut self, ui: &mut Ui, view: &View, config: &mut AppConfig, requests: &mut Vec<Request>) {
        // Parados ou escondidos, não se veria o efeito de chamar alguém.
        let playing = !view.paused && !view.hidden;
        let look = |on| if on { Look::Active } else { Look::Plain };
        let mut items = vec![
            (if view.paused { t!("Continuar", "Resume") } else { t!("Pausar", "Pause") }, look(view.paused), true),
            (if view.hidden { t!("Mostrar", "Show") } else { t!("Esconder", "Hide") }, look(view.hidden), true),
        ];
        if !self.hide.contains(&Feature::Ball) {
            items.push((t!("Jogar bolinha", "Throw the ball"), Look::Plain, playing && config.extras.ball));
        }
        let clicked = buttons(ui, &items);
        requests.extend(clicked.map(|i| {
            Request::App(match i {
                0 => UserEvent::TogglePause,
                1 => UserEvent::ToggleHidden,
                _ => UserEvent::ThrowBall,
            })
        }));
        ui.add_space(GAP);

        card(ui, |ui| {
            amount(ui, view, config);
            // Com música são dois, em *Sistema*.
            if !view.music {
                toggle(ui, t!("Sons", "Sounds"), "", &mut config.extras.sounds);
            }
        });
        ui.add_space(GAP);

        heading(ui, theme().words().call);
        let room = playing && view.count < view.max_count;
        self.summon(ui, view, room, requests);
    }

    fn buddies(&mut self, ui: &mut Ui, view: &View, config: &mut AppConfig, requests: &mut Vec<Request>) {
        if view.folder {
            heading(ui, &tf!("Meus {}", "My {}", theme().words().many.to_lowercase()));
            let items = [
                (t!("Criar ou editar", "Create or edit"), Look::Main, true),
                (t!("Instalar um .zip", "Install a .zip"), Look::Plain, true),
            ];
            requests.extend(
                buttons(ui, &items)
                    .map(|i| Request::App(if i == 0 { UserEvent::OpenEditor } else { UserEvent::PickPack })),
            );
            ui.add_space(GAP);
        }

        if !view.maps.is_empty() {
            heading(ui, t!("Mapa", "Map"));
            // "Todos" vem primeiro, e os mapas em ordem alfabética.
            let mut order: Vec<usize> = (0..view.maps.len()).collect();
            order.sort_by_cached_key(|&i| slug(&view.maps[i].0));
            let names: Vec<&str> =
                std::iter::once(t!("Todos", "All")).chain(order.iter().map(|&i| view.maps[i].0.as_str())).collect();
            let on = order.iter().position(|&i| view.map == Some(i)).map_or(0, |at| at + 1);
            let find = std::mem::take(&mut self.find_map);
            if let Some(at) = menu(ui, "mapas", &names, on, MAPS_SHOWN, find).filter(|&at| at != on) {
                requests.push(Request::App(UserEvent::ChooseMap(at.checked_sub(1).map(|at| order[at]))));
            }
            ui.add_space(GAP);
        }
        // O resto é o mapa que diz.
        if view.map.is_some() {
            return;
        }

        heading(ui, t!("Rodízio", "Rotation"));
        card(ui, |ui| {
            let mut rotates = config.lifetime.is_some();
            let title = tf!("Trocar de {} com o tempo", "Replace each {} over time", theme().words().one);
            toggle(
                ui,
                &title,
                t!("Desligado, cada um fica para sempre", "When off, each one stays forever"),
                &mut rotates,
            );
            self.life = config.lifetime.unwrap_or(self.life);
            config.lifetime = rotates.then_some(self.life);
            if let Some(life) = &mut config.lifetime {
                range(ui, t!("Fica na tela", "Stays on screen"), life, MIN_LIFE, 10.0);
                range(ui, t!("Espera até o próximo", "Wait until the next"), &mut config.respawn_delay, 0.0, 1.0);
            }
        });
    }
}

/// Quantos ficam na tela. Num mapa, só o máximo: o resto é ele que diz.
fn amount(ui: &mut Ui, view: &View, config: &mut AppConfig) {
    let limit = crate::app::MAX_ADDED as u32;
    let (min, max, now) = (config.min_buddies, config.max_buddies, view.count);
    let map = view.map.and_then(|i| view.maps.get(i));
    let (title, detail) = match map {
        Some((name, room)) => (
            t!("Máximo na tela", "Most on screen"),
            tf!("{name} tem até {room}; agora, {now}", "{name} holds up to {room}; now, {now}"),
        ),
        None => (
            t!("Mínimo e máximo na tela", "Fewest and most on screen"),
            if now == 1 { t!("Agora há 1", "1 right now").into() } else { tf!("Agora há {now}", "{now} right now") },
        ),
    };
    row(ui, title, &detail, |ui| {
        // Da direita para a esquerda: primeiro o máximo.
        if let Some(up) = stepper(ui, "max", &max.to_string(), max > 1, max < limit) {
            config.max_buddies = if up { max + 1 } else { max - 1 };
            config.min_buddies = min.min(config.max_buddies);
        }
        if map.is_none()
            && let Some(up) = stepper(ui, "min", &min.to_string(), min > 0, min < limit)
        {
            config.min_buddies = if up { min + 1 } else { min - 1 };
            config.max_buddies = max.max(config.min_buddies);
        }
    });
}

/// Os tipos `which` lado a lado, quatro por linha. Quem não se conhece é só
/// uma silhueta.
fn grid(
    ui: &mut Ui,
    kinds: &[Kind],
    which: &[usize],
    view: &View,
    enabled: impl Fn(usize) -> bool,
    mut clicked: impl FnMut(usize),
) {
    for (line, chunk) in which.chunks(4).enumerate() {
        if line > 0 {
            ui.add_space(SMALL_GAP);
        }
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), TILE_HEIGHT), Sense::hover());
        // Fora da parte visível da lista, nem desenha.
        if !ui.is_rect_visible(rect) {
            continue;
        }
        for (i, &index) in chunk.iter().enumerate() {
            let known = view.known(index) != Progress::Unknown;
            if tile(ui, cell(rect, i, 4), &kinds[index], index, enabled(index), known) {
                clicked(index);
            }
        }
    }
}

/// A ficha de um buddy da coleção. `true` = voltar.
fn card_of(ui: &mut Ui, kind: &Kind, index: usize, view: &View) -> bool {
    let caught = view.progress.get(index) == Some(&Progress::Caught);
    heading(ui, &kind.name);
    card(ui, |ui| {
        // Com as informações sobra menos altura.
        let height = if caught && !kind.info.is_empty() { 110.0 } else { 170.0 };
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
        sprite(ui, kind, rect.shrink(16.0));
    });
    ui.add_space(SMALL_GAP);
    card(ui, |ui| {
        let line = |ui: &mut Ui, title: &str, text: &str| {
            row(ui, title, "", |ui| {
                ui.label(egui::RichText::new(text).font(semibold(14.0)).color(colors().ink));
            });
        };
        if !caught {
            return line(ui, t!("Ainda não capturado", "Not caught yet"), "");
        }
        if kind.info.is_empty() {
            line(ui, t!("Capturado", "Caught"), t!("Sim", "Yes"));
        }
        for (title, text) in &kind.info {
            line(ui, title, text);
        }
        let homes = view.homes.get(index).into_iter().flatten();
        let homes: Vec<&str> = homes.filter_map(|&m| Some(view.maps.get(m)?.0.as_str())).collect();
        if !homes.is_empty() {
            line(ui, t!("Onde vive", "Lives in"), &homes.join(", "));
        }
    });
    ui.add_space(GAP);
    buttons(ui, &[(t!("Voltar", "Back"), Look::Main, true)]).is_some()
}

fn show_message(ui: &mut Ui, message: &Message, requests: &mut Vec<Request>) {
    ui.spacing_mut().item_spacing = Vec2::ZERO;
    let (title, text) = match message {
        Message::Done(text) => (t!("Pronto", "Done"), text.clone()),
        Message::Failed(text) => (t!("Não deu certo", "It did not work"), text.clone()),
        Message::Conflict(names) => (
            t!("Você já tem estes buddies", "You already have these buddies"),
            tf!(
                "{}\n\nAo substituir, a versão que você tem vai para a Lixeira.",
                "{}\n\nIf you replace them, your version goes to the Recycle Bin.",
                names.join(", ")
            ),
        ),
    };
    heading(ui, title);
    card(ui, |ui| {
        ui.set_min_width(ui.available_width());
        egui::Frame::new().inner_margin(14.0).show(ui, |ui| {
            // Uma lista comprida de erros rola sem levar os botões embora.
            egui::ScrollArea::vertical().max_height(300.0).show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.label(egui::RichText::new(text).font(font(14.0)).color(colors().ink));
            });
        });
    });
    ui.add_space(GAP);
    if matches!(message, Message::Conflict(_)) {
        let items = [
            (t!("Substituir", "Replace"), Look::Plain, true),
            (t!("Ficar com os dois", "Keep both"), Look::Main, true),
            (t!("Cancelar", "Cancel"), Look::Plain, true),
        ];
        requests.extend(buttons(ui, &items).map(|i| {
            Request::App(match i {
                0 => UserEvent::ResolvePack { replace: true },
                1 => UserEvent::ResolvePack { replace: false },
                _ => UserEvent::DismissMessage,
            })
        }));
    } else if buttons(ui, &[("OK", Look::Main, true)]).is_some() {
        requests.push(Request::App(UserEvent::DismissMessage));
    }
}

/// Linha com as duas pontas de uma faixa de tempo. `small` é o passo abaixo de
/// um minuto.
fn range(ui: &mut Ui, title: &str, range: &mut SecsRange, lowest: f32, small: f32) {
    let SecsRange { min, max } = *range;
    let detail = tf!("Entre {} e {}", "Between {} and {}", secs_label(min), secs_label(max));
    row(ui, title, &detail, |ui| {
        // Da direita para a esquerda: primeiro o máximo.
        let bottom = lowest.max(small);
        if let Some(up) = stepper(ui, "max", &secs_label(max), max > bottom, max < MAX_SECS) {
            set_max(range, step_secs(max, up, small).clamp(bottom, MAX_SECS));
        }
        if let Some(up) = stepper(ui, "min", &secs_label(min), min > lowest, min < MAX_SECS) {
            set_min(range, step_secs(min, up, small).clamp(lowest, MAX_SECS));
        }
    });
}

/// `attack` = o modo de ataque serve para alguém.
fn behavior(ui: &mut Ui, config: &mut AppConfig, hide: &[Feature], view: &View) {
    heading(ui, t!("O que eles fazem", "What they do"));
    card(ui, |ui| {
        let b = &mut config.behaviors;
        toggle(ui, t!("Reagir ao cursor", "React to the cursor"), "", &mut b.cursor);
        toggle(ui, t!("Receber carinho", "Enjoy petting"), "", &mut b.petting);
        toggle(ui, t!("Subir nas janelas", "Climb on windows"), "", &mut b.climb);
        toggle(ui, t!("Cumprimentar os outros", "Greet each other"), "", &mut b.social);
    });
    ui.add_space(GAP);

    heading(ui, "Extras");
    card(ui, |ui| {
        // Os sons ficam no início, ou em *Sistema*.
        let grab = &mut config.interactive;
        let Extras {
            balloons, ball, bedtime, rare, costumes, mood, friends, system, names, talk, attack: strike, ..
        } = &mut config.extras;
        let mut rare_name = tf!("{} raro", "rare {}", theme().words().one);
        if let Some(first) = rare_name.get_mut(..1) {
            first.make_ascii_uppercase();
        }
        let extras = [
            (t!("Pegar e jogar", "Grab and throw"), grab, None),
            (t!("Balões", "Balloons"), balloons, None),
            (t!("Bolinha", "Ball"), ball, Some(Feature::Ball)),
            (t!("Hora de dormir", "Bedtime"), bedtime, None),
            (&*rare_name, rare, None),
            (t!("Roupas de época", "Seasonal outfits"), costumes, Some(Feature::Costumes)),
            (t!("Humor", "Mood"), mood, None),
            (t!("Amizades", "Friendships"), friends, None),
            (t!("Reagir ao PC", "React to the PC"), system, None),
            (t!("Nome no cursor", "Name on hover"), names, None),
        ];
        let mut extras: Vec<_> = extras.into_iter().filter(|(.., f)| f.is_none_or(|f| !hide.contains(&f))).collect();
        if view.talk {
            extras.push((theme().words().talk, talk, None));
        }
        if view.attack {
            extras.push((t!("Clicar é atacar", "Click to attack"), strike, None));
        }
        // Com mais de cinco linhas, só cabem mais juntas.
        let height = if extras.len() > 10 { 28.0 } else { 33.0 };
        let size = vec2(ui.available_width(), height * extras.len().div_ceil(2) as f32 + 12.0);
        let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
        for (i, (name, on, _)) in extras.into_iter().enumerate() {
            let place = cell(rect, i % 2, 2).shrink2(vec2(14.0, 6.0));
            let top = place.top() + height * (i / 2) as f32;
            let place = Rect::from_min_size(pos2(place.left(), top), vec2(place.width(), height));
            ui.painter().text(place.left_center(), Align2::LEFT_CENTER, name, font(14.0), colors().ink);
            let response = hot(ui, place, name, true);
            if response.clicked() {
                *on = !*on;
            }
            switch(ui, place.right_center(), *on, &response);
        }
    });
}

/// Linha com um volume, de 0 a 1, e se há o quê, o botão que o liga.
fn volume(ui: &mut Ui, title: &str, value: &mut f32, on: Option<&mut bool>) {
    row(ui, title, "", |ui| {
        if let Some(on) = on {
            let (rect, _) = ui.allocate_exact_size(switch_size(ui), Sense::hover());
            let response = hot(ui, rect, "ligado", true);
            if response.clicked() {
                *on = !*on;
            }
            switch(ui, rect.right_center(), *on, &response);
        }
        let old = (*value * VOLUME_STEPS as f32).round() as usize;
        let mut position = old;
        slider(ui, "volume", &format!("{:.0}%", *value * 100.0), &mut position, 0..=VOLUME_STEPS);
        if position != old {
            *value = position as f32 / VOLUME_STEPS as f32;
        }
    });
}

fn system(ui: &mut Ui, view: &View, config: &mut AppConfig, requests: &mut Vec<Request>) {
    card(ui, |ui| {
        if view.music {
            let sounds = tf!("Sons dos {}", "Sounds from {}", theme().words().many.to_lowercase());
            volume(ui, &sounds, &mut config.volume, Some(&mut config.extras.sounds));
            volume(ui, t!("Som ambiente", "Background music"), &mut config.music.volume, Some(&mut config.music.on));
        } else {
            volume(ui, t!("Volume dos sons", "Sound volume"), &mut config.volume, None);
        }
        // Com a linha a mais do som ambiente, falta altura para a explicação.
        let detail = if view.music { "" } else { t!("Menos quadros, menos CPU", "Fewer frames, less CPU") };
        row(ui, t!("Quadros por segundo", "Frames per second"), detail, |ui| {
            let old = fps_position(config.max_fps);
            let mut position = old;
            let text = config.max_fps.map_or("Monitor".into(), |fps| fps.round().to_string());
            slider(ui, "fps", &text, &mut position, FPS_FIRST..=FPS_LAST);
            if position != old {
                config.max_fps = fps_at(position);
            }
        });
        toggle(ui, t!("Esconder em tela cheia", "Hide in full screen"), "", &mut config.hide_on_fullscreen);
        toggle(ui, t!("Acompanhar a escala do monitor", "Follow the display scale"), "", &mut config.dpi_scaling);
        let mut areas = view.areas;
        toggle(ui, t!("Mostrar área clicável", "Show clickable area"), "", &mut areas);
        if areas != view.areas {
            requests.push(Request::App(UserEvent::ToggleAreas));
        }
    });
    ui.add_space(if view.music { SMALL_GAP } else { GAP });

    card(ui, |ui| {
        // Cada idioma com o nome dele, para quem caiu no errado se achar.
        row(ui, t!("Idioma", "Language"), "", |ui| {
            for (name, language) in [("English", Language::English), ("Português", Language::Portuguese)] {
                let on = language.is_english() == lang::english();
                let look = if on { Look::Active } else { Look::Plain };
                let (rect, _) = ui.allocate_exact_size(vec2(92.0, 30.0), Sense::hover());
                if button_in(ui, rect, name, look, true) && !on {
                    config.language = language;
                }
            }
        });
    });
    ui.add_space(GAP);

    if view.folder {
        let items =
            [t!("Abrir pasta", "Open folder"), t!("Recarregar", "Reload"), t!("Restaurar padrão", "Restore defaults")]
                .map(|text| (text, Look::Plain, true));
        requests.extend(buttons(ui, &items).map(|i| {
            Request::App(match i {
                0 => UserEvent::OpenFolder,
                1 => UserEvent::Reload,
                _ => UserEvent::Restore,
            })
        }));
    } else if buttons(ui, &[(t!("Restaurar padrão", "Restore defaults"), Look::Plain, true)]).is_some() {
        requests.push(Request::App(UserEvent::Restore));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_step_through_round_values() {
        let up = |v| step_secs(v, true, 10.0);
        let down = |v| step_secs(v, false, 10.0);
        assert_eq!([up(10.0), up(47.0), up(50.0), up(60.0), up(90.0)], [20.0, 50.0, 60.0, 120.0, 120.0]);
        assert_eq!([down(20.0), down(60.0), down(90.0), down(180.0)], [10.0, 50.0, 60.0, 120.0]);
        assert_eq!([15.0, 60.0, 90.0].map(secs_label), ["15 s", "1 min", "1,5 min"]);
    }

    #[test]
    fn the_ends_of_a_range_never_cross() {
        let mut r = SecsRange { min: 60.0, max: 120.0 };
        set_min(&mut r, 180.0);
        assert_eq!(r, SecsRange { min: 180.0, max: 180.0 });
        set_max(&mut r, 60.0);
        assert_eq!(r, SecsRange { min: 60.0, max: 60.0 });
    }

    #[test]
    fn the_last_fps_position_is_the_monitor_rate() {
        for fps in [None, Some(10.0), Some(30.0), Some(60.0)] {
            assert_eq!(fps_at(fps_position(fps)), fps);
        }
        assert_eq!(fps_position(Some(144.0)), FPS_LAST - 1);
    }
}
