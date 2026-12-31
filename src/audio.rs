//! Reproducción por partes (el archivo nunca se carga entero), cambio de velocidad
//! sin alterar el tono, grabación del micrófono y detección de frases.
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, Sample, SampleFormat, SizedSample};
use std::collections::VecDeque;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};
use symphonia::core::codecs::audio::{AudioDecoder, AudioDecoderOptions};
use symphonia::core::errors::Error as SymError;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatOptions, FormatReader, SeekMode, SeekTo, TrackType};
use symphonia::core::io::MediaSourceStream;
use symphonia::core::units::{Time, TimeBase};

// ---------------------------------------------------------------- Decodificador
pub struct Decoder {
    format: Box<dyn FormatReader>,
    dec: Box<dyn AudioDecoder>,
    track: u32,
    tb: TimeBase,
    pub rate: u32,
    pub duration_ms: Option<f64>,
    tmp: Vec<f32>,
}

impl Decoder {
    pub fn open(path: &Path) -> Result<Self, String> {
        let file = File::open(path).map_err(|e| format!("No se pudo abrir el audio: {e}"))?;
        let mut hint = Hint::new();
        if let Some(e) = path.extension().and_then(|e| e.to_str()) {
            hint.with_extension(e);
        }
        let mss = MediaSourceStream::new(Box::new(file), Default::default());
        let bad = |e: SymError| format!("Formato de audio no compatible ({e}). Conviértelo a MP3.");
        let format = symphonia::default::get_probe()
            .probe(&hint, mss, FormatOptions::default(), Default::default())
            .map_err(bad)?;
        let tr = format.default_track(TrackType::Audio).ok_or("El archivo no contiene audio.")?;
        let params = tr
            .codec_params
            .as_ref()
            .and_then(|c| c.audio())
            .ok_or("El archivo no contiene audio compatible.")?;
        let rate = params.sample_rate.ok_or("El audio no indica su frecuencia.")?;
        let dec = symphonia::default::get_codecs()
            .make_audio_decoder(params, &AudioDecoderOptions::default())
            .map_err(bad)?;
        let tb = tr.time_base.or_else(|| TimeBase::try_from_recip(rate)).ok_or("Audio sin base de tiempo.")?;
        let duration_ms = tr.duration.and_then(|d| tb.calc_duration(d)).map(|t| t.as_secs_f64() * 1000.0);
        let track = tr.id;
        Ok(Self { format, dec, track, tb, rate, duration_ms, tmp: vec![] })
    }

    pub fn seek(&mut self, ms: f64) -> Result<(), String> {
        let ns = (ms.max(0.0) * 1e6) as i128;
        let time = Time::try_from_nanos_i128(ns).ok_or("Tiempo no válido")?;
        self.format
            .seek(SeekMode::Accurate, SeekTo::Time { time, track_id: Some(self.track) })
            .map_err(|e| format!("No se pudo mover el audio: {e}"))?;
        self.dec.reset();
        Ok(())
    }

    /// Siguiente trozo en mono: agrega las muestras a `out` y devuelve su tiempo en ms.
    pub fn next(&mut self, out: &mut Vec<f32>) -> Option<f64> {
        loop {
            let p = match self.format.next_packet() {
                Ok(Some(p)) => p,
                _ => return None,
            };
            if p.track_id != self.track {
                continue;
            }
            let ms = self.tb.calc_time_saturating(p.pts).as_secs_f64() * 1000.0;
            let buf = match self.dec.decode(&p) {
                Ok(b) => b,
                Err(SymError::DecodeError(_)) => continue,
                Err(_) => return None,
            };
            let ch = buf.spec().channels().count().max(1);
            self.rate = buf.spec().rate();
            self.tmp.resize(buf.samples_interleaved(), 0.0);
            buf.copy_to_slice_interleaved(&mut self.tmp);
            if self.tmp.is_empty() {
                continue;
            }
            out.extend(self.tmp.chunks_exact(ch).map(|f| f.iter().sum::<f32>() / ch as f32));
            return Some(ms);
        }
    }
}

// ---------------------------------------------------------------- Velocidad (WSOLA)
/// Cambia la duración solapando tramos parecidos, así la voz conserva su tono.
pub struct Stretch {
    inp: Vec<f32>,
    base_ms: f64,
    frac: f64,
    mid: Vec<f32>,
    rate: f64,
    seq: usize,
    ov: usize,
    seek: usize,
}

