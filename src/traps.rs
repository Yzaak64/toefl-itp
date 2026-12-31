//! Explica en qué trampa de Listening se cayó.
//! Si la pregunta trae las trampas marcadas se usan esas; si no, se deducen del guion.
use crate::data::{Question, letter_index, strip_letter};

pub struct Trap {
    pub code: String,
    /// false = deducida automáticamente.
    pub sure: bool,
    pub detail: Option<String>,
}

/// (nombre, consejo)
pub fn info(code: &str) -> (&'static str, &'static str) {
    match code {
        "sonido" => ("Sonido parecido", "Elegiste palabras que suenan como las del audio. Busca la opción que diga lo mismo con otras palabras."),
        "negacion" => ("Negación", "La frase tenía una negación o casi negación (not, never, hardly, seldom, un-) que cambia el sentido."),
        "modismo" => ("Modismo o phrasal verb", "La expresión significa algo distinto a la suma de sus palabras."),
        "literal" => ("Significado literal", "Entendiste la expresión palabra por palabra. Si una opción describe la imagen literal, casi siempre es falsa."),
        "condicion" => ("Deseo o condición irreal", "Con wish, if u had al inicio, la realidad es lo contrario de lo que se dice."),
        "pasiva" => ("Quién hace la acción", "En la voz pasiva, quien actúa va después de by; el sujeto recibe la acción."),
        "quien" => ("Persona equivocada", "La acción es correcta, pero la hace otra persona. Relaciona cada verbo con su sujeto."),
        "sorpresa" => ("Expresión de sorpresa", "El énfasis (so you DO...) indica que la persona creía lo contrario."),
        _ => ("Detalle que no responde", "Eso se menciona o parece lógico, pero no contesta la pregunta."),
    }
}

/// Expresión → significado (apéndices B y C de la guía, resumidos).
const IDIOMS: &[(&str, &str)] = &[
    ("cut down", "reducir"), ("cut off", "cortar el suministro"), ("cut it out", "dejar de hacerlo"), ("get ahead", "progresar"),
    ("get along", "llevarse bien"), ("get back at", "vengarse de"), ("get by", "arreglárselas"), ("get over", "recuperarse de"),
    ("get rid of", "deshacerse de"), ("brush off", "no darle importancia"), ("brush up on", "repasar"), ("come across", "encontrar por casualidad"),
    ("come down with", "enfermarse de"), ("look after", "cuidar"), ("look into", "investigar"), ("look over", "revisar por encima"),
    ("pick on", "molestar a"), ("pick out", "elegir"), ("pick up", "recoger"), ("call on", "visitar"), ("call off", "cancelar"),
    ("call for", "pedir"), ("call up", "telefonear"), ("give away", "regalar"), ("give back", "devolver"), ("give up", "rendirse"),
    ("put off", "aplazar"), ("put on", "ponerse"), ("put up with", "tolerar"), ("break into", "entrar a robar"), ("break off", "terminar"),
    ("carry off", "lograr"), ("carry on", "continuar"), ("hold off", "aplazar"), ("keep up", "mantener el ritmo"), ("lay off", "despedir"),
    ("run into", "encontrarse con"), ("run out of", "quedarse sin"), ("wear out", "agotar"), ("play up", "exagerar"), ("pull off", "lograr"),
    ("show off", "presumir"), ("show up", "aparecer"), ("take place", "ocurrir"), ("take turns", "turnarse"), ("take up", "empezar a practicar"),
    ("turn down", "rechazar"), ("turn in", "entregar"), ("turn into", "convertirse en"),
    ("burning the candle at both ends", "abarcar demasiado"), ("beating around the bush", "dar rodeos"), ("playing with fire", "hacer algo peligroso"),
    ("barking up the wrong tree", "estar equivocado"), ("two birds with one stone", "lograr dos cosas a la vez"), ("missed the boat", "perder la oportunidad"),
    ("off the hook", "libre de la obligación"), ("in the same boat", "en la misma situación"), ("two peas in a pod", "idénticos"),
    ("on her last legs", "agotada"), ("on his last legs", "agotado"), ("tip of my tongue", "no lograr recordarlo"), ("piece of cake", "muy fácil"),
    ("turn over a new leaf", "empezar de nuevo"), ("sleeping dogs lie", "no remover el asunto"), ("look before you leap", "pensar antes de actuar"),
    ("nail on the head", "acertar"), ("nail right on the head", "acertar"), ("one in a million", "excepcional"), ("one ear and out the other", "no prestar atención"),
    ("you can say that again", "estar totalmente de acuerdo"), ("i'll say", "estar de acuerdo"),
];

fn base(w: &str) -> String {
    let irregular = match w {
        "got" | "gotten" | "getting" => "get", "came" | "coming" => "come", "broke" | "broken" => "break", "took" | "taken" | "taking" => "take",
        "gave" | "given" | "giving" => "give", "ran" | "running" => "run", "wore" | "worn" => "wear", "kept" => "keep", "held" => "hold",
        "putting" => "put", "cutting" => "cut", "laid" => "lay", "shown" => "show", "carried" | "carries" => "carry",
        _ => "",
    };
    if !irregular.is_empty() {
        return irregular.into();
    }
    for suf in ["ing", "ed", "es", "s"] {
        if let Some(b) = w.strip_suffix(suf).filter(|b| b.len() >= 3) {
            return b.into();
        }
    }
    w.into()
}

