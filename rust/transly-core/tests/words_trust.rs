//! Довіра до перекладу зі слів (лише Rust-версія): слабка ланка рядка визначає відсоток.
use indexmap::IndexMap;
use transly_core::autofill::{words_trust, Learned};

fn learned(pairs: &[(&str, usize)]) -> Learned {
    Learned { dict: IndexMap::new(), ambiguous: IndexMap::new(), support: pairs.iter().map(|(w, n)| (w.to_string(), *n)).collect() }
}

#[test]
fn the_weakest_word_sets_the_trust() {
    let l = learned(&[("steel", 5), ("sword", 2), ("fire", 99)]);
    assert_eq!(words_trust("Steel sword", &l), 69, "sword тримається на двох рядках: 53 + 16");
    assert_eq!(words_trust("Fire", &l), 85, "запис глосарія: стеля 85");
    assert_eq!(words_trust("Steel", &l), 85);
}

#[test]
fn an_unknown_source_gets_the_floor() {
    assert_eq!(words_trust("???", &learned(&[])), 60);
}

fn lookup_of(pairs: &'static [(&'static str, &'static str)]) -> impl Fn(&str) -> Option<String> {
    move |w| pairs.iter().find(|(k, _)| *k == w).map(|(_, v)| v.to_string())
}

#[test]
fn a_known_word_replaces_the_one_that_differs_in_a_memory_match() {
    use transly_core::autofill::repair_by_words;
    let l = lookup_of(&[("torso", "тулуб"), ("head", "голова"), ("leg", "нога")]);
    assert_eq!(repair_by_words("Heartless one [head]", "Heartless one [torso]", "Безсерда [тулуб]", &l).as_deref(), Some("Безсерда [голова]"));
    // велика літера слова зберігається
    assert_eq!(repair_by_words("Head", "Torso", "Тулуб", &l).as_deref(), Some("Голова"));
}

#[test]
fn a_repair_needs_every_word_to_be_known_and_found_in_the_translation() {
    use transly_core::autofill::repair_by_words;
    let l = lookup_of(&[("torso", "тулуб"), ("head", "голова")]);
    assert_eq!(repair_by_words("Heartless one [arm]", "Heartless one [torso]", "Безсерда [тулуб]", &l), None, "слова arm словник не знає");
    assert_eq!(repair_by_words("Heartless one [head]", "Heartless one [torso]", "Безсерда [тулуба]", &l), None, "інша форма слова: не вгадуємо");
    assert_eq!(repair_by_words("Heartless one [head]", "Heartless one [torso]", "Безсерда", &l), None, "слова нема в перекладі");
    assert_eq!(repair_by_words("One head", "Heartless one [torso]", "x", &l), None, "різна будова рядка");
    assert_eq!(repair_by_words("Heartless one [torso]", "Heartless one [torso]", "x", &l), None, "оригінали однакові: ремонтувати нічого");
    let l2 = lookup_of(&[("a", "а"), ("b", "б"), ("c", "в"), ("x", "ікс"), ("y", "ігрек"), ("z", "зет")]);
    assert_eq!(repair_by_words("x y z", "a b c", "а б в", &l2), None, "три різні слова: це вже інший рядок");
}

#[test]
fn a_bracket_part_is_replaced_with_its_known_translation() {
    use transly_core::autofill::{repair_brackets, BracketRepair};
    let l = lookup_of(&[("head", "голова"), ("left arm", "ліва рука")]);
    assert_eq!(
        repair_brackets("Sylvian trooper [left arm]", "Sylvian trooper [head]", "Чотарка Сильвіян [голова]", &l),
        BracketRepair::Fixed("Чотарка Сильвіян [ліва рука]".into())
    );
    // назва до дужок має збігатися: інакше це інший рядок
    assert_eq!(repair_brackets("Guard [left arm]", "Sylvian trooper [head]", "Чотарка [голова]", &l), BracketRepair::NotApplicable);
    // частини відрізняються, але нова невідома: хибної підказки не показуємо
    assert_eq!(repair_brackets("Sylvian trooper [right leg]", "Sylvian trooper [head]", "Чотарка Сильвіян [голова]", &l), BracketRepair::Unfixable);
    // збережений переклад частини не збігається зі словником
    assert_eq!(repair_brackets("Sylvian trooper [left arm]", "Sylvian trooper [head]", "Чотарка Сильвіян [макітра]", &l), BracketRepair::Unfixable);
    // керівні коди гри не вважаються частинами
    assert_eq!(repair_brackets("\\C[2]Hi", "\\C[3]Hi", "x", &l), BracketRepair::NotApplicable);
}

