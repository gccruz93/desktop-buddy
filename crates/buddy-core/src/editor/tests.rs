use egui::{Event, Modifiers, PointerButton, Pos2, RawInput, pos2, vec2};

use super::*;
use crate::config::{Feet, Head};
use crate::pane::fonts;
use crate::widgets::Kind;

struct Stage {
    ctx: egui::Context,
    panel: Panel,
}

fn pino() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../buddies/pino")
}

impl Stage {
    fn new(draft: Option<Draft>) -> Self {
        let ctx = egui::Context::default();
        ctx.set_fonts(fonts().unwrap());
        let texture = ctx.load_texture("t", egui::ColorImage::filled([8, 8], egui::Color32::RED), Default::default());
        let uv = egui::Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0));
        let kinds = vec![Kind { name: "Blob".into(), texture, uv, size: vec2(8.0, 8.0), info: Vec::new() }];
        let mut stage = Self { ctx, panel: Panel::new(kinds, draft) };
        stage.frame(vec![]);
        stage
    }

    fn frame(&mut self, events: Vec<Event>) -> Vec<Request> {
        let screen_rect = Some(egui::Rect::from_min_size(Pos2::ZERO, SIZE.into()));
        let mut requests = Vec::new();
        let mut output = self.ctx.run_ui(RawInput { screen_rect, events, ..Default::default() }, |ui| {
            requests.clear();
            self.panel.show(ui, &mut requests);
        });
        output.textures_delta.clear();
        requests
    }

    fn button(pos: Pos2, pressed: bool) -> Event {
        Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::default() }
    }

    fn drag(&mut self, from: Pos2, to: Pos2) -> Vec<Request> {
        self.frame(vec![Event::PointerMoved(from)]);
        self.frame(vec![Self::button(from, true)]);
        self.frame(vec![Event::PointerMoved(from.lerp(to, 0.5))]);
        self.frame(vec![Event::PointerMoved(to)]);
        self.frame(vec![Self::button(to, false)])
    }

    fn click(&mut self, x: f32, y: f32) -> Vec<Request> {
        self.drag(pos2(x, y), pos2(x, y))
    }

    fn draft(&self) -> &Draft {
        self.panel.draft.as_ref().unwrap()
    }
}

#[test]
fn the_start_offers_an_image_or_a_buddy() {
    let mut stage = Stage::new(None);
    // Botão no meio da área de soltar; o primeiro buddy logo abaixo.
    assert_eq!(stage.click(490.0, 195.0), [Request::PickImage]);
    assert_eq!(stage.click(80.0, 370.0), [Request::Edit(0)]);
    assert_eq!(stage.click(957.0, 20.0), [Request::Close]);
}

/// Onde o sheet aparece na aba dos quadros: 6x5 quadros de 32 px a 3x.
fn cell_of(col: f32, row: f32) -> Pos2 {
    let area = egui::Rect::from_min_max(pos2(16.0, 98.0), pos2(616.0, 576.0));
    area.center() + vec2((col - 3.0) * 96.0, (row - 2.5) * 96.0) * (2.0 / 3.0)
}

#[test]
fn dragging_over_the_sheet_marks_frames() {
    let mut stage = Stage::new(Some(Draft::from_folder(&pino()).unwrap()));
    assert!(!stage.draft().changed());
    // Clicar numa animação a escolhe; arrastar a marca de novo.
    stage.click(cell_of(0.5, 3.5).x, cell_of(0.5, 3.5).y);
    assert_eq!(stage.panel.anim, 3);
    assert!(!stage.draft().changed());
    stage.drag(cell_of(2.5, 3.5), cell_of(1.5, 3.4));
    let anim = stage.draft().anim(3).unwrap();
    assert_eq!((anim.row, anim.start, anim.count, anim.fps), (3, 1, 2, 8.0));
    assert!(stage.draft().changed());
}

