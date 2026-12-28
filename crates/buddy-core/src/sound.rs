//! Sons curtinhos (extra `sounds`, desligado por padrão). O motor sintetiza os
//! seus; o app pode trocá-los ([`SoundClip`]), e cada buddy pode ter os dele.
//! Vale o do buddy, depois o do app, depois o do motor.
//!
//! Toca um por vez, numa thread própria: abrir a saída de som pode demorar, e
//! o desenho não espera por isso.

use std::collections::HashMap;
use std::ptr;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use windows_sys::Win32::Media::Audio::{PlaySoundW, SND_ASYNC, SND_MEMORY, SND_NODEFAULT};

/// Intervalo mínimo entre dois sons: vários buddies ao mesmo tempo não viram
/// barulho.
const MIN_GAP: Duration = Duration::from_millis(150);
/// Taxa de amostragem dos sons do motor.
const RATE: u32 = 22_050;

/// Quando um som toca.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Sound {
    /// Pego com o mouse.
    Grab,
    /// Arremessado (soltar devagar não conta).
    Throw,
    /// Pousou depois de solto.
    Land,
    /// Carinho.
    Pet,
    /// Encontro de dois buddies, e o fim das brincadeiras entre amigos.
    Greet,
    /// Fugiu do cursor, ou a janela sumiu de baixo dele.
    Scare,
    /// Chutou a bolinha.
    Kick,
    /// As animações: toca sempre que ela passa pelo seu `sound_frame`. O motor
    /// não tem sons para estas.
    Walk,
    Idle,
    Fall,
    Drag,
    Sleep,
    Die,
    Attack,
    Action,
}

impl Sound {
    /// O de uma animação, que se repete com ela.
    fn of_animation(self) -> bool {
        use Sound::*;
        matches!(self, Walk | Idle | Fall | Drag | Sleep | Die | Attack | Action)
    }
}

/// Um som do app ou de um buddy no lugar do que tocaria.
#[derive(Debug, Clone, Copy)]
pub struct SoundClip {
    pub sound: Sound,
    /// Um WAV PCM de 8 ou 16 bits; vazio (`&[]`) = nenhum som.
    pub wav: &'static [u8],
}

/// Um WAV já lido e conferido. Sem amostras, é silêncio.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Wav {
    channels: u16,
    rate: u32,
    bits: u16,
    data: Vec<u8>,
}

pub type Sounds = HashMap<Sound, Arc<Wav>>;

impl Wav {
    pub fn parse(bytes: &[u8]) -> Result<Self, String> {
        if bytes.is_empty() {
            return Ok(Self::default());
        }
        let riff = bytes.get(..12).is_some_and(|h| &h[..4] == b"RIFF" && &h[8..] == b"WAVE");
        if !riff {
            return Err(t!("não é um arquivo WAV", "not a WAV file").into());
        }
        let u16_at = |b: &[u8], i: usize| u16::from_le_bytes([b[i], b[i + 1]]);
        let u32_at = |b: &[u8], i: usize| u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]);
        let (mut rest, mut format) = (&bytes[12..], None);
        while rest.len() >= 8 {
            let (id, size) = (&rest[..4], u32_at(rest, 4) as usize);
            // Um tamanho que passa do fim do arquivo vai só até o fim.
            let body = &rest[8..rest.len().min(8usize.saturating_add(size))];
            match id {
                b"fmt " if body.len() >= 16 => {
                    format = Some((u16_at(body, 0), u16_at(body, 2), u32_at(body, 4), u16_at(body, 14)));
                }
                b"data" => {
                    let (tag, channels, rate, bits) = format.ok_or(t!("WAV sem formato", "WAV without a format"))?;
                    if tag != 1 || !matches!(bits, 8 | 16) || !matches!(channels, 1 | 2) || rate == 0 {
                        return Err(t!(
                            "o WAV precisa ser PCM de 8 ou 16 bits, mono ou estéreo",
                            "the WAV must be 8 or 16-bit PCM, mono or stereo"
                        )
                        .into());
                    }
                    let block = usize::from(channels * bits / 8);
                    return Ok(Self { channels, rate, bits, data: body[..body.len() / block * block].to_vec() });
                }
                _ => {}
            }
            // Os blocos começam sempre em posição par.
            rest = &rest[rest.len().min(8usize.saturating_add(size).saturating_add(size % 2))..];
        }
        Err(t!("WAV sem som", "WAV without audio").into())
    }

    fn duration(&self) -> Duration {
        let bytes = u64::from(self.rate) * u64::from(self.channels * self.bits / 8);
        Duration::from_secs_f64(self.data.len() as f64 / bytes.max(1) as f64)
    }

    /// O arquivo inteiro de novo, com o volume (0 a 1) aplicado às amostras.
    fn encode(&self, volume: f32) -> Vec<u8> {
        let block = self.channels * self.bits / 8;
        let len = self.data.len() as u32;
        let mut out = Vec::with_capacity(44 + self.data.len());
        out.extend(b"RIFF");
        out.extend((36 + len).to_le_bytes());
        out.extend(b"WAVEfmt ");
        out.extend(16u32.to_le_bytes());
        out.extend(1u16.to_le_bytes());
        out.extend(self.channels.to_le_bytes());
        out.extend(self.rate.to_le_bytes());
        out.extend((self.rate * u32::from(block)).to_le_bytes());
        out.extend(block.to_le_bytes());
        out.extend(self.bits.to_le_bytes());
        out.extend(b"data");
        out.extend(len.to_le_bytes());
        if self.bits == 8 {
            // Sem sinal: o silêncio é 128.
            out.extend(self.data.iter().map(|&s| ((f32::from(s) - 128.0) * volume + 128.0) as u8));
        } else {
            for &s in self.data.as_chunks::<2>().0 {
                out.extend(((f32::from(i16::from_le_bytes(s)) * volume) as i16).to_le_bytes());
            }
        }
        out
    }
}

