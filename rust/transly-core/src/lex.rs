//! Динамічний реляційний глосарій, етап 0: формат даних. Нічого не міняє в поведінці застосунку: лише типи, їх збереження в проєкті
//! й перевірки (цикли, стан зв'язку). План — `rust/GLOSSARY-PLAN.md`.
//!
//! Де що лежить у `project.json` (старі застосунки бачать це як невідомі поля й проносять без змін):
//! - `lex` (верхній рівень проєкту): сутності й правила — `Lex`;
//! - `terms[].id`, `terms[].ent` (у запису глосарія, невідомі поля `Value`): стабільний id запису й id сутності;
//! - `files[файл][ключ].cmp` (у `Entry.extra`): склад рядка — `Cmp`. Текст рядка (`target`) лишається звичайним текстом.

use crate::js;
use crate::project::SavedProject;
use indexmap::IndexMap;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::HashSet;

/// Версія розкладки `lex`; вища, ніж знає застосунок, → розділ читається лише як є (не міняється).
pub const LEX_VERSION: i64 = 1;
/// Найглибша вкладеність правил (правило в правилі).
pub const MAX_DEPTH: usize = 8;

/// Сутність: одна річ гри з багатьма представленнями (назва персонажа, ворога, частини тіла, ім'я мовця).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Entity {
    pub id: String,
    /// Вид: `character`, `enemy`, `bodypart`, `item`… (вільний рядок; правила посилаються на вид).
    pub kind: String,
    /// Ключ запису-основи глосарія (оригінал малими літерами): звідти береться переклад.
    pub name: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub aliases: Vec<String>,
    #[serde(default, deserialize_with = "crate::js::lenient_i64")]
    pub mt: i64,
    #[serde(flatten, default, skip_serializing_if = "Map::is_empty")]
    pub extra: Map<String, Value>,
}

/// Складова шаблону правила.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "t", rename_all = "lowercase")]
pub enum Slot {
    /// Буквальний текст: `[`, `]`, `: `.
    Lit { text: String },
    /// Запис чи сутність заданого виду (`kind`).
    Ref { kind: String },
    /// Інше правило (вкладений шаблон).
    Rule { id: String },
    /// Число з оригіналу.
    Num,
    /// Довільний фрагмент оригіналу, що копіюється як є.
    Free,
}

/// Де правило діє. Порожній список — «усюди».
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Scope {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub kinds: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub files: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub groups: Vec<String>,
}

/// Самостійне правило оформлення/структури.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Rule {
    pub id: String,
    pub name: String,
    pub slots: Vec<Slot>,
    #[serde(default, skip_serializing_if = "is_default_scope")]
    pub scope: Scope,
    /// Більше = раніше (за рівності обмежень).
    #[serde(default)]
    pub priority: i32,
    /// Правило, чиї слоти успадковуються, коли `slots` порожні.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<String>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub off: bool,
    #[serde(default, deserialize_with = "crate::js::lenient_i64")]
    pub mt: i64,
    #[serde(flatten, default, skip_serializing_if = "Map::is_empty")]
    pub extra: Map<String, Value>,
}

fn is_default_scope(s: &Scope) -> bool {
    *s == Scope::default()
}
fn is_false(b: &bool) -> bool {
    !*b
}

/// Розділ `lex` проєкту.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Lex {
    #[serde(default = "one")]
    pub version: i64,
    #[serde(default)]
    pub entities: IndexMap<String, Entity>,
    #[serde(default)]
    pub rules: IndexMap<String, Rule>,
    #[serde(flatten, default, skip_serializing_if = "Map::is_empty")]
    pub extra: Map<String, Value>,
}

fn one() -> i64 {
    1
}

impl Default for Lex {
    fn default() -> Self {
        Lex { version: LEX_VERSION, entities: IndexMap::new(), rules: IndexMap::new(), extra: Map::new() }
    }
}

