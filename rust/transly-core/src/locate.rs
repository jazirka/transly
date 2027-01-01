//! Де в файлі гри лежить значення рядка: для переглядача коду («перейти до рядка, на який дивишся»). Файл показується у вигляді, що
//! однаково будується для перегляду й для пошуку місця (JSON — відформатований, текстові формати — як є), а рядок знаходиться тим самим
//! кодом, яким збірка пише переклад: у копію файлу «записується» помітний текст за ключем рядка, і перший рядок, що змінився, і є місцем.

use crate::engine::{apply, Applied};
use crate::model::{Entry, GameFile, Translations};

/// Помітка, якої не буває в іграх: приватні символи навколо слова.
const MARK: &str = "\u{E000}TRANSLY\u{E001}";

/// Текст файлу для показу: JSON — відформатований (ключі в порядку файлу), решта — сирий текст.
pub fn view_text(file: &GameFile) -> String {
    match &file.text {
        Some(t) if file.json.is_null() => t.clone(),
        _ => serde_json::to_string_pretty(&file.json).unwrap_or_default(),
    }
}

/// Текст файлу для показу з підставленими текстами (наприклад, довідкової мови): так, як їх записала б збірка, тож структура,
/// ключі й форматування лишаються, змінюються лише значення.
pub fn view_text_with(file: &GameFile, texts: &indexmap::IndexMap<String, String>) -> String {
    let mut tr = Translations::new();
    for (k, t) in texts {
        tr.insert(k.clone(), Entry { target: t.clone(), ..Entry::blank() });
    }
    match apply(file, &tr) {
        Applied::Json(j) => serde_json::to_string_pretty(&j).unwrap_or_default(),
        Applied::Text(t) => t,
    }
}

/// Номер рядка (від 1) у `view_text(file)`, де лежить значення юніта з цим ключем. None — формат не підтримує запис за цим ключем.
pub fn locate_unit(file: &GameFile, key: &str) -> Option<usize> {
    let mut tr = Translations::new();
    tr.insert(key.to_string(), Entry { target: MARK.to_string(), ..Entry::blank() });
    let before = view_text(file);
    let after = match apply(file, &tr) {
        Applied::Json(j) => serde_json::to_string_pretty(&j).ok()?,
        Applied::Text(t) => t,
    };
    // перший рядок із позначкою: усе, що вище, збірка не чіпає, тож номер збігається з номером у `view_text`
    // (CSV без колонки перекладу додає її в кожен рядок, тому шукаємо саме позначку, а не перший змінений рядок)
    let line = after.lines().position(|l| l.contains(MARK))?;
    (line < before.lines().count()).then_some(line + 1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn file(name: &str, json: serde_json::Value) -> GameFile {
        GameFile { name: name.into(), json, text: None }
    }

    #[test]
    fn a_choice_a_dialogue_and_a_database_field_are_found_on_their_own_line() {
        let map = file("Map008.json", json!({"displayName":"Hall","events":[null,{"id":1,"name":"EV","x":1,"y":1,"pages":[{"conditions":{},"list":[
            {"code":101,"indent":0,"parameters":["",0,0,2,""]},
            {"code":401,"indent":0,"parameters":["What is this?"]},
            {"code":102,"indent":0,"parameters":[["Yes","\"...\"","No"],-1,0,2,0]},
            {"code":0,"indent":0,"parameters":[]}]}]}]}));
        let text = view_text(&map);
        let lines: Vec<&str> = text.lines().collect();
        let at = |key: &str| locate_unit(&map, key).map(|l| lines[l - 1].trim().to_string());
        assert_eq!(at("events[1].pages[0].list[2].choice[1]").as_deref(), Some("\"\\\"...\\\"\","), "варіант вибору");
        assert_eq!(at("events[1].pages[0].list[2].choice[2]").as_deref(), Some("\"No\""));
        assert_eq!(at("events[1].pages[0].list[0]").as_deref(), Some("\"What is this?\""), "діалог — рядок самого тексту (401)");
        assert_eq!(at("displayName").as_deref(), Some("\"displayName\": \"Hall\","));
        assert_eq!(at("nope[3]"), None, "невідомий ключ");
        let items = file("Items.json", json!([null, {"id":1,"name":"Options","description":"Change the options.","note":""}]));
        let t = view_text(&items);
        let l = locate_unit(&items, "[1].description").unwrap();
        assert!(t.lines().nth(l - 1).unwrap().contains("Change the options."));
    }

    #[test]
    fn a_file_is_shown_with_substituted_texts_and_nothing_else_changes() {
        let items = file("Items.json", json!([null, {"id":1,"name":"Options","description":"","note":"n"}]));
        let mut texts = indexmap::IndexMap::new();
        texts.insert("[1].name".to_string(), "Opcje".to_string());
        let shown = view_text_with(&items, &texts);
        let orig = view_text(&items);
        assert!(shown.contains("\"name\": \"Opcje\""));
        let (a, b): (Vec<&str>, Vec<&str>) = (orig.lines().collect(), shown.lines().collect());
        assert_eq!(a.len(), b.len(), "рядків стільки ж");
        assert_eq!(a.iter().zip(&b).filter(|(x, y)| x != y).count(), 1, "змінився лише рядок зі значенням");
        assert_eq!(view_text_with(&items, &Default::default()), orig, "без текстів — як оригінал");
    }

    #[test]
    fn a_text_format_is_located_in_its_raw_text() {
        let csv = GameFile { name: "dialog.csv".into(), json: serde_json::Value::Null, text: Some("key,text\nhello,Hello there\nbye,Goodbye\n".into()) };
        let units = crate::engine::extract(&csv, &Default::default());
        let bye = units.iter().find(|u| u.source == "Goodbye").expect("рядок CSV");
        let l = locate_unit(&csv, &bye.key).expect("знайдено");
        assert!(view_text(&csv).lines().nth(l - 1).unwrap().starts_with("bye,"));
    }
}
