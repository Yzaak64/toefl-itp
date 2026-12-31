//! Visor propio de la guía: lee el HTML y muestra un apartado cada vez.
use crate::theme::{self, pal};
use egui::{Color32, FontId, RichText, Stroke, TextStyle, Ui};
use std::path::{Path, PathBuf};

#[derive(Clone, Default)]
struct Span {
    text: String,
    link: Option<String>,
    em: bool,
}
enum Block {
    P(Vec<Span>),
    Li(usize, Vec<Span>),
    Quote(Vec<Span>),
    Table(Vec<Vec<String>>),
}
pub struct Section {
    ids: Vec<String>,
    title: String,
    level: u8,
    blocks: Vec<Block>,
}

pub struct Guide {
    sections: Vec<Section>,
    cur: usize,
    history: Vec<usize>,
    filter: String,
    reveal: bool,
    path: PathBuf,
}

/// Nombres cortos que usaba la versión anterior y no existen en la guía.
fn alias(a: &str) -> &str {
    match a {
        "listening" => "guia-completa-de-comprension-auditiva-del-toefl",
        a => a,
    }
}

fn unescape(s: &str) -> String {
    let mut s = s.replace("&#x27;", "'").replace("&#39;", "'").replace("&quot;", "\"");
    s = s.replace("&lt;", "<").replace("&gt;", ">").replace("&nbsp;", " ").replace("&amp;", "&");
    s = s.replace('ː', ":").replace('ɪ', "i"); // la fuente no tiene estos signos fonéticos
    s.retain(|c| !matches!(c, '\u{fe0f}' | '🧠' | '🗣')); // sin dibujo en la fuente
    s
}

fn attr(tag: &str, name: &str) -> Option<String> {
    let i = tag.find(&format!("{name}=\""))? + name.len() + 2;
    Some(tag[i..i + tag[i..].find('"')?].to_string())
}

fn parse(html: &str) -> Vec<Section> {
    let body = html.find("<body").map_or(html, |i| &html[i..]);
    let mut out: Vec<Section> = vec![Section { ids: vec![], title: String::new(), level: 1, blocks: vec![] }];
    let mut ids: Vec<String> = vec![];
    let mut spans: Vec<Span> = vec![];
    let (mut link, mut em, mut heading) = (None, false, 0u8);
    let mut rows: Vec<Vec<String>> = vec![];
    let mut rest = body;
    let plain = |v: &[Span]| v.iter().map(|s| s.text.as_str()).collect::<String>().trim().to_string();
    while let Some(lt) = rest.find('<') {
        if lt > 0 {
            let text = unescape(&rest[..lt]);
            if !text.trim().is_empty() || !spans.is_empty() {
                spans.push(Span { text, link: link.clone(), em });
            }
        }
        rest = &rest[lt..];
        let Some(gt) = rest.find('>') else { break };
        let tag = &rest[1..gt];
        rest = &rest[gt + 1..];
        let name = tag.split([' ', '/']).find(|s| !s.is_empty()).unwrap_or("");
        let close = tag.starts_with('/');
        match (name, close) {
            ("a", false) => {
                if let Some(id) = attr(tag, "id") {
                    ids.push(id);
                }
                link = attr(tag, "href");
            }
            ("a", true) => link = None,
            ("em", c) => em = !c,
            ("br", _) => spans.push(Span { text: "\n".into(), ..Default::default() }),
            ("h1" | "h2" | "h3", false) => {
                heading = name.as_bytes()[1] - b'0';
                spans.clear();
            }
            ("h1" | "h2" | "h3", true) => {
                let title = plain(&spans);
                spans.clear();
                // "Índice de este apartado" pertenece al apartado que ya está abierto.
                if !title.starts_with("Índice de este") {
                    out.push(Section { ids: std::mem::take(&mut ids), title, level: heading, blocks: vec![] });
                }
            }
            ("p" | "li" | "blockquote" | "td" | "th" | "tr" | "table", false) => {
                spans.clear();
                match name {
                    "table" => rows.clear(),
                    "tr" => rows.push(vec![]),
                    _ => {}
                }
            }
            ("td" | "th", true) => {
                if let Some(r) = rows.last_mut() {
                    r.push(plain(&spans));
                }
                spans.clear();
            }
            ("table", true) => {
                let mut t = std::mem::take(&mut rows);
                t.retain(|r| !r.is_empty());
                out.last_mut().unwrap().blocks.push(Block::Table(t));
            }
            ("p" | "li" | "blockquote", true) => {
                let mut s = std::mem::take(&mut spans);
                if plain(&s).is_empty() {
                    continue;
                }
                let b = match name {
                    "li" => Block::Li(0, s),
                    "blockquote" => Block::Quote(s),
                    _ => {
                        // El índice trae subniveles como "    - enlace".
                        let first = s[0].text.clone();
                        let t = first.trim_start();
                        let depth = (first.len() - t.len()) / 2;
                        if let (true, Some(r)) = (depth > 0, t.strip_prefix("- ")) {
                            s[0].text = r.to_string();
                            s.retain(|x| !x.text.is_empty());
                            Block::Li(depth, s)
                        } else {
                            Block::P(s)
                        }
                    }
                };
                out.last_mut().unwrap().blocks.push(b);
            }
            _ => {}
        }
        if !ids.is_empty() && !rest.trim_start().starts_with("<h") && !rest.trim_start().starts_with("<a id") && !rest.starts_with("</a>") {
            let l = out.last_mut().unwrap();
            l.ids.append(&mut ids);
        }
    }
    out.retain(|s| !s.title.is_empty());
    out
}