/// Звідки береться частина складеного рядка.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "t", rename_all = "lowercase")]
pub enum PartRef {
    /// Запис глосарія за ключем (оригінал малими літерами) і, коли відомо, його `id`.
    Term { en: String, #[serde(default, skip_serializing_if = "Option::is_none")] id: Option<String> },
    /// Сутність.
    Entity { id: String },
    /// Буквальний текст правила (дужки, розділові знаки).
    Lit { text: String },
}

/// Частина складеного рядка: де в оригіналі (позиції в символах, `[початок, кінець)`), звідки переклад і ручні винятки.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Part {
    pub span: [usize; 2],
    #[serde(rename = "ref")]
    pub source: PartRef,
    /// Ручне перевизначення: цей текст замість успадкованого.
    #[serde(default, rename = "over", skip_serializing_if = "Option::is_none")]
    pub over: Option<String>,
    /// Від'єднано від глосарія: текст лишається, зміни запису його не чіпають.
    #[serde(default, skip_serializing_if = "is_false")]
    pub det: bool,
}

/// Склад рядка. Лежить у `Entry.extra["cmp"]`; є лише в складених рядках.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Cmp {
    /// Правило, за яким складено (немає — рядок складено лише з частин).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rule: Option<String>,
    pub parts: Vec<Part>,
    /// Хеш оригіналу, для якого записано склад: чужий оригінал на тому ж ключі (гру оновлено) → склад ігнорується.
    #[serde(rename = "srcHash")]
    pub src_hash: String,
    /// Хеш тексту, який дав рендер на момент запису: порівняння з поточним `target` показує ручні правки.
    #[serde(rename = "outHash")]
    pub out_hash: String,
    /// Заблоковано від автоматичних змін.
    #[serde(default, skip_serializing_if = "is_false")]
    pub lock: bool,
    /// Правила, вимкнені для цього рядка.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub off: Vec<String>,
    #[serde(flatten, default, skip_serializing_if = "Map::is_empty")]
    pub extra: Map<String, Value>,
}

/// Стан зв'язку рядка з глосарієм (окреме поняття від статусу перекладу).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum LinkState {
    /// Текст дорівнює рендеру: зміни запису оновлять його.
    Linked,
    /// Хоч одна частина перевизначена вручну.
    Overridden,
    /// Усі частини (чи текст) від'єднані.
    Detached,
    /// Заблоковано від автоматичних змін.
    Locked,
}

/// Стан зв'язку за складом і поточним текстом. Заблокований рядок — завжди `Locked`; текст, що не збігається з рендером
/// (правили руками), вважається перевизначенням.
pub fn link_state(c: &Cmp, current_target: &str) -> LinkState {
    if c.lock {
        return LinkState::Locked;
    }
    let ref_parts: Vec<&Part> = c.parts.iter().filter(|p| !matches!(p.source, PartRef::Lit { .. })).collect();
    if !ref_parts.is_empty() && ref_parts.iter().all(|p| p.det) {
        return LinkState::Detached;
    }
    if c.parts.iter().any(|p| p.over.is_some()) || js::hash_text(current_target) != c.out_hash {
        return LinkState::Overridden;
    }
    LinkState::Linked
}

/// Склад рядка зі збереженого запису; `None`, коли його нема чи він невпізнаваний (тоді рядок вважається звичайним).
pub fn cmp_of(extra: &Map<String, Value>) -> Option<Cmp> {
    extra.get("cmp").and_then(|v| serde_json::from_value(v.clone()).ok())
}

/// Записує склад у невідомі поля рядка (інші невідомі поля лишаються).
pub fn set_cmp(extra: &mut Map<String, Value>, c: &Cmp) {
    if let Ok(v) = serde_json::to_value(c) {
        extra.insert("cmp".into(), v);
    }
}

/// `lex` проєкту; нема чи зіпсований розділ → порожній (проєкт без нової системи працює як раніше).
pub fn lex_of(p: &SavedProject) -> Lex {
    p.extra.get("lex").and_then(|v| serde_json::from_value(v.clone()).ok()).unwrap_or_default()
}

