//! Mapas (`maps.json`): quem aparece e em que ritmo. Com um escolhido, só
//! nascem os mobs dele, cada um com a sua chance, o seu limite e os seus
//! tempos, no lugar dos do `config.json`.

use std::collections::BTreeSet;

use rand::Rng;
use serde::Deserialize;

use crate::config::{AppConfig, BuddyKind, SecsRange};
use crate::library::slug;
use crate::music::Song;

/// Um mapa como está no arquivo.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct MapDef {
    name: String,
    /// O nome em inglês.
    #[serde(default)]
    name_en: Option<String>,
    /// O arquivo da música de fundo.
    #[serde(default)]
    music: Option<String>,
    max: usize,
    #[serde(default)]
    lifetime: Option<SecsRange>,
    respawn: SecsRange,
    mobs: Vec<MobDef>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct MobDef {
    /// O nome do buddy; maiúsculas, acentos e espaços não contam.
    mob: String,
    #[serde(default = "one")]
    weight: f32,
    #[serde(default)]
    max: Option<usize>,
    #[serde(default)]
    lifetime: Option<SecsRange>,
    #[serde(default)]
    respawn: Option<SecsRange>,
    /// Quanto tempo, desde que o mapa abre, até poder aparecer.
    #[serde(default)]
    first: Option<SecsRange>,
}

fn one() -> f32 {
    1.0
}

/// Um mapa conferido.
#[derive(Debug, Clone, PartialEq)]
pub struct Map {
    pub name: String,
    name_en: Option<String>,
    pub music: Option<Song>,
    /// Quantos vivos ao todo.
    pub max: usize,
    /// Quanto tempo cada um fica; `None` = para sempre.
    lifetime: Option<SecsRange>,
    /// Quanto tempo até renascer, desde que saiu.
    pub respawn: SecsRange,
    mobs: Vec<Mob>,
}

#[derive(Debug, Clone, PartialEq)]
struct Mob {
    /// Índice do tipo de buddy.
    kind: usize,
    /// Chance no sorteio, em relação aos outros.
    weight: f32,
    /// Quantos deste vivos ao mesmo tempo.
    max: usize,
    lifetime: Option<SecsRange>,
    respawn: Option<SecsRange>,
    first: Option<SecsRange>,
}

impl Map {
    /// O nome no idioma do app.
    pub fn label(&self) -> &str {
        self.name_en.as_deref().filter(|_| crate::lang::english()).unwrap_or(&self.name)
    }

    fn mob(&self, kind: usize) -> Option<&Mob> {
        self.mobs.iter().find(|m| m.kind == kind)
    }

    pub fn has(&self, kind: usize) -> bool {
        self.mob(kind).is_some()
    }

    /// Sorteia quem nasce. `taken` diz quantos de um tipo já ocupam lugar: os
    /// vivos e os que esperam para renascer. `None` = todos no limite.
    pub fn draw(&self, taken: impl Fn(usize) -> usize, rng: &mut impl Rng) -> Option<usize> {
        let free: Vec<&Mob> = self.mobs.iter().filter(|m| taken(m.kind) < m.max).collect();
        let mut at = rng.random::<f32>() * free.iter().map(|m| m.weight).sum::<f32>();
        let chosen = free.iter().find(|m| {
            at -= m.weight;
            at < 0.0
        });
        // O arredondamento pode deixar uma sobra depois do último.
        chosen.or(free.last()).map(|m| m.kind)
    }

    /// Quanto tempo na tela; quem não é do mapa segue o ritmo dele.
    pub fn life(&self, kind: usize, rng: &mut impl Rng) -> Option<f32> {
        self.mob(kind).and_then(|m| m.lifetime).or(self.lifetime).map(|r| r.sample(rng))
    }

