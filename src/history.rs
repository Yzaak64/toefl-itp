//! Repaso de errores e historial.
use crate::app::Shared;
use crate::progress::{SESSION, STEPS, SkillStat, Trend, date, today};
use crate::theme::{self, big, card, dim, pal};
use egui::{Align2, FontId, Rect, Sense, Stroke, Ui, vec2};
use std::collections::BTreeMap;

pub enum Act {
    None,
    Back,
    /// true = adelantar tarjetas que aún no tocan.
    Review(bool),
    Train,
}

fn top(ui: &mut Ui, title: &str) -> Act {
    let mut act = Act::None;
    egui::Panel::top("h_top").show(ui, |ui| {
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.heading(title);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("Volver al menú").clicked() {
                    act = Act::Back;
                }
            });
        });
        ui.add_space(6.0);
    });
    act
}

pub fn review(ui: &mut Ui, sh: &mut Shared) -> Act {
    let mut anchor = None;
    let mut act = top(ui, "Repaso de errores");
    let p = &sh.progress;
    let day = today();
    egui::CentralPanel::default().show(ui, |ui| {
        theme::page(ui, "review", 760.0, |ui| {
            let due = p.due(day);
            card(ui, |ui| {
                if p.cards.is_empty() {
                    ui.label(big(ui, "No tienes errores pendientes", 1.3));
                    ui.label("Cuando falles una pregunta en el examen, el simulacro o la práctica, aparecerá aquí al día siguiente.");
                    return;
                }
                let t = match due {
                    0 => "Hoy no toca repasar".to_string(),
                    1 => "Hoy toca repasar 1 pregunta".into(),
                    n => format!("Hoy toca repasar {n} preguntas"),
                };
                ui.label(big(ui, t, 1.3));
                ui.horizontal(|ui| {
                    if due > 0 {
                        let t = if due > SESSION { format!("Repasar {SESSION} ahora") } else { "Repasar ahora".into() };
                        if theme::primary(ui, &t).clicked() {
                            act = Act::Review(false);
                        }
                    } else if ui.button("Practicar sin esperar").clicked() {
                        act = Act::Review(true);
                    }
                });
                if due == 0 {
                    ui.label(dim(ui, "Si aciertas antes de tiempo, la fecha no cambia; si fallas, vuelve a mañana.").small());
                }
            });
            ui.add_space(6.0);
            if !p.cards.is_empty() {
                card(ui, |ui| {
                    ui.label(big(ui, "Próximos días", 1.15));
                    let mut days: BTreeMap<i32, usize> = BTreeMap::new();
                    for c in p.cards.iter().filter(|c| c.due > day) {
                        *days.entry(c.due).or_default() += 1;
                    }
                    if days.is_empty() {
                        ui.label("Nada programado.");
                    }
                    egui::Grid::new("days").num_columns(2).spacing([28.0, 6.0]).show(ui, |ui| {
                        for (d, n) in days {
                            ui.label(if d == day + 1 { "Mañana".into() } else { date(d) });
                            ui.label(if n == 1 { "1 pregunta".into() } else { format!("{n} preguntas") });
                            ui.end_row();
                        }
                    });
                });
                ui.add_space(6.0);
                card(ui, |ui| {
                    ui.label(big(ui, "Por sección", 1.15));
                    let mut areas: BTreeMap<&str, usize> = BTreeMap::new();
                    for c in &p.cards {
                        *areas.entry(&c.area).or_default() += 1;
                    }
                    egui::Grid::new("areas").num_columns(2).spacing([28.0, 6.0]).show(ui, |ui| {
                        for (a, n) in areas {
                            ui.label(a);
                            ui.label(n.to_string());
                            ui.end_row();
                        }
                    });
                });
                ui.add_space(6.0);
            }
            if !p.cards.is_empty() {
                card(ui, |ui| errors(ui, p, &mut anchor));
                ui.add_space(6.0);
            }
            ui.label(dim(ui, format!(
                "Cada fallo vuelve a los {}, {} y {} días. Tras los tres aciertos se da por aprendido. Aprendidas: {}.",
                STEPS[0], STEPS[1], STEPS[2], p.learned
            )));
        });
    });
    if let Some(a) = anchor {
        sh.open_guide(&a);
    }
    act
}

