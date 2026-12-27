//! Єдиний пошук: рядки гри, код гри (js), терміни, пам'ять перекладів і заміна в перекладах. Раніше це були три окремі вікна
//! («Пошук скрізь», «Знайти й замінити», «Пошук у файлах гри»); тут — спільна логіка для одного вікна.

use super::*;
use transly_core::findreplace::search_pattern;
use transly_platform::JsHit;

/// Який стан рядка показувати.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum StateFilter {
    #[default]
    All,
    Untranslated,
    Draft,
    Sent,
    Approved,
    Qa,
    System,
}

impl StateFilter {
    pub const ALL: [StateFilter; 7] = [StateFilter::All, StateFilter::Untranslated, StateFilter::Draft, StateFilter::Sent, StateFilter::Approved, StateFilter::Qa, StateFilter::System];
    pub fn label(self) -> &'static str {
        match self {
            StateFilter::All => "Усі",
            StateFilter::Untranslated => "Без перекладу",
            StateFilter::Draft => "Чернетки",
            StateFilter::Sent => "Надіслані",
            StateFilter::Approved => "Вичитані",
            StateFilter::Qa => "Помилки QA",
            StateFilter::System => "Системні",
        }
    }
}

/// Запит єдиного пошуку: що шукати, де (оригінал, переклад, ключі), у яких файлах і з яким станом рядка.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SearchQuery {
    pub text: String,
    pub case: bool,
    pub word: bool,
    pub forms: bool,
    pub src: bool,
    pub tr: bool,
    pub key: bool,
    /// `None` — усі файли; `Some` — лише ці (поточний чи вибрані).
    pub files: Option<Vec<usize>>,
    pub state: StateFilter,
}

impl Default for SearchQuery {
    fn default() -> Self {
        SearchQuery { text: String::new(), case: false, word: false, forms: false, src: true, tr: true, key: false, files: None, state: StateFilter::All }
    }
}

#[derive(Clone, Debug)]
pub struct RowHit {
    pub file: usize,
    pub row: usize,
    pub key: String,
    pub file_name: String,
    pub source: String,
    pub target: String,
    pub status: RowStatus,
    pub system: bool,
}

#[derive(Clone, Debug)]
pub struct MemHit {
    pub source: String,
    pub target: String,
    pub score: i64,
}

/// Усе знайдене одним запитом.
#[derive(Clone, Debug, Default)]
pub struct UnifiedHits {
    pub files: Vec<(usize, String)>,
    pub rows: Vec<RowHit>,
    /// Скільки рядків збіглось насправді (до `ROWS_LIMIT`); `rows` може бути коротшим.
    pub rows_total: usize,
    pub code: Vec<JsHit>,
    pub code_truncated: bool,
    pub terms: Vec<(String, String)>,
    pub memory: Vec<MemHit>,
}

/// Найбільше збігів рядків, які рахуються й показуються.
pub const ROWS_LIMIT: usize = 5000;

/// Рядок, що зміниться при заміні: що було й що стане.
#[derive(Clone, Debug)]
pub struct ReplaceRow {
    pub file: usize,
    pub row: usize,
    pub key: String,
    pub before: String,
    pub after: String,
    pub approved: bool,
}

/// Збережений пошук (лежить у налаштуваннях проєкту).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SavedSearch {
    pub text: String,
    pub case: bool,
    pub word: bool,
    pub forms: bool,
}

impl AppState {
    fn query_regex(q: &SearchQuery) -> Option<fancy_regex::Regex> {
        (!q.text.trim().is_empty()).then(|| search_pattern(q.text.trim(), q.word, q.case, q.forms))
    }

    /// Чи рядок має помилку QA (для фільтра «Помилки QA»).
    fn row_has_qa_error(&self, f: usize, r: usize, qa: &transly_core::qa::QaOptions) -> bool {
        let Some(v) = self.views.get(f) else { return false };
        let Some(u) = v.units.get(r) else { return false };
        transly_core::queue::row_in_queue(transly_core::queue::QueueKind::Error, u, self.entry(f, r), qa)
    }

