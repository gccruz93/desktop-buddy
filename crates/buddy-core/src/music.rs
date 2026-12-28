//! A música de fundo do mapa (`music` no `maps.json`): um MP3 que se repete.
//!
//! Toca numa thread própria, por uma saída só dela: o Windows a mistura com os
//! sons curtos ([`crate::sound`]). O arquivo é lido aos poucos, à medida que
//! toca. Trocar de música, pausar e mudar o volume é sempre aos poucos, sem
//! estalos; pausada, ela continua depois de onde parou.

use std::io::Cursor;
use std::path::PathBuf;
use std::ptr;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::Duration;

use symphonia::core::codecs::audio::{AudioDecoder, AudioDecoderOptions};
use symphonia::core::errors::Error;
use symphonia::core::formats::{FormatOptions, FormatReader, TrackType, probe::Hint};
use symphonia::core::io::{MediaSource, MediaSourceStream};
use symphonia::core::meta::MetadataOptions;
use windows_sys::Win32::Media::Audio::{
    CALLBACK_NULL, HWAVEOUT, WAVE_FORMAT_PCM, WAVE_MAPPER, WAVEFORMATEX, WAVEHDR, WHDR_DONE, waveOutClose, waveOutOpen,
    waveOutPrepareHeader, waveOutReset, waveOutUnprepareHeader, waveOutWrite,
};

/// O som vai para o Windows em pedaços deste tamanho, com alguns de reserva.
const BLOCK: Duration = Duration::from_millis(100);
const BLOCKS: usize = 4;
/// De quanto em quanto tempo ver se algum pedaço acabou.
const POLL: Duration = Duration::from_millis(50);
/// Sem saída de som (nenhuma ligada, ou acabou de sair): quando tentar de novo.
const RETRY: Duration = Duration::from_secs(3);
/// Do silêncio ao volume inteiro, em segundos.
const FADE_SECS: f32 = 0.6;

/// De onde vem uma música.
#[derive(Debug, Clone, PartialEq)]
pub enum Song {
    File(PathBuf),
    Embedded { name: &'static str, mp3: &'static [u8] },
}

impl Song {
    fn open(&self) -> Result<Box<dyn MediaSource>, String> {
        Ok(match self {
            Self::File(path) => Box::new(std::fs::File::open(path).map_err(|e| format!("{}: {e}", path.display()))?),
            Self::Embedded { mp3, .. } => Box::new(Cursor::new(*mp3)),
        })
    }

    /// Dá para tocar?
    pub fn check(&self) -> Result<(), String> {
        Tape::open(self).map(|_| ())
    }
}

/// Uma música aberta, que recomeça sozinha ao chegar no fim.
struct Tape {
    song: Song,
    reader: Box<dyn FormatReader>,
    decoder: Box<dyn AudioDecoder>,
    track: u32,
    rate: u32,
    channels: u16,
    /// Já decodificado e ainda não tocado: amostras de todos os canais, em ordem.
    ready: Vec<f32>,
    used: usize,
}

impl Tape {
    fn open(song: &Song) -> Result<Self, String> {
        let fail = |e: Error| tf!("não é um MP3 que dê para tocar: {e}", "not a playable MP3: {e}");
        let stream = MediaSourceStream::new(song.open()?, Default::default());
        let (format, meta) = (FormatOptions::default(), MetadataOptions::default());
        let mut hint = Hint::new();
        hint.with_extension("mp3");
        let reader = symphonia::default::get_probe().probe(&hint, stream, format, meta).map_err(fail)?;
        let track =
            reader.default_track(TrackType::Audio).ok_or(t!("o arquivo não tem som", "the file has no audio"))?;
        let params = track
            .codec_params
            .as_ref()
            .and_then(|p| p.audio())
            .ok_or(t!("o arquivo não tem som", "the file has no audio"))?;
        let decoder = symphonia::default::get_codecs()
            .make_audio_decoder(params, &AudioDecoderOptions::default())
            .map_err(fail)?;
        let track = track.id;
        let mut tape =
            Self { song: song.clone(), reader, decoder, track, rate: 0, channels: 0, ready: Vec::new(), used: 0 };
        // Só o primeiro pedaço diz a taxa e os canais.
        while tape.ready.is_empty() {
            if !tape.decode()? {
                return Err(t!("o MP3 está vazio", "the MP3 is empty").into());
            }
        }
        Ok(tape)
    }

    /// Mais um pedaço do arquivo em `ready`. `false` = acabou.
    fn decode(&mut self) -> Result<bool, String> {
        let packet = match self.reader.next_packet() {
            Ok(Some(packet)) => packet,
            // Cortado no meio: vale como o fim.
            Ok(None) | Err(Error::IoError(_)) => return Ok(false),
            Err(e) => return Err(e.to_string()),
        };
        (self.used, self.ready) = (0, std::mem::take(&mut self.ready));
        self.ready.clear();
        if packet.track_id != self.track {
            return Ok(true);
        }
        match self.decoder.decode(&packet) {
            Ok(audio) => {
                let format = (audio.spec().rate(), audio.spec().channels().count() as u16);
                if self.rate == 0 {
                    (self.rate, self.channels) = format;
                }
                // Um trecho em outro formato sairia na velocidade errada.
                if format == (self.rate, self.channels) {
                    audio.copy_to_vec_interleaved(&mut self.ready);
                }
                Ok(true)
            }
            // Um trecho estragado é pulado.
            Err(Error::DecodeError(_)) => Ok(true),
            Err(e) => Err(e.to_string()),
        }
    }

