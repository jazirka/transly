//! `autofill.ts`: автозаповнення: слова, вивчені з перекладених рядків, і підстановка за однаковим оригіналом.

use crate::autolog::is_auto_filled;
use crate::compose::{adj_lemma, build_lexicon, compose_line, is_letter};
use crate::js;
use crate::model::{Entry, Status};
use crate::project::{FileView, SavedProject};
use indexmap::IndexMap;
use regex::Regex;
use serde::Serialize;
use std::sync::LazyLock;

/// Шматок рядка: слово чи будь-що інше (пунктуація, цифри, керівний код гри), що лишається як є.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Tok {
    pub text: String,
    pub word: bool,
    /// Позиція в одиницях UTF-16.
    pub index: usize,
    /// Байтовий зсув у рядку (для зрізів у Rust).
    #[serde(skip)]
    pub bi: usize,
}

static TOKEN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\\[A-Za-z]+(?:\[[^\]]*\])?|\\[.|!<>^{}$]|\p{L}[\p{L}'’-]*|[0-9]+|[^\s\x{FEFF}]|\x{85}").unwrap());

pub fn tokenize(text: &str) -> Vec<Tok> {
    let mut out = Vec::new();
    let (mut byte, mut u16pos) = (0usize, 0usize);
    for m in TOKEN.find_iter(text) {
        u16pos += text[byte..m.start()].encode_utf16().count();
        let t = m.as_str();
        out.push(Tok { text: t.to_string(), word: t.chars().next().is_some_and(regex_letter), index: u16pos, bi: m.start() });
        u16pos += t.encode_utf16().count();
        byte = m.end();
    }
    out
}

fn regex_letter(c: char) -> bool {
    static L: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\p{L}$").unwrap());
    L.is_match(c.encode_utf8(&mut [0; 4]))
}

const MAX_WORDS: usize = 8;
fn lower(s: &str) -> String {
    s.to_lowercase()
}

/// Чому можна вчитися: рядок, надісланий чи вичитаний, що сам не є автозаповненням. Чернетка — переклад у роботі (півречення,
/// заглушка, проба), а рядок, який застосунок заповнив, не повинен навчати наступне заповнення.
pub fn trusted(e: Option<&Entry>, drafts: bool) -> bool {
    e.is_some_and(|e| !js::trim(&e.target).is_empty() && (drafts || matches!(e.status, Status::Done | Status::Appr))) && !is_auto_filled(e)
}

/// Чи може переклад бути перекладом рядка, куди його копіюють: довгий рядок не відповідається словом (і навпаки).
pub fn plausible(source: &str, target: &str) -> bool {
    static CODE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\\[A-Za-z]+(?:\[[^\]]*\])?").unwrap());
    let s = js::trim(&CODE.replace_all(source, "")).to_string();
    let t = js::trim(&CODE.replace_all(target, "")).to_string();
    if js::len16(&s) < 16 {
        return true;
    }
    let ratio = js::len16(&t) as f64 / js::len16(&s) as f64;
    let runs = |x: &str| -> usize {
        let mut n = 1;
        let mut prev_space = false;
        for c in x.chars() {
            let sp = js::is_space(c);
            if sp && !prev_space {
                n += 1;
            }
            prev_space = sp;
        }
        n
    };
    let (sw, tw) = (runs(&s), runs(&t));
    (0.4..=3.0).contains(&ratio) && (sw < 4 || (tw as f64 >= sw as f64 * 0.4 && tw as f64 <= sw as f64 * 3.0))
}

/// Оригінальне слово → переклад (малі літери), вивчений з глосарія й перекладених коротких рядків.
pub type WordDict = IndexMap<String, String>;

