use crate::data::{self, FileRef, Settings, read_json};
use crate::dictation::Dictation;
use crate::guide::Guide;
use crate::history::{self, Act};
use crate::progress::{Progress, today};
use crate::quiz::{exam_items, practice_items, reading_items};
use crate::report::{self, Kind, SectionResult};
use crate::rules::{skill_links, weak};
use crate::run::{Plan, Run, RunMode};
use crate::shadow::Shadow;
use crate::training;
use crate::theme::{self, big, card, dim, page, pal};
use egui::{RichText, Ui};
use std::path::PathBuf;
use std::time::{Duration, Instant};

pub struct Shared {
    pub root: Option<PathBuf>,
    pub settings: Settings,
    pub progress: Progress,
    toast: Option<(String, bool, Instant)>,
    guide: Option<Guide>,
}

impl Shared {
    pub fn toast(&mut self, s: impl Into<String>, ok: bool) {
        self.toast = Some((s.into(), ok, Instant::now()));
    }
    pub fn save_progress(&mut self) {
        if let Err(e) = self.progress.save() {
            self.toast(e, false);
        }
    }
    pub fn open_guide(&mut self, anchor: &str) {
        let Some(root) = &self.root else { return };
        match Guide::open(&root.join(data::GUIDE_FILE)) {
            Ok(mut g) => {
                if !anchor.is_empty() && !g.goto(anchor) {
                    self.toast("Ese apartado no está en la guía; se muestra el índice", false);
                }
                self.guide = Some(g);
            }
            Err(e) => self.toast(e, false),
        }
    }
}

/// Selector de archivo con botón Aleatorio.
struct Pick {
    files: Vec<FileRef>,
    sel: usize,
}
impl Pick {
    fn new(files: Vec<FileRef>) -> Self {
        Self { files, sel: 0 }
    }
    fn path(&self) -> Option<&PathBuf> {
        self.files.get(self.sel).map(|f| &f.path)
    }
    fn ui(&mut self, ui: &mut Ui, id: &str) {
        if self.files.is_empty() {
            ui.label(dim(ui, "Sin archivos"));
            return;
        }
        ui.horizontal(|ui| {
            egui::ComboBox::from_id_salt(id).width(270.0).selected_text(&self.files[self.sel].label).show_ui(ui, |ui| {
                for (i, f) in self.files.iter().enumerate() {
                    ui.selectable_value(&mut self.sel, i, &f.label);
                }
            });
            if self.files.len() > 1 && ui.button("Aleatorio").clicked() {
                self.sel = data::rand(self.files.len());
            }
        });
    }
}

struct Row {
    name: &'static str,
    on: bool,
    pick: Pick,
}
impl Row {
    /// Elige el archivo menos usado, primero entre los de formato real (itp_*).
    fn fresh(&mut self, sh: &Shared) {
        let v = &self.pick.files;
        self.pick.sel = (0..v.len())
            .min_by_key(|&i| {
                let used = sh.progress.used.get(&self.used_key(i)).copied().unwrap_or(0);
                (!["itp", "habilidades"].iter().any(|p| v[i].label.starts_with(p)), used, data::rand(1000))
            })
            .unwrap_or(0);
    }
    fn used_key(&self, i: usize) -> String {
        format!("{}/{}", self.name, self.pick.files[i].label)
    }
}
fn mark_used(sh: &mut Shared, rows: &[Row], all: bool) {
    for r in rows.iter().filter(|r| (all || r.on) && !r.pick.files.is_empty()) {
        *sh.progress.used.entry(r.used_key(r.pick.sel)).or_default() += 1;
    }
}
fn row(name: &'static str, files: Vec<FileRef>) -> Row {
    Row { name, on: false, pick: Pick::new(files) }
}

enum Screen {
    Menu,
    ExamCfg { rows: [Row; 4], err: Option<String> },
    PracticeCfg { rows: [Row; 6], err: Option<String> },
    SimCfg { rows: [Row; 4], err: Option<String> },
    Review,
    History,
    Dictation(Box<Dictation>),
    Run(Box<Run>),
    Results { mode: RunMode, sections: Vec<SectionResult>, show: bool },
    Shadow(Box<Shadow>),
}

