//! Тестовий плагін для рядків бази (лише Rust-версія): ключі рядків розпізнаються, а сам плагін перевіряється в Node на заглушках двигуна RPG Maker
//! (меню предметів, меню навичок, бій зі змушеною навичкою, стан). Без `node` JS-частину пропущено.
use transly_core::jump::{db_jump_target, jump_plugin_db};

#[test]
fn rows_of_the_database_are_mapped_to_a_place_in_the_game() {
    let t = |f: &str, k: &str| db_jump_target(f, k).map(|d| (d.kind, d.file, d.id, d.field));
    assert_eq!(t("Items.json", "[3].description"), Some(("menu", "Items", 3, "description".into())));
    assert_eq!(t("Weapons.json", "[1].name"), Some(("menu", "Weapons", 1, "name".into())));
    assert_eq!(t("Armors.json", "[2].description"), Some(("menu", "Armors", 2, "description".into())));
    assert_eq!(t("Skills.json", "[5].description"), Some(("menu", "Skills", 5, "description".into())));
    assert_eq!(t("Skills.json", "[5].message1"), Some(("battle", "Skills", 5, "message1".into())));
    assert_eq!(t("Enemies.json", "[7].name"), Some(("battle", "Enemies", 7, "name".into())));
    assert_eq!(t("States.json", "[2].message3"), Some(("battle", "States", 2, "message3".into())));
    assert_eq!(t("Actors.json", "[1].name"), None, "імена героїв окремого екрана не мають");
    assert_eq!(t("Items.json", "[0].name"), None);
    assert_eq!(t("Items.json", "events[1].pages[0].list[2]"), None);
}

const STUBS: &str = r#"
var out = [], fails = [];
function check(c, m) { if (!c) fails.push(m); }
function Scene_Boot() {} Scene_Boot.prototype.start = function () {};
function Scene_Map() {} Scene_Map.prototype.start = function () {};
function mkWin(data) { return { _data: data || [], sel: -1, select: function (i) { this.sel = i; }, findSymbol: function (s) { return ['item', 'weapon', 'armor', 'keyItem'].indexOf(s); }, findExt: function (e) { return [1, 2].indexOf(e); } }; }
function Scene_Item() { this._categoryWindow = mkWin(); this._itemWindow = mkWin(); }
Scene_Item.prototype.update = function () {};
Scene_Item.prototype.onCategoryOk = function () { this.okCalled = true; this._itemWindow._data = G.bag.slice(); };
function Scene_Skill() { this._skillTypeWindow = mkWin(); this._itemWindow = mkWin(); }
Scene_Skill.prototype.update = function () {};
Scene_Skill.prototype.commandSkill = function () { this.cmd = true; this._itemWindow._data = G.skills.slice(); };
function Scene_Battle() { this._logWindow = { affected: null, displayAffectedStatus: function (h) { this.affected = h; } }; }
Scene_Battle.prototype.start = function () {};
var SceneManager = { cur: null, pushed: [], goto: function (c) { this.cur = c; }, push: function (c) { this.pushed.push(c); } };
var G = { bag: [], skills: [], forced: null, setup: null, states: [], menuActor: null };
var hero = { learned: [], learnSkill: function (id) { this.learned.push(id); G.skills.push($dataSkills[id]); }, forceAction: function (id, t) { this.fa = [id, t]; }, addState: function (id) { G.states.push(id); } };
var DataManager = { setupNewGame: function () { G.bag = []; G.skills = []; } };
var $gameParty = { members: function () { return [hero]; }, addActor: function () {}, gainItem: function (r) { G.bag.push(r); }, setMenuActor: function (a) { G.menuActor = a; } };
var $gamePlayer = { reserveTransfer: function () {} };
var $gameMessage = { add: function (m) { out.push('MSG ' + m); } };
var BattleManager = { setup: function (t) { G.setup = t; }, onEncounter: function () {}, forceAction: function (h) { G.forced = h; } };
var $dataSystem = { startMapId: 1, startX: 1, startY: 1 };
var $dataActors = [null, {}];
var $dataItems = [null, { id: 1, itypeId: 1 }, { id: 2, itypeId: 2 }];
var $dataWeapons = [null, { id: 1 }], $dataArmors = [null, { id: 1 }];
var $dataSkills = [null, { id: 1, stypeId: 1 }, { id: 2, stypeId: 2 }];
var $dataEnemies = [null, { id: 1 }, { id: 2 }], $dataStates = [null, { id: 1 }];
var $dataTroops = [null, { members: [{ enemyId: 1 }] }, { members: [{ enemyId: 2 }] }];
function run(frames, scene) { for (var i = 0; i < frames; i++) scene.update(); }
"#;