    /// O mapa abriu: quem ainda não pode aparecer, e por quanto tempo. Um item
    /// por lugar do mob, como se todos os dele esperassem para renascer.
    pub fn opening(&self, rng: &mut impl Rng) -> Vec<(usize, f32)> {
        let late = self.mobs.iter().filter_map(|m| Some((m, m.first?.sample(rng))));
        late.flat_map(|(m, secs)| std::iter::repeat_n((m.kind, secs), m.max)).collect()
    }

    /// Alguém deste tipo saiu: em quanto tempo o tipo pode voltar, e em quanto
    /// o lugar dele pode ser de outro.
    pub fn respawn(&self, kind: usize, rng: &mut impl Rng) -> (f32, f32) {
        let place = self.respawn.sample(rng);
        let own = self.mob(kind).and_then(|m| m.respawn).map_or(place, |r| r.sample(rng));
        (own, place.min(own))
    }
}

/// Entre quantos e quantos buddies deve haver. O mapa quer estar cheio, até o máximo que o usuário quer.
pub fn population_range(config: &AppConfig, map: Option<&Map>) -> (usize, usize) {
    let (min, max) = (config.min_buddies as usize, config.max_buddies as usize);
    match map {
        Some(map) => (max.min(map.max), max.min(map.max)),
        None => (min, max),
    }
}

/// Lê o texto de um `maps.json`. O que não serve fica de fora, com o motivo.
/// `song` acha a música com este nome de arquivo.
pub fn load(text: &str, kinds: &[BuddyKind], song: impl Fn(&str) -> Option<Song>) -> (Vec<Map>, Vec<String>) {
    let defs: Vec<MapDef> = match serde_json::from_str(text) {
        Ok(defs) => defs,
        Err(e) => return (Vec::new(), vec![format!("maps.json: {e}")]),
    };
    let names: Vec<String> = kinds.iter().map(|k| slug(&k.def.name)).collect();
    let (mut maps, mut errors) = (Vec::<Map>::new(), Vec::new());
    for def in defs {
        let name = def.name.clone();
        let result = if maps.iter().any(|m| m.name == name) {
            Err(t!("já existe um mapa com este nome", "there is already a map with this name").into())
        } else {
            let music = def.music.clone();
            let mut skipped = |e| errors.push(format!("{name}: {e}"));
            check(def, &names, &mut skipped).map(|map| {
                // Sem a música o mapa ainda serve.
                let found = music.as_deref().and_then(&song);
                if let (Some(file), None) = (&music, &found) {
                    skipped(tf!("não há nenhuma música \"{file}\"", "there is no song \"{file}\""));
                }
                Map { music: found, ..map }
            })
        };
        match result {
            Ok(map) => maps.push(map),
            Err(e) => errors.push(format!("{name}: {e}")),
        }
    }
    (maps, errors)
}

