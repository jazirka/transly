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
    assert_eq!(dashed("низько"), "ни-зь-ко", "суфікс -ськ-/-зьк-: допустимі обидва переноси («ни-зько» і «низь-ко»), не допустимо лише «низ-ько»");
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

/// Постфікс «-ся» після приголосного відокремлюється цілим (так пише й сам перекладач): спро-мо-жеш-ся, а не спро-мо-же-шся.
#[test]
fn the_reflexive_postfix_is_split_off_whole() {
    assert_eq!(dashed("спроможешся"), "спро-мо-жеш-ся");
    assert_eq!(dashed("вчишся"), "вчиш-ся");
    assert_eq!(dashed("повернувся"), "по-вер-нув-ся");
    // голосна перед «ся» і «ться» поводяться як раніше
    assert!(dashed("сміявся").ends_with("вся") || dashed("сміявся").ends_with("в-ся"), "{}", dashed("сміявся"));
    assert!(!dashed("робиться").contains("-ся"), "{}", dashed("робиться"));
}

/// Приклади зі сторінки «Правила переносу слів із рядка в рядок» (miyklas.com.ua, 10 клас): чого не можна («а не …») і що радить сторінка.
#[test]
fn every_example_of_the_school_page_is_respected() {
    use transly_core::hyphen::hyphen_points;
    // (слово, розриви, яких не можна, розрив, який має бути серед знайдених; 0 — не вимагається)
    let cases: &[(&str, &[usize], &[usize])] = &[
        ("раджу", &[3], &[2]),
        ("задзвонити", &[3], &[2]),
        ("підземелля", &[2], &[3]),
        ("район", &[3], &[2]),
        ("польовий", &[3], &[5]),
        ("розгорнути", &[2], &[3]),
        ("прекрасний", &[4], &[3]),
        ("найкращий", &[2], &[3]),
        ("земноводні", &[6], &[5]),
        ("бур’ян", &[3], &[4]),
        ("сільце", &[3], &[4]),
        ("слизько", &[4], &[]),
        ("гайка", &[2], &[3]),
        ("настінний", &[], &[6]),
        ("балконний", &[], &[6]),
        ("перенісся", &[], &[7]),
        ("пасся", &[], &[3]),
        ("малювання", &[], &[6, 7]),
        ("переллєш", &[], &[4, 5]),
        ("велелюддя", &[], &[6, 7]),
        ("переписати", &[], &[2, 4]),
        ("передплата", &[], &[2, 5]),
        ("низький", &[], &[2, 4]),
        ("видавництво", &[], &[7, 8, 9]),
        ("галицький", &[], &[4, 6]),
        ("убозтво", &[], &[3, 4, 5]),
        ("майстер", &[], &[3, 4]),
        ("демонстрація", &[], &[5, 6, 7]),
    ];
    let mut bad = Vec::new();
    for (word, forbidden, wanted) in cases {
        let pts = hyphen_points(word, 2, 2);
        for f in *forbidden {
            if pts.contains(f) {
                bad.push(format!("{word}: сторінка забороняє розрив після {f} літер, а він є серед {pts:?}"));
            }
        }
        if !wanted.is_empty() && !pts.iter().any(|p| wanted.contains(p)) {
            bad.push(format!("{word}: жодного розриву з поданих на сторінці {wanted:?} (знайдено {pts:?})"));
        }
    }
    assert!(bad.is_empty(), "\n{}", bad.join("\n"));
}

/// Йотовані «я, ю, є, ї» читаються по-різному: після приголосного — це м'якість + голосний (одна літера складу), після голосного, апострофа чи на
/// початку — «й» + голосний (починає наступний склад). Перенос іде за цим, а не за самою літерою.
#[test]
fn iotated_vowels_follow_how_they_are_read() {
    use transly_core::hyphen::hyphen_points;
    let pts = |w: &str| hyphen_points(w, 2, 2);
    assert_eq!(pts("маяк"), vec![2], "після голосної «я» = «йа»: ма-як");
    assert_eq!(pts("район"), vec![2], "йо не розривається: ра-йон");
    assert!(pts("стоїть").contains(&3), "сто-їть");
    assert!(pts("мрія").is_empty() && pts("сім’я").is_empty() && pts("знаю").is_empty() && pts("ява").is_empty(), "одна літера не переноситься");
    assert!(!pts("пʼятниця").contains(&1), "апостроф не відривається від попередньої літери");
    // після приголосного «я» лишається в складі з ним: ляль-ка, а не ля-лька / лял-ька з відривом м'якості
    assert!(pts("оселя").contains(&3) && !pts("оселя").contains(&4));
    assert!(pts("вдягнувся").iter().all(|&p| p != 2), "вдя-гнув-ся: «в» і «д» не відриваються від складу");
}
