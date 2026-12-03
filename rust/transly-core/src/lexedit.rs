//! Динамічний реляційний глосарій, етап 5: ручні винятки на рядку. Кожна дія повертає підготовлений рядок (`Entry`), який іде в
//! звичайний «план змін» (журнал, скасування). Ручна правка нічого не руйнує непомітно: зв'язки лишаються, змінюється лише стан.
//!
//! - `lock`: заблокувати/розблокувати рядок від автоматичних змін;
//! - `detach_part`: від'єднати складову від глосарія — текст лишається, зміни запису його більше не чіпають;
//! - `override_part`: підставити свій текст замість успадкованого (рядок перераховується);
//! - `restore_part`: повернути успадкування (рядок перераховується за записом);
//! - `set_rule_off_for_row`: вимкнути правило лише для цього рядка (і назад).

use crate::lex::{cmp_of, lex_of, set_cmp, Cmp};
use crate::lexrule::{parse, render_spans, ProjectResolver, Seg};
use crate::model::{Entry, Status};
use crate::project::{FileView, SavedProject};

/// Що пішло не так.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EditError {
    NoRow,
    NotComposed,
    /// Оригінал змінився: склад застарів, спершу треба оновити зв'язки.
    SourceChanged,
    /// Правило вимкнене, видалене чи оригінал більше не розбирається.
    Unresolvable,
    /// Складової з таким номером нема (їх порахував `parts_of_row`).
    NoPart,
}

fn find<'a>(p: &'a SavedProject, views: &'a [FileView], file: &str, key: &str) -> Result<(&'a Entry, &'a crate::model::Unit, Cmp), EditError> {
    let e = p.files.get(file).and_then(|f| f.get(key)).ok_or(EditError::NoRow)?;
    let u = views.iter().find(|v| v.name == file).and_then(|v| v.units.iter().find(|u| u.key == key)).ok_or(EditError::NoRow)?;
    let c = cmp_of(&e.extra).ok_or(EditError::NotComposed)?;
    if crate::js::hash_text(&u.source) != c.src_hash {
        return Err(EditError::SourceChanged);
    }
    Ok((e, u, c))
}

/// Складові рядка, які можна від'єднати чи перевизначити (за порядком у перекладі), з поточним текстом.
pub fn parts_of_row(p: &SavedProject, views: &[FileView], file: &str, key: &str) -> Result<Vec<Seg>, EditError> {
    let (_, u, c) = find(p, views, file, key)?;
    let lex = lex_of(p);
    let res = ProjectResolver::new(p);
    let rule = c.rule.as_deref().ok_or(EditError::Unresolvable)?;
    let b = parse(rule, &u.source, &lex.rules, &res).ok_or(EditError::Unresolvable)?;
    Ok(render_spans(&b, &lex.rules, &c.parts).1)
}

fn recompute(p: &SavedProject, views: &[FileView], file: &str, key: &str, mut c: Cmp, now: i64) -> Result<Entry, EditError> {
    let (e, u, _) = find(p, views, file, key)?;
    let lex = lex_of(p);
    let res = ProjectResolver::new(p);
    let rule = c.rule.clone().ok_or(EditError::Unresolvable)?;
    let b = parse(&rule, &u.source, &lex.rules, &res).ok_or(EditError::Unresolvable)?;
    let (text, _) = render_spans(&b, &lex.rules, &c.parts);
    let mut next = e.clone();
    if text != e.target {
        next.target = text.clone();
        next.mt = crate::model::next_mt(Some(e.mt), now);
        if matches!(next.status, Status::Done | Status::Appr) {
            next.status = Status::Draft;
        }
    }
    c.out_hash = crate::js::hash_text(&next.target);
    set_cmp(&mut next.extra, &c);
    Ok(next)
}

/// Заблокувати чи розблокувати рядок від автоматичних змін. Текст не змінюється.
pub fn lock(p: &SavedProject, views: &[FileView], file: &str, key: &str, lock: bool) -> Result<Entry, EditError> {
    let (e, _, mut c) = find(p, views, file, key)?;
    c.lock = lock;
    let mut next = e.clone();
    set_cmp(&mut next.extra, &c);
    Ok(next)
}

