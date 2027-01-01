//! `wrap.ts`: перенесення рядків повідомлень під вікно гри. Керівні коди не рахуються й не рвуться; слово ламається по складах
//! дефісом, коли це дозволено (слово з кодом посередині, цифрами чи латиницею — ні).
//!
//! Відмінність від TS: функція виміру в пікселях (`measure`, у браузері) — `Option<Measure>`; у ядрі її дає той, хто викликає.

use crate::controlcodes::{display_length, visible_text, CODE_SOURCE};
use crate::hyphen::{hyphen_points, is_apos_char, is_hyphenatable};
use crate::journal::FileView;
use crate::wrapconfig::*;
use regex::Regex;
use std::sync::LazyLock;

pub type Measure = std::rc::Rc<dyn Fn(&str) -> f64>;

/// Знімок ширин літер шрифту гри в пікселях при розмірі `font`: його можна передати в потік збірки (сама `Measure` через `Rc` не передається),
/// а там зробити з нього `Measure`. Невідомий знак міряється запасною шириною (звичайно літера «м»).
#[derive(Clone, Debug)]
pub struct GlyphWidths {
    pub font: f64,
    widths: std::collections::HashMap<char, f32>,
    fallback: f32,
}

impl GlyphWidths {
    pub fn new(font: f64, widths: std::collections::HashMap<char, f32>, fallback: f32) -> Self {
        GlyphWidths { font, widths, fallback }
    }

    /// Ширина тексту в пікселях: сума ширин літер (без кернінгу: у гри він лише зменшує ширину, тож запас у бік безпеки).
    pub fn width(&self, text: &str) -> f64 {
        text.chars().map(|c| f64::from(self.widths.get(&c).copied().unwrap_or(self.fallback))).sum()
    }

    pub fn known(&self, c: char) -> bool {
        self.widths.contains_key(&c)
    }
}

/// `Measure` зі знімка ширин літер.
pub fn measure_from(g: std::sync::Arc<GlyphWidths>) -> Measure {
    std::rc::Rc::new(move |s: &str| g.width(s))
}

fn disp(s: &str) -> f64 {
    display_length(s) as f64
}

/// Ширина найдовшого рядка без керівних кодів.
pub fn max_line_width(text: &str) -> usize {
    text.split('\n').map(display_length).max().unwrap_or(0)
}

/// Жадібний перенос слів без розриву слів. Стара точка входу: весь текст формується заново, коди не мають ширини.
pub fn wrap_lines(text: &str, width: f64) -> String {
    plan_wrap(text, &WrapOptions { width, hyphen: HyphenMode::Off, keep: WrapKeep::Reflow, ..WrapOptions::default() }).text
}

