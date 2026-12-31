//! Dictado: escuchar una frase, escribirla y ver qué palabras no se captaron.
use crate::app::Shared;
use crate::audio::Player;
use crate::data::{self, Cue, FileRef};
use crate::progress::{Session, today};
use crate::theme::{self, big, card, dim, pal};
use egui::{FontId, RichText, Stroke, TextFormat, TextStyle, Ui, text::LayoutJob};

struct Phrase {
    from: f64,
    to: f64,
    text: String,
}

/// Une los subtítulos en frases que se puedan recordar.
fn phrases(cues: Vec<Cue>) -> Vec<Phrase> {
    let words = |s: &str| s.split_whitespace().count();
    let mut out: Vec<Phrase> = vec![];
    let mut open = false;
    let next: Vec<f64> = cues.iter().skip(1).map(|c| c.start).chain([f64::MAX]).collect();
    for (c, next) in cues.into_iter().zip(next) {
        let t = clean(&c.text);
        if t.is_empty() {
            continue;
        }
        // En los subtítulos automáticos cada línea se solapa con la siguiente.
        let end = if next > c.start + 200.0 { c.end.min(next) } else { c.end };
        let join = open && out.last().is_some_and(|p| {
            c.start - p.to < 700.0 && words(&p.text) + words(&t) <= 16 && !(p.text.ends_with(['.', '?', '!']) && words(&p.text) >= 4)
        });
        if join {
            let p = out.last_mut().unwrap();
            p.text = format!("{} {t}", p.text);
            p.to = end.max(p.to);
        } else {
            out.push(Phrase { from: c.start, to: end, text: t });
        }
        open = words(&out.last().unwrap().text) < 9;
    }
    out.retain(|p| words(&p.text) >= 3);
    out
}

/// Quita acotaciones como [Music] o (applause) y marcas de hablante.
fn clean(s: &str) -> String {
    let mut out = String::new();
    let mut depth = 0;
    for c in s.chars() {
        match c {
            '[' | '(' => depth += 1,
            ']' | ')' => depth = (depth - 1).max(0),
            '♪' | '>' => {}
            c if depth == 0 => out.push(c),
            _ => {}
        }
    }
    out.split_whitespace().filter(|w| w.chars().any(char::is_alphanumeric)).collect::<Vec<_>>().join(" ")
}