/// Що вивчено: словник і слова, переклади яких розходяться (варіанти з голосами).
#[derive(Clone, Debug, PartialEq)]
pub struct Learned {
    pub dict: WordDict,
    pub ambiguous: IndexMap<String, Vec<(String, usize)>>,
    /// На скількох рядках тримається переклад слова (для запису глосарія — 99): з цього складається довіра до перекладу зі слів. Лише Rust-версія.
    pub support: IndexMap<String, usize>,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct FillOpts {
    pub drafts: bool,
}

pub fn learn_words(views: &[FileView], saved: &SavedProject, opts: FillOpts) -> WordDict {
    learn_detailed(views, saved, opts).dict
}

/// Перекладений рядок учить слова, коли оригінал і переклад мають однакову форму: стільки ж шматків і однакові пунктуація,
/// цифри й коди на тих самих місцях; тоді слово i оригіналу — слово i перекладу. Слово з різними перекладами лишає той, що
/// виграє 2:1, інакше воно неоднозначне й відкидається. Односкладові терміни глосарія завжди виграють.
pub fn learn_detailed(views: &[FileView], saved: &SavedProject, opts: FillOpts) -> Learned {
    let mut votes: IndexMap<String, IndexMap<String, usize>> = IndexMap::new();
    for v in views {
        let Some(ents) = saved.files.get(&v.name) else { continue };
        for u in &v.units {
            let e = ents.get(&u.key);
            if !trusted(e, opts.drafts) {
                continue;
            }
            let target = js::trim(&e.unwrap().target).to_string();
            let (a, b) = (tokenize(&u.source), tokenize(&target));
            if a.len() != b.len() || a.iter().filter(|t| t.word).count() > MAX_WORDS {
                continue;
            }
            if !a.iter().zip(&b).all(|(t, x)| t.word == x.word && (t.word || t.text == x.text)) {
                continue;
            }
            for (t, x) in a.iter().zip(&b) {
                if !t.word {
                    continue;
                }
                let m = votes.entry(lower(&t.text)).or_default();
                *m.entry(lower(&x.text)).or_insert(0) += 1;
            }
        }
    }
    let mut dict: WordDict = IndexMap::new();
    let mut ambiguous: IndexMap<String, Vec<(String, usize)>> = IndexMap::new();
    let mut support: IndexMap<String, usize> = IndexMap::new();
    for (w, m) in &votes {
        let mut ranked: Vec<(String, usize)> = m.iter().map(|(k, n)| (k.clone(), *n)).collect();
        ranked.sort_by_key(|x| std::cmp::Reverse(x.1));
        // слово з двома різними перекладами відкидається, навіть коли один частіший: другий — зазвичай те саме слово в іншому
        // відмінку («game» → «гра» і «гру»), і частіший у новому рядку дає хибну форму («Нова гру»);
        // слово, бачене в одному рядку, — здогад: потрібен другий рядок, що збігається
        if ranked.len() == 1 {
            if ranked[0].1 >= 2 {
                dict.insert(w.clone(), ranked[0].0.clone());
                support.insert(w.clone(), ranked[0].1);
            }
        } else {
            // «ліва», «ліве», «лівий»: форми одного прикметника — не розбіжність, слово — «лівий», і воно бере рід свого іменника
            let lemmas: Vec<Option<String>> = {
                let mut seen: Vec<Option<String>> = Vec::new();
                for x in &ranked {
                    let l = adj_lemma(&x.0);
                    if !seen.contains(&l) {
                        seen.push(l);
                    }
                }
                seen
            };
            let total: usize = ranked.iter().map(|x| x.1).sum();
            if lemmas.len() == 1 && lemmas[0].is_some() && total >= 2 {
                dict.insert(w.clone(), lemmas[0].clone().unwrap());
                support.insert(w.clone(), total);
            } else {
                ambiguous.insert(w.clone(), ranked);
            }
        }
    }
    for t in &saved.terms {
        let en = js::trim(t.get("en").and_then(|e| e.as_str()).unwrap_or("")).to_string();
        let uk = js::trim(t.get("uk").and_then(|e| e.as_str()).unwrap_or("")).to_string();
        let toks = tokenize(&en);
        if toks.len() == 1 && toks[0].word && !uk.is_empty() {
            dict.insert(lower(&en), lower(&uk));
            support.insert(lower(&en), 99);
            ambiguous.shift_remove(&lower(&en));
        }
    }
    Learned { dict, ambiguous, support }
}

/// Довіра (відсотки) до перекладу рядка зі слів: слабка ланка — слово, яке тримається на найменшій кількості рядків. 60 — одне слово на двох рядках,
/// 85 — стеля (переклад зі слів гірший за повтор і за близьку пам'ять). Лише Rust-версія.
pub fn words_trust(source: &str, learned: &Learned) -> u8 {
    let weakest = tokenize(source).iter().filter(|t| t.word).filter_map(|t| learned.support.get(&lower(&t.text)).copied()).min();
    match weakest {
        Some(s) => (53 + 8 * s.min(4)).min(85) as u8,
        None => 60,
    }
}

/// Звідки пропозиція: рядок з тим самим оригіналом, що перекладений, чи слова перекладених рядків.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ProposalFrom {
    Same,
    Words,
}
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Proposal {
    pub file: String,
    pub key: String,
    pub source: String,
    pub target: String,
    pub from: ProposalFrom,
}

