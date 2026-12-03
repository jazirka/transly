//! Динамічний реляційний глосарій, етап 3–4: виведення правил із перекладених рядків і генерація для неперекладених.
//! Тут нічого не записується в проєкт: лише пропозиції й підготовлені зміни. Прийняття пропозиції **не змінює текст перекладу**:
//! воно лише прив'язує рядки (`Cmp`) там, де правило відтворює наявний переклад побайтово.
//!
//! Алгоритм виведення: оригінал і переклад розкладаються на «скелет» — слова/фрази й літерали між ними (`" ["`, `"]"`, `": "`).
//! Рядки з однаковим скелетом (однакові літерали й однакова кількість складових в оригіналі та перекладі) утворюють групу;
//! складові зіставляються за позицією. Група від `MIN_ROWS` рядків дає пропозицію: правило зі слотами й нові записи глосарія.
//! Кожен рядок пропозиції перевіряється відтворенням (розбір + рендер = наявний переклад); пропонується, коли відтворюється
//! щонайменше `MIN_CONFIDENCE` рядків групи.

use crate::lex::{Cmp, Entity, Lex, Rule, Scope as RScope, Slot};
use crate::lexrule::{analyze, parse, parts_of, render, ProjectResolver, Resolved, Resolver, Scope};
use crate::mine::MineRef;
use crate::model::{Entry, Status};
use crate::project::{FileView, SavedProject};
use indexmap::IndexMap;
use regex::Regex;
use serde::Serialize;
use serde_json::Map;
use std::collections::HashMap;
use std::sync::LazyLock;

/// Скільки рядків потрібно, щоб запропонувати правило.
pub const MIN_ROWS: usize = 3;
/// Частка рядків групи, які правило має відтворити.
pub const MIN_CONFIDENCE: f64 = 0.8;
const MAX_PROPOSALS: usize = 20;

static WORD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[\p{L}\p{N}](?:[\p{L}\p{N}'’\- ]*[\p{L}\p{N}])?").unwrap());

/// Розклад рядка: літерали й складові-слова (від початку: літерал, слово, літерал, … літерал; літерали можуть бути порожніми).
#[derive(Clone, Debug, PartialEq)]
struct Skeleton {
    lits: Vec<String>,
    words: Vec<String>,
}

fn skeleton(s: &str) -> Option<Skeleton> {
    if s.contains('\\') {
        return None; // керівні коди: поки не виводимо
    }
    let mut lits = Vec::new();
    let mut words = Vec::new();
    let mut at = 0;
    for m in WORD.find_iter(s) {
        lits.push(s[at..m.start()].to_string());
        words.push(m.as_str().to_string());
        at = m.end();
    }
    lits.push(s[at..].to_string());
    (!words.is_empty()).then_some(Skeleton { lits, words })
}

/// Новий запис глосарія, який пропонується разом із правилом.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct TermProposal {
    pub en: String,
    pub uk: String,
    /// Вид (за слотом) — те, за чим правило відрізняє записи.
    pub kind: String,
    pub rows: usize,
}

/// Пропозиція правила.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct RuleProposal {
    /// Правило (без `id`: він присвоюється при прийнятті).
    pub name: String,
    pub slots: Vec<Slot>,
    pub files: Vec<String>,
    pub new_terms: Vec<TermProposal>,
    /// Рядки групи, які правило відтворює побайтово (їх буде прив'язано).
    pub rows: Vec<MineRef>,
    /// Рядки групи, які не відтворюються (там переклад відрізняється від складеного).
    pub mismatched: Vec<MineRef>,
    pub support: usize,
    pub confidence: f64,
}

fn translated(e: &Entry) -> bool {
    !e.target.trim().is_empty() && (e.status == Status::Done || e.status == Status::Appr)
}

fn stem(file: &str) -> String {
    file.trim_end_matches(".json").to_lowercase()
}

