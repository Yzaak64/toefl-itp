//! Carpetas, ajustes y lectura de los JSON (mismo formato que la versión anterior).
use serde::{Deserialize, Deserializer, Serialize, de::DeserializeOwned};
use std::fs;
use std::path::{Path, PathBuf};

pub const AUDIO_EXTS: &[&str] = &["mp3", "wav", "ogg", "m4a", "flac", "aac", "opus"];
pub const GUIDE_FILE: &str = "GUIA_COMPLETA_DEL_TOEFL_ORGANIZADA.html";

/// Busca la carpeta que contiene `Data/`: variable TOEFL_DIR, junto al programa
/// (y carpetas superiores) o la carpeta actual.
pub fn find_root() -> Option<PathBuf> {
    let mut starts = vec![];
    if let Some(d) = std::env::var_os("TOEFL_DIR") {
        starts.push(PathBuf::from(d));
    }
    if let Some(d) = std::env::current_exe().ok().and_then(|p| p.parent().map(Path::to_path_buf)) {
        starts.push(d);
    }
    if let Ok(d) = std::env::current_dir() {
        starts.push(d);
    }
    starts
        .iter()
        .flat_map(|s| s.ancestors().take(5))
        .find(|d| d.join("Data").is_dir())
        .map(Path::to_path_buf)
}

/// Carpeta de ajustes y progreso del usuario.
pub fn config_dir() -> Option<PathBuf> {
    let env = |k: &str| std::env::var_os(k).filter(|v| !v.is_empty()).map(PathBuf::from);
    let base = if cfg!(windows) {
        env("APPDATA")
    } else if cfg!(target_os = "macos") {
        env("HOME").map(|h| h.join("Library/Application Support"))
    } else {
        env("XDG_CONFIG_HOME").or_else(|| env("HOME").map(|h| h.join(".config")))
    };
    base.map(|b| b.join("toefl-itp"))
}

#[derive(Serialize, Deserialize, Clone)]
#[serde(default)]
pub struct Settings {
    pub dark: bool,
    pub font: f32,
    pub exam_fill: u32,
    pub exam_error: u32,
    pub exam_reading: u32,
    pub limit: bool,
    pub verify: bool,
    pub speed: f32,
    pub structure: u32,
    pub grammar: u32,
    pub reading: u32,
    pub rules: u32,
    pub writing: u32,
    pub shadow_speed: f32,
    pub shadow_reps: u32,
    pub shadow_gap: bool,
    pub shadow_rec: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            dark: true, font: 15.0, exam_fill: 0, exam_error: 0, exam_reading: 0,
            limit: true, verify: true, speed: 1.0, structure: 37, grammar: 37, reading: 66,
            rules: 120, writing: 30, shadow_speed: 0.85, shadow_reps: 3, shadow_gap: true,
            shadow_rec: false,
        }
    }
}

impl Settings {
    fn path() -> Option<PathBuf> {
        config_dir().map(|d| d.join("ajustes.json"))
    }
    pub fn load() -> Self {
        let mut s: Self = Self::path().and_then(|p| read_json(&p).ok()).unwrap_or_default();
        // Valores de fábrica anteriores: el examen real no limita cada pregunta.
        if (s.exam_fill, s.exam_error, s.exam_reading) == (25, 25, 60) {
            (s.exam_fill, s.exam_error, s.exam_reading) = (0, 0, 0);
        }
        s.font = s.font.clamp(10.0, 26.0);
        s.speed = s.speed.clamp(0.5, 3.0);
        s.shadow_speed = s.shadow_speed.clamp(0.5, 1.5);
        s.shadow_reps = s.shadow_reps.clamp(1, 10);
        s
    }
    pub fn save(&self) {
        let Some(p) = Self::path() else { return };
        if let Some(d) = p.parent() {
            let _ = fs::create_dir_all(d);
        }
        if let Ok(t) = serde_json::to_string_pretty(self) {
            let _ = fs::write(p, t);
        }
    }
}