pub struct App {
    pub shared: Shared,
    pub quit: bool,
    screen: Screen,
    applied: (bool, f32),
}

impl App {
    pub fn new(ctx: &egui::Context) -> Self {
        let settings = Settings::load();
        theme::fonts(ctx);
        theme::apply(ctx, settings.dark, settings.font);
        let applied = (settings.dark, settings.font);
        let mut progress = Progress::load();
        let toast = progress.warning.take().map(|w| (w, false, Instant::now()));
        Self {
            shared: Shared { root: data::find_root(), settings, progress, toast, guide: None },
            quit: false, screen: Screen::Menu, applied,
        }
    }

    pub fn shutdown(&mut self) {
        match &mut self.screen {
            Screen::Run(r) => r.abort(&mut self.shared),
            Screen::Dictation(d) => d.finish(&mut self.shared),
            _ => {}
        }
        self.shared.settings.save();
    }

    pub fn ui(&mut self, ui: &mut Ui) {
        let want = (self.shared.settings.dark, self.shared.settings.font);
        if want != self.applied {
            theme::apply(ui.ctx(), want.0, want.1);
            self.applied = want;
            ui.request_repaint();
        }
        if let Some(g) = &mut self.shared.guide {
            if g.ui(ui) {
                self.shared.guide = None;
                ui.request_repaint();
            }
            self.toast(ui);
            return;
        }
        let sh = &mut self.shared;
        let next = match &mut self.screen {
            Screen::Menu => menu(ui, sh, &mut self.quit),
            Screen::ExamCfg { rows, err } => exam_cfg(ui, sh, rows, err),
            Screen::PracticeCfg { rows, err } => practice_cfg(ui, sh, rows, err),
            Screen::Run(r) => r.ui(ui, sh).then(|| Screen::Results {
                mode: r.mode, sections: std::mem::take(&mut r.results), show: false,
            }),
            Screen::SimCfg { rows, err } => sim_cfg(ui, sh, rows, err),
            Screen::Review => match history::review(ui, sh) {
                Act::None => None,
                Act::Back => Some(Screen::Menu),
                Act::Review(early) => start_review(sh, early),
                Act::Train => None,
            },
            Screen::History => match history::history(ui, sh) {
                Act::Back => Some(Screen::Menu),
                Act::Train => start_training(sh),
                _ => None,
            },
            Screen::Dictation(d) => d.ui(ui, sh).then_some(Screen::Menu),
            Screen::Results { mode, sections, show } => results(ui, sh, *mode, sections, show),
            Screen::Shadow(s) => s.ui(ui, sh).then_some(Screen::Menu),
        };
        if let Some(n) = next {
            self.screen = n; // la pantalla anterior se libera aquí, con su audio y sus datos
            self.shared.settings.save();
            ui.request_repaint();
        }
        self.toast(ui);
    }

    fn toast(&mut self, ui: &mut Ui) {
        let Some((t, ok, at)) = &self.shared.toast else { return };
        let life = Duration::from_millis(if *ok { 2000 } else { 5000 });
        if at.elapsed() > life {
            self.shared.toast = None;
            ui.request_repaint();
            return;
        }
        let p = pal(ui);
        egui::Area::new(egui::Id::unique("toast")).anchor(egui::Align2::CENTER_BOTTOM, [0.0, -70.0]).order(egui::Order::Tooltip).show(ui.ctx(), |ui| {
            egui::Frame::NONE.fill(p.card).stroke(egui::Stroke::new(2.0, if *ok { p.ok } else { p.err })).corner_radius(6.0).inner_margin(12.0).show(ui, |ui| {
                ui.set_max_width(560.0);
                ui.label(t);
            });
        });
        ui.request_repaint_after(life.saturating_sub(at.elapsed()));
    }
}