fn node() -> Option<String> {
    std::process::Command::new("node").arg("--version").output().ok().filter(|o| o.status.success()).map(|_| "node".to_string())
}

fn run_node(target: &transly_core::jump::DbTarget, driver: &str) -> String {
    let dir = std::env::temp_dir().join(format!("transly-jumpdb-{}-{}", std::process::id(), target.file));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join(format!("{}-{}.js", target.file, target.field));
    let plugin = jump_plugin_db(target);
    std::fs::write(&file, format!("{STUBS}\n{plugin}\nScene_Boot.prototype.start.call({{}});\nvar map = new Scene_Map(); Scene_Map.prototype.start.call(map);\n{driver}\nconsole.log(fails.length ? 'FAIL ' + fails.join(' | ') : 'OK ' + out.join(' '));\n")).unwrap();
    let o = std::process::Command::new("node").arg(&file).output().unwrap();
    let _ = std::fs::remove_dir_all(&dir);
    format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr))
}

#[test]
fn the_database_plugin_opens_the_item_menu_the_skill_menu_and_battles() {
    if node().is_none() {
        eprintln!("node не знайдено: JS-частину пропущено");
        return;
    }
    let ok = |s: String| assert!(s.starts_with("OK"), "{s}");
    // предмет: опис стоїть у верхньому вікні, коли предмет вибрано в меню предметів
    let t = db_jump_target("Items.json", "[2].description").unwrap();
    ok(run_node(&t, "check(SceneManager.pushed[0] === Scene_Item, 'меню предметів'); var s = new Scene_Item(); run(8, s); check(G.bag[0] === $dataItems[2], 'предмет у сумці'); check(s._categoryWindow.sel === 3, 'категорія «ключові»'); check(s.okCalled, 'категорію підтверджено'); check(s._itemWindow.sel === 0, 'предмет вибрано');"));
    // зброя
    let t = db_jump_target("Weapons.json", "[1].name").unwrap();
    ok(run_node(&t, "var s = new Scene_Item(); run(8, s); check(s._categoryWindow.sel === 1, 'категорія «зброя»'); check(s._itemWindow.sel === 0, 'зброю вибрано');"));
    // навичка в меню
    let t = db_jump_target("Skills.json", "[2].description").unwrap();
    ok(run_node(&t, "check(SceneManager.pushed[0] === Scene_Skill, 'меню навичок'); var s = new Scene_Skill(); run(8, s); check(hero.learned[0] === 2, 'навичку вивчено'); check(s._skillTypeWindow.sel === 1, 'тип навички'); check(s.cmd, 'до списку навичок'); check(s._itemWindow.sel === 0, 'навичку вибрано');"));
    // повідомлення навички: бій, персонаж застосовує навичку одразу
    let t = db_jump_target("Skills.json", "[1].message1").unwrap();
    ok(run_node(&t, "check(SceneManager.pushed[0] === Scene_Battle, 'бій'); var b = new Scene_Battle(); Scene_Battle.prototype.start.call(b); check(hero.fa && hero.fa[0] === 1, 'навичку змушено'); check(G.forced === hero, 'дію передано бою');"));
    // ворог: бій із загоном, у якому він є
    let t = db_jump_target("Enemies.json", "[2].name").unwrap();
    ok(run_node(&t, "check(G.setup === 2, 'загін із ворогом 2'); check(SceneManager.pushed[0] === Scene_Battle, 'бій');"));
    // стан: на персонажа вішається стан і показується повідомлення
    let t = db_jump_target("States.json", "[1].message1").unwrap();
    ok(run_node(&t, "var b = new Scene_Battle(); Scene_Battle.prototype.start.call(b); check(G.states[0] === 1, 'стан додано'); check(b._logWindow.affected === hero, 'повідомлення показано');"));
}
