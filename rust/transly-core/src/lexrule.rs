//! Динамічний реляційний глосарій, етап 2: рушій правил. Чисті функції без інтерфейсу й без запису в проєкт.
//!
//! - `parse`: розбирає оригінал за правилом на складові (букви, записи глосарія, числа, довільні фрагменти, вкладені правила);
//! - `render`: збирає переклад зі складових (записи → їхній переклад, `dst` літералів, порядок, регістр, ручні перевизначення);
//! - `analyze`: вибирає правило за областю дії, пріоритетом і специфічністю й показує конфлікти.
//!
//! Керівні коди гри (`\C[2]`, `\N[1]`, `\.`) непрозорі: літерали й записи їх не зачіпають, тож «дужки → круглі» не псують коди.

use crate::lex::{Case, Part, PartRef, Rule, Slot, MAX_DEPTH};
use crate::project::SavedProject;
use indexmap::IndexMap;
use regex::Regex;
use serde_json::Value;
use std::collections::HashMap;
use std::sync::LazyLock;

/// Більше варіантів розбору не збираємо (захист від вибуху на довгих рядках).
const MAX_ALTS: usize = 64;

static CODE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\\[A-Za-z]+(?:\[[^\]]*\])?|\\[.|!<>^{}$]").unwrap());

/// Запис, знайдений для частини оригіналу.
#[derive(Clone, Debug, PartialEq)]
pub struct Resolved {
    pub en: String,
    pub id: Option<String>,
    pub ent: Option<String>,
    pub uk: String,
}

/// Джерело записів для рушія.
pub trait Resolver {
    /// Запис виду `kind` (порожній вид — будь-який), оригінал якого дорівнює `text` (без пробілів на краях, без урахування регістру).
    fn find(&self, kind: &str, text: &str) -> Option<Resolved>;
}

/// Записи проєкту (`terms`) і вид із самого запису чи його сутності.
pub struct ProjectResolver {
    items: HashMap<String, (Resolved, Vec<String>)>,
}

impl ProjectResolver {
    pub fn new(p: &SavedProject) -> ProjectResolver {
        let lex = crate::lex::lex_of(p);
        let mut items = HashMap::new();
        for t in &p.terms {
            let (Some(en), Some(uk)) = (t.get("en").and_then(Value::as_str), t.get("uk").and_then(Value::as_str)) else { continue };
            if en.contains('…') || uk.contains('…') {
                continue; // шаблони з пропуском — не прості записи
            }
            let key = crate::js::trim(en).to_lowercase();
            let ent = crate::lex::term_entity(t);
            let mut kinds: Vec<String> = Vec::new();
            if let Some(k) = t.get("kind").and_then(Value::as_str).filter(|k| !k.is_empty()) {
                kinds.push(k.to_string());
            }
            if let Some(k) = ent.as_ref().and_then(|e| lex.entities.get(e)).map(|e| e.kind.clone()) {
                kinds.push(k);
            }
            items.insert(key.clone(), (Resolved { en: key, id: crate::lex::term_id(t), ent, uk: uk.to_string() }, kinds));
        }
        ProjectResolver { items }
    }
}

impl Resolver for ProjectResolver {
    fn find(&self, kind: &str, text: &str) -> Option<Resolved> {
        let (r, kinds) = self.items.get(&crate::js::trim(text).to_lowercase())?;
        (kind.is_empty() || kinds.iter().any(|k| k == kind)).then(|| r.clone())
    }
}

/// Складова оригіналу, розпізнана за слотом. Позиції — в символах оригіналу, `[початок, кінець)`.
#[derive(Clone, Debug, PartialEq)]
pub enum Bind {
    Lit { span: [usize; 2], text: String, dst: String },
    Ref { span: [usize; 2], found: Resolved, case: Option<Case> },
    Num { span: [usize; 2], text: String },
    Free { span: [usize; 2], text: String },
    Group { rule: String, items: Vec<Bind> },
    Many { rule: String, sep_dst: String, groups: Vec<Bind> },
}