pub fn read_json<T: DeserializeOwned>(p: &Path) -> Result<T, String> {
    let name = p.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let t = fs::read_to_string(p).map_err(|e| format!("No se pudo leer {name}: {e}"))?;
    // La fuente no tiene estos dos signos fonéticos.
    let t = t.replace('ː', ":").replace('ɪ', "i");
    serde_json::from_str(t.trim_start_matches('\u{feff}')).map_err(|e| format!("{name} no es válido: {e}"))
}

fn has_ext(p: &Path, exts: &[&str]) -> bool {
    p.extension().and_then(|e| e.to_str()).is_some_and(|e| exts.iter().any(|x| x.eq_ignore_ascii_case(e)))
}

/// Orden natural: 2 antes que 10.
fn natural_key(s: &str) -> Vec<(u64, String)> {
    let mut out = vec![];
    let mut it = s.chars().peekable();
    while it.peek().is_some() {
        let (mut num, mut txt) = (String::new(), String::new());
        while let Some(c) = it.next_if(|c| !c.is_ascii_digit()) {
            txt.extend(c.to_lowercase());
        }
        while let Some(c) = it.next_if(char::is_ascii_digit) {
            num.push(c);
        }
        out.push((0, txt));
        out.push((num.parse().unwrap_or(0), String::new()));
    }
    out
}

#[derive(Clone)]
pub struct FileRef {
    pub label: String,
    pub path: PathBuf,
}

fn sort(mut v: Vec<FileRef>) -> Vec<FileRef> {
    v.sort_by_cached_key(|f| natural_key(&f.label));
    v
}

pub fn list(dir: &Path, recursive: bool, exts: &[&str]) -> Vec<FileRef> {
    fn walk(base: &Path, dir: &Path, rec: bool, exts: &[&str], out: &mut Vec<FileRef>) {
        for e in fs::read_dir(dir).into_iter().flatten().flatten() {
            let p = e.path();
            if p.is_dir() {
                if rec {
                    walk(base, &p, rec, exts, out);
                }
            } else if has_ext(&p, exts) {
                let label = p.strip_prefix(base).unwrap_or(&p).to_string_lossy().into_owned();
                out.push(FileRef { label, path: p });
            }
        }
    }
    let mut v = vec![];
    walk(dir, dir, recursive, exts, &mut v);
    sort(v)
}

pub fn audio_for(json: &Path) -> Option<PathBuf> {
    let stem = json.file_stem()?;
    list(json.parent()?, false, AUDIO_EXTS)
        .into_iter()
        .map(|f| f.path)
        .find(|p| p.file_stem() == Some(stem))
}

/// JSON que tienen un audio con el mismo nombre.
pub fn list_pairs(dir: &Path) -> Vec<FileRef> {
    list(dir, false, &["json"]).into_iter().filter(|f| audio_for(&f.path).is_some()).collect()
}

fn as_string<'de, D: Deserializer<'de>>(d: D) -> Result<String, D::Error> {
    Ok(match serde_json::Value::deserialize(d)? {
        serde_json::Value::String(s) => s,
        serde_json::Value::Null => String::new(),
        v => v.to_string(),
    })
}

#[derive(Serialize, Deserialize, Clone, Default)]
#[serde(default)]
pub struct Question {
    #[serde(deserialize_with = "as_string")]
    pub id: String,
    #[serde(alias = "pregunta")]
    pub question: String,
    #[serde(alias = "opciones")]
    pub options: Vec<String>,
    #[serde(alias = "respuesta")]
    pub answer: String,
    pub texto: Option<String>,
    pub explicacion_respuesta: String,
    pub start: Option<f64>,
    pub end: Option<f64>,
    pub context_start: Option<f64>,
    /// Número de habilidad de la guía (opcional).
    #[serde(deserialize_with = "as_string")]
    pub skill: String,
    /// Trampa de cada opción de Listening, en el mismo orden que `options`.
    pub traps: Vec<String>,
    /// Lo que se dice en el audio.
    pub guion: String,
    /// Milisegundo en que termina la voz y empieza el tiempo para responder.
    pub voice_end: Option<f64>,
}

#[derive(Deserialize)]
pub struct QuestionFile {
    pub questions: Vec<Question>,
}

#[derive(Deserialize)]
pub struct Passage {
    pub text: String,
    #[serde(default)]
    pub questions: Vec<Question>,
}
#[derive(Deserialize)]
pub struct ReadingFile {
    pub passages: Vec<Passage>,
}

