//! Тексти в параметрах плагінів (`js/plugins.js`): меню налаштувань, підказки, назви команд, які малює не гра, а плагін.
//! Файл — це `var $plugins = [ {...}, {...} ];`: кожен плагін з `name`, `status` і `parameters` (значення — рядки).
//! Беруться лише ввімкнені плагіни й лише значення, схожі на текст для гравця; решта (числа, шляхи, код, імена файлів) лишається як є.

use crate::model::{Translations, Unit, UnitKind};
use crate::rpgmaker::has_text;
use serde_json::Value;

/// Назва файлу, який читає цей формат.
pub const FILE: &str = "plugins.js";

/// Розбирає `plugins.js`: (початок до `[`, список плагінів, кінець після `]`).
fn split(src: &str) -> Option<(&str, Vec<Value>, &str)> {
    let (a, b) = (src.find('[')?, src.rfind(']')?);
    if b <= a {
        return None;
    }
    let list: Value = serde_json::from_str(&src[a..=b]).ok()?;
    Some((&src[..a], list.as_array()?.clone(), &src[b + 1..]))
}

/// Формула, код, колір чи список шрифтів, а не текст для гравця (`customMin || 1`, `rate = user.cri * (1 - target.cev);`, `rgba(0, 0, 0, 0.6)`, `SimHei, Heiti TC, sans-serif`).
fn looks_like_code(t: &str) -> bool {
    use regex::Regex;
    use std::sync::LazyLock;
    static CALL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[A-Za-z_$][\w$]*\(").unwrap());
    static PROP: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\b[A-Za-z_]\w+\.[A-Za-z_]\w+\b").unwrap());
    static CAMEL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\b[a-z]+[A-Z]\w*\b").unwrap());
    static ARITH: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s[*/+]\s|\s-\s*\d|\d\s*[*/]\s*\d").unwrap());
    const BAD: [&str; 22] = ["()", "=>", "{", "}", "$game", "$data", "function", "return ", ".length", "this.", "var ", "SceneManager", "Window_", "Scene_", "Sprite_", "||", "&&", "==", "!=", ">=", "<=", "sans-serif"];
    if BAD.iter().any(|k| t.contains(k)) || t.contains('=') || t.ends_with(';') || t.starts_with('(') || t.contains("serif") || t.contains("monospace") {
        return true;
    }
    CALL.is_match(t) || PROP.is_match(t) || CAMEL.is_match(t) || ARITH.is_match(t)
}

/// Чи схоже значення параметра на текст для гравця.
pub fn looks_like_text(v: &str) -> bool {
    let t = v.trim();
    if t.chars().count() < 2 || t.chars().count() > 400 || !has_text(t) {
        return false;
    }
    if t.parse::<f64>().is_ok() || matches!(t, "true" | "false" | "null") {
        return false;
    }
    if t.starts_with(['{', '[', '#', '/', '.']) || t.contains("://") || t.contains('\\') && !t.contains("\\c[") && !t.contains("\\C[") && !t.contains("\\i[") && !t.contains("\\I[") && !t.contains("\\n[") && !t.contains("\\N[") && !t.contains("\\v[") && !t.contains("\\V[") {
        return false;
    }
    if looks_like_code(t) {
        return false;
    }
    let words: Vec<&str> = t.split_whitespace().collect();
    if words.len() == 1 {
        // одне слово — лише «Назва»: з великої літери, далі малі (Exit, General), без цифр, підкреслень і внутрішніх великих
        let w = words[0];
        let mut cs = w.chars();
        return cs.next().is_some_and(char::is_uppercase) && cs.clone().count() >= 2 && cs.all(|c| c.is_lowercase() || c == '\'' || c == '-' || c == '’');
    }
    // кілька слів: жодне не схоже на ідентифікатор (`some_name`, шлях)
    !words.iter().any(|w| w.contains('_') || w.contains('/') || w.ends_with(".png") || w.ends_with(".ogg") || w.ends_with(".js"))
}

fn plugin_key(list: &[Value], i: usize, name: &str, param: &str) -> String {
    let dup = list[..i].iter().filter(|p| p.get("name").and_then(Value::as_str) == Some(name)).count();
    if dup == 0 { format!("{name}.{param}") } else { format!("{name}#{}.{param}", dup + 1) }
}

/// Деякі плагіни (YEP_OptionsCore та інші) читають параметр через `JSON.parse`: значення зберігається в лапках (`"\"Текст\""`). Показуємо й перекладаємо сам текст,
/// а лапки й екранування повертаємо при записі, інакше будь-які лапки в перекладі («ялинки», зайва лапка) ламають гру.
fn decode(v: &str) -> (String, bool) {
    let t = v.trim();
    if t.len() >= 2 && t.starts_with('"') && t.ends_with('"') {
        if let Ok(inner) = serde_json::from_str::<String>(t) {
            return (inner, true);
        }
    }
    (v.to_string(), false)
}

/// Тексти параметрів ввімкнених плагінів (крім власного тестового плагіна застосунку).
pub fn extract_plugin_params(src: &str) -> Vec<Unit> {
    let Some((_, list, _)) = split(src) else { return vec![] };
    let mut out = Vec::new();
    for (i, pl) in list.iter().enumerate() {
        if pl.get("status").and_then(Value::as_bool) == Some(false) {
            continue;
        }
        let Some(name) = pl.get("name").and_then(Value::as_str).filter(|n| *n != "TranslyJump") else { continue };
        let Some(params) = pl.get("parameters").and_then(Value::as_object) else { continue };
        for (k, v) in params {
            let Some((s, _)) = v.as_str().map(decode).filter(|(s, _)| looks_like_text(s)) else { continue };
            out.push(Unit {
                key: plugin_key(&list, i, name, k),
                source: s,
                speaker: String::new(),
                face: None,
                event: None,
                note: None,
                db_note: None,
                page: None,
                kind: UnitKind::Term,
                context: format!("Плагін {name}: {k}"),
            });
        }
    }
    out
}

/// `plugins.js` з підставленими перекладами; усе, що не переклад, лишається як було (порядок плагінів і ключів теж).
pub fn apply_plugin_params(src: &str, tr: &Translations) -> String {
    let Some((head, mut list, tail)) = split(src) else { return src.to_string() };
    let snapshot = list.clone();
    for (i, pl) in list.iter_mut().enumerate() {
        let Some(name) = snapshot[i].get("name").and_then(Value::as_str).map(String::from) else { continue };
        let Some(params) = pl.get_mut("parameters").and_then(Value::as_object_mut) else { continue };
        for (k, v) in params.iter_mut() {
            let key = plugin_key(&snapshot, i, &name, k);
            if let Some(t) = tr.get(&key).map(|e| e.target.as_str()).filter(|t| !crate::js::trim(t).is_empty()) {
                if let Some((cur, quoted)) = v.as_str().map(decode) {
                    if looks_like_text(&cur) {
                        // параметр у лапках (читається через `JSON.parse`): переклад кодується назад як JSON-рядок
                        *v = Value::String(if quoted { serde_json::to_string(t).unwrap_or_else(|_| t.to_string()) } else { t.to_string() });
                    }
                }
            }
        }
    }
    let body: Vec<String> = list.iter().map(|p| serde_json::to_string(p).unwrap_or_default()).collect();
    format!("{head}[\n{}\n]{tail}", body.join(",\n"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Entry;

    const SRC: &str = "// Generated by RPG Maker.\n// Do not edit this file directly.\nvar $plugins =\n[\n{\"name\":\"YEP_CoreEngine\",\"status\":true,\"description\":\"x\",\"parameters\":{\"Screen Width\":\"960\",\"Font\":\"GameFont\",\"Image Path\":\"img/system/\"}},\n{\"name\":\"Options\",\"status\":true,\"description\":\"y\",\"parameters\":{\"Help\":\"A list of all of the game's settings.\",\"Exit\":\"Exit\",\"Command Remember\":\"Command Remember\",\"Code\":\"this.x = $gameVariables.value(1);\",\"Size\":\"28\",\"Sound\":\"audio_bgm\"}},\n{\"name\":\"Off\",\"status\":false,\"description\":\"z\",\"parameters\":{\"Help\":\"Hidden text here\"}},\n{\"name\":\"TranslyJump\",\"status\":true,\"description\":\"t\",\"parameters\":{}}\n];\n";

    #[test]
    fn only_text_like_values_of_enabled_plugins_are_taken() {
        let units = extract_plugin_params(SRC);
        let keys: Vec<(&str, &str)> = units.iter().map(|u| (u.key.as_str(), u.source.as_str())).collect();
        assert_eq!(keys, vec![("Options.Help", "A list of all of the game's settings."), ("Options.Exit", "Exit"), ("Options.Command Remember", "Command Remember")]);
        assert!(units.iter().all(|u| u.kind == UnitKind::Term && u.context.starts_with("Плагін Options")));
    }

    #[test]
    fn a_translation_is_put_in_place_and_the_rest_of_the_file_stays() {
        let mut tr = Translations::new();
        tr.insert("Options.Help".into(), Entry { target: "Перелік усіх налаштувань гри.".into(), ..Entry::blank() });
        tr.insert("Options.Exit".into(), Entry { target: "Вийти".into(), ..Entry::blank() });
        let out = apply_plugin_params(SRC, &tr);
        assert!(out.starts_with("// Generated by RPG Maker.\n// Do not edit this file directly.\nvar $plugins =\n[\n{\"name\":\"YEP_CoreEngine\""), "{out}");
        assert!(out.contains("\"Help\":\"Перелік усіх налаштувань гри.\"") && out.contains("\"Exit\":\"Вийти\"") && out.contains("\"Command Remember\":\"Command Remember\""));
        assert!(out.contains("\"Screen Width\":\"960\"") && out.contains("\"Code\":\"this.x = $gameVariables.value(1);\""), "інші параметри не змінено");
        assert!(out.ends_with("}\n];\n"), "кінець файлу як був: {out:?}");
        // без перекладів файл збігається з вихідним за змістом
        let same = apply_plugin_params(SRC, &Translations::new());
        assert_eq!(serde_json::from_str::<Value>(&same[same.find('[').unwrap()..same.rfind(']').unwrap() + 1]).unwrap(), serde_json::from_str::<Value>(&SRC[SRC.find('[').unwrap()..SRC.rfind(']').unwrap() + 1]).unwrap());
    }

    #[test]
    fn a_parameter_read_through_json_parse_keeps_its_quotes_whatever_the_translation_has() {
        let src = "var $plugins =\n[\n{\"name\":\"YEP_OptionsCore\",\"status\":true,\"description\":\"\",\"parameters\":{\"Help\":\"\\\"A list of all of the game's settings.\\\"\",\"Plain\":\"Plain label\"}}\n];\n";
        let units = extract_plugin_params(src);
        assert_eq!(units.iter().map(|u| u.source.as_str()).collect::<Vec<_>>(), vec!["A list of all of the game's settings.", "Plain label"], "лапки зі значення знято");
        let mut tr = Translations::new();
        // переклад «в ялинках» чи з зайвою лапкою не ламає JSON
        tr.insert("YEP_OptionsCore.Help".into(), Entry { target: "«Перелік» усіх \"налаштувань\"".into(), ..Entry::blank() });
        tr.insert("YEP_OptionsCore.Plain".into(), Entry { target: "Звичайний підпис".into(), ..Entry::blank() });
        let out = apply_plugin_params(src, &tr);
        let list: Value = serde_json::from_str(&out[out.find('[').unwrap()..=out.rfind(']').unwrap()]).unwrap();
        let help = list[0]["parameters"]["Help"].as_str().unwrap();
        assert_eq!(serde_json::from_str::<String>(help).unwrap(), "«Перелік» усіх \"налаштувань\"", "параметр лишається коректним JSON-рядком (плагін робить JSON.parse)");
        assert_eq!(list[0]["parameters"]["Plain"].as_str().unwrap(), "Звичайний підпис", "звичайний параметр без лапок");
    }

    #[test]
    fn text_detection_skips_numbers_paths_and_code() {
        for no in ["960", "true", "img/system/", "audio_bgm", "GameFont", "x", "#ffffff", "Window_Selectable", "this.x = 1;", "https://a.b/c", "title.png", "{\"a\":1}",
            "(base + plus) * paramRate * b", "customMin || 1", "customMin || 0", "Math.max(1.0 + (user.luk - target.luk), 0)", "SimHei, Heiti TC, sans-serif", "Dotum, AppleGothic, sans-serif",
            "rate = user.cri * (1 - target.cev);", "value *= 1.5 + bonus;", "value += ((baseDamage >= 0) ? 1 : 0);", "value = baseDamage;", "rgba(0, 0, 0, 0.6)", "rgba(0, 0, 0, 0.3)"] {
            assert!(!looks_like_text(no), "{no}");
        }
        for yes in ["Exit", "General", "Command Remember", "A list of all of the game's settings.", "\\c[2]Нове\\c[0] слово", "Master Volume", "All %1", "%2 Random %1", "Yes", "Lighting effects", "Press OK to continue.", "Hello, world (test)"] {
            assert!(looks_like_text(yes), "{yes}");
        }
    }
}