/// Um mob desconhecido só fica de fora, e o motivo vai para `skipped`.
fn check(def: MapDef, names: &[String], mut skipped: impl FnMut(String)) -> Result<Map, String> {
    if def.name.trim().is_empty() || def.max == 0 {
        return Err(t!(
            "o mapa precisa de um nome e de um max maior que 0",
            "the map needs a name and a max greater than 0"
        )
        .into());
    }
    let good = |r: SecsRange| r.min >= 0.0 && r.min <= r.max && r.max.is_finite();
    let times = |owner: &str, lifetime: Option<SecsRange>, waits: [Option<SecsRange>; 2]| {
        if !lifetime.is_none_or(|r| good(r) && r.max > 0.0) || !waits.into_iter().flatten().all(good) {
            return Err(tf!(
                "{owner}lifetime, respawn e first precisam ter 0 <= min <= max",
                "{owner}lifetime, respawn and first need 0 <= min <= max"
            ));
        }
        Ok(())
    };
    times("", def.lifetime, [Some(def.respawn), None])?;
    let (mut mobs, mut seen) = (Vec::new(), BTreeSet::new());
    for m in def.mobs {
        if !(m.weight > 0.0 && m.weight <= 1_000_000.0) || m.max == Some(0) {
            return Err(tf!(
                "{}: weight e max precisam ser maiores que 0",
                "{}: weight and max must be greater than 0",
                m.mob
            ));
        }
        times(&format!("{}: ", m.mob), m.lifetime, [m.respawn, m.first])?;
        let Some(kind) = names.iter().position(|n| *n == slug(&m.mob)) else {
            skipped(tf!("não há nenhum \"{}\"", "there is no \"{}\"", m.mob));
            continue;
        };
        if !seen.insert(kind) {
            return Err(tf!("{} aparece duas vezes", "{} appears twice", m.mob));
        }
        // Mais que o do mapa nunca haveria.
        let max = m.max.unwrap_or(def.max).min(def.max);
        mobs.push(Mob { kind, weight: m.weight, max, lifetime: m.lifetime, respawn: m.respawn, first: m.first });
    }
    if mobs.is_empty() {
        return Err(t!("o mapa não tem nenhum mob", "the map has no mobs").into());
    }
    let (name, name_en) = (def.name, def.name_en);
    Ok(Map { name, name_en, music: None, max: def.max, lifetime: def.lifetime, respawn: def.respawn, mobs })
}

#[cfg(test)]
pub(crate) mod tests {
    use rand::SeedableRng;
    use rand::rngs::StdRng;

    use super::*;