impl Guide {
    pub fn open(path: &Path) -> Result<Self, String> {
        let t = std::fs::read_to_string(path).map_err(|e| format!("No se pudo abrir la guía: {e}"))?;
        let sections = parse(&t);
        if sections.is_empty() {
            return Err("La guía no tiene apartados.".into());
        }
        Ok(Self { cur: 1.min(sections.len() - 1), sections, history: vec![], filter: String::new(), reveal: true, path: path.into() })
    }

    fn find(&self, a: &str) -> Option<usize> {
        let by = |f: &dyn Fn(&str) -> bool| self.sections.iter().position(|s| s.ids.iter().any(|i| f(i)));
        // Los apéndices se enlazan como "apendice-a-sonidos-similares" pero su ancla es "apendice-a".
        if let Some(pre) = a.strip_suffix('*') {
            return by(&|i| i.starts_with(pre));
        }
        by(&|i| i == a)
            .or_else(|| by(&|i| a.strip_prefix(i).is_some_and(|r| r.starts_with('-'))))
            .or_else(|| (a == "indice-general").then_some(1))
    }

    pub fn goto(&mut self, anchor: &str) -> bool {
        let a = alias(anchor.trim_start_matches('#'));
        match self.find(a) {
            Some(i) => {
                if i != self.cur {
                    self.history.push(self.cur);
                }
                self.cur = i;
                self.reveal = true;
                true
            }
            None => false,
        }
    }