#[derive(Clone)]
pub struct WrapOptions {
    /// Місце в одному рядку в тому, що рахує `measure`. 0 чи менше — не переносити.
    pub width: f64,
    /// Ширина шматка тексту; коди мають бути безширинні. Типово `display_length`.
    pub measure: Option<Measure>,
    pub hyphen: HyphenMode,
    pub hyphen_char: String,
    pub min_left: usize,
    pub min_right: usize,
    /// `Long`: повідомлення, де всі рядки влазять, лишається як є; `Reflow` (типово): завжди формується заново.
    pub keep: WrapKeep,
    /// Вікно показує стільки рядків; `too_many` каже, що в тексті більше (0 — не рахується).
    pub max_lines: usize,
}
impl Default for WrapOptions {
    fn default() -> Self {
        WrapOptions { width: 0.0, measure: None, hyphen: HyphenMode::Off, hyphen_char: "-".into(), min_left: 2, min_right: 2, keep: WrapKeep::Reflow, max_lines: 0 }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct WrapResult {
    pub text: String,
    pub lines: usize,
    /// Індекси рядків, що все ще ширші за вікно (слово, яке не розірвати).
    pub over: Vec<usize>,
    /// Скільки дефісів поставлено.
    pub hyphenated: usize,
    pub changed: bool,
    pub too_many: bool,
}

static WORD_PARTS: LazyLock<Regex> = LazyLock::new(|| Regex::new(&format!(r"(?s)^((?:{CODE_SOURCE})*)(.*?)((?:{CODE_SOURCE})*)$")).unwrap());

/// Місця, де слово можна розірвати дефісом: голова (з дефісом) і хвіст, найдовша голова першою. Коди на краях ідуть зі своїм краєм слова.
fn break_candidates(word: &str, hc: &str, min_left: usize, min_right: usize) -> Vec<(String, String)> {
    let Some(m) = WORD_PARTS.captures(word) else { return Vec::new() };
    let (lead_codes, core_all, trail_codes) = (&m[1], &m[2], &m[3]);
    // розділові знаки й лапки на краях («спроможешся,», «слів»», «(так») лишаються при своєму краї слова, а не заважають розбиттю
    let edge = |c: char| !c.is_alphanumeric() && !is_apos_char(c) && c != '-';
    let inner_start = core_all.char_indices().find(|(_, c)| !edge(*c)).map_or(core_all.len(), |(i, _)| i);
    let inner_end = core_all.char_indices().rev().find(|(_, c)| !edge(*c)).map_or(inner_start, |(i, c)| i + c.len_utf8()).max(inner_start);
    let core = &core_all[inner_start..inner_end];
    let lead = format!("{lead_codes}{}", &core_all[..inner_start]);
    let trail = format!("{}{trail_codes}", &core_all[inner_end..]);
    let (lead, trail) = (lead.as_str(), trail.as_str());
    // складне слово з дефісом (будь-який, по-перше) рветься після наявного дефіса, нового не ставиться
    if core.contains('-') {
        let at: Vec<usize> = core.char_indices().filter(|(_, c)| *c == '-').map(|(i, _)| i).collect();
        return at
            .into_iter()
            .rev()
            .filter(|&i| {
                let (l, r) = (&core[..i], &core[i + 1..]);
                l.chars().filter(|c| c.is_alphabetic()).count() >= min_left && r.chars().filter(|c| c.is_alphabetic()).count() >= min_right
            })
            .map(|i| (format!("{lead}{}", &core[..=i]), format!("{}{trail}", &core[i + 1..])))
            .collect();
    }
    if !is_hyphenatable(core) {
        return Vec::new();
    }
    // абревіатури (АЕС, МАГАТЕ) не розриваються (правопис § 41), а викрики великими літерами («СЛИМАЧЕ!») краще читаються цілими.
    // Розбіжність зі старим застосунком (там такі слова переносились), навмисна.
    let letters = || core.chars().filter(|c| c.is_alphabetic());
    if letters().count() >= 2 && letters().all(|c| c.is_uppercase()) {
        return Vec::new();
    }
    let ch: Vec<char> = core.chars().collect();
    hyphen_points(core, min_left, min_right)
        .into_iter()
        .rev()
        .map(|p| (format!("{lead}{}{hc}", ch[..p].iter().collect::<String>()), format!("{}{trail}", ch[p..].iter().collect::<String>())))
        .collect()
}

fn count(s: &str) -> usize {
    if s.is_empty() { 0 } else { s.split('\n').count() }
}

/// «Підпис» повідомлення: перший рядок виду `\>\i[1005]\}ІМ'Я\{\<` (миттєвий показ, закінчується `\<`), за яким іде сам текст. Такий рядок —
/// окремий рядок вікна гри (ім'я героя над реплікою), тож перенесення його не зливає з текстом. Повертає (підпис, решта).
fn split_caption(text: &str) -> Option<(&str, &str)> {
    let (head, rest) = text.split_once('\n')?;
    let h = crate::js::trim(head);
    (h.starts_with("\\>") && h.ends_with("\\<") && !crate::js::trim(rest).is_empty()).then_some((head, rest))
}

/// Розбиває повідомлення на рядки для вікна гри. Текст спершу збирається в один потік (`unwrap`), тож раніше перенесений
/// текст переноситься заново; рядок-«підпис» з іменем (`\>…\<`) лишається першим окремим рядком.
pub fn plan_wrap(text: &str, o: &WrapOptions) -> WrapResult {
    if let Some((head, rest)) = split_caption(text) {
        if o.width > 0.0 {
            let inner = plan_wrap_segments(rest, o);
            let out = format!("{head}\n{}", inner.text);
            let lines = inner.lines + 1;
            let head_wide = o.measure.as_ref().map_or_else(|| disp(head), |m| m(head)) > o.width;
            let mut over: Vec<usize> = if head_wide { vec![0] } else { vec![] };
            over.extend(inner.over.iter().map(|i| i + 1));
            return WrapResult { changed: out != text, too_many: o.max_lines > 0 && lines > o.max_lines, lines, over, hyphenated: inner.hyphenated, text: out };
        }
    }
    plan_wrap_segments(text, o)
}

/// Кінець речення (з урахуванням закриваючих лапок і кодів кольору/паузи наприкінці рядка).
fn ends_sentence(line: &str) -> bool {
    static TAIL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"(?:\\[Ff][BbIiRr]|\\[A-Za-z]+\[\d*\]|\\[.|!^<>{}$]|\s)+$"#).unwrap());
    let t = TAIL.replace(line, "");
    t.chars().last().is_some_and(|c| matches!(c, '.' | '…' | '!' | '?' | ':' | '»' | '”' | '“' | '"' | '\u{2019}'))
}

/// Початок репліки (з урахуванням кодів кольору на початку рядка): лапки чи тире.
fn starts_speech(line: &str) -> bool {
    static HEAD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"^(?:\s|\\[Ff][BbIiRr]|\\[A-Za-z]+\[\d*\])+"#).unwrap());
    let t = HEAD.replace(line, "");
    let mut it = t.chars();
    match it.next() {
        Some('«' | '"' | '„' | '“' | '‘' | '—' | '–') => true,
        Some('-') => it.next() == Some(' '),
        _ => false,
    }
}

/// Розриви рядка, які перекладач зробив навмисно: розповідь закінчилась (крапка, три крапки, лапки), а наступний рядок починається
/// з репліки (лапки чи тире, можливо після коду кольору `\c[7]`). Їх не склеюємо в один потік: репліка починається з нового рядка,
/// як в оригіналі, а не доточується сірим чи іншим кольором до кінця білого рядка. Усі інші розриви — звичайний перенос під вікно.
fn hard_break_segments(text: &str) -> Vec<&str> {
    let (mut out, mut start) = (Vec::new(), 0usize);
    let mut prev_start = 0usize;
    for (i, ch) in text.char_indices() {
        if ch != '\n' {
            continue;
        }
        let prev = &text[prev_start..i];
        let next_end = text[i + 1..].find('\n').map_or(text.len(), |k| i + 1 + k);
        let next = &text[i + 1..next_end];
        if ends_sentence(prev) && starts_speech(next) {
            out.push(&text[start..i]);
            start = i + 1;
        }
        prev_start = i + 1;
    }
    out.push(&text[start..]);
    out
}

/// Абзаци оригіналу переносяться в переклад: коли оригінал ділиться на розповідь і репліку (див. `hard_break_segments`), а в перекладі
/// розриву між ними нема (усе в одному рядку), він ставиться на місці першого кінця речення перед лапками чи тире. Розриви, які
/// перекладач уже зробив, не чіпаються; зайвих не додається.
pub fn mirror_speech_breaks(source: &str, text: &str) -> String {
    let want = hard_break_segments(source).len().saturating_sub(1);
    let have = hard_break_segments(text).len().saturating_sub(1);
    if want <= have {
        return text.to_string();
    }
    let mut need = want - have;
    let mut out = String::with_capacity(text.len());
    let mut line_start = 0usize;
    for (i, ch) in text.char_indices() {
        if ch == '\n' {
            line_start = i + 1;
        }
        if ch == ' ' && need > 0 {
            let next_end = text[i + 1..].find('\n').map_or(text.len(), |k| i + 1 + k);
            if ends_sentence(&text[line_start..i]) && starts_speech(&text[i + 1..next_end]) {
                out.push('\n');
                line_start = i + 1;
                need -= 1;
                continue;
            }
        }
        out.push(ch);
    }
    out
}

/// Переносить кожен абзац окремо: абзаци розділяють навмисні розриви (`hard_break_segments`), решта розривів — лише перенос під вікно.
fn plan_wrap_segments(text: &str, o: &WrapOptions) -> WrapResult {
    let segs = hard_break_segments(text);
    if segs.len() < 2 || o.width <= 0.0 {
        return plan_wrap_flow(text, o);
    }
    let (mut texts, mut lines, mut over, mut hyphenated) = (Vec::new(), 0usize, Vec::new(), 0usize);
    for seg in segs {
        let r = plan_wrap_flow(seg, o);
        over.extend(r.over.iter().map(|i| i + lines));
        lines += r.lines;
        hyphenated += r.hyphenated;
        texts.push(r.text);
    }
    let out = texts.join("\n");
    WrapResult { changed: out != text, too_many: o.max_lines > 0 && lines > o.max_lines, lines, over, hyphenated, text: out }
}

/// Заміна пробілу всередині `\SEX[…|…]` на час переносу: блок із формами не розривається між рядками (плагін гри читає його цілим).
const FORM_SPACE: char = '\u{E000}';

/// Технічний перенос (правопис § 42): ці пари не розриваються між рядками: ініціали й прізвище, число й назва міри, «і т. д.».
fn glue_nonbreaking(text: &str) -> String {
    static GLUE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(concat!(
            r"(?i:\b(?:гр|акад|доц|проф|тов)\.)[ \t]+\p{Lu}",   // «акад. Гончаренко»
            r"|\p{Lu}\.[ \t]+\p{Lu}",                        // «М. Т. Рильський»
            r"|\d[ \t]+(?:рр?\.|га|см|мм|км|кг|г|м|л|хв|год|грн|коп\.|ст\.)(?:$|[^\p{L}])", // «1917 р.», «150 га»
            r"|(?:\b(?:і|та)[ \t]+)?\bт\.[ \t]*(?:д|п|ін)\.",  // «і т. д.», «т. ін.»
            r"|\bта[ \t]+ін\."                               // «та ін.»
        ))
        .unwrap()
    });
    // збіги не перекриваються («М. Т. Рильський»: «М. Т» і «Т. Р» спільна літера), тож проходимо, доки є що склеювати
    let mut out = text.to_string();
    for _ in 0..4 {
        let next = GLUE.replace_all(&out, |c: &regex::Captures| c[0].replace([' ', '\t'], &FORM_SPACE.to_string())).into_owned();
        if next == out {
            break;
        }
        out = next;
    }
    out
}

