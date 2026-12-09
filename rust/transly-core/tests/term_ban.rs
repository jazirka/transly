//! Заборонений переклад терміна (лише Rust-версія): поле `ban` у записі глосарія, QA підсвічує його в перекладі.
use serde_json::json;
use transly_core::glossary::Term;
use transly_core::qa::{check, default_qa, UnitLike};
use transly_core::termedit::ban_translation_in;

fn unit(src: &str) -> UnitLike {
    UnitLike { source: src.into(), kind: None, face: None, key: None }
}

#[test]
fn a_banned_translation_is_flagged_but_the_chosen_one_is_not() {
    let mut qa = default_qa();
    qa.terms = vec![Term { en: "Death mask".into(), uk: "Маска смерті".into(), alt: None, qa: None, ban: Some(vec!["Посмертна маска".into()]) }];
    let bad = check(&unit("The Death mask shatters"), "Посмертна маска розбивається", &qa);
    assert!(bad.iter().any(|i| i.key == "term-ban" && i.message.contains("Посмертна маска")), "{bad:?}");
    let ok = check(&unit("The Death mask shatters"), "Маска смерті розбивається", &qa);
    assert!(ok.iter().all(|i| i.key != "term-ban"), "{ok:?}");
    // слово в оригіналі відсутнє: заборона мовчить
    let none = check(&unit("Nothing here"), "Посмертна маска", &qa);
    assert!(none.iter().all(|i| i.key != "term-ban"));
    // відмінок забороненого слова теж упізнається
    let case = check(&unit("The Death mask shatters"), "Біля посмертної маски темно", &qa);
    assert!(case.iter().any(|i| i.key == "term-ban"), "{case:?}");
}

#[test]
fn banning_keeps_the_entry_and_does_not_repeat() {
    let mut terms = vec![json!({"en": "Death mask", "uk": "Маска смерті", "mt": 1, "note": "n"})];
    assert_eq!(ban_translation_in(&mut terms, "death MASK", "Посмертна маска", 5), Some(true));
    assert_eq!(ban_translation_in(&mut terms, "Death mask", "посмертна маска", 6), Some(false), "повтор не додається");
    assert_eq!(ban_translation_in(&mut terms, "Nothing", "x", 7), None, "терміна нема");
    assert_eq!(terms[0]["ban"], json!(["Посмертна маска"]));
    assert_eq!(terms[0]["note"], "n");
    assert_eq!(terms[0]["uk"], "Маска смерті");
}
