//! Reglas gramaticales: analiza cada oración paso a paso.
use crate::app::Shared;
use crate::data::{self, Sentence, Skill};
use crate::quiz::{Event, secs_up};
use crate::report::Rec;
use crate::theme::{self, big, card, card_with, dim, page, pal};
use egui::{Color32, FontId, Margin, RichText, TextFormat, TextStyle, Ui, text::LayoutJob};
use std::collections::BTreeMap;
use std::time::{Duration, Instant};

const COLORS: &[u32] = &[
    0xc0392b, 0x2471a3, 0x1e8449, 0xaf601a, 0x7d3c98, 0x117a65, 0xa04000, 0x34495e, 0xad1457,
    0x00695c, 0x4527a0, 0x5d4037, 0x455a64, 0x283593, 0x827717,
];

enum View {
    List,
    Step { s: usize, step: usize, given: Option<Option<bool>>, start: Instant, spent: Duration, colors: BTreeMap<String, Color32> },
    Summary(usize),
}

pub struct Rules {
    sentences: Vec<Sentence>,
    results: Vec<Option<(usize, usize)>>,
    cur: (usize, usize),
    recs: Vec<Rec>,
    view: View,
    verify: bool,
    limit: Option<Duration>,
}

impl Rules {
    pub fn new(mut sentences: Vec<Sentence>, verify: bool, limit: u32) -> Self {
        for s in &mut sentences {
            if s.skills.is_empty() {
                s.skills = skills_from_focus(&s.focus);
            }
        }
        let mut s = Self {
            results: vec![None; sentences.len()], sentences, cur: (0, 0), recs: vec![], view: View::List, verify,
            limit: (limit > 0).then(|| Duration::from_secs(limit as u64)),
        };
        if !s.sentences.is_empty() {
            s.open(0);
        }
        s
    }
    pub fn records(&self) -> Vec<Rec> {
        self.recs.clone()
    }
    pub fn progress(&self) -> (usize, usize) {
        (self.results.iter().flatten().count(), self.sentences.len())
    }

    fn open(&mut self, s: usize) {
        self.cur = (0, 0);
        // Al repetir una oración, el intento nuevo reemplaza al anterior.
        let id = self.sentences[s].id.clone();
        self.recs.retain(|r| r.id != id);
        self.results[s] = None;
        let mut pal: Vec<u32> = COLORS.to_vec();
        data::shuffle(&mut pal);
        let mut colors = BTreeMap::new();
        for t in &self.sentences[s].tokens {
            let n = colors.len();
            colors.entry(t.kind.clone()).or_insert_with(|| {
                let c = pal[n % pal.len()];
                Color32::from_rgb((c >> 16) as u8, (c >> 8) as u8, c as u8)
            });
        }
        self.view = View::Step { s, step: 0, given: None, start: Instant::now(), spent: Duration::ZERO, colors };
    }

    fn answer(&mut self, ans: Option<bool>) {
        let View::Step { s, step, given, start, spent, .. } = &mut self.view else { return };
        *given = Some(ans);
        *spent = start.elapsed();
        let sent = &self.sentences[*s];
        let st = &sent.steps[*step];
        let ok = ans == Some(st.correct_answer);
        if ok { self.cur.0 += 1 } else { self.cur.1 += 1 }
        let yn = |b| if b { "Sí" } else { "No" }.to_string();
        let plain = |src: &str| {
            let mut s = data::strip_tags(src);
            for t in &sent.tokens {
                // Muchas preguntas ya traen la palabra entre comillas tras la marca.
                s = s.replace(&format!("{{{}}} ('{}')", t.id, t.text), &format!("'{}'", t.text));
                s = s.replace(&format!("{{{}}}", t.id), &format!("'{}'", t.text));
            }
            s
        };
        let why = |x: &str| if st.verdict { sent.description.clone() } else { plain(x) };
        let rule = if st.verdict { String::new() } else { plain(&st.rule) };
        self.recs.push(Rec {
            id: sent.id.clone(),
            sentence: Some(sent.text.clone()),
            question: format!("Paso {}: {}", *step + 1, plain(&st.question)),
            seen: true,
            q: data::Question {
                question: format!("{}\n\n{}", sent.text, plain(&st.question)),
                options: vec!["Sí".into(), "No".into()],
                answer: if st.correct_answer { "A" } else { "B" }.into(),
                explicacion_respuesta: format!("{} {rule}", why(&st.explanation_if_correct)).trim().into(),
                ..Default::default()
            },
            user: ans.map(yn),
            correct: yn(st.correct_answer),
            ok,
            skills: sent.skills.clone(),
            explanation: why(if ok { &st.explanation_if_correct } else { &st.explanation_if_wrong }),
            rule,
            ..Default::default()
        });
        if !self.verify {
            self.next();
        }
    }

