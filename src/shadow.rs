//! Shadowing: escuchar una frase, repetirla y compararse con el original.
use crate::app::Shared;
use crate::audio::{self, Clip, Player, Recorder};
use crate::data::{self, Cue, FileRef};
use crate::theme::{self, big, card, card_with, dim, pal};
use egui::{Color32, Rect, RichText, Stroke, Ui};
use std::path::PathBuf;
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

struct Part {
    label: String,
    from: f64,
    to: f64,
}

#[derive(PartialEq, Clone, Copy)]
enum Phase {
    Idle,
    Listen,
    Turn(Instant, Duration),
    Whole,
    CompareOrig,
    CompareMine,
}

struct Mine {
    clip: Arc<Clip>,
    env: Vec<f32>,
}

struct Open {
    source: usize,
    path: PathBuf,
    player: Player,
    parts: Vec<Part>,
    cues: Vec<Cue>,
    part: usize,
    loading: Option<mpsc::Receiver<Result<Vec<f32>, String>>>,
    env: Vec<f32>,
    phrases: Vec<(usize, usize)>,
    idx: usize,
    rep: u32,
    phase: Phase,
    rec: Option<Recorder>,
    mine: Option<Mine>,
}

pub struct Shadow {
    sources: Vec<(FileRef, Option<PathBuf>)>,
    open: Option<Open>,
    error: Option<String>,
    show_text: bool,
    auto: bool,
}

fn parts_from_json(json: &PathBuf) -> Result<Vec<Part>, String> {
    let set = data::load_listening(json)?;
    let mut v = vec![];
    for b in data::blocks(&set.questions) {
        let first = &set.questions[b.start];
        if first.context_start.is_some_and(|c| first.start.unwrap_or(0.0) - c > 15_000.0) {
            let (from, to) = data::clip_of(&set, &b, b.start);
            let label = format!("Conversación o charla, preguntas {} a {}", first.id, set.questions[b.end - 1].id);
            v.push(Part { label, from, to });
            continue;
        }
        for i in b.clone() {
            let q = &set.questions[i];
            let (from, to) = data::clip_of(&set, &b, i);
            v.push(Part { label: format!("Diálogo {}: {}", q.id, q.question), from, to });
        }
    }
    Ok(v)
}

impl Shadow {
    pub fn new(sh: &Shared) -> Self {
        let mut sources = vec![];
        if let Some(root) = &sh.root {
            let d = root.join("Data");
            for f in data::list(&d.join("Shadowing"), true, data::AUDIO_EXTS) {
                let json = f.path.with_extension("json");
                let label = format!("Shadowing / {}", f.label);
                sources.push((FileRef { label, path: f.path }, json.is_file().then_some(json)));
            }
            for (name, dir) in [("Práctica", d.join("Practice/Listening")), ("Examen", d.join("Listening/Audios Descargados")), ("Listening", d.join("Listening"))] {
                for f in data::list_pairs(&dir) {
                    if let Some(a) = data::audio_for(&f.path) {
                        let label = format!("{name} / {}", a.file_name().unwrap_or_default().to_string_lossy());
                        sources.push((FileRef { label, path: a }, Some(f.path)));
                    }
                }
            }
        }
        let mut s = Self { sources, open: None, error: None, show_text: false, auto: false };
        if !s.sources.is_empty() {
            s.select(0);
        }
        s
    }

    fn select(&mut self, i: usize) {
        self.open = None;
        self.error = None;
        let (f, json) = &self.sources[i];
        let made = Player::open(&f.path).and_then(|player| {
            let parts = match json {
                Some(j) => parts_from_json(j)?,
                None => {
                    let total = player.duration_ms.unwrap_or(3_600_000.0);
                    let n = (total / 60_000.0).ceil().max(1.0) as usize;
                    (0..n)
                        .map(|k| Part {
                            label: format!("Minuto {}", k + 1),
                            from: k as f64 * 60_000.0,
                            to: ((k + 1) as f64 * 60_000.0).min(total),
                        })
                        .collect()
                }
            };
            let cues = data::load_cues(&f.path);
            Ok(Open {
                source: i, path: f.path.clone(), player, parts, cues, part: 0, loading: None, env: vec![], phrases: vec![],
                idx: 0, rep: 0, phase: Phase::Idle, rec: None, mine: None,
            })
        });
        match made {
            Ok(mut o) => {
                o.load(0);
                self.open = Some(o);
            }
            Err(e) => self.error = Some(e),
        }
    }

