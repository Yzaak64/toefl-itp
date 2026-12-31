//! Ejecuta las secciones en orden. Cada sección crea su propio estado desde cero,
//! así una nunca hereda el contador ni los errores de la anterior.
use crate::app::Shared;
use crate::data::{ListenSet, Sentence, Topic};
use crate::listening::Listening;
use crate::quiz::{Event, Item, Mode, Quiz};
use crate::progress::{Session, today};
use crate::report::{self, Kind, SectionResult};
use crate::rules::Rules;
use crate::theme;
use crate::writing::Writing;
use egui::Ui;
use std::collections::VecDeque;
use std::path::PathBuf;
use std::time::Duration;

#[derive(Clone, Copy, PartialEq)]
pub enum RunMode {
    Exam,
    Sim,
    Practice,
    Review,
    Train,
}
impl RunMode {
    pub fn name(self) -> &'static str {
        match self {
            RunMode::Exam => "Examen",
            RunMode::Sim => "Simulacro",
            RunMode::Practice => "Práctica",
            RunMode::Review => "Repaso",
            RunMode::Train => "Entrenamiento",
        }
    }
    /// En estos modos cuentan todas las preguntas, aunque queden en blanco.
    pub fn exam(self) -> bool {
        matches!(self, RunMode::Exam | RunMode::Sim)
    }
}

pub enum Plan {
    Quiz { items: Vec<Item>, per_q: u32, section: Option<Duration> },
    Listen { set: ListenSet, speed: f32 },
    Rules { sentences: Vec<Sentence>, limit: u32 },
    Write { topic: Topic, minutes: u32 },
}

enum Cur {
    Quiz(Quiz),
    Listen(Box<Listening>),
    Rules(Rules),
    Write(Writing),
}