/// Виводить пропозиції правил із перекладених рядків проєкту.
pub fn infer(p: &SavedProject, views: &[FileView]) -> Vec<RuleProposal> {
    // групи: (літерали оригіналу, літерали перекладу) → рядки
    struct Row {
        file: String,
        key: String,
        src: Skeleton,
        dst: Skeleton,
    }
    let mut groups: IndexMap<(Vec<String>, Vec<String>), Vec<Row>> = IndexMap::new();
    for v in views {
        let Some(entries) = p.files.get(&v.name) else { continue };
        for u in &v.units {
            let Some(e) = entries.get(&u.key) else { continue };
            if !translated(e) || crate::lex::cmp_of(&e.extra).is_some() {
                continue; // уже прив'язаний рядок нічого нового не каже
            }
            let (Some(src), Some(dst)) = (skeleton(&u.source), skeleton(&e.target)) else { continue };
            if src.words.len() != dst.words.len() || src.words.len() < 2 {
                continue;
            }
            groups.entry((src.lits.clone(), dst.lits.clone())).or_default().push(Row { file: v.name.clone(), key: u.key.clone(), src, dst });
        }
    }
    let mut out = Vec::new();
    for ((slits, dlits), rows) in groups {
        if rows.len() < MIN_ROWS {
            continue;
        }
        let nw = rows[0].src.words.len();
        let files: Vec<String> = {
            let mut f: Vec<String> = rows.iter().map(|r| r.file.clone()).collect();
            f.sort();
            f.dedup();
            f
        };
        // слоти: літерал, складова, літерал, ...
        let first_file = stem(&files[0]);
        let mut slots: Vec<Slot> = Vec::new();
        let kind_of = |i: usize| format!("{first_file}-{}", i + 1);
        for i in 0..nw {
            if !slits[i].is_empty() || !dlits[i].is_empty() {
                slots.push(Slot::Lit { text: slits[i].clone(), dst: (slits[i] != dlits[i]).then(|| dlits[i].clone()) });
            }
            slots.push(Slot::Ref { kind: kind_of(i), case: None });
        }
        if !slits[nw].is_empty() || !dlits[nw].is_empty() {
            slots.push(Slot::Lit { text: slits[nw].clone(), dst: (slits[nw] != dlits[nw]).then(|| dlits[nw].clone()) });
        }
        // нові записи: пара «слово оригіналу → слово перекладу» береться, коли воно суперечить собі менш ніж у 20 % випадків
        let mut pairs: Vec<HashMap<String, HashMap<String, usize>>> = vec![HashMap::new(); nw];
        for r in &rows {
            for (i, pair) in pairs.iter_mut().enumerate() {
                *pair.entry(r.src.words[i].to_lowercase()).or_default().entry(r.dst.words[i].clone()).or_default() += 1;
            }
        }
        let mut new_terms = Vec::new();
        let existing = ProjectResolver::new(p);
        let mut chosen: Vec<HashMap<String, String>> = vec![HashMap::new(); nw];
        for i in 0..nw {
            for (en, dsts) in &pairs[i] {
                let (best, n) = dsts.iter().max_by_key(|(d, c)| (**c, std::cmp::Reverse((*d).clone()))).map(|(d, c)| (d.clone(), *c)).unwrap();
                let total: usize = dsts.values().sum();
                if (n as f64) / (total as f64) < MIN_CONFIDENCE {
                    continue; // слово перекладають по-різному: записом не пропонується
                }
                chosen[i].insert(en.clone(), best.clone());
                if existing.find("", en).is_none() {
                    new_terms.push(TermProposal { en: en.clone(), uk: best, kind: kind_of(i), rows: total });
                }
            }
        }
        // перевірка відтворенням: розбір оригіналу за правилом із записами (наявні + пропоновані) і порівняння з перекладом
        let trial: ProposalResolver = ProposalResolver::new(&existing, &chosen, &(0..nw).map(kind_of).collect::<Vec<_>>());
        let rule = Rule { id: "proposal".into(), name: String::new(), slots: slots.clone(), order: vec![], scope: RScope::default(), priority: 0, parent: None, off: false, mt: 0, extra: Map::new() };
        let mut rules = IndexMap::new();
        rules.insert("proposal".to_string(), rule);
        let (mut ok, mut bad) = (Vec::new(), Vec::new());
        for r in &rows {
            let src_text = rebuild(&r.src);
            let hit = parse("proposal", &src_text, &rules, &trial).map(|b| render(&b, &rules, &[]));
            let want = rebuild_dst(&r.dst);
            let m = MineRef { file: r.file.clone(), key: r.key.clone() };
            if hit.as_deref() == Some(want.as_str()) {
                ok.push(m);
            } else {
                bad.push(m);
            }
        }
        let confidence = ok.len() as f64 / rows.len() as f64;
        if ok.len() < MIN_ROWS || confidence < MIN_CONFIDENCE {
            continue;
        }
        new_terms.sort_by(|a, b| b.rows.cmp(&a.rows).then(a.en.cmp(&b.en)));
        let mut n_ref = 0;
        let name = slots.iter().map(|s| match s {
            Slot::Lit { text, .. } => text.clone(),
            Slot::Ref { .. } => {
                n_ref += 1;
                format!("{{{n_ref}}}")
            }
            _ => String::new(),
        }).collect::<String>();
        out.push(RuleProposal { name, slots, files, new_terms, rows: ok.clone(), mismatched: bad, support: ok.len(), confidence });
    }
    out.sort_by(|a, b| b.support.cmp(&a.support).then(a.name.cmp(&b.name)));
    out.truncate(MAX_PROPOSALS);
    out
}