/// Forma comparable: sin mayúsculas ni puntuación y con contracciones desarrolladas.
fn tokens(w: &str) -> Vec<String> {
    let w: String = w.to_lowercase().replace(['’', '‘', '`'], "'").chars().filter(|c| c.is_alphanumeric() || matches!(c, '\'' | '-')).collect();
    w.split('-')
        .map(|p| p.trim_matches('\''))
        .filter(|p| !p.is_empty())
        .flat_map(|p| {
            const NUM: [&str; 13] = ["zero", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten", "eleven", "twelve"];
            if let Some(n) = p.parse::<usize>().ok().and_then(|n| NUM.get(n)) {
                return vec![n.to_string()];
            }
            match p {
                "can't" | "cannot" => return vec!["can".into(), "not".into()],
                "won't" => return vec!["will".into(), "not".into()],
                "okay" => return vec!["ok".into()],
                _ => {}
            }
            for (suf, full) in [("n't", "not"), ("'re", "are"), ("'ll", "will"), ("'ve", "have"), ("'m", "am")] {
                if let Some(b) = p.strip_suffix(suf).filter(|b| !b.is_empty()) {
                    return vec![b.to_string(), full.into()];
                }
            }
            vec![p.replace('\'', "")]
        })
        .collect()
}

pub fn distance(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.chars().enumerate() {
        let mut prev = row[0];
        row[0] = i + 1;
        for (j, cb) in b.iter().enumerate() {
            let cur = row[j + 1];
            row[j + 1] = (prev + (ca != *cb) as usize).min(cur + 1).min(row[j] + 1);
            prev = cur;
        }
    }
    row[b.len()]
}

#[derive(Clone, Debug, PartialEq)]
enum Hit {
    Ok,
    /// Se entendió, pero está mal escrita.
    Spelling(String),
    Wrong(String),
    Missing,
}

struct Check {
    words: Vec<(String, Hit)>,
    extra: Vec<String>,
}

fn compare(reference: &str, typed: &str) -> Check {
    let refs: Vec<&str> = reference.split_whitespace().collect();
    let a: Vec<(usize, String)> = refs.iter().enumerate().flat_map(|(i, w)| tokens(w).into_iter().map(move |t| (i, t))).collect();
    let b: Vec<String> = typed.split_whitespace().flat_map(tokens).collect();
    // En palabras cortas una letra distinta suele ser otra palabra (seen/been, right/light).
    let similar = |x: &str, y: &str| x.len().min(y.len()) >= 6 && distance(x, y) <= if x.len() > 7 { 2 } else { 1 };
    let (n, m) = (a.len(), b.len());
    // Alineación de coste mínimo (en décimas).
    let mut d = vec![vec![0u32; m + 1]; n + 1];
    let sub = |i: usize, j: usize| if a[i].1 == b[j] { 0 } else if similar(&a[i].1, &b[j]) { 5 } else { 15 };
    for i in 0..=n {
        for j in 0..=m {
            d[i][j] = match (i, j) {
                (0, _) => j as u32 * 10,
                (_, 0) => i as u32 * 10,
                _ => (d[i - 1][j - 1] + sub(i - 1, j - 1)).min(d[i - 1][j] + 10).min(d[i][j - 1] + 10),
            };
        }
    }
    let mut hits = vec![Hit::Missing; n];
    let mut extra = vec![];
    let (mut i, mut j) = (n, m);
    while i > 0 || j > 0 {
        if i > 0 && j > 0 && d[i][j] == d[i - 1][j - 1] + sub(i - 1, j - 1) {
            hits[i - 1] = match sub(i - 1, j - 1) {
                0 => Hit::Ok,
                5 => Hit::Spelling(b[j - 1].clone()),
                _ => Hit::Wrong(b[j - 1].clone()),
            };
            i -= 1;
            j -= 1;
        } else if i > 0 && d[i][j] == d[i - 1][j] + 10 {
            i -= 1;
        } else {
            extra.push(b[j - 1].clone());
            j -= 1;
        }
    }
    extra.reverse();
    let words = refs
        .iter()
        .enumerate()
        .filter(|(i, _)| a.iter().any(|t| t.0 == *i))
        .map(|(i, w)| {
            let worst = a
                .iter()
                .zip(&hits)
                .filter(|(t, _)| t.0 == i)
                .map(|(_, h)| h.clone())
                .max_by_key(|h| match h {
                    Hit::Ok => 0,
                    Hit::Spelling(_) => 1,
                    Hit::Wrong(_) => 2,
                    Hit::Missing => 3,
                });
            (w.to_string(), worst.unwrap_or(Hit::Ok))
        })
        .collect();
    Check { words, extra }
}

struct Open {
    source: usize,
    player: Player,
    list: Vec<Phrase>,
}

pub struct Dictation {
    sources: Vec<FileRef>,
    open: Option<Open>,
    error: Option<String>,
    idx: usize,
    plays: u32,
    speed: f32,
    text: String,
    check: Option<Check>,
    /// Palabras captadas y total de la sesión.
    score: (usize, usize),
    focus: bool,
}

impl Dictation {
    pub fn new(sh: &Shared) -> Self {
        let mut sources = vec![];
        if let Some(root) = &sh.root {
            for (name, dir) in [("Shadowing", "Shadowing"), ("Práctica", "Practice/Listening"), ("Examen", "Listening")] {
                for f in data::list(&root.join("Data").join(dir), true, data::AUDIO_EXTS) {
                    if !data::load_cues(&f.path).is_empty() {
                        sources.push(FileRef { label: format!("{name} / {}", f.label), path: f.path });
                    }
                }
            }
        }
        let mut s = Self {
            sources, open: None, error: None, idx: 0, plays: 0, speed: 1.0, text: String::new(), check: None, score: (0, 0), focus: true,
        };
        if !s.sources.is_empty() {
            s.select(0, sh);
        }
        s
    }

    fn select(&mut self, i: usize, sh: &Shared) {
        self.open = None;
        self.error = None;
        let f = &self.sources[i];
        let list = phrases(data::load_cues(&f.path));
        if list.is_empty() {
            self.error = Some("Los subtítulos de este audio no contienen frases.".into());
            return;
        }
        match Player::open(&f.path) {
            Ok(player) => {
                self.open = Some(Open { source: i, player, list });
                self.goto(sh.progress.dict_pos.get(&f.label).copied().unwrap_or(0));
            }
            Err(e) => self.error = Some(e),
        }
    }

    fn goto(&mut self, i: usize) {
        let Some(o) = &self.open else { return };
        o.player.stop();
        self.idx = i.min(o.list.len() - 1);
        self.plays = 0;
        self.text.clear();
        self.check = None;
        self.focus = true;
    }

    fn play(&mut self) {
        let Some(o) = &self.open else { return };
        let p = &o.list[self.idx];
        o.player.set_speed(self.speed);
        o.player.play((p.from - 150.0).max(0.0), Some(p.to + 250.0));
        self.plays += 1;
        self.focus = true;
    }

    fn verify(&mut self, sh: &mut Shared) {
        let Some(o) = &self.open else { return };
        let c = compare(&o.list[self.idx].text, &self.text);
        for (w, h) in &c.words {
            let heard = matches!(h, Hit::Ok | Hit::Spelling(_));
            self.score.0 += heard as usize;
            self.score.1 += 1;
            let k: String = w.to_lowercase().replace('’', "'").trim_matches(|c: char| !c.is_alphanumeric()).into();
            sh.progress.word(&k, heard);
        }
        sh.progress.dict_pos.insert(self.sources[o.source].label.clone(), (self.idx + 1) % o.list.len());
        self.check = Some(c);
    }

    /// Guarda el resultado de la sesión en el historial.
    pub fn finish(&mut self, sh: &mut Shared) {
        let (ok, n) = std::mem::take(&mut self.score);
        if n > 0 {
            sh.progress.sessions.push(Session { day: today(), mode: "Dictado".into(), area: "Dictado (palabras)".into(), ok, n, score: None, pace: None });
            sh.save_progress();
        }
    }

    /// true = volver al menú.
    pub fn ui(&mut self, ui: &mut Ui, sh: &mut Shared) -> bool {
        let mut back = false;
        egui::Panel::top("d_top").show(ui, |ui| {
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.heading("Dictado");
                if self.score.1 > 0 {
                    ui.label(dim(ui, format!("Captaste {} de {} palabras", self.score.0, self.score.1)));
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    back = ui.button("Volver al menú").clicked();
                });
            });
            ui.add_space(6.0);
        });
        if let Some(o) = &self.open {
            if let Some(e) = o.player.take_error() {
                sh.toast(e, false);
            }
            if !o.player.ended() {
                ui.request_repaint_after(std::time::Duration::from_millis(200));
            }
        }
        let enter = ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Enter));
        let ctrl = ui.input_mut(|i| i.consume_key(egui::Modifiers::CTRL, egui::Key::Space));
        egui::CentralPanel::default().show(ui, |ui| {
            theme::page(ui, "d_main", 820.0, |ui| self.main(ui, sh, enter, ctrl));
        });
        if back {
            self.finish(sh);
        }
        back
    }

    fn main(&mut self, ui: &mut Ui, sh: &mut Shared, enter: bool, ctrl: bool) {
        if self.sources.is_empty() {
            return help(ui);
        }
        let mut pick = None;
        let cur = self.open.as_ref().map(|o| o.source);
        if self.sources.len() > 1 || cur.is_none() {
            egui::ComboBox::from_id_salt("d_src")
                .width(360.0)
                .selected_text(cur.map_or("Elige un audio", |i| &self.sources[i].label))
                .show_ui(ui, |ui| {
                    for (i, f) in self.sources.iter().enumerate() {
                        if ui.selectable_label(Some(i) == cur, &f.label).clicked() {
                            pick = Some(i);
                        }
                    }
                });
        }
        if let Some(i) = pick {
            self.select(i, sh);
        }
        if let Some(e) = &self.error {
            ui.colored_label(pal(ui).err, e);
        }
        let Some(o) = &self.open else { return };
        let total = o.list.len();
        let playing = !o.player.ended() && self.plays > 0;
        let mut go = None;
        ui.horizontal(|ui| {
            ui.label("Frase");
            let mut n = self.idx + 1;
            let r = ui.add(egui::DragValue::new(&mut n).range(1..=total));
            if r.changed() {
                go = Some(n - 1);
            }
            ui.label(format!("de {total}"));
            if ui.button("Al azar").clicked() {
                go = Some(data::rand(total));
            }
            ui.add_space(12.0);
            ui.label("Velocidad");
            for v in [0.75, 0.9, 1.0] {
                ui.selectable_value(&mut self.speed, v, format!("{v}x"));
            }
        });
        ui.add_space(6.0);
        let (mut play, mut check, mut next) = (ctrl, false, false);
        card(ui, |ui| {
            ui.horizontal(|ui| {
                let t = if self.plays == 0 { "Escuchar" } else { "Escuchar otra vez" };
                play |= if self.plays == 0 { theme::primary(ui, t).clicked() } else { ui.button(t).clicked() };
                ui.label(dim(ui, if playing { "Sonando…".into() } else { format!("Reproducciones: {}", self.plays) }));
            });
            ui.add_space(4.0);
            let size = (TextStyle::Body.resolve(ui.style()).size * 1.2).round();
            let r = ui.add_enabled(
                self.check.is_none(),
                egui::TextEdit::multiline(&mut self.text)
                    .font(FontId::proportional(size))
                    .desired_rows(2)
                    .desired_width(f32::INFINITY)
                    .hint_text("Escribe en inglés lo que oyes"),
            );
            if std::mem::take(&mut self.focus) {
                r.request_focus();
            }
            ui.horizontal(|ui| {
                if self.check.is_none() {
                    let t = if self.text.trim().is_empty() { "No lo entendí, ver la frase" } else { "Comprobar" };
                    let can = self.plays > 0;
                    check = ui.add_enabled(can, egui::Button::new(t)).clicked() || (enter && can && !self.text.trim().is_empty());
                } else {
                    next = theme::primary(ui, "Siguiente frase").clicked() || enter;
                }
                ui.label(dim(ui, "Ctrl+Espacio escucha, Enter comprueba y avanza").small());
            });
        });
        if let Some(c) = &self.check {
            ui.add_space(6.0);
            result(ui, c);
        }
        if let Some(i) = go {
            self.goto(i);
        } else if next {
            self.goto((self.idx + 1) % total);
            self.play();
        } else if check {
            if let Some(o) = &self.open {
                o.player.stop();
            }
            self.verify(sh);
        } else if play {
            self.play();
        }
    }
}

