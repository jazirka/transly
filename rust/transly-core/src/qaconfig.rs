//! `qaconfig.ts`: що перекладач обрав про правила QA (діалог «Правила QA»). Живе в налаштуваннях проєкту як необов'язковий
//! об'єкт `qa`: проєкт, збережений до його появи, чи копія без нього отримує типові значення для кожного правила, яке не
//! згадано, а невідоме значення ігнорується. Кеш по об'єкту налаштувань (`WeakMap`) не переноситься.

use crate::js;
use crate::qarules::{all_rules, qa_rules_revision, CustomRule, QaRules, RuleSeverity, Typo, ELLIPSES};
use indexmap::IndexMap;
use serde_json::{json, Map, Value};
use std::collections::HashSet;

pub const APOSTROPHES: [&str; 4] = ["any", "’", "ʼ", "'"];

fn plain_sign(c: char) -> bool {
    !c.is_alphanumeric() && !c.is_whitespace() && !c.is_control()
}

/// Апостроф проєкту: `any` або один знак, що не літера й не пробіл (перекладач вписує який завгодно).
pub fn valid_apostrophe(a: &str) -> bool {
    APOSTROPHES.contains(&a) || (a.chars().count() == 1 && a.chars().all(plain_sign))
}

/// Лапки: один знак (однакові з обох боків) чи пара відкривальна-закривальна.
pub fn valid_quotes(q: &str) -> bool {
    let n = q.chars().count();
    (1..=2).contains(&n) && q.chars().all(plain_sign)
}

/// Власні правила з `qa.custom`: `[{ find: ["…"], replace, whole, level }]`.
fn custom_of(q: Option<&Value>) -> Vec<CustomRule> {
    let mut out = Vec::new();
    let Some(list) = q.and_then(|q| q.get("custom")).and_then(|c| c.as_array()) else { return out };
    for v in list.iter().take(200) {
        let find: Vec<String> = match v.get("find") {
            Some(Value::Array(a)) => a.iter().filter_map(|s| s.as_str()).map(String::from).collect(),
            Some(Value::String(s)) => s.split(',').map(|p| p.trim().to_string()).collect(),
            _ => Vec::new(),
        };
        let find: Vec<String> = find.into_iter().filter(|f| !f.is_empty() && js::len16(f) <= 80).take(20).collect();
        if find.is_empty() {
            continue;
        }
        let replace = v.get("replace").and_then(|r| r.as_str()).filter(|r| js::len16(r) <= 80).unwrap_or("").to_string();
        let whole = v.get("whole").and_then(|w| w.as_bool()).unwrap_or(false);
        let level = v.get("level").and_then(|l| l.as_str()).and_then(RuleSeverity::parse).unwrap_or(RuleSeverity::Warn);
        out.push(CustomRule { find, replace, whole, level });
    }
    out
}

/// Власні правила для редагування в інтерфейсі.
pub fn custom_rules(qa: Option<&Value>) -> Vec<CustomRule> {
    custom_of(qa)
}

/// `settings.qa` з цими власними правилами (порожній список прибирає ключ).
pub fn with_custom(q: Option<&Value>, rules: &[CustomRule]) -> Value {
    let mut out: Map<String, Value> = q.and_then(|q| q.as_object()).cloned().unwrap_or_default();
    if rules.is_empty() {
        out.shift_remove("custom");
    } else {
        let arr: Vec<Value> = rules.iter().map(|r| json!({ "find": r.find, "replace": r.replace, "whole": r.whole, "level": r.level.as_str() })).collect();
        out.insert("custom".into(), Value::Array(arr));
    }
    Value::Object(out)
}