impl Bind {
    fn span(&self) -> Option<[usize; 2]> {
        match self {
            Bind::Lit { span, .. } | Bind::Ref { span, .. } | Bind::Num { span, .. } | Bind::Free { span, .. } => Some(*span),
            Bind::Group { items, .. } => {
                let (a, b) = (items.iter().filter_map(Bind::span).map(|s| s[0]).min()?, items.iter().filter_map(Bind::span).map(|s| s[1]).max()?);
                Some([a, b])
            }
            Bind::Many { groups, .. } => {
                let (a, b) = (groups.iter().filter_map(Bind::span).map(|s| s[0]).min()?, groups.iter().filter_map(Bind::span).map(|s| s[1]).max()?);
                Some([a, b])
            }
        }
    }
}

struct Ctx<'a> {
    chars: Vec<char>,
    masked: Vec<bool>,
    rules: &'a IndexMap<String, Rule>,
    res: &'a dyn Resolver,
}

fn mask_of(text: &str) -> Vec<bool> {
    let chars: Vec<char> = text.chars().collect();
    let mut m = vec![false; chars.len()];
    // позиції символів для байтових меж збігів
    let mut at = Vec::with_capacity(chars.len() + 1);
    let mut b = 0;
    for c in &chars {
        at.push(b);
        b += c.len_utf8();
    }
    at.push(b);
    for f in CODE.find_iter(text) {
        for (i, pos) in at.iter().enumerate().take(chars.len()) {
            if *pos >= f.start() && *pos < f.end() {
                m[i] = true;
            }
        }
    }
    m
}

type Alt = (usize, Vec<Bind>);

/// Усі способи, якими слоти покривають оригінал від `pos`: кінцева позиція й складові.
fn parse_slots(c: &Ctx, slots: &[Slot], pos: usize, depth: usize) -> Vec<Alt> {
    let mut cur: Vec<Alt> = vec![(pos, vec![])];
    for slot in slots {
        let mut next: Vec<Alt> = Vec::new();
        for (p, binds) in &cur {
            for (e, b) in one_slot(c, slot, *p, depth) {
                let mut nb = binds.clone();
                nb.push(b);
                next.push((e, nb));
                if next.len() >= MAX_ALTS {
                    break;
                }
            }
        }
        if next.is_empty() {
            return vec![];
        }
        cur = next;
    }
    cur
}

fn text_of(c: &Ctx, a: usize, b: usize) -> String {
    c.chars[a..b].iter().collect()
}

