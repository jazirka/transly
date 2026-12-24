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

/// Чи є в тексті слово, розірване дефісом наприкінці рядка перед малою літерою («нічогі-↵сінько»). Навмисна розбіжність зі старим застосунком:
/// в режимі «лишати рядки перекладача» новий склеює такий уламок старого переносу, а старий лишав.
pub fn has_stranded_hyphen(text: &str) -> bool {
    let lines: Vec<&str> = text.split('\n').collect();
    lines.windows(2).any(|w| w[0].ends_with(['-', '\u{2010}', '\u{2011}', '\u{ad}']) && w[1].chars().next().is_some_and(char::is_lowercase))
}