impl Stretch {
    pub fn new(rate: u32, start_ms: f64) -> Self {
        let n = |ms: f64| (rate as f64 * ms / 1000.0) as usize;
        Self {
            inp: vec![], base_ms: start_ms, frac: 0.0, mid: vec![], rate: rate as f64,
            seq: n(50.0), ov: n(10.0).max(1), seek: n(15.0).max(1),
        }
    }
    pub fn push(&mut self, s: &[f32]) {
        self.inp.extend_from_slice(s);
    }
    fn drop_input(&mut self, n: usize) {
        let n = n.min(self.inp.len());
        self.inp.drain(..n);
        self.base_ms += n as f64 * 1000.0 / self.rate;
    }
    /// Devuelve (ms de inicio, ms por muestra). None = falta entrada.
    pub fn pull(&mut self, speed: f64, flush: bool, out: &mut Vec<f32>) -> Option<(f64, f64)> {
        let t = self.base_ms;
        let step = 1000.0 / self.rate;
        if (speed - 1.0).abs() < 0.01 {
            let need = self.ov.max(self.seq / 2);
            if self.inp.is_empty() || (self.inp.len() < need && !flush) {
                return None;
            }
            let n = self.inp.len();
            if !self.mid.is_empty() && n >= self.ov {
                for i in 0..self.ov {
                    let k = i as f32 / self.ov as f32;
                    out.push(self.mid[i] * (1.0 - k) + self.inp[i] * k);
                }
                out.extend_from_slice(&self.inp[self.ov..]);
            } else {
                out.extend_from_slice(&self.inp);
            }
            self.mid.clear();
            self.drop_input(n);
            return Some((t, step));
        }
        let hop = self.seq - self.ov;
        let adv = hop as f64 * speed + self.frac;
        let need = (self.seq + self.seek).max(adv.ceil() as usize + 1);
        if self.inp.len() < need {
            if !flush || self.inp.is_empty() {
                return None;
            }
            out.extend_from_slice(&self.inp);
            self.mid.clear();
            let n = self.inp.len();
            self.drop_input(n);
            return Some((t, step));
        }
        let mut k = 0;
        if self.mid.is_empty() {
            out.extend_from_slice(&self.inp[..hop]);
        } else {
            let mut best = f32::MIN;
            for o in (0..self.seek).step_by(2) {
                let (mut dot, mut en) = (0.0f32, 1e-6f32);
                for (a, b) in self.mid.iter().zip(&self.inp[o..o + self.ov]).step_by(2) {
                    dot += a * b;
                    en += b * b;
                }
                let c = dot / en.sqrt();
                if c > best {
                    best = c;
                    k = o;
                }
            }
            for i in 0..self.ov {
                let f = i as f32 / self.ov as f32;
                out.push(self.mid[i] * (1.0 - f) + self.inp[k + i] * f);
            }
            out.extend_from_slice(&self.inp[k + self.ov..k + hop]);
        }
        self.mid.clear();
        self.mid.extend_from_slice(&self.inp[k + hop..k + self.seq]);
        let n = adv as usize;
        self.frac = adv - n as f64;
        self.drop_input(n);
        Some((t, speed * step))
    }
}

// ---------------------------------------------------------------- Reproductor
struct Chunk {
    data: Vec<f32>,
    at: usize,
    ms: f64,
    step: f64,
}

enum Cmd {
    File { from: f64, to: Option<f64> },
    Mem(Arc<Clip>),
}

#[derive(Default)]
struct Inner {
    cmd: Option<Cmd>,
    queue: VecDeque<Chunk>,
    paused: bool,
    decoding: bool,
    ended: bool,
    pos: f64,
    speed: f64,
    quit: bool,
    error: Option<String>,
    /// Fallo de la salida; se borra si el audio se recupera solo.
    stalled: Option<(String, Instant)>,
}

#[derive(Default)]
struct Shared {
    m: Mutex<Inner>,
    cv: Condvar,
}

pub struct Player {
    sh: Arc<Shared>,
    _stream: cpal::Stream,
    pub duration_ms: Option<f64>,
}

const MAX_QUEUED: usize = 6;