/// Неперекладені короткі рядки, де кожне слово відоме: переклад складається слово за словом.
pub fn proposals(views: &[FileView], saved: &SavedProject, dict: Option<&WordDict>, limit: usize, opts: FillOpts) -> Vec<Proposal> {
    let own;
    let dict = match dict {
        Some(d) => d,
        None => {
            own = learn_words(views, saved, FillOpts::default());
            &own
        }
    };
    let mut out = Vec::new();
    // цілий рядок, що вже перекладений (ті самі слова в іншому регістрі літер), підставляється так, як був перекладений
    let mut whole: IndexMap<String, String> = IndexMap::new();
    let empty = Default::default();
    for v in views {
        let ents = saved.files.get(&v.name).unwrap_or(&empty);
        for u in &v.units {
            let e = ents.get(&u.key);
            if trusted(e, opts.drafts) && plausible(&u.source, &e.unwrap().target) && !whole.contains_key(&lower(js::trim(&u.source))) {
                whole.insert(lower(js::trim(&u.source)), js::trim(&e.unwrap().target).to_string());
            }
        }
    }
    let lex = build_lexicon(&whole, dict, saved);
    for v in views {
        let ents = saved.files.get(&v.name).unwrap_or(&empty);
        for u in &v.units {
            if ents.get(&u.key).is_some_and(|e| !js::trim(&e.target).is_empty()) || crate::progress::is_system(ents.get(&u.key)) {
                continue;
            }
            let same = whole.get(&lower(js::trim(&u.source)));
            if let Some(same) = same.filter(|s| **s != u.source) {
                let letters: Vec<char> = u.source.chars().filter(|&c| is_letter(c)).collect();
                let loud = letters.len() > 1 && letters.iter().all(|c| c.to_uppercase().collect::<String>() == c.to_string());
                out.push(Proposal { file: v.name.clone(), key: u.key.clone(), source: u.source.clone(), target: if loud { same.to_uppercase() } else { same.clone() }, from: ProposalFrom::Same });
                if out.len() >= limit {
                    return out;
                }
                continue;
            }
            let Some(target) = compose_line(&u.source, &lex, saved, MAX_WORDS + 2) else { continue };
            if !plausible(&u.source, &target) {
                continue;
            }
            out.push(Proposal { file: v.name.clone(), key: u.key.clone(), source: u.source.clone(), target, from: ProposalFrom::Words });
            if out.len() >= limit {
                return out;
            }
        }
    }
    out
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum BlockReason {
    Unknown,
    Ambiguous,
}
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Blocker {
    pub word: String,
    pub reason: BlockReason,
    /// Для неоднозначних слів: конкуруючі переклади.
    pub variants: Vec<String>,
}
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Almost {
    pub file: String,
    pub key: String,
    pub source: String,
    pub blockers: Vec<Blocker>,
}

/// Неперекладені короткі рядки, яким бракує одного-двох слів, зі словами, що їх блокують.
pub fn almost(views: &[FileView], saved: &SavedProject, learned: Option<&Learned>, limit: usize) -> Vec<Almost> {
    let own;
    let learned = match learned {
        Some(l) => l,
        None => {
            own = learn_detailed(views, saved, FillOpts::default());
            &own
        }
    };
    let mut out = Vec::new();
    let empty = Default::default();
    for v in views {
        let ents = saved.files.get(&v.name).unwrap_or(&empty);
        for u in &v.units {
            if ents.get(&u.key).is_some_and(|e| !js::trim(&e.target).is_empty()) || crate::progress::is_system(ents.get(&u.key)) {
                continue;
            }
            let words: Vec<Tok> = tokenize(&u.source).into_iter().filter(|t| t.word).collect();
            if words.is_empty() || words.len() > MAX_WORDS {
                continue;
            }
            let mut seen: Vec<String> = Vec::new();
            let mut blockers = Vec::new();
            for t in &words {
                let k = lower(&t.text);
                if learned.dict.contains_key(&k) || seen.contains(&k) {
                    continue;
                }
                seen.push(k.clone());
                let amb = learned.ambiguous.get(&k);
                blockers.push(Blocker { word: t.text.clone(), reason: if amb.is_some() { BlockReason::Ambiguous } else { BlockReason::Unknown }, variants: amb.map_or(vec![], |a| a.iter().map(|x| x.0.clone()).collect()) });
            }
            if blockers.is_empty() || blockers.len() > 2 {
                continue;
            }
            out.push(Almost { file: v.name.clone(), key: u.key.clone(), source: u.source.clone(), blockers });
            if out.len() >= limit {
                return out;
            }
        }
    }
    out
}

/// Ремонт підказки з пам'яті за словами (лише Rust-версія): новий оригінал відрізняється від збереженого одним-двома словами, а переклад цих слів відомий
/// (глосарій, вивчені слова) і стоїть у збереженому перекладі, тож слово там міняється: «Heartless one [torso]» → «Безсерда [тулуб]» для
/// «Heartless one [head]» дає «Безсерда [голова]». Форма слів у перекладі має збігатися зі словником (відмінки не вгадуються): інакше `None`.
/// `lookup` — переклад слова оригіналу (малі літери) або `None`.
pub fn repair_by_words(new_source: &str, old_source: &str, old_target: &str, lookup: &dyn Fn(&str) -> Option<String>) -> Option<String> {
    let (a, b) = (tokenize(new_source), tokenize(old_source));
    if a.len() != b.len() {
        return None;
    }
    let mut swaps: Vec<(String, String)> = Vec::new();
    for (x, y) in a.iter().zip(&b) {
        if x.word != y.word {
            return None;
        }
        if !x.word {
            if x.text != y.text {
                return None;
            }
            continue;
        }
        if lower(&x.text) != lower(&y.text) {
            swaps.push((lower(&y.text), lower(&x.text)));
        }
    }
    if swaps.is_empty() || swaps.len() > 2 {
        return None;
    }
    let mut out: Vec<char> = old_target.chars().collect();
    for (old, new) in swaps {
        let (uo, un) = (lookup(&old)?, lookup(&new)?);
        if uo.is_empty() || un.is_empty() {
            return None;
        }
        out = replace_word_in(&out, &uo, &un)?;
    }
    Some(out.into_iter().collect())
}

/// Міняє перше входження слова `from` (без огляду на регістр, як ціле слово) на `to`; велика перша літера зберігається.
fn replace_word_in(text: &[char], from: &str, to: &str) -> Option<Vec<char>> {
    let needle: Vec<char> = from.chars().flat_map(|c| c.to_lowercase()).collect();
    let low = |c: char| c.to_lowercase().next().unwrap_or(c);
    let n = needle.len();
    if n == 0 || text.len() < n {
        return None;
    }
    for i in 0..=text.len() - n {
        let hit = (0..n).all(|k| low(text[i + k]) == needle[k]);
        let before_ok = i == 0 || !text[i - 1].is_alphabetic();
        let after_ok = i + n == text.len() || !text[i + n].is_alphabetic();
        if hit && before_ok && after_ok {
            let mut rep: Vec<char> = to.chars().collect();
            if text[i].is_uppercase() {
                if let Some(c) = rep.first_mut() {
                    *c = c.to_uppercase().next().unwrap_or(*c);
                }
            }
            let mut out = text[..i].to_vec();
            out.extend(rep);
            out.extend_from_slice(&text[i + n..]);
            return Some(out);
        }
    }
    None
}

/// Частина рядка в квадратних дужках («[left arm]»): позиції в символах разом із дужками й вміст. Керівні коди гри (`\C[2]`) — не частини.
struct Bracket {
    /// Відкривальний знак: `[` чи `(`; закривальний визначається ним.
    open: char,
    start: usize,
    end: usize,
    inner: String,
}

impl Bracket {
    fn close(&self) -> char {
        if self.open == '(' { ')' } else { ']' }
    }
}

fn bracket_groups(s: &str) -> Vec<Bracket> {
    let ch: Vec<char> = s.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < ch.len() {
        if ch[i] == '[' || ch[i] == '(' {
            let (open, close) = (ch[i], if ch[i] == '(' { ')' } else { ']' });
            // `\C[2]` — керівний код гри, а не частина рядка
            let mut j = i;
            while j > 0 && ch[j - 1].is_ascii_alphabetic() {
                j -= 1;
            }
            let is_code = open == '[' && j > 0 && j < i && ch[j - 1] == '\\';
            if let Some(k) = ch[i + 1..].iter().position(|c| *c == close) {
                let end = i + 1 + k;
                if !is_code {
                    out.push(Bracket { open, start: i, end, inner: ch[i + 1..end].iter().collect() });
                }
                i = end + 1;
                continue;
            }
        }
        i += 1;
    }
    out
}

fn same_delims(a: &[Bracket], b: &[Bracket]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(x, y)| x.open == y.open)
}