    /// true = cerrar.
    pub fn ui(&mut self, ui: &mut Ui) -> bool {
        let mut close = ui.input(|i| i.key_pressed(egui::Key::Escape));
        let mut to: Option<usize> = None;
        let mut jump: Option<String> = None;
        egui::Panel::top("g_top").show(ui, |ui| {
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if ui.button("Cerrar guía").clicked() {
                    close = true;
                }
                if ui.add_enabled(!self.history.is_empty(), egui::Button::new("Atrás")).clicked() {
                    self.cur = self.history.pop().unwrap_or(0);
                    self.reveal = true;
                }
                ui.heading("Guía del TOEFL");
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("Abrir en el navegador").clicked() {
                        let _ = open::that_detached(&self.path);
                    }
                });
            });
            ui.add_space(6.0);
        });
        egui::Panel::left("g_nav").default_size(330.0).resizable(true).show(ui, |ui| {
            ui.add_space(8.0);
            ui.add(egui::TextEdit::singleline(&mut self.filter).hint_text("Buscar apartado o palabra").desired_width(f32::INFINITY));
            let f = self.filter.trim().to_lowercase();
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                for (i, s) in self.sections.iter().enumerate() {
                    if !f.is_empty() && !s.matches(&f) {
                        continue;
                    }
                    ui.horizontal(|ui| {
                        ui.add_space((s.level.saturating_sub(1)) as f32 * 10.0);
                        let t = RichText::new(&s.title).small();
                        let b = egui::Button::selectable(i == self.cur, if s.level < 3 { t.color(pal(ui).fg) } else { t.color(pal(ui).dim) }).wrap();
                        let r = ui.with_layout(egui::Layout::top_down_justified(egui::Align::Min), |ui| ui.add(b)).inner;
                        if i == self.cur && self.reveal {
                            r.scroll_to_me(Some(egui::Align::Center));
                            self.reveal = false;
                        }
                        if r.clicked() {
                            to = Some(i);
                        }
                    });
                }
            });
        });
        egui::CentralPanel::default().show(ui, |ui| {
            theme::page(ui, ("guide", self.cur), 860.0, |ui| {
                let s = &self.sections[self.cur];
                ui.label(theme::big(ui, &s.title, if s.level < 3 { 1.7 } else { 1.4 }));
                ui.add_space(6.0);
                for (n, b) in s.blocks.iter().enumerate() {
                    ui.push_id(n, |ui| match b {
                        Block::P(s) => spans(ui, s, &mut jump),
                        Block::Quote(s) => {
                            ui.indent("q", |ui| spans(ui, s, &mut jump));
                        }
                        Block::Li(d, s) => {
                            ui.horizontal_top(|ui| {
                                ui.add_space(8.0 + *d as f32 * 18.0);
                                ui.label("•");
                                ui.vertical(|ui| spans(ui, s, &mut jump));
                            });
                        }
                        Block::Table(r) => table(ui, r),
                    });
                }
                ui.add_space(16.0);
                ui.horizontal(|ui| {
                    if self.cur > 0 && ui.button("Anterior").clicked() {
                        to = Some(self.cur - 1);
                    }
                    if self.cur + 1 < self.sections.len() && ui.button("Siguiente").clicked() {
                        to = Some(self.cur + 1);
                    }
                });
            });
        });
        if let Some(i) = to {
            self.history.push(self.cur);
            self.cur = i;
        }
        if let Some(j) = jump {
            if j.starts_with('#') {
                self.goto(&j);
            } else {
                ui.ctx().open_url(egui::OpenUrl::new_tab(j));
            }
        }
        close
    }
}

impl Section {
    fn matches(&self, f: &str) -> bool {
        let has = |s: &str| s.to_lowercase().contains(f);
        has(&self.title)
            || self.blocks.iter().any(|b| match b {
                Block::P(s) | Block::Li(_, s) | Block::Quote(s) => s.iter().any(|x| x.link.is_none() && has(&x.text)),
                Block::Table(r) => r.iter().flatten().any(|c| has(c)),
            })
    }
}

fn spans(ui: &mut Ui, s: &[Span], jump: &mut Option<String>) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        for x in s {
            match &x.link {
                Some(l) => {
                    if ui.link(&x.text).clicked() {
                        *jump = Some(l.clone());
                    }
                }
                None => {
                    let t = RichText::new(&x.text);
                    ui.label(if x.em { t.italics() } else { t });
                }
            }
        }
    });
}