fn one_slot(c: &Ctx, slot: &Slot, pos: usize, depth: usize) -> Vec<(usize, Bind)> {
    let n = c.chars.len();
    match slot {
        Slot::Lit { text, dst } => {
            let lit: Vec<char> = text.chars().collect();
            if lit.is_empty() {
                return vec![(pos, Bind::Lit { span: [pos, pos], text: String::new(), dst: dst.clone().unwrap_or_default() })];
            }
            let end = pos + lit.len();
            if end <= n && c.chars[pos..end] == lit[..] && !c.masked[pos] {
                vec![(end, Bind::Lit { span: [pos, end], text: text.clone(), dst: dst.clone().unwrap_or_else(|| text.clone()) })]
            } else {
                vec![]
            }
        }
        Slot::Ref { kind, case } => {
            let mut out = Vec::new();
            for end in (pos + 1..=n).rev() {
                if c.masked[pos..end].iter().any(|m| *m) {
                    continue;
                }
                let span = text_of(c, pos, end);
                if span.trim() != span {
                    continue;
                }
                if let Some(found) = c.res.find(kind, &span) {
                    out.push((end, Bind::Ref { span: [pos, end], found, case: *case }));
                    if out.len() >= MAX_ALTS {
                        break;
                    }
                }
            }
            out
        }
        Slot::Num => {
            let mut end = pos;
            while end < n && c.chars[end].is_ascii_digit() && !c.masked[end] {
                end += 1;
            }
            if end > pos {
                vec![(end, Bind::Num { span: [pos, end], text: text_of(c, pos, end) })]
            } else {
                vec![]
            }
        }
        Slot::Free => (pos + 1..=n)
            .filter(|e| !c.masked[pos..*e].iter().all(|m| *m) || *e > pos)
            .take(MAX_ALTS)
            .map(|e| (e, Bind::Free { span: [pos, e], text: text_of(c, pos, e) }))
            .collect(),
        Slot::Rule { id } => {
            let Some(r) = c.rules.get(id) else { return vec![] };
            if depth >= MAX_DEPTH {
                return vec![];
            }
            parse_slots(c, &r.slots, pos, depth + 1).into_iter().map(|(e, items)| (e, Bind::Group { rule: id.clone(), items })).collect()
        }
        Slot::Many { id, sep, dst } => {
            let Some(r) = c.rules.get(id) else { return vec![] };
            if depth >= MAX_DEPTH {
                return vec![];
            }
            let sep_chars: Vec<char> = sep.chars().collect();
            let mut out: Vec<(usize, Bind)> = Vec::new();
            // перший елемент і далі «роздільник + елемент»
            let mut frontier: Vec<(usize, Vec<Bind>)> = parse_slots(c, &r.slots, pos, depth + 1).into_iter().map(|(e, items)| (e, vec![Bind::Group { rule: id.clone(), items }])).collect();
            while let Some((e, groups)) = frontier.pop() {
                out.push((e, Bind::Many { rule: id.clone(), sep_dst: dst.clone().unwrap_or_else(|| sep.clone()), groups: groups.clone() }));
                if out.len() >= MAX_ALTS {
                    break;
                }
                let se = e + sep_chars.len();
                if !sep_chars.is_empty() && se <= n && c.chars[e..se] == sep_chars[..] && !c.masked[e] {
                    for (e2, items) in parse_slots(c, &r.slots, se, depth + 1) {
                        let mut g = groups.clone();
                        g.push(Bind::Group { rule: id.clone(), items });
                        frontier.push((e2, g));
                    }
                }
            }
            out
        }
    }
}

/// Розбір оригіналу за правилом: перший варіант, що покриває весь рядок. `None`, коли правило не підходить.
pub fn parse(rule_id: &str, source: &str, rules: &IndexMap<String, Rule>, res: &dyn Resolver) -> Option<Bind> {
    let r = rules.get(rule_id)?;
    if r.off {
        return None;
    }
    let c = Ctx { chars: source.chars().collect(), masked: mask_of(source), rules, res };
    let n = c.chars.len();
    let slots = effective_slots(r, rules, 0)?;
    parse_slots(&c, &slots, 0, 0).into_iter().find(|(e, _)| *e == n).map(|(_, items)| Bind::Group { rule: rule_id.to_string(), items })
}

/// Слоти правила: власні або успадковані від `parent` (по ланцюжку; цикл чи глибина понад ліміт → `None`).
fn effective_slots(r: &Rule, rules: &IndexMap<String, Rule>, depth: usize) -> Option<Vec<Slot>> {
    if !r.slots.is_empty() {
        return Some(r.slots.clone());
    }
    if depth >= MAX_DEPTH {
        return None;
    }
    effective_slots(rules.get(r.parent.as_ref()?)?, rules, depth + 1)
}

fn apply_case(s: &str, case: Option<Case>) -> String {
    match case {
        None | Some(Case::Keep) => s.to_string(),
        Some(Case::Lower) => s.to_lowercase(),
        Some(Case::Upper) => s.to_uppercase(),
        Some(Case::Capital) => {
            let mut it = s.chars();
            match it.next() {
                Some(f) => f.to_uppercase().chain(it).collect(),
                None => String::new(),
            }
        }
    }
}

/// Ручні перевизначення й від'єднання складових (з `Cmp.parts`): за позицією в оригіналі.
pub type Overrides<'a> = &'a [Part];

fn over_for(over: Overrides, span: [usize; 2]) -> Option<String> {
    over.iter().find(|p| p.span == span && !matches!(p.source, PartRef::Lit { .. })).and_then(|p| p.over.clone())
}