#[derive(Serialize, Deserialize, Clone, Default)]
#[serde(default)]
pub struct Skill {
    #[serde(deserialize_with = "as_string")]
    pub skill: String,
    pub titulo: String,
    pub ancla_html: String,
    pub explicacion: String,
    pub area: String,
}

/// Títulos y enlaces a la guía de cada habilidad (Data/habilidades.json).
#[derive(Default)]
pub struct Catalog(std::collections::HashMap<String, std::collections::HashMap<String, Skill>>);
impl Catalog {
    pub fn load(root: &Path) -> Self {
        Self(read_json(&root.join("Data/habilidades.json")).unwrap_or_default())
    }
    pub fn get(&self, area: &str, n: &str) -> Option<Skill> {
        let s = self.0.get(area)?.get(n)?;
        Some(Skill { area: area.into(), skill: n.into(), ..s.clone() })
    }
}
#[derive(Deserialize)]
pub struct SkillEntry {
    #[serde(flatten)]
    pub skill: Skill,
    #[serde(default)]
    pub preguntas: Vec<Question>,
}
#[derive(Deserialize)]
pub struct SkillFile {
    #[serde(default)]
    pub skills: Vec<SkillEntry>,
}

#[derive(Deserialize, Clone)]
pub struct Token {
    pub text: String,
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(default)]
    pub id: String,
}
#[derive(Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Step {
    /// Pregunta inicial "¿es correcta?": su explicación no adelanta el error.
    #[serde(default)]
    pub verdict: bool,
    pub question: String,
    pub correct_answer: bool,
    #[serde(default)]
    pub explanation_if_correct: String,
    #[serde(default)]
    pub explanation_if_wrong: String,
    #[serde(default)]
    pub rule: String,
}
#[derive(Deserialize, Clone)]
pub struct Sentence {
    #[serde(deserialize_with = "as_string")]
    pub id: String,
    pub text: String,
    #[serde(default)]
    pub focus: String,
    #[serde(default)]
    pub description: String,
    pub tokens: Vec<Token>,
    pub steps: Vec<Step>,
    #[serde(default)]
    pub skills: Vec<Skill>,
}
#[derive(Deserialize)]
pub struct RulesFile {
    pub sentences: Vec<Sentence>,
}

#[derive(Deserialize, Clone, Default)]
#[serde(default)]
pub struct Topic {
    #[serde(deserialize_with = "as_string")]
    pub id: String,
    pub categoria: String,
    pub texto: String,
    pub instruccion: String,
}
#[derive(Deserialize)]
pub struct TopicFile {
    pub topics: Vec<Topic>,
}

// ---------------------------------------------------------------- Listening
#[derive(Clone)]
pub struct ListenSet {
    pub questions: Vec<Question>,
    pub pause_ms: f64,
    /// Tiempo mínimo para responder: si el silencio del audio es más corto, la app espera.
    pub min_answer_ms: f64,
    pub audio: PathBuf,
}

pub fn load_listening(json: &Path) -> Result<ListenSet, String> {
    use serde_json::Value;
    let audio = audio_for(json).ok_or("No se encontró un audio con el mismo nombre que el JSON.")?;
    let v: Value = read_json(json)?;
    let mut pause_ms = 10_000.0;
    let mut min_answer_ms = 0.0;
    let raw: Vec<Value> = if let Some(a) = v.as_array() {
        a.clone()
    } else if let Some(a) = v["questions"].as_array() {
        pause_ms = v["_config"]["standard_pause_ms"].as_f64().unwrap_or(pause_ms);
        min_answer_ms = v["_config"]["min_answer_ms"].as_f64().unwrap_or(0.0);
        a.clone()
    } else {
        ["partA", "partB", "partC"]
            .iter()
            .filter_map(|p| v[p]["conversations"].as_array().or(v[p]["talks"].as_array()))
            .flatten()
            .cloned()
            .collect()
    };
    let mut questions = raw
        .into_iter()
        .map(serde_json::from_value::<Question>)
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| format!("Hay una pregunta con formato incorrecto: {e}"))?;
    if questions.is_empty() {
        return Err("El JSON no contiene preguntas.".into());
    }
    if questions.iter().any(|q| q.start.is_none() || q.end.is_none()) {
        for (q, c) in questions.iter_mut().zip(load_cues(&audio)) {
            q.start = Some(c.start);
            q.end = Some(c.end);
        }
    }
    if questions.iter().any(|q| q.start.is_none() || q.end.is_none()) {
        return Err("Faltan los tiempos (start y end) de algunas preguntas y no hay un .srt con el mismo nombre.".into());
    }
    // En algunos archivos la correcta es casi siempre la A: se mezclan cada vez.
    questions.iter_mut().for_each(mix);
    questions.sort_by(|a, b| a.start.unwrap().total_cmp(&b.start.unwrap()));
    Ok(ListenSet { questions, pause_ms, min_answer_ms, audio })
}

