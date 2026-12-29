use egui::{Event, Modifiers, PointerButton, Pos2, RawInput, Vec2, pos2};

use super::*;
use crate::collection::Progress;
use crate::lang::{self, Language};
use crate::pane::fonts;
use crate::widgets::Kind;

fn view() -> View {
    View {
        config: AppConfig::default(),
        paused: false,
        hidden: false,
        areas: false,
        count: 3,
        max_count: 20,
        message: None,
        folder: true,
        maps: Vec::new(),
        map: None,
        music: false,
        attack: false,
        talk: false,
        story: None,
        progress: Vec::new(),
        homes: Vec::new(),
    }
}

struct Stage {
    ctx: egui::Context,
    panel: Panel,
}

impl Stage {
    fn new(tab: Tab) -> Self {
        let ctx = egui::Context::default();
        ctx.set_fonts(fonts().unwrap());
        let texture = ctx.load_texture("t", egui::ColorImage::filled([32, 32], egui::Color32::RED), Default::default());
        let kind = |name: &str| Kind {
            name: name.into(),
            texture: texture.clone(),
            uv: egui::Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
            size: Vec2::splat(32.0),
            info: vec![("Raça".into(), "Planta".into()); 4],
        };
        let kinds = ["Blob", "Nina", "Pino", "Um nome comprido demais"].map(kind).into();
        let life = SecsRange { min: 60.0, max: 180.0 };
        let panel = Panel {
            tab,
            kinds,
            name: "Teste",
            version: "1",
            hide: &[],
            life,
            search: String::new(),
            open: None,
            find_map: true,
        };
        Self { ctx, panel }
    }

    /// Com `count` buddies no lugar dos quatro.
    fn crowd(mut self, count: usize) -> Self {
        let texture = self.panel.kinds[0].texture.clone();
        self.panel.kinds = (0..count)
            .map(|i| Kind {
                name: format!("Mob {i}"),
                texture: texture.clone(),
                uv: self.panel.kinds[0].uv,
                size: Vec2::splat(32.0),
                info: Vec::new(),
            })
            .collect();
        self
    }

    fn height(&mut self, view: &View) -> f32 {
        let mut height = 0.0;
        for _ in 0..2 {
            let mut output = self.ctx.run_ui(RawInput::default(), |ui| {
                ui.set_max_width(SIZE[0] - 32.0);
                self.panel.body(ui, view, &mut Vec::new());
                height = ui.min_rect().height();
            });
            output.textures_delta.clear();
        }
        height
    }

    fn frame(&mut self, view: &View, events: Vec<Event>) -> Vec<Request> {
        let screen_rect = Some(egui::Rect::from_min_size(Pos2::ZERO, SIZE.into()));
        let mut requests = Vec::new();
        let mut run = |events| {
            let mut output = self.ctx.run_ui(RawInput { screen_rect, events, ..Default::default() }, |ui| {
                requests.clear();
                self.panel.show(ui, view, &mut requests);
            });
            output.textures_delta.clear();
        };
        run(events);
        requests
    }

    /// O que sai de um clique em `pos`.
    fn click(&mut self, view: &View, x: f32, y: f32) -> Vec<Request> {
        let pos = pos2(x, y);
        let button = |pressed| {
            let modifiers = Modifiers::default();
            Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers }
        };
        self.frame(view, vec![Event::PointerMoved(pos)]);
        let mut requests = self.frame(view, vec![button(true)]);
        requests.extend(self.frame(view, vec![button(false)]));
        requests
    }

    /// Rola a aba até o fim.
    fn scroll_down(&mut self, view: &View) {
        let wheel = Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: egui::vec2(0.0, -5000.0),
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Wheel,
            modifiers: Modifiers::default(),
        };
        self.frame(view, vec![Event::PointerMoved(pos2(20.0, 300.0))]);
        self.frame(view, vec![wheel]);
        // A rolagem é suave: leva alguns quadros.
        for _ in 0..120 {
            self.frame(view, Vec::new());
        }
    }

    /// A configuração que sai de um clique em `pos`.
    fn change(&mut self, x: f32, y: f32) -> AppConfig {
        match self.click(&view(), x, y).pop() {
            Some(Request::App(UserEvent::Configure(config))) => *config,
            _ => panic!("nada mudou em {x}, {y}"),
        }
    }
}

#[test]
fn the_home_scrolls_down_to_the_extras() {
    for language in [Language::Portuguese, Language::English] {
        lang::set(language);
        let mut home = Stage::new(Tab::Home);
        assert!(home.height(&view()) > ui::body_height());
        home.scroll_down(&view());
        let default = AppConfig::default();
        // "Pegar e jogar", o primeiro dos extras.
        assert_eq!(home.change(100.0, 375.0), AppConfig { interactive: false, ..default });
    }
}

fn story(on: bool) -> View {
    use Progress::*;
    let maps = vec![("Geffen".to_owned(), 8)];
    View {
        story: Some(on),
        progress: vec![Unknown, Seen, Caught, Unknown],
        homes: vec![vec![0]; 4],
        maps,
        folder: false,
        ..view()
    }
}

