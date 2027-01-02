//! Керівні коди, які додають плагіни гри: розбір `js/plugins/*.js` без виконання (лише читання тексту).
//! Шукаємо два місця, де плагін MV вчить гру новому коду: регулярні вирази `text.replace(/\\FB/gi, …)` у
//! `convertEscapeCharacters` і гілки `case 'FB':` у `processEscapeCharacter`. Так QA знає коди саме цієї гри, а не лише
//! стандартні, а інтерфейс може показати, що код робить (колір, жирний, значок, підстановка).

use regex::Regex;
use std::sync::LazyLock;

/// Що йде після назви коду.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CodeArg {
    /// `\FB` — без аргументу.
    None,
    /// `\FS[12]` — число в дужках.
    Number,
    /// `\FN[Arial]` — текст у дужках.
    Text,
}

/// Що код робить із текстом (за тим, що знайдено в плагіні; невідоме — `Other`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CodeEffect {
    Color,
    Bold,
    Italic,
    Icon,
    Size,
    Font,
    /// Замінюється значенням (ім'я, змінна, число).
    Substitute,
    Other,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GameCode {
    /// Назва без зворотного слеша й дужок, як написана в плагіні (`FB`, `FN`).
    pub name: String,
    pub arg: CodeArg,
    pub effect: CodeEffect,
    /// Файл плагіна, де знайдено.
    pub plugin: String,
}

/// Стандартні коди MV: не вважаються власними.
const BASE: &[&str] = &["V", "N", "P", "G", "C", "I", "{", "}", "\\", "$", ".", "|", "!", ">", "<", "^"];

static REGEX_LITERAL: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?:replace|match|test|exec|search)\(\s*/((?:\\.|\[[^\]\n]*\]|[^/\\\n\[])+)/[gimsuy]*").unwrap()
});
static IN_PATTERN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\\\\([A-Za-z]{1,16})(\\\[\(([^)]*)\)\\\])?").unwrap());
static CASE_LABEL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"case\s+['"]([A-Za-z]{1,16})['"]\s*:"#).unwrap());

fn effect_of(name: &str, near: &str) -> CodeEffect {
    let low = near.to_lowercase();
    if low.contains("fontbold") || low.contains("bold") {
        CodeEffect::Bold
    } else if low.contains("fontitalic") || low.contains("italic") {
        CodeEffect::Italic
    } else if low.contains("changetextcolor") || low.contains("textcolor") {
        CodeEffect::Color
    } else if low.contains("drawicon") {
        CodeEffect::Icon
    } else if low.contains("fontsize") {
        CodeEffect::Size
    } else if low.contains("fontface") {
        CodeEffect::Font
    } else if low.contains("$gamevariables") || low.contains("$gameactors") || low.contains("actorname") || low.contains("$gameparty") {
        CodeEffect::Substitute
    } else {
        match name.to_lowercase().as_str() {
            "fb" => CodeEffect::Bold,
            "fi" => CodeEffect::Italic,
            "fs" => CodeEffect::Size,
            "fn" => CodeEffect::Font,
            _ => CodeEffect::Other,
        }
    }
}

/// Знаходить тіло функції `processEscapeCharacter`: від першої `{` після назви до парної `}`.
fn function_body<'a>(src: &'a str, name: &str) -> Option<&'a str> {
    let at = src.find(name)?;
    let open = at + src[at..].find('{')?;
    let mut depth = 0usize;
    for (i, ch) in src[open..].char_indices() {
        match ch {
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(&src[open + 1..open + i]);
                }
            }
            _ => {}
        }
    }
    None
}

/// Власні коди одного плагіна.
pub fn scan_plugin(plugin: &str, src: &str) -> Vec<GameCode> {
    let mut out: Vec<GameCode> = Vec::new();
    let mut push = |name: &str, arg: CodeArg, near: &str| {
        if BASE.iter().any(|b| b.eq_ignore_ascii_case(name)) || out.iter().any(|c| c.name.eq_ignore_ascii_case(name)) {
            return;
        }
        out.push(GameCode { name: name.to_string(), arg, effect: effect_of(name, near), plugin: plugin.to_string() });
    };
    for lit in REGEX_LITERAL.captures_iter(src) {
        let whole = lit.get(0).unwrap();
        let near_end = (whole.end() + 260).min(src.len());
        let window = src.get(whole.end()..near_end).unwrap_or("");
        // лише до наступного виклику `.replace(`: далі вже інший код
        let near = window.find(".replace(").map_or(window, |k| &window[..k]);
        for c in IN_PATTERN.captures_iter(&lit[1]) {
            let arg = match (c.get(2), c.get(3)) {
                (None, _) => CodeArg::None,
                (Some(_), Some(g)) if g.as_str().contains("\\d") || g.as_str().contains("[0-9]") => CodeArg::Number,
                _ => CodeArg::Text,
            };
            push(&c[1], arg, near);
        }
    }
    if let Some(body) = function_body(src, "processEscapeCharacter") {
        let labels: Vec<_> = CASE_LABEL.captures_iter(body).map(|c| (c.get(0).unwrap().end(), c[1].to_string())).collect();
        for (k, (end, name)) in labels.iter().enumerate() {
            let stop = labels.get(k + 1).map_or(body.len(), |n| n.0.saturating_sub(24));
            let chunk = body.get(*end..stop.max(*end)).unwrap_or("");
            let arg = if chunk.contains("obtainEscapeString") {
                CodeArg::Text
            } else if chunk.contains("obtainEscapeParam") {
                CodeArg::Number
            } else {
                CodeArg::None
            };
            push(name, arg, chunk);
        }
    }
    out
}