fn result(ui: &mut Ui, c: &Check) {
    let p = pal(ui);
    let heard = c.words.iter().filter(|w| matches!(w.1, Hit::Ok | Hit::Spelling(_))).count();
    card(ui, |ui| {
        ui.label(big(ui, format!("Captaste {heard} de {} palabras", c.words.len()), 1.15).color(if heard == c.words.len() { p.ok } else { p.fg }));
        let size = (TextStyle::Body.resolve(ui.style()).size * 1.3).round();
        let mut job = LayoutJob::default();
        job.wrap.max_width = ui.available_width();
        for (w, h) in &c.words {
            let (color, line) = match h {
                Hit::Ok => (p.fg, Stroke::NONE),
                Hit::Spelling(_) => (p.warn, Stroke::new(1.5, p.warn)),
                _ => (p.err, Stroke::new(2.0, p.err)),
            };
            job.append(w, 0.0, TextFormat { font_id: FontId::proportional(size), color, underline: line, line_height: Some(size * 1.6), ..Default::default() });
            job.append(" ", 0.0, TextFormat { font_id: FontId::proportional(size), ..Default::default() });
        }
        ui.label(job);
        let bare = |w: &str| w.trim_matches(|c: char| !c.is_alphanumeric()).to_string();
        let row = |ui: &mut Ui, name: &str, v: Vec<String>, color| {
            if !v.is_empty() {
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(name).color(color));
                    ui.label(v.join(", "));
                });
            }
        };
        let list = |f: &dyn Fn(&Hit) -> Option<String>| -> Vec<String> {
            c.words.iter().filter_map(|(w, h)| f(h).map(|t| if t.is_empty() { bare(w) } else { format!("{} (escribiste “{t}”)", bare(w)) })).collect()
        };
        row(ui, "No captaste:", list(&|h| (*h == Hit::Missing).then(String::new)), p.err);
        row(ui, "Oíste otra cosa:", list(&|h| if let Hit::Wrong(t) = h { Some(t.clone()) } else { None }), p.err);
        row(ui, "Ortografía:", list(&|h| if let Hit::Spelling(t) = h { Some(t.clone()) } else { None }), p.warn);
        row(ui, "Palabras de más:", c.extra.clone(), p.dim);
    });
}