    /// true = volver al menú.
    pub fn ui(&mut self, ui: &mut Ui, sh: &mut Shared) -> bool {
        let mut back = false;
        let mut pick = None;
        egui::Panel::top("s_top").show(ui, |ui| {
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.heading("Shadowing");
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    back = ui.button("Volver al menú").clicked();
                });
            });
            ui.add_space(6.0);
        });
        if let Some(o) = &mut self.open {
            o.tick(ui, sh, self.auto);
        }
        if let Some(o) = &mut self.open {
            egui::Panel::left("s_parts").default_size(320.0).show(ui, |ui| {
                ui.add_space(8.0);
                if self.sources.len() > 1 {
                    let mut cur = o.source;
                    egui::ComboBox::from_id_salt("s_src")
                        .width(ui.available_width() - 8.0)
                        .selected_text(&self.sources[cur].0.label)
                        .show_ui(ui, |ui| {
                            for (i, (f, _)) in self.sources.iter().enumerate() {
                                ui.selectable_value(&mut cur, i, &f.label);
                            }
                        });
                    if cur != o.source {
                        pick = Some(cur);
                    }
                }
                let mut go = None;
                egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    ui.with_layout(egui::Layout::top_down_justified(egui::Align::Min), |ui| {
                        for (i, p) in o.parts.iter().enumerate() {
                            if ui.add(egui::Button::selectable(i == o.part, RichText::new(&p.label).small()).wrap()).clicked() {
                                go = Some(i);
                            }
                        }
                    });
                });
                if let Some(i) = go {
                    o.load(i);
                }
            });
        }
        egui::CentralPanel::default().show(ui, |ui| {
            theme::page(ui, "s_main", 860.0, |ui| {
                if let Some(e) = &self.error {
                    ui.colored_label(pal(ui).err, e);
                    if self.sources.len() > 1 {
                        for (i, (f, _)) in self.sources.iter().enumerate() {
                            if ui.button(&f.label).clicked() {
                                pick = Some(i);
                            }
                        }
                    }
                }
                match &mut self.open {
                    Some(o) => o.main(ui, sh, &mut self.show_text, &mut self.auto),
                    None if self.sources.is_empty() => {
                        card(ui, |ui| {
                            ui.label(big(ui, "No hay audios todavía", 1.2));
                            ui.label("Pon un audio en Data/Shadowing, o un audio con su JSON en Data/Practice/Listening.");
                        });
                    }
                    None => {}
                }
            });
        });
        if let Some(i) = pick {
            self.select(i);
        }
        back
    }
}

impl Open {
    fn load(&mut self, part: usize) {
        self.halt();
        self.part = part;
        self.idx = 0;
        self.mine = None;
        self.env.clear();
        self.phrases.clear();
        let (tx, rx) = mpsc::channel();
        let (path, from, to) = (self.path.clone(), self.parts[part].from, self.parts[part].to);
        std::thread::spawn(move || {
            let _ = tx.send(audio::envelope(path, from, to));
        });
        self.loading = Some(rx);
    }

    fn halt(&mut self) {
        self.player.stop();
        self.rec = None;
        self.phase = Phase::Idle;
        self.rep = 0;
    }

    fn range(&self) -> Option<(f64, f64)> {
        let f = self.parts[self.part].from;
        self.phrases.get(self.idx).map(|&(a, b)| (f + a as f64 * 10.0, f + b as f64 * 10.0))
    }