pub struct Run {
    pub mode: RunMode,
    root: Option<PathBuf>,
    /// Simulacro: pantalla previa, para que el reloj no empiece de golpe.
    waiting: bool,
    done: usize,
    verify: bool,
    queue: VecDeque<(&'static str, Plan)>,
    cur: Option<(&'static str, Cur)>,
    pub results: Vec<SectionResult>,
}

impl Run {
    pub fn new(plans: Vec<(&'static str, Plan)>, mode: RunMode, verify: bool, root: Option<PathBuf>) -> Self {
        let mut r = Self { mode, root, waiting: false, done: 0, verify, queue: plans.into(), cur: None, results: vec![] };
        r.next();
        r
    }

    fn next(&mut self) {
        self.waiting = self.mode == RunMode::Sim && !self.queue.is_empty();
        if !self.waiting {
            self.launch();
        }
    }

    fn launch(&mut self) {
        self.waiting = false;
        self.cur = self.queue.pop_front().map(|(n, p)| {
            let exam = self.mode.exam();
            let mode = if self.mode == RunMode::Sim { Mode::Free } else if exam { Mode::Exam } else if self.verify { Mode::Verify } else { Mode::Quick };
            (n, match p {
                Plan::Quiz { items, per_q, section } => {
                    let q = Quiz::new(items, mode, per_q, section);
                    Cur::Quiz(if self.mode == RunMode::Review { q.review() } else { q })
                },
                Plan::Listen { set, speed } => Cur::Listen(Box::new(Listening::new(set, speed, exam, self.root.clone()))),
                Plan::Rules { sentences, limit } => Cur::Rules(Rules::new(sentences, self.verify, limit)),
                Plan::Write { topic, minutes } => Cur::Write(Writing::new(topic, minutes)),
            })
        });
    }

    fn commit(&mut self, sh: &mut Shared, complete: bool) {
        let Some((name, c)) = self.cur.take() else { return };
        self.done += 1;
        let (kind, recs, total) = match &c {
            Cur::Quiz(q) => (Kind::Questions, q.records(), q.total()),
            Cur::Listen(l) => {
                let mut v = l.records();
                let n = v.len();
                // Dejar una práctica a medias no cuenta como fallo lo que no sonó.
                if !self.mode.exam() {
                    v.retain(|r| r.seen);
                }
                (Kind::Listening, v, n)
            }
            Cur::Rules(r) => {
                let (done, of) = r.progress();
                (Kind::Rules { done, of }, r.records(), 0)
            }
            Cur::Write(w) => (Kind::Essay { words: w.words(), time: w.elapsed() }, vec![], 0),
        };
        sh.progress.record(self.mode, name, &recs, complete, today());
        sh.save_progress();
        if !recs.is_empty() || matches!(kind, Kind::Essay { .. }) {
            self.results.push(SectionResult { name, kind, recs, total });
        }
    }

    /// Al cerrar la ventana a mitad de una sección se conservan los fallos ya vistos.
    pub fn abort(&mut self, sh: &mut Shared) {
        self.commit(sh, false);
    }

    fn intro(&mut self, ui: &mut Ui) -> Event {
        let mut ev = Event::None;
        let Some((name, plan)) = self.queue.front() else { return Event::Finish };
        let of = self.done + self.queue.len();
        let (n, time) = match plan {
            Plan::Listen { set, .. } => (set.questions.len(), "unos 35 minutos, al ritmo del audio".to_string()),
            Plan::Quiz { items, section, .. } => (items.len(), format!("{} minutos", section.map_or(0, |d| d.as_secs() / 60))),
            _ => (0, String::new()),
        };
        egui::CentralPanel::default().show(ui, |ui| {
            theme::page(ui, "intro", 620.0, |ui| {
                ui.add_space(60.0);
                theme::card(ui, |ui| {
                    ui.label(theme::dim(ui, format!("Sección {} de {of}", self.done + 1)));
                    ui.label(theme::big(ui, *name, 1.8));
                    ui.label(format!("{n} preguntas. Tiempo: {time}."));
                    ui.label(if *name == "Listening" {
                        "El audio suena una sola vez y no se puede pausar."
                    } else {
                        "Puedes saltar preguntas y volver a ellas hasta que se acabe el tiempo. Los errores no restan puntos: no dejes nada en blanco."
                    });
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if theme::primary(ui, "Empezar sección").clicked() {
                            ev = Event::Next;
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.button("Finalizar simulacro").clicked() {
                                ev = Event::Finish;
                            }
                        });
                    });
                });
            });
        });
        ev
    }

    /// true = terminó todo.
    pub fn ui(&mut self, ui: &mut Ui, sh: &mut Shared) -> bool {
        if self.waiting {
            match self.intro(ui) {
                Event::None => return false,
                Event::Next => self.launch(),
                Event::Finish => {
                    self.queue.clear();
                    self.waiting = false;
                }
            }
            ui.request_repaint();
            return self.cur.is_none();
        }
        let last = self.queue.is_empty();
        let ev = match &mut self.cur {
            None => return true,
            Some((n, Cur::Quiz(q))) => q.ui(ui, sh, n, last),
            Some((_, Cur::Listen(l))) => l.ui(ui, sh),
            Some((_, Cur::Rules(r))) => r.ui(ui, sh),
            Some((_, Cur::Write(w))) => w.ui(ui, sh),
        };
        match ev {
            Event::None => return false,
            Event::Next => {
                self.commit(sh, true);
                self.next();
            }
            Event::Finish => {
                self.commit(sh, true);
                self.queue.clear();
                self.waiting = false;
            }
        }
        ui.request_repaint();
        let end = self.cur.is_none() && !self.waiting;
        if end && self.mode == RunMode::Sim {
            if let Some((_, score)) = report::scaled(&self.results) {
                let (ok, n) = report::totals(&self.results);
                sh.progress.sessions.push(Session { day: today(), mode: "Simulacro".into(), area: "Simulacro".into(), ok, n, score: Some(score), pace: None });
                sh.save_progress();
            }
        }
        end
    }
}
