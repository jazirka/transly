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
    /// Буквальний текст: `[`, `]`, `: `. `text` шукається в оригіналі, `dst` (коли задано) ставиться в переклад замість нього:
    /// так зміна оформлення («[ ]» → «( )») не торкається розпізнавання оригіналу.
    Lit {
        text: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        dst: Option<String>,
    },
    /// Запис чи сутність заданого виду (`kind`; порожній — будь-який запис); `case` — регістр перекладу.
    Ref {
        kind: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        case: Option<Case>,
    },
    /// Інше правило (вкладений шаблон).
    Rule { id: String },
    /// Кілька підряд вкладених правил із роздільником (`sep` в оригіналі, `dst` у перекладі).
    Many {
        id: String,
        sep: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        dst: Option<String>,
    },
    /// Число з оригіналу.
    Num,
    /// Довільний фрагмент оригіналу, що копіюється як є.
    Free,
}

/// Регістр перекладу складової.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Case {
    /// Як у записі глосарія.
    Keep,
    Lower,
    Upper,
    /// Перша літера велика, решта як є.
    Capital,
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
    /// Порядок складових у перекладі: індекси слотів (порожній — як в оригіналі). «A [B]» → «B (A)» — `[2, 1, 0]` тощо.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub order: Vec<usize>,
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

/// Присвоює `id` записам глосарія, що його ще не мають (тих, що вже мають, не чіпає). Повертає, скільком присвоєно. Викликається
/// «ліниво», коли запис уперше потрібен системі (не при кожному відкритті проєкту), щоб не міняти проєкт без причини.
pub fn ensure_term_ids(p: &mut SavedProject, rand: &mut impl FnMut() -> u32) -> usize {
    let mut used: HashSet<String> = p.terms.iter().filter_map(term_id).collect();
    let mut n = 0;
    for t in p.terms.iter_mut() {
        let Some(o) = t.as_object_mut() else { continue };
        if o.get("id").and_then(|v| v.as_str()).is_some() {
            continue;
        }
        let id = loop {
            let c = make_id('t', ((rand() as u64) << 16) ^ rand() as u64);
            if used.insert(c.clone()) {
                break c;
            }
        };
        o.insert("id".into(), Value::String(id));
        n += 1;
    }
    n
}

fn en_key(term: &Value) -> String {
    term.get("en").and_then(|v| v.as_str()).map(|s| js::trim(s).to_lowercase()).unwrap_or_default()
}

/// Запис за `id`.
pub fn term_by_id<'a>(p: &'a SavedProject, id: &str) -> Option<&'a Value> {
    p.terms.iter().find(|t| term_id(t).as_deref() == Some(id))
}

/// Створює сутність заданого виду з запису-основи (за ключем `en`) і прив'язує запис до неї (`ent`); якщо запис уже має
/// сутність, повертає її. `None`, коли запису нема. Запису без `id` присвоюється.
pub fn ensure_entity(p: &mut SavedProject, kind: &str, term_en: &str, now: i64, rand: &mut impl FnMut() -> u32) -> Option<String> {
    let key = js::trim(term_en).to_lowercase();
    let pos = p.terms.iter().position(|t| en_key(t) == key)?;
    if let Some(e) = term_entity(&p.terms[pos]) {
        return Some(e);
    }
    ensure_term_ids(p, rand);
    let mut lex = lex_of(p);
    let id = loop {
        let c = make_id('e', ((rand() as u64) << 16) ^ rand() as u64);
        if !lex.entities.contains_key(&c) {
            break c;
        }
    };
    lex.entities.insert(id.clone(), Entity { id: id.clone(), kind: kind.to_string(), name: key, aliases: vec![], mt: now, extra: Map::new() });
    set_lex(p, &lex).ok()?;
    p.terms[pos].as_object_mut()?.insert("ent".into(), Value::String(id.clone()));
    Some(id)
}

/// Детермінований порядок двох значень JSON за їхнім текстом (однаковий на всіх пристроях).
fn json_gt(x: &Value, y: &Value) -> bool {
    let (sx, sy) = (x.to_string(), y.to_string());
    sx > sy
}