    fn next(&mut self) {
        let View::Step { s, step, given, start, .. } = &mut self.view else { return };
        if *step + 1 < self.sentences[*s].steps.len() {
            *step += 1;
            *given = None;
            *start = Instant::now();
        } else {
            let s = *s;
            self.results[s] = Some(self.cur);
            self.view = View::Summary(s);
        }
    }

    pub fn ui(&mut self, ui: &mut Ui, sh: &mut Shared) -> Event {
        let mut ev = Event::None;
        let mut left = None;
        if let (View::Step { start, given, spent, .. }, Some(l)) = (&self.view, self.limit) {
            let used = if given.is_some() { *spent } else { start.elapsed() };
            left = Some(l.saturating_sub(used));
            if given.is_none() {
                ui.request_repaint_after(Duration::from_millis(250));
            }
        }
        if left == Some(Duration::ZERO) && matches!(self.view, View::Step { given: None, .. }) {
            self.answer(None);
            if !self.verify {
                sh.toast("Tiempo agotado: el paso quedó sin responder", false);
            }
        }
        egui::Panel::top("r_top").show(ui, |ui| {
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.heading("Reglas gramaticales");
                let (d, t) = self.progress();
                ui.label(dim(ui, format!("Completadas: {d} de {t}")));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("Finalizar sección").clicked() {
                        ev = Event::Next;
                    }
                    if let Some(l) = left {
                        let s = secs_up(l);
                        let p = pal(ui);
                        ui.label(RichText::new(theme::mmss(s)).monospace().color(if s <= 15 { p.err } else { p.fg }));
                    }
                });
            });
            ui.add_space(6.0);
        });
        egui::CentralPanel::default().show(ui, |ui| match &self.view {
            View::List => self.list(ui),
            View::Step { .. } => self.step(ui),
            View::Summary(s) => {
                let s = *s;
                self.summary(ui, s)
            }
        });
        ev
    }

    fn list(&mut self, ui: &mut Ui) {
        let mut open = None;
        page(ui, "rules_list", 900.0, |ui| {
            if self.results.iter().all(Option::is_some) {
                let (ok, bad) = self.results.iter().flatten().fold((0, 0), |a, r| (a.0 + r.0, a.1 + r.1));
                card_with(ui, Some(pal(ui).ok), |ui| {
                    ui.label(big(ui, "Completaste todas las oraciones", 1.2));
                    ui.label(format!("{ok} aciertos de {} pasos ({}%)", ok + bad, ok * 100 / (ok + bad).max(1)));
                });
                ui.add_space(6.0);
            }
            for (i, s) in self.sentences.iter().enumerate() {
                card(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(format!("Oración {}", i + 1)).color(pal(ui).accent));
                        if let Some((ok, bad)) = self.results[i] {
                            let p = pal(ui);
                            ui.colored_label(if bad == 0 { p.ok } else { p.warn }, format!("{ok} de {}", ok + bad));
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.button(if self.results[i].is_some() { "Repetir" } else { "Analizar" }).clicked() {
                                open = Some(i);
                            }
                        });
                    });
                    ui.label(big(ui, &s.text, 1.1));
                });
            }
        });
        if let Some(i) = open {
            self.open(i);
        }
    }

    fn step(&mut self, ui: &mut Ui) {
        let View::Step { s, step, given, colors, .. } = &self.view else { return };
        let (s, step, given) = (*s, *step, *given);
        let sent = &self.sentences[s];
        let st = &sent.steps[step];
        let mut act = None;
        let mut next = false;
        let mut back = false;
        page(ui, ("rules_step", s, step), 860.0, |ui| {
            let size = TextStyle::Body.resolve(ui.style()).size;
            ui.label(dim(ui, format!("Oración {} — paso {} de {}", s + 1, step + 1, sent.steps.len())));
            card(ui, |ui| {
                ui.label(tokens(sent, colors, (size * 1.25).round(), ui.available_width(), pal(ui).fg));
            });
            ui.add_space(4.0);
            ui.label(rich(&st.question, sent, colors, (size * 1.12).round(), ui.available_width(), pal(ui).fg));
            ui.add_space(4.0);
            match given {
                None => {
                    ui.horizontal(|ui| {
                        let w = egui::vec2((ui.available_width() - 8.0) / 2.0, size * 2.8);
                        if ui.add(egui::Button::new("Sí").min_size(w)).clicked() {
                            act = Some(true);
                        }
                        if ui.add(egui::Button::new("No").min_size(w)).clicked() {
                            act = Some(false);
                        }
                    });
                }
                Some(g) => {
                    let ok = g == Some(st.correct_answer);
                    let p = pal(ui);
                    card_with(ui, Some(if ok { p.ok } else { p.err }), |ui| {
                        let h = match g {
                            _ if ok => "Correcto",
                            None => "Tiempo agotado",
                            _ => "Incorrecto",
                        };
                        ui.label(big(ui, h, 1.15).color(if ok { p.ok } else { p.err }));
                        if !ok {
                            ui.label(format!("La respuesta era: {}", if st.correct_answer { "Sí" } else { "No" }));
                        }
                        let ex = if ok { &st.explanation_if_correct } else { &st.explanation_if_wrong };
                        let fg = p.fg;
                        ui.label(rich(ex, sent, colors, size, ui.available_width(), fg));
                        ui.label(rich(&st.rule, sent, colors, size, ui.available_width(), p.dim));
                    });
                    next = theme::primary(ui, "Siguiente").clicked()
                        || (ui.input(|i| i.key_pressed(egui::Key::Enter)) && ui.memory(|m| m.focused().is_none()));
                }
            }
            ui.add_space(10.0);
            back = ui.button("Volver a la lista").on_hover_text("La oración quedará sin completar").clicked();
        });
        if back {
            // Una oración a medias no cuenta en el resultado.
            let n = self.cur.0 + self.cur.1;
            self.recs.truncate(self.recs.len() - n);
            self.view = View::List;
        } else if next {
            self.next();
        } else if let Some(a) = act {
            self.answer(Some(a));
        }
    }

    fn summary(&mut self, ui: &mut Ui, s: usize) {
        let (ok, bad) = self.cur;
        let mut back = false;
        let mut following = false;
        let next = (0..self.sentences.len()).find(|&i| self.results[i].is_none());
        page(ui, "rules_sum", 700.0, |ui| {
            card(ui, |ui| {
                ui.label(big(ui, format!("{ok} aciertos de {} pasos", ok + bad), 1.4));
                ui.label(&self.sentences[s].text);
                ui.label(dim(ui, &self.sentences[s].description));
            });
            ui.horizontal(|ui| {
                if next.is_some() {
                    following = theme::primary(ui, "Siguiente oración").clicked();
                }
                back = ui.button("Volver a la lista").clicked();
            });
        });
        if following {
            self.open(next.unwrap());
        } else if back {
            self.view = View::List;
        }
    }
}