fn table(ui: &mut Ui, rows: &[Vec<String>]) {
    let cols = rows.iter().map(Vec::len).max().unwrap_or(0);
    if cols == 0 {
        return;
    }
    let p = pal(ui);
    let font = TextStyle::Body.resolve(ui.style());
    let font = FontId::new(font.size * 0.95, font.family);
    let total = ui.available_width() - 2.0;
    // Ancho de cada columna según la cantidad de texto, con un mínimo razonable.
    let mut w: Vec<f32> = (0..cols)
        .map(|c| rows.iter().filter_map(|r| r.get(c)).map(|t| t.chars().count()).max().unwrap_or(1).clamp(10, 60) as f32)
        .collect();
    let sum: f32 = w.iter().sum();
    w.iter_mut().for_each(|x| *x = *x / sum * total);
    ui.add_space(4.0);
    ui.spacing_mut().item_spacing.y = 0.0;
    for (n, r) in rows.iter().enumerate() {
        let g: Vec<_> = r
            .iter()
            .zip(&w)
            .map(|(t, w)| ui.painter().layout(t.clone(), font.clone(), p.fg, w - 16.0))
            .collect();
        let h = g.iter().map(|g| g.size().y).fold(0.0, f32::max) + 12.0;
        let (rect, _) = ui.allocate_exact_size(egui::vec2(total, h), egui::Sense::hover());
        if !ui.is_rect_visible(rect) {
            continue;
        }
        let bg = if n == 0 { p.soft } else { p.card };
        ui.painter().rect(rect, 0.0, bg, Stroke::new(1.0, p.line), egui::StrokeKind::Inside);
        let mut x = rect.left();
        for (g, w) in g.into_iter().zip(&w) {
            ui.painter().vline(x, rect.y_range(), Stroke::new(1.0, p.line));
            ui.painter().galley(egui::pos2(x + 8.0, rect.top() + 6.0), g, Color32::WHITE);
            x += w;
        }
    }
    ui.add_space(12.0);
}


#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn anclas_de_las_preguntas_existen() {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        // La guía no se publica en el repositorio; sin ella no hay nada que comprobar.
        if !root.join(crate::data::GUIDE_FILE).is_file() {
            return;
        }
        let mut g = Guide::open(&root.join(crate::data::GUIDE_FILE)).unwrap();
        println!("{} apartados", g.sections.len());
        let mut n = 0;
        for f in crate::data::list(&root.join("Data"), true, &["json"]) {
            let t = std::fs::read_to_string(f.path).unwrap();
            for a in t.split("\"ancla_html\": \"").skip(1) {
                let a = &a[..a.find('"').unwrap()];
                if a.starts_with('#') && a.len() > 1 && !a.contains(['<', ' ', '[', '{']) {
                    n += 1;
                    assert!(g.goto(a), "{a}");
                    assert!(!g.sections[g.cur].blocks.is_empty(), "vacío: {a}");
                }
            }
        }
        assert!(n > 100, "{n}");
        assert!((27..=53).all(|n| g.find(&format!("habilidad-{n}-*")).is_some()));
        assert!(g.goto("#listening"));
        assert!(g.goto("#parte-22-examen-de-ingles-escrito-twe"));
        assert!(g.sections[1].title.contains("ndice general"), "{}", g.sections[1].title);
        for s in &g.sections {
            for b in &s.blocks {
                if let Block::P(s) | Block::Li(_, s) = b {
                    for l in s.iter().filter_map(|x| x.link.as_ref()).filter(|l| l.starts_with('#')) {
                        assert!(g.find(&l[1..]).is_some(), "enlace roto {l}");
                    }
                }
            }
        }
    }

    #[test]
    fn simbolos_visibles() {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        // La guía no se publica en el repositorio; sin ella no hay nada que comprobar.
        if !root.join(crate::data::GUIDE_FILE).is_file() {
            return;
        }
        let mut chars: std::collections::BTreeSet<char> = unescape(&std::fs::read_to_string(root.join(crate::data::GUIDE_FILE)).unwrap()).chars().collect();
        for f in crate::data::list(&root.join("Data"), true, &["json"]) {
            let v: serde_json::Value = crate::data::read_json(&f.path).unwrap();
            let mut v = v;
            if let Some(o) = v.as_object_mut() { o.remove("_instrucciones"); }
            chars.extend(v.to_string().chars());
        }
        let ctx = egui::Context::default();
        theme::fonts(&ctx);
        let mut missing = vec![];
        let out = ctx.run_ui(Default::default(), |ui| {
            let id = FontId::proportional(14.0);
            missing = ui.ctx().fonts_mut(|f| chars.iter().copied().filter(|c| !c.is_control() && *c != '\u{fe0f}' && !f.has_glyph(&id, *c)).collect());
        });
        std::mem::forget(out);
        assert!(missing.is_empty(), "sin dibujo: {missing:?}");
    }
}