fn outside_brackets(s: &str, groups: &[Bracket]) -> String {
    let ch: Vec<char> = s.chars().collect();
    let mut out = String::new();
    let mut at = 0;
    for g in groups {
        out.extend(&ch[at..g.start]);
        out.push(g.open);
        out.push(g.close());
        at = g.end + 1;
    }
    out.extend(&ch[at..]);
    lower(js::trim(&out))
}

/// Скільки разів переклад частини в дужках має зустрітись, щоб їй довіряти.
const BRACKET_MIN: usize = 1;

/// Переклади частин у квадратних дужках («left arm» → «ліва рука»), вивчені з перекладених рядків: рядок і переклад мають однакову кількість частин,
/// частини ставляться одна проти одної; перемагає переклад, який бачили частіше за інші (мітки на кшталт «[right arm]» однозначні й після одного рядка). Лише Rust-версія.
pub fn learn_brackets(views: &[FileView], saved: &SavedProject, opts: FillOpts) -> IndexMap<String, String> {
    let mut votes: IndexMap<String, IndexMap<String, usize>> = IndexMap::new();
    for v in views {
        let Some(ents) = saved.files.get(&v.name) else { continue };
        for u in &v.units {
            let e = ents.get(&u.key);
            if !trusted(e, opts.drafts) {
                continue;
            }
            let (gs, gt) = (bracket_groups(&u.source), bracket_groups(&e.unwrap().target));
            if gs.is_empty() || !same_delims(&gs, &gt) {
                continue;
            }
            for (a, b) in gs.iter().zip(&gt) {
                let (a, b) = (lower(js::trim(&a.inner)), lower(js::trim(&b.inner)));
                if !a.is_empty() && !b.is_empty() {
                    *votes.entry(a).or_default().entry(b).or_insert(0) += 1;
                }
            }
        }
    }
    // імпортована пам'ять перекладів — теж база: її пари вчать частини в дужках так само, як перекладені рядки
    for (src, tgt) in memory_pairs(saved) {
        let (gs, gt) = (bracket_groups(&src), bracket_groups(&tgt));
        if gs.is_empty() || !same_delims(&gs, &gt) {
            continue;
        }
        for (a, b) in gs.iter().zip(&gt) {
            let (a, b) = (lower(js::trim(&a.inner)), lower(js::trim(&b.inner)));
            if !a.is_empty() && !b.is_empty() {
                *votes.entry(a).or_default().entry(b).or_insert(0) += 1;
            }
        }
    }
    let mut out = IndexMap::new();
    for (k, m) in votes {
        let mut ranked: Vec<(String, usize)> = m.into_iter().collect();
        ranked.sort_by_key(|x| std::cmp::Reverse(x.1));
        if ranked[0].1 >= BRACKET_MIN && ranked.get(1).is_none_or(|x| x.1 * 2 <= ranked[0].1) {
            out.insert(k, ranked.swap_remove(0).0);
        }
    }
    // «tentacle 1» → «щупальце 1» навчає й основу «tentacle» → «щупальце»: тоді «tentacle 2», «tentacle 3» перекладаються й без власного рядка
    let derived: Vec<(String, String)> = out
        .iter()
        .filter_map(|(k, v)| {
            let (base, num) = k.rsplit_once(' ')?;
            let tnum = v.rsplit_once(' ').filter(|(_, n)| *n == num && num.chars().all(|c| c.is_ascii_digit()))?;
            Some((js::trim(base).to_string(), js::trim(tnum.0).to_string()))
        })
        .collect();
    for (k, v) in derived {
        out.entry(k).or_insert(v);
    }
    out
}

