//! Спільне для тестів на золотих векторах.
#![allow(dead_code)]

use serde::de::DeserializeOwned;
use serde_json::Value;
use std::path::PathBuf;

pub struct Case {
    pub input: Value,
    pub output: Value,
}

/// Читає `tests/vectors/<module>.json` і повертає випадки функції `func`.
pub fn cases(module: &str, func: &str) -> Vec<Case> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/vectors").join(format!("{module}.json"));
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("немає векторів {}: {e} (запусти `npm run vectors` в app/)", path.display()));
    let all: Value = serde_json::from_str(&text).unwrap();
    let list = all.get(func).unwrap_or_else(|| panic!("у {module}.json немає {func}")).as_array().unwrap();
    assert!(!list.is_empty());
    list.iter().map(|c| Case { input: c["input"].clone(), output: c["output"].clone() }).collect()
}

pub fn get<T: DeserializeOwned>(v: &Value, key: &str) -> T {
    serde_json::from_value(v[key].clone()).unwrap_or_else(|e| panic!("поле {key}: {e}"))
}

pub fn to_value<T: serde::Serialize>(v: &T) -> Value {
    serde_json::to_value(v).unwrap()
}

/// Точна рівність JSON (порядок ключів об'єкта не враховується, порядок елементів масиву — так).
pub fn assert_same(what: &str, i: usize, input: &Value, got: &Value, want: &Value) {
    assert!(norm(got) == norm(want), "{what} #{i}\nвхід: {input}\nRust: {got}\nTS:   {want}");
}

/// Усі числа до f64: у JS `1` і `1.0` — те саме число, а `serde_json::Value` їх розрізняє.
fn norm(v: &Value) -> Value {
    match v {
        Value::Number(n) => serde_json::Number::from_f64(n.as_f64().unwrap()).map_or(Value::Null, Value::Number),
        Value::Array(a) => Value::Array(a.iter().map(norm).collect()),
        Value::Object(o) => Value::Object(o.iter().map(|(k, x)| (k.clone(), norm(x))).collect()),
        other => other.clone(),
    }
}

/// Чи є в тексті розрив, який новий перенос в режимі «лишати рядки перекладача» вважає залишком старого переносу й склеює (старий застосунок лишав):
/// слово, розірване дефісом наприкінці рядка («нічогі-↵сінько»), або розрив посеред фрази (рядок без розділового знака наприкінці, далі мала літера).
pub fn has_stranded_hyphen(text: &str) -> bool {
    let lines: Vec<&str> = text.split('\n').collect();
    lines.windows(2).any(|w| {
        let next_lower = first_visible(w[1]).is_some_and(char::is_lowercase);
        let hyphen = w[0].ends_with(['-', '\u{2010}', '\u{2011}', '\u{ad}']);
        let open_phrase = last_visible(w[0]).is_some_and(|c| c.is_alphanumeric());
        next_lower && (hyphen || open_phrase)
    })
}

/// Перший символ рядка без пробілів і кодів гри на початку (`\\C[2]`, `\\!`).
fn first_visible(line: &str) -> Option<char> {
    let mut it = line.chars().peekable();
    loop {
        match it.peek().copied() {
            Some(c) if c.is_whitespace() => {
                it.next();
            }
            Some('\\') => {
                it.next();
                if it.peek().is_some_and(|c| c.is_ascii_alphabetic()) {
                    while it.peek().is_some_and(|c| c.is_ascii_alphabetic()) {
                        it.next();
                    }
                    if it.peek() == Some(&'[') {
                        for c in it.by_ref() {
                            if c == ']' {
                                break;
                            }
                        }
                    }
                } else {
                    it.next();
                }
            }
            other => return other,
        }
    }
}

/// Останній символ рядка без пробілів і кодів гри наприкінці.
fn last_visible(line: &str) -> Option<char> {
    let t = line.trim_end();
    let t = regex_tail(t);
    t.chars().last()
}

fn regex_tail(mut t: &str) -> &str {
    loop {
        let before = t;
        t = t.trim_end();
        if let Some(i) = t.rfind('\\') {
            let tail = &t[i + 1..];
            let ok = tail.chars().next().is_some_and(|c| ".|!^<>{}$".contains(c)) && tail.chars().count() == 1
                || tail.chars().next().is_some_and(|c| c.is_ascii_alphabetic()) && tail.ends_with(']') && tail.contains('[');
            if ok {
                t = &t[..i];
            }
        }
        if t == before {
            return t;
        }
    }
}