/// Від'єднати складову (за позицією в оригіналі): її поточний текст стає власним, текст рядка не змінюється.
pub fn detach_part(p: &SavedProject, views: &[FileView], file: &str, key: &str, src: [usize; 2]) -> Result<Entry, EditError> {
    let (e, _, mut c) = find(p, views, file, key)?;
    let segs = parts_of_row(p, views, file, key)?;
    let seg = segs.iter().find(|s| s.src == src).ok_or(EditError::NoPart)?;
    let text: String = e.target.chars().skip(seg.start).take(seg.end - seg.start).collect();
    let part = c.parts.iter_mut().find(|x| x.span == src && !matches!(x.source, crate::lex::PartRef::Lit { .. })).ok_or(EditError::NoPart)?;
    part.det = true;
    part.over = Some(text);
    let mut next = e.clone();
    set_cmp(&mut next.extra, &c);
    Ok(next)
}

/// Перевизначити складову своїм текстом (зв'язок лишається, але ця частина більше не слідує за записом).
pub fn override_part(p: &SavedProject, views: &[FileView], file: &str, key: &str, src: [usize; 2], text: &str, now: i64) -> Result<Entry, EditError> {
    let (_, _, mut c) = find(p, views, file, key)?;
    let part = c.parts.iter_mut().find(|x| x.span == src && !matches!(x.source, crate::lex::PartRef::Lit { .. })).ok_or(EditError::NoPart)?;
    part.over = Some(text.to_string());
    part.det = false;
    recompute(p, views, file, key, c, now)
}

/// Повернути успадкування складової: перевизначення й від'єднання знімаються, рядок перераховується за записом.
pub fn restore_part(p: &SavedProject, views: &[FileView], file: &str, key: &str, src: [usize; 2], now: i64) -> Result<Entry, EditError> {
    let (_, _, mut c) = find(p, views, file, key)?;
    let part = c.parts.iter_mut().find(|x| x.span == src && !matches!(x.source, crate::lex::PartRef::Lit { .. })).ok_or(EditError::NoPart)?;
    part.over = None;
    part.det = false;
    recompute(p, views, file, key, c, now)
}