#[test]
fn unsaved_changes_are_not_lost_without_asking() {
    let mut draft = Draft::from_folder(&pino()).unwrap();
    draft.def.speed += 1.0;
    let mut stage = Stage::new(Some(draft));
    assert!(stage.click(957.0, 20.0).is_empty() && !stage.panel.ask_close());
    // "Descartar", ao lado de "Continuar editando".
    assert_eq!(stage.click(730.0, 660.0), [Request::Close]);
    stage.click(880.0, 660.0);
    assert!(stage.click(880.0, 20.0).iter().all(|r| *r == Request::Drag));
    // "Salvar" no lugar de sempre.
    assert_eq!(stage.click(910.0, 660.0), [Request::Save]);
}

#[test]
fn the_pill_can_be_dragged() {
    let mut stage = Stage::new(Some(Draft::from_folder(&pino()).unwrap()));
    stage.panel.tab = Tab::Area;
    // "Numa pílula".
    stage.click(886.0, 139.0);
    let before = stage.draft().def.hitbox.unwrap();
    assert_eq!(before, stage.draft().snug_hitbox());
    let middle = pos2(316.0, 357.0);
    stage.drag(middle, middle + vec2(0.0, -60.0));
    let after = stage.draft().def.hitbox.unwrap();
    assert!(after.y < before.y && after.x == before.x && after.height == before.height, "{after:?}");
}

#[test]
fn the_feet_and_the_head_can_be_dragged() {
    let mut draft = Draft::from_folder(&pino()).unwrap();
    draft.def.feet = Some(Feet { x: 16.0, y: 32.0 });
    draft.def.head = Some(Head { x: 16.0, y: Some(8.0) });
    let mut stage = Stage::new(Some(draft));
    stage.panel.tab = Tab::Manner;
    // O quadro parado, a 5x, embaixo de onde ele anda.
    let at = |x: f32, y: f32| pos2(236.0, 436.0) + vec2(x, y) * 5.0;
    stage.drag(at(16.0, 32.0), at(12.0, 28.0));
    let feet = stage.draft().def.feet.unwrap();
    assert!((feet.x - 12.0).abs() <= 1.0 && (feet.y - 28.0).abs() <= 1.0, "{feet:?}");
    // Com a altura automática, a cabeça só vai para os lados.
    stage.drag(at(16.0, 8.0), at(20.0, 4.0));
    let head = stage.draft().def.head.unwrap();
    assert!((head.x - 20.0).abs() <= 1.0 && (head.y.unwrap() - 4.0).abs() <= 1.0, "{head:?}");
    stage.panel.draft.as_mut().unwrap().def.head = Some(Head { x: 16.0, y: None });
    let top = stage.draft().head([0, 0])[1];
    stage.drag(at(16.0, top), at(10.0, top + 9.0));
    let head = stage.draft().def.head.unwrap();
    assert!((head.x - 10.0).abs() <= 1.0 && head.y.is_none(), "{head:?}");
}

#[test]
fn every_tab_shows_for_every_bundled_buddy() {
    for name in ["blob", "nina", "pino", "tito"] {
        let mut stage = Stage::new(Some(Draft::from_folder(&pino().with_file_name(name)).unwrap()));
        for tab in [Tab::Frames, Tab::Area, Tab::Manner] {
            stage.panel.tab = tab;
            stage.frame(vec![]);
            assert!(stage.frame(vec![]).is_empty());
            // Só olhar não muda nada.
            assert!(!stage.draft().changed(), "{name} {tab:?}");
        }
    }
}

#[test]
fn opens_in_the_middle_and_inside_the_screen() {
    let work = Rect { left: 1920.0, top: 0.0, right: 3840.0, bottom: 1032.0 };
    assert_eq!(center(work, 1.0), ([2390, 171], SIZE));
    let small = Rect { left: 0.0, top: 0.0, right: 1366.0, bottom: 728.0 };
    let (corner, size) = center(small, 1.5);
    assert_eq!((corner, size), ([18, 18], [1330.0, 692.0]));
}