    const GEFFEN: &str = r#"[{
        "name": "Geffen", "max": 6, "lifetime": { "min": 100, "max": 100 }, "respawn": { "min": 5, "max": 5 },
        "mobs": [
            { "mob": "poring", "weight": 6 },
            { "mob": "Lunatico", "weight": 3, "max": 2 },
            { "mob": "ghostring", "max": 1, "lifetime": { "min": 9, "max": 9 }, "respawn": { "min": 600, "max": 600 } }
        ]
    }]"#;

    fn kinds() -> Vec<BuddyKind> {
        let kind = |name: &str| {
            let json = format!(
                r#"{{ "name": "{name}", "speed": 1, "steps": {{ "min": 1, "max": 1 }},
                     "frames": {{ "width": 8, "height": 8, "walk": {{ "row": 0, "count": 1, "fps": 1 }} }} }}"#
            );
            let def = serde_json::from_str(&json).unwrap();
            let sheet = image::RgbaImage::new(8, 8);
            BuddyKind { def, sheet, sounds: Default::default(), acts: Default::default(), folder: None }
        };
        ["Fora", "Ghostring", "Lunático", "Poring"].map(kind).into()
    }

    pub fn geffen() -> Map {
        let (mut maps, errors) = load(GEFFEN, &kinds(), |_| None);
        assert_eq!(errors, [""; 0]);
        maps.remove(0)
    }

    #[test]
    fn the_draw_follows_the_weights_and_the_limits() {
        let (map, mut rng) = (geffen(), StdRng::seed_from_u64(1));
        let mut times = [0; 4];
        for _ in 0..10_000 {
            times[map.draw(|_| 0, &mut rng).unwrap()] += 1;
        }
        assert_eq!(times[0], 0); // não é do mapa
        for (got, want) in times[1..].iter().zip([1000, 3000, 6000]) {
            assert!((want - 200..want + 200).contains(got), "{times:?}");
        }
        // No limite, fica fora do sorteio.
        for _ in 0..1000 {
            let kind = map.draw(|k| if k == 3 { 5 } else { 2 }, &mut rng);
            assert_eq!(kind, Some(3)); // sem `max` próprio, vale o do mapa
        }
        assert_eq!(map.draw(|_| 6, &mut rng), None);
    }

    #[test]
    fn a_mob_can_have_its_own_times() {
        let (map, mut rng) = (geffen(), StdRng::seed_from_u64(1));
        assert_eq!([0, 1, 3].map(|k| map.life(k, &mut rng)), [Some(100.0), Some(9.0), Some(100.0)]);
        // O raro demora, mas o lugar dele não espera por isso.
        assert_eq!(map.respawn(1, &mut rng), (600.0, 5.0));
        assert_eq!(map.respawn(3, &mut rng), (5.0, 5.0));
    }

    #[test]
    fn a_rare_one_can_wait_after_the_map_opens() {
        let mut rng = StdRng::seed_from_u64(1);
        assert_eq!(geffen().opening(&mut rng), []);
        let text = GEFFEN.replace("\"max\": 2", "\"max\": 2, \"first\": { \"min\": 60, \"max\": 60 }");
        let (maps, errors) = load(&text, &kinds(), |_| None);
        assert_eq!(errors, [""; 0]);
        let waiting = maps[0].opening(&mut rng);
        assert_eq!(waiting, [(2, 60.0), (2, 60.0)]); // os dois lugares dele
        let taken = |kind| waiting.iter().filter(|w| w.0 == kind).count();
        assert!((0..1000).all(|_| maps[0].draw(taken, &mut rng) != Some(2)));
        let (maps, errors) = load(&text.replace("\"min\": 60,", "\"min\": 61,"), &kinds(), |_| None);
        assert_eq!((maps.len(), errors.len()), (0, 1));
    }

    #[test]
    fn the_map_rules_but_the_user_maximum_is_the_ceiling() {
        let map = geffen();
        let config = |min_buddies, max_buddies| AppConfig { min_buddies, max_buddies, ..Default::default() };
        assert_eq!(population_range(&config(1, 3), None), (1, 3));
        assert_eq!(population_range(&config(1, 3), Some(&map)), (3, 3));
        assert_eq!(population_range(&config(1, 20), Some(&map)), (6, 6));
    }

    #[test]
    fn a_missing_song_does_not_cost_the_map() {
        let text = GEFFEN.replacen("\"max\": 6", "\"music\": \"13.mp3\", \"max\": 6", 1);
        let song = Song::File("13.mp3".into());
        let (maps, errors) = load(&text, &kinds(), |name| (name == "13.mp3").then(|| song.clone()));
        assert_eq!((maps[0].music.as_ref(), errors.len()), (Some(&song), 0));
        let (maps, errors) = load(&text, &kinds(), |_| None);
        assert_eq!((maps[0].music.as_ref(), errors.len()), (None, 1));
        assert!(errors[0].contains("13.mp3"));
    }

    #[test]
    fn bad_maps_are_left_out_with_a_reason() {
        let errors = |from: &str, to: &str| {
            assert!(GEFFEN.contains(from));
            let (maps, errors) = load(&GEFFEN.replacen(from, to, 1), &kinds(), |_| None);
            assert_eq!(errors.len(), 1, "{to}: {errors:?}");
            (maps.len(), errors[0].clone())
        };
        for (from, to) in [
            ("\"max\": 6", "\"max\": 0"),
            ("\"max\": 6", "\"maximo\": 6"),
            ("\"min\": 5", "\"min\": 9"),
            ("\"weight\": 6", "\"weight\": 0"),
            ("\"max\": 2", "\"max\": 0"),
            ("\"min\": 600", "\"min\": -1"),
            ("Lunatico", "poring"),
            ("Geffen", " "),
        ] {
            assert_eq!(errors(from, to).0, 0, "{to}");
        }
        // Falta um mob: o mapa continua, sem ele.
        let (count, error) = errors("poring", "chonchon");
        assert!(count == 1 && error.contains("chonchon"));
        let twice = GEFFEN.replace("}]", "}, ") + &GEFFEN[1..];
        let twice = twice.replace("}, {\n        \"name\"", "}, {\"name\"");
        let (maps, errors) = load(&twice, &kinds(), |_| None);
        assert_eq!((maps.len(), errors.len()), (1, 1));
    }
}