    fn listen(&mut self, sh: &mut Shared) {
        let Some((a, b)) = self.range() else { return };
        if sh.settings.shadow_rec && !sh.settings.shadow_gap {
            self.record(sh);
        }
        self.player.set_speed(sh.settings.shadow_speed);
        self.player.play(a, Some(b));
        self.phase = Phase::Listen;
    }

    fn record(&mut self, sh: &mut Shared) {
        match Recorder::start() {
            Ok(r) => self.rec = Some(r),
            Err(e) => {
                sh.settings.shadow_rec = false;
                sh.toast(e, false);
            }
        }
    }

    fn keep(&mut self, sh: &mut Shared) {
        if let Some(r) = self.rec.take() {
            let clip = r.finish();
            if clip.data.len() > clip.rate as usize / 5 {
                let env = audio::envelope_of(clip.data.iter().map(|&s| s as f32 / 32768.0), clip.rate);
                if env.iter().copied().fold(0.0, f32::max) > 0.004 {
                    self.mine = Some(Mine { clip: Arc::new(clip), env });
                    return;
                }
            }
            sh.toast("No se oyó tu voz; revisa el micrófono", false);
        }
    }

    fn go(&mut self, idx: usize, sh: &mut Shared) {
        self.halt();
        self.idx = idx.min(self.phrases.len().saturating_sub(1));
        self.mine = None;
        self.listen(sh);
    }

    fn turn_done(&mut self, sh: &mut Shared, auto: bool) {
        self.keep(sh);
        self.rep += 1;
        if self.rep < sh.settings.shadow_reps {
            self.listen(sh);
        } else if auto && self.idx + 1 < self.phrases.len() {
            self.go(self.idx + 1, sh);
        } else {
            self.halt();
        }
    }

    fn tick(&mut self, ui: &Ui, sh: &mut Shared, auto: bool) {
        if let Some(rx) = &self.loading {
            match rx.try_recv() {
                Ok(Ok(env)) => {
                    self.phrases = audio::phrases(&env);
                    self.env = env;
                    self.loading = None;
                }
                Ok(Err(e)) => {
                    sh.toast(e, false);
                    self.loading = None;
                }
                Err(mpsc::TryRecvError::Empty) => ui.request_repaint_after(Duration::from_millis(50)),
                Err(_) => self.loading = None,
            }
        }
        if let Some(e) = self.player.take_error() {
            sh.toast(e, false);
            self.halt();
        }
        let ended = self.player.ended();
        match self.phase {
            Phase::Idle => return,
            Phase::Listen if ended => {
                if sh.settings.shadow_gap {
                    let (a, b) = self.range().unwrap_or((0.0, 0.0));
                    let ms = (b - a) / sh.settings.shadow_speed as f64 * 1.25 + 700.0;
                    if sh.settings.shadow_rec {
                        self.record(sh);
                    }
                    self.phase = Phase::Turn(Instant::now(), Duration::from_millis(ms as u64));
                } else {
                    self.turn_done(sh, auto);
                }
            }
            Phase::Turn(t, d) if t.elapsed() >= d => self.turn_done(sh, auto),
            Phase::Whole | Phase::CompareMine if ended => self.halt(),
            Phase::CompareOrig if ended => match &self.mine {
                Some(m) => {
                    self.player.set_speed(1.0);
                    self.player.play_clip(m.clip.clone());
                    self.phase = Phase::CompareMine;
                }
                None => self.halt(),
            },
            _ => {}
        }
        ui.request_repaint_after(Duration::from_millis(40));
    }

