//! Preguntas de opción múltiple: examen y práctica usan el mismo componente.
use crate::app::Shared;
use crate::data::{self, Question, Seg, Skill, letter, letter_index, option_label};
use crate::audio::Player;
use crate::progress::AudioRef;
use crate::report::Rec;
use crate::theme::{self, card, card_with, dim, pal};
use egui::{Align, Color32, FontId, RichText, Stroke, TextFormat, TextStyle, Ui, text::LayoutJob};
use std::rc::Rc;
use std::time::{Duration, Instant};

#[derive(Default)]
pub struct Item {
    pub q: Question,
    pub passage: Option<Rc<str>>,
    pub segs: Option<Vec<Seg>>,
    pub skill: Option<Skill>,
    pub audio: Option<AudioRef>,
    pub card: Option<(String, String)>,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Mode {
    Exam,
    /// Práctica comprobando cada respuesta.
    Verify,
    /// Práctica con resultados al final.
    Quick,
    /// Simulacro: se puede ir y volver dentro de la sección.
    Free,
}

pub enum Event {
    None,
    Next,
    Finish,
}

pub struct Quiz {
    items: Vec<Item>,
    idx: usize,
    answers: Vec<Option<usize>>,
    done: Vec<bool>,
    mode: Mode,
    checked: Option<Duration>,
    timed_out: bool,
    per_q: Option<Duration>,
    q_start: Instant,
    section_end: Option<Instant>,
    player: Option<(String, Player)>,
    heard: usize,
    /// Aviso antes de salir: true = todo, false = solo la sección.
    confirm: Option<bool>,
    /// Tiempo usado en cada pregunta.
    spent: Vec<f32>,
    last_tick: Instant,
    review: bool,
}

/// Segundos por pregunta que da el examen: 25 min / 40 y 55 min / 50.
pub const PACE_STRUCTURE: f32 = 37.5;
pub const PACE_READING: f32 = 66.0;

pub fn skill_item(mut q: Question, skill: Skill) -> Item {
    let segs = if q.texto.is_none() && !data::has_letters(&q.options) { data::split_error(&mut q) } else { None };
    if segs.is_none() {
        data::mix(&mut q);
    }
    Item { passage: q.texto.take().map(Into::into), q, segs, skill: Some(skill), ..Default::default() }
}

pub fn exam_items(qs: Vec<Question>, error_id: bool, cat: &data::Catalog) -> Vec<Item> {
    qs.into_iter()
        .map(|mut q| {
            let segs = if error_id { data::split_error(&mut q) } else { None };
            if !error_id {
                data::mix(&mut q);
            }
            let skill = cat.get(if error_id { "Gramática" } else { "Estructura" }, &q.skill);
            Item { q, segs, skill, ..Default::default() }
        })
        .collect()
}

pub fn reading_items(f: data::ReadingFile, cat: &data::Catalog) -> Vec<Item> {
    let mut v = vec![];
    for p in f.passages {
        let t: Rc<str> = p.text.into();
        v.extend(p.questions.into_iter().map(|mut q| {
            data::mix(&mut q);
            Item { skill: cat.get("Lectura", &q.skill), q, passage: Some(t.clone()), ..Default::default() }
        }));
    }
    v
}

/// Una pregunta al azar por skill, en orden aleatorio.
pub fn practice_items(f: data::SkillFile, area: &str) -> Vec<Item> {
    let mut v = vec![];
    for mut s in f.skills {
        s.preguntas.retain(|q| !q.question.is_empty() && !q.options.is_empty());
        if s.preguntas.is_empty() {
            continue;
        }
        let i = data::rand(s.preguntas.len());
        let q = s.preguntas.swap_remove(i);
        v.push(skill_item(q, Skill { area: area.into(), ..s.skill }));
    }
    data::shuffle(&mut v);
    v
}

impl Quiz {
    pub fn new(items: Vec<Item>, mode: Mode, per_q: u32, section: Option<Duration>) -> Self {
        let n = items.len();
        Self {
            items, idx: 0, answers: vec![None; n], done: vec![false; n], mode, checked: None, timed_out: false,
            per_q: (per_q > 0).then(|| Duration::from_secs(per_q as u64)),
            q_start: Instant::now(),
            section_end: section.map(|d| Instant::now() + d),
            player: None,
            heard: usize::MAX,
            confirm: None,
            spent: vec![0.0; n],
            last_tick: Instant::now(),
            review: false,
        }
    }