fn words(s: &str) -> Vec<String> {
    s.to_lowercase().replace('’', "'").split(|c: char| !c.is_alphanumeric() && c != '\'').filter(|w| !w.is_empty()).map(String::from).collect()
}

fn idiom(script: &[String]) -> Option<(&'static str, &'static str)> {
    let text = format!(" {} ", script.join(" "));
    IDIOMS.iter().copied().find(|(e, _)| {
        if text.contains(&format!(" {e} ")) {
            return true;
        }
        let p: Vec<&str> = e.split(' ').collect();
        // Verbo conjugado y, si acaso, un objeto corto en medio: "called it off".
        (2..=3).contains(&p.len())
            && script.iter().enumerate().any(|(i, w)| {
                base(w) == base(p[0])
                    && (0..=2).any(|gap| script.get(i + 1 + gap..i + gap + p.len()).is_some_and(|s| s.iter().zip(&p[1..]).all(|(a, b)| a == b)))
            })
    })
}

fn similar(a: &str, b: &str) -> bool {
    if a == b || base(a) == base(b) || a.len().min(b.len()) < 4 {
        return false;
    }
    let same_start = a.chars().take(2).eq(b.chars().take(2)) || a.chars().rev().take(4).eq(b.chars().rev().take(4));
    same_start && crate::dictation::distance(a, b) <= a.len().max(b.len()) / 3
}

const COMMON: &[&str] = &[
    "that", "this", "with", "have", "will", "from", "they", "what", "does", "would", "could", "about", "there", "their", "been", "were", "woman", "should", "very", "when", "than", "wants", "because",
];

pub fn of(q: &Question, user: Option<usize>) -> Option<Trap> {
    let u = user?;
    let ok = letter_index(&q.answer)?;
    if u == ok || q.guion.is_empty() {
        return None;
    }
    if let Some(code) = q.traps.get(u).filter(|c| !c.is_empty()) {
        return Some(Trap { code: code.clone(), sure: true, detail: None });
    }
    let script = words(&q.guion);
    // En charlas largas siempre hay negaciones: ahí no se puede deducir la causa.
    if script.len() > 60 {
        return None;
    }
    let guess = |code: &str, detail: Option<String>| Some(Trap { code: code.into(), sure: false, detail });
    if let Some((e, m)) = idiom(&script) {
        return guess("modismo", Some(format!("“{e}” significa {m}.")));
    }
    let content = |i: usize| -> Vec<String> {
        words(strip_letter(&q.options[i])).into_iter().filter(|w| w.len() >= 4 && !COMMON.contains(&w.as_str())).collect()
    };
    let right = content(ok);
    let echo: Vec<String> = content(u)
        .into_iter()
        .filter(|w| !right.contains(w))
        .filter_map(|w| {
            if script.contains(&w) {
                return Some(format!("“{w}”"));
            }
            script.iter().find(|s| similar(&w, s)).map(|s| format!("“{w}” (en el audio: “{s}”)"))
        })
        .collect();
    if !echo.is_empty() {
        return guess("sonido", Some(format!("Te pudo atraer {}.", echo.join(", "))));
    }
    let neg = ["not", "no", "never", "nobody", "none", "nothing", "neither", "nor", "hardly", "barely", "scarcely", "seldom", "rarely", "cannot"];
    if let Some(w) = script.iter().find(|w| neg.contains(&w.as_str()) || w.ends_with("n't")) {
        return guess("negacion", Some(format!("El audio dice “{w}”.")));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    fn q(script: &str, opts: [&str; 4]) -> Question {
        Question { guion: script.into(), options: opts.map(String::from).to_vec(), answer: "A".into(), ..Default::default() }
    }
    #[test]
    fn deduce() {
        let a = q("M: They had to call it off because of the weather.", ["A. It was canceled.", "B. Someone phoned.", "C. x", "D. y"]);
        assert_eq!(of(&a, Some(1)).unwrap().code, "modismo");
        let b = q("F: He was searching for an apartment.", ["A. He was looking for a place to live.", "B. He was working on his research.", "C. He is in the department.", "D. He ran."]);
        assert_eq!(of(&b, Some(2)).unwrap().code, "sonido");
        assert!(of(&b, Some(0)).is_none() && of(&b, Some(3)).is_none());
        let c = q("F: I hardly had time to eat.", ["A. She was busy.", "B. She enjoyed lunch.", "C. x", "D. y"]);
        assert_eq!(of(&c, Some(1)).unwrap().code, "negacion");
        let mut d = c.clone();
        d.traps = ["", "pasiva", "", ""].map(String::from).to_vec();
        assert!(of(&d, Some(1)).is_some_and(|t| t.sure && t.code == "pasiva"));
    }
}
