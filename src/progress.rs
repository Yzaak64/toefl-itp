//! Progreso guardado: tarjetas de repaso (1, 3 y 7 días), historial y palabras difíciles.
//! Vive en la carpeta de configuración, así se conserva al actualizar el programa.
use crate::data::{self, Question, Skill, letter_index};
use crate::quiz::Item;
use crate::report::Rec;
use crate::run::RunMode;
use chrono::Datelike;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

/// Días de espera antes de cada repaso.
pub const STEPS: [i32; 3] = [1, 3, 7];
/// Tarjetas por sesión: suficiente para avanzar sin agotarse.
pub const SESSION: usize = 30;
const KEEP: usize = 60;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct AudioRef {
    /// Relativa a la carpeta del programa.
    pub path: String,
    pub from: f64,
    pub to: f64,
}

#[derive(Serialize, Deserialize, Clone)]
pub struct Card {
    pub key: String,
    pub area: String,
    pub q: Question,
    #[serde(default)]
    pub passage: Option<String>,
    #[serde(default)]
    pub audio: Option<AudioRef>,
    #[serde(default)]
    pub skill: Option<Skill>,
    pub stage: usize,
    pub due: i32,
    pub fails: u32,
}

#[derive(Serialize, Deserialize, Clone)]
pub struct Session {
    pub day: i32,
    pub mode: String,
    pub area: String,
    pub ok: usize,
    pub n: usize,
    #[serde(default)]
    pub score: Option<u32>,
    /// Segundos por pregunta.
    #[serde(default)]
    pub pace: Option<f32>,
}

#[derive(Serialize, Deserialize, Clone, Default)]
#[serde(default)]
pub struct SkillStat {
    pub titulo: String,
    pub ancla: String,
    pub ok: u32,
    pub n: u32,
    /// Últimos intentos, del más antiguo al más reciente.
    pub last: Vec<bool>,
}

#[derive(PartialEq, Debug, Clone, Copy)]
pub enum Trend {
    Few,
    Up,
    Same,
    Down,
}

impl SkillStat {
    pub fn recent(&self) -> f32 {
        let l = &self.last[self.last.len().saturating_sub(10)..];
        l.iter().filter(|x| **x).count() as f32 / l.len().max(1) as f32
    }
    /// Compara los últimos intentos (hasta 5) con los anteriores (hasta 5).
    pub fn trend(&self) -> Trend {
        let n = self.last.len();
        if n < 6 {
            return Trend::Few;
        }
        let k = (n / 2).min(5);
        let f = |s: &[bool]| s.iter().filter(|x| **x).count() as f32 / s.len() as f32;
        let d = f(&self.last[n - k..]) - f(&self.last[n - 2 * k..n - k]);
        if d >= 0.2 { Trend::Up } else if d <= -0.2 { Trend::Down } else { Trend::Same }
    }
}

#[derive(Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Progress {
    pub cards: Vec<Card>,
    pub learned: u32,
    pub sessions: Vec<Session>,
    /// "Área|número" → resultados.
    pub skills: BTreeMap<String, SkillStat>,
    /// Dictado: palabra → (veces que faltó, aciertos seguidos desde entonces).
    pub words: BTreeMap<String, (u32, u32)>,
    pub dict_pos: HashMap<String, usize>,
    /// Trampas de Listening en las que se cayó.
    pub traps: BTreeMap<String, u32>,
    /// Pregunta → último día que salió.
    pub seen: HashMap<String, i32>,
    /// Archivos de examen ya usados.
    pub used: HashMap<String, u32>,
    #[serde(skip)]
    pub warning: Option<String>,
    #[serde(skip)]
    path: Option<PathBuf>,
}

pub fn today() -> i32 {
    chrono::Local::now().date_naive().num_days_from_ce()
}
pub fn date(day: i32) -> String {
    chrono::NaiveDate::from_num_days_from_ce_opt(day).map_or(String::new(), |d| format!("{:02}/{:02}", d.day(), d.month()))
}