fn protect_forms(text: &str) -> String {
    let text = glue_nonbreaking(text);
    let text = text.as_str();
    if !text.to_ascii_lowercase().contains("\\sex[") {
        return text.to_string();
    }
    let lower = text.to_ascii_lowercase();
    let b = text.as_bytes();
    let mut out = String::with_capacity(text.len());
    let (mut i, mut depth) = (0usize, 0usize);
    while i < text.len() {
        if depth == 0 && lower[i..].starts_with("\\sex[") {
            out.push_str(&text[i..i + 5]);
            i += 5;
            depth = 1;
            continue;
        }
        let ch = text[i..].chars().next().unwrap_or(' ');
        if depth > 0 {
            match b[i] {
                b'[' => depth += 1,
                b']' => depth -= 1,
                _ => {}
            }
            out.push(if ch == ' ' { FORM_SPACE } else { ch });
        } else {
            out.push(ch);
        }
        i += ch.len_utf8();
    }
    out
}

fn restore_forms(text: &str) -> String {
    text.replace(FORM_SPACE, " ")
}

fn plan_wrap_flow(text: &str, o: &WrapOptions) -> WrapResult {
    let mut r = plan_wrap_flow_inner(&protect_forms(text), o);
    r.text = restore_forms(&r.text);
    r.changed = r.text != text;
    r
}