fn menu(ui: &mut Ui, sh: &mut Shared, quit: &mut bool) -> Option<Screen> {
    let mut next = None;
    egui::CentralPanel::default().show(ui, |ui| {
        let size = sh.settings.font;
        ui.vertical_centered(|ui| {
            ui.add_space((ui.available_height() * 0.5 - size * 17.0).max(16.0));
            ui.label(big(ui, "TOEFL ITP Practice", 2.2));
            ui.add_space(size * 1.2);
            let Some(root) = sh.root.clone() else {
                ui.colored_label(pal(ui).err, "No se encontró la carpeta Data.");
                ui.label("Pon el programa en la misma carpeta que Data y vuelve a abrirlo.");
                return;
            };
            let d = root.join("Data");
            let w = egui::vec2(size * 17.0, size * 2.9);
            let btn = |ui: &mut Ui, t: &str| ui.add(egui::Button::new(t).min_size(w)).clicked();
            let exam_rows = || {
                let mut l = data::list_pairs(&d.join("Listening"));
                l.extend(data::list_pairs(&d.join("Listening/Audios Descargados")));
                [
                    row("Listening", l),
                    row("Structure Fill", data::list(&d.join("Structure"), true, &["json"])),
                    row("Structure Error", data::list(&d.join("Grammar"), true, &["json"])),
                    row("Reading", data::list(&d.join("Reading"), true, &["json"])),
                ]
            };
            let due = sh.progress.due(today());
            let review = if due > 0 { format!("Repaso de errores ({due})") } else { "Repaso de errores".into() };
            let cols = w.x * 2.0 + 12.0;
            if ui.add(egui::Button::new("Entrenar mis puntos débiles").min_size(egui::vec2(cols, w.y)).stroke(egui::Stroke::new(2.0, pal(ui).accent))).clicked() {
                next = start_training(sh);
            }
            ui.allocate_ui(egui::vec2(cols, 0.0), |ui| {
                egui::Grid::new("menu").num_columns(2).spacing([12.0, 10.0]).show(ui, |ui| {
                    if btn(ui, "Simulacro completo") {
                        let mut rows = exam_rows();
                        rows.iter_mut().for_each(|r| r.fresh(sh));
                        next = Some(Screen::SimCfg { rows, err: None });
                    }
                    if btn(ui, "Examen por secciones") {
                        let mut rows = exam_rows();
                        rows.iter_mut().for_each(|r| r.fresh(sh));
                        next = Some(Screen::ExamCfg { rows, err: None });
                    }
                    ui.end_row();
                    if btn(ui, "Modo práctica") {
                        let p = d.join("Practice");
                        let j = |s: &str| data::list(&p.join(s), true, &["json"]);
                        let pick = |n: &'static str, dir: &str| {
                            let mut r = row(n, j(dir));
                            r.fresh(sh);
                            r
                        };
                        next = Some(Screen::PracticeCfg {
                            rows: [
                                row("Listening", {
                                    let mut v = data::list_pairs(&p.join("Listening"));
                                    for (n, dir) in [("Examen", "Listening"), ("Examen", "Listening/Audios Descargados")] {
                                        v.extend(data::list_pairs(&d.join(dir)).into_iter().map(|f| FileRef { label: format!("{n} / {}", f.label), ..f }));
                                    }
                                    v
                                }),
                                pick("Estructura", "Structure"),
                                pick("Gramática", "Grammar"),
                                pick("Lectura", "Reading"),
                                pick("Reglas gramaticales", "Reglas Gramaticales"),
                                row("Escritura (TWE)", j("Writing")),
                            ],
                            err: None,
                        });
                    }
                    if btn(ui, &review) {
                        next = Some(Screen::Review);
                    }
                    ui.end_row();
                    if btn(ui, "Shadowing") {
                        next = Some(Screen::Shadow(Box::new(Shadow::new(sh))));
                    }
                    if btn(ui, "Dictado") {
                        next = Some(Screen::Dictation(Box::new(Dictation::new(sh))));
                    }
                    ui.end_row();
                    if btn(ui, "Historial") {
                        next = Some(Screen::History);
                    }
                    if btn(ui, "Guía del TOEFL") {
                        sh.open_guide("");
                    }
                    ui.end_row();
                });
            });
            ui.add_space(size);
            if btn(ui, if sh.settings.dark { "Modo claro" } else { "Modo oscuro" }) {
                sh.settings.dark = !sh.settings.dark;
            }
            ui.allocate_ui(egui::vec2(w.x, w.y), |ui| {
                ui.horizontal_centered(|ui| {
                    ui.label("Tamaño de letra");
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.add_enabled(size < 26.0, egui::Button::new("+")).clicked() {
                            sh.settings.font += 1.0;
                        }
                        ui.label(format!("{size}"));
                        if ui.add_enabled(size > 10.0, egui::Button::new("−")).clicked() {
                            sh.settings.font -= 1.0;
                        }
                    });
                });
            });
            if btn(ui, "Salir") {
                *quit = true;
            }
        });
    });
    next
}