/// Записує `lex` у проєкт. Розділ нової версії, ніж знає застосунок, не перезаписується.
pub fn set_lex(p: &mut SavedProject, lex: &Lex) -> Result<(), String> {
    if let Some(cur) = p.extra.get("lex").and_then(|v| v.get("version")).and_then(|v| v.as_i64()) {
        if cur > LEX_VERSION {
            return Err(format!("Розділ глосарія створено новішою версією застосунку ({cur}); його не змінено"));
        }
    }
    p.extra.insert("lex".into(), serde_json::to_value(lex).map_err(|e| e.to_string())?);
    Ok(())
}

/// `id` запису глосарія (невідоме поле `id`); `None`, коли ще не присвоєно.
pub fn term_id(term: &Value) -> Option<String> {
    term.get("id").and_then(|v| v.as_str()).map(String::from)
}

/// `id` сутності запису (поле `ent`).
pub fn term_entity(term: &Value) -> Option<String> {
    term.get("ent").and_then(|v| v.as_str()).map(String::from)
}

/// Новий id: префікс (`t` запис, `e` сутність, `r` правило) і випадкова частина, що приходить ззовні (тести детерміновані).
pub fn make_id(prefix: char, rand: u64) -> String {
    let mut n = rand;
    let mut s = String::new();
    for _ in 0..6 {
        s.push(char::from_digit((n % 36) as u32, 36).unwrap_or('0'));
        n /= 36;
    }
    format!("{prefix}:{s}")
}