/// Склеює слова, розірвані дефісом наприкінці КОРОТКОГО рядка («нічогі-↵сінько» → «нічогісінько»): залишений уламок старого переносу, а не навмисний
/// розрив перекладача. Повний рядок із дефісом наприкінці не чіпається: там може бути справжнє складне слово («будь-↵який»).
/// М'який дефіс і знак переносу, відмінний від звичайного дефіса, склеюються завжди.
fn heal_wrap_hyphens(text: &str, hyphen_char: &str, short: &dyn Fn(&str) -> bool) -> String {
    if !text.contains('\n') {
        return text.to_string();
    }
    let is_mark = |c: char| matches!(c, '-' | '\u{2010}' | '\u{2011}' | '\u{ad}') || hyphen_char.contains(c);
    let always = |c: char| c == '\u{ad}' || (hyphen_char.contains(c) && c != '-');
    let lines: Vec<&str> = text.split('\n').collect();
    let mut out: Vec<String> = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        let mut cur = lines[i].to_string();
        while i + 1 < lines.len() && lines[i + 1].chars().next().is_some_and(char::is_lowercase) {
            let mut rev = cur.chars().rev();
            let (Some(last), Some(prev)) = (rev.next(), rev.next()) else { break };
            if !is_mark(last) || !(prev.is_alphabetic() || matches!(prev, '\'' | '’' | 'ʼ')) || !(always(last) || short(&cur)) {
                break;
            }
            cur.pop();
            cur.push_str(lines[i + 1]);
            i += 1;
        }
        out.push(cur);
        i += 1;
    }
    out.join("\n")
}