fn cfg_top(ui: &mut Ui, title: &str, go: &str) -> (bool, bool) {
    let (mut back, mut start) = (false, false);
    egui::Panel::top("c_top").show(ui, |ui| {
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.heading(title);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                back = ui.button("Volver al menú").clicked();
            });
        });
        ui.add_space(6.0);
    });
    egui::Panel::bottom("c_bottom").show(ui, |ui| {
        ui.add_space(8.0);
        ui.vertical_centered(|ui| start = theme::primary(ui, go).clicked());
        ui.add_space(8.0);
    });
    (back, start)
}

fn sections(ui: &mut Ui, rows: &mut [Row]) {
    card(ui, |ui| {
        ui.label(big(ui, "Secciones", 1.2));
        egui::Grid::new("secs").num_columns(2).spacing([24.0, 10.0]).show(ui, |ui| {
            for r in rows {
                let any = !r.pick.files.is_empty();
                ui.add_enabled(any, egui::Checkbox::new(&mut r.on, r.name));
                r.pick.ui(ui, r.name);
                ui.end_row();
            }
        });
    });
}

fn num(ui: &mut Ui, name: &str, v: &mut u32, unit: &str) {
    ui.label(name);
    ui.add(egui::DragValue::new(v).range(0..=600).suffix(format!(" {unit}")));
    ui.end_row();
}

fn exam_cfg(ui: &mut Ui, sh: &mut Shared, rows: &mut [Row; 4], err: &mut Option<String>) -> Option<Screen> {
    let (back, start) = cfg_top(ui, "Configurar examen", "Comenzar examen");
    egui::CentralPanel::default().show(ui, |ui| {
        page(ui, "exam_cfg", 760.0, |ui| {
            if let Some(e) = err {
                ui.colored_label(pal(ui).err, e.as_str());
            }
            sections(ui, rows);
            ui.add_space(6.0);
            card(ui, |ui| {
                ui.label(big(ui, "Tiempo por pregunta", 1.2));
                let s = &mut sh.settings;
                egui::Grid::new("times").num_columns(2).spacing([24.0, 10.0]).show(ui, |ui| {
                    num(ui, "Structure Fill", &mut s.exam_fill, "s");
                    num(ui, "Structure Error", &mut s.exam_error, "s");
                    num(ui, "Reading", &mut s.exam_reading, "s");
                });
                ui.label(dim(ui, "0 = sin límite por pregunta. Cada parte de Structure tiene además 25 minutos y Reading 55. El Listening suena a velocidad normal."));
            });
        });
    });
    if back {
        return Some(Screen::Menu);
    }
    if !start {
        return None;
    }
    let s = &sh.settings;
    let cat = sh.root.as_ref().map(|r| data::Catalog::load(r)).unwrap_or_default();
    let made = (|| -> Result<Vec<_>, String> {
        let mut v = vec![];
        for (i, r) in rows.iter().enumerate().filter(|(_, r)| r.on) {
            let p = r.pick.path().ok_or("Falta elegir un archivo.")?;
            let mins = |m: u64| Some(Duration::from_secs(m * 60));
            let plan = match i {
                0 => Plan::Listen { set: data::load_listening(p)?, speed: 1.0 },
                1 | 2 => Plan::Quiz {
                    items: exam_items(read_json::<data::QuestionFile>(p)?.questions, i == 2, &cat),
                    per_q: if i == 1 { s.exam_fill } else { s.exam_error },
                    section: mins(25),
                },
                _ => Plan::Quiz { items: reading_items(read_json(p)?, &cat), per_q: s.exam_reading, section: mins(55) },
            };
            v.push((r.name, plan));
        }
        if v.is_empty() { Err("Marca al menos una sección.".into()) } else { Ok(v) }
    })();
    if made.is_ok() {
        mark_used(sh, rows, false);
    }
    begin(made, RunMode::Exam, true, sh, err)
}