/// Що вийшло з ремонту збігу пам'яті за частинами в дужках.
#[derive(Clone, Debug, PartialEq)]
pub enum BracketRepair {
    /// Збіг не про дужки (інша будова чи відрізняється не лише вміст дужок): ремонт за словами чи сирий збіг.
    NotApplicable,
    /// Рядки відрізняються лише вмістом дужок, але переклад нової частини невідомий чи збережений переклад не збігається зі словником: підказка була б хибною.
    Unfixable,
    /// Готовий переклад із підставленою частиною.
    Fixed(String),
}

/// Ремонт збігу пам'яті за частинами в дужках: «Sylvian trooper [left arm]» за збігом «Sylvian trooper [head] → Чотарка Сильвіян [голова]» дає
/// «Чотарка Сильвіян [ліва рука]», коли відомі переклади обох частин («head» → «голова», «left arm» → «ліва рука»). Лише Rust-версія.
pub fn repair_brackets(new_source: &str, old_source: &str, old_target: &str, lookup: &dyn Fn(&str) -> Option<String>) -> BracketRepair {
    let (gn, go, gt) = (bracket_groups(new_source), bracket_groups(old_source), bracket_groups(old_target));
    if gn.is_empty() || !same_delims(&gn, &go) || !same_delims(&gn, &gt) || outside_brackets(new_source, &gn) != outside_brackets(old_source, &go) {
        return BracketRepair::NotApplicable;
    }
    let differing: Vec<usize> = (0..gn.len()).filter(|&i| lower(js::trim(&gn[i].inner)) != lower(js::trim(&go[i].inner))).collect();
    if differing.is_empty() {
        return BracketRepair::NotApplicable;
    }
    let mut chars: Vec<char> = old_target.chars().collect();
    // з кінця, щоб позиції раніших частин не зсувались
    for &i in differing.iter().rev() {
        let (old, new) = (lower(js::trim(&go[i].inner)), lower(js::trim(&gn[i].inner)));
        let (Some(uo), Some(un)) = (lookup(&old), lookup(&new)) else { return BracketRepair::Unfixable };
        let have = lower(js::trim(&gt[i].inner));
        if have != lower(&uo) {
            return BracketRepair::Unfixable;
        }
        let mut rep: Vec<char> = un.chars().collect();
        if gt[i].inner.trim().chars().next().is_some_and(|c| c.is_uppercase()) {
            if let Some(c) = rep.first_mut() {
                *c = c.to_uppercase().next().unwrap_or(*c);
            }
        }
        chars.splice(gt[i].start + 1..gt[i].end, rep);
    }
    BracketRepair::Fixed(chars.into_iter().collect())
}