fn rebuild(s: &Skeleton) -> String {
    let mut o = String::new();
    for (i, w) in s.words.iter().enumerate() {
        o.push_str(&s.lits[i]);
        o.push_str(w);
    }
    o.push_str(&s.lits[s.words.len()]);
    o
}
fn rebuild_dst(s: &Skeleton) -> String {
    rebuild(s)
}

/// Записи для перевірки пропозиції: наявні + ті, що пропонуються (вид — за слотом).
struct ProposalResolver<'a> {
    base: &'a ProjectResolver,
    extra: HashMap<(String, String), String>,
}

impl<'a> ProposalResolver<'a> {
    fn new(base: &'a ProjectResolver, chosen: &[HashMap<String, String>], kinds: &[String]) -> Self {
        let mut extra = HashMap::new();
        for (i, m) in chosen.iter().enumerate() {
            for (en, uk) in m {
                extra.insert((kinds[i].clone(), en.clone()), uk.clone());
            }
        }
        ProposalResolver { base, extra }
    }
}

impl Resolver for ProposalResolver<'_> {
    fn find(&self, kind: &str, text: &str) -> Option<Resolved> {
        let key = crate::js::trim(text).to_lowercase();
        // пропонований запис виду слота (перекриває наявний із іншим видом: він ще без виду)
        if let Some(uk) = self.extra.get(&(kind.to_string(), key.clone())) {
            return Some(Resolved { en: key, id: None, ent: None, uk: uk.clone() });
        }
        self.base.find("", text).filter(|_| true)
    }
}

/// Підготовлене прийняття пропозиції: нове правило, нові записи й прив'язки рядків. Тексту перекладу не стосується.
#[derive(Clone, Debug, PartialEq)]
pub struct Adoption {
    pub rule: Rule,
    pub terms: Vec<TermProposal>,
    /// Рядки з новим складом: `(файл, ключ, рядок із `cmp`)`; `target`, статус і час не змінюються.
    pub links: Vec<(String, String, Entry)>,
    /// Рядки пропозиції, чий переклад правило не відтворило: лишаються без прив'язки.
    pub skipped: Vec<MineRef>,
}