/// Lê os sons de um app ou de um buddy.
pub fn load(clips: &[SoundClip]) -> Result<Sounds, String> {
    clips
        .iter()
        .map(|c| match Wav::parse(c.wav) {
            Ok(wav) => Ok((c.sound, Arc::new(wav))),
            Err(e) => Err(format!("som {:?}: {e}", c.sound)),
        })
        .collect()
}

/// Para os testes de cada app: os WAVs servem?
pub fn check_sounds(custom: &[SoundClip]) -> Result<(), String> {
    load(custom).map(|_| ())
}

/// Os sons do motor: notas que deslizam de uma frequência a outra (Hz), cada
/// uma com a sua duração (s).
fn builtin(sound: Sound) -> Wav {
    let notes: &[(f32, f32, f32)] = match sound {
        Sound::Grab => &[(520.0, 880.0, 0.09)],
        Sound::Throw => &[(900.0, 320.0, 0.22)],
        Sound::Land => &[(210.0, 90.0, 0.09)],
        Sound::Pet => &[(660.0, 700.0, 0.08), (880.0, 990.0, 0.14)],
        Sound::Greet => &[(590.0, 640.0, 0.07), (740.0, 780.0, 0.10)],
        Sound::Scare => &[(980.0, 1400.0, 0.07), (1400.0, 1100.0, 0.07)],
        Sound::Kick => &[(320.0, 170.0, 0.07)],
        _ => return Wav::default(), // os das animações
    };
    let mut data = Vec::new();
    for &(from, to, secs) in notes {
        let count = (secs * RATE as f32) as u32;
        let mut phase = 0.0f32;
        for i in 0..count {
            let t = i as f32 / count as f32;
            phase = (phase + (from + (to - from) * t) / RATE as f32).fract();
            // Onda triangular, macia, que entra rápido e some aos poucos.
            let wave = 1.0 - 4.0 * (phase - 0.5).abs();
            let loudness = (t * 20.0).min(1.0) * (1.0 - t).powf(1.5);
            data.extend(((wave * loudness * 20_000.0) as i16).to_le_bytes());
        }
    }
    Wav { channels: 1, rate: RATE, bits: 16, data }
}

/// Os sons do app (os que faltarem, do motor) e a saída.
pub struct Player {
    app: Sounds,
    /// Quando começou o último que não é de animação.
    last: Option<Instant>,
    /// Quando acaba o que toca agora.
    busy: Option<Instant>,
    /// Para a thread que toca; criada no primeiro som.
    output: Option<Sender<Vec<u8>>>,
}

impl Player {
    pub fn new(app: Sounds) -> Self {
        Self { app, last: None, busy: None, output: None }
    }

    /// Qual som tocar: do buddy (`own`), do app ou do motor.
    fn pick(&self, sound: Sound, own: Option<&Sounds>) -> Arc<Wav> {
        let custom = own.and_then(|o| o.get(&sound)).or_else(|| self.app.get(&sound));
        custom.cloned().unwrap_or_else(|| Arc::new(builtin(sound)))
    }

    /// Pode tocar agora um som que dura `length`? Se sim, ele passa a ser o atual.
    fn admit(&mut self, sound: Sound, length: Duration, now: Instant) -> bool {
        let wait = if sound.of_animation() {
            // São muitos, e só um toca por vez: não cortam nenhum outro, e
            // qualquer outro os corta.
            self.busy.is_some_and(|end| now < end)
        } else {
            self.last.is_some_and(|t| now < t + MIN_GAP)
        };
        if wait {
            return false;
        }
        if !sound.of_animation() {
            self.last = Some(now);
        }
        self.busy = Some(now + length);
        true
    }

    pub fn play(&mut self, sound: Sound, own: Option<&Sounds>, volume: f32) {
        let wav = self.pick(sound, own);
        if wav.data.is_empty() || volume <= 0.0 || !self.admit(sound, wav.duration(), Instant::now()) {
            return;
        }
        let output = self.output.get_or_insert_with(|| {
            let (send, receive) = channel();
            std::thread::spawn(move || play_all(&receive));
            send
        });
        let _ = output.send(wav.encode(volume));
    }
}