/// Agrupa las preguntas que comparten conversación o charla.
pub fn blocks(qs: &[Question]) -> Vec<std::ops::Range<usize>> {
    let mut out = vec![];
    let mut from = 0;
    for i in 1..qs.len() {
        let gap = qs[i].start.unwrap_or(0.0) - qs[i - 1].end.unwrap_or(0.0);
        if qs[i].context_start.is_some() || gap > 30_000.0 {
            out.push(from..i);
            from = i;
        }
    }
    if !qs.is_empty() {
        out.push(from..qs.len());
    }
    out
}

impl ListenSet {
    pub fn speech_end(&self, i: usize) -> f64 {
        let q = &self.questions[i];
        q.voice_end.unwrap_or(q.end.unwrap_or(0.0) - self.pause_ms)
    }
}

/// Tramo de audio necesario para responder la pregunta `i` del bloque `b`.
pub fn clip_of(set: &ListenSet, b: &std::ops::Range<usize>, i: usize) -> (f64, f64) {
    let first = &set.questions[b.start];
    let start = first.start.unwrap_or(0.0);
    // Conversaciones y charlas largas: todo lo que suena antes de la primera pregunta.
    if let Some(c) = first.context_start.filter(|c| start - c > 15_000.0) {
        return (c, start);
    }
    let q = &set.questions[i];
    let from = q.context_start.or(q.start).unwrap_or(0.0);
    (from, set.speech_end(i).max(from + 1000.0))
}

pub struct Cue {
    pub start: f64,
    pub end: f64,
    pub text: String,
}

/// Lee el .srt o .vtt que esté junto al audio (por ejemplo `1.srt`, `1.en.vtt`).
pub fn load_cues(audio: &Path) -> Vec<Cue> {
    let (Some(dir), Some(stem)) = (audio.parent(), audio.file_stem().map(|s| s.to_string_lossy().into_owned())) else {
        return vec![];
    };
    list(dir, false, &["srt", "vtt"])
        .into_iter()
        .find(|f| f.label.strip_prefix(&stem).is_some_and(|r| r.starts_with('.')))
        .and_then(|f| fs::read(&f.path).ok())
        .map(|b| parse_cues(&String::from_utf8_lossy(&b)))
        .unwrap_or_default()
}

fn parse_time(s: &str) -> Option<f64> {
    let s = s.split_whitespace().next()?.replace(',', ".");
    s.split(':').try_fold(0.0, |acc, p| Some(acc * 60.0 + p.parse::<f64>().ok()?)).map(|x| x * 1000.0)
}

pub fn parse_cues(t: &str) -> Vec<Cue> {
    let mut out: Vec<Cue> = vec![];
    let t = t.trim_start_matches('\u{feff}').replace('\r', "");
    let mut prev_lines: Vec<String> = vec![];
    for block in t.split("\n\n") {
        let mut lines = block.lines().skip_while(|l| !l.contains("-->"));
        let Some((a, b)) = lines.next().and_then(|l| l.split_once("-->")) else { continue };
        let (Some(start), Some(end)) = (parse_time(a), parse_time(b)) else { continue };
        let lines: Vec<String> = lines.map(strip_tags).filter(|l| !l.is_empty()).collect();
        // Los subtítulos automáticos de YouTube repiten la línea anterior.
        let fresh: Vec<&str> = lines.iter().filter(|l| !prev_lines.contains(l)).map(String::as_str).collect();
        let text = fresh.join(" ");
        prev_lines = lines;
        out.push(Cue { start, end, text });
    }
    out
}