impl Player {
    pub fn open(path: &Path) -> Result<Self, String> {
        let dec = Decoder::open(path)?;
        let duration_ms = dec.duration_ms;
        let dev = cpal::default_host().default_output_device().ok_or("No se encontró una salida de audio.")?;
        let sup = dev.default_output_config().map_err(|e| format!("Salida de audio no disponible: {e}"))?;
        let sh = Arc::new(Shared::default());
        sh.m.lock().unwrap().speed = 1.0;
        let cfg: cpal::StreamConfig = sup.config();
        let out_rate = cfg.sample_rate;
        let s = sh.clone();
        let stream = match sup.sample_format() {
            SampleFormat::F32 => out_stream::<f32>(&dev, cfg, s),
            SampleFormat::I16 => out_stream::<i16>(&dev, cfg, s),
            SampleFormat::I32 => out_stream::<i32>(&dev, cfg, s),
            SampleFormat::U16 => out_stream::<u16>(&dev, cfg, s),
            SampleFormat::U8 => out_stream::<u8>(&dev, cfg, s),
            SampleFormat::I24 => out_stream::<cpal::I24>(&dev, cfg, s),
            f => Err(format!("Formato de salida no compatible: {f}")),
        }?;
        stream.play().map_err(|e| format!("No se pudo iniciar el audio: {e}"))?;
        let s = sh.clone();
        std::thread::Builder::new()
            .name("audio".into())
            .stack_size(512 * 1024)
            .spawn(move || feed(dec, s, out_rate))
            .map_err(|e| e.to_string())?;
        Ok(Self { sh, _stream: stream, duration_ms })
    }

    fn start(&self, cmd: Cmd, pos: f64) {
        let mut g = self.sh.m.lock().unwrap();
        g.cmd = Some(cmd);
        g.queue.clear();
        g.paused = false;
        g.decoding = true;
        g.ended = false;
        g.pos = pos;
        self.sh.cv.notify_all();
    }
    pub fn play(&self, from: f64, to: Option<f64>) {
        self.start(Cmd::File { from, to }, from);
    }
    pub fn play_clip(&self, clip: Arc<Clip>) {
        self.start(Cmd::Mem(clip), 0.0);
    }
    pub fn stop(&self) {
        let mut g = self.sh.m.lock().unwrap();
        g.cmd = None;
        g.queue.clear();
        g.decoding = false;
        g.ended = true;
        self.sh.cv.notify_all();
    }
    pub fn set_paused(&self, p: bool) {
        self.sh.m.lock().unwrap().paused = p;
    }
    pub fn paused(&self) -> bool {
        self.sh.m.lock().unwrap().paused
    }
    pub fn set_speed(&self, s: f32) {
        self.sh.m.lock().unwrap().speed = s as f64;
    }
    pub fn pos_ms(&self) -> f64 {
        self.sh.m.lock().unwrap().pos
    }
    pub fn ended(&self) -> bool {
        self.sh.m.lock().unwrap().ended
    }
    pub fn take_error(&self) -> Option<String> {
        let mut g = self.sh.m.lock().unwrap();
        if g.stalled.as_ref().is_some_and(|(_, t)| t.elapsed() > Duration::from_millis(1500)) {
            return g.stalled.take().map(|(e, _)| e);
        }
        g.error.take()
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        let mut g = self.sh.m.lock().unwrap();
        g.quit = true;
        self.sh.cv.notify_all();
    }
}

fn out_stream<T: SizedSample + FromSample<f32>>(
    dev: &cpal::Device,
    cfg: cpal::StreamConfig,
    sh: Arc<Shared>,
) -> Result<cpal::Stream, String> {
    let ch = cfg.channels as usize;
    let sh2 = sh.clone();
    dev.build_output_stream(
        cfg,
        move |data: &mut [T], _: &cpal::OutputCallbackInfo| {
            let mut g = sh.m.lock().unwrap();
            let g = &mut *g;
            g.stalled = None;
            let mut wake = false;
            for frame in data.chunks_mut(ch) {
                let mut v = 0.0;
                if !g.paused {
                    if let Some(c) = g.queue.front_mut() {
                        v = c.data[c.at];
                        g.pos = c.ms + c.at as f64 * c.step;
                        c.at += 1;
                        if c.at >= c.data.len() {
                            g.queue.pop_front();
                            wake = true;
                        }
                    } else if !g.decoding {
                        g.ended = true;
                    }
                }
                frame.fill(T::from_sample(v.clamp(-1.0, 1.0)));
            }
            if wake {
                sh.cv.notify_all();
            }
        },
        move |e| {
            use cpal::ErrorKind::*;
            if !matches!(e.kind(), DeviceChanged | Xrun | RealtimeDenied) {
                let mut g = sh2.m.lock().unwrap();
                g.stalled.get_or_insert_with(|| (format!("La salida de audio se detuvo ({e}). Vuelve a entrar en la sección."), Instant::now()));
            }
        },
        None,
    )
    .map_err(|e| format!("No se pudo abrir la salida de audio: {e}"))
}