    /// Усі збіги запиту. `with_code` — шукати ще й у файлах гри (це читання теки `js`, тож не для кожного кадру).
    pub fn search_unified(&self, q: &SearchQuery, with_code: bool) -> UnifiedHits {
        let mut hits = UnifiedHits::default();
        let text = q.text.trim();
        if text.is_empty() {
            return hits;
        }
        let Some(re) = Self::query_regex(q) else { return hits };
        let lower = text.to_lowercase();
        hits.files = self.views.iter().enumerate().filter(|(_, v)| v.name.to_lowercase().contains(&lower)).take(8).map(|(i, v)| (i, v.name.clone())).collect();
        let qa = (q.state == StateFilter::Qa).then(|| self.qa_options());
        'outer: for (fi, v) in self.views.iter().enumerate() {
            if q.files.as_ref().is_some_and(|l| !l.contains(&fi)) {
                continue;
            }
            for (ri, u) in v.units.iter().enumerate() {
                let target = self.target_of(fi, ri);
                let hit = (q.src && re.is_match(&u.source).unwrap_or(false)) || (q.tr && !target.is_empty() && re.is_match(&target).unwrap_or(false)) || (q.key && re.is_match(&u.key).unwrap_or(false));
                if !hit {
                    continue;
                }
                let system = self.is_system_row(fi, ri);
                let status = self.status_of(fi, ri);
                let ok = match q.state {
                    StateFilter::All => true,
                    StateFilter::Untranslated => status == RowStatus::Untranslated && !system,
                    StateFilter::Draft => status == RowStatus::Draft,
                    StateFilter::Sent => status == RowStatus::Sent,
                    StateFilter::Approved => status == RowStatus::Approved && !system,
                    StateFilter::System => system,
                    StateFilter::Qa => qa.as_ref().is_some_and(|o| self.row_has_qa_error(fi, ri, o)),
                };
                if !ok {
                    continue;
                }
                hits.rows_total += 1;
                hits.rows.push(RowHit { file: fi, row: ri, key: u.key.clone(), file_name: v.name.clone(), source: u.source.clone(), target, status, system });
                if hits.rows_total >= ROWS_LIMIT {
                    break 'outer;
                }
            }
        }
        // код гри не має «стану», тож фільтр стану його ховає; у файлах гри не обмежуємо вибором файлів проєкту
        if with_code && q.state == StateFilter::All && q.files.is_none() {
            if let Ok(res) = self.search_game_js(text, q.case) {
                hits.code_truncated = res.truncated;
                hits.code = res.hits.into_iter().filter(|h| re.is_match(&h.text).unwrap_or(false)).collect();
            }
            let skip_pre = q.forms || text.chars().any(|c| "'’ʼ`".contains(c));
            hits.code.extend(self.search_game_data(&re, text, skip_pre));
        }
        hits.terms = self.terms().into_iter().filter(|t| re.is_match(&t.en).unwrap_or(false) || re.is_match(&t.uk).unwrap_or(false)).take(50).map(|t| (t.en, t.uk)).collect();
        self.ensure_tm();
        if let Some((_, idx)) = self.tm_cache.borrow().as_ref() {
            hits.memory = idx.find(text, &FindOpts { min: Some(70.0), limit: Some(30), exclude: None }).into_iter().map(|m| MemHit { source: m.s, target: m.t, score: m.score }).collect();
        }
        hits
    }

    /// Службові тексти файлів даних гри, яких застосунок не витягує в рядки: скрипти (команди 355/655), команди плагінів (356/357), коментарі й решта.
    /// Допомагає знайти, звідки в грі береться текст, якого нема серед рядків. Лише читання: файли гри не змінюються.
    fn search_game_data(&self, re: &fancy_regex::Regex, needle: &str, skip_pre: bool) -> Vec<JsHit> {
        let esc = serde_json::to_string(needle).map(|t| t[1..t.len() - 1].to_lowercase()).unwrap_or_default();
        let mut out = Vec::new();
        for (name, text) in &self.game_raw {
            if !skip_pre && !text.to_lowercase().contains(&esc) {
                continue;
            }
            let Ok(root) = serde_json::from_str::<serde_json::Value>(text) else { continue };
            // що з цього файлу вже є серед рядків (оригінали й їхні окремі рядки): це знаходиться в «Рядках гри»
            let mut known: std::collections::HashSet<&str> = std::collections::HashSet::new();
            for v in self.views.iter().filter(|v| &v.name == name) {
                for u in &v.units {
                    known.insert(u.source.as_str());
                    known.extend(u.source.split('\n'));
                }
            }
            let short = name.rsplit('/').next().unwrap_or(name).to_string();
            let mut found: Vec<(String, Option<i64>, String)> = Vec::new();
            walk_strings(&root, String::new(), None, &mut |path, code, leaf| {
                if leaf.len() <= 4000 && !known.contains(leaf) && re.is_match(leaf).unwrap_or(false) {
                    found.push((path.to_string(), code, leaf.to_string()));
                }
            });
            for (path, code, leaf) in found {
                let m = re.find(&leaf).ok().flatten();
                let (a, b) = m.map_or((0, 0), |m| (leaf[..m.start()].chars().count(), leaf[..m.end()].chars().count()));
                // фрагмент навколо збігу: довгі тексти обрізаються
                let from = a.saturating_sub(50);
                let snippet: String = leaf.chars().skip(from).take(160).collect();
                out.push(JsHit { file: short.clone(), path: path.clone(), line: 0, text: snippet, at: (a - from, (b - from).min(160)), context: format!("{} · {path}\n{leaf}", command_kind(code)) });
                if out.len() >= 300 {
                    return out;
                }
            }
        }
        out
    }

    /// Рядки, де заміна щось змінить (лише переклад). `skip_approved` — вичитані рядки пропускаються (вони лишаються в списку з позначкою).
    pub fn replace_candidates(&self, q: &SearchQuery, replacement: &str) -> Vec<ReplaceRow> {
        let Some(re) = Self::query_regex(q) else { return Vec::new() };
        let mut out = Vec::new();
        for (fi, v) in self.views.iter().enumerate() {
            if q.files.as_ref().is_some_and(|l| !l.contains(&fi)) {
                continue;
            }
            for (ri, u) in v.units.iter().enumerate() {
                let target = self.target_of(fi, ri);
                if target.is_empty() || !re.is_match(&target).unwrap_or(false) {
                    continue;
                }
                let after = re.replace_all(&target, fancy_regex::NoExpand(replacement)).into_owned();
                if after != target {
                    out.push(ReplaceRow { file: fi, row: ri, key: u.key.clone(), before: target, after, approved: self.status_of(fi, ri) == RowStatus::Approved });
                    if out.len() >= ROWS_LIMIT {
                        return out;
                    }
                }
            }
        }
        out
    }

    /// Замінює в перекладах вибраних рядків (`only`: пари «файл, рядок»; `None` — усіх), однією дією журналу, яку можна скасувати. Повертає, скільки рядків змінено.
    pub fn apply_replace(&mut self, q: &SearchQuery, replacement: &str, only: Option<&std::collections::HashSet<(usize, usize)>>, skip_approved: bool) -> Result<usize, String> {
        let cands = self.replace_candidates(q, replacement);
        let p = self.project.as_ref().ok_or("Проєкт не відкрито")?;
        let now = now_ms();
        let changes: Vec<transly_core::journal::RowChange> = cands
            .iter()
            .filter(|c| !(skip_approved && c.approved) && only.is_none_or(|s| s.contains(&(c.file, c.row))))
            .filter_map(|c| {
                let name = &self.views.get(c.file)?.name;
                let cur = p.files.get(name)?.get(&c.key)?;
                Some(transly_core::journal::RowChange { file: name.clone(), key: c.key.clone(), next: Entry { target: c.after.clone(), mt: now, ..cur.clone() }, text: c.after.clone(), what: None })
            })
            .collect();
        if changes.is_empty() {
            return Ok(0);
        }
        let n = changes.len();
        let who = self.who();
        let mut rand = Self::seeded_rand();
        let p = self.project.as_mut().ok_or("Проєкт не відкрито")?;
        let id = commit_rows(&mut p.files, &changes, "replace", &who, now, None, &mut rand);
        self.note_undo(&id);
        self.rev += 1;
        self.dirty = true;
        Ok(n)
    }

    /// Позначає системними порожні рядки з результатів (рядки з перекладом не чіпаються).
    pub fn mark_found_system(&mut self, rows: &[RowHit]) -> String {
        let mut by_file: std::collections::BTreeMap<usize, std::collections::HashSet<usize>> = Default::default();
        for r in rows {
            by_file.entry(r.file).or_default().insert(r.row);
        }
        let (mut done, mut skipped) = (0usize, 0usize);
        for (f, set) in by_file {
            let empty: std::collections::HashSet<usize> = set.iter().copied().filter(|r| self.target_of(f, *r).is_empty() && !self.is_system_row(f, *r)).collect();
            skipped += set.len() - empty.len();
            if empty.is_empty() {
                continue;
            }
            let before = self.rows_system_count(f);
            self.set_system(f, &empty, true);
            done += self.rows_system_count(f).saturating_sub(before);
        }
        if done == 0 {
            "Немає порожніх рядків, які можна позначити системними".into()
        } else {
            format!("Позначено системними: {done}{}. Можна скасувати («Скасувати»)", if skipped > 0 { format!(", пропущено (є переклад чи вже системні): {skipped}") } else { String::new() })
        }
    }

    fn rows_system_count(&self, f: usize) -> usize {
        self.views.get(f).map_or(0, |v| (0..v.units.len()).filter(|r| self.is_system_row(f, *r)).count())
    }

    /// Збережені пошуки проєкту.
    pub fn saved_searches(&self) -> Vec<SavedSearch> {
        let arr = self.project.as_ref().and_then(|p| p.settings.get("savedSearches")).and_then(|v| v.as_array()).cloned().unwrap_or_default();
        arr.iter()
            .filter_map(|v| {
                Some(SavedSearch { text: v.get("q")?.as_str()?.to_string(), case: v.get("case").and_then(|b| b.as_bool()) == Some(true), word: v.get("word").and_then(|b| b.as_bool()) == Some(true), forms: v.get("forms").and_then(|b| b.as_bool()) == Some(true) })
            })
            .collect()
    }

    /// Додає пошук до збережених (однаковий не дублюється).
    pub fn save_search(&mut self, s: &SavedSearch) {
        if s.text.trim().is_empty() || self.saved_searches().contains(s) {
            return;
        }
        let Some(p) = self.project.as_mut() else { return };
        let mut arr = p.settings.get("savedSearches").and_then(|v| v.as_array()).cloned().unwrap_or_default();
        arr.push(serde_json::json!({ "q": s.text, "case": s.case, "word": s.word, "forms": s.forms }));
        p.settings.insert("savedSearches".into(), serde_json::Value::Array(arr));
        p.settings_at = Some(now_ms());
        self.rev += 1;
        self.dirty = true;
    }
}

