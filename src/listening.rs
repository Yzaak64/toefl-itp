//! Listening con audio sincronizado (examen y práctica).
use crate::app::Shared;
use crate::audio::Player;
use crate::data::{ListenSet, blocks, clip_of, letter, letter_index, option_label};
use crate::quiz::{Event, options};
use crate::report::Rec;
use crate::theme::{card_with, dim, page, pal};
use egui::Ui;
use crate::progress::AudioRef;
use std::ops::Range;
use std::path::PathBuf;
use std::time::{Duration, Instant};

const GROUP_MAX: usize = 5;

pub struct Listening {
    set: ListenSet,
    blocks: Vec<Range<usize>>,
    block: usize,
    q: usize,
    answers: Vec<Option<usize>>,
    player: Result<Player, String>,
    speed: f32,
    exam: bool,
    shown: usize,
    heard_all: bool,
    root: Option<PathBuf>,
    cat: crate::data::Catalog,
    /// Espera añadida tras un silencio corto: (pregunta, desde cuándo).
    hold: Option<(usize, Instant)>,
    held: usize,
}

impl Listening {
    pub fn new(set: ListenSet, speed: f32, exam: bool, root: Option<PathBuf>) -> Self {
        let blocks = blocks(&set.questions);
        let mut set = set;
        // Con subtítulos se puede explicar la trampa y mostrar lo que se dijo.
        let cues = crate::data::load_cues(&set.audio);
        for b in &blocks {
            for i in b.clone().filter(|_| !cues.is_empty()) {
                let (from, to) = clip_of(&set, b, i);
                if set.questions[i].guion.is_empty() {
                    let t: Vec<&str> = cues.iter().filter(|c| c.start >= from - 300.0 && c.start < to).map(|c| c.text.as_str()).collect();
                    set.questions[i].guion = t.join(" ");
                }
            }
        }
        let cat = root.as_ref().map(|r| crate::data::Catalog::load(r)).unwrap_or_default();
        let player = Player::open(&set.audio);
        let mut s = Self { answers: vec![None; set.questions.len()], blocks, block: 0, q: 0, set, player, speed, exam, shown: usize::MAX, heard_all: false, root, cat, hold: None, held: usize::MAX };
        s.goto_block(0);
        s
    }

    fn start_of(&self, i: usize) -> f64 {
        self.set.questions[i].start.unwrap_or(0.0)
    }
    fn end_of(&self, i: usize) -> f64 {
        self.set.questions[i].end.unwrap_or(0.0)
    }

    fn goto_block(&mut self, b: usize) {
        self.block = b;
        self.hold = None;
        let Some(r) = self.blocks.get(b) else { return };
        self.q = r.start;
        let from = self.set.questions[self.q].context_start.unwrap_or(self.start_of(self.q));
        if let Ok(p) = &self.player {
            p.set_speed(self.speed);
            p.play(from, None);
        }
    }

    /// La velocidad elegida solo afecta a la voz; el silencio para responder dura lo normal.
    fn voice(&self, pos: f64) -> bool {
        let r = &self.blocks[self.block];
        pos < self.start_of(r.start)
            || r.clone().any(|i| pos >= self.start_of(i) && pos < self.set.speech_end(i))
    }

    /// Milisegundos de audio hasta que se cierra la pregunta y duración del silencio para responder.
    fn time_left(&self, pos: f64) -> (f64, f64) {
        let (i, r) = (self.q, &self.blocks[self.block]);
        let mut end = self.end_of(i);
        if i + 1 < r.end {
            end = end.min(self.start_of(i + 1));
        }
        let gap = (end - self.set.speech_end(i)).clamp(0.0, (end - self.start_of(i)).max(0.0));
        let extra = if self.held == i { 0.0 } else { self.extra(i) };
        if let Some((_, t)) = self.hold {
            return ((extra - t.elapsed().as_secs_f64() * 1000.0).max(0.0), gap + extra);
        }
        ((end - pos).max(0.0) + extra, gap + extra)
    }

