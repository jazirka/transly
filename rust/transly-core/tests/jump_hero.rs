//! Вибір героя для тестового запуску: плагін старту (зі сцени й з бази) перебудовує групу після `setupNewGame`.
//! Поведінку перевірено в Node на заглушках двигуна; без `node` лишається перевірка тексту.
use transly_core::jump::{db_jump_target, jump_plugin_db, with_hero, GenderSwitches, Hero};

const STUB: &str = r#"
var G = { party: [1, 2, 3], log: [] };
var $dataActors = [null, {}, {}, {}, {}];
var $gameParty = {
  members: function () { return G.party.map(function (id) { return { actorId: function () { return id; } }; }); },
  removeActor: function (id) { G.party = G.party.filter(function (x) { return x !== id; }); },
  addActor: function (id) { if (G.party.indexOf(id) < 0) G.party.push(id); }
};
var $gamePlayer = { refresh: function () { G.refreshed = true; } };
var $gameSwitches = { v: {}, setValue: function (id, on) { this.v[id] = on; } };
var DataManager = { setupNewGame: function () { G.party = [1, 2, 3]; } };
function Scene_Boot() {} Scene_Boot.prototype.start = function () {};
function Scene_Map() {} Scene_Map.prototype.start = function () {};
function Scene_Battle() {} Scene_Battle.prototype.start = function () {};
var $dataSystem = {}; var $dataItems = [], $dataWeapons = [], $dataArmors = [], $dataSkills = [], $dataEnemies = [], $dataStates = [], $dataTroops = [];
var SceneManager = { goto: function () {}, push: function () {} };
var BattleManager = {};
"#;

fn plugin(hero: Hero, gender: Option<GenderSwitches>) -> String {
    let target = db_jump_target("Items.json", "[1].name").unwrap();
    with_hero(&jump_plugin_db(&target), hero, gender)
}

#[test]
fn the_hero_block_is_added_once_and_the_rest_of_the_plugin_is_kept() {
    let target = db_jump_target("Items.json", "[1].name").unwrap();
    let plain = jump_plugin_db(&target);
    let with = with_hero(&plain, Hero { actor: 4, solo: false }, None);
    assert!(with.contains("var HERO = { actor: 4, solo: false };"));
    assert_eq!(with.matches("var HERO").count(), 1);
    assert!(with.len() > plain.len());
    assert!(with.contains("Transly: opens the game on the item menu"), "решта плагіна на місці");
}

fn run(hero: Hero, gender: Option<GenderSwitches>) -> Option<String> {
    let dir = std::env::temp_dir().join(format!("transly-hero-{}-{}", std::process::id(), hero.actor * 4 + u64::from(hero.solo) + 2 * u64::from(gender.is_some_and(|g| g.is_female))));
    std::fs::create_dir_all(&dir).ok()?;
    let file = dir.join("t.js");
    let test = format!(
        "{STUB}\n{}\nDataManager.setupNewGame();\nconsole.log(JSON.stringify({{ party: G.party, refreshed: !!G.refreshed, sw: $gameSwitches.v }}));",
        plugin(hero, gender)
    );
    std::fs::write(&file, test).ok()?;
    let out = std::process::Command::new("node").arg(&file).output().ok()?;
    let _ = std::fs::remove_dir_all(&dir);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    Some(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

#[test]
fn the_chosen_hero_leads_the_party_in_the_engine() {
    // «веде групу»: він перший, решта лишається в тому ж порядку
    let Some(lead) = run(Hero { actor: 3, solo: false }, None) else { return };
    assert_eq!(lead, r#"{"party":[3,1,2],"refreshed":true,"sw":{}}"#);
    // «лише він»
    assert_eq!(run(Hero { actor: 2, solo: true }, None).unwrap(), r#"{"party":[2],"refreshed":true,"sw":{}}"#);
    // героя, якого вже немає в групі, додано першим
    assert_eq!(run(Hero { actor: 4, solo: false }, None).unwrap(), r#"{"party":[4,1,2,3],"refreshed":true,"sw":{}}"#);
    // героя, якого в базі нема, не чіпає групу
    assert_eq!(run(Hero { actor: 9, solo: true }, None).unwrap(), r#"{"party":[1,2,3],"refreshed":false,"sw":{}}"#);
}

#[test]
fn the_gender_switch_of_the_hero_is_turned_on_like_after_the_hero_choice_screen() {
    let sw = |female| Some(GenderSwitches { male: 239, female: 240, is_female: female });
    let Some(male) = run(Hero { actor: 3, solo: true }, sw(false)) else { return };
    assert_eq!(male, r#"{"party":[3],"refreshed":true,"sw":{"239":true,"240":false}}"#);
    assert_eq!(run(Hero { actor: 2, solo: false }, sw(true)).unwrap(), r#"{"party":[2,1,3],"refreshed":true,"sw":{"239":false,"240":true}}"#);
}
