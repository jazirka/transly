//! Таблиця схожих випадків для підказок з бази проєкту (лише Rust-версія): що має скластись, а що ні. Нові випадки з реальних проєктів додаються сюди.
use indexmap::IndexMap;
use transly_core::autofill::{learn_brackets, sibling_proposals, FillOpts};
use transly_core::model::{Entry, Unit};
use transly_core::project::{empty_project, FileView, SavedProject};

fn unit(k: &str, s: &str) -> Unit {
    serde_json::from_value(serde_json::json!({"key": k, "source": s, "speaker": "", "kind": "name", "context": ""})).unwrap()
}
fn entry(t: &str) -> Entry {
    serde_json::from_value(serde_json::json!({"target": t, "status": "done", "mt": 1})).unwrap()
}

/// Проєкт із перекладеними рядками (`done`), пам'яттю й глосарієм; `empty` — порожні рядки, для яких просимо підказки. Повертає підказку на кожен порожній рядок.
fn run(done: &[(&str, &str)], memory: &[(&str, &str)], terms: &[(&str, &str)], empty: &[&str]) -> Vec<Option<(String, i64)>> {
    let mut saved: SavedProject = empty_project("t", "en", "uk");
    let mut units = Vec::new();
    let mut ents = IndexMap::new();
    for (i, (s, t)) in done.iter().enumerate() {
        units.push(unit(&format!("d{i}"), s));
        ents.insert(format!("d{i}"), entry(t));
    }
    for (i, s) in empty.iter().enumerate() {
        units.push(unit(&format!("e{i}"), s));
    }
    saved.files.insert("Actors.json".into(), ents);
    saved.memory = memory.iter().map(|(s, t)| serde_json::json!({"s": s, "t": t, "mt": 1})).collect();
    saved.terms = terms.iter().map(|(e, u)| serde_json::json!({"en": e, "uk": u})).collect();
    let views = vec![FileView { name: "Actors.json".into(), units, label: None }];
    let opts = FillOpts { drafts: true };
    let br = learn_brackets(&views, &saved, opts);
    let out = sibling_proposals(&views, &saved, &br, opts);
    (0..empty.len()).map(|i| out.iter().find(|(_, k, _, _)| *k == format!("e{i}")).map(|(_, _, t, trust)| (t.clone(), *trust))).collect()
}

const DONE: &[(&str, &str)] = &[
    ("Guard [head]", "Вартовий [голова]"),
    ("Guard [torso]", "Вартовий [тулуб]"),
    ("Guard [left arm]", "Вартовий [ліва рука]"),
    ("Guard [right arm]", "Вартовий [права рука]"),
    ("Guard [tentacle 1]", "Вартовий [щупальце 1]"),
    ("Bobby [head]", "Шандар [голова]"),
    ("Bobby [left arm]", "Шандар [ліва рука]"),
    ("Troll (head)", "Троль (голова)"),
    ("Troll (torso)", "Троль (тулуб)"),
    ("Orc [Head]", "Орк [Голова]"),
    ("Orc [Torso]", "Орк [Тулуб]"),
];
const TERMS: &[(&str, &str)] = &[("Warden", "Наглядач")];

#[test]
fn similar_cases_of_name_and_bracket_labels() {
    let cases: &[(&str, Option<&str>)] = &[
        // номер після частини: основа відома
        ("Bobby [left arm 2]", Some("Шандар [ліва рука 2]")),
        // номер, основа якого навчена з «tentacle 1»
        ("Bobby [tentacle 2]", Some("Шандар [щупальце 2]")),
        ("Bobby [tentacle 12]", Some("Шандар [щупальце 12]")),
        // інша частина того ж імені
        ("Bobby [right arm]", Some("Шандар [права рука]")),
        ("Bobby [torso]", Some("Шандар [тулуб]")),
        // круглі дужки так само
        ("Troll (right arm)", Some("Троль (права рука)")),
        ("Troll (left arm 2)", Some("Троль (ліва рука 2)")),
        // велика літера частини береться з перекладеного сусіда
        ("Orc [Left arm]", Some("Орк [Ліва рука]")),
        ("Orc [right arm]", Some("Орк [Права рука]")),
        // ім'я лише в глосарії
        ("Warden [head]", Some("Наглядач [голова]")),
        ("Warden [left arm 2]", Some("Наглядач [ліва рука 2]")),
        // нема з чого скласти: невідоме ім'я, невідома частина, інше ім'я
        ("Zork [head]", None),
        ("Bobby [wing]", None),
        ("Bobby Jr [head]", None),
        ("Warden [wing]", None),
        // не про дужки
        ("Hello there", None),
        ("\\C[2]Hello", None),
        // дужки різних видів не підміняються одна одною
        ("Bobby (left arm)", None),
    ];
    let empty: Vec<&str> = cases.iter().map(|c| c.0).collect();
    let got = run(DONE, &[], TERMS, &empty);
    let mut bad = Vec::new();
    for ((src, want), got) in cases.iter().zip(&got) {
        let got_t = got.as_ref().map(|g| g.0.as_str());
        if got_t != *want {
            bad.push(format!("{src}: чекали {want:?}, вийшло {got_t:?}"));
        }
    }
    assert!(bad.is_empty(), "\n{}", bad.join("\n"));
}

#[test]
fn the_imported_memory_teaches_labels_and_supplies_siblings() {
    let memory = [("Troll [head]", "Троль [голова]"), ("Troll [wing]", "Троль [крило]"), ("Imp [wing]", "Біс [крило]")];
    let got = run(&[], &memory, &[], &["Troll [wing 2]", "Imp [head]", "Troll [tail]"]);
    assert_eq!(got[0].as_ref().map(|g| g.0.as_str()), Some("Троль [крило 2]"), "основа «wing» навчена з пам'яті");
    assert_eq!(got[1].as_ref().map(|g| g.0.as_str()), Some("Біс [голова]"), "«head» навчено з пари Troll");
    assert_eq!(got[2], None, "«tail» ніхто не перекладав");
}

#[test]
fn a_conflicting_label_translation_is_not_trusted() {
    // «arm» перекладено двома різними словами однаково часто: підказки не складаємо
    let done = [("Guard [arm]", "Вартовий [рука]"), ("Troll [arm]", "Троль [лапа]"), ("Guard [head]", "Вартовий [голова]")];
    let got = run(&done, &[], &[], &["Guard [arm 2]"]);
    assert_eq!(got[0], None);
}

#[test]
fn trust_depends_on_where_the_name_came_from() {
    let got = run(DONE, &[], TERMS, &["Bobby [right arm]", "Warden [head]"]);
    assert_eq!(got[0].as_ref().map(|g| g.1), Some(88), "з перекладеного сусіда");
    assert_eq!(got[1].as_ref().map(|g| g.1), Some(80), "ім'я з глосарія");
}