pub fn strip_tags(s: &str) -> String {
    let mut out = String::new();
    let mut tag = false;
    for c in s.chars() {
        match c {
            '<' => tag = true,
            '>' if tag => tag = false,
            c if !tag => out.push(c),
            _ => {}
        }
    }
    out.replace("&amp;", "&").replace("&nbsp;", " ").replace("&#39;", "'").trim().to_string()
}

// ---------------------------------------------------------------- Error ID
#[derive(Clone, Debug, PartialEq)]
pub enum Seg {
    Text(String),
    Opt(usize, String),
}

pub fn strip_letter(s: &str) -> &str {
    strip_prefix_letter(s)
}
fn strip_prefix_letter(s: &str) -> &str {
    let t = s.trim();
    let b = t.as_bytes();
    if b.len() > 2 && (b'A'..=b'D').contains(&b[0]) && (b[1] == b'.' || b[1] == b')') { t[2..].trim() } else { t }
}

pub fn has_letters(opts: &[String]) -> bool {
    opts.iter().all(|o| strip_prefix_letter(o).len() < o.trim().len())
}

fn occurrences(s: &str, needle: &str) -> Vec<(usize, usize)> {
    let word = |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric() || c == '\'');
    let edge_a = needle.chars().next().is_some_and(char::is_alphanumeric);
    let edge_b = needle.chars().last().is_some_and(char::is_alphanumeric);
    s.match_indices(needle)
        .map(|(i, m)| (i, i + m.len()))
        .filter(|&(a, b)| {
            !(edge_a && word(s[..a].chars().last())) && !(edge_b && word(s[b..].chars().next()))
        })
        .collect()
}

/// Localiza las cuatro partes subrayadas en la oración. Si en el JSON venían
/// desordenadas, las reordena (A→D de izquierda a derecha) y ajusta la respuesta.
pub fn split_error(q: &mut Question) -> Option<Vec<Seg>> {
    if q.options.len() != 4 {
        return None;
    }
    let mut lines = q.question.lines().map(str::trim).filter(|l| !l.is_empty());
    let sentence = lines.next()?.to_string();
    let only_letters = q.options.iter().all(|o| matches!(o.trim(), "A" | "B" | "C" | "D"));
    let texts: Vec<String> = if only_letters {
        // Formato antiguo: "oración\nA) x  B) y  C) z  D) w"
        let rest = lines.collect::<Vec<_>>().join(" ");
        let mut marks = vec![];
        for l in ["A)", "B)", "C)", "D)"] {
            let from = marks.last().map_or(0, |m: &usize| m + 2);
            marks.push(from + rest.get(from..)?.find(l)?);
        }
        (0..4)
            .map(|i| rest[marks[i] + 2..marks.get(i + 1).copied().unwrap_or(rest.len())].trim().to_string())
            .collect()
    } else {
        q.options.iter().map(|o| strip_prefix_letter(o).to_string()).collect()
    };
    if texts.iter().any(String::is_empty) {
        return None;
    }
    let occ: Vec<_> = texts.iter().map(|t| occurrences(&sentence, t)).collect();

    // 1) En el orden dado. 2) En cualquier orden, sin solaparse.
    fn search(occ: &[Vec<(usize, usize)>], used: &mut Vec<(usize, usize)>, ordered: bool) -> bool {
        let i = used.len();
        if i == occ.len() {
            return true;
        }
        for &(a, b) in &occ[i] {
            let ok = if ordered {
                used.last().is_none_or(|u| a >= u.1)
            } else {
                used.iter().all(|u| b <= u.0 || a >= u.1)
            };
            if ok {
                used.push((a, b));
                if search(occ, used, ordered) {
                    return true;
                }
                used.pop();
            }
        }
        false
    }
    let mut pos = vec![];
    if !search(&occ, &mut pos, true) && !search(&occ, &mut pos, false) {
        return None;
    }
    let mut order: Vec<usize> = (0..4).collect();
    order.sort_by_key(|&i| pos[i].0);
    let answer = letter_index(&q.answer)?;
    q.answer = letter(order.iter().position(|&i| i == answer)?).to_string();
    q.options = order.iter().map(|&i| texts[i].clone()).collect();
    q.question = sentence.clone();

    let mut segs = vec![];
    let mut at = 0;
    for (n, &i) in order.iter().enumerate() {
        let (a, b) = pos[i];
        if a > at {
            segs.push(Seg::Text(sentence[at..a].to_string()));
        }
        segs.push(Seg::Opt(n, sentence[a..b].to_string()));
        at = b;
    }
    if at < sentence.len() {
        segs.push(Seg::Text(sentence[at..].to_string()));
    }
    Some(segs)
}