/// Пари імпортованої пам'яті перекладів проєкту: (оригінал, переклад).
fn memory_pairs(saved: &SavedProject) -> Vec<(String, String)> {
    saved.memory.iter().filter_map(|v| Some((v.get("s")?.as_str()?.to_string(), v.get("t")?.as_str()?.to_string()))).collect()
}

/// Глосарій проєкту: оригінал (малі літери) → переклад (малі літери), усі записи, і багатослівні теж.
fn term_map(saved: &SavedProject) -> IndexMap<String, String> {
    let mut out = IndexMap::new();
    for t in &saved.terms {
        let en = lower(js::trim(t.get("en").and_then(|e| e.as_str()).unwrap_or("")));
        let uk = lower(js::trim(t.get("uk").and_then(|e| e.as_str()).unwrap_or("")));
        if !en.is_empty() && !uk.is_empty() {
            out.insert(en, uk);
        }
    }
    out
}

/// Переклад частини в дужках з урахуванням номера в кінці: «left arm 2» → «ліва рука 2», коли відомо «left arm» → «ліва рука» (і самої «left arm 2» ніхто не перекладав).
/// Спершу пробується частина як є. Лише Rust-версія.
pub fn numbered_lookup<'a>(lookup: &'a dyn Fn(&str) -> Option<String>) -> impl Fn(&str) -> Option<String> + 'a {
    move |w: &str| {
        if let Some(v) = lookup(w) {
            return Some(v);
        }
        let (base, num) = w.rsplit_once(' ')?;
        if num.is_empty() || !num.chars().all(|c| c.is_ascii_digit()) {
            return None;
        }
        lookup(js::trim(base)).map(|b| format!("{b} {num}"))
    }
}

/// Довіра до підказки з рядка (чи пари пам'яті) з тим самим іменем.
pub const SIBLING_TRUST: i64 = 88;
/// Довіра до підказки, складеної з глосарія й частин у дужках (ім'я теж із глосарія).
pub const TERMS_TRUST: i64 = 80;