fn norm(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase()
}

pub fn sentence_key(text: &str) -> String {
    format!("regla|{text}")
}

pub fn skill_key(area: &str, n: &str) -> String {
    format!("{area}|{n:0>2}")
}

/// La misma pregunta aparece en varios archivos con las opciones en otro orden.
pub fn key(q: &Question, passage: Option<&str>, audio: Option<&AudioRef>) -> String {
    let ans = letter_index(&q.answer).and_then(|i| q.options.get(i)).map(|o| data::strip_letter(o)).unwrap_or("");
    let p: String = passage.unwrap_or("").chars().take(80).collect();
    let a = audio.map(|a| format!("{}@{}", a.path.rsplit(['/', '\\']).next().unwrap_or(""), a.from as i64)).unwrap_or_default();
    let t = norm(&format!("{p}|{a}|{}|{ans}", q.question));
    // FNV-1a: clave corta y estable entre versiones.
    let h = t.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ b as u64).wrapping_mul(0x0100_0000_01b3));
    format!("{h:016x}")
}

impl Progress {
    pub fn load() -> Self {
        match data::config_dir() {
            Some(d) => Self::load_from(d.join("progreso.json")),
            None => Self { warning: Some("No hay carpeta de configuración: el progreso no se guardará.".into()), ..Default::default() },
        }
    }

    fn load_from(p: PathBuf) -> Self {
        let mut s = Self::default();
        if p.exists() {
            match data::read_json::<Self>(&p) {
                Ok(v) => {
                    s = v;
                    // La versión 1.1 guardaba la clave completa en vez de la corta.
                    for c in &mut s.cards {
                        c.key = key(&c.q, c.passage.as_deref(), c.audio.as_ref());
                    }
                }
                Err(e) => {
                    // Nunca se pisa un archivo que no se pudo leer.
                    let bak = p.with_file_name(format!("progreso-danado-{}.json", chrono::Local::now().format("%Y%m%d-%H%M%S")));
                    if std::fs::rename(&p, &bak).is_err() {
                        s.warning = Some(format!("{e}. El progreso nuevo no se guardará."));
                        return s;
                    }
                    s.warning = Some(format!("{e}. Se guardó una copia y se empieza de cero."));
                }
            }
        }
        s.path = Some(p);
        s
    }

    pub fn save(&self) -> Result<(), String> {
        let Some(p) = &self.path else { return Ok(()) };
        let go = || -> std::io::Result<()> {
            if let Some(d) = p.parent() {
                std::fs::create_dir_all(d)?;
            }
            // Se escribe aparte y se renombra: un corte de luz no deja el archivo a medias.
            let tmp = p.with_extension("tmp");
            std::fs::write(&tmp, serde_json::to_string(self)?)?;
            std::fs::rename(tmp, p)
        };
        go().map_err(|e| format!("No se pudo guardar el progreso: {e}"))
    }

    pub fn due(&self, day: i32) -> usize {
        self.cards.iter().filter(|c| c.due <= day).count()
    }

    /// Las tarjetas de la sesión. `early` incluye las que aún no tocan.
    pub fn review_items(&self, day: i32, early: bool, root: &Path) -> (Vec<Item>, usize) {
        let mut v: Vec<&Card> = self.cards.iter().filter(|c| early || c.due <= day).collect();
        v.sort_by_key(|c| c.due);
        let before = v.len();
        v.retain(|c| c.audio.as_ref().is_none_or(|a| root.join(&a.path).is_file()));
        let missing = before - v.len();
        v.truncate(SESSION);
        let mut items: Vec<Item> = v
            .into_iter()
            .map(|c| {
                let mut q = c.q.clone();
                q.skill.clear();
                let segs = if c.passage.is_none() && !data::has_letters(&q.options) { data::split_error(&mut q) } else { None };
                if segs.is_none() && q.options.len() > 2 {
                    data::mix(&mut q); // para recordar la respuesta y no la letra
                }
                Item {
                    q, segs, passage: c.passage.as_deref().map(Into::into), skill: c.skill.clone(),
                    audio: c.audio.clone(), card: Some((c.key.clone(), c.area.clone())),
                }
            })
            .collect();
        data::shuffle(&mut items);
        (items, missing)
    }