/// Готує прийняття: правило отримує `id` (ззовні), складові прив'язуються до записів; рядки без побайтового збігу пропускаються.
pub fn prepare_adoption(p: &SavedProject, views: &[FileView], prop: &RuleProposal, rule_id: &str, now: i64) -> Adoption {
    let mut rule = Rule { id: rule_id.into(), name: prop.name.clone(), slots: prop.slots.clone(), order: vec![], scope: RScope { kinds: vec![], files: prop.files.clone(), groups: vec![] }, priority: 0, parent: None, off: false, mt: now, extra: Map::new() };
    rule.scope.files = prop.files.clone();
    // розв'язувач із пропонованими записами: вид слота береться з правила
    let base = ProjectResolver::new(p);
    let kinds: Vec<String> = prop.slots.iter().filter_map(|s| if let Slot::Ref { kind, .. } = s { Some(kind.clone()) } else { None }).collect();
    let mut chosen: Vec<HashMap<String, String>> = vec![HashMap::new(); kinds.len()];
    for t in &prop.new_terms {
        if let Some(i) = kinds.iter().position(|k| *k == t.kind) {
            chosen[i].insert(t.en.clone(), t.uk.clone());
        }
    }
    let trial = ProposalResolver::new(&base, &chosen, &kinds);
    let mut rules = IndexMap::new();
    rules.insert(rule_id.to_string(), rule.clone());
    let mut links = Vec::new();
    let mut skipped = Vec::new();
    for m in &prop.rows {
        let (Some(v), Some(entries)) = (views.iter().find(|v| v.name == m.file), p.files.get(&m.file)) else { continue };
        let (Some(u), Some(e)) = (v.units.iter().find(|u| u.key == m.key), entries.get(&m.key)) else { continue };
        match parse(rule_id, &u.source, &rules, &trial) {
            Some(b) if render(&b, &rules, &[]) == e.target => {
                let mut next = e.clone();
                let c = Cmp { rule: Some(rule_id.to_string()), parts: parts_of(&b), src_hash: crate::js::hash_text(&u.source), out_hash: crate::js::hash_text(&e.target), lock: false, off: vec![], extra: Map::new() };
                crate::lex::set_cmp(&mut next.extra, &c);
                links.push((m.file.clone(), m.key.clone(), next));
            }
            _ => skipped.push(m.clone()),
        }
    }
    Adoption { rule, terms: prop.new_terms.clone(), links, skipped }
}

/// Застосовує прийняття до проєкту: записи глосарія, правило в `lex` і `cmp` у рядках. Текст перекладу не змінюється.
pub fn apply_adoption(p: &mut SavedProject, a: &Adoption, now: i64, rand: &mut impl FnMut() -> u32) -> Result<(), String> {
    for t in &a.terms {
        let form = crate::termedit::TermForm { en: t.en.clone(), uk: t.uk.clone(), kind: Some(t.kind.clone()), ..Default::default() };
        let _ = crate::termedit::save_term(p, &form, now, None);
    }
    crate::lex::ensure_term_ids(p, rand);
    let mut lex: Lex = crate::lex::lex_of(p);
    let mut rules = lex.rules.clone();
    rules.insert(a.rule.id.clone(), a.rule.clone());
    if let Some(cyc) = crate::lex::find_cycle(&rules) {
        return Err(format!("Правило створює цикл: {}", cyc.join(" → ")));
    }
    lex.rules = rules;
    crate::lex::set_lex(p, &lex)?;
    // склад із прив'язками до записів за `id` (записи вже мають id)
    let res = ProjectResolver::new(p);
    for (file, key, next) in &a.links {
        let Some(entries) = p.files.get_mut(file) else { continue };
        let Some(e) = entries.get_mut(key) else { continue };
        let mut c = crate::lex::cmp_of(&next.extra).ok_or("Немає складу")?;
        for part in &mut c.parts {
            if let crate::lex::PartRef::Term { en, id } = &mut part.source {
                if let Some(r) = res.find("", en) {
                    *id = r.id;
                }
            }
        }
        crate::lex::set_cmp(&mut e.extra, &c);
    }
    Ok(())
}

/// Запропонований складений переклад неперекладеного рядка.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Generated {
    pub file: String,
    pub key: String,
    pub text: String,
    pub rule: String,
    /// Інші правила підійшли, але дали інший текст.
    pub conflicts: Vec<(String, String)>,
}

/// Генерація для рядків без перекладу: розбір за правилами проєкту (в порядку важливості).
pub fn generate(p: &SavedProject, views: &[FileView], groups_of: &dyn Fn(&str, &str) -> Vec<String>) -> Vec<Generated> {
    let lex = crate::lex::lex_of(p);
    if lex.rules.is_empty() {
        return vec![];
    }
    let res = ProjectResolver::new(p);
    let mut out = Vec::new();
    for v in views {
        for u in &v.units {
            let has = p.files.get(&v.name).and_then(|f| f.get(&u.key)).is_some_and(|e| !e.target.trim().is_empty());
            if has {
                continue;
            }
            let g = groups_of(&v.name, &u.key);
            let sc = Scope { file: &v.name, groups: &g, kind: "" };
            let a = analyze(&u.source, &sc, &lex.rules, &res);
            if let Some((rule, _b, text)) = a.best {
                out.push(Generated { file: v.name.clone(), key: u.key.clone(), text, rule, conflicts: a.conflicts });
            }
        }
    }
    out
}