/// Останній видимий символ рядка (без кодів `\c[0]`, `\!` і пробілів наприкінці).
fn last_visible_char(line: &str) -> Option<char> {
    static TAIL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"(?:\\[Ff][BbIiRr]|\\[A-Za-z]+\[\d*\]|\\[.|!^<>{}$]|\s)+$"#).unwrap());
    TAIL.replace(line, "").chars().last()
}

/// Перший видимий символ рядка (без кодів на початку).
fn first_visible_char(line: &str) -> Option<char> {
    static HEAD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"^(?:\s|\\[Ff][BbIiRr]|\\[A-Za-z]+\[\d*\])+"#).unwrap());
    HEAD.replace(line, "").chars().next()
}

/// Розрив посеред фрази, якого ніщо не вимагає: рядок не закінчується розділовим знаком, наступний починається з малої літери (продовження), а його перше слово
/// вміщається в кінці цього рядка. Це залишок старого переносу («котрі не↵личить»), а не навмисний розрив: склеюється. Списки й вірші (кожен рядок з великої літери)
/// не чіпаються.
fn heal_soft_breaks(text: &str, measure: &dyn Fn(&str) -> f64, width: f64) -> String {
    if !text.contains('\n') {
        return text.to_string();
    }
    let lines: Vec<&str> = text.split('\n').collect();
    let mut out: Vec<String> = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        let mut cur = lines[i].to_string();
        while i + 1 < lines.len() {
            let next = lines[i + 1];
            let ends_clause = last_visible_char(&cur).is_none_or(|c| !c.is_alphanumeric() && c != '-' && c != '\u{2010}');
            let continues = first_visible_char(next).is_some_and(char::is_lowercase);
            let word = next.split_whitespace().next().unwrap_or("");
            if ends_clause || !continues || word.is_empty() || measure(&format!("{} {word}", cur.trim_end())) > width {
                break;
            }
            cur = format!("{} {}", cur.trim_end(), next.trim_start());
            i += 1;
        }
        out.push(cur);
        i += 1;
    }
    out.join("\n")
}

fn plan_wrap_flow_inner(text: &str, o: &WrapOptions) -> WrapResult {
    let measure = |s: &str| -> f64 {
        let s = restore_forms(s);
        o.measure.as_ref().map_or_else(|| disp(&s), |m| m(&s))
    };
    let width = o.width;
    let too_many = |n: usize| o.max_lines > 0 && n > o.max_lines;
    if width <= 0.0 || width.is_nan() || crate::js::trim(text).is_empty() {
        return WrapResult { text: text.into(), lines: count(text), over: vec![], hyphenated: 0, changed: false, too_many: too_many(count(text)) };
    }
    if o.keep == WrapKeep::Long {
        // слово, розірване дефісом наприкінці рядка («нічогі-↵сінько»), — слід старого переносу, а не навмисний розрив перекладача: склеюємо його,
        // інакше лишився б короткий рядок із «нічогі-» навіть там, де слово давно влізло б у рядок
        let healed = heal_wrap_hyphens(text, &o.hyphen_char, &|l: &str| measure(l) < 0.6 * width);
        let healed = heal_soft_breaks(&healed, &measure, width);
        let ls: Vec<&str> = healed.split('\n').collect();
        if ls.iter().all(|l| measure(l) <= width) {
            return WrapResult { text: healed.clone(), lines: ls.len(), over: vec![], hyphenated: 0, changed: false, too_many: too_many(ls.len()) };
        }
    }
    let (hyphen, hc) = (o.hyphen, o.hyphen_char.as_str());
    let mut lines: Vec<String> = Vec::new();
    let (mut cur, mut hyphenated) = (String::new(), 0usize);
    for word in unwrap(text).split(crate::js::is_space).filter(|w| !w.is_empty()) {
        let mut rest = word.to_string();
        while !rest.is_empty() {
            let joined = if cur.is_empty() { rest.clone() } else { format!("{cur} {rest}") };
            if measure(&joined) <= width {
                cur = joined;
                break;
            }
            // не влазить: розірвати слово, якщо це дозволено й допомагає
            let forced = cur.is_empty() && measure(&rest) > width;
            let mut cut: Option<(String, String)> = None;
            if hyphen != HyphenMode::Off && (hyphen == HyphenMode::Fill || forced || (!cur.is_empty() && measure(&cur) < 0.55 * width)) {
                cut = break_candidates(&rest, hc, o.min_left, o.min_right).into_iter().find(|(head, _)| measure(&if cur.is_empty() { head.clone() } else { format!("{cur} {head}") }) <= width);
            }
            if let Some((head, tail)) = cut {
                lines.push(if cur.is_empty() { head } else { format!("{cur} {head}") });
                hyphenated += 1;
                cur.clear();
                rest = tail;
                continue;
            }
            if !cur.is_empty() {
                lines.push(std::mem::take(&mut cur));
                continue;
            }
            lines.push(std::mem::take(&mut rest)); // сам у рядку й не розривається: виходить за вікно
        }
    }
    if !cur.is_empty() {
        lines.push(cur);
    }
    let out = lines.join("\n");
    WrapResult { over: lines.iter().enumerate().filter(|(_, l)| measure(l) > width).map(|(i, _)| i).collect(), lines: lines.len(), changed: out != text, too_many: too_many(lines.len()), text: out, hyphenated }
}

