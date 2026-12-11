//! Продовження опису в примітці предмета (лише Rust-версія): гра з плагіном дописує до опису рядки примітки до першого тегу.
//! Дані з файлу «Fear & Hunger 2: Termina» (Items.json).
use serde_json::json;
use transly_core::model::{Entry, GameFile, Status, Translations};
use transly_core::rpgmaker::{apply_rpgmaker, extract_rpgmaker, note_lead, replace_note_lead, ExtractOptions};

fn items() -> GameFile {
    let j = json!([
        null,
        {"id": 1, "description": "The first chapter of an old fairytale used to scare children from\nwandering off on their own. This particular copy seems faithful to the", "name": "The Tale of the Pocketcat Ch. 1", "note": "\noriginal, unlike the modern watered down versions of the story.\n\n\n\n\n\n\n<Picture: icon_blank_book>"},
        {"id": 2, "description": "A regular 8mm film reel. The label has writing: \"Slow Exposure/ \nSubject 17\". Someone has written the following on top of the label:", "name": "Film reel", "note": "\n\"What does fast exposure look like?\"\n\n\n\n\n\n\n<Picture: icon_film_reel>\n<Menu Category: Items>"},
        {"id": 3, "description": "Schematics for custom foods.", "name": "Recipes", "note": "\n\n\n\n\n\n<Item Recipe: 348>\n<Item Recipe: 349>"},
        {"id": 4, "description": "A mixture of roots.", "name": "Mixed herbs", "note": "\n\n\n\n\n<Synthesis Ingredients>\nitem 369\n</Synthesis Ingredients>\n<Picture: x>"},
        {"id": 5, "description": "", "name": "", "note": ""}
    ]);
    GameFile { name: "Items.json".into(), json: j, text: None }
}

#[test]
fn the_start_of_a_note_before_the_first_tag_is_the_continuation_of_the_description() {
    assert_eq!(note_lead("\n\"What?\"\n\n\n<Picture: x>").map(|(a, b)| &"\n\"What?\"\n\n\n<Picture: x>"[a..b]), Some("\"What?\""));
    assert_eq!(note_lead("\n\n\n<Picture: x>"), None);
    assert_eq!(note_lead(""), None);
    assert_eq!(note_lead("Just a developer's remark"), Some((0, 25)), "без тегів уся примітка");
    // два рядки продовження зберігають розрив
    let n = "\nline one\nline two\n\n<Tag>";
    let (a, b) = note_lead(n).unwrap();
    assert_eq!(&n[a..b], "line one\nline two");
}

#[test]
fn the_continuation_is_extracted_only_when_asked_and_written_back_without_touching_the_tags() {
    let g = items();
    let off = extract_rpgmaker(&g, &ExtractOptions::default());
    assert!(off.iter().all(|u| !u.key.ends_with(".note")), "за замовчуванням примітки не чіпаємо");
    let on = extract_rpgmaker(&g, &ExtractOptions { note_descriptions: true, ..Default::default() });
    let notes: Vec<(&str, &str)> = on.iter().filter(|u| u.key.ends_with(".note")).map(|u| (u.key.as_str(), u.source.as_str())).collect();
    assert_eq!(notes, vec![("[1].note", "original, unlike the modern watered down versions of the story."), ("[2].note", "\"What does fast exposure look like?\"")]);
    // переклад повертається в примітку, теги й порожні рядки лишаються
    let mut tr = Translations::new();
    let mut e = Entry::blank();
    e.target = "«Що таке швидка експозиція?»".into();
    e.status = Status::Draft;
    tr.insert("[2].note".into(), e);
    let out = apply_rpgmaker(&g, &tr);
    assert_eq!(out[2]["note"], "\n«Що таке швидка експозиція?»\n\n\n\n\n\n\n<Picture: icon_film_reel>\n<Menu Category: Items>");
    assert_eq!(out[1]["note"], g.json[1]["note"], "без перекладу примітка не змінюється");
    assert_eq!(replace_note_lead("\n\nold\n<T>", "нове").as_deref(), Some("\n\nнове\n<T>"));
}