fn sim_cfg(ui: &mut Ui, sh: &mut Shared, rows: &mut [Row; 4], err: &mut Option<String>) -> Option<Screen> {
    let (back, start) = cfg_top(ui, "Simulacro completo", "Comenzar simulacro");
    egui::CentralPanel::default().show(ui, |ui| {
        page(ui, "sim_cfg", 760.0, |ui| {
            if let Some(e) = err {
                ui.colored_label(pal(ui).err, e.as_str());
            }
            card(ui, |ui| {
                ui.label(big(ui, "Como el examen real", 1.2));
                egui::Grid::new("sim").num_columns(3).spacing([28.0, 8.0]).show(ui, |ui| {
                    for (a, b, c) in [
                        ("Listening", "50 preguntas", "unos 35 min"),
                        ("Structure", "40 preguntas: 15 de completar y 25 de error", "25 min"),
                        ("Reading", "50 preguntas", "55 min"),
                    ] {
                        ui.label(a);
                        ui.label(b);
                        ui.label(c);
                        ui.end_row();
                    }
                });
                ui.label(dim(ui, "Reserva unas dos horas. En Structure y Reading puedes volver a preguntas anteriores de la misma sección."));
                if rows[0].pick.files.is_empty() {
                    ui.colored_label(pal(ui).warn, "No hay audio de examen en Data/Listening: el simulacro se hará sin Listening y sin puntaje.");
                }
            });
            ui.add_space(6.0);
            card(ui, |ui| {
                ui.label(big(ui, "Archivos (primero los menos usados)", 1.2));
                egui::Grid::new("sim_files").num_columns(2).spacing([24.0, 10.0]).show(ui, |ui| {
                    for r in rows.iter_mut() {
                        ui.label(r.name);
                        r.pick.ui(ui, r.name);
                        ui.end_row();
                    }
                });
            });
        });
    });
    if back {
        return Some(Screen::Menu);
    }
    if !start {
        return None;
    }
    let cat = sh.root.as_ref().map(|r| data::Catalog::load(r)).unwrap_or_default();
    let made = (|| -> Result<Vec<_>, String> {
        let mins = |m: u64| Some(Duration::from_secs(m * 60));
        let mut v = vec![];
        if let Some(p) = rows[0].pick.path() {
            v.push(("Listening", Plan::Listen { set: data::load_listening(p)?, speed: 1.0 }));
        }
        let need = |i: usize| rows[i].pick.path().ok_or(format!("Faltan archivos de {}.", rows[i].name));
        let mut items = exam_items(read_json::<data::QuestionFile>(need(1)?)?.questions, false, &cat);
        items.truncate(15);
        let mut errors = exam_items(read_json::<data::QuestionFile>(need(2)?)?.questions, true, &cat);
        errors.truncate(25);
        items.append(&mut errors);
        v.push(("Structure", Plan::Quiz { items, per_q: 0, section: mins(25) }));
        let mut items = reading_items(read_json(need(3)?)?, &cat);
        items.truncate(50);
        v.push(("Reading", Plan::Quiz { items, per_q: 0, section: mins(55) }));
        Ok(v)
    })();
    if made.is_ok() {
        mark_used(sh, rows, true);
    }
    begin(made, RunMode::Sim, true, sh, err)
}

fn start_training(sh: &mut Shared) -> Option<Screen> {
    let root = sh.root.clone()?;
    let (items, skills) = training::pick(training::pool(&root), &sh.progress);
    if items.is_empty() {
        sh.toast("No hay preguntas con habilidad asignada en Data/Practice", false);
        return None;
    }
    if sh.progress.skills.is_empty() {
        sh.toast("Aún no hay historial: esta primera ronda es variada y sirve de diagnóstico", true);
    } else {
        // Sin decir cuáles: saber el tema delata la respuesta.
        sh.toast(format!("Preguntas de tus {} habilidades más flojas", skills.len()), true);
    }
    let plan = Plan::Quiz { items, per_q: 0, section: None };
    Some(Screen::Run(Box::new(Run::new(vec![("Entrenamiento", plan)], RunMode::Train, true, Some(root)))))
}