/// Skills con errores, sin repetir.
pub fn weak(recs: &[Rec]) -> Vec<Skill> {
    let mut v: Vec<Skill> = vec![];
    for s in recs.iter().filter(|r| !r.ok).flat_map(|r| &r.skills) {
        if !v.iter().any(|x| x.ancla_html == s.ancla_html) {
            v.push(s.clone());
        }
    }
    v
}

pub fn skill_links(ui: &mut Ui, sh: &mut Shared, skills: &[Skill]) {
    if skills.is_empty() {
        return;
    }
    ui.add_space(4.0);
    ui.label(dim(ui, "Repasa en la guía:"));
    for s in skills {
        if ui.link(&s.titulo).clicked() {
            sh.open_guide(&s.ancla_html);
        }
    }
}

fn chip(size: f32, bg: Color32) -> TextFormat {
    TextFormat {
        font_id: FontId::proportional(size),
        color: Color32::WHITE,
        background: bg,
        background_margin: Margin::symmetric(5, 1),
        background_corner_radius: 4.0.into(),
        line_height: Some(size * 1.8),
        ..Default::default()
    }
}

fn tokens(s: &Sentence, colors: &BTreeMap<String, Color32>, size: f32, w: f32, fg: Color32) -> LayoutJob {
    let mut job = LayoutJob::default();
    job.wrap.max_width = w;
    let plain = TextFormat { font_id: FontId::proportional(size), color: fg, line_height: Some(size * 1.8), ..Default::default() };
    for (i, t) in s.tokens.iter().enumerate() {
        let punct = t.text.chars().all(|c| c.is_ascii_punctuation());
        if i > 0 && !punct {
            job.append(" ", 0.0, plain.clone());
        }
        if punct {
            job.append(&t.text, 0.0, plain.clone());
        } else {
            job.append(&t.text, 0.0, chip(size, colors.get(&t.kind).copied().unwrap_or(Color32::GRAY)));
        }
    }
    job
}

