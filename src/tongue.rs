//! What the words of a song mean in another language. Google is asked once about each song, and the answer is kept.
use crate::{online, sound::Tried};
use serde_json::Value;
use std::{collections::HashMap, fs, path::Path};

/// What people call them, and what Google does.
pub const ALL: [(&str, &str); 9] =
    [("Off", ""), ("العربية", "ar"), ("English", "en"), ("Français", "fr"), ("Deutsch", "de"), ("Español", "es"), ("Italiano", "it"), ("Türkçe", "tr"), ("Русский", "ru")];
/// So many letters at once.
const MUCH: usize = 3000;

fn coded(s: &str) -> String {
    s.bytes().map(|b| if b.is_ascii_alphanumeric() { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}
/// The lines of an answer, and the language it thinks they were in.
fn lines_of(v: &Value) -> (Vec<String>, &str) {
    let text: String = v[0].as_array().into_iter().flatten().filter_map(|s| s[0].as_str()).collect();
    (text.split('\n').map(|l| l.trim().to_owned()).collect(), v[2].as_str().unwrap_or_default())
}
/// One for each line, and nothing where there is nothing to say.
pub fn meaning(dir: &Path, lines: &[String], to: &str) -> Tried<Vec<String>> {
    let sum = lines.iter().flat_map(|l| l.bytes().chain(*b"\n")).fold(0xcbf29ce484222325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100000001b3));
    let file = dir.join("meanings").join(format!("{sum:016x}.{to}.json"));
    if let Some(all) = fs::read(&file).ok().and_then(|b| serde_json::from_slice::<Vec<String>>(&b).ok()).filter(|a| a.len() == lines.len()) {
        return Ok(all);
    }
    // A chorus is only asked about once.
    let mut each: Vec<&str> = vec![];
    for l in lines.iter().filter(|l| l.chars().any(char::is_alphabetic)) {
        if !each.contains(&&l[..]) {
            each.push(l);
        }
    }
    let mut known = HashMap::new();
    let mut rest = &each[..];
    while !rest.is_empty() {
        let mut size = 0;
        let many = rest.iter().take_while(|l| (size += l.len(), size < MUCH).1).count().max(1);
        let (some, more) = rest.split_at(many);
        let form = format!("q={}", coded(&some.join("\n")));
        let answer = online::post(&format!("https://translate.googleapis.com/translate_a/single?client=gtx&sl=auto&tl={to}&dt=t"), &form)?;
        let answer: Value = serde_json::from_slice(&answer)?;
        let (new, from) = lines_of(&answer);
        if new.len() != some.len() {
            return Err("the lines do not fit".into());
        }
        if from != to {
            known.extend(some.iter().copied().zip(new));
        }
        rest = more;
    }
    let same = |a: &str, b: &str| a.to_lowercase() == b.to_lowercase();
    let all: Vec<String> = lines.iter().map(|l| known.get(&l[..]).filter(|m| !same(m, l)).cloned().unwrap_or_default()).collect();
    fs::create_dir_all(dir.join("meanings"))?;
    fs::write(file, serde_json::to_vec(&all)?)?;
    Ok(all)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn an_answer_has_its_lines() {
        let v: Value = serde_json::from_str(r#"[[["مرحبا\n","Hello\n",null],["كيف حالك","how are you",null]],null,"en"]"#).unwrap();
        assert_eq!(lines_of(&v), (vec!["مرحبا".to_owned(), "كيف حالك".to_owned()], "en"));
        assert_eq!(coded("a b\nä"), "a%20b%0A%C3%A4");
    }
}