    /// Repaso de errores: sin prisa y con el tema a la vista.
    pub fn review(mut self) -> Self {
        self.review = true;
        self
    }

    fn ideal(&self, i: usize) -> f32 {
        let it = &self.items[i];
        if it.audio.is_some() { 0.0 } else if it.passage.is_some() { PACE_READING } else { PACE_STRUCTURE }
    }

    /// Aviso de ritmo: (texto, es alerta).
    fn pace(&self) -> Option<(String, bool)> {
        let ideal = self.ideal(self.idx);
        if self.review || ideal == 0.0 {
            return None;
        }
        let now = self.spent[self.idx];
        if self.checked.is_none() && now > ideal * 1.6 {
            return Some((format!("Llevas {} en esta: elige y sigue", theme::mmss(now as u64)), true));
        }
        let (mut used, mut goal, mut n) = (0.0, 0.0, 0);
        for i in 0..self.items.len() {
            if self.ideal(i) > 0.0 && self.spent[i] > 0.0 {
                used += self.spent[i];
                // Una pregunta vista y sin responder no te da tiempo a favor.
                if self.answers[i].is_some() || i == self.idx || self.mode != Mode::Free {
                    goal += self.ideal(i);
                    n += 1;
                }
            }
        }
        let late = used - goal;
        if n < 3 {
            None
        } else if late > 20.0 {
            Some((format!("Vas {} atrasado", theme::mmss(late as u64)), true))
        } else {
            Some(("A buen ritmo".into(), false))
        }
    }

    /// En el examen cuentan todas; en práctica, solo las que pasaste.
    pub fn records(&self) -> Vec<Rec> {
        self.items
            .iter()
            .enumerate()
            .filter(|(i, _)| matches!(self.mode, Mode::Exam | Mode::Free) || self.done[*i])
            .map(|(i, it)| Rec {
                id: it.q.id.clone(),
                question: it.q.question.clone(),
                options: it.q.options.iter().enumerate().map(|(i, o)| option_label(o, i)).collect(),
                user: self.answers[i].map(|a| letter(a).to_string()),
                correct: it.q.answer.trim().to_uppercase(),
                ok: self.is_ok(i),
                excerpt: it.passage.as_ref().map(|p| p.chars().take(200).collect()),
                skills: it.skill.iter().cloned().collect(),
                explanation: it.q.explicacion_respuesta.clone(),
                seen: self.done[i],
                q: it.q.clone(),
                passage: it.passage.clone(),
                audio: it.audio.clone(),
                card: it.card.clone(),
                trap: crate::traps::of(&it.q, self.answers[i]).map(|t| t.code),
                trap_text: trap_text(&it.q, self.answers[i]),
                secs: self.spent[i],
                ideal: self.ideal(i),
                ..Default::default()
            })
            .collect()
    }
    pub fn total(&self) -> usize {
        self.items.len()
    }

    fn is_ok(&self, i: usize) -> bool {
        self.answers[i].is_some() && self.answers[i] == letter_index(&self.items[i].q.answer)
    }

    fn advance(&mut self) -> Event {
        self.done[self.idx] = true;
        self.checked = None;
        self.timed_out = false;
        self.idx += 1;
        self.q_start = Instant::now();
        if self.idx >= self.items.len() { Event::Next } else { Event::None }
    }

    /// Reproduce el fragmento de las preguntas de Listening en el repaso.
    fn sync_audio(&mut self, sh: &mut Shared) {
        if self.heard == self.idx {
            return;
        }
        self.heard = self.idx;
        let Some(a) = &self.items[self.idx].audio else {
            self.player = None;
            return;
        };
        if self.player.as_ref().is_none_or(|(p, _)| *p != a.path) {
            self.player = None;
            let root = sh.root.clone().unwrap_or_default();
            match Player::open(&root.join(&a.path)) {
                Ok(p) => self.player = Some((a.path.clone(), p)),
                Err(e) => sh.toast(e, false),
            }
        }
        if let Some((_, p)) = &self.player {
            p.play(a.from, Some(a.to));
        }
    }