    /// A próxima amostra. No fim do arquivo, a primeira de novo.
    fn next(&mut self) -> Result<f32, String> {
        while self.used == self.ready.len() {
            if !self.decode()? {
                *self = Self::open(&self.song)?;
            }
        }
        self.used += 1;
        Ok(self.ready[self.used - 1])
    }

    /// O próximo pedaço para o Windows. `gain` vai de onde está até `target`.
    fn block(&mut self, gain: &mut f32, target: f32) -> Result<Vec<i16>, String> {
        let frames = (BLOCK.as_secs_f32() * self.rate as f32) as usize;
        let step = 1.0 / (FADE_SECS * self.rate as f32);
        let mut out = Vec::with_capacity(frames * usize::from(self.channels));
        for _ in 0..frames {
            *gain += (target - *gain).clamp(-step, step);
            for _ in 0..self.channels {
                out.push((self.next()? * *gain * f32::from(i16::MAX)) as i16);
            }
        }
        Ok(out)
    }
}

/// Um pedaço que está com o Windows.
struct Block {
    header: Box<WAVEHDR>,
    /// Lido por ele até o pedaço acabar.
    _samples: Vec<i16>,
}

/// A saída de som, aberta só enquanto há música.
struct Output {
    handle: HWAVEOUT,
    rate: u32,
    channels: u16,
    /// Do mais velho ao mais novo.
    playing: Vec<Block>,
}

const HEADER: u32 = size_of::<WAVEHDR>() as u32;

impl Output {
    /// `None` = não há nenhuma saída de som agora.
    fn open(rate: u32, channels: u16) -> Option<Self> {
        let block = channels * 2;
        let format = WAVEFORMATEX {
            wFormatTag: WAVE_FORMAT_PCM as u16,
            nChannels: channels,
            nSamplesPerSec: rate,
            nAvgBytesPerSec: rate * u32::from(block),
            nBlockAlign: block,
            wBitsPerSample: 16,
            cbSize: 0,
        };
        let mut handle: HWAVEOUT = ptr::null_mut();
        // SAFETY: `handle` e `format` valem durante a chamada, que só lê o
        // formato; sem callback, os outros dois não são usados.
        let error = unsafe { waveOutOpen(&mut handle, WAVE_MAPPER, &format, 0, 0, CALLBACK_NULL) };
        (error == 0).then_some(Self { handle, rate, channels, playing: Vec::new() })
    }

    /// Devolve a memória dos pedaços que já tocaram.
    fn collect(&mut self) {
        let handle = self.handle;
        self.playing.retain_mut(|block| {
            // SAFETY: o Windows muda `dwFlags` quando termina o pedaço, por
            // isso a leitura não pode ser guardada. Terminado, ele não o usa mais.
            let done = unsafe { ptr::read_volatile(&raw const block.header.dwFlags) } & WHDR_DONE != 0;
            if done {
                // SAFETY: o mesmo cabeçalho preparado em `write`.
                unsafe { waveOutUnprepareHeader(handle, &mut *block.header, HEADER) };
            }
            !done
        });
    }

    /// `false` = a saída foi embora.
    fn write(&mut self, mut samples: Vec<i16>) -> bool {
        let mut header = Box::new(WAVEHDR {
            lpData: samples.as_mut_ptr().cast(),
            dwBufferLength: size_of_val(&samples[..]) as u32,
            // SAFETY: só números e ponteiros, que podem ser zero.
            ..unsafe { std::mem::zeroed() }
        });
        // SAFETY: cabeçalho e amostras ficam em `playing`, sem mudar de
        // lugar, até o Windows terminar com eles (`collect` ou `drop`).
        unsafe {
            if waveOutPrepareHeader(self.handle, &mut *header, HEADER) != 0 {
                return false;
            }
            if waveOutWrite(self.handle, &mut *header, HEADER) != 0 {
                waveOutUnprepareHeader(self.handle, &mut *header, HEADER);
                return false;
            }
        }
        self.playing.push(Block { header, _samples: samples });
        true
    }
}

impl Drop for Output {
    fn drop(&mut self) {
        // SAFETY: `waveOutReset` devolve todos os pedaços antes de voltar; só
        // depois a memória deles sai.
        unsafe {
            waveOutReset(self.handle);
            for block in &mut self.playing {
                waveOutUnprepareHeader(self.handle, &mut *block.header, HEADER);
            }
            waveOutClose(self.handle);
        }
    }
}

/// O que deve estar tocando.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Wish {
    pub song: Option<Song>,
    /// De 0 a 1.
    pub volume: f32,
}

