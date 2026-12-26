//! `workflow.ts`: правки, коментарі, ігнорування QA, повернення. `submit`/`approveEntry` залежать від QA й обгортання
//! (`qa.ts`, `wrap.ts`) і переносяться разом із ними.

use crate::js;
use crate::model::{next_mt, Comment, Entry, HistoryItem, Status, Translations, Unit};

pub const HISTORY_LIMIT: usize = 50;

/// Який прохід зараз: переклад чи вичитка.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    Translate,
    Review,
}

fn keep_last<T>(v: &mut Vec<T>, n: usize) {
    if v.len() > n {
        v.drain(..v.len() - n);
    }
}

/// Додає запис в історію (не змінюючи вхід), лишаючи найновіші `HISTORY_LIMIT`.
pub fn note(e: &Entry, what: &str, text: &str, who: &str, now: i64) -> Entry {
    let mut history = e.history.clone().unwrap_or_default();
    history.push(HistoryItem { at: now, who: who.into(), what: what.into(), text: text.into(), batch: None, prev: None, extra: Default::default() });
    keep_last(&mut history, HISTORY_LIMIT);
    Entry { history: Some(history), ..e.clone() }
}

/// Id коментаря: власний або виведений з автора, часу й тексту (у старих коментарів його немає).
pub fn comment_id(c: &Comment) -> String {
    match &c.id {
        Some(id) => id.clone(),
        None => format!("{}.{}", c.at, js::hash_text(&format!("{}\u{1}{}", c.who, c.text))),
    }
}

/// Додає коментар. Коментар — не зміна перекладу, тому `mt` лишається.
pub fn add_comment(e: Option<&Entry>, who: &str, text: &str, now: i64, reply_to: Option<&str>) -> Entry {
    let base = e.cloned().unwrap_or_else(Entry::blank);
    let c = Comment {
        who: who.into(),
        at: now,
        text: text.into(),
        id: Some(format!("{}.{}", now, js::hash_text(&format!("{}\u{1}{}", who, text)))),
        re: reply_to.filter(|r| !r.is_empty()).map(String::from),
        res: None,
        ed: None,
        del: None,
        extra: Default::default(),
    };
    let mut comments = base.comments.clone().unwrap_or_default();
    comments.push(c);
    Entry { comments: Some(comments), ..base }
}

/// Ігнорувати (або перестати) одне попередження QA рядка. Має власний годинник і не чіпає `mt`.
pub fn set_ignored(e: &Entry, key: &str, on: bool, now: i64) -> Entry {
    let cur = e.ign.clone().unwrap_or_default();
    let ign: Vec<String> = if on {
        // `new Set([...cur, key])` лишає перше входження кожного значення
        let mut seen: Vec<String> = Vec::new();
        for k in cur.into_iter().chain(std::iter::once(key.to_string())) {
            if !seen.contains(&k) {
                seen.push(k);
            }
        }
        seen
    } else {
        cur.into_iter().filter(|k| k != key).collect()
    };
    Entry { ign: Some(ign), ign_at: Some(now), ..e.clone() }
}

/// Позначає рядок системним: переклад порожній (гра бере оригінал і нічого не копіюється), стан «вичитано», ключ у `ign`.
pub fn mark_system(prev: Option<&Entry>, unit: &Unit, now: i64) -> Entry {
    let base = prev.cloned().unwrap_or_else(Entry::blank);
    let mut e = set_ignored(&base, crate::progress::SYSTEM_KEY, true, now);
    e.target = String::new();
    e.status = Status::Appr;
    e.src = Some(unit.source.clone());
    e.returned = Some(false);
    e.orig = None;
    e.mt = next_mt(prev.map(|p| p.mt), now);
    e
}

/// Знімає позначку «системний»: рядок знову без перекладу, у роботі (ключ у `ign` лишається: без стану «вичитано» він нічого не означає).
pub fn unmark_system(prev: &Entry, now: i64) -> Entry {
    Entry { status: Status::New, mt: next_mt(Some(prev.mt), now), ..prev.clone() }
}

/// Застосовує правку тексту й повертає новий запис.
pub fn edit(prev: Option<&Entry>, unit: &Unit, text: &str, stage: Stage, now: i64) -> Entry {
    let mut e = prev.cloned().unwrap_or_else(Entry::blank);
    e.target = text.into();
    e.src = Some(unit.source.clone());
    e.mt = next_mt(prev.map(|p| p.mt), now);
    if text.is_empty() {
        e.status = Status::New;
        e.returned = Some(false);
        return e;
    }
    // у проході перекладу будь-який завершений стан падає до чернетки; у вичитці лише новий рядок стає чернеткою
    let to_draft = match stage {
        Stage::Translate => matches!(e.status, Status::New | Status::Done | Status::Appr),
        Stage::Review => e.status == Status::New,
    };
    if to_draft {
        e.status = Status::Draft;
    }
    e
}