/// Вимкнути правило лише для цього рядка (чи ввімкнути назад). Рядок перестає оновлюватися за цим правилом.
pub fn set_rule_off_for_row(p: &SavedProject, views: &[FileView], file: &str, key: &str, off: bool) -> Result<Entry, EditError> {
    let (e, _, mut c) = find(p, views, file, key)?;
    let rule = c.rule.clone().ok_or(EditError::Unresolvable)?;
    c.off.retain(|r| *r != rule);
    if off {
        c.off.push(rule);
    }
    let mut next = e.clone();
    set_cmp(&mut next.extra, &c);
    Ok(next)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lex::{link_state, LinkState};
    use crate::lexinfer::{apply_adoption, infer, prepare_adoption};
    use crate::lexsync::{refresh, Why};
    use crate::model::{Unit, UnitKind};
    use crate::project::empty_project;
    use indexmap::IndexMap;

    fn unit(key: &str, src: &str) -> Unit {
        Unit { key: key.into(), source: src.into(), speaker: String::new(), face: None, event: None, note: None, db_note: None, page: None, kind: UnitKind::Dialogue, context: String::new() }
    }
    fn seq() -> impl FnMut() -> u32 {
        let mut n = 5u32;
        move || {
            n = n.wrapping_mul(1664525).wrapping_add(1013904223);
            n >> 8
        }
    }
    fn linked() -> (SavedProject, Vec<FileView>) {
        let rows = [("[1]", "Guard [Torso]", "Вартовий [Тулуб]"), ("[2]", "Guard [Head]", "Вартовий [Голова]"), ("[3]", "Guard [Leg]", "Вартовий [Нога]")];
        let mut p = empty_project("T", "en", "uk");
        let mut tr = IndexMap::new();
        let mut units = Vec::new();
        for (k, s, t) in rows {
            units.push(unit(k, s));
            let mut e = Entry::blank();
            e.target = t.into();
            e.status = Status::Done;
            e.mt = 1;
            tr.insert(k.to_string(), e);
        }
        p.files.insert("E.json".into(), tr);
        let views = vec![FileView { name: "E.json".into(), units, label: None }];
        let props = infer(&p, &views);
        let a = prepare_adoption(&p, &views, &props[0], "r:one", 10);
        apply_adoption(&mut p, &a, 10, &mut seq()).unwrap();
        (p, views)
    }
    fn put(p: &mut SavedProject, key: &str, e: Entry) {
        p.files.get_mut("E.json").unwrap().insert(key.into(), e);
    }
    fn change(p: &mut SavedProject, en: &str, uk: &str) {
        crate::termedit::save_term(p, &crate::termedit::TermForm { en: en.into(), uk: uk.into(), ..Default::default() }, 50, Some(en)).unwrap();
    }

    #[test]
    fn lock_protects_a_row_from_the_refresh_and_unlock_brings_it_back() {
        let (mut p, views) = linked();
        let e = lock(&p, &views, "E.json", "[1]", true).unwrap();
        assert_eq!(e.target, "Вартовий [Тулуб]", "текст не змінюється");
        put(&mut p, "[1]", e);
        change(&mut p, "guard", "Сторож");
        let plan = refresh(&p, &views, true);
        assert!(plan.skipped.iter().any(|s| s.key == "[1]" && s.why == Why::Locked));
        assert_eq!(plan.changes.len(), 2);
        let e = lock(&p, &views, "E.json", "[1]", false).unwrap();
        put(&mut p, "[1]", e);
        assert_eq!(refresh(&p, &views, true).changes.len(), 3);
    }

    #[test]
    fn detach_keeps_the_text_and_stops_following_the_record() {
        let (mut p, views) = linked();
        let segs = parts_of_row(&p, &views, "E.json", "[2]").unwrap();
        let head = segs.iter().find(|s| s.en == "head").unwrap().src;
        let e = detach_part(&p, &views, "E.json", "[2]", head).unwrap();
        assert_eq!(e.target, "Вартовий [Голова]");
        put(&mut p, "[2]", e);
        // запис «Head» змінюється, але від'єднана частина лишається
        change(&mut p, "head", "Макітра");
        let plan = refresh(&p, &views, true);
        assert!(plan.changes.iter().all(|c| c.key != "[2]"), "від'єднане не чіпається");
        // зміна головного слова торкається лише незакріпленої частини
        change(&mut p, "guard", "Сторож");
        let plan = refresh(&p, &views, true);
        let ch = plan.changes.iter().find(|c| c.key == "[2]").expect("головне слово оновлюється");
        assert_eq!(ch.next.target, "Сторож [Голова]");
    }

    #[test]
    fn override_then_restore_round_trips_through_the_record() {
        let (mut p, views) = linked();
        let torso = parts_of_row(&p, &views, "E.json", "[1]").unwrap().iter().find(|s| s.en == "torso").unwrap().src;
        let e = override_part(&p, &views, "E.json", "[1]", torso, "Корпус", 100).unwrap();
        assert_eq!(e.target, "Вартовий [Корпус]");
        assert_eq!(e.status, Status::Draft, "текст змінився — повернено в чернетку");
        assert_eq!(link_state(&cmp_of(&e.extra).unwrap(), &e.target), LinkState::Overridden);
        put(&mut p, "[1]", e);
        // зміна запису не затирає перевизначення
        change(&mut p, "torso", "Торс");
        assert!(refresh(&p, &views, true).changes.iter().all(|c| c.key != "[1]" || c.next.target == "Вартовий [Корпус]"));
        let e = restore_part(&p, &views, "E.json", "[1]", torso, 101).unwrap();
        assert_eq!(e.target, "Вартовий [Торс]", "успадкування повернуто: беремо актуальний запис");
        assert_eq!(link_state(&cmp_of(&e.extra).unwrap(), &e.target), LinkState::Linked);
    }

    #[test]
    fn a_rule_can_be_switched_off_for_one_row_only() {
        let (mut p, views) = linked();
        let e = set_rule_off_for_row(&p, &views, "E.json", "[3]", true).unwrap();
        put(&mut p, "[3]", e);
        change(&mut p, "guard", "Сторож");
        let plan = refresh(&p, &views, true);
        assert!(plan.skipped.iter().any(|s| s.key == "[3]" && s.why == Why::NoRule));
        assert_eq!(plan.changes.len(), 2);
        let e = set_rule_off_for_row(&p, &views, "E.json", "[3]", false).unwrap();
        put(&mut p, "[3]", e);
        assert_eq!(refresh(&p, &views, true).changes.len(), 3);
    }

    #[test]
    fn exceptions_on_ordinary_or_stale_rows_are_refused() {
        let (mut p, mut views) = linked();
        assert_eq!(lock(&p, &views, "E.json", "[9]", true), Err(EditError::NoRow));
        let mut plain = Entry::blank();
        plain.target = "Просто".into();
        p.files.get_mut("E.json").unwrap().insert("[7]".into(), plain);
        views[0].units.push(unit("[7]", "Just"));
        assert_eq!(lock(&p, &views, "E.json", "[7]", true), Err(EditError::NotComposed));
        views[0].units[0].source = "Guard [Torso of the beast]".into();
        assert_eq!(lock(&p, &views, "E.json", "[1]", true), Err(EditError::SourceChanged));
        let torso = [7, 12];
        assert_eq!(detach_part(&p, &views, "E.json", "[2]", [40, 41]), Err(EditError::NoPart));
        let _ = torso;
    }
}