    fn main(&mut self, ui: &mut Ui, sh: &mut Shared, show_text: &mut bool, auto: &mut bool) {
        ui.label(big(ui, &self.parts[self.part].label, 1.15));
        if self.loading.is_some() {
            ui.label(dim(ui, "Buscando las frases…"));
            return;
        }
        if self.phrases.is_empty() {
            ui.label("No se detectó voz en este fragmento.");
            return;
        }
        let p = pal(ui);
        let (status, hue) = match self.phase {
            Phase::Idle => ("Listo", p.line),
            Phase::Listen if sh.settings.shadow_gap => ("Escucha", p.accent),
            Phase::Listen => ("Habla a la vez que el audio", p.ok),
            Phase::Turn(..) => ("Tu turno: repite", p.ok),
            Phase::Whole => ("Fragmento completo", p.accent),
            Phase::CompareOrig => ("Original", p.accent),
            Phase::CompareMine => ("Tu voz", p.ok),
        };
        let reps = sh.settings.shadow_reps;
        card_with(ui, Some(hue), |ui| {
            ui.horizontal(|ui| {
                ui.label(big(ui, status, 1.4));
                if self.rec.is_some() {
                    ui.colored_label(p.err, "Grabando");
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let mut t = format!("Frase {} de {}", self.idx + 1, self.phrases.len());
                    if matches!(self.phase, Phase::Listen | Phase::Turn(..)) {
                        t += &format!(", repetición {} de {reps}", self.rep + 1);
                    }
                    ui.label(dim(ui, t));
                });
            });
            self.waves(ui);
            let (a, b) = self.range().unwrap_or((0.0, 0.0));
            let text = self
                .cues
                .iter()
                .filter(|c| c.end.min(b) - c.start.max(a) > (c.end - c.start) * 0.5)
                .map(|c| c.text.as_str())
                .collect::<Vec<_>>()
                .join(" ");
            if !self.cues.is_empty() {
                ui.checkbox(show_text, "Mostrar el texto");
                if *show_text && !text.trim().is_empty() {
                    ui.label(big(ui, text, 1.2));
                }
            }
        });
        ui.add_space(4.0);
        let free = ui.memory(|m| m.focused().is_none());
        let key = |ui: &Ui, k| free && ui.input(|i| i.key_pressed(k));
        ui.horizontal_wrapped(|ui| {
            let running = self.phase != Phase::Idle;
            if theme::primary(ui, if running { "Detener" } else { "Practicar frase" }).clicked() || key(ui, egui::Key::Space) {
                if running { self.halt() } else { self.go(self.idx, sh) }
            }
            if ui.add_enabled(self.idx > 0, egui::Button::new("Anterior")).clicked() || (self.idx > 0 && key(ui, egui::Key::ArrowLeft)) {
                self.go(self.idx - 1, sh);
            }
            let more = self.idx + 1 < self.phrases.len();
            if ui.add_enabled(more, egui::Button::new("Siguiente")).clicked() || (more && key(ui, egui::Key::ArrowRight)) {
                self.go(self.idx + 1, sh);
            }
            if ui.button("Oír fragmento completo").clicked() {
                self.halt();
                let part = &self.parts[self.part];
                self.player.set_speed(sh.settings.shadow_speed);
                self.player.play(part.from, Some(part.to));
                self.phase = Phase::Whole;
            }
            if self.mine.is_some() && ui.button("Comparar mi voz").clicked() {
                self.halt();
                if let Some((a, b)) = self.range() {
                    self.player.set_speed(1.0);
                    self.player.play(a, Some(b));
                    self.phase = Phase::CompareOrig;
                }
            }
        });
        ui.label(dim(ui, "Espacio inicia o detiene; las flechas cambian de frase.").small());
        ui.add_space(6.0);
        card(ui, |ui| {
            let s = &mut sh.settings;
            egui::Grid::new("s_opts").num_columns(2).spacing([16.0, 10.0]).show(ui, |ui| {
                ui.label("Modo");
                ui.horizontal(|ui| {
                    ui.selectable_value(&mut s.shadow_gap, true, "Escuchar y repetir");
                    ui.selectable_value(&mut s.shadow_gap, false, "Hablar a la vez");
                });
                ui.end_row();
                ui.label("Velocidad");
                ui.horizontal(|ui| {
                    for v in [0.6, 0.75, 0.85, 1.0, 1.15, 1.3] {
                        ui.selectable_value(&mut s.shadow_speed, v, format!("{v}x"));
                    }
                });
                ui.end_row();
                ui.label("Repeticiones");
                ui.add(egui::DragValue::new(&mut s.shadow_reps).range(1..=10));
                ui.end_row();
                ui.label("Micrófono");
                ui.checkbox(&mut s.shadow_rec, "Grabar mi voz para compararla");
                ui.end_row();
                ui.label("Avance");
                ui.checkbox(auto, "Pasar automáticamente a la siguiente frase");
                ui.end_row();
            });
            if s.shadow_rec && !s.shadow_gap {
                ui.label(dim(ui, "Usa auriculares; si no, el micrófono también grabará el audio original."));
            }
        });
    }

    fn waves(&self, ui: &mut Ui) {
        let p = pal(ui);
        let Some(&(a, b)) = self.phrases.get(self.idx) else { return };
        let orig = &self.env[a..b.min(self.env.len())];
        let mine = self.mine.as_ref().map(|m| trim(&m.env));
        let n = orig.len().max(mine.map_or(0, <[f32]>::len)).max(1);
        let row = |ui: &mut Ui, name: &str, e: &[f32], c: Color32, head: Option<f32>| {
            ui.horizontal(|ui| {
                ui.add_sized([70.0, 40.0], egui::Label::new(dim(ui, name).small()));
                let (r, _) = ui.allocate_exact_size(egui::vec2(ui.available_width() - 60.0, 44.0), egui::Sense::hover());
                let max = e.iter().copied().fold(1e-4, f32::max);
                let bars = (r.width() / 4.0) as usize;
                for i in 0..bars {
                    let (x0, x1) = (i * n / bars, ((i + 1) * n / bars).max(i * n / bars + 1));
                    if x0 >= e.len() {
                        break;
                    }
                    let v = e[x0..x1.min(e.len())].iter().copied().fold(0.0, f32::max) / max;
                    let h = (v * r.height()).max(2.0);
                    let x = r.left() + i as f32 * 4.0;
                    ui.painter().rect_filled(Rect::from_center_size(egui::pos2(x + 1.5, r.center().y), egui::vec2(3.0, h)), 0.0, c);
                }
                if let Some(h) = head {
                    let x = r.left() + (h / n as f32).clamp(0.0, 1.0) * r.width();
                    ui.painter().vline(x, r.y_range(), Stroke::new(2.0, p.warn));
                }
                ui.label(dim(ui, format!("{:.1} s", e.len() as f32 / 100.0)).small());
            });
        };
        let pos = self.player.pos_ms();
        let from = self.parts[self.part].from;
        let head = matches!(self.phase, Phase::Listen | Phase::CompareOrig).then(|| ((pos - from) / 10.0 - a as f64) as f32);
        row(ui, "Original", orig, p.accent, head);
        match (mine, self.phase) {
            (_, Phase::Turn(t, d)) => {
                ui.allocate_ui(egui::vec2(ui.available_width(), 44.0), |ui| {
                    ui.set_height(44.0);
                    ui.add_space(18.0);
                    ui.add(egui::ProgressBar::new(t.elapsed().as_secs_f32() / d.as_secs_f32()).desired_height(8.0).fill(p.ok));
                });
            }
            (Some(m), _) => row(ui, "Tú", m, p.ok, None),
            // Reserva el hueco para que los botones no se muevan.
            _ => {
                ui.allocate_space(egui::vec2(1.0, 44.0));
            }
        }
    }
}

/// Quita el silencio del principio y del final de la grabación.
fn trim(e: &[f32]) -> &[f32] {
    let thr = e.iter().copied().fold(0.0, f32::max) * 0.12;
    let a = e.iter().position(|&v| v > thr).unwrap_or(0);
    let b = e.iter().rposition(|&v| v > thr).map_or(e.len(), |i| i + 1);
    &e[a..b.max(a)]
}