    /// Lo que le falta al silencio del audio para llegar al tiempo mínimo.
    fn extra(&self, i: usize) -> f64 {
        let e = self.set.min_answer_ms - (self.end_of(i) - self.set.speech_end(i));
        if e > 500.0 { e } else { 0.0 }
    }

    pub fn records(&self) -> Vec<Rec> {
        let path = self.root.as_ref().and_then(|r| self.set.audio.strip_prefix(r).ok()).unwrap_or(&self.set.audio);
        let clips = self.blocks.iter().flat_map(|b| b.clone().map(|i| clip_of(&self.set, b, i)));
        self.set
            .questions
            .iter()
            .zip(&self.answers)
            .zip(clips)
            .enumerate()
            .map(|(i, ((q, a), (from, to)))| Rec {
                seen: a.is_some() || i < self.q || self.heard_all,
                q: q.clone(),
                skills: self.cat.get("Listening", &q.skill).into_iter().collect(),
                explanation: q.explicacion_respuesta.clone(),
                trap: crate::traps::of(q, *a).map(|t| t.code),
                trap_text: crate::quiz::trap_text(q, *a),
                audio: Some(AudioRef { path: path.to_string_lossy().into_owned(), from, to }),
                id: q.id.clone(),
                question: q.question.clone(),
                options: q.options.iter().enumerate().map(|(i, o)| option_label(o, i)).collect(),
                user: a.map(|a| letter(a).to_string()),
                correct: q.answer.trim().to_uppercase(),
                ok: a.is_some() && *a == letter_index(&q.answer),
                ..Default::default()
            })
            .collect()
    }

