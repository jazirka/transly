//! Пошук і заміна в перекладах (`core/findreplace.ts`).

use crate::project::{FileView, SavedProject};
use fancy_regex::Regex;
use serde::Serialize;

#[derive(Clone, Debug)]
pub struct FindOptions {
    pub find: String,
    pub replace: String,
    pub case_sensitive: bool,
    pub whole_word: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct FindMatch {
    pub file: String,
    pub key: String,
    pub source: String,
    pub before: String,
    pub after: String,
    pub count: usize,
}

fn esc(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    for c in s.chars() {
        if ".*+?^${}()|[]\\".contains(c) {
            o.push('\\');
        }
        o.push(c);
    }
    o
}

/// Візерунок для звичайного тексту (ніколи не регулярний вираз, набраний людиною): апостроф пишеться по-різному
/// (' ’ ʼ `), і будь-який знайде всі; ціле слово закінчується на пропуску чи знаку, а не на апострофі чи дефісі між літерами.
pub fn literal_pattern(find: &str, whole_word: bool, case_sensitive: bool) -> Regex {
    let mut body = String::new();
    for c in esc(find).chars() {
        if "'’ʼ`".contains(c) {
            body.push_str("['’ʼ`]");
        } else {
            body.push(c);
        }
    }
    let core = if whole_word {
        format!(r"(?<![\p{{L}}\p{{N}}])(?<![\p{{L}}\p{{N}}]['’ʼ`]){body}(?![\p{{L}}\p{{N}}])(?!['’ʼ`][\p{{L}}\p{{N}}])")
    } else {
        body
    };
    Regex::new(&format!("{}{core}", if case_sensitive { "" } else { "(?i)" })).expect("візерунок із літерального тексту")
}

/// Візерунок пошуку з необов'язковими «усіма формами слова». Без `forms` — як `literal_pattern`. З `forms` кожне слово запиту (від 4 літер)
/// шукається за коренем із закінченням до трьох літер: «опція» знайде «опції», «опцію», «опцією», але не «опціональний». Це наближення за закінченнями,
/// а не повний розбір відмінків: слова з чергуванням літер у корені («рука» — «руці») так не знаходяться.
pub fn search_pattern(find: &str, whole_word: bool, case_sensitive: bool, forms: bool) -> Regex {
    if !forms {
        return literal_pattern(find, whole_word, case_sensitive);
    }
    let apos = |s: &str| -> String { esc(s).chars().map(|c| if "'’ʼ`".contains(c) { "['’ʼ`]".to_string() } else { c.to_string() }).collect() };
    let parts: Vec<String> = find
        .split_whitespace()
        .map(|w| {
            let chars: Vec<char> = w.chars().collect();
            if chars.len() < 4 || !chars.iter().all(|c| c.is_alphabetic()) {
                return format!(r"{}(?![\p{{L}}\p{{N}}])", apos(w));
            }
            let mut stem = chars.len();
            while stem > 3 && chars.len() - stem < 2 && "аеєиіїоуюяьй".contains(chars[stem - 1].to_lowercase().next().unwrap_or(' ')) {
                stem -= 1;
            }
            format!(r"{}\p{{L}}{{0,3}}(?![\p{{L}}\p{{N}}])", apos(&chars[..stem].iter().collect::<String>()))
        })
        .collect();
    let core = format!(r"(?<![\p{{L}}\p{{N}}]){}", parts.join(r"\s+"));
    Regex::new(&format!("{}{core}", if case_sensitive { "" } else { "(?i)" })).expect("візерунок із літерального тексту")
}

/// Кожен переклад із цим текстом і те, чим він стане. Тут нічого не змінюється.
pub fn find_replace(views: &[FileView], saved: &SavedProject, o: &FindOptions, limit: usize) -> Vec<FindMatch> {
    let mut out = Vec::new();
    if o.find.is_empty() {
        return out;
    }
    let re = literal_pattern(&o.find, o.whole_word, o.case_sensitive);
    for v in views {
        let Some(ents) = saved.files.get(&v.name) else { continue };
        for u in &v.units {
            let Some(e) = ents.get(&u.key) else { continue };
            let t = &e.target;
            if t.is_empty() {
                continue;
            }
            let mut count = 0;
            let mut after = String::new();
            let mut last = 0;
            for m in re.find_iter(t).flatten() {
                count += 1;
                after.push_str(&t[last..m.start()]);
                after.push_str(&o.replace);
                last = m.end();
            }
            after.push_str(&t[last..]);
            if count > 0 {
                out.push(FindMatch { file: v.name.clone(), key: u.key.clone(), source: u.source.clone(), before: t.clone(), after, count });
                if out.len() >= limit {
                    return out;
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod search_pattern_tests {
    use super::*;
    fn hits(find: &str, text: &str, forms: bool) -> usize {
        search_pattern(find, false, false, forms).find_iter(text).flatten().count()
    }
    #[test]
    fn all_forms_follow_the_stem_but_not_other_words() {
        assert_eq!(hits("опція", "Опція, опції, опцію, опцією й опціях", true), 5);
        assert_eq!(hits("опція", "опціональний вибір", true), 0);
        assert_eq!(hits("опція", "опції", false), 0, "без форм — точне слово");
    }
    #[test]
    fn short_words_and_phrases_stay_literal() {
        assert_eq!(hits("так", "так, таки", true), 1);
        assert_eq!(hits("відкрий опції", "Відкрий опцію", true), 1);
    }
    #[test]
    fn without_forms_it_is_the_literal_pattern() {
        assert_eq!(hits("m'яч", "м'яч мʼяч", false), 0);
        assert_eq!(hits("м'яч", "м'яч мʼяч", false), 2);
    }
}
