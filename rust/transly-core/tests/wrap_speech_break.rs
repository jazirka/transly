//! Репліка після розповіді лишається на новому рядку: навмисний розрив перед лапками чи тире не склеюється з попереднім рядком,
//! а звичайний розрив посеред речення, як і раніше, — лише перенос під вікно.
use transly_core::wrap::{plan_wrap, WrapOptions};
use transly_core::wrapconfig::HyphenMode;

fn wrap(text: &str, width: f64) -> String {
    plan_wrap(text, &WrapOptions { width, hyphen: HyphenMode::Needed, ..Default::default() }).text
}

#[test]
fn a_quote_after_narration_starts_a_new_line() {
    let t = "У вашій свідомості лунає голос відтятої голови чародія...\n\\c[7]«Бачиш. От собі й маєш за непослух. Ти заслуговуєш на це, СЛИМАЧЕ!»\\c[0]";
    for width in [40.0, 50.0, 60.0, 80.0, 120.0] {
        let out = wrap(t, width);
        let first = out.lines().next().unwrap();
        assert!(!first.contains("\\c[7]") && !first.contains('«'), "репліку доточено до розповіді (ширина {width}): {out}");
        assert!(out.lines().any(|l| l.starts_with("\\c[7]«")), "репліка не з початку рядка (ширина {width}): {out}");
    }
}

#[test]
fn the_dash_of_a_reply_and_an_english_quote_work_the_same() {
    let out = wrap("Він озирнувся.\n— Хто тут?", 80.0);
    assert_eq!(out, "Він озирнувся.\n— Хто тут?");
    let out = wrap("You hear voices echoing from the beheaded wizard...\n\\c[7]\"See. This is what you get.\"\\c[0]", 100.0);
    assert_eq!(out, "You hear voices echoing from the beheaded wizard...\n\\c[7]\"See. This is what you get.\"\\c[0]");
}

#[test]
fn an_ordinary_line_break_inside_a_sentence_is_still_just_a_wrap() {
    // розрив без кінця речення й без репліки далі: склеюється й переноситься заново
    let out = wrap("Це довге речення, яке\nпереніс хтось уручну і ще трохи тексту", 80.0);
    assert_eq!(out, "Це довге речення, яке переніс хтось уручну і ще трохи тексту");
    // колір слова на початку рядка — не репліка
    let out = wrap("Він узяв\n\\c[2]меч\\c[0] і пішов.", 80.0);
    assert_eq!(out, "Він узяв \\c[2]меч\\c[0] і пішов.");
    // крапка, але далі не репліка
    let out = wrap("Вітаю.\nТи прийшов.", 80.0);
    assert_eq!(out, "Вітаю. Ти прийшов.");
}

#[test]
fn the_break_between_narration_and_reply_is_taken_from_the_original() {
    use transly_core::wrap::mirror_speech_breaks;
    let src = "You hear voices from the wizard...\n\\c[7]\"See. This is what you get.\"\\c[0]";
    // у перекладі все в одному рядку: розрив ставиться перед репліною
    let one = "Ви чуєте голоси чародія... \\c[7]«Бачиш. Ось що ти отримуєш.»\\c[0]";
    assert_eq!(mirror_speech_breaks(src, one), "Ви чуєте голоси чародія...\n\\c[7]«Бачиш. Ось що ти отримуєш.»\\c[0]");
    // розрив перекладача вже є: нічого не додається
    let two = "Ви чуєте голоси чародія...\n\\c[7]«Бачиш. Ось що ти отримуєш.»\\c[0]";
    assert_eq!(mirror_speech_breaks(src, two), two);
    // в оригіналі розриву нема: переклад не чіпається
    assert_eq!(mirror_speech_breaks("Hello. \"Hi\"", "Привіт. «Привіт»"), "Привіт. «Привіт»");
    // в перекладі нема де поставити розрив (немає репліки): без змін
    assert_eq!(mirror_speech_breaks(src, "Ви чуєте голоси чародія і все."), "Ви чуєте голоси чародія і все.");
}

#[test]
fn a_word_split_by_an_old_wrap_hyphen_is_healed_even_when_manual_breaks_are_kept() {
    use transly_core::wrapconfig::WrapKeep;
    let manual = "Ґуль роззирається довкола з роззявленим ротом, як завжди,\nнічогі-\nсінько не второпаючи.";
    for hyphen in [HyphenMode::Off, HyphenMode::Needed, HyphenMode::Fill] {
        let r = plan_wrap(manual, &WrapOptions { width: 60.0, hyphen, keep: WrapKeep::Long, ..Default::default() });
        assert_eq!(r.text, "Ґуль роззирається довкола з роззявленим ротом, як завжди,\nнічогісінько не второпаючи.", "{hyphen:?}");
    }
    // навмисні розриви перекладача, де слова не розірвано, лишаються
    let kept = "Перший рядок.\nДругий рядок.";
    assert_eq!(plan_wrap(kept, &WrapOptions { width: 60.0, keep: WrapKeep::Long, ..Default::default() }).text, kept);
}

#[test]
fn a_stale_break_in_the_middle_of_a_phrase_is_healed_but_lists_and_clause_ends_stay() {
    use transly_core::wrapconfig::WrapKeep;
    let o = |w: f64| WrapOptions { width: w, keep: WrapKeep::Long, ..Default::default() };
    // «котрі не↵личить»: розрив без розділового знака перед малою літерою, слово вміщається — склеюється
    let stale = "Скелет помітно тремтить і постійно чухається. Навіть у тих місцях,\nкотрі не\nличить чесати прилюдно...»";
    assert_eq!(plan_wrap(stale, &o(70.0)).text, "Скелет помітно тремтить і постійно чухається. Навіть у тих місцях,\nкотрі не личить чесати прилюдно...»");
    // розрив після коми чи крапки лишається навмисним
    let kept = "Перший рядок,\nдругий рядок.";
    assert_eq!(plan_wrap(kept, &o(70.0)).text, kept);
    // список із великої літери не склеюється
    let list = "Меч\nЩит\nЛук";
    assert_eq!(plan_wrap(list, &o(70.0)).text, list);
    // слово не вміщається в кінці рядка — розрив лишається
    let tight = "Дуже довге слово у кінці\nпродовження";
    assert_eq!(plan_wrap(tight, &o(25.0)).text, tight);
}