    fn free_bar(&mut self, ui: &mut Ui) -> Event {
        let mut go = None;
        let n = self.items.len();
        ui.horizontal(|ui| {
            let free = ui.memory(|m| m.focused().is_none());
            let key = |ui: &Ui, k| free && ui.input(|i| i.key_pressed(k));
            if self.idx > 0 && key(ui, egui::Key::ArrowLeft) | ui.button("Anterior").clicked() {
                go = Some(self.idx - 1);
            }
            if self.idx + 1 < n {
                if theme::primary(ui, "Siguiente").clicked() | key(ui, egui::Key::ArrowRight) | key(ui, egui::Key::Enter) {
                    go = Some(self.idx + 1);
                }
            } else if theme::primary(ui, "Terminar sección").clicked() {
                self.confirm = Some(false);
            }
            let left = self.answers.iter().filter(|a| a.is_none()).count();
            ui.label(dim(ui, format!("Sin responder: {left}")));
            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                if self.idx + 1 < n && ui.button("Terminar sección").clicked() {
                    self.confirm = Some(false);
                }
            });
        });
        ui.horizontal_wrapped(|ui| {
            let p = pal(ui);
            ui.spacing_mut().item_spacing = egui::vec2(3.0, 3.0);
            ui.spacing_mut().button_padding = egui::vec2(2.0, 1.0);
            ui.spacing_mut().interact_size.y = 20.0;
            for i in 0..n {
                let on = self.answers[i].is_some();
                let b = egui::Button::new(RichText::new((i + 1).to_string()).small())
                    .min_size(egui::vec2(30.0, 22.0))
                    .fill(if on { p.accent.gamma_multiply(0.45) } else { p.card })
                    .stroke(if i == self.idx { Stroke::new(2.0, p.accent) } else { Stroke::new(1.0, p.line) });
                let r = ui.add(b).on_hover_text(if on { "Respondida" } else { "Sin responder" });
                if r.clicked() {
                    r.surrender_focus();
                    go = Some(i);
                }
            }
        });
        if let Some(i) = go {
            self.idx = i;
        }
        Event::None
    }

    fn confirm_box(&mut self, ui: &Ui) -> Event {
        let Some(all) = self.confirm else { return Event::None };
        let mut ev = Event::None;
        egui::Modal::new(egui::Id::unique("q_confirm")).show(ui.ctx(), |ui| {
            ui.set_width(400.0);
            ui.heading(if all { "¿Finalizar el simulacro?" } else { "¿Terminar esta sección?" });
            let left = self.answers.iter().filter(|a| a.is_none()).count();
            let back = if all { "Las secciones que falten no se harán." } else { "Después no podrás volver a ella." };
            ui.label(match left {
                0 => back.to_string(),
                1 => format!("Queda 1 pregunta sin responder. {back}"),
                _ => format!("Quedan {left} preguntas sin responder. {back}"),
            });
            ui.horizontal(|ui| {
                if theme::primary(ui, "Seguir respondiendo").clicked() {
                    self.confirm = None;
                }
                if ui.button("Terminar").clicked() {
                    ev = if all { Event::Finish } else { Event::Next };
                }
            });
        });
        ev
    }

    fn check(&mut self, timed_out: bool) {
        self.done[self.idx] = true;
        self.timed_out = timed_out;
        self.checked = Some(self.q_start.elapsed());
    }

    pub fn ui(&mut self, ui: &mut Ui, sh: &mut Shared, title: &str, last: bool) -> Event {
        if self.idx >= self.items.len() {
            return Event::Next;
        }
        let now = Instant::now();
        if self.section_end.is_some_and(|e| e <= now) {
            return Event::Next;
        }
        let spent = self.checked.unwrap_or_else(|| self.q_start.elapsed());
        let left = self.per_q.map(|t| t.saturating_sub(spent));
        if self.checked.is_none() && left == Some(Duration::ZERO) {
            if self.mode == Mode::Verify {
                self.check(true);
            } else if let Event::Next = self.advance() {
                return Event::Next;
            }
            ui.request_repaint();
        }
        if self.checked.is_none() && (self.per_q.is_some() || self.section_end.is_some()) {
            ui.request_repaint_after(Duration::from_millis(250));
        }

        let dt = self.last_tick.elapsed().as_secs_f32();
        self.last_tick = now;
        if self.checked.is_none() {
            self.spent[self.idx] += dt;
            ui.request_repaint_after(Duration::from_secs(1));
        }
        self.sync_audio(sh);
        if self.mode == Mode::Free {
            self.done[self.idx] = true;
        }
        let mut ev = self.confirm_box(ui);
        egui::Panel::top("quiz_top").show(ui, |ui| {
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.heading(title);
                ui.label(dim(ui, format!("Pregunta {} de {}", self.idx + 1, self.items.len())));
                ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                    let t = match self.mode {
                        Mode::Exam => "Finalizar examen",
                        Mode::Free => "Finalizar simulacro",
                        _ => "Finalizar práctica",
                    };
                    if ui.button(t).clicked() {
                        if self.mode == Mode::Free { self.confirm = Some(true) } else { ev = Event::Finish }
                    }
                    let p = pal(ui);
                    if let Some(e) = self.section_end {
                        let s = secs_up(e.saturating_duration_since(now));
                        ui.label(RichText::new(format!("Sección {}", theme::mmss(s))).monospace().color(if s <= 60 { p.err } else { p.fg }));
                    }
                    if let Some((t, warn)) = self.pace() {
                        ui.label(RichText::new(t).color(if warn { p.warn } else { p.dim }));
                    }
                    match left {
                        Some(l) => {
                            let s = secs_up(l);
                            let pre = if self.checked.is_some() { "Pausa" } else { "Pregunta" };
                            ui.label(RichText::new(format!("{pre} {}", theme::mmss(s))).monospace().color(if s <= 10 { p.err } else { p.fg }));
                        }
                        None if self.section_end.is_some() => {}
                        None => {
                            ui.label(dim(ui, "Sin límite por pregunta"));
                        }
                    }
                });
            });
            ui.add_space(6.0);
        });

        egui::Panel::bottom("quiz_bottom").show(ui, |ui| {
            ui.add_space(8.0);
            if self.mode == Mode::Free {
                self.free_bar(ui);
                ui.add_space(6.0);
                return;
            }
            ui.horizontal(|ui| {
                let answered = self.answers[self.idx].is_some();
                let (label, enabled) = match (self.mode, self.checked.is_some()) {
                    (Mode::Verify, false) => ("Comprobar respuesta", answered),
                    (Mode::Exam, _) if !answered => ("Dejar en blanco y seguir", true),
                    _ => ("Siguiente pregunta", true),
                };
                let clicked = ui.add_enabled_ui(enabled, |ui| theme::primary(ui, label).clicked()).inner;
                let enter = enabled && ui.input(|i| i.key_pressed(egui::Key::Enter)) && ui.memory(|m| m.focused().is_none());
                if clicked || enter {
                    if self.mode == Mode::Verify && self.checked.is_none() {
                        self.check(false);
                    } else if let Event::Next = self.advance() {
                        ev = Event::Next;
                    }
                }
                ui.label(dim(ui, "Teclas A–D para elegir, Enter para seguir"));
                ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                    if ui.button(if last { "Terminar" } else { "Pasar sección" }).clicked() {
                        ev = Event::Next;
                    }
                });
            });
            ui.add_space(8.0);
        });
        if !matches!(ev, Event::None) || self.idx >= self.items.len() {
            return ev;
        }

        if self.checked.is_none() && self.confirm.is_none() && ui.memory(|m| m.focused().is_none()) {
            let n = self.items[self.idx].q.options.len();
            for (i, k) in [egui::Key::A, egui::Key::B, egui::Key::C, egui::Key::D].into_iter().enumerate() {
                if i < n && ui.input(|inp| inp.key_pressed(k) && inp.modifiers.is_none()) {
                    self.answers[self.idx] = Some(i);
                }
            }
        }

        egui::CentralPanel::default().show(ui, |ui| {
            if let Some(p) = self.items[self.idx].passage.clone() {
                let w = ui.available_width() * 0.52;
                egui::Panel::left("passage").exact_size(w).resizable(false).show(ui, |ui| {
                    theme::page(ui, ("passage", Rc::as_ptr(&p) as *const u8 as usize), 900.0, |ui| {
                        if data::numbered(&p) {
                            return passage_lines(ui, &p);
                        }
                        let f = TextStyle::Body.resolve(ui.style());
                        let mut job = LayoutJob::single_section(
                            p.to_string(),
                            TextFormat { line_height: Some(f.size * 1.65), font_id: f, color: pal(ui).fg, ..Default::default() },
                        );
                        job.wrap.max_width = ui.available_width();
                        ui.label(job);
                    });
                });
            }
            theme::page(ui, ("q", self.idx), 860.0, |ui| self.question(ui, sh));
        });
        ev
    }

    fn question(&mut self, ui: &mut Ui, sh: &mut Shared) {
        let i = self.idx;
        let it = &self.items[i];
        let locked = self.checked.is_some();
        let correct = letter_index(&it.q.answer);
        let sel = &mut self.answers[i];
        if let (Some(a), Some((_, p))) = (&it.audio, &self.player) {
            if ui.button("Repetir audio").clicked() {
                p.play(a.from, Some(a.to));
            }
        }
        card(ui, |ui| {
            if let Some(segs) = &it.segs {
                ui.label(dim(ui, "Haz clic en la parte que contiene el error:"));
                ui.add_space(10.0);
                error_sentence(ui, segs, sel, locked, correct);
            } else {
                // Error ID con una parte que no aparece en la oración: se muestra como lista.
                if it.passage.is_none() && it.audio.is_none() && it.q.options.len() == 4 && !data::has_letters(&it.q.options) && !it.q.question.contains("__") {
                    ui.label(dim(ui, "¿Qué parte contiene el error?"));
                }
                ui.label(theme::big(ui, &it.q.question, 1.12));
                ui.add_space(10.0);
                options(ui, &it.q.options, sel, locked, correct);
            }
        });
        if !locked {
            return;
        }
        let ok = self.is_ok(i);
        let it = &self.items[i];
        ui.add_space(8.0);
        let p = pal(ui);
        card_with(ui, Some(if ok { p.ok } else { p.err }), |ui| {
            let head = if ok { "Correcto" } else if self.timed_out { "Tiempo agotado" } else { "Incorrecto" };
            ui.label(theme::big(ui, head, 1.15).color(if ok { p.ok } else { p.err }));
            if !ok {
                let t = correct.and_then(|c| it.q.options.get(c).map(|o| option_label(o, c))).unwrap_or_default();
                ui.label(format!("Respuesta correcta: {t}"));
            }
            let trap = trap_text(&it.q, self.answers[i]);
            if !trap.is_empty() {
                ui.label(RichText::new(trap).color(p.warn));
            }
            if !it.q.guion.is_empty() {
                ui.label(dim(ui, &it.q.guion));
            }
            if !it.q.explicacion_respuesta.is_empty() {
                ui.label(&it.q.explicacion_respuesta);
            }
            if let Some(s) = &it.skill {
                if !ok && !s.explicacion.is_empty() && (self.review || it.q.explicacion_respuesta.is_empty()) {
                    ui.label(dim(ui, &s.explicacion));
                }
                if self.review && ui.link(format!("Estudiar en la guía: {}", s.titulo)).clicked() {
                    sh.open_guide(&s.ancla_html);
                }
            }
        });
    }
}