    /// Registra una sección. `complete` = false si se cerró el programa a la mitad.
    pub fn record(&mut self, mode: RunMode, area: &str, recs: &[Rec], complete: bool, day: i32) {
        for r in recs.iter().filter(|r| r.seen) {
            let own = r.skills.first().map(|s| s.area.as_str()).filter(|a| mode == RunMode::Train && !a.is_empty());
            let area = r.card.as_ref().map_or(own.unwrap_or(area), |c| c.1.as_str());
            self.seen.insert(key(&r.q, r.passage.as_deref(), r.audio.as_ref()), day);
            if let Some(s) = &r.sentence {
                self.seen.insert(sentence_key(s), day);
            }
            if let Some(t) = &r.trap {
                *self.traps.entry(t.clone()).or_default() += 1;
            }
            self.skill(area, r);
            self.card(area, r, day);
        }
        if complete && !recs.is_empty() {
            self.sessions.push(Session {
                day, mode: mode.name().into(), area: area.into(),
                ok: recs.iter().filter(|r| r.ok).count(), n: recs.len(), score: None,
                pace: crate::report::pace(recs).map(|p| p.0),
            });
        }
    }

    fn skill(&mut self, area: &str, r: &Rec) {
        // Con varias habilidades a la vez no se sabe cuál falló.
        let [s] = r.skills.as_slice() else { return };
        let area = if !s.area.is_empty() { &s.area } else if area == "Reglas gramaticales" { "Gramática" } else { area };
        let e = self.skills.entry(skill_key(area, &s.skill)).or_default();
        if e.titulo.is_empty() || e.titulo.starts_with("Habilidad ") {
            e.titulo = s.titulo.clone();
            e.ancla = s.ancla_html.clone();
        }
        e.n += 1;
        e.ok += r.ok as u32;
        e.last.push(r.ok);
        let cut = e.last.len().saturating_sub(KEEP);
        e.last.drain(..cut);
    }

    fn card(&mut self, area: &str, r: &Rec, day: i32) {
        let k = r.card.as_ref().map_or_else(|| key(&r.q, r.passage.as_deref(), r.audio.as_ref()), |c| c.0.clone());
        let at = self.cards.iter().position(|c| c.key == k);
        match (at, r.ok) {
            (Some(i), false) => {
                let c = &mut self.cards[i];
                c.stage = 0;
                c.due = day + STEPS[0];
                c.fails += 1;
            }
            // Solo avanza si ya tocaba repasarla: acertar antes de tiempo no demuestra memoria.
            (Some(i), true) if r.card.is_some() && self.cards[i].due <= day => {
                let c = &mut self.cards[i];
                c.stage += 1;
                match STEPS.get(c.stage) {
                    Some(d) => c.due = day + d,
                    None => {
                        self.cards.remove(i);
                        self.learned += 1;
                    }
                }
            }
            (None, false) if !r.q.options.is_empty() => self.cards.push(Card {
                key: k, area: area.into(), q: r.q.clone(), passage: r.passage.as_deref().map(Into::into),
                audio: r.audio.clone(), skill: r.skills.first().cloned(), stage: 0, due: day + STEPS[0], fails: 1,
            }),
            _ => {}
        }
    }