/// Переклад зі складових. `order` береться з правила кожної групи.
pub fn render(bind: &Bind, rules: &IndexMap<String, Rule>, over: Overrides) -> String {
    match bind {
        Bind::Lit { dst, .. } => dst.clone(),
        Bind::Ref { span, found, case } => over_for(over, *span).unwrap_or_else(|| apply_case(&found.uk, *case)),
        Bind::Num { text, .. } | Bind::Free { text, .. } => text.clone(),
        Bind::Group { rule, items } => {
            let order: Vec<usize> = match rules.get(rule).map(|r| r.order.clone()) {
                Some(o) if o.len() == items.len() && o.iter().all(|i| *i < items.len()) => o,
                _ => (0..items.len()).collect(),
            };
            order.into_iter().map(|i| render(&items[i], rules, over)).collect()
        }
        Bind::Many { sep_dst, groups, .. } => groups.iter().map(|g| render(g, rules, over)).collect::<Vec<_>>().join(sep_dst),
    }
}

/// Відрізок готового перекладу, взятий із запису глосарія (позиції в символах результату).
#[derive(Clone, Debug, PartialEq)]
pub struct Seg {
    pub start: usize,
    pub end: usize,
    /// Де ця складова стояла в оригіналі (позиції в символах).
    pub src: [usize; 2],
    /// Частину перевизначено вручну (текст не з глосарія).
    pub over: bool,
    pub en: String,
}

/// Те саме, що `render`, але разом із відрізками, взятими із записів: за ними малюється підкреслення складових у таблиці.
pub fn render_spans(bind: &Bind, rules: &IndexMap<String, Rule>, over: Overrides) -> (String, Vec<Seg>) {
    fn walk(b: &Bind, rules: &IndexMap<String, Rule>, over: Overrides, out: &mut String, n: &mut usize, segs: &mut Vec<Seg>) {
        let push = |t: &str, out: &mut String, n: &mut usize| {
            out.push_str(t);
            *n += t.chars().count();
        };
        match b {
            Bind::Lit { dst, .. } => push(dst, out, n),
            Bind::Num { text, .. } | Bind::Free { text, .. } => push(text, out, n),
            Bind::Ref { span, found, case } => {
                let o = over_for(over, *span);
                let t = o.clone().unwrap_or_else(|| apply_case(&found.uk, *case));
                let start = *n;
                push(&t, out, n);
                segs.push(Seg { start, end: *n, src: *span, over: o.is_some(), en: found.en.clone() });
            }
            Bind::Group { rule, items } => {
                let order: Vec<usize> = match rules.get(rule).map(|r| r.order.clone()) {
                    Some(o) if o.len() == items.len() && o.iter().all(|i| *i < items.len()) => o,
                    _ => (0..items.len()).collect(),
                };
                for i in order {
                    walk(&items[i], rules, over, out, n, segs);
                }
            }
            Bind::Many { sep_dst, groups, .. } => {
                for (i, g) in groups.iter().enumerate() {
                    if i > 0 {
                        push(sep_dst, out, n);
                    }
                    walk(g, rules, over, out, n, segs);
                }
            }
        }
    }
    let (mut out, mut n, mut segs) = (String::new(), 0, Vec::new());
    walk(bind, rules, over, &mut out, &mut n, &mut segs);
    (out, segs)
}

/// Плоский склад (частини з позиціями) для запису в `Cmp`: літерали правила, записи глосарія й нечислові фрагменти.
pub fn parts_of(bind: &Bind) -> Vec<Part> {
    let mut out = Vec::new();
    fn walk(b: &Bind, out: &mut Vec<Part>) {
        match b {
            Bind::Lit { span, text, .. } => out.push(Part { span: *span, source: PartRef::Lit { text: text.clone() }, over: None, det: false }),
            Bind::Ref { span, found, .. } => out.push(Part { span: *span, source: PartRef::Term { en: found.en.clone(), id: found.id.clone() }, over: None, det: false }),
            Bind::Num { .. } | Bind::Free { .. } => {}
            Bind::Group { items, .. } => items.iter().for_each(|i| walk(i, out)),
            Bind::Many { groups, .. } => groups.iter().for_each(|g| walk(g, out)),
        }
    }
    walk(bind, &mut out);
    out
}

