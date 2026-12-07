//! Довіра до перекладу зі слів (лише Rust-версія): слабка ланка рядка визначає відсоток.
use indexmap::IndexMap;
use transly_core::autofill::{words_trust, Learned};

fn learned(pairs: &[(&str, usize)]) -> Learned {
    Learned { dict: IndexMap::new(), ambiguous: IndexMap::new(), support: pairs.iter().map(|(w, n)| (w.to_string(), *n)).collect() }
}

#[test]
fn the_weakest_word_sets_the_trust() {
    let l = learned(&[("steel", 5), ("sword", 2), ("fire", 99)]);
    assert_eq!(words_trust("Steel sword", &l), 69, "sword тримається на двох рядках: 53 + 16");
    assert_eq!(words_trust("Fire", &l), 85, "запис глосарія: стеля 85");
    assert_eq!(words_trust("Steel", &l), 85);
}

#[test]
fn an_unknown_source_gets_the_floor() {
    assert_eq!(words_trust("???", &learned(&[])), 60);
}