fn newer_json<T: Serialize + Clone>(a: &T, b: &T, mt_a: i64, mt_b: i64) -> T {
    // новіша правка перемагає; за рівності — детермінований вибір за текстом JSON (однаковий на всіх пристроях)
    if mt_a != mt_b {
        return if mt_b > mt_a { b.clone() } else { a.clone() };
    }
    let (sa, sb) = (serde_json::to_string(a).unwrap_or_default(), serde_json::to_string(b).unwrap_or_default());
    if sb > sa { b.clone() } else { a.clone() }
}

/// Злиття двох копій розділу `lex` (дві копії проєкту на різних пристроях). Сутності й правила об'єднуються за `id`, при розбіжності
/// перемагає новіша правка (`mt`), записи старші за межу скидання (`epoch`) відкидаються. Операція комутативна, асоціативна й
/// ідемпотентна (як злиття рядків). Складовий розділ новішої версії, ніж знає застосунок, не зливається: лишається той, що новіший.
pub fn merge_lex(a: &Value, b: &Value, epoch: i64) -> Value {
    let va = a.get("version").and_then(|v| v.as_i64()).unwrap_or(1);
    let vb = b.get("version").and_then(|v| v.as_i64()).unwrap_or(1);
    if va > LEX_VERSION || vb > LEX_VERSION {
        // чужу розкладку не чіпаємо: лишається та, що з вищою версією (за рівності — детермінований вибір за текстом)
        return if va != vb { if va > vb { a.clone() } else { b.clone() } } else if json_gt(b, a) { b.clone() } else { a.clone() };
    }
    let (Ok(la), Ok(lb)) = (serde_json::from_value::<Lex>(a.clone()), serde_json::from_value::<Lex>(b.clone())) else {
        // одна з копій зіпсована: беремо ту, що читається (чи детермінований вибір)
        return if serde_json::from_value::<Lex>(a.clone()).is_ok() { a.clone() } else { b.clone() };
    };
    let mut out = Lex { version: la.version.max(lb.version), ..Lex::default() };
    for (src_a, src_b) in [(&la.entities, &lb.entities)] {
        let mut ids: Vec<&String> = src_a.keys().chain(src_b.keys()).collect();
        ids.sort();
        ids.dedup();
        for id in ids {
            let v = match (src_a.get(id), src_b.get(id)) {
                (Some(x), Some(y)) => newer_json(x, y, x.mt, y.mt),
                (Some(x), None) => x.clone(),
                (None, Some(y)) => y.clone(),
                (None, None) => continue,
            };
            if v.mt > epoch {
                out.entities.insert(id.clone(), v);
            }
        }
    }
    let mut ids: Vec<&String> = la.rules.keys().chain(lb.rules.keys()).collect();
    ids.sort();
    ids.dedup();
    for id in ids {
        let v = match (la.rules.get(id), lb.rules.get(id)) {
            (Some(x), Some(y)) => newer_json(x, y, x.mt, y.mt),
            (Some(x), None) => x.clone(),
            (None, Some(y)) => y.clone(),
            (None, None) => continue,
        };
        if v.mt > epoch {
            out.rules.insert(id.clone(), v);
        }
    }
    // невідомі поля розділу: об'єднання, за конфлікту — детермінований вибір за текстом
    let mut keys: Vec<&String> = la.extra.keys().chain(lb.extra.keys()).collect();
    keys.sort();
    keys.dedup();
    for k in keys {
        let v = match (la.extra.get(k), lb.extra.get(k)) {
            (Some(x), Some(y)) => if json_gt(y, x) { y.clone() } else { x.clone() },
            (Some(x), None) => x.clone(),
            (None, Some(y)) => y.clone(),
            (None, None) => continue,
        };
        out.extra.insert(k.clone(), v);
    }
    serde_json::to_value(&out).unwrap_or_else(|_| a.clone())
}

/// Рядок проєкту: файл і ключ.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct DepRow {
    pub file: String,
    pub key: String,
    pub state: LinkState,
}

