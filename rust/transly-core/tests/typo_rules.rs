//! Правила типографіки (лише Rust-версія): лапки, тире, три крапки, пробіли біля розділових знаків.
use serde_json::json;
use transly_core::qaconfig::qa_of;
use transly_core::qarules::run_rules;

/// Виправлений текст за правилом `id` при налаштуваннях `qa` (рівень правила — «порада»).
fn fixed(id: &str, qa: serde_json::Value, target: &str) -> Option<String> {
    let mut q = qa;
    q["rules"] = json!({ id: "warn" });
    let rules = qa_of(Some(&q));
    run_rules("src", target, &rules, None).into_iter().find(|i| i.key == id).and_then(|i| i.fix.map(|f| f.text))
}
fn hits(id: &str, qa: serde_json::Value, target: &str) -> bool {
    let mut q = qa;
    q["rules"] = json!({ id: "warn" });
    run_rules("src", target, &qa_of(Some(&q)), None).iter().any(|i| i.key == id)
}

#[test]
fn the_rules_are_off_until_the_translator_turns_them_on() {
    let rules = qa_of(None);
    let issues = run_rules("a", "Він сказав \"так\" - і пішов...", &rules, None);
    assert!(issues.iter().all(|i| !i.key.starts_with("uk-quotes") && i.key != "uk-dashes" && i.key != "uk-ellipsis" && i.key != "uk-punct-space"));
    assert!(!qa_of(None).sig.contains("|t"), "підпис проєкту без вибору лишається як у старому застосунку");
}

#[test]
fn quotes_become_the_chosen_pair() {
    assert_eq!(fixed("uk-quotes", json!({}), "Він сказав \"так\" і пішов").unwrap(), "Він сказав «так» і пішов");
    assert_eq!(fixed("uk-quotes", json!({ "quotes": "„“" }), "Він сказав «так» і пішов").unwrap(), "Він сказав „так“ і пішов");
    assert_eq!(fixed("uk-quotes", json!({ "quotes": "\"\"" }), "«Так!» — сказав він").unwrap(), "\"Так!\" — сказав він");
    // англійські «умні» лапки теж
    assert_eq!(fixed("uk-quotes", json!({}), "“Так”, — сказав він").unwrap(), "«Так», — сказав він");
    assert!(!hits("uk-quotes", json!({}), "«Так!» — сказав він"));
    assert!(!hits("uk-quotes", json!({ "quotes": "„“" }), "„Так!“ — сказав він"));
}

#[test]
fn quotes_do_not_touch_codes_and_apostrophe_like_marks() {
    assert!(!hits("uk-quotes", json!({}), "\\C[2]«Так»\\C[0]"));
    // закривальна прямa лапка між літерами не змінюється правилом лапок, ним займається апостроф
    assert!(!hits("uk-quotes", json!({}), "п\"ять"));
}

#[test]
fn a_standalone_hyphen_becomes_the_chosen_dash() {
    assert_eq!(fixed("uk-dashes", json!({}), "Він - друг").unwrap(), "Він — друг");
    assert_eq!(fixed("uk-dashes", json!({}), "- Привіт!\n- Привіт").unwrap(), "— Привіт!\n— Привіт");
    assert_eq!(fixed("uk-dashes", json!({}), "Він – друг").unwrap(), "Він — друг");
    assert_eq!(fixed("uk-dashes", json!({ "dash": "–" }), "Він — друг").unwrap(), "Він – друг");
    assert!(!hits("uk-dashes", json!({}), "Він — друг"));
}

#[test]
fn hyphens_in_words_ranges_and_sums_stay() {
    for t in ["кафе-бар", "сторінки 1–5", "5 - 3", "будь-який", "-5 градусів"] {
        assert!(!hits("uk-dashes", json!({}), t), "{t}");
    }
}

#[test]
fn ellipsis_follows_the_choice() {
    assert_eq!(fixed("uk-ellipsis", json!({}), "Ну... добре...").unwrap(), "Ну… добре…");
    assert_eq!(fixed("uk-ellipsis", json!({ "ellipsis": "..." }), "Ну… добре").unwrap(), "Ну... добре");
    assert!(!hits("uk-ellipsis", json!({}), "Ну… добре. А потім.."));
}

#[test]
fn spaces_around_punctuation() {
    assert_eq!(fixed("uk-punct-space", json!({}), "Привіт ,друже").unwrap(), "Привіт, друже");
    assert_eq!(fixed("uk-punct-space", json!({}), "Привіт,друже").unwrap(), "Привіт, друже");
    assert_eq!(fixed("uk-punct-space", json!({}), "Що ?Так").unwrap(), "Що? Так");
    assert_eq!(fixed("uk-punct-space", json!({}), "Кінець.Початок").unwrap(), "Кінець. Початок");
    for t in ["Ціна 1,5 золота", "Час 12:30", "Привіт, друже.", "Ну...", "\\C[2]Так\\C[0],\\!Ні", "http://x.y", "Дані: ок"] {
        assert!(!hits("uk-punct-space", json!({}), t), "{t}");
    }
}

#[test]
fn the_choice_is_part_of_the_signature_and_unknown_values_fall_back() {
    let a = qa_of(Some(&json!({ "quotes": "„“" })));
    assert_eq!(a.typo.quotes, "„“");
    assert_ne!(a.sig, qa_of(None).sig);
    assert_eq!(qa_of(Some(&json!({ "quotes": "??", "dash": 5 }))).typo.quotes, "«»");
}

#[test]
fn the_ukrainian_ge_is_not_a_foreign_letter() {
    assert!(!hits("uk-foreign-letters", json!({}), "Ґанок, ґудзик, Ґалаґан"), "ґ й Ґ — українські літери, правило про чужі літери їх не чіпає");
    assert!(hits("uk-foreign-letters", json!({}), "Ыы эхо"), "а російські ы, э — чіпає");
}