#[test]
fn only_the_caught_can_be_called_in_story_mode() {
    // Blob (desconhecido), Nina (vista) e Pino (capturado).
    let call = |view: &View, x| match Stage::new(Tab::Buddies).click(view, x, 347.0).pop() {
        Some(Request::App(UserEvent::Add(kind))) => Some(kind),
        _ => None,
    };
    assert_eq!([70.0, 170.0, 270.0].map(|x| call(&story(true), x)), [None, None, Some(2)]);
    assert_eq!([70.0, 170.0, 270.0].map(|x| call(&story(false), x)), [Some(0), Some(1), Some(2)]);
}

#[test]
fn the_collection_opens_the_card_of_who_was_seen() {
    let mut stage = Stage::new(Tab::Collection);
    assert!(matches!(stage.click(&story(false), 300.0, 120.0)[..], [Request::App(UserEvent::ToggleStory)]));
    stage.click(&story(true), 70.0, 250.0);
    assert_eq!(stage.panel.open, None); // desconhecido
    stage.click(&story(true), 270.0, 250.0);
    assert_eq!(stage.panel.open, Some(2));
    let height = stage.height(&story(true));
    assert!(height <= ui::body_height(), "{height}");
    stage.click(&story(true), 220.0, 512.0); // Voltar
    assert_eq!(stage.panel.open, None);
}

#[test]
fn a_crowd_scrolls_and_can_be_searched() {
    let all = View { story: Some(false), ..view() };
    let height = Stage::new(Tab::Collection).crowd(66).height(&all);
    assert!(height <= ui::body_height(), "{height}");
    // Com um mapa, a lista de quem chamar vai até o fim da janela.
    let maps = (10..30).map(|i| (format!("Mapa {i}"), 8)).collect();
    let map = View { folder: false, maps, map: Some(0), ..all.clone() };
    let height = Stage::new(Tab::Buddies).crowd(66).height(&map);
    assert!((height - ui::body_height()).abs() < 1.0, "{height}");
    let mut stage = Stage::new(Tab::Buddies).crowd(66);
    stage.panel.search = "mob 41".into();
    assert!(matches!(stage.click(&all, 70.0, 361.0)[..], [Request::App(UserEvent::Add(41))]));
}

#[test]
fn clicks_become_requests() {
    let mut home = Stage::new(Tab::Home);
    assert!(matches!(home.click(&view(), 80.0, 117.0)[..], [Request::App(UserEvent::TogglePause)]));
    assert!(matches!(home.click(&view(), 417.0, 20.0)[..], [Request::Close]));
    assert!(matches!(home.click(&view(), 200.0, 20.0)[..], [Request::Drag, ..]));
    // Pausado, não dá para chamar ninguém.
    let mut buddies = Stage::new(Tab::Buddies);
    assert!(matches!(buddies.click(&view(), 270.0, 323.0)[..], [Request::App(UserEvent::Add(2))]));
    let paused = View { paused: true, ..view() };
    assert!(buddies.click(&paused, 270.0, 323.0).is_empty());
}

#[test]
fn switches_and_steppers_change_one_thing() {
    let default = AppConfig::default();
    // Sem música, os sons têm uma linha só, com o liga e desliga.
    let sounds = crate::config::Extras { sounds: true, ..default.extras };
    assert_eq!(Stage::new(Tab::Home).change(395.0, 175.0), AppConfig { extras: sounds, ..default });

    let mut buddies = Stage::new(Tab::Buddies);
    assert_eq!(buddies.change(303.0, 205.0), AppConfig { min_buddies: default.min_buddies + 1, ..default });
    assert_eq!(buddies.change(395.0, 205.0), AppConfig { max_buddies: default.max_buddies + 1, ..default });
    // Sem rodízio, e de volta com o mesmo tempo.
    assert_eq!(buddies.change(300.0, 441.0), AppConfig { lifetime: None, ..default });
    let still = View { config: AppConfig { lifetime: None, ..default }, ..view() };
    match &buddies.click(&still, 300.0, 441.0)[..] {
        [Request::App(UserEvent::Configure(config))] => assert_eq!(**config, default),
        _ => panic!("não religou"),
    }
}

#[test]
fn a_map_is_one_click_away_and_hides_what_it_decides() {
    let mut stage = Stage::new(Tab::Buddies);
    let maps = ["Prontera", "Árvore", "Geffen"].map(|name| (name.to_owned(), 8)).into();
    let all = View { folder: false, maps, ..view() };
    let events = |requests: Vec<Request>| -> Vec<UserEvent> {
        requests.into_iter().filter_map(|r| if let Request::App(e) = r { Some(e) } else { None }).collect()
    };
    // Um por linha: Todos, Árvore, Geffen, Prontera.
    assert!(matches!(events(stage.click(&all, 220.0, 170.0))[..], [UserEvent::ChooseMap(Some(1))]));
    assert!(matches!(events(stage.click(&all, 80.0, 226.0))[..], [UserEvent::ChooseMap(Some(0))]));
    assert!(stage.click(&all, 80.0, 142.0).is_empty()); // já está em Todos
    let geffen = View { map: Some(2), ..all };
    assert!(matches!(events(stage.click(&geffen, 80.0, 142.0))[..], [UserEvent::ChooseMap(None)]));
    // De quantos na tela, só sobra o máximo, que é o teto.
    assert!(stage.click(&geffen, 303.0, 283.0).is_empty());
    match &events(stage.click(&geffen, 395.0, 283.0))[..] {
        [UserEvent::Configure(config)] => assert_eq!(config.max_buddies, view().config.max_buddies + 1),
        other => panic!("{other:?}"),
    }
}