fn play_all(queue: &Receiver<Vec<u8>>) {
    // O que toca agora: o Windows lê esta memória até o som acabar.
    let mut playing: Vec<u8>;
    while let Ok(next) = queue.recv() {
        // SAFETY: a primeira chamada para o som anterior antes de a memória
        // dele ser trocada; a segunda lê `playing`, um WAV completo que só
        // muda depois da próxima parada.
        unsafe {
            PlaySoundW(ptr::null(), ptr::null_mut(), 0);
            playing = next;
            PlaySoundW(playing.as_ptr().cast(), ptr::null_mut(), SND_MEMORY | SND_ASYNC | SND_NODEFAULT);
        }
    }
    // SAFETY: para tudo antes de `playing` sair.
    unsafe { PlaySoundW(ptr::null(), ptr::null_mut(), 0) };
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// Um WAV de duas amostras, para os testes.
    pub fn sample() -> Vec<u8> {
        Wav { channels: 1, rate: 8000, bits: 16, data: vec![0x10, 0x27, 0xF0, 0xD8] }.encode(1.0) // 10000, -10000
    }

    #[test]
    fn a_wav_survives_the_round_trip_and_the_volume_scales_it() {
        let wav = Wav::parse(&sample()).unwrap();
        assert_eq!((wav.channels, wav.rate, wav.bits), (1, 8000, 16));
        assert_eq!(wav.encode(1.0), sample());
        let half = Wav::parse(&wav.encode(0.5)).unwrap();
        assert_eq!(half.data, [5000i16.to_le_bytes(), (-5000i16).to_le_bytes()].concat());
        let old = Wav { channels: 1, rate: 8000, bits: 8, data: vec![128, 255, 0] };
        assert_eq!(Wav::parse(&old.encode(0.0)).unwrap().data, [128; 3]); // silêncio
    }

    #[test]
    fn extra_chunks_are_skipped_and_bad_files_refused() {
        let good = sample();
        let mut chunky = good[..12].to_vec();
        chunky.extend(b"LIST\x03\0\0\0abc\0"); // tamanho ímpar: um byte de enchimento
        chunky.extend(&good[12..]);
        assert_eq!(Wav::parse(&chunky), Wav::parse(&good));

        let mut huge = good.clone();
        huge[40..44].copy_from_slice(&u32::MAX.to_le_bytes()); // promete mais do que tem
        assert_eq!(Wav::parse(&huge), Wav::parse(&good));

        let mut adpcm = good.clone();
        adpcm[20] = 2;
        for bad in [&b"nada"[..], &good[..12], &good[..36], &adpcm] {
            assert!(Wav::parse(bad).is_err());
        }
        assert!(check_sounds(&[SoundClip { sound: Sound::Pet, wav: b"x" }]).unwrap_err().contains("Pet"));
    }

    #[test]
    fn the_buddy_comes_before_the_app_and_the_app_before_the_engine() {
        let wav = |rate| Arc::new(Wav { channels: 1, rate, bits: 8, data: vec![128] });
        let player = Player::new(HashMap::from([(Sound::Pet, wav(1)), (Sound::Grab, wav(2))]));
        let own = HashMap::from([
            (Sound::Pet, wav(3)),
            (Sound::Land, load(&[SoundClip { sound: Sound::Land, wav: &[] }]).unwrap().remove(&Sound::Land).unwrap()),
        ]);
        assert_eq!(player.pick(Sound::Pet, Some(&own)).rate, 3);
        assert_eq!(player.pick(Sound::Grab, Some(&own)).rate, 2);
        assert!(player.pick(Sound::Land, Some(&own)).data.is_empty()); // calado de propósito
        assert_eq!(*player.pick(Sound::Kick, Some(&own)), builtin(Sound::Kick));
    }

    #[test]
    fn animation_sounds_never_cut_another() {
        let (mut player, start) = (Player::new(Sounds::new()), Instant::now());
        let mut at = |sound, ms| player.admit(sound, Duration::from_millis(300), start + Duration::from_millis(ms));
        assert!(at(Sound::Walk, 0));
        assert!(!at(Sound::Walk, 100)); // o de outro buddy espera a vez
        assert!(at(Sound::Grab, 110)); // os outros não esperam por eles
        assert!(!at(Sound::Throw, 200)); // muito perto do anterior
        assert!(!at(Sound::Walk, 400));
        assert!(at(Sound::Walk, 420));

        let second = Wav { channels: 2, rate: 8000, bits: 16, data: vec![0; 32_000] };
        assert_eq!(second.duration(), Duration::from_secs(1));
        assert_eq!(Wav::default().duration(), Duration::ZERO);
        assert!(builtin(Sound::Walk).data.is_empty());
    }

    #[test]
    fn builtin_sounds_are_short_and_audible() {
        use Sound::*;
        for sound in [Grab, Throw, Land, Pet, Greet, Scare, Kick] {
            let wav = builtin(sound);
            let secs = wav.data.len() as f32 / 2.0 / RATE as f32;
            let loudest = wav.data.chunks(2).map(|s| i16::from_le_bytes([s[0], s[1]]).unsigned_abs()).max().unwrap();
            assert!((0.05..=0.6).contains(&secs) && loudest > 8000, "{sound:?}: {secs} s, {loudest}");
        }
    }
}