/// Errores pendientes agrupados por tema, del más fallado al menos.
fn errors(ui: &mut Ui, p: &crate::progress::Progress, anchor: &mut Option<String>) {
    ui.label(big(ui, "Qué tienes que repasar", 1.15));
    ui.label(dim(ui, "Al abrir un tema se ven las respuestas.").small());
    let mut by: BTreeMap<String, Vec<&crate::progress::Card>> = BTreeMap::new();
    for c in &p.cards {
        let t = c.skill.as_ref().map_or("Sin tema asignado".into(), |s| s.titulo.clone());
        by.entry(format!("{}: {t}", c.area)).or_default().push(c);
    }
    let mut v: Vec<_> = by.into_iter().collect();
    v.sort_by_key(|x| std::cmp::Reverse(x.1.len()));
    for (t, cards) in v {
        egui::CollapsingHeader::new(format!("{t} ({})", cards.len())).id_salt(&t).show(ui, |ui| {
            if let Some(s) = cards[0].skill.as_ref().filter(|s| !s.ancla_html.is_empty()) {
                if ui.link("Estudiar en la guía").clicked() {
                    *anchor = Some(s.ancla_html.clone());
                }
            }
            for c in cards {
                ui.add_space(4.0);
                ui.label(&c.q.question);
                let i = crate::data::letter_index(&c.q.answer);
                if let Some(o) = i.and_then(|i| c.q.options.get(i)) {
                    ui.colored_label(pal(ui).ok, format!("Correcta: {}", crate::data::strip_letter(o)));
                }
                if !c.q.explicacion_respuesta.is_empty() {
                    ui.label(dim(ui, crate::data::strip_tags(&c.q.explicacion_respuesta)));
                }
                ui.separator();
            }
        });
    }
}

pub fn history(ui: &mut Ui, sh: &mut Shared) -> Act {
    let mut act = top(ui, "Historial");
    let mut anchor = None;
    let p = &sh.progress;
    egui::CentralPanel::default().show(ui, |ui| {
        theme::page(ui, "history", 900.0, |ui| {
            if p.sessions.is_empty() && p.skills.is_empty() {
                card(ui, |ui| {
                    ui.label(big(ui, "Todavía no hay resultados", 1.3));
                    ui.label("Haz un examen o una práctica y aquí verás tus puntos débiles y tu avance.");
                });
                return;
            }
            let mut skills: Vec<(&String, &SkillStat)> = p.skills.iter().collect();
            skills.sort_by(|a, b| a.1.recent().total_cmp(&b.1.recent()).then(b.1.n.cmp(&a.1.n)));
            let weak: Vec<_> = skills.iter().filter(|s| s.1.recent() < 0.8).take(8).copied().collect();
            card(ui, |ui| {
                ui.label(big(ui, "Tus puntos débiles", 1.2));
                if skills.is_empty() {
                    ui.label("Haz Estructura, Gramática o Lectura en modo práctica: esas preguntas indican su habilidad.");
                } else if weak.is_empty() {
                    ui.label("Ninguno: aciertas al menos el 80% en todas las habilidades que has practicado.");
                } else {
                    skill_rows(ui, &weak, &mut anchor);
                    if theme::primary(ui, "Entrenar 10 preguntas").clicked() {
                        act = Act::Train;
                    }
                    ui.label(dim(ui, "Ordenado por los últimos 10 intentos. Un cuadro lleno es un acierto; uno vacío, un fallo.").small());
                }
            });
            ui.add_space(6.0);
            if !p.traps.is_empty() {
                card(ui, |ui| {
                    ui.label(big(ui, "Trampas de Listening en las que caes", 1.2));
                    let mut v: Vec<_> = p.traps.iter().collect();
                    v.sort_by_key(|x| std::cmp::Reverse(*x.1));
                    for (c, n) in v {
                        let (name, tip) = crate::traps::info(c);
                        ui.label(format!("{name}: {n}"));
                        ui.label(dim(ui, tip).small());
                    }
                });
                ui.add_space(6.0);
            }
            if !p.words.is_empty() {
                card(ui, |ui| {
                    ui.label(big(ui, "Palabras que más se te escapan en el dictado", 1.2));
                    let mut w: Vec<_> = p.words.iter().collect();
                    w.sort_by(|a, b| b.1.0.cmp(&a.1.0).then(a.0.cmp(b.0)));
                    ui.label(w.iter().take(20).map(|(w, n)| format!("{w} ({})", n.0)).collect::<Vec<_>>().join(", "));
                });
                ui.add_space(6.0);
            }
            card(ui, |ui| {
                ui.label(big(ui, "Avance por sección", 1.2));
                let scores: Vec<(i32, f32, String)> = p
                    .sessions
                    .iter()
                    .filter_map(|s| s.score.map(|v| (s.day, (v as f32 - 310.0) / 367.0, v.to_string())))
                    .collect();
                if !scores.is_empty() {
                    chart(ui, "Puntaje del simulacro", &scores);
                }
                let mut areas: BTreeMap<&str, Vec<(i32, f32, String)>> = BTreeMap::new();
                for s in p.sessions.iter().filter(|s| s.score.is_none() && s.n > 0) {
                    let f = s.ok as f32 / s.n as f32;
                    areas.entry(&s.area).or_default().push((s.day, f, format!("{:.0}%", f * 100.0)));
                }
                for (a, v) in areas {
                    chart(ui, a, &v);
                }
            });
            ui.add_space(6.0);
            let slow: Vec<(i32, f32, String)> = p
                .sessions
                .iter()
                .filter(|s| ["Structure", "Structure Fill", "Structure Error", "Estructura", "Gramática"].contains(&s.area.as_str()))
                .filter_map(|s| s.pace.map(|v| (s.day, v / 75.0, format!("{v:.0} s"))))
                .collect();
            let read: Vec<(i32, f32, String)> = p
                .sessions
                .iter()
                .filter(|s| ["Reading", "Lectura"].contains(&s.area.as_str()))
                .filter_map(|s| s.pace.map(|v| (s.day, v / 132.0, format!("{v:.0} s"))))
                .collect();
            if !slow.is_empty() || !read.is_empty() {
                card(ui, |ui| {
                    ui.label(big(ui, "Ritmo: segundos por pregunta", 1.2));
                    if !slow.is_empty() {
                        chart(ui, "Structure (meta: 37 s o menos)", &slow);
                    }
                    if !read.is_empty() {
                        chart(ui, "Reading (meta: 66 s o menos)", &read);
                    }
                });
                ui.add_space(6.0);
            }
            if skills.len() > weak.len() {
                card(ui, |ui| {
                    egui::CollapsingHeader::new(format!("Todas las habilidades ({})", skills.len())).show(ui, |ui| {
                        let mut all: Vec<_> = p.skills.iter().collect();
                        all.sort_by_key(|s| s.0);
                        skill_rows(ui, &all, &mut anchor);
                    });
                });
            }
        });
    });
    if let Some(a) = anchor {
        sh.open_guide(&a);
    }
    act
}

