//! Resultados: datos y textos para copiar.
use crate::data::{Question, Skill};
use crate::progress::AudioRef;
use std::rc::Rc;
use std::fmt::Write;

#[derive(Clone, Default)]
pub struct Rec {
    pub id: String,
    pub sentence: Option<String>,
    pub question: String,
    pub options: Vec<String>,
    pub user: Option<String>,
    pub correct: String,
    pub ok: bool,
    pub excerpt: Option<String>,
    pub skills: Vec<Skill>,
    pub explanation: String,
    pub rule: String,
    /// La pregunta llegó a mostrarse.
    pub seen: bool,
    /// Datos para poder repetirla en el repaso.
    pub q: Question,
    pub passage: Option<Rc<str>>,
    pub audio: Option<AudioRef>,
    /// Código de la trampa de Listening y si es segura.
    pub trap: Option<String>,
    pub trap_text: String,
    pub secs: f32,
    /// Segundos que da el examen; 0 = no aplica.
    pub ideal: f32,
    /// (clave, área) si viene del repaso.
    pub card: Option<(String, String)>,
}

pub struct SectionResult {
    pub name: &'static str,
    pub kind: Kind,
    pub recs: Vec<Rec>,
    /// Preguntas del archivo (en práctica puedes pasar solo algunas).
    pub total: usize,
}

#[derive(Clone, PartialEq)]
pub enum Kind {
    Questions,
    Listening,
    Rules { done: usize, of: usize },
    Essay { words: usize, time: String },
}

impl SectionResult {
    pub fn ok(&self) -> usize {
        self.recs.iter().filter(|r| r.ok).count()
    }
    pub fn line(&self) -> String {
        match &self.kind {
            Kind::Essay { words, time } => format!("{words} palabras en {time}"),
            Kind::Rules { done, of } => format!("{}/{} pasos correctos, {done} de {of} oraciones", self.ok(), self.recs.len()),
            _ if self.total > self.recs.len() => format!("{}/{} (de {} preguntas)", self.ok(), self.recs.len(), self.total),
            _ => format!("{}/{}", self.ok(), self.recs.len()),
        }
    }
}

/// (segundos por pregunta, meta, preguntas muy lentas). Solo cuenta lo que se vio.
pub fn pace(r: &[Rec]) -> Option<(f32, f32, usize)> {
    let v: Vec<&Rec> = r.iter().filter(|r| r.seen && r.ideal > 0.0 && r.secs > 0.0).collect();
    if v.len() < 5 {
        return None;
    }
    let n = v.len() as f32;
    let slow = v.iter().filter(|r| r.secs > r.ideal * 1.6).count();
    Some((v.iter().map(|r| r.secs).sum::<f32>() / n, v.iter().map(|r| r.ideal).sum::<f32>() / n, slow))
}

/// Escala de cada sección (31 a 68; Reading hasta 67) y total de 310 a 677.
pub fn scaled(s: &[SectionResult]) -> Option<(Vec<u32>, u32)> {
    if s.len() != 3 {
        return None;
    }
    let v: Vec<f32> = s
        .iter()
        .map(|x| 31.0 + x.ok() as f32 / x.recs.len().max(1) as f32 * if x.name == "Reading" { 36.0 } else { 37.0 })
        .map(f32::round)
        .collect();
    Some((v.iter().map(|x| *x as u32).collect(), (v.iter().sum::<f32>() * 10.0 / 3.0).round() as u32))
}

pub fn totals(s: &[SectionResult]) -> (usize, usize) {
    s.iter().fold((0, 0), |a, s| (a.0 + s.ok(), a.1 + s.recs.len()))
}

pub fn text(sections: &[SectionResult], only_errors: bool, mode: &str) -> String {
    let mut t = String::new();
    let bar = "═".repeat(39);
    let title = if only_errors { "RESPUESTAS INCORRECTAS" } else { "TODAS LAS RESPUESTAS" };
    let _ = writeln!(t, "{bar}\n   {title} — {mode}\n{bar}\n\nRESUMEN POR SECCIÓN:");
    for s in sections {
        let _ = writeln!(t, "  {}: {}", s.name, s.line());
    }
    let (ok, n) = totals(sections);
    let _ = writeln!(t, "\nTotal: {ok}/{n}");
    for s in sections {
        let recs: Vec<_> = s.recs.iter().filter(|r| !only_errors || !r.ok).collect();
        if recs.is_empty() {
            continue;
        }
        let _ = writeln!(t, "\n▶ {}\n{}", s.name, "─".repeat(45));
        for r in recs {
            let m = if r.ok { "✅" } else { "❌" };
            match &r.sentence {
                Some(x) => { let _ = writeln!(t, "{m} Oración {}: \"{x}\"\n   {}", r.id, r.question); }
                None if r.id.is_empty() => { let _ = writeln!(t, "{m} {}", r.question); }
                None => { let _ = writeln!(t, "{m} Pregunta {}: {}", r.id, r.question); }
            }
            if let Some(e) = &r.excerpt {
                let _ = writeln!(t, "   Extracto: {e}…");
            }
            for o in &r.options {
                let _ = writeln!(t, "     {o}");
            }
            let _ = writeln!(t, "   Tu respuesta: {}", r.user.as_deref().unwrap_or("Sin responder"));
            let _ = writeln!(t, "   Respuesta correcta: {}", r.correct);
            if !r.ok {
                for (k, v) in [("Explicación", &r.explanation), ("Regla", &r.rule)] {
                    if !v.is_empty() {
                        let _ = writeln!(t, "   {k}: {}", crate::data::strip_tags(v));
                    }
                }
                if !r.trap_text.is_empty() {
                    let _ = writeln!(t, "   Trampa: {}", r.trap_text);
                }
                if !r.q.guion.is_empty() && r.q.guion.len() < 400 {
                    let _ = writeln!(t, "   Audio: {}", r.q.guion.replace('\n', " / "));
                }
                for k in &r.skills {
                    let _ = writeln!(t, "   Skill {}: {}", k.skill, k.titulo);
                }
            }
            t.push('\n');
        }
    }
    t
}
