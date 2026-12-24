//! Перенесення в пікселях: вузькі літери вміщаються в рядок щільніше, ніж за кількістю символів.
use std::collections::HashMap;
use std::sync::Arc;
use transly_core::wrap::{measure_from, plan_wrap, GlyphWidths, WrapOptions};
use transly_core::wrapconfig::{HyphenMode, WrapKeep};

fn table() -> Arc<GlyphWidths> {
    // «і» й пробіл вузькі, «ш» широка
    let mut w: HashMap<char, f32> = HashMap::new();
    for c in ' '..='~' {
        w.insert(c, 8.0);
    }
    w.insert(' ', 5.0);
    w.insert('і', 5.0);
    w.insert('ш', 15.0);
    Arc::new(GlyphWidths::new(28.0, w, 10.0))
}

fn opts(width: f64, measure: bool) -> WrapOptions {
    WrapOptions { width, measure: measure.then(|| measure_from(table())), hyphen: HyphenMode::Off, hyphen_char: "-".into(), min_left: 2, min_right: 2, keep: WrapKeep::Reflow, max_lines: 0 }
}

#[test]
fn narrow_letters_pack_tighter_in_pixels_than_in_characters() {
    let text = "іііііі іііііі іііііі іііііі іііііі іііііі";
    // у символах: 18 на рядок, тож по два слова (13 символів), третє (20) не влазить
    let by_chars = plan_wrap(text, &opts(18.0, false));
    // у пікселях: слово «іііііі» = 30, пробіл 5: у рядок шириною 110 вміщається по три слова (30+5+30+5+30 = 100)
    let by_px = plan_wrap(text, &opts(110.0, true));
    assert_eq!(by_px.text.split('\n').count(), 2, "{:?}", by_px.text);
    assert!(by_chars.text.split('\n').count() >= 3);
    // широкі літери, навпаки, не вилазять за вікно
    let wide = plan_wrap("шшшшшш шшшшшш шшшшшш", &opts(110.0, true));
    assert!(wide.over.is_empty(), "{:?}", wide);
    assert_eq!(wide.text.split('\n').count(), 3, "{:?}", wide.text);
}

#[test]
fn unknown_characters_use_the_fallback_width() {
    let g = table();
    assert_eq!(g.width("ф"), 10.0);
    assert_eq!(g.width("іі"), 10.0);
    assert!(!g.known('ф') && g.known('і'));
}

#[test]
fn a_gender_form_is_measured_by_its_wider_variant_and_never_split() {
    use transly_core::wrap::{measure_of, wrap_message, MessageLike, WrapPlan};
    use transly_core::wrapconfig::default_wrap;
    let plan = WrapPlan { settings: default_wrap(), limit: 30.0, disabled: false, measure: None };
    let m = measure_of(&plan);
    // у грі видно одне слово: ширша форма «опинилася» (9), а не вся розмітка (24)
    assert_eq!(m("\\SEX[опинився|опинилася]"), 9.0);
    assert_eq!(m("пішов|пішла"), 5.0);
    assert_eq!(m("звичайний текст"), 15.0);
    // абзац із формою: рядок не обривається через «зайві» знаки розмітки
    let unit = MessageLike { kind: Some("dialogue".into()), key: None, face: None, source: None };
    let text = "Аби пояснити, у якій ти зараз \\SEX[опинився|опинилася]. Аби розповісти про ту неабияку нагоду, котра";
    let r = wrap_message(&plan, &unit, text);
    let lines: Vec<&str> = r.text.split('\n').collect();
    assert!(lines.iter().all(|l| m(l) <= 30.0), "{lines:?}");
    assert!(lines.iter().any(|l| l.contains("\\SEX[опинився|опинилася]")), "форма цілим блоком: {lines:?}");
    // слово з формою не міряється як 24 знаки: другий рядок вміщає «\SEX[…]. Аби розповісти про» (9 + 1 + 1 + 4 + 10 + 4 = 30)
    assert!(lines[1].starts_with("\\SEX[опинився|опинилася]. Аби розповісти про"), "{lines:?}");
    // блок із пробілом усередині не розривається між рядками
    let t2 = "Що я \\SEX[повинен робити|повинна робити] тут і зараз?";
    let r2 = wrap_message(&WrapPlan { limit: 14.0, ..plan }, &unit, t2);
    assert!(r2.text.contains("\\SEX[повинен робити|повинна робити]"), "{:?}", r2.text);
}