    pub fn word(&mut self, w: &str, ok: bool) {
        if ok {
            if let Some(e) = self.words.get_mut(w) {
                e.1 += 1;
                if e.1 >= 3 {
                    self.words.remove(w); // tres aciertos seguidos: ya no es difícil
                }
            }
        } else {
            let e = self.words.entry(w.into()).or_default();
            *e = (e.0 + 1, 0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rec(ok: bool, card: Option<(String, String)>) -> Rec {
        Rec {
            seen: true, ok, card,
            q: Question { question: "She ___ here.".into(), options: vec!["A. is".into(), "B. are".into()], answer: "A".into(), ..Default::default() },
            skills: vec![Skill { skill: "1".into(), titulo: "Sujeto".into(), ..Default::default() }],
            ..Default::default()
        }
    }

    #[test]
    fn repaso_1_3_7() {
        let mut p = Progress::default();
        p.record(RunMode::Practice, "Estructura", &[rec(false, None)], true, 100);
        assert_eq!((p.cards.len(), p.cards[0].due, p.due(100), p.due(101)), (1, 101, 0, 1));
        // La misma pregunta con las opciones en otro orden no se duplica.
        let mut otra = rec(false, None);
        otra.q.options = vec!["A. are".into(), "B. is".into()];
        otra.q.answer = "B".into();
        p.record(RunMode::Exam, "Structure Fill", &[otra], true, 100);
        assert_eq!(p.cards.len(), 1);
        let c = || Some((p.cards[0].key.clone(), "Estructura".to_string()));
        let c = c();
        p.record(RunMode::Review, "Repaso", &[rec(true, c.clone())], true, 100);
        assert_eq!(p.cards[0].due, 101, "adelantar un acierto no avanza");
        p.record(RunMode::Review, "Repaso", &[rec(true, c.clone())], true, 101);
        assert_eq!(p.cards[0].due, 104);
        p.record(RunMode::Review, "Repaso", &[rec(true, c.clone())], true, 104);
        assert_eq!(p.cards[0].due, 111);
        p.record(RunMode::Review, "Repaso", &[rec(false, c.clone())], true, 111);
        assert_eq!((p.cards[0].stage, p.cards[0].due), (0, 112));
        for d in [112, 115, 122] {
            p.record(RunMode::Review, "Repaso", &[rec(true, c.clone())], true, d);
        }
        assert_eq!((p.cards.len(), p.learned), (0, 1));
        assert_eq!(p.skills["Estructura|01"].last.len(), 8);
        // Lo que no se llegó a ver no genera repasos.
        let mut r = rec(false, None);
        r.seen = false;
        p.record(RunMode::Exam, "Structure Fill", &[r], true, 130);
        assert!(p.cards.is_empty());
    }

    #[test]
    fn guarda_y_recupera() {
        let d = std::env::temp_dir().join(format!("toefl-prueba-{}", std::process::id()));
        let f = d.join("progreso.json");
        let mut p = Progress::load_from(f.clone());
        p.record(RunMode::Practice, "Estructura", &[rec(false, None)], true, 100);
        p.save().unwrap();
        p.save().unwrap();
        assert_eq!(Progress::load_from(f.clone()).cards[0].q.options.len(), 2);
        std::fs::write(&f, "{roto").unwrap();
        let q = Progress::load_from(f);
        assert!(q.cards.is_empty() && q.warning.is_some());
        assert_eq!(std::fs::read_dir(&d).unwrap().count(), 1, "conserva la copia dañada");
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn mezcla_conserva_la_respuesta() {
        for _ in 0..50 {
            let mut q = Question { options: ["A. uno", "B. dos", "C. tres", "D. cuatro"].map(String::from).to_vec(), answer: "C".into(), ..Default::default() };
            data::mix(&mut q);
            assert_eq!(data::strip_letter(&q.options[letter_index(&q.answer).unwrap()]), "tres");
            assert!(q.options[1].starts_with("B. "));
        }
    }

    #[test]
    fn tendencia() {
        let s = |v: &[u8]| SkillStat { last: v.iter().map(|x| *x == 1).collect(), ..Default::default() }.trend();
        assert_eq!(s(&[0, 1, 1]), Trend::Few);
        assert_eq!(s(&[0, 0, 1, 1, 1, 1]), Trend::Up);
        assert_eq!(s(&[1, 1, 1, 0, 0, 1]), Trend::Down);
        assert_eq!(s(&[1, 0, 1, 0, 1, 1]), Trend::Same);
    }
}