/// Умови, за яких вибираються правила: файл, групи рядка, вид.
#[derive(Clone, Debug, Default)]
pub struct Scope<'a> {
    pub file: &'a str,
    pub groups: &'a [String],
    pub kind: &'a str,
}

fn applies(r: &Rule, sc: &Scope) -> bool {
    !r.off
        && (r.scope.files.is_empty() || r.scope.files.iter().any(|f| f == sc.file))
        && (r.scope.groups.is_empty() || r.scope.groups.iter().any(|g| sc.groups.contains(g)))
        && (r.scope.kinds.is_empty() || r.scope.kinds.iter().any(|k| k == sc.kind))
}

fn specificity(r: &Rule) -> usize {
    usize::from(!r.scope.files.is_empty()) + usize::from(!r.scope.groups.is_empty()) + usize::from(!r.scope.kinds.is_empty())
}

/// Правила, що діють у цих умовах, від найважливішого: специфічніше, вищий `priority`, новіший `mt`, далі `id` (детерміновано).
pub fn ordered_rules<'a>(rules: &'a IndexMap<String, Rule>, sc: &Scope) -> Vec<&'a Rule> {
    let mut v: Vec<&Rule> = rules.values().filter(|r| applies(r, sc)).collect();
    v.sort_by(|a, b| specificity(b).cmp(&specificity(a)).then(b.priority.cmp(&a.priority)).then(b.mt.cmp(&a.mt)).then(a.id.cmp(&b.id)));
    v
}

/// Результат розпізнавання рядка.
#[derive(Clone, Debug, PartialEq)]
pub struct Analysis {
    /// Вибране правило й розбір (перше, що підійшло в порядку важливості).
    pub best: Option<(String, Bind, String)>,
    /// Інші правила, що теж підійшли, але дали **інший** переклад: конфлікт, який треба показати, а не вирішувати мовчки.
    pub conflicts: Vec<(String, String)>,
}

/// Підбирає правило для оригіналу.
pub fn analyze(source: &str, sc: &Scope, rules: &IndexMap<String, Rule>, res: &dyn Resolver) -> Analysis {
    let mut best: Option<(String, Bind, String)> = None;
    let mut conflicts = Vec::new();
    for r in ordered_rules(rules, sc) {
        let Some(b) = parse(&r.id, source, rules, res) else { continue };
        let text = render(&b, rules, &[]);
        match &best {
            None => best = Some((r.id.clone(), b, text)),
            Some((_, _, t)) if *t != text => conflicts.push((r.id.clone(), text)),
            _ => {}
        }
    }
    Analysis { best, conflicts }
}