/// "Sonido parecido. Consejo..." o vacío.
pub fn trap_text(q: &Question, user: Option<usize>) -> String {
    let Some(t) = crate::traps::of(q, user) else { return String::new() };
    let (name, tip) = crate::traps::info(&t.code);
    format!("{}{name}. {}{tip}", if t.sure { "" } else { "Posible trampa: " }, t.detail.map(|d| d + " ").unwrap_or_default())
}

/// Lectura con número cada cinco líneas.
fn passage_lines(ui: &mut Ui, text: &str) {
    let base = TextStyle::Body.resolve(ui.style()).size;
    let color = pal(ui).fg;
    let gutter = base * 2.2;
    let room = ui.available_width() - gutter;
    let widest = |ui: &Ui, s: f32| {
        text.lines().map(|l| ui.painter().layout_no_wrap(l.to_string(), FontId::proportional(s), color).size().x).fold(0.0, f32::max)
    };
    // Si las líneas no caben se reduce la letra, para conservar la numeración.
    let mut size = base;
    let w = widest(ui, size);
    if w > room {
        size = (size * room / w).floor().max(9.0);
    }
    let h = (size * 1.65).round();
    for (i, l) in text.lines().enumerate() {
        let (r, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), h), egui::Sense::hover());
        let y = r.center().y;
        if (i + 1) % 5 == 0 {
            let at = egui::pos2(r.left() + gutter - 10.0, y);
            ui.painter().text(at, egui::Align2::RIGHT_CENTER, (i + 1).to_string(), FontId::proportional((size * 0.85).round()), pal(ui).dim);
        }
        ui.painter().text(egui::pos2(r.left() + gutter, y), egui::Align2::LEFT_CENTER, l, FontId::proportional(size), color);
    }
}