/// Скільки рядків тексту ширші за `width` і скільки всього рядків: факти, з яких зроблено пораду QA.
pub fn line_facts(text: &str, width: f64, measure: Option<&dyn Fn(&str) -> f64>) -> (usize, usize) {
    let ls: Vec<&str> = text.split('\n').collect();
    let m = |s: &str| measure.map_or_else(|| disp(s), |f| f(s));
    (ls.len(), if width > 0.0 { ls.iter().filter(|l| m(l) > width).count() } else { 0 })
}

/// Яка ширина повідомлення, до якої воно не виходить за вікно: 95-й процентиль власних рядків оригіналу, бо автори
/// переносили вручну під вікно. 0, коли тексту замало.
pub fn auto_line_limit(views: &[FileView]) -> usize {
    let mut widths: Vec<usize> = Vec::new();
    for v in views {
        for u in &v.units {
            if !matches!(u.kind, crate::model::UnitKind::Dialogue | crate::model::UnitKind::Scroll) {
                continue;
            }
            if u.source.contains('\n') {
                widths.extend(u.source.split('\n').map(display_length));
            }
            if widths.len() > 200_000 {
                break;
            }
        }
    }
    if widths.len() < 200 {
        return 0;
    }
    widths.sort_unstable();
    widths[(widths.len() as f64 * 0.95).floor() as usize].clamp(20, 120)
}

/// Ширина в символах, коли оригінал не підказує (замало рядків, перенесених вручну): близько до стандартного вікна 816 px RPG Maker MV/MZ.
pub const DEFAULT_LINE_LIMIT: f64 = 50.0;

/// Межа для одного рядка: повідомлення з обличчям має вужчу текстову область.
pub fn limit_for(limit: f64, face: Option<&str>) -> f64 {
    if limit != 0.0 && face.is_some_and(|f| !f.is_empty()) { (limit * 0.8).floor() } else { limit }
}

static HYPHEN_BREAK: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"([\p{L}'’ʼ])[-‐‑\x{00AD}]\n(\p{Ll})").unwrap());
static LINE_BREAK: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[ \t]*\n[ \t]*").unwrap());

/// Текст як один потік абзацу, для порівняння й пошуку (пам'ять перекладів, зв'язки, QA, пошук): переноси лише формували текст
/// під вікно гри. Слово, розірване дефісом наприкінці рядка, склеюється.
pub fn unwrap(text: &str) -> String {
    let a = HYPHEN_BREAK.replace_all(text, "${1}${2}");
    crate::js::trim(&LINE_BREAK.replace_all(&a, " ")).to_string()
}

/// Усе, від чого залежить перенесення повідомлень проєкту, визначене раз.
#[derive(Clone)]
pub struct WrapPlan {
    pub settings: WrapSettings,
    /// Ширина в символах рядка без обличчя; 0 — оригінал не підказує (тоді береться `DEFAULT_LINE_LIMIT`).
    pub limit: f64,
    /// Перекладач вимкнув ширину: нічого не переноситься, жоден рядок не «задовгий».
    pub disabled: bool,
    /// Ширина тексту в пікселях шрифту гри; без неї ширина в пікселях повертається до символів.
    pub measure: Option<Measure>,
}

#[derive(Clone, Debug, Default)]
pub struct MessageLike {
    pub kind: Option<String>,
    pub key: Option<String>,
    pub face: Option<String>,
    /// Оригінал рядка: з нього береться, чи ділиться повідомлення на окремі абзаци (розповідь і репліка).
    pub source: Option<String>,
}