/// Вичитувач повертає рядок перекладачеві.
pub fn send_back(prev: &Entry, now: i64) -> Entry {
    Entry { status: Status::Draft, returned: Some(true), mt: next_mt(Some(prev.mt), now), ..prev.clone() }
}

/// Оригінал гри змінився після того, як переклад було написано.
pub fn source_changed(entry: Option<&Entry>, unit: &Unit) -> bool {
    match entry {
        Some(e) => !e.target.is_empty() && e.src.as_deref().is_some_and(|s| s != unit.source),
        None => false,
    }
}

/// Захист оригіналів від підміни перекладом. Файл гри міг уже містити наш переклад (збірка пише в нього; його могла
/// переписати й інша програма чи стара версія), тоді «оригінал» з файлу — це переклад. Якщо текст у грі дослівно
/// збігається з перекладом рядка, а запам'ятований проєктом оригінал (`src`, а за його браком — знімок рядків гри)
/// інший, оригіналом лишається запам'ятований. Повертає, у скількох рядках це довелось зробити.
pub fn keep_saved_sources(views: &mut [crate::project::FileView], files: &indexmap::IndexMap<String, Translations>, snap: Option<&indexmap::IndexMap<String, Vec<Unit>>>) -> usize {
    let mut fixed = 0;
    for v in views.iter_mut() {
        let Some(ents) = files.get(&v.name) else { continue };
        let old: Option<std::collections::HashMap<&str, &str>> = snap.and_then(|s| s.get(&v.name)).map(|us| us.iter().map(|u| (u.key.as_str(), u.source.as_str())).collect());
        for u in v.units.iter_mut() {
            let Some(e) = ents.get(&u.key) else { continue };
            let t = js::trim(&e.target);
            if t.is_empty() || js::trim(&u.source) != t {
                continue;
            }
            let saved = e.src.as_deref().or_else(|| old.as_ref().and_then(|m| m.get(u.key.as_str()).copied()));
            if let Some(s) = saved.filter(|s| !s.is_empty() && js::trim(s) != t) {
                u.source = s.to_string();
                fixed += 1;
            }
        }
    }
    fixed
}

/// Після повторного читання файлів гри: перекладені рядки зі зміненим оригіналом повертаються в чернетки.
/// Повертає ключі, які змінилися.
pub fn reconcile(units: &[Unit], entries: &mut Translations, now: i64) -> Vec<String> {
    let mut changed = Vec::new();
    for u in units {
        let Some(e) = entries.get(&u.key) else { continue };
        if !source_changed(Some(e), u) {
            continue;
        }
        changed.push(u.key.clone());
        if matches!(e.status, Status::Done | Status::Appr) {
            let next = Entry { status: Status::Draft, mt: next_mt(Some(e.mt), now), ..e.clone() };
            entries.insert(u.key.clone(), next);
        }
    }
    changed
}

/// Результат відправлення: новий запис чи причина відмови.
#[allow(clippy::large_enum_variant)]
#[derive(Clone, Debug, PartialEq)]
pub enum SubmitResult {
    Ok(Entry),
    Err(String),
}

#[derive(Clone)]
pub struct SubmitOptions {
    pub block_errors: bool,
    pub qa: crate::qa::QaOptions,
}
impl Default for SubmitOptions {
    fn default() -> Self {
        SubmitOptions { block_errors: true, qa: crate::qa::default_qa() }
    }
}