/// Підказки на всій базі проєкту (лише Rust-версія) для порожніх рядків виду «Ім'я [частина]»: (файл, ключ, переклад, довіра).
/// 1) З будь-якого перекладеного рядка чи пари імпортованої пам'яті з тим самим іменем і іншою частиною («Heartless one [head] → Безсерда [голова]»
///    дає для «Heartless one [right arm]» «Безсерда [права рука]»): не залежить від схожості рядків загалом, а довга частина в дужках її знижує.
/// 2) Коли такого рядка нема, а ім'я й усі частини відомі глосарієві чи вивчені (`brackets`), рядок складається цілком за шаблоном оригіналу.
pub fn sibling_proposals(views: &[FileView], saved: &SavedProject, brackets: &IndexMap<String, String>, opts: FillOpts) -> Vec<(String, String, String, i64)> {
    let mut by_outside: IndexMap<String, Vec<(String, String)>> = IndexMap::new();
    let empty = Default::default();
    let mut add = |source: &str, target: &str| {
        let (gs, gt) = (bracket_groups(source), bracket_groups(target));
        if gs.is_empty() || !same_delims(&gs, &gt) {
            return;
        }
        let key = outside_brackets(source, &gs);
        if key.chars().any(|c| c.is_alphabetic()) {
            by_outside.entry(key).or_default().push((source.to_string(), target.to_string()));
        }
    };
    for v in views {
        let ents = saved.files.get(&v.name).unwrap_or(&empty);
        for u in &v.units {
            let e = ents.get(&u.key);
            if trusted(e, opts.drafts) {
                add(&u.source, &e.unwrap().target);
            }
        }
    }
    for (s, t) in memory_pairs(saved) {
        add(&s, &t);
    }
    let terms = term_map(saved);
    let plain = |w: &str| brackets.get(w).cloned().or_else(|| terms.get(w).cloned());
    let lookup = numbered_lookup(&plain);
    let mut out = Vec::new();
    for v in views {
        let ents = saved.files.get(&v.name).unwrap_or(&empty);
        for u in &v.units {
            if ents.get(&u.key).is_some_and(|e| !js::trim(&e.target).is_empty()) || crate::progress::is_system(ents.get(&u.key)) {
                continue;
            }
            let gs = bracket_groups(&u.source);
            if gs.is_empty() {
                continue;
            }
            let from_sibling = by_outside.get(&outside_brackets(&u.source, &gs)).and_then(|cands| {
                cands.iter().take(8).find_map(|(os, ot)| match repair_brackets(&u.source, os, ot, &lookup) {
                    BracketRepair::Fixed(t) => Some(t),
                    _ => None,
                })
            });
            if let Some(t) = from_sibling {
                out.push((v.name.clone(), u.key.clone(), t, SIBLING_TRUST));
            } else if let Some(t) = compose_by_terms(&u.source, &gs, &terms, &lookup) {
                out.push((v.name.clone(), u.key.clone(), t, TERMS_TRUST));
            }
        }
    }
    out
}

/// Рядок «Ім'я [частина]» цілком за шаблоном оригіналу: кожен шматок поза дужками (ім'я) бере переклад із глосарія, кожна частина в дужках — зі `lookup`.
fn compose_by_terms(source: &str, groups: &[Bracket], terms: &IndexMap<String, String>, lookup: &dyn Fn(&str) -> Option<String>) -> Option<String> {
    let ch: Vec<char> = source.chars().collect();
    let mut out = String::new();
    let mut at = 0;
    let piece = |seg: &[char], out: &mut String| -> Option<()> {
        let text: String = seg.iter().collect();
        let core = js::trim(&text);
        if core.is_empty() {
            out.push_str(&text);
            return Some(());
        }
        let uk = terms.get(&lower(core))?;
        let (lead, trail) = (text.len() - text.trim_start().len(), text.len() - text.trim_end().len());
        out.push_str(&text[..lead]);
        let mut rep: Vec<char> = uk.chars().collect();
        if core.chars().next().is_some_and(|c| c.is_uppercase()) {
            if let Some(c) = rep.first_mut() {
                *c = c.to_uppercase().next().unwrap_or(*c);
            }
        }
        out.extend(rep);
        out.push_str(&text[text.len() - trail..]);
        Some(())
    };
    for g in groups {
        piece(&ch[at..g.start], &mut out)?;
        out.push(g.open);
        out.push_str(&lookup(&lower(js::trim(&g.inner)))?);
        out.push(g.close());
        at = g.end + 1;
    }
    piece(&ch[at..], &mut out)?;
    Some(out)
}
