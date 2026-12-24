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
    // код, а не текст
    if ["()", "=>", "{", "}", "$game", "$data", "function", "return ", ".length", "this.", "var ", "SceneManager", "Window_", "Scene_", "Sprite_"].iter().any(|k| t.contains(k)) {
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
            let Some(s) = v.as_str().filter(|s| looks_like_text(s)) else { continue };
            out.push(Unit {
                key: plugin_key(&list, i, name, k),
                source: s.to_string(),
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
                if v.is_string() {
                    *v = Value::String(t.to_string());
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
    fn text_detection_skips_numbers_paths_and_code() {
        for no in ["960", "true", "img/system/", "audio_bgm", "GameFont", "x", "#ffffff", "Window_Selectable", "this.x = 1;", "https://a.b/c", "title.png", "{\"a\":1}"] {
            assert!(!looks_like_text(no), "{no}");
        }
        for yes in ["Exit", "General", "Command Remember", "A list of all of the game's settings.", "\\c[2]Нове\\c[0] слово", "Master Volume"] {
            assert!(looks_like_text(yes), "{yes}");
        }
    }
}
