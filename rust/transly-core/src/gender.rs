//! Форми за родом героя: плагін гри (на кшталт TerminaGender) показує першу форму чоловікові, другу — жінці.
//!
//! Синтаксис: `\SEX[маю|мала]` (фрагмент із пробілами; усередині можуть бути керівні коди, але не інший `\SEX`) і окреме слово
//! `пішов|пішла` (розділові знаки поруч лишаються: `«пішов|пішла,»`). Порожня форма означає «нічого» (`сам|`).
//! `\|` — це пауза гри, а не роздільник форм.

/// Текст для героя заданого роду: усі форми роду замінено на одну з двох.
pub fn resolve(text: &str, female: bool) -> String {
    let t = resolve_blocks(text, female);
    resolve_words(&t, female)
}

/// Чи є в тексті хоч одна форма за родом.
pub fn has_forms(text: &str) -> bool {
    resolve(text, false) != resolve(text, true)
}

/// Позиція першого `|`, який не є частиною `\|`.
fn split_at_bar(s: &str) -> Option<usize> {
    let b = s.as_bytes();
    (0..b.len()).find(|&i| b[i] == b'|' && (i == 0 || b[i - 1] != b'\\'))
}

fn pick(a: &str, b: &str, female: bool) -> String {
    (if female { b } else { a }).to_string()
}

/// `\SEX[…|…]` з урахуванням дужок у вкладених кодах (`\C[2]`).
fn resolve_blocks(text: &str, female: bool) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(p) = find_ci(rest, "\\sex[") {
        out.push_str(&rest[..p]);
        let body_start = p + 5;
        let b = rest.as_bytes();
        let (mut depth, mut end) = (1usize, None);
        for (i, &c) in b.iter().enumerate().skip(body_start) {
            match c {
                b'[' => depth += 1,
                b']' => {
                    depth -= 1;
                    if depth == 0 {
                        end = Some(i);
                        break;
                    }
                }
                _ => {}
            }
        }
        let Some(e) = end else {
            out.push_str(&rest[p..]);
            return out;
        };
        let body = &rest[body_start..e];
        match split_at_bar(body) {
            Some(i) => out.push_str(&pick(&body[..i], &body[i + 1..], female)),
            None => out.push_str(body),
        }
        rest = &rest[e + 1..];
    }
    out.push_str(rest);
    out
}

/// Позиція підрядка без урахування регістру (ASCII).
fn find_ci(hay: &str, needle: &str) -> Option<usize> {
    let (h, n) = (hay.as_bytes(), needle.as_bytes());
    if n.is_empty() || h.len() < n.len() {
        return None;
    }
    (0..=h.len() - n.len()).find(|&i| h[i..i + n.len()].eq_ignore_ascii_case(n))
}

/// Окремі слова `чол|жін` (без пробілів); розділові знаки на краях лишаються при обох формах.
fn resolve_words(text: &str, female: bool) -> String {
    let mut out = String::with_capacity(text.len());
    let mut tok = String::new();
    let flush = |tok: &mut String, out: &mut String| {
        if tok.is_empty() {
            return;
        }
        match split_at_bar(tok) {
            Some(i) => {
                let (l, r) = (&tok[..i], &tok[i + 1..]);
                // початок слова (лапки, дужки) належить обом формам, кінець (крапка, кома) — теж
                let lead: String = l.chars().take_while(|c| !c.is_alphanumeric()).collect();
                let l_word = &l[lead.len()..];
                let tail: String = r.chars().rev().take_while(|c| !c.is_alphanumeric()).collect::<Vec<_>>().into_iter().rev().collect();
                let r_word = &r[..r.len() - tail.len()];
                out.push_str(&lead);
                out.push_str(&pick(l_word, r_word, female));
                out.push_str(&tail);
            }
            None => out.push_str(tok),
        }
        tok.clear();
    };
    for c in text.chars() {
        if c.is_whitespace() {
            flush(&mut tok, &mut out);
            out.push(c);
        } else {
            tok.push(c);
        }
    }
    flush(&mut tok, &mut out);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_word_takes_the_form_of_the_hero() {
        assert_eq!(resolve("Я пішов|пішла додому.", false), "Я пішов додому.");
        assert_eq!(resolve("Я пішов|пішла додому.", true), "Я пішла додому.");
    }

    #[test]
    fn punctuation_next_to_the_word_stays_for_both_forms() {
        assert_eq!(resolve("Він «пішов|пішла», потім.", false), "Він «пішов», потім.");
        assert_eq!(resolve("Він пішов|пішла,", true), "Він пішла,");
    }

    #[test]
    fn a_fragment_with_spaces_is_a_block() {
        assert_eq!(resolve("Що я \\SEX[маю|мала] робити?", false), "Що я маю робити?");
        assert_eq!(resolve("Що я \\SEX[маю|мала] робити?", true), "Що я мала робити?");
        assert_eq!(resolve("\\SEX[Я прийшов сам.|Я прийшла сама.]", true), "Я прийшла сама.");
    }

    #[test]
    fn an_empty_form_means_nothing() {
        assert_eq!(resolve("Я сам| прийшов.", false), "Я сам прийшов.");
        assert_eq!(resolve("Я сам| прийшов.", true), "Я  прийшов.");
        assert_eq!(resolve("a \\SEX[|ж] b", false), "a  b");
    }

    #[test]
    fn nested_control_codes_with_brackets_are_kept() {
        assert_eq!(resolve("\\SEX[\\C[2]Він\\C[0]|\\C[2]Вона\\C[0]] іде", true), "\\C[2]Вона\\C[0] іде");
        assert_eq!(resolve("\\sex[ч|ж]", true), "ж");
    }

    #[test]
    fn the_pause_code_is_not_a_separator() {
        assert_eq!(resolve("Стій\\|\\. гей", true), "Стій\\|\\. гей");
        assert!(!has_forms("Стій\\|\\. гей"));
        assert!(has_forms("пішов|пішла"));
    }

    #[test]
    fn a_block_without_a_separator_keeps_its_body() {
        assert_eq!(resolve("\\SEX[одна форма]", true), "одна форма");
    }
}