/// Convierte la frecuencia del archivo a la de la tarjeta (interpolación lineal).
#[derive(Default)]
struct Resample {
    frac: f64,
    last: f32,
}
impl Resample {
    fn run(&mut self, inp: &[f32], ratio: f64) -> Vec<f32> {
        // ratio = muestras de entrada por muestra de salida
        let mut out = Vec::with_capacity((inp.len() as f64 / ratio) as usize + 2);
        let at = |i: usize| if i == 0 { self.last } else { inp[i - 1] };
        let mut p = self.frac;
        while (p as usize) < inp.len() {
            let i = p as usize;
            let f = (p - i as f64) as f32;
            out.push(at(i) * (1.0 - f) + at(i + 1) * f);
            p += ratio;
        }
        self.frac = p - inp.len() as f64;
        self.last = *inp.last().unwrap_or(&self.last);
        out
    }
}

/// Hilo que decodifica solo unos milisegundos por delante de lo que suena.
fn feed(mut dec: Decoder, sh: Arc<Shared>, out_rate: u32) {
    let mut cmd: Option<Cmd> = None;
    loop {
        if cmd.is_none() {
            let mut g = sh.m.lock().unwrap();
            loop {
                if g.quit {
                    return;
                }
                cmd = g.cmd.take();
                if cmd.is_some() {
                    break;
                }
                g = sh.cv.wait(g).unwrap();
            }
        }
        // Espera hueco en la cola. Err = nueva orden o salida.
        let wait = || -> Result<f64, ()> {
            let mut g = sh.m.lock().unwrap();
            loop {
                if g.quit || g.cmd.is_some() || !g.decoding {
                    return Err(());
                }
                if g.queue.len() < MAX_QUEUED {
                    return Ok(g.speed);
                }
                g = sh.cv.wait(g).unwrap();
            }
        };
        let push = |c: Chunk| {
            let mut g = sh.m.lock().unwrap();
            if g.cmd.is_none() && g.decoding && !c.data.is_empty() {
                g.queue.push_back(c);
            }
        };
        let done = |err: Option<String>| {
            let mut g = sh.m.lock().unwrap();
            if g.cmd.is_none() {
                g.decoding = false;
                if err.is_some() {
                    g.error = err;
                    g.ended = true;
                }
            }
        };
        let mut rs = Resample::default();
        match cmd.take().unwrap() {
            Cmd::Mem(clip) => {
                let ratio = clip.rate as f64 / out_rate as f64;
                let n = (clip.rate as usize / 25).max(1);
                let mut finished = true;
                for (i, c) in clip.data.chunks(n).enumerate() {
                    if wait().is_err() {
                        finished = false;
                        break;
                    }
                    let f: Vec<f32> = c.iter().map(|&s| s as f32 / 32768.0).collect();
                    let ms = (i * n) as f64 * 1000.0 / clip.rate as f64;
                    push(Chunk { data: rs.run(&f, ratio), at: 0, ms, step: 1000.0 / out_rate as f64 });
                }
                if finished {
                    done(None);
                }
            }
            Cmd::File { from, to } => {
                if let Err(e) = dec.seek(from) {
                    done(Some(e));
                    continue;
                }
                let mut st: Option<Stretch> = None;
                let mut raw = vec![];
                let mut eof = false;
                loop {
                    let Ok(speed) = wait() else { break };
                    let mut out = vec![];
                    let got = st.as_mut().and_then(|s| s.pull(speed, eof, &mut out));
                    if let Some((ms, step)) = got {
                        let ratio = dec.rate as f64 / out_rate as f64;
                        push(Chunk { data: rs.run(&out, ratio), at: 0, ms, step: step * ratio });
                        continue;
                    }
                    if eof {
                        done(None);
                        break;
                    }
                    raw.clear();
                    match dec.next(&mut raw) {
                        None => eof = true,
                        Some(ms) => {
                            let per = 1000.0 / dec.rate as f64;
                            let end = ms + raw.len() as f64 * per;
                            if let Some(t) = to {
                                if end >= t {
                                    raw.truncate(((t - ms).max(0.0) / per) as usize);
                                    eof = true;
                                }
                            }
                            let skip = (((from - ms).max(0.0) / per) as usize).min(raw.len());
                            if skip < raw.len() {
                                st.get_or_insert_with(|| Stretch::new(dec.rate, ms + skip as f64 * per))
                                    .push(&raw[skip..]);
                            }
                        }
                    }
                }
            }
        }
    }
}