pub fn secs_up(d: Duration) -> u64 {
    d.as_millis().div_ceil(1000) as u64
}

fn mark(ui: &Ui, i: usize, sel: Option<usize>, locked: bool, correct: Option<usize>) -> Option<Color32> {
    let p = pal(ui);
    if locked && Some(i) == correct {
        Some(p.ok)
    } else if locked && Some(i) == sel {
        Some(p.err)
    } else if !locked && Some(i) == sel {
        Some(p.accent)
    } else {
        None
    }
}

/// Lista de opciones: toda la fila se puede pulsar.
pub fn options(ui: &mut Ui, opts: &[String], sel: &mut Option<usize>, locked: bool, correct: Option<usize>) {
    for (i, o) in opts.iter().enumerate() {
        let hue = mark(ui, i, *sel, locked, correct);
        let p = pal(ui);
        let mut b = egui::Button::new(RichText::new(option_label(o, i)).color(p.fg))
            .wrap()
            .min_size(egui::vec2(ui.available_width(), 0.0))
            .fill(hue.map_or(p.card, |c| c.gamma_multiply(0.18)))
            .stroke(Stroke::new(if hue.is_some() { 2.0 } else { 1.0 }, hue.unwrap_or(p.line)));
        if locked {
            b = b.sense(egui::Sense::hover());
        }
        let r = ui.scope(|ui| {
            ui.spacing_mut().button_padding = egui::vec2(14.0, 9.0);
            ui.with_layout(egui::Layout::top_down(Align::Min), |ui| ui.add(b)).inner
        });
        if !locked && r.inner.clicked() {
            *sel = Some(i);
            r.inner.surrender_focus();
        }
    }
}

