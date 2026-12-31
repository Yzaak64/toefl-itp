//! Ensayo libre (TWE).
use crate::app::Shared;
use crate::data::Topic;
use crate::quiz::{Event, secs_up};
use crate::theme::{self, card, dim, pal};
use egui::{RichText, Ui};
use std::time::{Duration, Instant};

const RUBRIC: &str = "RÚBRICA DEL TWE (Test of Written English):
6. Very strong organizational, structural, and grammatical skills.
5. Good organizational, structural, and grammatical skills. However, the essay contains some errors.
4. Adequate organizational, structural, and grammatical skills. The essay contains a number of errors.
3. Shows evidence of organizational, structural, and grammatical skills that still need to be improved.
2. Shows a minimal ability to convey ideas in written English.
1. Is not capable of conveying ideas in written English.";

pub struct Writing {
    topic: Topic,
    text: String,
    start: Instant,
    limit: Option<Duration>,
    done: Option<Duration>,
    confirm: bool,
}

impl Writing {
    pub fn new(topic: Topic, minutes: u32) -> Self {
        Self {
            topic, text: String::new(), start: Instant::now(),
            limit: (minutes > 0).then(|| Duration::from_secs(minutes as u64 * 60)), done: None, confirm: false,
        }
    }
    pub fn words(&self) -> usize {
        self.text.split_whitespace().count()
    }
    pub fn elapsed(&self) -> String {
        let e = theme::mmss(self.done.unwrap_or_else(|| self.start.elapsed()).as_secs());
        match self.limit {
            Some(l) => format!("{e} de {}", theme::mmss(l.as_secs())),
            None => format!("{e} (sin límite)"),
        }
    }

    fn prompt(&self) -> String {
        let t = &self.topic;
        let ins = if t.instruccion.is_empty() { String::new() } else { format!("\n\nInstrucción:\n{}", t.instruccion) };
        let essay = if self.text.trim().is_empty() { "(ensayo vacío)" } else { &self.text };
        format!(
            "Actúa como evaluador experto del Test of Written English (TWE) del TOEFL ITP.\n\n\
═══ TEMA PROPUESTO ═══\n{}{ins}\n\n═══ ENSAYO DEL ESTUDIANTE ═══\n\"\"\"\n{essay}\n\"\"\"\n\n\
═══ DATOS DE LA SESIÓN ═══\n- Palabras: {}\n- Tiempo usado: {}\n\n═══ CRITERIOS DE EVALUACIÓN ═══\n{RUBRIC}\n\n\
═══ INSTRUCCIONES PARA LA EVALUACIÓN ═══\n\
1. Asigna una puntuación del 1 al 6 según la rúbrica anterior.\n\
2. Evalúa por separado: organización, estructura de oraciones, gramática y uso, desarrollo de las ideas, vocabulario y registro.\n\
3. Señala 3 fortalezas concretas con ejemplos del propio texto.\n\
4. Señala 3 debilidades concretas con ejemplos y sugerencias de mejora.\n\
5. Ofrece la versión corregida de los 2-3 errores más graves.\n\
6. Da 3 recomendaciones accionables para el próximo ensayo.\n\n\
Responde en español, con formato claro por secciones y ejemplos textuales.",
            t.texto, self.words(), self.elapsed()
        )
    }

    pub fn ui(&mut self, ui: &mut Ui, sh: &mut Shared) -> Event {
        let left = self.limit.map(|l| l.saturating_sub(self.start.elapsed()));
        if self.done.is_none() && left == Some(Duration::ZERO) {
            self.done = self.limit;
            self.confirm = false;
        }
        if self.done.is_some() {
            return self.finished(ui, sh);
        }
        if left.is_some() {
            ui.request_repaint_after(Duration::from_millis(500));
        }
        egui::Panel::top("w_top").show(ui, |ui| {
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.heading("Escritura (TWE) — ensayo libre");
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("Finalizar ensayo").clicked() {
                        if self.words() < 30 { self.confirm = true } else { self.done = Some(self.start.elapsed()) }
                    }
                    if let Some(l) = left {
                        let s = secs_up(l);
                        let p = pal(ui);
                        ui.label(RichText::new(theme::mmss(s)).monospace().color(if s <= 300 { p.err } else { p.fg }));
                    }
                });
            });
            ui.add_space(6.0);
        });
        egui::Panel::bottom("w_bottom").show(ui, |ui| {
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.label(format!("Palabras: {}", self.words()));
                if ui.link("Ver estrategias TWE en la guía").clicked() {
                    sh.open_guide("#parte-22-examen-de-ingles-escrito-twe");
                }
            });
            ui.add_space(6.0);
        });
        egui::CentralPanel::default().show(ui, |ui| {
            card(ui, |ui| {
                ui.label(dim(ui, format!("Tema: {}", self.topic.categoria)).small());
                ui.label(theme::big(ui, &self.topic.texto, 1.08));
                if !self.topic.instruccion.is_empty() {
                    ui.label(dim(ui, &self.topic.instruccion));
                }
            });
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                ui.add_sized(
                    ui.available_size(),
                    egui::TextEdit::multiline(&mut self.text).hint_text("Escribe aquí tu ensayo en inglés: introducción, desarrollo y conclusión"),
                );
            });
        });
        if self.confirm {
            egui::Modal::new(egui::Id::unique("w_confirm")).show(ui.ctx(), |ui| {
                ui.set_width(380.0);
                ui.heading("El ensayo es muy corto");
                ui.label(format!("Tiene {} palabras. ¿Quieres finalizar de todos modos?", self.words()));
                ui.horizontal(|ui| {
                    if ui.button("Seguir escribiendo").clicked() {
                        self.confirm = false;
                    }
                    if ui.button("Finalizar").clicked() {
                        self.done = Some(self.start.elapsed());
                    }
                });
            });
        }
        Event::None
    }

    fn finished(&mut self, ui: &mut Ui, sh: &mut Shared) -> Event {
        let mut ev = Event::None;
        egui::CentralPanel::default().show(ui, |ui| theme::page(ui, "w_done", 760.0, |ui| {
            card(ui, |ui| {
                ui.heading("Ensayo finalizado");
                ui.label(format!("{} palabras. Tiempo: {}", self.words(), self.elapsed()));
                ui.label("El ensayo no se guarda. Copia el prompt y pégalo en una IA para que lo evalúe con la rúbrica del TWE.");
                ui.horizontal(|ui| {
                    if theme::primary(ui, "Copiar prompt para IA").clicked() {
                        ui.ctx().copy_text(self.prompt());
                        sh.toast("Prompt copiado", true);
                    }
                    if ui.button("Continuar").clicked() {
                        ev = Event::Next;
                    }
                });
                egui::CollapsingHeader::new("Ver el prompt completo").show(ui, |ui| {
                    ui.label(RichText::new(self.prompt()).monospace());
                });
            });
        }));
        ev
    }
}