/// Шаблони власних кодів для регулярного виразу розпізнавання: без аргументу — лише назва, з числом — уже покрито загальним
/// `\\[A-Za-z]+\[[0-9]+\]`, із текстом — дужки з будь-чим усередині.
pub fn pattern_of(codes: &[GameCode]) -> String {
    let mut parts: Vec<String> = Vec::new();
    for c in codes {
        let n = regex::escape(&c.name);
        match c.arg {
            CodeArg::None => parts.push(format!(r"\\(?i:{n})")),
            CodeArg::Text => parts.push(format!(r"\\(?i:{n})\[[^\]\n]*\]")),
            CodeArg::Number => {}
        }
    }
    parts.join("|")
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"
(function() {
  var _convert = Window_Base.prototype.convertEscapeCharacters;
  Window_Base.prototype.convertEscapeCharacters = function(text) {
    text = _convert.call(this, text);
    text = text.replace(/\\FB/gi, '\x1bFB');
    text = text.replace(/\\FN\[(.*?)\]/gi, function() { return '\x1bFN[' + arguments[1] + ']'; });
    text = text.replace(/\\FS\[(\d+)\]/gi, '\x1bFS[$1]');
    text = text.replace(/\\V\[(\d+)\]/gi, function() { return $gameVariables.value(parseInt(arguments[1])); });
    text = text.replace(/\\ACT\[(\d+)\]/gi, function() { return $gameActors.actor(1).name(); });
    return text;
  };
  var _proc = Window_Base.prototype.processEscapeCharacter;
  Window_Base.prototype.processEscapeCharacter = function(code, textState) {
    switch (code) {
    case 'FB':
      this.contents.fontBold = true;
      break;
    case 'FI':
      this.contents.fontItalic = true;
      break;
    case 'ZZ':
      var n = this.obtainEscapeParam(textState);
      this.changeTextColor(this.textColor(n));
      break;
    default:
      _proc.call(this, code, textState);
    }
  };
})();
"#;

    fn by<'a>(v: &'a [GameCode], n: &str) -> &'a GameCode {
        v.iter().find(|c| c.name.eq_ignore_ascii_case(n)).unwrap_or_else(|| panic!("нема {n}: {v:?}"))
    }

    #[test]
    fn custom_codes_are_read_from_the_plugin_source_and_standard_ones_are_left_out() {
        let v = scan_plugin("Fonts.js", SAMPLE);
        assert_eq!(by(&v, "FB").arg, CodeArg::None);
        assert_eq!(by(&v, "FB").effect, CodeEffect::Bold);
        assert_eq!(by(&v, "FN").arg, CodeArg::Text);
        assert_eq!(by(&v, "FS").arg, CodeArg::Number);
        assert_eq!(by(&v, "FS").effect, CodeEffect::Size);
        assert_eq!(by(&v, "ACT").effect, CodeEffect::Substitute);
        assert_eq!(by(&v, "FI").effect, CodeEffect::Italic);
        let zz = by(&v, "ZZ");
        assert_eq!((zz.arg, zz.effect), (CodeArg::Number, CodeEffect::Color));
        assert!(v.iter().all(|c| !c.name.eq_ignore_ascii_case("V")), "стандартний \\V не власний");
        assert!(v.iter().all(|c| c.plugin == "Fonts.js"));
    }

    #[test]
    fn a_plugin_without_codes_gives_nothing() {
        assert!(scan_plugin("A.js", "var x = 1; function f(){ return 'text'; }").is_empty());
    }

    #[test]
    fn the_pattern_lists_only_codes_the_standard_pattern_misses() {
        let v = scan_plugin("Fonts.js", SAMPLE);
        let pat = pattern_of(&v);
        let re = Regex::new(&pat).unwrap();
        assert!(re.is_match(r"\FB") && re.is_match(r"\fn[Arial Black]"));
        assert!(!re.is_match(r"\ACT[1]"), "числові коди вже покриває загальний шаблон");
        assert!(!re.is_match(r"\FS[12]"), "числові коди вже покриває загальний шаблон");
    }
}