// ---------------------------------------------------------------- Micrófono
pub struct Clip {
    pub rate: u32,
    pub data: Vec<i16>,
}

pub struct Recorder {
    buf: Arc<Mutex<Vec<i16>>>,
    rate: u32,
    _stream: cpal::Stream,
}

impl Recorder {
    pub fn start() -> Result<Self, String> {
        let dev = cpal::default_host().default_input_device().ok_or("No se encontró un micrófono.")?;
        let sup = dev.default_input_config().map_err(|e| format!("Micrófono no disponible: {e}"))?;
        let cfg: cpal::StreamConfig = sup.config();
        let rate = cfg.sample_rate;
        let buf = Arc::new(Mutex::new(vec![]));
        let b = buf.clone();
        let stream = match sup.sample_format() {
            SampleFormat::F32 => in_stream::<f32>(&dev, cfg, b),
            SampleFormat::I16 => in_stream::<i16>(&dev, cfg, b),
            SampleFormat::I32 => in_stream::<i32>(&dev, cfg, b),
            SampleFormat::U16 => in_stream::<u16>(&dev, cfg, b),
            SampleFormat::U8 => in_stream::<u8>(&dev, cfg, b),
            SampleFormat::I24 => in_stream::<cpal::I24>(&dev, cfg, b),
            f => Err(format!("Formato de micrófono no compatible: {f}")),
        }?;
        stream.play().map_err(|e| format!("No se pudo grabar: {e}"))?;
        Ok(Self { buf, rate, _stream: stream })
    }
    pub fn finish(self) -> Clip {
        let data = std::mem::take(&mut *self.buf.lock().unwrap());
        Clip { rate: self.rate, data }
    }
}

fn in_stream<T: SizedSample>(
    dev: &cpal::Device,
    cfg: cpal::StreamConfig,
    buf: Arc<Mutex<Vec<i16>>>,
) -> Result<cpal::Stream, String>
where
    f32: FromSample<T>,
{
    let ch = cfg.channels as usize;
    let max = cfg.sample_rate as usize * 60; // un minuto como máximo
    dev.build_input_stream(
        cfg,
        move |d: &[T], _: &cpal::InputCallbackInfo| {
            let mut b = buf.lock().unwrap();
            for f in d.chunks_exact(ch) {
                if b.len() >= max {
                    break;
                }
                let v = f.iter().map(|&s| f32::from_sample(s)).sum::<f32>() / ch as f32;
                b.push((v.clamp(-1.0, 1.0) * 32767.0) as i16);
            }
        },
        |e| eprintln!("micrófono: {e}"),
        None,
    )
    .map_err(|e| format!("No se pudo abrir el micrófono: {e}"))
}

// ---------------------------------------------------------------- Análisis
/// Volumen (RMS) cada 10 ms.
pub fn envelope_of(data: impl Iterator<Item = f32>, rate: u32) -> Vec<f32> {
    let n = (rate as usize / 100).max(1);
    let (mut out, mut acc, mut c) = (vec![], 0.0f32, 0);
    for v in data {
        acc += v * v;
        c += 1;
        if c == n {
            out.push((acc / n as f32).sqrt());
            acc = 0.0;
            c = 0;
        }
    }
    out
}

pub fn envelope(path: PathBuf, from: f64, to: f64) -> Result<Vec<f32>, String> {
    let mut d = Decoder::open(&path)?;
    d.seek(from)?;
    let mut raw = vec![];
    let mut env = vec![];
    let mut rest: Vec<f32> = vec![];
    while let Some(ms) = {
        raw.clear();
        d.next(&mut raw)
    } {
        if ms >= to {
            break;
        }
        let per = 1000.0 / d.rate as f64;
        let a = (((from - ms).max(0.0) / per) as usize).min(raw.len());
        let b = (((to - ms) / per) as usize).clamp(a, raw.len());
        rest.extend_from_slice(&raw[a..b]);
        let n = (d.rate as usize / 100).max(1);
        let whole = rest.len() / n * n;
        env.extend(envelope_of(rest[..whole].iter().copied(), d.rate));
        rest.drain(..whole);
    }
    Ok(env)
}