fn start_review(sh: &mut Shared, early: bool) -> Option<Screen> {
    let root = sh.root.clone()?;
    let (items, missing) = sh.progress.review_items(today(), early, &root);
    if missing > 0 {
        sh.toast(format!("{missing} preguntas de Listening se omiten porque falta su audio"), false);
    }
    if items.is_empty() {
        return None;
    }
    let plan = Plan::Quiz { items, per_q: 0, section: None };
    Some(Screen::Run(Box::new(Run::new(vec![("Repaso", plan)], RunMode::Review, true, Some(root)))))
}

fn begin(made: Result<Vec<(&'static str, Plan)>, String>, mode: RunMode, verify: bool, sh: &Shared, err: &mut Option<String>) -> Option<Screen> {
    match made {
        Ok(v) => Some(Screen::Run(Box::new(Run::new(v, mode, verify, sh.root.clone())))),
        Err(e) => {
            *err = Some(e);
            None
        }
    }
}

fn practice_cfg(ui: &mut Ui, sh: &mut Shared, rows: &mut [Row; 6], err: &mut Option<String>) -> Option<Screen> {
    let (back, start) = cfg_top(ui, "Configurar práctica", "Comenzar práctica");
    egui::CentralPanel::default().show(ui, |ui| {
        page(ui, "prac_cfg", 760.0, |ui| {
            if let Some(e) = err {
                ui.colored_label(pal(ui).err, e.as_str());
            }
            sections(ui, rows);
            ui.add_space(6.0);
            let s = &mut sh.settings;
            card(ui, |ui| {
                ui.label(big(ui, "Respuestas", 1.2));
                ui.radio_value(&mut s.verify, true, "Comprobar cada respuesta y ver la explicación");
                ui.radio_value(&mut s.verify, false, "Ver los resultados solo al final");
            });
            ui.add_space(6.0);
            card(ui, |ui| {
                ui.label(big(ui, "Tiempo", 1.2));
                ui.checkbox(&mut s.limit, "Limitar el tiempo");
                ui.add_enabled_ui(s.limit, |ui| {
                    egui::Grid::new("ptimes").num_columns(2).spacing([24.0, 10.0]).show(ui, |ui| {
                        num(ui, "Estructura, por pregunta", &mut s.structure, "s");
                        num(ui, "Gramática, por pregunta", &mut s.grammar, "s");
                        num(ui, "Lectura, por pregunta", &mut s.reading, "s");
                        num(ui, "Reglas gramaticales, por paso", &mut s.rules, "s");
                        num(ui, "Escritura", &mut s.writing, "min");
                    });
                    ui.label(dim(ui, "0 = sin límite en esa sección."));
                });
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.label("Velocidad del Listening");
                    egui::ComboBox::from_id_salt("speed").width(90.0).selected_text(format!("{}x", s.speed)).show_ui(ui, |ui| {
                        for v in [0.75, 1.0, 1.25, 1.5, 1.75, 2.0, 2.5, 3.0] {
                            ui.selectable_value(&mut s.speed, v, format!("{v}x"));
                        }
                    });
                });
            });
        });
    });
    if back {
        return Some(Screen::Menu);
    }
    if !start {
        return None;
    }
    let s = sh.settings.clone();
    let lim = |v: u32| if s.limit { v } else { 0 };
    let made = (|| -> Result<Vec<_>, String> {
        let mut v = vec![];
        for (i, r) in rows.iter().enumerate().filter(|(_, r)| r.on) {
            let p = r.pick.path().ok_or("Falta elegir un archivo.")?;
            let plan = match i {
                0 => Plan::Listen { set: data::load_listening(p)?, speed: s.speed },
                1..=3 => Plan::Quiz {
                    items: practice_items(read_json(p)?, r.name),
                    per_q: lim([s.structure, s.grammar, s.reading][i - 1]),
                    section: None,
                },
                4 => {
                    // Al azar, pero antes las que hace más tiempo que no salen.
                    let mut v = read_json::<data::RulesFile>(p)?.sentences;
                    data::shuffle(&mut v);
                    v.sort_by_key(|x| sh.progress.seen.get(&crate::progress::sentence_key(&x.text)).copied().unwrap_or(0));
                    Plan::Rules { sentences: v, limit: lim(s.rules) }
                }
                _ => {
                    let mut t = read_json::<data::TopicFile>(p)?.topics;
                    if t.is_empty() {
                        return Err("El archivo de temas está vacío.".into());
                    }
                    Plan::Write { topic: t.swap_remove(data::rand(t.len())), minutes: lim(s.writing) }
                }
            };
            v.push((r.name, plan));
        }
        if v.is_empty() { Err("Marca al menos una sección.".into()) } else { Ok(v) }
    })();
    if made.is_ok() {
        mark_used(sh, rows, false);
    }
    begin(made, RunMode::Practice, s.verify, sh, err)
}

