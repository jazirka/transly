//! Вади переносу, які власник інакше знаходить у грі «наяву»: перевіряються на тисячах згенерованих абзаців.
//! Закони: нічого не губиться; коди й `\SEX[…]` цілі; рядок не ширший за вікно (крім слова, яке не розірвати);
//! у режимі «заповнювати» в кінці рядка не лишається місця, куди влізла б хоч найкоротша частина наступного слова.
use transly_core::hyphen::hyphen_points;
use transly_core::wrap::{plan_wrap, unwrap, WrapOptions};
use transly_core::wrapconfig::HyphenMode;

const WORDS: &[&str] = &[
    "спроможешся", "безнадійний", "абсолютно", "придатний", "здогадайся", "кожному", "складати", "кубики", "обов'язково", "підприємство",
    "передбачуваний", "розмовляти", "українською", "мовою", "будь-який", "щось", "ти", "і", "у", "не", "сам", "так", "ясна", "річ", "хлопче",
    "мандрівник", "пʼятниця", "сьогодні", "найменший", "неймовірно", "втомлений", "повертайся", "завтра", "обережно", "безпечний",
];
const LEAD: &[&str] = &["", "", "", "«", "(", "„", "\""];
const TRAIL: &[&str] = &["", "", "", ",", ".", "!", "?", "…", "»", ")", "?!", ".»", ";", ":"];

struct Lcg(u64);
impl Lcg {
    fn next(&mut self, n: usize) -> usize {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        ((self.0 >> 33) as usize) % n
    }
}

fn paragraph(r: &mut Lcg, forms: bool) -> String {
    let n = 6 + r.next(16);
    let mut out: Vec<String> = Vec::new();
    for i in 0..n {
        let w = WORDS[r.next(WORDS.len())];
        let mut t = format!("{}{}{}", LEAD[r.next(LEAD.len())], w, TRAIL[r.next(TRAIL.len())]);
        if i == 3 && r.next(2) == 0 {
            out.push("—".into());
        }
        if forms && i == 4 {
            t = "\\SEX[повинен|повинна]".into();
        }
        out.push(t);
    }
    out.join(" ")
}

fn skeleton(s: &str) -> String {
    s.chars().filter(|c| !c.is_whitespace() && *c != '-').collect()
}

#[test]
fn wrapping_never_loses_text_and_fills_the_line() {
    let mut r = Lcg(7);
    let mut checked = 0usize;
    for round in 0..4000 {
        let forms = round % 5 == 0;
        let text = paragraph(&mut r, forms);
        let width = (22 + r.next(50)) as f64;
        for hyphen in [HyphenMode::Needed, HyphenMode::Fill] {
            let res = plan_wrap(&text, &WrapOptions { width, hyphen, ..Default::default() });
            let flat = skeleton(&unwrap(&res.text));
            assert_eq!(flat, skeleton(&text), "текст змінився\nвхід: {text}\nвихід: {}", res.text);
            if forms {
                assert!(res.text.contains("\\SEX[повинен|повинна]"), "форму за родом розірвано: {}", res.text);
            }
            let lines: Vec<&str> = res.text.split('\n').collect();
            for (i, l) in lines.iter().enumerate() {
                let len = l.replace("\\SEX[повинен|повинна]", "повинна").chars().count() as f64;
                let unbreakable = !l.contains(' ');
                assert!(len <= width || unbreakable || forms, "рядок {i} ширший за вікно {width}: «{l}»\n{}", res.text);
            }
            if hyphen == HyphenMode::Fill && !forms {
                for w in lines.windows(2) {
                    let (cur, next) = (w[0], w[1]);
                    if cur.ends_with('-') || cur.is_empty() {
                        continue;
                    }
                    let Some(word) = next.split(' ').next() else { continue };
                    let core: String = word.trim_matches(|c: char| !c.is_alphanumeric() && c != '\'' && c != 'ʼ' && c != '-').to_string();
                    if core.contains('-') || core.is_empty() {
                        continue;
                    }
                    let Some(&p) = hyphen_points(&core, 2, 2).first() else { continue };
                    let lead = word.chars().take_while(|c| !c.is_alphanumeric()).count();
                    let head = lead + p + 1; // початок слова + дефіс
                    let room = width - cur.chars().count() as f64 - 1.0;
                    assert!(room < head as f64, "у рядку лишилось місце ({room}) для «{}-», але слово «{word}» перенесено цілим\n{}", word.chars().take(lead + p).collect::<String>(), res.text);
                }
            }
            checked += 1;
        }
    }
    assert!(checked >= 8000);
}