/// Texto con marcas {t4} (palabra coloreada) y <strong>.
fn rich(src: &str, s: &Sentence, colors: &BTreeMap<String, Color32>, size: f32, w: f32, fg: Color32) -> LayoutJob {
    let mut job = LayoutJob::default();
    job.wrap.max_width = w;
    let plain = |strong: bool| TextFormat {
        font_id: FontId::proportional(size),
        color: fg,
        line_height: Some(size * 1.8),
        underline: if strong { egui::Stroke::new(1.0, fg) } else { egui::Stroke::NONE },
        ..Default::default()
    };
    let mut strong = false;
    let mut rest = src.replace('\u{fe0f}', "");
    while !rest.is_empty() {
        let cut = rest.find(['{', '<']).unwrap_or(rest.len());
        if cut > 0 {
            job.append(&rest[..cut], 0.0, plain(strong));
            rest.drain(..cut);
            continue;
        }
        let close = if rest.starts_with('{') { '}' } else { '>' };
        let Some(e) = rest.find(close) else {
            job.append(&rest, 0.0, plain(strong));
            break;
        };
        let tag = rest[1..e].to_string();
        if close == '}' {
            match s.tokens.iter().find(|t| t.id == tag) {
                Some(t) => {
                    job.append(&t.text, 0.0, chip(size, colors.get(&t.kind).copied().unwrap_or(Color32::GRAY)));
                    // Evita repetir la palabra: "storm ('storm')".
                    let dup = format!(" ('{}')", t.text);
                    if rest[e + 1..].starts_with(&dup) {
                        rest.drain(..e + 1 + dup.len());
                        continue;
                    }
                }
                None => job.append(&rest[..=e], 0.0, plain(strong)),
            }
        } else {
            match tag.as_str() {
                "strong" | "b" | "em" => strong = true,
                "/strong" | "/b" | "/em" => strong = false,
                "br" | "br/" => job.append("\n", 0.0, plain(false)),
                _ => {}
            }
        }
        rest.drain(..=e);
    }
    job
}

/// "Habilidades 20, 30 y 46: ..." → enlaces a esas habilidades en la guía.
fn skills_from_focus(focus: &str) -> Vec<Skill> {
    let head = focus.split(':').next().unwrap_or("");
    if !head.to_lowercase().starts_with("habilidad") {
        return vec![];
    }
    head.split(|c: char| !c.is_ascii_digit())
        .filter(|n| !n.is_empty())
        .map(|n| Skill { skill: n.into(), titulo: format!("Habilidad {n}"), ancla_html: format!("#habilidad-{n}-*"), ..Default::default() })
        .collect()
}