pub fn letter(i: usize) -> char {
    (b'A' + i as u8) as char
}
pub fn letter_index(s: &str) -> Option<usize> {
    let c = s.trim().chars().next()?.to_ascii_uppercase();
    ('A'..='H').position(|x| x == c)
}
/// Texto de la opción con su letra delante.
pub fn option_label(o: &str, i: usize) -> String {
    if strip_prefix_letter(o).len() < o.trim().len() { o.trim().to_string() } else { format!("{}. {}", letter(i), o.trim()) }
}

/// Cambia el orden de las opciones y ajusta la respuesta.
pub fn mix(q: &mut Question) {
    let Some(ans) = letter_index(&q.answer).filter(|a| *a < q.options.len()) else { return };
    let mut order: Vec<usize> = (0..q.options.len()).collect();
    shuffle(&mut order);
    q.options = order.iter().enumerate().map(|(n, &i)| format!("{}. {}", letter(n), strip_prefix_letter(&q.options[i]))).collect();
    if q.traps.len() == order.len() {
        q.traps = order.iter().map(|&i| q.traps[i].clone()).collect();
    }
    q.answer = letter(order.iter().position(|&i| i == ans).unwrap_or(0)).to_string();
}

/// Lecturas con saltos de línea fijos, como en el examen impreso.
pub fn numbered(text: &str) -> bool {
    text.lines().count() >= 12 && text.lines().all(|l| !l.trim().is_empty() && l.chars().count() <= 90)
}