/// Divide en frases usando las pausas. Devuelve índices de tramos de 10 ms.
pub fn phrases(env: &[f32]) -> Vec<(usize, usize)> {
    if env.is_empty() {
        return vec![];
    }
    let mut s = env.to_vec();
    s.sort_by(f32::total_cmp);
    let q = |p: f64| s[((s.len() - 1) as f64 * p) as usize];
    let (noise, loud) = (q(0.10), q(0.90));
    let thr = (noise + (loud - noise) * 0.12).max(0.002);
    // Tramos con voz separados por pausas de al menos `gap`.
    let runs = |a: usize, b: usize, gap: usize| {
        let mut v: Vec<(usize, usize)> = vec![];
        for i in a..b {
            if env[i] > thr {
                match v.last_mut() {
                    Some(l) if i - l.1 < gap => l.1 = i + 1,
                    _ => v.push((i, i + 1)),
                }
            }
        }
        v.retain(|r| r.1 - r.0 >= 8);
        v
    };
    let mut out: Vec<(usize, usize)> = vec![];
    for (a, b) in runs(0, env.len(), 35) {
        if b - a > 700 {
            out.extend(runs(a, b, 15)); // frase larga: acepta pausas más cortas
        } else {
            out.push((a, b));
        }
    }
    // Une trozos demasiado cortos con su vecino cercano.
    let mut merged: Vec<(usize, usize)> = vec![];
    for r in out {
        match merged.last_mut() {
            Some(l) if r.0 - l.1 < 70 && (l.1 - l.0 < 120 || r.1 - r.0 < 120) && r.1 - l.0 < 600 => l.1 = r.1,
            _ => merged.push(r),
        }
    }
    // Margen para no cortar el inicio ni el final.
    let n = merged.len();
    (0..n)
        .map(|i| {
            let lo = if i == 0 { 0 } else { (merged[i - 1].1 + merged[i].0) / 2 };
            let hi = if i + 1 == n { env.len() } else { (merged[i].1 + merged[i + 1].0) / 2 };
            (merged[i].0.saturating_sub(12).max(lo), (merged[i].1 + 15).min(hi))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn estira_sin_cambiar_tono() {
        let rate = 44100;
        let tone: Vec<f32> = (0..rate * 2).map(|i| (i as f32 * 220.0 * std::f32::consts::TAU / rate as f32).sin()).collect();
        for speed in [0.75, 1.0, 1.5, 2.0] {
            let mut st = Stretch::new(rate as u32, 0.0);
            st.push(&tone);
            let mut out = vec![];
            while st.pull(speed, true, &mut out).is_some() {}
            let secs = out.len() as f64 / rate as f64;
            assert!((secs - 2.0 / speed).abs() < 0.12, "velocidad {speed}: {secs}s");
            let cross = out.windows(2).filter(|w| w[0] < 0.0 && w[1] >= 0.0).count() as f64 / secs;
            assert!((cross - 220.0).abs() < 6.0, "velocidad {speed}: {cross} Hz");
        }
    }

    #[test]
    fn detecta_frases() {
        let mut env = vec![0.001; 50];
        for len in [200, 150, 300] {
            env.extend(vec![0.2; len]);
            env.extend(vec![0.001; 60]);
        }
        let p = phrases(&env);
        assert_eq!(p.len(), 3, "{p:?}");
        assert!(p[0].0 <= 50 && p[0].1 >= 250);
    }

    /// Saltar a un punto debe dar el mismo audio que llegar a él sin saltos.
    /// Ejecutar con: TOEFL_AUDIO=ruta.mp3 cargo test --release -- --ignored
    #[test]
    #[ignore]
    fn salto_exacto() {
        let p = PathBuf::from(std::env::var("TOEFL_AUDIO").unwrap());
        let mut d = Decoder::open(&p).unwrap();
        println!("duración {:?} ms", d.duration_ms);
        let mut all = vec![];
        let t = std::time::Instant::now();
        while d.next(&mut all).is_some() {}
        println!("decodificar todo: {:?}", t.elapsed());
        let env = envelope_of(all.iter().copied(), d.rate);
        for from in [111_040.0, 929_680.0, 1_894_399.0, 158_720.0] {
            let t = std::time::Instant::now();
            let e = envelope(p.clone(), from, from + 3000.0).unwrap();
            let k = (from / 10.0) as usize;
            let score = |o: i64| -> f32 { e.iter().enumerate().map(|(i, v)| (v - env[(k + i) .saturating_add_signed(o as isize)]).abs()).sum() };
            let best = (-20..=20).min_by(|&a, &b| score(a).total_cmp(&score(b))).unwrap();
            println!("salto a {from}: desfase {} ms, {:?}", best * 10, t.elapsed());
            assert!(best.abs() <= 3);
        }
    }
}