/// Рядок Ren'Py (`L12`): його формує рушій.
fn is_renpy_line(key: &str) -> bool {
    let t = key.trim_end_matches(|c: char| c.is_ascii_digit());
    if t.len() == key.len() {
        return false;
    }
    match t.strip_suffix('L') {
        Some(rest) => rest.is_empty() || rest.ends_with('\u{241F}'),
        None => false,
    }
}

/// Скільки рядків показує вікно підказки (опис предмета, зброї, навички тощо).
pub const HELP_LINES: usize = 2;
/// Відступ тексту від лівого краю вікна підказки (`textPadding` у RPG Maker MV): рядок там на стільки вужчий, ніж у вікні повідомлень.
pub const HELP_PAD: f64 = 6.0;

/// Опис для вікна підказки: поле `description` предмета, зброї, броні, навички, стану. Гра не переносить його сама й показує лише два рядки.
pub fn is_help_unit(u: &MessageLike) -> bool {
    u.kind.as_deref() == Some("description") && u.key.as_deref().is_some_and(|k| k.ends_with(".description"))
}

/// Одиниця, що є повідомленням у вікні гри (діалог, прокрутний текст RPG Maker і опис у вікні підказки).
pub fn is_message_unit(u: &MessageLike) -> bool {
    (matches!(u.kind.as_deref(), Some("dialogue") | Some("scroll")) && !is_renpy_line(u.key.as_deref().unwrap_or(""))) || is_help_unit(u)
}

/// Ширина лічиться в пікселях і є чим міряти.
pub fn uses_pixels(plan: &WrapPlan) -> bool {
    plan.settings.unit == WrapUnit::Px && plan.measure.is_some()
}

/// Ширина одного повідомлення в тому, що рахує `measure_of`; 0 — нема за чим переносити. Обличчя забирає місце в тексту.
pub fn width_of(plan: &WrapPlan, unit: &MessageLike) -> f64 {
    if plan.disabled {
        return 0.0;
    }
    if uses_pixels(plan) {
        let b = pixel_budget(unit.face.as_deref().is_some_and(|f| !f.is_empty()), GameWindow { width: plan.settings.px.width as f64, font: plan.settings.px.font as f64, ..MV_WINDOW });
        return if is_help_unit(unit) { b - HELP_PAD } else { b };
    }
    limit_for(if plan.limit != 0.0 { plan.limit } else { DEFAULT_LINE_LIMIT }, unit.face.as_deref())
}

/// Як план міряє шматок тексту: пікселі через функцію браузера, інакше символи. Коди не займають місця в обох випадках.
pub fn measure_of(plan: &WrapPlan) -> Measure {
    let base: Measure = match (&plan.measure, uses_pixels(plan)) {
        (Some(m), true) => {
            let m = m.clone();
            std::rc::Rc::new(move |s: &str| m(&visible_text(s)))
        }
        _ => std::rc::Rc::new(disp),
    };
    // форми за родом (`\SEX[чол|жін]`, `слово|слово`): гра покаже одну, тож міряється ширша з двох, інакше рядок обривався б зарано
    std::rc::Rc::new(move |s: &str| {
        let s = restore_forms(s);
        if !s.contains('|') {
            return base(&s);
        }
        base(&crate::gender::resolve(&s, false)).max(base(&crate::gender::resolve(&s, true)))
    })
}

/// Переносить одне повідомлення так, як налаштований проєкт; текст повертається як був, коли нема ширини.
pub fn wrap_message(plan: &WrapPlan, unit: &MessageLike, text: &str) -> WrapResult {
    let s = &plan.settings;
    let mirrored = unit.source.as_deref().map(|src| mirror_speech_breaks(src, text));
    let wrapped_from = mirrored.as_deref().unwrap_or(text);
    let mut r = plan_wrap(
        wrapped_from,
        &WrapOptions {
            width: width_of(plan, unit),
            measure: Some(measure_of(plan)),
            hyphen: s.hyphen,
            hyphen_char: s.hyphen_char.clone(),
            min_left: s.min_left as usize,
            min_right: s.min_right as usize,
            keep: s.keep,
            max_lines: if unit.kind.as_deref() == Some("dialogue") { s.max_lines as usize } else if is_help_unit(unit) { HELP_LINES } else { 0 },
        },
    );
    r.changed = r.text != text;
    r
}

fn mode_str(m: WrapMode) -> &'static str {
    match m { WrapMode::Build => "build", WrapMode::Text => "text", WrapMode::Off => "off" }
}