/// Від чого й від кого залежить запис глосарія (все рахується зі складів рядків і правил, нічого не зберігається окремо).
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct TermDeps {
    /// Рядки, складені з цього запису (прямо чи через його сутність), зі станом зв'язку.
    pub rows: Vec<DepRow>,
    /// Правила, що можуть використати запис (за видом запису чи сутності).
    pub rules: Vec<String>,
    /// Сутність запису, якщо є.
    pub entity: Option<String>,
}

/// Залежності запису за ключем `en` (будь-який регістр). Порожні, коли запису нема.
pub fn term_deps(p: &SavedProject, en: &str) -> TermDeps {
    let key = js::trim(en).to_lowercase();
    let Some(term) = p.terms.iter().find(|t| en_key(t) == key) else { return TermDeps::default() };
    let id = term_id(term);
    let ent = term_entity(term);
    let lex = lex_of(p);
    let kind = term.get("kind").and_then(|v| v.as_str()).map(String::from).or_else(|| ent.as_ref().and_then(|e| lex.entities.get(e)).map(|e| e.kind.clone()));
    let mut rows = Vec::new();
    for (file, entries) in &p.files {
        for (k, e) in entries {
            let Some(c) = cmp_of(&e.extra) else { continue };
            let hit = c.parts.iter().any(|part| match &part.source {
                PartRef::Term { en: pe, id: pid } => (id.is_some() && *pid == id) || js::trim(pe).to_lowercase() == key,
                PartRef::Entity { id: eid } => ent.as_deref() == Some(eid.as_str()),
                PartRef::Lit { .. } => false,
            });
            if hit {
                rows.push(DepRow { file: file.clone(), key: k.clone(), state: link_state(&c, &e.target) });
            }
        }
    }
    let rules = match kind {
        Some(kd) => lex.rules.values().filter(|r| !r.off && r.slots.iter().any(|s| matches!(s, Slot::Ref { kind, .. } if *kind == kd))).map(|r| r.id.clone()).collect(),
        None => vec![],
    };
    TermDeps { rows, rules, entity: ent }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::{deserialize, empty_project, serialize};
    use serde_json::json;

    fn rule(id: &str, slots: Vec<Slot>) -> Rule {
        Rule { id: id.into(), name: id.into(), slots, scope: Scope::default(), order: vec![], priority: 0, parent: None, off: false, mt: 1, extra: Map::new() }
    }

    fn sample_lex() -> Lex {
        let mut l = Lex::default();
        l.entities.insert("e:aaaaaa".into(), Entity { id: "e:aaaaaa".into(), kind: "enemy".into(), name: "guard".into(), aliases: vec!["watchman".into()], mt: 5, extra: Map::new() });
        l.rules.insert(
            "r:bbbbbb".into(),
            Rule { scope: Scope { kinds: vec!["enemy".into()], files: vec!["Enemies.json".into()], groups: vec![] }, priority: 3, ..rule("r:bbbbbb", vec![Slot::Ref { kind: "enemy".into(), case: None }, Slot::Lit { text: " [".into(), dst: None }, Slot::Ref { kind: "bodypart".into(), case: None }, Slot::Lit { text: "]".into(), dst: None }]) },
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
        m.insert("c".into(), rule("c", vec![Slot::Lit { text: "x".into(), dst: None }]));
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

    fn project_with_terms() -> SavedProject {
        let mut p = empty_project("T", "en", "uk");
        p.terms = vec![json!({"en": "guard", "uk": "Вартовий", "mt": 1, "kind": "enemy"}), json!({"en": "torso", "uk": "Тулуб", "mt": 1, "kind": "bodypart"}), json!({"en": "head", "uk": "Голова", "mt": 1, "id": "t:keep00"})];
        p
    }

    fn seq() -> impl FnMut() -> u32 {
        let mut n = 7u32;
        move || {
            n = n.wrapping_mul(1664525).wrapping_add(1013904223);
            n >> 8
        }
    }

    #[test]
    fn term_ids_are_assigned_once_and_survive_renames_and_saves() {
        let mut p = project_with_terms();
        let mut r = seq();
        assert_eq!(ensure_term_ids(&mut p, &mut r), 2, "лише тим, що без id");
        assert_eq!(term_id(&p.terms[2]).as_deref(), Some("t:keep00"), "наявний id не чіпаємо");
        let ids: HashSet<String> = p.terms.iter().filter_map(term_id).collect();
        assert_eq!(ids.len(), 3, "усі різні");
        assert_eq!(ensure_term_ids(&mut p, &mut r), 0, "вдруге нічого");
        // перейменування запису (en змінюється) лишає id
        let id = term_id(&p.terms[0]).unwrap();
        crate::termedit::save_term(&mut p, &crate::termedit::TermForm { en: "sentinel".into(), uk: "Вартовий".into(), ..Default::default() }, 5, Some("guard")).unwrap();
        assert_eq!(term_by_id(&p, &id).and_then(|t| t.get("en")).and_then(|v| v.as_str()), Some("sentinel"));
    }

    #[test]
    fn an_entity_is_created_once_and_linked_to_its_term() {
        let mut p = project_with_terms();
        let mut r = seq();
        let e = ensure_entity(&mut p, "enemy", "Guard", 9, &mut r).expect("сутність");
        assert_eq!(ensure_entity(&mut p, "enemy", "guard", 10, &mut r), Some(e.clone()), "вдруге та сама");
        let lex = lex_of(&p);
        assert_eq!(lex.entities[&e].kind, "enemy");
        assert_eq!(lex.entities[&e].name, "guard");
        assert_eq!(term_entity(&p.terms[0]), Some(e));
        assert!(term_id(&p.terms[0]).is_some(), "запису присвоєно id");
        assert_eq!(ensure_entity(&mut p, "enemy", "нема такого", 11, &mut r), None);
    }

    #[test]
    fn term_dependencies_are_read_from_row_compositions_and_rules() {
        use crate::model::{Entry, Status};
        let mut p = project_with_terms();
        let mut r = seq();
        let ent = ensure_entity(&mut p, "enemy", "guard", 1, &mut r).unwrap();
        let mut lex = lex_of(&p);
        lex.rules.insert("r:one".into(), rule("r:one", vec![Slot::Ref { kind: "enemy".into(), case: None }, Slot::Lit { text: " [".into(), dst: None }, Slot::Ref { kind: "bodypart".into(), case: None }, Slot::Lit { text: "]".into(), dst: None }]));
        lex.rules.insert("r:off".into(), Rule { off: true, ..rule("r:off", vec![Slot::Ref { kind: "enemy".into(), case: None }]) });
        set_lex(&mut p, &lex).unwrap();
        let mk_row = |target: &str, parts: Vec<Part>, lock: bool| {
            let mut e = Entry::blank();
            e.target = target.into();
            e.status = Status::Draft;
            let c = Cmp { rule: Some("r:one".into()), parts, src_hash: "s".into(), out_hash: js::hash_text(target), lock, off: vec![], extra: Map::new() };
            set_cmp(&mut e.extra, &c);
            e
        };
        let by_term = vec![Part { span: [0, 5], source: PartRef::Term { en: "Guard".into(), id: None }, over: None, det: false }];
        let by_entity = vec![Part { span: [0, 5], source: PartRef::Entity { id: ent }, over: None, det: false }];
        let other = vec![Part { span: [0, 5], source: PartRef::Term { en: "torso".into(), id: None }, over: None, det: false }];
        let mut files = IndexMap::new();
        let mut f: crate::model::Translations = IndexMap::new();
        f.insert("[1].name".into(), mk_row("Вартовий [Тулуб]", by_term, false));
        f.insert("[2].name".into(), mk_row("Вартовий [Голова]", by_entity, true));
        f.insert("[3].name".into(), mk_row("Тулуб", other, false));
        f.insert("[4].name".into(), Entry::blank());
        files.insert("Enemies.json".to_string(), f);
        p.files = files;
        let d = term_deps(&p, "GUARD");
        assert_eq!(d.rows.iter().map(|r| (r.key.as_str(), r.state)).collect::<Vec<_>>(), vec![("[1].name", LinkState::Linked), ("[2].name", LinkState::Locked)]);
        assert_eq!(d.rules, vec!["r:one".to_string()], "вимкнене правило не рахується");
        assert!(d.entity.is_some());
        assert_eq!(term_deps(&p, "нема"), TermDeps::default());
    }


    fn lex_with(entities: &[(&str, &str, i64)], rules: &[(&str, i64, bool)]) -> Value {
        let mut l = Lex::default();
        for (id, name, mt) in entities {
            l.entities.insert((*id).into(), Entity { id: (*id).into(), kind: "enemy".into(), name: (*name).into(), aliases: vec![], mt: *mt, extra: Map::new() });
        }
        for (id, mt, off) in rules {
            l.rules.insert((*id).into(), Rule { off: *off, mt: *mt, ..rule(id, vec![Slot::Num]) });
        }
        serde_json::to_value(&l).unwrap()
    }

    #[test]
    fn lex_merge_unions_both_sides_and_the_newer_edit_wins() {
        let a = lex_with(&[("e:1", "guard", 5)], &[("r:1", 10, false), ("r:only_a", 3, false)]);
        let b = lex_with(&[("e:1", "sentinel", 9), ("e:2", "gentleman", 2)], &[("r:1", 7, true)]);
        let m = merge_lex(&a, &b, 0);
        let l: Lex = serde_json::from_value(m.clone()).unwrap();
        assert_eq!(l.entities.len(), 2, "обидві сутності");
        assert_eq!(l.entities["e:1"].name, "sentinel", "новіша правка (9 > 5)");
        assert_eq!(l.rules.len(), 2);
        assert!(!l.rules["r:1"].off, "правило r:1: 10 новіше за 7");
        // записи старші за межу скидання відкидаються
        let m = merge_lex(&a, &b, 8);
        let l: Lex = serde_json::from_value(m).unwrap();
        assert_eq!(l.entities.keys().collect::<Vec<_>>(), vec!["e:1"]);
        assert_eq!(l.rules.keys().collect::<Vec<_>>(), vec!["r:1"]);
    }

    #[test]
    fn lex_merge_obeys_the_merge_laws() {
        let a = lex_with(&[("e:1", "a", 5), ("e:3", "c", 4)], &[("r:1", 10, false)]);
        let b = lex_with(&[("e:1", "b", 5), ("e:2", "d", 2)], &[("r:1", 10, true), ("r:2", 1, false)]);
        let c = lex_with(&[("e:2", "e", 8)], &[("r:3", 6, false)]);
        let m = |x: &Value, y: &Value| merge_lex(x, y, 0);
        assert_eq!(m(&a, &b), m(&b, &a), "комутативність (навіть за однакового mt)");
        assert_eq!(m(&m(&a, &b), &c), m(&a, &m(&b, &c)), "асоціативність");
        assert_eq!(m(&a, &a), m(&a, &a), "ідемпотентність");
        assert_eq!(m(&m(&a, &b), &b), m(&a, &b));
    }

    #[test]
    fn lex_merge_leaves_a_newer_layout_untouched() {
        let new = json!({"version": 99, "entities": {}, "rules": {}, "future": 1});
        let old = lex_with(&[("e:1", "a", 5)], &[]);
        assert_eq!(merge_lex(&new, &old, 0), new);
        assert_eq!(merge_lex(&old, &new, 0), new);
    }

    #[test]
    fn the_project_merge_keeps_rules_from_both_devices() {
        use crate::project::merge_projects;
        let mut a = empty_project("T", "en", "uk");
        let mut b = empty_project("T", "en", "uk");
        a.extra.insert("lex".into(), lex_with(&[], &[("r:a", 1000, false)]));
        b.extra.insert("lex".into(), lex_with(&[], &[("r:b", 2000, false)]));
        let m = merge_projects(&a, &b, 0).project;
        assert_eq!(lex_of(&m).rules.keys().cloned().collect::<Vec<_>>(), vec!["r:a".to_string(), "r:b".to_string()]);
        let m2 = merge_projects(&b, &a, 0).project;
        assert_eq!(lex_of(&m2), lex_of(&m), "порядок не важливий");
    }

}