/// Усі позиції оригіналу, які покриває розбір (для перевірки, що нічого не загублено).
pub fn covered(bind: &Bind) -> Option<[usize; 2]> {
    bind.span()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lex::{set_lex, Entity, Lex, Scope as RScope};
    use crate::project::empty_project;
    use serde_json::{json, Map};

    fn lit(t: &str) -> Slot {
        Slot::Lit { text: t.into(), dst: None }
    }
    fn lit2(t: &str, d: &str) -> Slot {
        Slot::Lit { text: t.into(), dst: Some(d.into()) }
    }
    fn refk(k: &str) -> Slot {
        Slot::Ref { kind: k.into(), case: None }
    }
    fn rule(id: &str, slots: Vec<Slot>) -> Rule {
        Rule { id: id.into(), name: id.into(), slots, order: vec![], scope: RScope::default(), priority: 0, parent: None, off: false, mt: 1, extra: Map::new() }
    }
    fn rules_of(v: Vec<Rule>) -> IndexMap<String, Rule> {
        v.into_iter().map(|r| (r.id.clone(), r)).collect()
    }
    fn project() -> SavedProject {
        let mut p = empty_project("T", "en", "uk");
        p.terms = vec![
            json!({"en": "Guard", "uk": "Вартовий", "mt": 1, "kind": "enemy", "id": "t:g"}),
            json!({"en": "Gentleman", "uk": "Джентльмен", "mt": 1, "kind": "enemy"}),
            json!({"en": "Torso", "uk": "Тулуб", "mt": 1, "kind": "bodypart"}),
            json!({"en": "Head", "uk": "Голова", "mt": 1, "kind": "bodypart"}),
            json!({"en": "right arm", "uk": "Права рука", "mt": 1, "kind": "bodypart"}),
            json!({"en": "take … off", "uk": "зняти", "mt": 1}),
        ];
        p
    }
    fn base_rules() -> IndexMap<String, Rule> {
        rules_of(vec![rule("r:one", vec![refk("enemy"), lit(" ["), refk("bodypart"), lit("]")])])
    }

    #[test]
    fn a_composed_name_is_parsed_and_rendered_from_known_parts() {
        let p = project();
        let res = ProjectResolver::new(&p);
        let rules = base_rules();
        let b = parse("r:one", "Guard [Torso]", &rules, &res).expect("розібрано");
        assert_eq!(render(&b, &rules, &[]), "Вартовий [Тулуб]");
        let b = parse("r:one", "Gentleman [Torso]", &rules, &res).unwrap();
        assert_eq!(render(&b, &rules, &[]), "Джентльмен [Тулуб]", "новий компонент, відомий переклад — готовий складений");
        // двослівна складова
        let b = parse("r:one", "Guard [right arm]", &rules, &res).unwrap();
        assert_eq!(render(&b, &rules, &[]), "Вартовий [Права рука]");
        // невідомий компонент або чужа будова — не розбирається
        assert!(parse("r:one", "Guard [Wing]", &rules, &res).is_none());
        assert!(parse("r:one", "Torso [Guard]", &rules, &res).is_none(), "вид слота має збігатися");
        assert!(parse("r:one", "Guard Torso", &rules, &res).is_none());
    }

    #[test]
    fn render_spans_mark_the_text_taken_from_records() {
        let p = project();
        let res = ProjectResolver::new(&p);
        let rules = base_rules();
        let b = parse("r:one", "Guard [Torso]", &rules, &res).unwrap();
        let (text, segs) = render_spans(&b, &rules, &[]);
        assert_eq!(text, "Вартовий [Тулуб]");
        assert_eq!(segs.iter().map(|s| (s.start, s.end, s.over)).collect::<Vec<_>>(), vec![(0, 8, false), (10, 15, false)]);
        let over = vec![Part { span: [7, 12], source: PartRef::Term { en: "torso".into(), id: None }, over: Some("Торс".into()), det: false }];
        let (text, segs) = render_spans(&b, &rules, &over);
        assert_eq!(text, "Вартовий [Торс]");
        assert_eq!(segs.iter().map(|s| (s.start, s.end, s.over)).collect::<Vec<_>>(), vec![(0, 8, false), (10, 14, true)]);
    }

    #[test]
    fn parts_keep_positions_and_links_to_their_records() {
        let p = project();
        let res = ProjectResolver::new(&p);
        let rules = base_rules();
        let b = parse("r:one", "Guard [Torso]", &rules, &res).unwrap();
        let parts = parts_of(&b);
        assert_eq!(parts.len(), 4);
        assert_eq!(parts[0].span, [0, 5]);
        assert_eq!(parts[0].source, PartRef::Term { en: "guard".into(), id: Some("t:g".into()) });
        assert_eq!(parts[2].span, [7, 12]);
        assert_eq!(covered(&b), Some([0, 13]));
    }

    #[test]
    fn changing_the_typographic_rule_re_renders_without_touching_the_source_pattern() {
        let p = project();
        let res = ProjectResolver::new(&p);
        let rules = rules_of(vec![rule("r:one", vec![refk("enemy"), lit2(" [", " ("), refk("bodypart"), lit2("]", ")")])]);
        let b = parse("r:one", "Guard [Torso]", &rules, &res).unwrap();
        assert_eq!(render(&b, &rules, &[]), "Вартовий (Тулуб)");
    }

    #[test]
    fn order_case_and_manual_overrides_apply() {
        let p = project();
        let res = ProjectResolver::new(&p);
        let mut r = rule("r:one", vec![refk("enemy"), lit(" ["), Slot::Ref { kind: "bodypart".into(), case: Some(Case::Lower) }, lit("]")]);
        r.order = vec![2, 1, 0, 3];
        let rules = rules_of(vec![r]);
        let b = parse("r:one", "Guard [Torso]", &rules, &res).unwrap();
        assert_eq!(render(&b, &rules, &[]), "тулуб [Вартовий]", "порядок і регістр");
        // ручне перевизначення складової за позицією
        let over = vec![Part { span: [0, 5], source: PartRef::Term { en: "guard".into(), id: None }, over: Some("Сторож".into()), det: false }];
        assert_eq!(render(&b, &rules, &over), "тулуб [Сторож]");
        // некоректний порядок ігнорується
        let mut bad = rule("r:one", vec![refk("enemy"), lit(" ["), refk("bodypart"), lit("]")]);
        bad.order = vec![9, 9];
        let rules = rules_of(vec![bad]);
        let b = parse("r:one", "Guard [Torso]", &rules, &res).unwrap();
        assert_eq!(render(&b, &rules, &[]), "Вартовий [Тулуб]");
    }

    #[test]
    fn control_codes_are_opaque_to_literals_and_records() {
        let p = project();
        let res = ProjectResolver::new(&p);
        let rules = rules_of(vec![rule("r:free", vec![Slot::Free, lit("["), refk("bodypart"), lit("]")])]);
        // дужки в коді \C[2] не вважаються літералом правила
        let b = parse("r:free", "\\C[2]Torso]", &rules, &res);
        assert!(b.is_none(), "«[» усередині коду не збігається з літералом правила");
        let rules = rules_of(vec![rule("r:one", vec![Slot::Free, lit(" ["), refk("bodypart"), lit("]")])]);
        let b = parse("r:one", "\\C[2]Guard\\C[0] [Torso]", &rules, &res).expect("розібрано");
        assert_eq!(render(&b, &rules, &[]), "\\C[2]Guard\\C[0] [Тулуб]", "коди пройшли без змін");
        // запис не може починатися чи містити код
        let rules = base_rules();
        assert!(parse("r:one", "\\C[2]Guard [Torso]", &rules, &res).is_none());
    }

    #[test]
    fn numbers_nested_rules_and_repeated_structures() {
        let p = project();
        let res = ProjectResolver::new(&p);
        let rules = rules_of(vec![rule("r:one", vec![refk("enemy"), lit(" ["), refk("bodypart"), lit("]")]), rule("r:cnt", vec![Slot::Num, lit(" × "), Slot::Rule { id: "r:one".into() }]), rule("r:list", vec![Slot::Many { id: "r:one".into(), sep: ", ".into(), dst: Some("; ".into()) }])]);
        let b = parse("r:cnt", "3 × Guard [Torso]", &rules, &res).unwrap();
        assert_eq!(render(&b, &rules, &[]), "3 × Вартовий [Тулуб]");
        let b = parse("r:list", "Guard [Torso], Gentleman [Head], Guard [right arm]", &rules, &res).unwrap();
        assert_eq!(render(&b, &rules, &[]), "Вартовий [Тулуб]; Джентльмен [Голова]; Вартовий [Права рука]");
        assert!(parse("r:cnt", "x × Guard [Torso]", &rules, &res).is_none(), "число обов'язкове");
    }

    #[test]
    fn a_rule_can_inherit_the_slots_of_its_parent() {
        let p = project();
        let res = ProjectResolver::new(&p);
        let mut child = rule("r:child", vec![]);
        child.parent = Some("r:one".into());
        child.priority = 5;
        let mut rules = base_rules();
        rules.insert("r:child".into(), child);
        let b = parse("r:child", "Guard [Head]", &rules, &res).expect("слоти від батька");
        assert_eq!(render(&b, &rules, &[]), "Вартовий [Голова]");
    }

    #[test]
    fn scope_specificity_and_priority_pick_the_rule_and_conflicts_are_reported() {
        let p = project();
        let res = ProjectResolver::new(&p);
        let general = rule("r:general", vec![refk("enemy"), lit(" ["), refk("bodypart"), lit("]")]);
        let mut for_file = rule("r:file", vec![refk("enemy"), lit2(" [", " ("), refk("bodypart"), lit2("]", ")")]);
        for_file.scope.files = vec!["Enemies.json".into()];
        let mut high = rule("r:high", vec![refk("enemy"), lit(" ["), refk("bodypart"), lit("]")]);
        high.priority = 9;
        let rules = rules_of(vec![general, for_file, high]);
        let sc = Scope { file: "Enemies.json", groups: &[], kind: "" };
        let order: Vec<&str> = ordered_rules(&rules, &sc).iter().map(|r| r.id.as_str()).collect();
        assert_eq!(order, vec!["r:file", "r:high", "r:general"], "специфічніше (файл) вище за пріоритет");
        let a = analyze("Guard [Torso]", &sc, &rules, &res);
        assert_eq!(a.best.as_ref().map(|b| b.2.as_str()), Some("Вартовий (Тулуб)"));
        assert_eq!(a.conflicts.len(), 2, "інші правила дали інший текст: конфлікт показується, а не вирішується мовчки");
        // в іншому файлі правило файлу не діє
        let other = Scope { file: "Troops.json", groups: &[], kind: "" };
        let a = analyze("Guard [Torso]", &other, &rules, &res);
        assert_eq!(a.best.as_ref().map(|b| b.0.as_str()), Some("r:high"));
        assert!(a.conflicts.is_empty(), "обидва правила дають однаковий текст");
        // вимкнене правило не бере участі
        let mut off = rules.clone();
        off.get_mut("r:high").unwrap().off = true;
        assert_eq!(analyze("Guard [Torso]", &other, &off, &res).best.map(|b| b.0), Some("r:general".to_string()));
    }

    #[test]
    fn the_same_word_in_different_roles_uses_the_kind() {
        // «Guard» як ворог і «Guard» як спорядження можуть мати різні переклади (різні запити за видом)
        let mut p = project();
        p.terms.push(json!({"en": "Guard", "uk": "Захисник", "mt": 1, "kind": "armor"}));
        let res = ProjectResolver::new(&p);
        // один ключ `guard` — останній запис перекриває; види розрізняє сутність (наступний етап), а тут важливо, що вид перевіряється
        let rules = rules_of(vec![rule("r:armor", vec![refk("armor"), lit(" of "), refk("bodypart")])]);
        assert!(parse("r:armor", "Guard of Head", &rules, &res).is_some());
        let rules = rules_of(vec![rule("r:enemy", vec![refk("enemy"), lit(" of "), refk("bodypart")])]);
        assert!(parse("r:enemy", "Guard of Head", &rules, &res).is_none(), "запис виду armor не підходить слотові enemy");
    }

    #[test]
    fn entity_kinds_resolve_through_the_entity() {
        let mut p = project();
        p.terms[0].as_object_mut().unwrap().remove("kind");
        p.terms[0].as_object_mut().unwrap().insert("ent".into(), json!("e:1"));
        let mut lex = Lex::default();
        lex.entities.insert("e:1".into(), Entity { id: "e:1".into(), kind: "enemy".into(), name: "guard".into(), aliases: vec![], mt: 1, extra: Map::new() });
        set_lex(&mut p, &lex).unwrap();
        let res = ProjectResolver::new(&p);
        let rules = base_rules();
        let b = parse("r:one", "Guard [Torso]", &rules, &res).expect("вид береться з сутності");
        assert_eq!(render(&b, &rules, &[]), "Вартовий [Тулуб]");
    }
}
