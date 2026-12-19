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