/// Частини плану, що змінюють результат, одним коротким текстом (для кешів).
pub fn plan_sig(p: Option<&WrapPlan>) -> String {
    let Some(p) = p else { return String::new() };
    let s = &p.settings;
    let unit = if s.unit == WrapUnit::Px { "px" } else { "chars" };
    let hy = match s.hyphen { HyphenMode::Off => "off", HyphenMode::Needed => "needed", HyphenMode::Fill => "fill" };
    let keep = if s.keep == WrapKeep::Long { "long" } else { "reflow" };
    format!("{},{unit},{hy},{},{},{},{keep},{},{},{},{},{},{}", mode_str(s.mode), s.hyphen_char, s.min_left, s.min_right, s.max_lines, s.px.width, s.px.font, p.limit, u8::from(p.disabled), if p.measure.is_some() { "m" } else { "" })
}

/// Що рахує ширина плану, словом для речення («символів», «пікселів»).
pub fn unit_word(plan: &WrapPlan) -> &'static str {
    if uses_pixels(plan) { "пікселів" } else { "символів" }
}

/// Скільки рядків має одне повідомлення, коли гра його показує: перенесене, якщо проєкт переносить, як написано, коли ні.
pub fn lines_shown(plan: &WrapPlan, unit: &MessageLike, text: &str) -> usize {
    if plan.settings.mode == WrapMode::Off || width_of(plan, unit) <= 0.0 {
        return count(text);
    }
    wrap_message(plan, unit, text).lines
}

pub struct TooWide {
    pub count: usize,
    pub widest: f64,
    pub width: f64,
}

/// Рядки повідомлення, ширші за вікно: скільки, і найширший у мірі плану.
pub fn too_wide(plan: &WrapPlan, unit: &MessageLike, text: &str) -> TooWide {
    let width = if is_message_unit(unit) { width_of(plan, unit) } else { 0.0 };
    let measure = measure_of(plan);
    if width <= 0.0 {
        return TooWide { count: 0, widest: 0.0, width: 0.0 };
    }
    let widths: Vec<f64> = text.split('\n').map(|l| measure(l)).collect();
    TooWide { count: widths.iter().filter(|&&w| w > width).count(), widest: widths.iter().cloned().fold(0.0, f64::max), width }
}

/// `unwrap` для пошуку: текст без переносу повертається як є.
pub fn flow_text(text: &str) -> String {
    if text.contains('\n') { unwrap(text) } else { text.to_string() }
}

#[cfg(test)]
mod caption_tests {
    use super::*;

    fn opts(width: f64, keep: WrapKeep) -> WrapOptions {
        WrapOptions { width, hyphen: HyphenMode::Off, keep, ..WrapOptions::default() }
    }

    /// Підпис з іменем (`\>…\<`) лишається окремим першим рядком, а текст під ним переноситься.
    #[test]
    fn a_name_caption_stays_its_own_line_when_the_message_is_reflowed() {
        let text = "\\>\\i[1005]\\}ОЗОРЕЦЬ\\{\\<\n«Та ніхто й не чекає, що ти зрозумієш! Зрештою ти тупа людина!»";
        let r = plan_wrap(text, &opts(30.0, WrapKeep::Reflow));
        let lines: Vec<&str> = r.text.split('\n').collect();
        assert_eq!(lines[0], "\\>\\i[1005]\\}ОЗОРЕЦЬ\\{\\<", "підпис не злито з текстом");
        assert!(lines.len() >= 3, "текст під підписом розбито на рядки: {lines:?}");
        assert!(lines[1..].iter().all(|l| display_length(l) <= 30));
        assert_eq!(r.lines, lines.len());
    }

    /// Коли довгим є лише рядок-цитата, режим «лише довгі» теж переформовує текст, але підпис лишається.
    #[test]
    fn the_caption_survives_the_keep_long_mode_too() {
        let text = "\\>\\}ІМ'Я\\{\\<\nдуже довге слово-речення що не влазить у вікно гри повністю";
        let r = plan_wrap(text, &opts(20.0, WrapKeep::Long));
        assert!(r.text.starts_with("\\>\\}ІМ'Я\\{\\<\n"), "{}", r.text);
    }

    /// Звичайний перший рядок без `\>…\<` зливається з рештою, як і раніше.
    #[test]
    fn an_ordinary_first_line_is_still_joined() {
        let r = plan_wrap("Перший\nдругий", &opts(40.0, WrapKeep::Reflow));
        assert_eq!(r.text, "Перший другий");
    }
}
