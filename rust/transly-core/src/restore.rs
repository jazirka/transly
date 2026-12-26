//! Відновлення проєкту з попередньої версії (наприклад, зі старого коміту GitHub).
//!
//! Попередня версія читається як окремий проєкт (`filesync::project_from_files`), а відновлення — це **план змін**: для кожного рядка, де переклад чи
//! статус відрізняються від тієї версії, записується стан тієї версії однією дією журналу, яку можна скасувати. Записи відновлення стають
//! найновішими (`mt` = зараз), тож наступна синхронізація з GitHub не поверне новіші правки з репозиторію назад.

use crate::journal::RowChange;
use crate::model::Entry;
use crate::project::SavedProject;

/// Що змінить відновлення.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RestoreSummary {
    /// Файлів гри, де щось зміниться.
    pub files: usize,
    /// Рядків, що зміняться.
    pub rows: usize,
    /// Рядків, де повернеться інший (старіший) переклад.
    pub restored: usize,
    /// Рядків, де переклад буде очищено (їх у тій версії ще не було).
    pub cleared: usize,
    /// Рядків, де переклад з’явиться (у поточній версії він порожній).
    pub filled: usize,
    /// Рядків, де зміниться лише статус (чернетка, надіслано, вичитано).
    pub status_only: usize,
    pub terms_now: usize,
    pub terms_then: usize,
    pub memory_now: usize,
    pub memory_then: usize,
}

fn same(a: Option<&Entry>, b: Option<&Entry>) -> bool {
    let t = |e: Option<&Entry>| e.map_or(String::new(), |e| e.target.clone());
    let s = |e: Option<&Entry>| e.map_or(Entry::blank().status, |e| e.status);
    t(a) == t(b) && s(a) == s(b)
}

/// Що треба записати, щоб переклади `local` стали такими, як у `old`; `now` — час відновлення (запис стає найновішим).
pub fn plan_restore(local: &SavedProject, old: &SavedProject, now: i64) -> (Vec<RowChange>, RestoreSummary) {
    let mut sum = RestoreSummary { terms_now: local.terms.len(), terms_then: old.terms.len(), memory_now: local.memory.len(), memory_then: old.memory.len(), ..Default::default() };
    let mut changes = Vec::new();
    let mut names: Vec<&String> = local.files.keys().collect();
    for n in old.files.keys() {
        if !local.files.contains_key(n) {
            names.push(n);
        }
    }
    for name in names {
        let (cur, was) = (local.files.get(name), old.files.get(name));
        let mut keys: Vec<&String> = cur.map(|m| m.keys().collect()).unwrap_or_default();
        for k in was.map(|m| m.keys()).into_iter().flatten() {
            if !cur.is_some_and(|m| m.contains_key(k)) {
                keys.push(k);
            }
        }
        let before = changes.len();
        for key in keys {
            let (c, o) = (cur.and_then(|m| m.get(key)), was.and_then(|m| m.get(key)));
            if same(c, o) {
                continue;
            }
            let (c_t, o_t) = (c.map_or("", |e| e.target.as_str()), o.map_or("", |e| e.target.as_str()));
            if c_t == o_t {
                sum.status_only += 1;
            } else if o_t.is_empty() {
                sum.cleared += 1;
            } else if c_t.is_empty() {
                sum.filled += 1;
            } else {
                sum.restored += 1;
            }
            let base = c.cloned().unwrap_or_else(Entry::blank);
            let next = Entry { target: o_t.to_string(), status: o.map_or(Entry::blank().status, |e| e.status), mt: now, ..base };
            changes.push(RowChange { file: name.clone(), key: key.clone(), next, text: o_t.to_string(), what: Some("відновлено з попередньої версії".into()) });
        }
        if changes.len() > before {
            sum.files += 1;
        }
    }
    sum.rows = changes.len();
    (changes, sum)
}

/// Глосарій і пам’ять перекладів: терміни, видалені терміни, пам’ять і розділ `lex` (сутності, правила) стають такими, як у `old`.
pub fn restore_glossary(local: &mut SavedProject, old: &SavedProject) {
    local.terms = old.terms.clone();
    local.memory = old.memory.clone();
    local.deleted_terms = old.deleted_terms.clone();
    match old.extra.get("lex") {
        Some(v) => {
            local.extra.insert("lex".into(), v.clone());
        }
        None => {
            local.extra.shift_remove("lex");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Status;
    use serde_json::json;

    fn project(rows: &[(&str, &str, &str, Status)]) -> SavedProject {
        let mut p: SavedProject = serde_json::from_value(json!({"version":1,"name":"G","sourceLang":"en","targetLang":"uk","resetEpoch":0,"files":{},"memory":[],"terms":[],"settings":{}})).unwrap();
        for (f, k, t, s) in rows {
            p.files.entry((*f).to_string()).or_default().insert((*k).to_string(), Entry { target: (*t).to_string(), status: *s, ..Entry::blank() });
        }
        p
    }

    #[test]
    fn a_plan_makes_translations_match_the_older_version() {
        let old = project(&[("A.json", "1", "Старий", Status::Appr), ("A.json", "2", "Другий", Status::Draft), ("A.json", "3", "Той самий", Status::Done)]);
        let now = project(&[("A.json", "1", "Новий", Status::Done), ("A.json", "2", "", Status::New), ("A.json", "3", "Той самий", Status::Done), ("A.json", "4", "Пізніший", Status::Draft), ("B.json", "1", "Інший файл", Status::Draft)]);
        let (changes, s) = plan_restore(&now, &old, 5000);
        assert_eq!((s.rows, s.files, s.restored, s.filled, s.cleared, s.status_only), (4, 2, 1, 1, 2, 0), "{s:?}");
        let get = |f: &str, k: &str| changes.iter().find(|c| c.file == f && c.key == k).unwrap();
        assert_eq!((get("A.json", "1").next.target.as_str(), get("A.json", "1").next.status), ("Старий", Status::Appr));
        assert_eq!(get("A.json", "2").next.target, "Другий");
        assert_eq!(get("A.json", "4").next.target, "", "рядка ще не було в тій версії: очищено");
        assert_eq!(get("B.json", "1").next.status, Status::New, "файл, якого не було: очищено");
        assert!(changes.iter().all(|c| c.next.mt == 5000), "відновлені записи найновіші");
        assert!(!changes.iter().any(|c| c.key == "3" && c.file == "A.json"), "однакове не чіпається");
    }

    #[test]
    fn only_a_status_change_is_counted_separately() {
        let old = project(&[("A.json", "1", "Той самий", Status::Appr)]);
        let now = project(&[("A.json", "1", "Той самий", Status::Draft)]);
        let (c, s) = plan_restore(&now, &old, 1);
        assert_eq!((c.len(), s.status_only, s.restored), (1, 1, 0));
        assert!(plan_restore(&old, &old, 1).0.is_empty());
    }

    #[test]
    fn the_glossary_and_memory_return_to_the_older_state() {
        let mut now = project(&[]);
        now.terms = vec![json!({"en":"new","uk":"новий"})];
        now.memory = vec![json!({"s":"a","t":"б"})];
        now.extra.insert("lex".into(), json!({"version":1,"entities":{"x":1}}));
        let mut old = project(&[]);
        old.terms = vec![json!({"en":"old","uk":"старий"}), json!({"en":"two","uk":"два"})];
        restore_glossary(&mut now, &old);
        assert_eq!((now.terms.len(), now.memory.len(), now.extra.get("lex").is_none()), (2, 0, true));
    }
}
