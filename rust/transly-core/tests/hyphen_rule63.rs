//! § 63 «Орфографічні правила переносу» (правопис): кожен приклад із тексту правила.
//! Дозволені розриви беруться з форм через дефіс, заборонені — з прикладів «не …».
use transly_core::hyphen::hyphen_points;

fn bare(s: &str) -> String {
    s.chars().filter(|c| *c != '\u{301}').collect()
}

/// Позиції (у літерах) дефісів у записі «ака-де-мія».
fn cuts(dashed: &str) -> Vec<usize> {
    let mut out = Vec::new();
    let mut n = 0;
    for c in bare(dashed).chars() {
        if c == '-' {
            out.push(n);
        } else {
            n += 1;
        }
    }
    out
}

fn word(dashed: &str) -> String {
    bare(dashed).replace('-', "")
}

/// Правило допускає кілька варіантів: програма має запропонувати хоча б один із `allowed` повністю (усі його розриви) і жодного розриву,
/// якого немає в жодному з дозволених варіантів, але є в `forbidden`.
fn check(allowed: &[&str], forbidden: &[&str]) {
    let w = word(allowed[0]);
    let points = hyphen_points(&w, 2, 2);
    for a in allowed {
        assert_eq!(word(a), w);
    }
    assert!(allowed.iter().any(|a| cuts(a).iter().all(|p| points.contains(p))), "{w}: жоден із дозволених розривів {allowed:?} програма не дає повністю (є {points:?})");
    let good: Vec<usize> = allowed.iter().flat_map(|a| cuts(a)).collect();
    for f in forbidden {
        assert_eq!(word(f), w, "{f}");
        for p in cuts(f) {
            if !good.contains(&p) {
                assert!(!points.contains(&p), "{w}: розрив «{f}» заборонений правилом, а програма його дозволяє (є {points:?})");
            }
        }
    }
}

#[test]
fn rule_1_words_are_split_by_syllables() {
    for w in ["гай-ка", "зо-шит", "книж-ка", "ко-ло-дязь", "паль-ці", "са-дів-ник", "Хар-ків"] {
        check(&[w], &[]);
    }
}

#[test]
fn rule_2_1_one_letter_is_not_left_or_carried_over() {
    check(&["ака-де-мія"], &["а-кадемія"]);
    check(&["Ма-рія"], &["Марі-я"]);
    check(&["олі-вець"], &["о-лівець"]);
    for w in ["або", "моя", "око", "шия"] {
        assert!(hyphen_points(w, 2, 2).is_empty(), "двоскладове слово {w} не ділиться: {:?}", hyphen_points(w, 2, 2));
    }
}

#[test]
fn rule_2_2_dzh_and_dz_are_one_sound_unless_the_d_is_a_prefix() {
    check(&["ґу-дзик"], &["ґуд-зик"]);
    check(&["хо-джу"], &["ход-жу"]);
    check(&["над-зви-чай-ний"], &["на-дзви-чай-ний"]);
    check(&["під-жив-ля-ти"], &["пі-джив-ля-ти"]);
}

#[test]
fn rule_2_3_yo_and_yo_soft_stay_together() {
    check(&["па-йок"], &["пай-ок"]);
    check(&["сльо-за"], &["сль-оза"]);
}

#[test]
fn rule_2_4_apostrophe_soft_sign_and_y_stay_with_the_previous_letter() {
    check(&["бур’-ян"], &["бур-’ян"]);
    check(&["Лук’-ян"], &["Лук-’ян"]);
    check(&["кіль-це"], &["кіл-ьце"]);
    check(&["низь-ко", "ни-зько"], &["низ-ько"]);
    check(&["бай-ка"], &["ба-йка"]);
    check(&["стій-кий"], &["сті-йкий"]);
}

#[test]
fn rule_2_5_a_vowel_root_is_free_but_a_consonant_root_is_not_torn_from_its_prefix() {
    check(&["ро-зорати", "роз-орати", "розо-рати"], &[]);
    check(&["бе-зупинно", "без-упинно", "безу-пинно"], &[]);
    check(&["до-зрівати"], &["доз-рівати"]);
    check(&["ви-правдання"], &["вип-равдання"]);
}

#[test]
fn rule_2_6_doubled_consonants_split_between_the_letters_and_nouns_may_do_both() {
    check(&["закон-ний"], &["зако-нний"]);
    check(&["розріс-ся"], &["розрі-сся"]);
    check(&["знан-ня", "зна-ння"], &[]);
    check(&["жит-тя", "жи-ття"], &[]);
}

#[test]
fn rule_2_7_one_syllable_prefixes_before_consonants_stay_whole() {
    check(&["без-мір-ний"], &["бе-змірний"]);
    check(&["над-мір-ний"], &["на-дмірний"]);
    check(&["най-біль-ший"], &["на-йбільший"]);
    check(&["пе-ре-пра-цю-ва-ти"], &[]);
    check(&["пе-ред-гро-здя", "пе-ред-гроз-дя"], &[]);
}

#[test]
fn rule_2_8_compound_words_do_not_leave_a_piece_of_the_second_stem() {
    check(&["бага-то-сту-пін-ча-стий", "бага-то-сту-пін-час-тий"], &["багатос-ту-пін-ча-стий"]);
    check(&["вось-ми-гран-ний"], &["восьмиг-ран-ний"]);
}

#[test]
fn rule_2_9_initial_abbreviations_are_never_torn() {
    use transly_core::wrap::{plan_wrap, WrapOptions};
    use transly_core::wrapconfig::{HyphenMode, WrapKeep};
    for w in ["АЕС", "ЛАЗ-105", "МАГАТЕ", "МАУ", "НТШ", "УАПЦ"] {
        for width in [8.0, 10.0, 12.0, 14.0] {
            let o = WrapOptions { width, measure: None, hyphen: HyphenMode::Fill, hyphen_char: "-".into(), min_left: 2, min_right: 2, keep: WrapKeep::Reflow, max_lines: 0 };
            let out = plan_wrap(&format!("слово слово {w} вирішило щось таке"), &o).text;
            assert!(out.split('\n').any(|l| l.contains(w)), "{w} розірвано при ширині {width}: {out:?}");
        }
    }
}

#[test]
fn rule_3_the_rest_is_free_by_syllables_including_suffixes() {
    check(&["Дні-про", "Дніп-ро"], &[]);
    check(&["Оле-ксандра", "Олек-сандра"], &[]);
    check(&["се-стра", "сест-ра"], &[]);
    check(&["бли-зький", "близь-кий"], &[]);
    check(&["видавни-цтво", "видавниц-тво", "видавницт-во"], &[]);
    check(&["гали-цький", "галиць-кий"], &[]);
    check(&["україн-ський", "українсь-кий"], &[]);
    check(&["убо-зтво", "убоз-тво", "убозт-во"], &[]);
    check(&["суспіль-ство", "суспільс-тво", "суспільст-во"], &[]);
}