/// Цикл серед правил (правило посилається на себе прямо чи через інші) або занадто глибока вкладеність. Повертає шлях `id`.
pub fn find_cycle(rules: &IndexMap<String, Rule>) -> Option<Vec<String>> {
    fn deps(r: &Rule) -> Vec<&str> {
        let mut v: Vec<&str> = r.slots.iter().filter_map(|s| if let Slot::Rule { id } = s { Some(id.as_str()) } else { None }).collect();
        if let Some(p) = &r.parent {
            v.push(p.as_str());
        }
        v
    }
    fn walk<'a>(id: &'a str, rules: &'a IndexMap<String, Rule>, stack: &mut Vec<&'a str>, done: &mut HashSet<&'a str>) -> Option<Vec<String>> {
        if let Some(at) = stack.iter().position(|s| *s == id) {
            let mut path: Vec<String> = stack[at..].iter().map(|s| s.to_string()).collect();
            path.push(id.to_string());
            return Some(path);
        }
        if stack.len() >= MAX_DEPTH {
            let mut path: Vec<String> = stack.iter().map(|s| s.to_string()).collect();
            path.push(id.to_string());
            return Some(path);
        }
        if done.contains(id) {
            return None;
        }
        let r = rules.get(id)?;
        stack.push(id);
        for d in deps(r) {
            if let Some(p) = walk(d, rules, stack, done) {
                return Some(p);
            }
        }
        stack.pop();
        done.insert(id);
        None
    }
    let mut done = HashSet::new();
    for id in rules.keys() {
        if let Some(p) = walk(id, rules, &mut Vec::new(), &mut done) {
            return Some(p);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::{deserialize, empty_project, serialize};
    use serde_json::json;

    fn rule(id: &str, slots: Vec<Slot>) -> Rule {
        Rule { id: id.into(), name: id.into(), slots, scope: Scope::default(), priority: 0, parent: None, off: false, mt: 1, extra: Map::new() }
    }

    fn sample_lex() -> Lex {
        let mut l = Lex::default();
        l.entities.insert("e:aaaaaa".into(), Entity { id: "e:aaaaaa".into(), kind: "enemy".into(), name: "guard".into(), aliases: vec!["watchman".into()], mt: 5, extra: Map::new() });
        l.rules.insert(
            "r:bbbbbb".into(),
            Rule { scope: Scope { kinds: vec!["enemy".into()], files: vec!["Enemies.json".into()], groups: vec![] }, priority: 3, ..rule("r:bbbbbb", vec![Slot::Ref { kind: "enemy".into() }, Slot::Lit { text: " [".into() }, Slot::Ref { kind: "bodypart".into() }, Slot::Lit { text: "]".into() }]) },
        );
        l
    }

    #[test]
    fn lex_survives_a_project_round_trip_and_old_apps_keep_it_as_an_unknown_field() {
        let mut p = empty_project("T", "en", "uk");
        set_lex(&mut p, &sample_lex()).unwrap();
        let text = serialize(&p);
        assert!(text.contains("\"lex\""), "розділ записано у файл проєкту");
        let back = deserialize(&text, Some(1)).unwrap();
        assert_eq!(lex_of(&back), sample_lex(), "після читання назад той самий вміст");
        // проєкт без `lex` працює як раніше
        assert_eq!(lex_of(&empty_project("T", "en", "uk")), Lex::default());
    }

    #[test]
    fn unknown_fields_in_lex_and_rules_pass_through() {
        let raw = json!({"version": 1, "entities": {}, "rules": {"r:x": {"id": "r:x", "name": "x", "slots": [{"t": "num"}], "future": {"a": 1}}}, "later": [1, 2]});
        let l: Lex = serde_json::from_value(raw.clone()).unwrap();
        assert_eq!(l.rules["r:x"].extra["future"], json!({"a": 1}));
        let again = serde_json::to_value(&l).unwrap();
        assert_eq!(again["later"], json!([1, 2]));
        assert_eq!(again["rules"]["r:x"]["future"], json!({"a": 1}));
    }

    #[test]
    fn a_lex_from_a_newer_app_is_never_overwritten() {
        let mut p = empty_project("T", "en", "uk");
        p.extra.insert("lex".into(), json!({"version": 99, "entities": {}, "rules": {}}));
        assert!(set_lex(&mut p, &Lex::default()).is_err());
        assert_eq!(p.extra["lex"]["version"], json!(99));
    }

    #[test]
    fn a_composition_is_kept_in_the_row_extra_next_to_other_unknown_fields() {
        let c = Cmp {
            rule: Some("r:bbbbbb".into()),
            parts: vec![
                Part { span: [0, 5], source: PartRef::Term { en: "guard".into(), id: Some("t:111111".into()) }, over: None, det: false },
                Part { span: [5, 7], source: PartRef::Lit { text: " [".into() }, over: None, det: false },
                Part { span: [7, 12], source: PartRef::Term { en: "torso".into(), id: None }, over: Some("Торс".into()), det: false },
            ],
            src_hash: js::hash_text("Guard [Torso]"),
            out_hash: js::hash_text("Вартовий [Торс]"),
            lock: false,
            off: vec![],
            extra: Map::new(),
        };
        let mut extra: Map<String, Value> = Map::new();
        extra.insert("other".into(), json!(true));
        set_cmp(&mut extra, &c);
        assert_eq!(cmp_of(&extra), Some(c));
        assert_eq!(extra["other"], json!(true));
        assert_eq!(cmp_of(&Map::new()), None);
        // невпізнаваний склад — звичайний рядок, а не помилка
        let mut bad = Map::new();
        bad.insert("cmp".into(), json!({"parts": 5}));
        assert_eq!(cmp_of(&bad), None);
    }

    #[test]
    fn a_composition_travels_with_the_entry_through_the_merge() {
        use crate::merge::merge_entry;
        use crate::model::{Entry, Status};
        let mut a = Entry::blank();
        a.target = "Вартовий [Тулуб]".into();
        a.status = Status::Draft;
        a.mt = 10;
        let c = Cmp { rule: None, parts: vec![], src_hash: "s".into(), out_hash: "o".into(), lock: true, off: vec![], extra: Map::new() };
        set_cmp(&mut a.extra, &c);
        let mut b = Entry::blank();
        b.target = "Вартовий".into();
        b.mt = 5;
        let m = merge_entry(&a, &b);
        assert_eq!(cmp_of(&m.extra), Some(c), "склад новішого запису їде разом із ним");
        // комутативність
        assert_eq!(merge_entry(&b, &a), m);
    }

    #[test]
    fn link_state_is_separate_from_translation_status() {
        let text = "Вартовий [Тулуб]";
        let mk = |over: Option<&str>, det: bool, lock: bool, out: &str| Cmp {
            rule: None,
            parts: vec![
                Part { span: [0, 5], source: PartRef::Term { en: "guard".into(), id: None }, over: over.map(String::from), det },
                Part { span: [5, 6], source: PartRef::Lit { text: " ".into() }, over: None, det: false },
            ],
            src_hash: "s".into(),
            out_hash: js::hash_text(out),
            lock,
            off: vec![],
            extra: Map::new(),
        };
        assert_eq!(link_state(&mk(None, false, false, text), text), LinkState::Linked);
        assert_eq!(link_state(&mk(Some("Сторож"), false, false, text), text), LinkState::Overridden, "перевизначена частина");
        assert_eq!(link_state(&mk(None, false, false, text), "Вартовий (Тулуб)"), LinkState::Overridden, "текст правили руками");
        assert_eq!(link_state(&mk(None, true, false, text), text), LinkState::Detached);
        assert_eq!(link_state(&mk(None, true, true, text), text), LinkState::Locked, "блокування сильніше за все");
    }

    #[test]
    fn rule_cycles_and_runaway_nesting_are_found() {
        let mut m: IndexMap<String, Rule> = IndexMap::new();
        m.insert("a".into(), rule("a", vec![Slot::Rule { id: "b".into() }]));
        m.insert("b".into(), rule("b", vec![Slot::Rule { id: "c".into() }]));
        m.insert("c".into(), rule("c", vec![Slot::Lit { text: "x".into() }]));
        assert_eq!(find_cycle(&m), None);
        m.insert("c".into(), rule("c", vec![Slot::Rule { id: "a".into() }]));
        let cyc = find_cycle(&m).expect("цикл a→b→c→a");
        assert_eq!(cyc.first(), cyc.last());
        // правило, що посилається на себе, і успадкування по колу
        let mut s: IndexMap<String, Rule> = IndexMap::new();
        s.insert("s".into(), rule("s", vec![Slot::Rule { id: "s".into() }]));
        assert!(find_cycle(&s).is_some());
        let mut p: IndexMap<String, Rule> = IndexMap::new();
        p.insert("x".into(), Rule { parent: Some("y".into()), ..rule("x", vec![]) });
        p.insert("y".into(), Rule { parent: Some("x".into()), ..rule("y", vec![]) });
        assert!(find_cycle(&p).is_some());
        // занадто довгий ланцюжок без циклу теж відхиляється
        let mut long: IndexMap<String, Rule> = IndexMap::new();
        for i in 0..12 {
            let slots = if i < 11 { vec![Slot::Rule { id: format!("n{}", i + 1) }] } else { vec![Slot::Num] };
            long.insert(format!("n{i}"), rule(&format!("n{i}"), slots));
        }
        assert!(find_cycle(&long).is_some(), "вкладеність понад {MAX_DEPTH}");
        // посилання на неіснуюче правило — не цикл
        let mut missing: IndexMap<String, Rule> = IndexMap::new();
        missing.insert("m".into(), rule("m", vec![Slot::Rule { id: "nope".into() }]));
        assert_eq!(find_cycle(&missing), None);
    }

    #[test]
    fn ids_are_stable_and_carry_their_kind() {
        assert_eq!(make_id('t', 0), "t:000000");
        assert_eq!(make_id('r', 36), "r:010000");
        assert_ne!(make_id('e', 1), make_id('e', 2));
        assert_eq!(term_id(&json!({"en": "guard", "id": "t:abc123"})), Some("t:abc123".into()));
        assert_eq!(term_id(&json!({"en": "guard"})), None);
        assert_eq!(term_entity(&json!({"en": "guard", "ent": "e:aaaaaa"})), Some("e:aaaaaa".into()));
    }
}
