//! Динамічний реляційний глосарій, етап 5: реактивне оновлення. Зміна запису чи правила знаходить залежні рядки **за збереженими
//! зв'язками** (`Cmp`), а не пошуком по тексті, перераховує переклад і повертає план: що зміниться, що в конфлікті, що пропущено й чому.
//! Нічого не записується: результат (`RowChange`) іде в звичайний «план змін» із попереднім переглядом і «Скасувати».

use crate::journal::RowChange;
use crate::lex::{cmp_of, lex_of, link_state, set_cmp, LinkState};
use crate::lexrule::{parse, render, ProjectResolver};
use crate::model::Status;
use crate::project::{FileView, SavedProject};
use serde::Serialize;

/// Чому рядок не оновлюється.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Why {
    /// Заблоковано перекладачем.
    Locked,
    /// Від'єднано від глосарія.
    Detached,
    /// Текст правили руками (він не дорівнює останньому рендеру): оновлення затерло б правку.
    ManualEdit,
    /// Оригінал рядка змінився (гру оновлено): склад застарів.
    SourceChanged,
    /// Рядка вже нема в грі.
    SourceGone,
    /// Правило вимкнене чи видалене.
    NoRule,
    /// Оригінал більше не розбирається (запис видалено чи змінено так, що не збігається).
    Unresolvable,
    /// Вичитаний рядок: захищений від масових змін, доки перекладач не включить.
    Proofread,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct RowSkip {
    pub file: String,
    pub key: String,
    pub why: Why,
    /// Що було б, якби не причина (для попереднього перегляду); порожньо, коли невідомо.
    pub would_be: String,
    pub before: String,
}

/// План реактивного оновлення.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RefreshPlan {
    /// Рядки, які оновляться (готові зміни для плану змін).
    pub changes: Vec<RowChange>,
    /// Рядки в конфлікті (`ManualEdit`) і всі пропущені з причиною; вичитані — з `Why::Proofread`.
    pub skipped: Vec<RowSkip>,
    /// Перегляд: `(файл, ключ, було, стане)` для рядків `changes`.
    pub preview: Vec<(String, String, String, String)>,
}

impl RefreshPlan {
    pub fn conflicts(&self) -> usize {
        self.skipped.iter().filter(|s| s.why == Why::ManualEdit).count()
    }
}