/// Обходить усі рядкові значення JSON: шлях (`events[3].pages[0].list[12].parameters[0]`), код команди події (якщо є) і сам рядок.
fn walk_strings(v: &serde_json::Value, path: String, code: Option<i64>, f: &mut dyn FnMut(&str, Option<i64>, &str)) {
    match v {
        serde_json::Value::String(s) => f(&path, code, s),
        serde_json::Value::Array(a) => {
            for (i, x) in a.iter().enumerate() {
                walk_strings(x, format!("{path}[{i}]"), code, f);
            }
        }
        serde_json::Value::Object(o) => {
            let here = o.get("code").and_then(|c| c.as_i64()).filter(|_| o.contains_key("parameters")).or(code);
            for (k, x) in o {
                walk_strings(x, if path.is_empty() { k.clone() } else { format!("{path}.{k}") }, here, f);
            }
        }
        _ => {}
    }
}

/// Що це за команда події за її кодом (для підписів у результатах пошуку).
pub fn command_kind(code: Option<i64>) -> String {
    match code {
        Some(355) | Some(655) => "Скрипт (команда події 355)".into(),
        Some(356) => "Команда плагіна (356)".into(),
        Some(357) => "Команда плагіна MZ (357)".into(),
        Some(108) | Some(408) => "Коментар у події (108)".into(),
        Some(101) | Some(401) => "Показати текст (401)".into(),
        Some(102) => "Вибір варіанта (102)".into(),
        Some(n) => format!("Команда події {n}"),
        None => "Поле даних".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn game(base: &std::path::Path) -> PathBuf {
        let data = base.join("G").join("data");
        std::fs::create_dir_all(&data).unwrap();
        std::fs::write(data.join("Items.json"), r#"[null,{"id":1,"name":"Options","description":"Change the options.","note":""},{"id":2,"name":"Potion","description":"Heals.","note":""}]"#).unwrap();
        std::fs::write(data.join("Skills.json"), r#"[null,{"id":1,"name":"Hit","description":"Weighs the Options.","message1":"","message2":"","note":""}]"#).unwrap();
        data
    }

    #[test]
    fn rows_are_found_by_original_translation_and_key_with_filters() {
        let base = std::env::temp_dir().join(format!("transly-usearch-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let mut s = AppState::default();
        s.open_game(&game(&base)).unwrap();
        let f = s.file_names().iter().position(|n| n == "Items.json").unwrap();
        let r = (0..s.row_count(f)).find(|r| s.source_of(f, *r) == "Options").unwrap();
        s.submit(f, r, "Опції").unwrap();
        let mut q = SearchQuery { text: "options".into(), ..Default::default() };
        let h = s.search_unified(&q, false);
        assert!(h.rows.len() >= 3, "оригінали, що містять слово: {}", h.rows.len());
        // лише переклад
        q.text = "опці".into();
        q.src = false;
        assert_eq!(s.search_unified(&q, false).rows.len(), 1);
        // усі форми слова знаходять «Опції» за «опція»
        q.text = "опція".into();
        assert_eq!(s.search_unified(&q, false).rows.len(), 0);
        q.forms = true;
        assert_eq!(s.search_unified(&q, false).rows.len(), 1);
        // фільтр стану й файлів
        q = SearchQuery { text: "options".into(), state: StateFilter::Untranslated, ..Default::default() };
        let untr = s.search_unified(&q, false);
        assert!(untr.rows.iter().all(|r| r.status == RowStatus::Untranslated));
        q.files = Some(vec![f]);
        assert!(s.search_unified(&q, false).rows.iter().all(|r| r.file == f));
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn replace_changes_only_chosen_translations_skips_approved_and_can_be_undone() {
        let base = std::env::temp_dir().join(format!("transly-usearch-rep-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let mut s = AppState::default();
        s.open_game(&game(&base)).unwrap();
        let f = s.file_names().iter().position(|n| n == "Items.json").unwrap();
        let rows: Vec<usize> = (0..s.row_count(f)).filter(|r| s.source_of(f, *r).contains("ptions")).collect();
        s.submit(f, rows[0], "Опції гри").unwrap();
        s.edit(f, rows[1], "Змінити опції");
        let q = SearchQuery { text: "опції".into(), ..Default::default() };
        let cands = s.replace_candidates(&q, "налаштування");
        assert_eq!(cands.len(), 2);
        // вичитаний рядок пропускається
        s.approve_row(f, rows[0]).unwrap();
        let n = s.apply_replace(&q, "налаштування", None, true).unwrap();
        assert_eq!(n, 1);
        assert_eq!(s.target_of(f, rows[0]), "Опції гри", "вичитаний не чіпаємо");
        assert_eq!(s.target_of(f, rows[1]), "Змінити налаштування");
        s.undo_last();
        assert_eq!(s.target_of(f, rows[1]), "Змінити опції", "заміну можна скасувати");
        // вибрані: лише один із двох
        let only: std::collections::HashSet<(usize, usize)> = [(f, rows[1])].into_iter().collect();
        assert_eq!(s.apply_replace(&q, "налаштування", Some(&only), false).unwrap(), 1);
        assert_eq!(s.target_of(f, rows[0]), "Опції гри");
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn text_in_scripts_and_plugin_commands_is_found_in_the_raw_game_data() {
        let base = std::env::temp_dir().join(format!("transly-usearch-raw-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let data = game(&base);
        std::fs::write(data.join("Map001.json"), r#"{"displayName":"Hall","events":[null,{"id":1,"name":"EV","x":1,"y":1,"pages":[{"conditions":{},"list":[{"code":101,"indent":0,"parameters":["",0,0,2,""]},{"code":401,"indent":0,"parameters":["What is this?"]},{"code":355,"indent":0,"parameters":["$gameMessage.add('\"...\"');"]},{"code":356,"indent":0,"parameters":["ShowBubble \"...\" 3"]},{"code":0,"indent":0,"parameters":[]}]}]}]}"#).unwrap();
        let mut s = AppState::default();
        s.open_game(&data).unwrap();
        let q = SearchQuery { text: "\"...\"".into(), ..Default::default() };
        let h = s.search_unified(&q, true);
        assert!(h.rows.is_empty(), "у рядках гри цього тексту нема");
        let kinds: Vec<&str> = h.code.iter().filter(|c| c.line == 0).map(|c| c.context.lines().next().unwrap_or("")).collect();
        assert!(kinds.iter().any(|k| k.starts_with("Скрипт (команда події 355)")), "{kinds:?}");
        assert!(kinds.iter().any(|k| k.starts_with("Команда плагіна (356)")), "{kinds:?}");
        // витягнутий діалог не дублюється серед службових даних
        let d = s.search_unified(&SearchQuery { text: "What is this".into(), ..Default::default() }, true);
        assert_eq!(d.rows.len(), 1);
        assert!(d.code.iter().all(|c| c.line != 0), "діалог не потрапляє в службові дані");
        let _ = std::fs::remove_dir_all(&base);
    }

    /// Збіг у мінімізованому файлі (одна довга лінія, потрібний текст двічі) дає один результат, а не кілька однакових.
    #[test]
    fn a_minified_js_line_is_one_code_hit_even_when_the_text_repeats() {
        let base = std::env::temp_dir().join(format!("transly-usearch-min-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let data = game(&base);
        std::fs::write(data.join("System.json"), r#"{"gameTitle":"G"}"#).unwrap();
        let js = data.parent().unwrap().join("js");
        std::fs::create_dir_all(js.join("libs")).unwrap();
        std::fs::write(js.join("plugins.js"), "var $plugins =\n[\n];\n").unwrap();
        std::fs::write(js.join("libs").join("fpsmeter.js"), "a;\nb;\nvar x=\"Options\";function f(){return \"Options\"}\nc;\n").unwrap();
        let mut s = AppState::default();
        s.open_game(&data).unwrap();
        let h = s.search_unified(&SearchQuery { text: "Options".into(), ..Default::default() }, true);
        let places: Vec<String> = h.code.iter().map(|c| format!("{}:{}", c.file, c.line)).collect();
        assert_eq!(places.iter().filter(|p| p.as_str() == "libs/fpsmeter.js:3").count(), 1, "{places:?}");
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn searches_can_be_saved_once() {
        let base = std::env::temp_dir().join(format!("transly-usearch-save-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let mut s = AppState::default();
        s.open_game(&game(&base)).unwrap();
        let one = SavedSearch { text: "Options".into(), case: true, word: false, forms: false };
        s.save_search(&one);
        s.save_search(&one);
        assert_eq!(s.saved_searches(), vec![one]);
        let _ = std::fs::remove_dir_all(&base);
    }
}