/// Надіслати на вичитку (прохід перекладу) або затвердити (прохід вичитки).
pub fn submit(prev: Option<&Entry>, unit: &Unit, stage: Stage, now: i64, opts: &SubmitOptions) -> SubmitResult {
    use crate::qa::{active_issues, Severity, UnitLike};
    let Some(prev) = prev.filter(|p| !js::trim(&p.target).is_empty()) else { return SubmitResult::Err("Переклад порожній".into()) };
    match stage {
        Stage::Translate => {
            if prev.status == Status::Done {
                return SubmitResult::Err("Рядок уже надіслано".into());
            }
            if prev.status == Status::Appr {
                return SubmitResult::Err("Рядок уже вичитано".into());
            }
        }
        Stage::Review => {
            if !matches!(prev.status, Status::Done | Status::Appr) {
                return SubmitResult::Err("Рядок ще не надіслано".into());
            }
        }
    }
    let mut prev = prev.clone();
    // режим перенесення «у тексті»: переноси ставляться при надсиланні, тож вичитується те, що покаже гра
    let like = UnitLike::from(unit);
    if let Some(plan) = &opts.qa.wrap {
        let m = crate::wrap::MessageLike { kind: like.kind.clone(), key: like.key.clone(), face: like.face.clone(), source: Some(like.source.clone()) };
        if stage == Stage::Translate && plan.settings.mode == crate::wrapconfig::WrapMode::Text && crate::wrap::is_message_unit(&m) {
            let w = crate::wrap::wrap_message(plan, &m, &prev.target);
            if w.changed {
                prev.target = w.text;
            }
        }
    }
    if opts.block_errors {
        let errors: Vec<String> = active_issues(&like, Some(&prev), &opts.qa).into_iter().filter(|i| i.severity == Severity::Bad).map(|i| i.message).collect();
        if !errors.is_empty() {
            return SubmitResult::Err(format!("Є помилка QA: {}", errors.join("; ")));
        }
    }
    let mut e = Entry { mt: next_mt(Some(prev.mt), now), src: Some(unit.source.clone()), ..prev };
    if stage == Stage::Translate {
        e.status = Status::Done;
        e.orig = Some(e.target.clone());
        e.returned = Some(false);
    } else {
        e.status = Status::Appr;
    }
    SubmitResult::Ok(e)
}

/// Затвердити рядок одним кроком: чернетка спершу надсилається (щоб історія знала обидва), потім затверджується. Відмова з
/// причиною, коли нема перекладу чи його надсилання блокує помилка QA. Уже затверджений лишається затвердженим.
pub fn approve_entry(prev: Option<&Entry>, unit: &Unit, now: i64, opts: &SubmitOptions) -> SubmitResult {
    let Some(p) = prev.filter(|p| !js::trim(&p.target).is_empty()) else { return SubmitResult::Err("Переклад порожній".into()) };
    let mut next = p.clone();
    if !matches!(next.status, Status::Done | Status::Appr) {
        match submit(Some(&next), unit, Stage::Translate, now, opts) {
            SubmitResult::Ok(e) => next = e,
            err => return err,
        }
    }
    submit(Some(&next), unit, Stage::Review, now, opts)
}

#[cfg(test)]
mod keep_sources_tests {
    use super::*;
    use crate::model::UnitKind;
    use crate::project::FileView;
    use indexmap::IndexMap;

    fn unit(key: &str, src: &str) -> Unit {
        Unit { key: key.into(), source: src.into(), speaker: String::new(), face: None, event: None, note: None, db_note: None, page: None, kind: UnitKind::Dialogue, context: String::new() }
    }
    fn entry(target: &str, src: Option<&str>) -> Entry {
        Entry { target: target.into(), status: Status::Done, src: src.map(String::from), ..Entry::blank() }
    }

    #[test]
    fn a_game_file_that_already_holds_the_translation_does_not_replace_the_original() {
        let mut views = vec![FileView { name: "Map001.json".into(), units: vec![unit("a", "Велика зала"), unit("b", "Hero"), unit("c", "Нове"), unit("d", "Велика зала")], label: None }];
        let mut ents: Translations = IndexMap::new();
        ents.insert("a".into(), entry("Велика зала", Some("Great Hall")));
        ents.insert("b".into(), entry("Hero", Some("Hero"))); // оригінал і переклад однакові від початку: нічого не міняти
        ents.insert("c".into(), entry("Нове", None)); // немає ні src, ні знімка: нічого вгадувати
        ents.insert("d".into(), entry("Велика зала", None)); // src немає, але є знімок
        let files: IndexMap<String, Translations> = IndexMap::from([("Map001.json".to_string(), ents)]);
        let snap: IndexMap<String, Vec<Unit>> = IndexMap::from([("Map001.json".to_string(), vec![unit("d", "Great Hall")])]);
        let n = keep_saved_sources(&mut views, &files, Some(&snap));
        assert_eq!(n, 2);
        let src: Vec<&str> = views[0].units.iter().map(|u| u.source.as_str()).collect();
        assert_eq!(src, ["Great Hall", "Hero", "Нове", "Great Hall"]);
        // і після цього рядок не вважається змінений
        assert!(!source_changed(files["Map001.json"].get("a"), &views[0].units[0]));
        // повторно нічого не робиться
        assert_eq!(keep_saved_sources(&mut views, &files, Some(&snap)), 0);
    }
}
