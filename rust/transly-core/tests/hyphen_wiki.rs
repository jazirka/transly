//! Правила переносу з правопису 2007 року (§ 41, uk.wikipedia.org «Правила переносу слів на письмі»): кожен приклад зі сторінки.
use transly_core::hyphen::syllables;

fn dashed(w: &str) -> String {
    syllables(w, 2, 2).join("-")
}

#[test]
fn words_are_split_by_syllables() {
    for (word, want) in [("гайка", "гай-ка"), ("зошит", "зо-шит"), ("книжка", "книж-ка"), ("колодязь", "ко-ло-дязь"), ("пальці", "паль-ці"), ("садівник", "са-дів-ник"), ("Харків", "Хар-ків")] {
        assert_eq!(dashed(word), want, "{word}");
    }
}

#[test]
fn dzh_and_dz_stay_together_unless_the_d_belongs_to_a_prefix() {
    assert_eq!(dashed("ґудзик"), "ґу-дзик");
    assert_eq!(dashed("ходжу"), "хо-джу");
    assert_eq!(dashed("надзвичайний"), "над-зви-чай-ний");
    assert_eq!(dashed("підживляти"), "під-жив-ля-ти");
}

#[test]
fn the_apostrophe_and_the_soft_sign_stay_with_the_previous_letter() {
    assert_eq!(dashed("бур’ян"), "бур’-ян");
    assert_eq!(dashed("кільце"), "кіль-це");
    assert_eq!(dashed("Лук’ян"), "Лук’-ян");
    assert!(["низь-ко", "ни-зько"].contains(&dashed("низько").as_str()), "суфікс -ськ-/-зьк-: обидва переноси допустимі");
}

#[test]
fn one_letter_is_never_left_or_carried_over() {
    assert_eq!(dashed("академія"), "ака-де-мія");
    assert_eq!(dashed("Марія"), "Ма-рія");
    assert_eq!(dashed("оліве́ць".replace('\u{301}', "").as_str()), "олі-вець");
    for w in ["або", "моя", "око", "шия"] {
        assert_eq!(dashed(w), w, "двоскладове слово {w} не ділиться");
    }
}

#[test]
fn in_the_remaining_cases_both_splits_are_allowed() {
    let ok = |w: &str, allowed: &[&str]| assert!(allowed.contains(&dashed(w).as_str()), "{w}: {}", dashed(w));
    ok("Дніпро", &["Дні-про", "Дніп-ро"]);
    ok("сестра", &["се-стра", "сест-ра"]);
    ok("Олександра", &["Оле-ксандра", "Олек-сандра", "Оле-ксан-дра", "Олек-сан-дра"]);
}

/// Технічний перенос (§ 42) і складні слова: що не можна розривати між рядками і де можна.
mod wrapping {
    use transly_core::wrap::{plan_wrap, WrapOptions};
    use transly_core::wrapconfig::{HyphenMode, WrapKeep};

    fn lines(text: &str, width: f64, hyphen: HyphenMode) -> Vec<String> {
        let o = WrapOptions { width, measure: None, hyphen, hyphen_char: "-".into(), min_left: 2, min_right: 2, keep: WrapKeep::Reflow, max_lines: 0 };
        plan_wrap(text, &o).text.split('\n').map(String::from).collect()
    }

    #[test]
    fn initials_numbers_with_units_and_abbreviations_are_not_torn_apart() {
        let off = HyphenMode::Off;
        for (text, glued) in [
            ("слово слово М. Т. Рильський пише", "М. Т. Рильський"),
            ("слово слово слово у 1917 р. було", "1917 р."),
            ("слово слово слово слово 150 га землі", "150 га"),
            ("слово слово слово слово слово і т. д.", "і т. д."),
            ("слово слово слово слово слово та ін.", "та ін."),
            ("слово слово акад. Гончаренко приїхав", "акад. Гончаренко"),
        ] {
            for width in [16.0, 20.0, 24.0, 28.0] {
                let ls = lines(text, width, off);
                assert!(ls.iter().any(|l| l.contains(glued)), "{glued} не розірвано при ширині {width}: {ls:?}");
            }
        }
    }

    #[test]
    fn a_compound_word_breaks_after_its_own_hyphen_and_gets_no_second_one() {
        let ls = lines("він сказав будь-який варіант підходить", 16.0, HyphenMode::Fill);
        assert!(ls.iter().any(|l| l.ends_with("будь-")), "{ls:?}");
        assert!(ls.iter().all(|l| !l.contains("--")), "{ls:?}");
    }

    #[test]
    fn capital_letter_words_are_never_hyphenated() {
        for w in ["МАГАТЕ", "УАПЦ", "СЛИМАЧЕ", "ТЕРМІНА"] {
            let ls = lines(&format!("слово слово {w} вирішило щось таке важливе"), 12.0, HyphenMode::Fill);
            assert!(ls.iter().any(|l| l.contains(w)), "{w}: {ls:?}");
        }
    }
}

/// Розділовий знак чи лапка на краю слова не забороняє перенос: «спроможешся,» рветься так само, як «спроможешся».
#[test]
fn a_word_with_punctuation_at_its_edge_is_still_hyphenated() {
    use transly_core::wrap::{plan_wrap, WrapOptions};
    use transly_core::wrapconfig::HyphenMode;
    let t = "А як саме — сам здогадайся! Якщо навіть того не спроможешся, то ти безнадійний і абсолютно не придатний у кожному сенсі цих слів»";
    let o = WrapOptions { width: 55.0, hyphen: HyphenMode::Fill, ..Default::default() };
    let r = plan_wrap(t, &o);
    let first = r.text.lines().next().unwrap();
    assert!(first.ends_with("не спро-") || first.ends_with("не спромо-"), "{}", r.text);
    assert!(r.text.contains("мо-\nжешся,") || r.text.contains("-\nможешся,"), "{}", r.text);
    assert_eq!(transly_core::wrap::unwrap(&r.text).replace('-', ""), t.replace('-', "").replace("  ", " "), "нічого не загубилось");
    // знак на початку слова лишається з тим шматком, що йде на новий рядок
    let q = "Він сказав мені дуже тихо «обов'язково приходь завтра»";
    let r = plan_wrap(q, &WrapOptions { width: 36.0, hyphen: HyphenMode::Fill, ..Default::default() });
    assert!(!r.text.contains("«-"), "{}", r.text);
    assert_eq!(transly_core::wrap::unwrap(&r.text).replace("-\n", ""), q);
}