fn error_sentence(ui: &mut Ui, segs: &[Seg], sel: &mut Option<usize>, locked: bool, correct: Option<usize>) {
    let size = (TextStyle::Body.resolve(ui.style()).size * 1.25).round();
    let p = pal(ui);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(6.0, 14.0);
        for s in segs {
            match s {
                Seg::Text(t) => {
                    for w in t.split_whitespace() {
                        if w.starts_with(|c: char| c.is_ascii_punctuation() && c != '(' && c != '"' && c != '\'') {
                            ui.add_space(-5.0); // la puntuación va pegada a la palabra anterior
                        }
                        ui.scope(|ui| {
                            ui.spacing_mut().button_padding.x = 0.0;
                            ui.add(
                                egui::Button::new(RichText::new(w).size(size).color(p.fg))
                                    .fill(Color32::TRANSPARENT)
                                    .stroke(Stroke::NONE)
                                    .sense(egui::Sense::hover()),
                            );
                        });
                    }
                }
                Seg::Opt(i, t) => {
                    let hue = mark(ui, *i, *sel, locked, correct);
                    let mut job = LayoutJob::default();
                    let fmt = |s: f32, c, u| TextFormat {
                        font_id: FontId::proportional(s), color: c, underline: u, valign: Align::Center, ..Default::default()
                    };
                    job.append(t, 0.0, fmt(size, p.fg, Stroke::new(1.5, hue.unwrap_or(p.fg))));
                    job.append(&letter(*i).to_string(), 6.0, fmt((size * 0.72).round(), hue.unwrap_or(p.dim), Stroke::NONE));
                    let b = egui::Button::new(job)
                        .fill(hue.map_or(p.soft, |c| c.gamma_multiply(0.22)))
                        .stroke(Stroke::new(if hue.is_some() { 2.0 } else { 1.0 }, hue.unwrap_or(p.line)));
                    let r = ui.add(b);
                    if r.clicked() && !locked {
                        *sel = Some(*i);
                        r.surrender_focus();
                    }
                }
            }
        }
    });
}