    pub fn ui(&mut self, ui: &mut Ui, sh: &mut Shared) -> Event {
        let mut ev = Event::None;
        let mut pos = 0.0;
        let mut paused = false;
        if let Ok(p) = &self.player {
            if let Some(e) = p.take_error() {
                sh.toast(e, false);
            }
            pos = p.pos_ms();
            let i = self.q;
            if let Some((q, t)) = self.hold {
                if q != i || !p.paused() || t.elapsed().as_secs_f64() * 1000.0 >= self.extra(q) {
                    self.held = q;
                    self.hold = None;
                    p.set_paused(false);
                }
            } else if self.held != i && self.extra(i) > 0.0 && !p.paused() && pos >= self.end_of(i) - 250.0 && pos < self.end_of(i) + 400.0 {
                self.hold = Some((i, Instant::now()));
                p.set_paused(true);
            }
            paused = p.paused();
            let r = self.blocks[self.block].clone();
            if pos > self.end_of(r.end - 1) + 500.0 {
                if self.block + 1 >= self.blocks.len() {
                    self.heard_all = true;
                    return Event::Next;
                }
                self.goto_block(self.block + 1);
            } else if p.ended() {
                return Event::Next;
            } else {
                p.set_speed(if self.voice(pos) { self.speed } else { 1.0 });
                if let Some(i) = r.rev().find(|&i| pos >= self.start_of(i)) {
                    self.q = self.q.max(i);
                }
            }
            if !paused || self.hold.is_some() {
                ui.request_repaint_after(Duration::from_millis(if self.set.min_answer_ms > 0.0 { 100 } else { 200 }));
            }
        }
        let r = self.blocks[self.block].clone();

        egui::Panel::top("l_top").show(ui, |ui| {
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.heading(if self.exam { "Listening Comprehension" } else { "Listening — Práctica" });
                ui.label(dim(ui, format!("Pregunta {} de {}", self.q + 1, self.answers.len())));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button(if self.exam { "Finalizar examen" } else { "Finalizar Listening" }).clicked() {
                        ev = if self.exam { Event::Finish } else { Event::Next };
                    }
                    if (self.speed - 1.0).abs() > 0.01 {
                        ui.label(dim(ui, format!("Velocidad {}x", self.speed)));
                    }
                });
            });
            let from = self.set.questions[r.start].context_start.unwrap_or(self.start_of(r.start));
            let f = (pos - from) / (self.end_of(r.end - 1) - from).max(1.0);
            ui.add(egui::ProgressBar::new((f as f32).clamp(0.0, 1.0)).desired_height(6.0));
            if self.player.is_ok() {
                let (left, gap) = self.time_left(pos);
                let p = pal(ui);
                let (text, frac, color) = if left > gap {
                    (format!("Escucha. Tendrás {:.0} s para responder", gap / 1000.0), 1.0, p.dim)
                } else {
                    let s = (left / 1000.0).ceil();
                    let c = if s <= 3.0 { p.err } else if s <= 6.0 { p.warn } else { p.ok };
                    (format!("Responde: quedan {s:.0} s"), left / gap.max(1.0), c)
                };
                ui.add_space(4.0);
                ui.label(crate::theme::big(ui, text, 1.2).color(color));
                ui.add(egui::ProgressBar::new(frac as f32).desired_height(8.0).fill(color));
            }
            ui.add_space(6.0);
        });

        egui::Panel::bottom("l_bottom").show(ui, |ui| {
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui.button("Siguiente pregunta").clicked() {
                    if self.q + 1 >= r.end {
                        if self.block + 1 >= self.blocks.len() {
                            ev = Event::Next;
                        } else {
                            self.goto_block(self.block + 1);
                        }
                    } else {
                        self.hold = None;
                        self.held = usize::MAX;
                        self.q += 1;
                        if let Ok(p) = &self.player {
                            p.play(self.start_of(self.q), None);
                        }
                    }
                }
                if !self.exam {
                    if let Ok(p) = &self.player {
                        if ui.button(if paused { "Continuar" } else { "Pausar" }).clicked() {
                            p.set_paused(!paused);
                        }
                        if ui.button("Repetir").on_hover_text("Vuelve a escuchar este fragmento").clicked() {
                            self.hold = None;
                            self.held = usize::MAX;
                            let q = &self.set.questions[self.q];
                            p.play(q.context_start.or(q.start).unwrap_or(0.0), None);
                        }
                    }
                }
            });
            ui.add_space(8.0);
        });

        egui::CentralPanel::default().show(ui, |ui| {
            if let Err(e) = &self.player {
                ui.colored_label(pal(ui).err, e);
            }
            let r = self.blocks[self.block].clone();
            let group = r.len() <= GROUP_MAX;
            if ui.memory(|m| m.focused().is_none()) {
                for (i, k) in [egui::Key::A, egui::Key::B, egui::Key::C, egui::Key::D].into_iter().enumerate() {
                    if i < self.set.questions[self.q].options.len() && ui.input(|inp| inp.key_pressed(k) && inp.modifiers.is_none()) {
                        self.answers[self.q] = Some(i);
                    }
                }
            }
            page(ui, ("listen", self.block, if group { 0 } else { self.q }), 860.0, |ui| {
                for i in if group { r } else { self.q..self.q + 1 } {
                    let q = &self.set.questions[i];
                    let active = group && i == self.q;
                    let line = active.then_some(pal(ui).accent);
                    let r = ui.push_id(i, |ui| {
                        card_with(ui, line, |ui| {
                            // En el examen real la pregunta solo se oye; en el cuadernillo están las opciones.
                            let t = if self.exam { format!("Pregunta {}", q.id) } else { format!("{}. {}", q.id, q.question) };
                            ui.label(crate::theme::big(ui, t, 1.1));
                            ui.add_space(6.0);
                            options(ui, &q.options, &mut self.answers[i], false, None);
                        });
                    });
                    if active && self.shown != i {
                        self.shown = i;
                        r.response.scroll_to_me(None);
                    }
                    ui.add_space(6.0);
                }
            });
        });
        ev
    }
}