#[test]
fn many_maps_scroll_to_the_chosen_one() {
    let maps: Vec<_> = (10..30).map(|i| (format!("Mapa {i}"), 8)).collect();
    let all = View { folder: false, maps, ..view() };
    let mut stage = Stage::new(Tab::Buddies);
    // Com o último escolhido, a lista abre no fim: a primeira à vista é a 17ª.
    let last = View { map: Some(19), ..all };
    match &stage.click(&last, 80.0, 142.0)[..] {
        [Request::App(event)] => assert!(matches!(event, UserEvent::ChooseMap(Some(16))), "{event:?}"),
        other => panic!("{} pedidos", other.len()),
    }
}

#[test]
fn the_music_is_apart_from_the_sounds() {
    let default = AppConfig::default();
    let with = View { music: true, ..view() };
    let change = |x, y| match Stage::new(Tab::Home).click(&with, x, y).pop() {
        Some(Request::App(UserEvent::Configure(config))) => *config,
        _ => panic!("nada mudou em {x}, {y}"),
    };
    let sounds = crate::config::Extras { sounds: true, ..default.extras };
    assert_eq!(change(395.0, 175.0), AppConfig { extras: sounds, ..default });
    let music = crate::config::MusicConfig { on: false, ..default.music };
    assert_eq!(change(395.0, 221.0), AppConfig { music, ..default });
    // No fim da barra, o volume inteiro.
    assert_eq!(change(298.0, 175.0), AppConfig { volume: 1.0, ..default });
    let music = crate::config::MusicConfig { volume: 1.0, ..default.music };
    assert_eq!(change(298.0, 221.0), AppConfig { music, ..default });
}

#[test]
fn packs_and_the_editor_are_one_click_away() {
    let mut buddies = Stage::new(Tab::Buddies);
    assert!(matches!(buddies.click(&view(), 110.0, 143.0)[..], [Request::App(UserEvent::OpenEditor)]));
    assert!(matches!(buddies.click(&view(), 330.0, 143.0)[..], [Request::App(UserEvent::PickPack)]));
    // Sem pasta do usuário não há onde gravar.
    let embedded = View { folder: false, ..view() };
    assert!(!matches!(buddies.click(&embedded, 110.0, 143.0)[..], [Request::App(UserEvent::OpenEditor)]));
}

#[test]
fn a_message_takes_the_place_of_the_tab() {
    let mut stage = Stage::new(Tab::Home);
    let asking = View { message: Some(Message::Conflict(vec!["Blob".into()])), ..view() };
    let height = 235.0;
    let mut answer = |x: f32| stage.click(&asking, x, height).pop();
    assert!(matches!(answer(80.0), Some(Request::App(UserEvent::ResolvePack { replace: true }))));
    assert!(matches!(answer(220.0), Some(Request::App(UserEvent::ResolvePack { replace: false }))));
    assert!(matches!(answer(360.0), Some(Request::App(UserEvent::DismissMessage))));
}

#[test]
fn the_tabs_switch() {
    let mut stage = Stage::new(Tab::Home);
    stage.click(&view(), 110.0, 62.0);
    assert_eq!(stage.panel.tab, Tab::Buddies);
}

#[test]
fn opens_above_the_icon_and_inside_the_screen() {
    let work = Rect { left: 0.0, top: 0.0, right: 1920.0, bottom: 1032.0 };
    // Barra embaixo: encostada no canto, sem sair da tela.
    assert_eq!(fit([1800.0, 1040.0], work, 1.0), ([1468.0, 436.0], [440.0, 584.0]));
    assert_eq!(fit([900.0, 1040.0], work, 1.0).0, [680.0, 436.0]);
    // Baixa o bastante para os buddies pularem nela.
    assert!(work.bottom - 436.0 < crate::config::Climb::default().jump);
    // Barra em cima.
    let below = Rect { top: 48.0, bottom: 1080.0, ..work };
    assert_eq!(fit([1800.0, 8.0], below, 1.0).0, [1468.0, 60.0]);
    // Tela baixa a 150%: a janela encolhe.
    let small = Rect { right: 1366.0, bottom: 728.0, ..work };
    let (corner, size) = fit([f32::MAX; 2], small, 1.5);
    assert_eq!((corner, size), ([688.0, 18.0], [660.0, 692.0]));
}