fn skill_rows(ui: &mut Ui, rows: &[(&String, &SkillStat)], anchor: &mut Option<String>) {
    let p = pal(ui);
    let size = theme_size(ui);
    for (k, s) in rows {
        let (area, num) = k.split_once('|').unwrap_or((k, ""));
        ui.horizontal(|ui| {
            let side = size * 21.0;
            let w = (ui.available_width() - side).max(160.0);
            ui.allocate_ui_with_layout(vec2(w, 0.0), egui::Layout::top_down(egui::Align::Min), |ui| {
                ui.set_width(w);
                if ui.add(egui::Link::new(s.titulo.trim())).on_hover_text("Abrir en la guía").clicked() {
                    *anchor = Some(s.ancla.clone());
                }
                ui.label(dim(ui, format!("{area}, habilidad {}", num.trim_start_matches('0'))).small());
            });
            let last = &s.last[s.last.len().saturating_sub(10)..];
            let (r, _) = ui.allocate_exact_size(vec2(130.0, 14.0), Sense::hover());
            for (i, ok) in last.iter().enumerate() {
                let q = Rect::from_min_size(r.min + vec2(i as f32 * 13.0, 2.0), vec2(10.0, 10.0));
                if *ok {
                    ui.painter().rect_filled(q, 2.0, p.ok);
                } else {
                    ui.painter().rect_stroke(q, 2.0, Stroke::new(1.5, p.err), egui::StrokeKind::Inside);
                }
            }
            ui.label(format!("{} de {}", last.iter().filter(|x| **x).count(), last.len()));
            let (t, c) = match s.trend() {
                Trend::Few => ("Pocos datos", p.dim),
                Trend::Up => ("Mejora", p.ok),
                Trend::Same => ("Estable", p.fg),
                Trend::Down => ("Baja", p.err),
            };
            ui.colored_label(c, t);
        });
    }
}

fn theme_size(ui: &Ui) -> f32 {
    egui::TextStyle::Body.resolve(ui.style()).size
}

/// Barras de las últimas sesiones; altura = proporción de 0 a 1.
fn chart(ui: &mut Ui, name: &str, v: &[(i32, f32, String)]) {
    let p = pal(ui);
    let size = theme_size(ui);
    ui.add_space(4.0);
    ui.label(name);
    let step = size * 3.2;
    let fit = ((ui.available_width() / step) as usize).max(1);
    let v = &v[v.len().saturating_sub(fit)..];
    let h = 60.0;
    let small = FontId::proportional((size * 0.8).round());
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), h + size * 2.4), Sense::hover());
    let base = r.top() + size * 1.2 + h;
    ui.painter().hline(r.x_range(), base, Stroke::new(1.0, p.line));
    for (i, (d, f, t)) in v.iter().enumerate() {
        let x = r.left() + (i as f32 + 0.5) * step;
        let bh = (f.clamp(0.0, 1.0) * h).max(2.0);
        ui.painter().rect_filled(Rect::from_min_max(egui::pos2(x - size * 0.8, base - bh), egui::pos2(x + size * 0.8, base)), 2.0, p.accent);
        ui.painter().text(egui::pos2(x, base - bh - 2.0), Align2::CENTER_BOTTOM, t, small.clone(), p.fg);
        ui.painter().text(egui::pos2(x, base + 3.0), Align2::CENTER_TOP, date(*d), small.clone(), p.dim);
    }
}