fn results(ui: &mut Ui, sh: &mut Shared, mode: RunMode, secs: &[SectionResult], show: &mut bool) -> Option<Screen> {
    let exam = mode.exam();
    let title = match mode {
        RunMode::Exam => "Resultados del examen",
        RunMode::Sim => "Resultados del simulacro",
        RunMode::Practice => "Resultados de la práctica",
        RunMode::Review => "Resultados del repaso",
        RunMode::Train => "Resultados del entrenamiento",
    };
    let scaled = if mode == RunMode::Sim { report::scaled(secs) } else { None };
    let mut next = None;
    egui::CentralPanel::default().show(ui, |ui| {
        page(ui, "results", 820.0, |ui| {
            ui.label(big(ui, title, 1.8));
            let (ok, n) = report::totals(secs);
            card(ui, |ui| {
                if secs.is_empty() {
                    ui.label("No respondiste ninguna pregunta.");
                }
                egui::Grid::new("res").num_columns(2).spacing([32.0, 8.0]).show(ui, |ui| {
                    for s in secs {
                        ui.label(s.name);
                        ui.label(s.line());
                        ui.end_row();
                    }
                });
                if n > 0 {
                    ui.add_space(6.0);
                    ui.label(big(ui, format!("Total: {ok} de {n} ({:.0}%)", ok as f32 * 100.0 / n as f32), 1.2));
                    if let Some((v, score)) = &scaled {
                        ui.label(big(ui, format!("Puntaje estimado: {score} de 677"), 1.4).color(pal(ui).accent));
                        ui.label(format!("Listening {}, Structure {}, Reading {}", v[0], v[1], v[2]));
                        ui.label(dim(ui, "Cada sección va de 31 a 68 y el total es su suma por 10/3, como en el ITP. La conversión de aciertos es aproximada: la tabla oficial cambia en cada examen.").small());
                    } else if mode == RunMode::Sim {
                        ui.label(dim(ui, "El puntaje se calcula al completar las tres secciones."));
                    } else if exam {
                        let score = (310.0 + ok as f32 / n as f32 * 367.0).round();
                        ui.label(big(ui, format!("Puntaje estimado: {score} de 677"), 1.4).color(pal(ui).accent));
                        ui.label(dim(ui, "Es una aproximación lineal; el examen real convierte cada sección con su propia tabla.").small());
                    }
                }
            });
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                if theme::primary(ui, "Volver al menú").clicked() {
                    next = Some(Screen::Menu);
                }
                if mode == RunMode::Train && ui.button("Otras 10 preguntas").clicked() {
                    next = start_training(sh);
                }
                if mode == RunMode::Review && sh.progress.due(today()) > 0 && ui.button("Seguir repasando").clicked() {
                    next = Some(Screen::Review);
                }
                if ui.add_enabled(ok < n, egui::Button::new(format!("Copiar errores ({})", n - ok))).clicked() {
                    ui.ctx().copy_text(report::text(secs, true, mode.name()));
                    sh.toast("Errores copiados", true);
                }
                if ui.add_enabled(!secs.is_empty(), egui::Button::new(format!("Copiar todo ({n})"))).clicked() {
                    ui.ctx().copy_text(report::text(secs, false, mode.name()));
                    sh.toast("Respuestas copiadas", true);
                }
                if ok < n && ui.button(if *show { "Ocultar errores" } else { "Ver errores" }).clicked() {
                    *show = !*show;
                }
            });
            ui.add_space(6.0);
            for s in secs {
                let Some((avg, goal, slow)) = report::pace(&s.recs) else { continue };
                card(ui, |ui| {
                    let p = pal(ui);
                    let late = avg > goal * 1.05;
                    ui.label(big(ui, format!("Ritmo en {}", s.name), 1.15));
                    ui.label(RichText::new(format!("{avg:.0} s por pregunta; el examen da {goal:.0} s")).color(if late { p.warn } else { p.ok }));
                    if late {
                        ui.label(format!("A este paso dejarías sin contestar unas {:.0} de cada 100 preguntas.", ((1.0 - goal / avg) * 100.0).max(1.0)));
                    }
                    if slow > 0 {
                        ui.label(dim(ui, format!("Preguntas muy lentas: {slow}. Si no la ves clara, elige una opción y sigue.")));
                    }
                });
                ui.add_space(6.0);
            }
            traps_card(ui, secs);
            for s in secs {
                let skills = weak(&s.recs);
                let listen = s.kind == Kind::Listening && !exam && s.ok() * 10 < s.recs.len() * 7;
                if skills.is_empty() && !listen {
                    continue;
                }
                card(ui, |ui| {
                    ui.label(big(ui, s.name, 1.15));
                    if listen {
                        ui.label("Conviene repasar las estrategias de Listening.");
                        if ui.link("Abrir en la guía").clicked() {
                            sh.open_guide("#listening");
                        }
                    }
                    skill_links(ui, sh, &skills);
                });
            }
            if *show {
                for s in secs {
                    for r in s.recs.iter().filter(|r| !r.ok) {
                        card(ui, |ui| {
                            ui.label(dim(ui, if r.id.is_empty() { s.name.to_string() } else { format!("{} — {}", s.name, r.id) }).small());
                            if let Some(x) = &r.sentence {
                                ui.label(x);
                            }
                            ui.label(&r.question);
                            for o in &r.options {
                                let l = o.get(..1).unwrap_or("");
                                let p = pal(ui);
                                let c = if l == r.correct { p.ok } else if Some(l) == r.user.as_deref() { p.err } else { p.dim };
                                ui.label(RichText::new(o).color(c));
                            }
                            ui.label(format!("Tu respuesta: {}. Correcta: {}", r.user.as_deref().unwrap_or("sin responder"), r.correct));
                            if !r.trap_text.is_empty() {
                                ui.colored_label(pal(ui).warn, &r.trap_text);
                            }
                            if !r.q.guion.is_empty() && r.q.guion.len() < 400 {
                                ui.label(dim(ui, format!("Audio: {}", r.q.guion)));
                            }
                            if !r.explanation.is_empty() {
                                ui.label(dim(ui, data::strip_tags(&r.explanation)));
                            }
                        });
                    }
                }
            }
        });
    });
    next
}