/// Перераховує всі рядки зі складом. `include_proofread` — чи оновлювати й вичитані (за замовчуванням ні).
pub fn refresh(p: &SavedProject, views: &[FileView], include_proofread: bool) -> RefreshPlan {
    let lex = lex_of(p);
    let res = ProjectResolver::new(p);
    let mut plan = RefreshPlan::default();
    for (file, entries) in &p.files {
        let view = views.iter().find(|v| &v.name == file);
        for (key, e) in entries {
            let Some(c) = cmp_of(&e.extra) else { continue };
            let skip = |why: Why, would: &str| RowSkip { file: file.clone(), key: key.clone(), why, would_be: would.to_string(), before: e.target.clone() };
            let Some(u) = view.and_then(|v| v.units.iter().find(|u| &u.key == key)) else {
                plan.skipped.push(skip(Why::SourceGone, ""));
                continue;
            };
            if crate::js::hash_text(&u.source) != c.src_hash {
                plan.skipped.push(skip(Why::SourceChanged, ""));
                continue;
            }
            if c.lock {
                plan.skipped.push(skip(Why::Locked, ""));
                continue;
            }
            if link_state(&c, &e.target) == LinkState::Detached {
                plan.skipped.push(skip(Why::Detached, ""));
                continue;
            }
            let Some(rule_id) = c.rule.as_deref().filter(|r| lex.rules.get(*r).is_some_and(|r| !r.off) && !c.off.iter().any(|o| o == r)) else {
                plan.skipped.push(skip(Why::NoRule, ""));
                continue;
            };
            let Some(b) = parse(rule_id, &u.source, &lex.rules, &res) else {
                plan.skipped.push(skip(Why::Unresolvable, ""));
                continue;
            };
            let after = render(&b, &lex.rules, &c.parts);
            let manual = crate::js::hash_text(&e.target) != c.out_hash;
            if after == e.target {
                continue; // уже актуальний (навіть якщо хеш ще старий)
            }
            if manual {
                plan.skipped.push(skip(Why::ManualEdit, &after));
                continue;
            }
            if e.status == Status::Appr && !include_proofread {
                plan.skipped.push(skip(Why::Proofread, &after));
                continue;
            }
            let mut next = e.clone();
            next.target = after.clone();
            // текст змінився: надіслане вже не те, що надсилали — повертається в чернетку (вичитане теж, коли його включили)
            if next.status == Status::Done || next.status == Status::Appr {
                next.status = Status::Draft;
            }
            let mut nc = c.clone();
            nc.out_hash = crate::js::hash_text(&after);
            set_cmp(&mut next.extra, &nc);
            plan.preview.push((file.clone(), key.clone(), e.target.clone(), after.clone()));
            plan.changes.push(RowChange { file: file.clone(), key: key.clone(), next, text: after, what: Some("зміна в глосарії".into()) });
        }
    }
    plan
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lex::{Cmp, Part, PartRef, Rule, Scope as RScope, Slot};
    use crate::lexinfer::{apply_adoption, infer, prepare_adoption};
    use crate::model::{Entry, Unit, UnitKind};
    use crate::project::empty_project;
    use indexmap::IndexMap;
    use serde_json::Map;

    fn unit(key: &str, src: &str) -> Unit {
        Unit { key: key.into(), source: src.into(), speaker: String::new(), face: None, event: None, note: None, db_note: None, page: None, kind: UnitKind::Dialogue, context: String::new() }
    }
    fn seq() -> impl FnMut() -> u32 {
        let mut n = 3u32;
        move || {
            n = n.wrapping_mul(1664525).wrapping_add(1013904223);
            n >> 8
        }
    }

    /// Проєкт із 4 складеними рядками: три надіслані й один вичитаний (чернетки правил не навчають, тож їх тут нема).
    fn linked() -> (SavedProject, Vec<FileView>) {
        let rows = [("[1]", "Guard [Torso]", "Вартовий [Тулуб]", Status::Done), ("[2]", "Guard [Head]", "Вартовий [Голова]", Status::Done), ("[3]", "Guard [Leg]", "Вартовий [Нога]", Status::Done), ("[4]", "Guard [Arm]", "Вартовий [Рука]", Status::Appr)];
        let mut p = empty_project("T", "en", "uk");
        let mut tr = IndexMap::new();
        let mut units = Vec::new();
        for (k, s, t, st) in rows {
            units.push(unit(k, s));
            let mut e = Entry::blank();
            e.target = t.into();
            e.status = st;
            e.mt = 1;
            tr.insert(k.to_string(), e);
        }
        p.files.insert("Enemies.json".into(), tr);
        let views = vec![FileView { name: "Enemies.json".into(), units, label: None }];
        let props = infer(&p, &views);
        let a = prepare_adoption(&p, &views, &props[0], "r:one", 10);
        apply_adoption(&mut p, &a, 10, &mut seq()).unwrap();
        (p, views)
    }

    fn change_term(p: &mut SavedProject, en: &str, uk: &str) {
        let was = en.to_string();
        crate::termedit::save_term(p, &crate::termedit::TermForm { en: en.into(), uk: uk.into(), ..Default::default() }, 50, Some(&was)).unwrap();
    }

    #[test]
    fn a_fresh_project_has_nothing_to_update() {
        let (p, views) = linked();
        assert_eq!(refresh(&p, &views, false), RefreshPlan::default());
    }

    #[test]
    fn changing_a_term_updates_exactly_its_dependants_through_the_links() {
        let (mut p, views) = linked();
        change_term(&mut p, "torso", "Торс");
        let plan = refresh(&p, &views, false);
        assert_eq!(plan.preview, vec![("Enemies.json".to_string(), "[1]".to_string(), "Вартовий [Тулуб]".to_string(), "Вартовий [Торс]".to_string())]);
        assert_eq!(plan.changes.len(), 1);
        // надіслане знову стає чернеткою; склад оновлено під новий текст
        let next = &plan.changes[0].next;
        assert_eq!(next.status, Status::Draft);
        let c = crate::lex::cmp_of(&next.extra).unwrap();
        assert_eq!(c.out_hash, crate::js::hash_text("Вартовий [Торс]"));
        assert_eq!(crate::lex::link_state(&c, "Вартовий [Торс]"), LinkState::Linked);
    }

    #[test]
    fn changing_the_main_word_touches_every_row_but_proofread_ones_wait_for_a_choice() {
        let (mut p, views) = linked();
        change_term(&mut p, "guard", "Сторож");
        let plan = refresh(&p, &views, false);
        assert_eq!(plan.changes.len(), 3, "[1] [2] [3]");
        let skipped: Vec<(&str, Why)> = plan.skipped.iter().map(|s| (s.key.as_str(), s.why)).collect();
        assert_eq!(skipped, vec![("[4]", Why::Proofread)]);
        assert_eq!(plan.skipped[0].would_be, "Сторож [Рука]", "перегляд показує, що було б");
        // коли перекладач включає вичитані — вони теж у плані (і повертаються в чернетку)
        let with = refresh(&p, &views, true);
        assert_eq!(with.changes.len(), 4);
        assert_eq!(with.changes[3].next.status, Status::Draft);
    }

    #[test]
    fn a_manual_edit_is_a_conflict_and_is_never_overwritten() {
        let (mut p, views) = linked();
        p.files.get_mut("Enemies.json").unwrap().get_mut("[2]").unwrap().target = "Вартовий [Макітра]".into();
        change_term(&mut p, "guard", "Сторож");
        let plan = refresh(&p, &views, false);
        assert_eq!(plan.conflicts(), 1);
        assert!(plan.changes.iter().all(|c| c.key != "[2]"));
        let s = plan.skipped.iter().find(|s| s.key == "[2]").unwrap();
        assert_eq!((s.why, s.before.as_str(), s.would_be.as_str()), (Why::ManualEdit, "Вартовий [Макітра]", "Сторож [Голова]"));
    }

    #[test]
    fn locked_detached_and_stale_rows_are_left_alone_with_a_reason() {
        let (mut p, views) = linked();
        let file = p.files.get_mut("Enemies.json").unwrap();
        // [1] заблоковано
        let mut c = crate::lex::cmp_of(&file["[1]"].extra).unwrap();
        c.lock = true;
        set_cmp(&mut file.get_mut("[1]").unwrap().extra, &c);
        // [2] від'єднано (усі записи)
        let mut c = crate::lex::cmp_of(&file["[2]"].extra).unwrap();
        for part in &mut c.parts {
            if !matches!(part.source, PartRef::Lit { .. }) {
                part.det = true;
                part.over = Some("зафіксовано".into());
            }
        }
        set_cmp(&mut file.get_mut("[2]").unwrap().extra, &c);
        // [3] оригінал змінився
        let mut v2 = views.clone();
        v2[0].units[2].source = "Guard [Leg of the beast]".into();
        change_term(&mut p, "guard", "Сторож");
        let plan = refresh(&p, &v2, true);
        let m: Vec<(&str, Why)> = plan.skipped.iter().map(|s| (s.key.as_str(), s.why)).collect();
        assert_eq!(m, vec![("[1]", Why::Locked), ("[2]", Why::Detached), ("[3]", Why::SourceChanged)]);
        assert_eq!(plan.changes.len(), 1, "лише [4] (вичитаний, але включений)");
    }

    #[test]
    fn a_manual_override_of_one_part_survives_updates_of_the_others() {
        let (mut p, views) = linked();
        let file = p.files.get_mut("Enemies.json").unwrap();
        let mut c = crate::lex::cmp_of(&file["[2]"].extra).unwrap();
        // [Head] перевизначено як «Макітра», текст рядка відповідає
        for part in &mut c.parts {
            if matches!(&part.source, PartRef::Term { en, .. } if en == "head") {
                part.over = Some("Макітра".into());
            }
        }
        let e = file.get_mut("[2]").unwrap();
        e.target = "Вартовий [Макітра]".into();
        c.out_hash = crate::js::hash_text("Вартовий [Макітра]");
        set_cmp(&mut e.extra, &c);
        change_term(&mut p, "guard", "Сторож");
        let plan = refresh(&p, &views, false);
        let ch = plan.changes.iter().find(|c| c.key == "[2]").expect("оновлено");
        assert_eq!(ch.next.target, "Сторож [Макітра]", "перевизначення збережено");
        assert_eq!(crate::lex::link_state(&crate::lex::cmp_of(&ch.next.extra).unwrap(), &ch.next.target), LinkState::Overridden);
    }

    #[test]
    fn changing_the_typographic_rule_converts_all_rows_without_text_replacement() {
        let (mut p, views) = linked();
        let mut lex = crate::lex::lex_of(&p);
        let rule = lex.rules.get_mut("r:one").unwrap();
        for s in &mut rule.slots {
            if let Slot::Lit { text, dst } = s {
                *dst = Some(match text.as_str() {
                    " [" => " (".to_string(),
                    "]" => ")".to_string(),
                    other => other.to_string(),
                });
            }
        }
        crate::lex::set_lex(&mut p, &lex).unwrap();
        let plan = refresh(&p, &views, true);
        let texts: Vec<&str> = plan.changes.iter().map(|c| c.next.target.as_str()).collect();
        assert_eq!(texts, vec!["Вартовий (Тулуб)", "Вартовий (Голова)", "Вартовий (Нога)", "Вартовий (Рука)"]);
    }

    #[test]
    fn a_removed_record_or_a_disabled_rule_is_reported_not_guessed() {
        let (mut p, views) = linked();
        crate::termedit::remove_term(&mut p, "torso", 60);
        let plan = refresh(&p, &views, false);
        assert!(plan.skipped.iter().any(|s| s.key == "[1]" && s.why == Why::Unresolvable));
        let (mut p, views) = linked();
        let mut lex = crate::lex::lex_of(&p);
        lex.rules.get_mut("r:one").unwrap().off = true;
        crate::lex::set_lex(&mut p, &lex).unwrap();
        let plan = refresh(&p, &views, false);
        assert_eq!(plan.skipped.iter().filter(|s| s.why == Why::NoRule).count(), 4);
        // у проєкті без правил (чи без складів) нічого не робиться
        let (p, views) = (empty_project("T", "en", "uk"), Vec::<FileView>::new());
        assert_eq!(refresh(&p, &views, true), RefreshPlan::default());
        let _ = (Cmp { rule: None, parts: Vec::<Part>::new(), src_hash: String::new(), out_hash: String::new(), lock: false, off: vec![], extra: Map::new() }, Rule { id: String::new(), name: String::new(), slots: vec![], order: vec![], scope: RScope::default(), priority: 0, parent: None, off: false, mt: 0, extra: Map::new() });
    }
}