#[test]
fn an_empty_row_is_composed_from_a_sibling_with_the_same_name() {
    use transly_core::autofill::{learn_brackets, sibling_proposals, FillOpts};
    use transly_core::project::{empty_project, FileView};
    let mk = |rows: &[(&str, &str)]| -> (Vec<FileView>, transly_core::project::SavedProject) {
        let mut saved = empty_project("t", "en", "uk");
        let mut units = Vec::new();
        let mut ents = indexmap::IndexMap::new();
        for (i, (s, t)) in rows.iter().enumerate() {
            let key = format!("k{i}");
            units.push(serde_json::from_value::<transly_core::model::Unit>(serde_json::json!({"key": key, "source": s, "speaker": "", "kind": "name", "context": ""})).unwrap());
            if !t.is_empty() {
                ents.insert(key, serde_json::from_value::<transly_core::model::Entry>(serde_json::json!({"target": t, "status": "done", "mt": 1})).unwrap());
            }
        }
        saved.files.insert("Actors.json".into(), ents);
        (vec![FileView { name: "Actors.json".into(), units, label: None }], saved)
    };
    let (views, saved) = mk(&[
        ("Heartless one [head]", "Безсерда [голова]"),
        ("Guard [head]", "Вартовий [голова]"),
        ("Guard [upper right arm part]", "Вартовий [верхня права частина руки]"),
        ("Woodsman [upper right arm part]", "Лісник [верхня права частина руки]"),
        ("Heartless one [upper right arm part]", ""),
    ]);
    let br = learn_brackets(&views, &saved, FillOpts { drafts: true });
    assert_eq!(br.get("head").map(String::as_str), Some("голова"));
    let out = sibling_proposals(&views, &saved, &br, FillOpts { drafts: true });
    assert_eq!(out, vec![("Actors.json".to_string(), "k4".to_string(), "Безсерда [верхня права частина руки]".to_string(), 88)]);
}

#[test]
fn the_name_may_come_from_the_glossary_and_a_sibling_may_come_from_the_imported_memory() {
    use transly_core::autofill::{learn_brackets, sibling_proposals, FillOpts};
    use transly_core::project::{empty_project, FileView};
    let unit = |k: &str, s: &str| serde_json::from_value::<transly_core::model::Unit>(serde_json::json!({"key": k, "source": s, "speaker": "", "kind": "name", "context": ""})).unwrap();
    let mut saved = empty_project("t", "en", "uk");
    saved.files.insert("Actors.json".into(), indexmap::IndexMap::new());
    // частини в дужках навчені лише з пам'яті; ім'я «Heartless one» є тільки в глосарії
    saved.memory = vec![serde_json::json!({"s": "Guard [head]", "t": "Вартовий [голова]", "mt": 1}), serde_json::json!({"s": "Guard [right arm]", "t": "Вартовий [права рука]", "mt": 1}), serde_json::json!({"s": "Troll [head]", "t": "Троль [голова]", "mt": 1}), serde_json::json!({"s": "Troll [right arm]", "t": "Троль [права рука]", "mt": 1})];
    saved.terms = vec![serde_json::json!({"en": "Heartless one", "uk": "Безсерда"}), serde_json::json!({"en": "Warden", "uk": "Наглядач"})];
    let views = vec![FileView { name: "Actors.json".into(), units: vec![unit("a", "Heartless one [right arm]"), unit("b", "Unknown thing [head]")], label: None }];
    let br = learn_brackets(&views, &saved, FillOpts { drafts: true });
    assert_eq!(br.get("right arm").map(String::as_str), Some("права рука"), "частину навчено з пам'яті");
    let out = sibling_proposals(&views, &saved, &br, FillOpts { drafts: true });
    assert_eq!(out, vec![("Actors.json".to_string(), "a".to_string(), "Безсерда [права рука]".to_string(), 80)], "ім'я з глосарія; невідоме ім'я підказки не дає");
    // той самий рядок, але є пара пам'яті з тим самим ім'ям: беремо її
    saved.memory.push(serde_json::json!({"s": "Heartless one [head]", "t": "Безсерда [голова]", "mt": 1}));
    let out = sibling_proposals(&views, &saved, &br, FillOpts { drafts: true });
    assert_eq!(out[0].3, 88);
    assert_eq!(out[0].2, "Безсерда [права рука]");
}

#[test]
fn a_numbered_label_uses_the_translation_of_its_base() {
    use transly_core::autofill::{numbered_lookup, repair_brackets, BracketRepair};
    let plain = |w: &str| match w {
        "left arm" => Some("ліва рука".to_string()),
        "head" => Some("голова".to_string()),
        _ => None,
    };
    let l = numbered_lookup(&plain);
    assert_eq!(l("left arm 2").as_deref(), Some("ліва рука 2"));
    assert_eq!(l("head 12").as_deref(), Some("голова 12"));
    assert_eq!(l("left arm").as_deref(), Some("ліва рука"));
    assert_eq!(l("tail 2"), None, "основа невідома");
    assert_eq!(l("left arm two"), None, "число має бути цифрами");
    assert_eq!(
        repair_brackets("Bobby [left arm 2]", "Bobby [left arm]", "Шандар [ліва рука]", &l),
        BracketRepair::Fixed("Шандар [ліва рука 2]".into())
    );
}