fn help(ui: &mut Ui) {
    card(ui, |ui| {
        ui.label(big(ui, "Faltan los subtítulos", 1.2));
        ui.label("El dictado compara lo que escribes con los subtítulos en inglés del audio. Descárgalos del mismo video de YouTube y ponlos junto al audio con el mismo nombre, por ejemplo 1.mp3 y 1.en.srt.");
        ui.label("Con yt-dlp y ffmpeg instalados, ejecuta esto en la carpeta del audio:");
        let cmd = "yt-dlp --skip-download --write-subs --write-auto-subs --sub-langs en --convert-subs srt -o 1 \"ENLACE_DEL_VIDEO\"";
        ui.label(RichText::new(cmd).monospace());
        if ui.button("Copiar comando").clicked() {
            ui.ctx().copy_text(cmd.into());
        }
        ui.label(dim(ui, "Los tiempos solo coinciden si el audio es el video completo, sin recortes. Los subtítulos automáticos pueden tener errores."));
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bad(r: &str, t: &str) -> Vec<(String, Hit)> {
        compare(r, t).words.into_iter().filter(|w| w.1 != Hit::Ok).collect()
    }

    #[test]
    fn compara() {
        assert!(bad("I can't find my ruler, anywhere.", "i cannot find my ruler anywhere").is_empty());
        assert!(bad("They’re ready at 3.", "they are ready at three").is_empty());
        assert_eq!(bad("She should have been here", "she should been here"), [("have".into(), Hit::Missing)]);
        assert_eq!(bad("The library closes early", "the libary closes early"), [("library".into(), Hit::Spelling("libary".into()))]);
        assert_eq!(bad("a new ship", "a new sheep"), [("ship".into(), Hit::Wrong("sheep".into()))]);
        assert_eq!(bad("have you seen it", "have you been it"), [("seen".into(), Hit::Wrong("been".into()))]);
        assert_eq!(compare("go home", "go back home").extra, ["back"]);
        assert_eq!(bad("go home now", "").len(), 3);
    }

    #[test]
    fn frases_de_youtube() {
        let vtt = "WEBVTT\nKind: captions\n\n00:00:00.000 --> 00:00:02.000 align:start\n \nso<00:00:00.300><c> the</c><c> professor</c>\n\n00:00:02.000 --> 00:00:02.010 align:start\nso the professor\n \n\n00:00:02.010 --> 00:00:04.000 align:start\nso the professor\nexplained the homework\n\n00:00:05.500 --> 00:00:06.000\n[Music]\n\n00:00:08.000 --> 00:00:10.000\n(man) Have you seen it?\n";
        let p = phrases(data::parse_cues(vtt));
        assert_eq!(p.iter().map(|p| p.text.as_str()).collect::<Vec<_>>(), ["so the professor explained the homework", "Have you seen it?"]);
        assert_eq!((p[0].from, p[0].to), (0.0, 4000.0));
    }
}