// ---------------------------------------------------------------- Azar
pub fn rand(n: usize) -> usize {
    use std::hash::{BuildHasher, Hasher};
    if n == 0 { 0 } else { std::collections::hash_map::RandomState::new().build_hasher().finish() as usize % n }
}
pub fn shuffle<T>(v: &mut [T]) {
    for i in (1..v.len()).rev() {
        v.swap(i, rand(i + 1));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn root() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
    }

    #[test]
    fn datos_y_error_id() {
        let mut total = 0;
        let mut fallos = vec![];
        for f in list(&root().join("Data/Grammar"), true, &["json"]) {
            let d: QuestionFile = read_json(&f.path).unwrap();
            for mut q in d.questions {
                total += 1;
                let before = strip_prefix_letter(&q.options[letter_index(&q.answer).unwrap()]).to_string();
                match split_error(&mut q) {
                    Some(segs) => {
                        assert_eq!(q.options[letter_index(&q.answer).unwrap()], before);
                        let whole: String = segs.iter().map(|s| match s { Seg::Text(t) | Seg::Opt(_, t) => t.as_str() }).collect();
                        assert_eq!(whole, q.question);
                    }
                    None => fallos.push(format!("{} #{}: {} {:?}", f.label, q.id, q.question, q.options)),
                }
            }
        }
        assert!(total > 200 && fallos.is_empty(), "{fallos:?}");
        for f in list(&root().join("Data/Practice/Grammar"), true, &["json"]) {
            let d: SkillFile = read_json(&f.path).unwrap();
            for s in d.skills {
                for mut q in s.preguntas {
                    if !has_letters(&q.options) && split_error(&mut q).is_none() {
                        panic!("{} {}: {} {:?}", f.label, s.skill.skill, q.question, q.options);
                    }
                }
            }
        }
        for d in ["Data/Structure"] {
            for f in list(&root().join(d), true, &["json"]) {
                read_json::<QuestionFile>(&f.path).unwrap();
            }
        }
        for f in list(&root().join("Data/Reading"), true, &["json"]) {
            assert!(!read_json::<ReadingFile>(&f.path).unwrap().passages.is_empty());
        }
        for f in list(&root().join("Data/Practice/Reglas Gramaticales"), true, &["json"]) {
            let v = read_json::<RulesFile>(&f.path).unwrap().sentences;
            assert!(!v.is_empty());
            if f.label.starts_with("habilidades") {
                let mut n: Vec<_> = v.iter().map(|s| (s.skills.len(), s.skills[0].skill.clone())).collect();
                n.sort();
                n.dedup();
                assert!(n.len() == 41 && n.iter().all(|x| x.0 == 1));
                assert!(v.iter().all(|s| s.steps.len() == 3 && s.steps[0].verdict));
            }
        }
        for f in list(&root().join("Data/Practice/Writing"), true, &["json"]) {
            assert!(!read_json::<TopicFile>(&f.path).unwrap().topics.is_empty());
        }
    }

    #[test]
    fn archivos_nuevos() {
        let r = root();
        let cat = Catalog::load(&r);
        let mut letras = [0; 4];
        for i in 1..=3 {
            let f: ReadingFile = read_json(&r.join(format!("Data/Reading/itp_{i}.json"))).unwrap();
            assert_eq!(f.passages.len(), 5);
            for p in f.passages {
                assert!(numbered(&p.text) && p.questions.len() == 10);
                for q in p.questions {
                    assert!(cat.get("Lectura", &q.skill).is_some(), "{}", q.skill);
                    letras[letter_index(&q.answer).unwrap()] += 1;
                }
            }
        }
        assert!(letras.iter().all(|n| (30..=45).contains(n)), "{letras:?}");
        for i in 1..=4 {
            let f: QuestionFile = read_json(&r.join(format!("Data/Grammar/itp_{i}.json"))).unwrap();
            assert_eq!(f.questions.len(), 25);
            for mut q in f.questions {
                let (a, o) = (q.answer.clone(), q.options.clone());
                assert!(split_error(&mut q).is_some(), "{}", q.question);
                assert_eq!((q.answer, q.options), (a, o), "{}", q.question);
                assert!(cat.get("Gramática", &q.skill).is_some());
            }
        }
        assert!(!numbered(&read_json::<ReadingFile>(&r.join("Data/Reading/basico_1.json")).unwrap().passages[0].text));
    }

    #[test]
    fn listening_bien_formado() {
        for dir in ["Data/Listening", "Data/Practice/Listening"] {
            for f in list(&root().join(dir), true, &["json"]) {
                let v: serde_json::Value = read_json(&f.path).unwrap();
                let q: Vec<Question> = serde_json::from_value(v["questions"].clone()).unwrap();
                assert!(q.len() >= 50, "{}", f.label);
                let mut last = 0.0;
                for q in &q {
                    let (a, b) = (q.start.unwrap(), q.end.unwrap());
                    assert!(a >= last - 1.0 && b > a, "{} {}", f.label, q.id);
                    assert!(q.voice_end.is_none_or(|v| v > a && v < b), "{} {}", f.label, q.id);
                    assert!(q.context_start.is_none_or(|c| c <= a));
                    assert!(q.options.len() == 4 && letter_index(&q.answer).is_some_and(|i| i < 4));
                    last = b;
                }
            }
        }
    }

    #[test]
    fn orden_natural() {
        let v = list(&root().join("Data/Reading"), true, &["json"]);
        assert!(!v.is_empty());
        let mut n = ["10.json", "2.json"];
        n.sort_by_key(|s| natural_key(s));
        assert_eq!(n, ["2.json", "10.json"]);
    }

    #[test]
    fn subtitulos() {
        let c = parse_cues("WEBVTT\n\n00:01.000 --> 00:02.500 align:start\nHello <b>there</b>\n\n2\n00:00:02,500 --> 00:00:04,000\nHello there\nnew line\n");
        assert_eq!((c[0].start, c[0].end, c[0].text.as_str()), (1000.0, 2500.0, "Hello there"));
        assert_eq!(c[1].text, "new line");
    }
}
