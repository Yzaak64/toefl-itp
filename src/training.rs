//! Arma 10 preguntas de las habilidades más flojas.
use crate::data::{self, Skill};
use crate::progress::{AudioRef, Progress, key};
use crate::quiz::Item;
use std::collections::BTreeMap;
use std::path::Path;

const SKILLS: usize = 5;
const EACH: usize = 2;

/// Todas las preguntas que indican su habilidad.
pub fn pool(root: &Path) -> Vec<Item> {
    let d = root.join("Data");
    let cat = data::Catalog::load(root);
    let mut v = vec![];
    for (area, dir) in [("Estructura", "Structure"), ("Gramática", "Grammar"), ("Lectura", "Reading")] {
        for f in data::list(&d.join("Practice").join(dir), true, &["json"]) {
            let Ok(file) = data::read_json::<data::SkillFile>(&f.path) else { continue };
            for s in file.skills {
                let skill = Skill { area: area.into(), ..s.skill };
                for q in s.preguntas.into_iter().filter(|q| !q.question.is_empty() && !q.options.is_empty()) {
                    v.push(crate::quiz::skill_item(q, skill.clone()));
                }
            }
        }
    }
    for f in data::list(&d.join("Reading"), true, &["json"]) {
        if let Ok(file) = data::read_json::<data::ReadingFile>(&f.path) {
            v.extend(crate::quiz::reading_items(file, &cat).into_iter().filter(|i| i.skill.is_some()));
        }
    }
    for f in data::list_pairs(&d.join("Listening")) {
        let Ok(set) = data::load_listening(&f.path) else { continue };
        let path = set.audio.strip_prefix(root).unwrap_or(&set.audio).to_string_lossy().into_owned();
        for b in data::blocks(&set.questions) {
            for i in b.clone() {
                let q = set.questions[i].clone();
                let Some(skill) = cat.get("Listening", &q.skill) else { continue };
                let (from, to) = data::clip_of(&set, &b, i);
                v.push(Item { q, skill: Some(skill), audio: Some(AudioRef { path: path.clone(), from, to }), ..Default::default() });
            }
        }
    }
    v
}

/// Devuelve las preguntas y las habilidades elegidas.
pub fn pick(pool: Vec<Item>, p: &Progress) -> (Vec<Item>, Vec<Skill>) {
    let mut by: BTreeMap<String, Vec<Item>> = BTreeMap::new();
    for i in pool {
        let s = i.skill.as_ref().unwrap();
        by.entry(crate::progress::skill_key(&s.area, &s.skill)).or_default().push(i);
    }
    let mut order: Vec<(f32, usize, String)> = by
        .keys()
        .map(|k| {
            // Con pocos intentos la nota se acerca a 0.5: un solo fallo no la hunde.
            let s = p.skills.get(k).map_or(0.5, |s| {
                let l = &s.last[s.last.len().saturating_sub(10)..];
                (l.iter().filter(|x| **x).count() as f32 + 1.0) / (l.len() as f32 + 2.0)
            });
            (s, data::rand(1_000_000), k.clone())
        })
        .collect();
    order.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    let mut out = vec![];
    let mut skills = vec![];
    let mut sobran = vec![];
    for (_, _, k) in order.into_iter().take(SKILLS) {
        let mut v = by.remove(&k).unwrap();
        data::shuffle(&mut v);
        // Primero las que nunca salieron; después, las más antiguas.
        v.sort_by_key(|i| p.seen.get(&key(&i.q, i.passage.as_deref(), i.audio.as_ref())).copied().unwrap_or(0));
        skills.push(v[0].skill.clone().unwrap());
        let resto = v.split_off(EACH.min(v.len()));
        out.extend(v);
        sobran.push(resto.into_iter());
    }
    // Si una habilidad tiene pocas preguntas, se completa con las otras elegidas.
    while out.len() < SKILLS * EACH {
        let antes = out.len();
        for r in &mut sobran {
            if out.len() < SKILLS * EACH {
                out.extend(r.next());
            }
        }
        if out.len() == antes {
            break;
        }
    }
    data::shuffle(&mut out);
    (out, skills)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::progress::SkillStat;
    #[test]
    fn elige_lo_mas_flojo_y_no_repite() {
        let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let all = || pool(&root);
        let n = all().len();
        assert!(n > 400, "{n}");
        let mut p = Progress::default();
        for (k, last) in [("Gramática|25", vec![false; 5]), ("Lectura|05", vec![false, false, true]), ("Estructura|01", vec![true; 9])] {
            p.skills.insert(k.into(), SkillStat { last, ..Default::default() });
        }
        let mut vistas = std::collections::HashSet::new();
        for day in 1..=2 {
            let (items, skills) = pick(all(), &p);
            assert_eq!((items.len(), skills.len()), (10, 5));
            assert!(skills.iter().any(|s| s.area == "Gramática" && s.skill == "25"));
            assert!(skills.iter().any(|s| s.area == "Lectura" && s.skill == "5"));
            assert!(!skills.iter().any(|s| s.area == "Estructura" && s.skill == "1"));
            for i in items.iter().filter(|i| i.skill.as_ref().is_some_and(|s| s.area == "Gramática" && s.skill == "25")) {
                let k = key(&i.q, i.passage.as_deref(), i.audio.as_ref());
                assert!(vistas.insert(k.clone()), "repetida");
                p.seen.insert(k, day);
            }
        }
    }
}