fn build(q: Option<&Value>) -> QaRules {
    let mut sev: IndexMap<String, RuleSeverity> = IndexMap::new();
    for r in all_rules() {
        let v = q.and_then(|q| q.get("rules")).and_then(|r2| r2.get(r.id)).and_then(|v| v.as_str()).and_then(RuleSeverity::parse);
        sev.insert(r.id.to_string(), v.unwrap_or(r.def));
    }
    let mut keep: HashSet<String> = HashSet::new();
    if let Some(list) = q.and_then(|q| q.get("keep")).and_then(|k| k.as_array()) {
        for w in list {
            let t = w.as_str().map(|s| js::trim(s).to_lowercase()).unwrap_or_default();
            if !t.is_empty() && js::len16(&t) <= 40 {
                keep.insert(t);
            }
        }
    }
    let apostrophe = q.and_then(|q| q.get("apostrophe")).and_then(|a| a.as_str()).filter(|a| valid_apostrophe(a)).unwrap_or("any").to_string();
    let d = Typo::default();
    let quotes = q.and_then(|q| q.get("quotes")).and_then(|a| a.as_str()).filter(|a| valid_quotes(a)).unwrap_or(&d.quotes).to_string();
    let ellipsis = q.and_then(|q| q.get("ellipsis")).and_then(|a| a.as_str()).filter(|a| ELLIPSES.contains(a)).unwrap_or(&d.ellipsis).to_string();
    let typo = Typo { quotes, ellipsis };
    let custom = custom_of(q);
    let mut sorted: Vec<&String> = keep.iter().collect();
    sorted.sort_by(|a, b| js::cmp(a, b));
    // правила типографіки в підпис входять, лише коли їх вимкнено не всі чи вибір не типовий: підпис старих проєктів лишається тим самим
    let extra = all_rules().skip(crate::qarules::QA_RULES.len()).filter(|r| sev[r.id] != r.def).map(|r| format!("{}={}", r.id, sev[r.id].as_str())).collect::<Vec<_>>();
    let tail = if extra.is_empty() && typo == d { String::new() } else { format!("|t{},{}{}", extra.join(","), typo.quotes, typo.ellipsis) };
    let tail = if custom.is_empty() { tail } else { format!("{tail}|c{}", custom.iter().map(|c| format!("{}>{}>{}>{}", c.find.join("/"), c.replace, c.whole, c.level.as_str())).collect::<Vec<_>>().join(";")) };
    let sig = format!(
        "{}|{}|{apostrophe}|r{}{tail}",
        crate::qarules::QA_RULES.iter().map(|r| format!("{}={}", r.id, sev[r.id].as_str())).collect::<Vec<_>>().join(","),
        sorted.iter().map(|s| s.as_str()).collect::<Vec<_>>().join(","),
        qa_rules_revision()
    );
    QaRules { sev, keep, apostrophe, typo, custom, sig }
}

/// Правила QA проєкту, кожне поле перевірене й добране. `qa` — значення `settings.qa`, якщо воно є.
pub fn qa_of(qa: Option<&Value>) -> QaRules {
    match qa {
        Some(q) if q.is_object() => build(Some(q)),
        _ => build(None),
    }
}

/// Копія налаштувань з одним правилом на заданому рівні (типовий рівень зберігається як «не згадано»).
pub fn with_rule_level(q: Option<&Value>, id: &str, level: RuleSeverity) -> Value {
    let mut rules: Map<String, Value> = q.and_then(|q| q.get("rules")).and_then(|r| r.as_object()).cloned().unwrap_or_default();
    let def = crate::qarules::rule_by_id(id).map(|r| r.def);
    if Some(level) == def {
        rules.shift_remove(id);
    } else {
        rules.insert(id.to_string(), json!(level.as_str()));
    }
    let mut out: Map<String, Value> = q.and_then(|q| q.as_object()).cloned().unwrap_or_default();
    out.insert("rules".into(), Value::Object(rules.clone()));
    if rules.is_empty() {
        out.shift_remove("rules");
    }
    Value::Object(out)
}

/// Слова списку «залишати» одним текстом для редагування (по слову на рядок) і назад.
pub fn keep_to_text(keep: &[String]) -> String {
    keep.join("\n")
}
pub fn keep_from_text(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for w in text.split(|c: char| js::is_space(c) || c == ',' || c == ';') {
        let w = js::trim(w).to_lowercase();
        if !w.is_empty() && !out.contains(&w) {
            out.push(w);
        }
    }
    out.truncate(500);
    out
}