/// Створює сутності для видів (допоміжне для прийняття: за потреби вид слота стає сутністю). Поки лише порожня заготовка даних.
pub fn entity_stub(id: &str, kind: &str, name: &str, now: i64) -> Entity {
    Entity { id: id.into(), kind: kind.into(), name: name.into(), aliases: vec![], mt: now, extra: Map::new() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Unit, UnitKind};
    use crate::project::empty_project;

    fn unit(key: &str, src: &str) -> Unit {
        Unit { key: key.into(), source: src.into(), speaker: String::new(), face: None, event: None, note: None, db_note: None, page: None, kind: UnitKind::Dialogue, context: String::new() }
    }

    type Row<'a> = (&'a str, &'a str, Option<(&'a str, Status)>);

    fn game(rows: &[Row]) -> (SavedProject, Vec<FileView>) {
        let mut p = empty_project("T", "en", "uk");
        let mut tr: crate::model::Translations = IndexMap::new();
        let mut units = Vec::new();
        for (key, src, t) in rows {
            units.push(unit(key, src));
            if let Some((text, st)) = t {
                let mut e = Entry::blank();
                e.target = (*text).into();
                e.status = *st;
                e.mt = 1;
                tr.insert((*key).into(), e);
            }
        }
        p.files.insert("Enemies.json".into(), tr);
        (p, vec![FileView { name: "Enemies.json".into(), units, label: None }])
    }

    fn seq() -> impl FnMut() -> u32 {
        let mut n = 11u32;
        move || {
            n = n.wrapping_mul(1664525).wrapping_add(1013904223);
            n >> 8
        }
    }

    fn sample() -> (SavedProject, Vec<FileView>) {
        game(&[
            ("[1].name", "Guard [Torso]", Some(("Вартовий [Тулуб]", Status::Done))),
            ("[2].name", "Guard [Head]", Some(("Вартовий [Голова]", Status::Appr))),
            ("[3].name", "Guard [right arm]", Some(("Вартовий [Права рука]", Status::Done))),
            ("[4].name", "Gentleman [Head]", None),
            ("[5].name", "Gentleman [Torso]", None),
            ("[6].name", "Just a line", Some(("Просто рядок", Status::Done))),
        ])
    }

    #[test]
    fn the_guard_example_is_found_as_one_rule_with_new_terms() {
        let (p, views) = sample();
        let props = infer(&p, &views);
        assert_eq!(props.len(), 1, "{props:#?}");
        let r = &props[0];
        assert_eq!(r.support, 3);
        assert!((r.confidence - 1.0).abs() < 1e-9);
        assert_eq!(r.name, "{1} [{2}]");
        let terms: Vec<(&str, &str)> = r.new_terms.iter().map(|t| (t.en.as_str(), t.uk.as_str())).collect();
        assert!(terms.contains(&("guard", "Вартовий")) && terms.contains(&("torso", "Тулуб")) && terms.contains(&("head", "Голова")) && terms.contains(&("right arm", "Права рука")), "{terms:?}");
    }

    #[test]
    fn too_few_rows_or_unrepeatable_translations_give_no_proposal() {
        let (p, views) = game(&[("[1]", "Guard [Torso]", Some(("Вартовий [Тулуб]", Status::Done))), ("[2]", "Guard [Head]", Some(("Вартовий [Голова]", Status::Done)))]);
        assert!(infer(&p, &views).is_empty(), "лише два рядки");
        // однакове слово перекладено по-різному: запис не пропонується, правило не збирається
        let (p, views) = game(&[
            ("[1]", "Guard [Torso]", Some(("Вартовий [Тулуб]", Status::Done))),
            ("[2]", "Guard [Head]", Some(("Сторож [Голова]", Status::Done))),
            ("[3]", "Guard [Leg]", Some(("Вартовий [Нога]", Status::Done))),
        ]);
        let props = infer(&p, &views);
        // «Guard» → «Вартовий» у 2 з 3 (67 %) нижче порога: рядки не відтворюються
        assert!(props.is_empty() || props[0].confidence < 1.0, "{props:#?}");
        // чернетки не вчать
        let (p, views) = game(&[("[1]", "A [B]", Some(("А [Б]", Status::Draft))), ("[2]", "C [D]", Some(("Ц [Д]", Status::Draft))), ("[3]", "E [F]", Some(("Е [Ф]", Status::Draft)))]);
        assert!(infer(&p, &views).is_empty());
    }

    #[test]
    fn a_different_typography_in_the_translation_becomes_a_destination_literal() {
        let (p, views) = game(&[
            ("[1]", "Guard [Torso]", Some(("Вартовий (Тулуб)", Status::Done))),
            ("[2]", "Guard [Head]", Some(("Вартовий (Голова)", Status::Done))),
            ("[3]", "Guard [Leg]", Some(("Вартовий (Нога)", Status::Done))),
        ]);
        let props = infer(&p, &views);
        assert_eq!(props.len(), 1);
        assert!(props[0].slots.iter().any(|s| matches!(s, Slot::Lit { text, dst: Some(d) } if text == " [" && d == " (")));
    }

    #[test]
    fn adoption_links_rows_without_touching_the_translation_and_then_generates_new_ones() {
        let (mut p, views) = sample();
        let before: Vec<String> = p.files["Enemies.json"].values().map(|e| e.target.clone()).collect();
        let props = infer(&p, &views);
        let a = prepare_adoption(&p, &views, &props[0], "r:one", 100);
        assert_eq!(a.links.len(), 3);
        assert!(a.skipped.is_empty());
        let mut r = seq();
        apply_adoption(&mut p, &a, 100, &mut r).unwrap();
        // тексти не змінилися, статуси теж
        let after: Vec<String> = p.files["Enemies.json"].values().map(|e| e.target.clone()).collect();
        assert_eq!(before, after);
        // рядки мають склад із прив'язкою до записів
        let c = crate::lex::cmp_of(&p.files["Enemies.json"]["[1].name"].extra).expect("склад");
        assert_eq!(c.rule.as_deref(), Some("r:one"));
        assert!(c.parts.iter().any(|x| matches!(&x.source, crate::lex::PartRef::Term { en, id } if en == "guard" && id.is_some())));
        assert_eq!(crate::lex::link_state(&c, "Вартовий [Тулуб]"), crate::lex::LinkState::Linked);
        // «Gentleman» невідомий: генерація нічого не складе
        assert!(generate(&p, &views, &|_, _| vec![]).iter().all(|g| !g.text.contains("Джентльмен")));
        // тепер перекладач додає «Gentleman» — і для нових рядків пропонується готовий складений переклад
        crate::termedit::save_term(&mut p, &crate::termedit::TermForm { en: "Gentleman".into(), uk: "Джентльмен".into(), kind: Some("enemies-1".into()), ..Default::default() }, 200, None).unwrap();
        let g = generate(&p, &views, &|_, _| vec![]);
        let texts: Vec<(&str, &str)> = g.iter().map(|x| (x.key.as_str(), x.text.as_str())).collect();
        assert_eq!(texts, vec![("[4].name", "Джентльмен [Голова]"), ("[5].name", "Джентльмен [Тулуб]")]);
    }

    #[test]
    fn a_row_that_the_rule_cannot_reproduce_is_not_linked() {
        let (mut p, views) = sample();
        // ручна правка переклад: «Сторож [Голова]» замість «Вартовий [Голова]»
        p.files.get_mut("Enemies.json").unwrap().get_mut("[2].name").unwrap().target = "Сторож [Голова]".into();
        let props = infer(&p, &views);
        // два з трьох рядків збігаються (67 %), нижче порога — пропозиції нема, нічого не прив'язується мовчки
        assert!(props.is_empty(), "{props:#?}");
    }
}