/// Para a thread que toca, criada na primeira música.
#[derive(Default)]
pub struct Music {
    last: Wish,
    thread: Option<Sender<Wish>>,
}

impl Music {
    /// Diz o que deve tocar agora; pode ser chamado à vontade.
    pub fn set(&mut self, wish: Wish) {
        if wish == self.last || (self.thread.is_none() && wish.song.is_none()) {
            return;
        }
        self.last = wish.clone();
        let thread = self.thread.get_or_insert_with(|| {
            let (send, receive) = channel();
            std::thread::spawn(move || play(&receive));
            send
        });
        let _ = thread.send(wish);
    }
}

fn play(wishes: &Receiver<Wish>) {
    let (mut wish, mut gain) = (Wish::default(), 0.0);
    let (mut tape, mut output): (Option<Tape>, Option<Output>) = (None, None);
    // A que não abriu, para não tentar a cada passo.
    let mut broken: Option<Song> = None;
    let mut wait = None;
    loop {
        let next = match wait {
            None => wishes.recv().map_err(|_| RecvTimeoutError::Disconnected),
            Some(time) => wishes.recv_timeout(time),
        };
        match next {
            Ok(new) => wish = new,
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
        let same = tape.as_ref().map(|t| &t.song) == wish.song.as_ref();
        let target = if same { wish.volume } else { 0.0 };
        if gain == 0.0 && target == 0.0 {
            // Nada à mostra: a saída fecha depois do que já está nela.
            if let Some(out) = &mut output {
                out.collect();
                if !out.playing.is_empty() {
                    wait = Some(POLL);
                    continue;
                }
            }
            output = None;
            if !same && wish.volume > 0.0 && wish.song != broken {
                // A próxima. A anterior só é esquecida quando há outra.
                if let Some(song) = &wish.song {
                    match Tape::open(song) {
                        Ok(new) => (tape, broken, wait) = (Some(new), None, Some(Duration::ZERO)),
                        Err(e) => {
                            eprintln!("música: {e}");
                            broken = wish.song.clone();
                            wait = None;
                        }
                    }
                    continue;
                }
            }
            wait = None;
            continue;
        }

        let Some(current) = &mut tape else { continue };
        if output.as_ref().is_none_or(|o| (o.rate, o.channels) != (current.rate, current.channels)) {
            output = Output::open(current.rate, current.channels);
        }
        let Some(out) = &mut output else {
            // Sem onde tocar não há o que baixar aos poucos.
            (gain, wait) = (0.0, if target > 0.0 { Some(RETRY) } else { Some(Duration::ZERO) });
            continue;
        };
        wait = Some(POLL);
        out.collect();
        while out.playing.len() < BLOCKS && (gain > 0.0 || target > 0.0) {
            match current.block(&mut gain, target).map(|samples| out.write(samples)) {
                Ok(true) => {}
                Ok(false) => {
                    (output, gain, wait) = (None, 0.0, Some(RETRY));
                    break;
                }
                Err(e) => {
                    eprintln!("música: {e}");
                    (broken, tape, gain) = (tape.take().map(|t| t.song), None, 0.0);
                    break;
                }
            }
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// Um MP3 mudo de `frames` quadros: só os cabeçalhos (128 kbps, 44,1 kHz,
    /// estéreo), com tudo zerado depois.
    pub fn silence(frames: usize) -> &'static [u8] {
        let mut frame = vec![0u8; 417];
        frame[..4].copy_from_slice(&[0xFF, 0xFB, 0x90, 0x00]);
        frame.repeat(frames).leak()
    }

    fn song(mp3: &'static [u8]) -> Song {
        Song::Embedded { name: "teste.mp3", mp3 }
    }

    #[test]
    fn a_song_starts_again_at_the_end() {
        let mut tape = Tape::open(&song(silence(10))).unwrap();
        assert_eq!((tape.rate, tape.channels), (44_100, 2));
        // Dez quadros dão uns 0,26 s; aqui vai um segundo.
        let mut gain = 0.0;
        for _ in 0..10 {
            assert_eq!(tape.block(&mut gain, 0.5).unwrap().len(), 4410 * 2);
        }
    }

    #[test]
    fn the_volume_changes_little_by_little() {
        let mut tape = Tape::open(&song(silence(10))).unwrap();
        let mut gain = 0.0;
        tape.block(&mut gain, 0.5).unwrap();
        assert!((gain - 0.1 / FADE_SECS).abs() < 0.01, "{gain}");
        for _ in 0..5 {
            tape.block(&mut gain, 0.5).unwrap();
        }
        assert_eq!(gain, 0.5);
        for _ in 0..5 {
            tape.block(&mut gain, 0.0).unwrap();
        }
        assert_eq!(gain, 0.0);
    }

    #[test]
    fn what_is_not_an_mp3_is_refused() {
        assert!(song(silence(10)).check().is_ok());
        assert!(song(b"nada").check().is_err());
        assert!(song(&[]).check().is_err());
        assert!(Song::File("nao/existe.mp3".into()).check().unwrap_err().contains("existe.mp3"));
    }
}