/// Resumen de las trampas de Listening de esta sesión.
fn traps_card(ui: &mut Ui, secs: &[SectionResult]) {
    let fails: Vec<_> = secs.iter().flat_map(|s| &s.recs).filter(|r| r.audio.is_some() && !r.ok && r.user.is_some()).collect();
    if fails.is_empty() {
        return;
    }
    let mut n: std::collections::BTreeMap<&str, usize> = Default::default();
    for t in fails.iter().filter_map(|r| r.trap.as_deref()) {
        *n.entry(t).or_default() += 1;
    }
    card(ui, |ui| {
        ui.label(big(ui, "Trampas de Listening", 1.15));
        if fails.iter().all(|r| r.q.guion.is_empty()) {
            ui.label("Este audio no tiene subtítulos, así que no se puede saber qué te confundió. En Dictado está el comando para bajarlos.");
            return;
        }
        let mut v: Vec<_> = n.into_iter().collect();
        v.sort_by_key(|x| std::cmp::Reverse(x.1));
        for (c, k) in &v {
            let (name, tip) = crate::traps::info(c);
            ui.label(format!("{name}: {k}"));
            ui.label(dim(ui, tip).small());
        }
        if v.is_empty() {
            ui.label("No se detectó una trampa concreta en tus fallos.");
        }
    });
    ui.add_space(6.0);
}
