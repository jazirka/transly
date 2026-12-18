//! `jump.ts`: з якого місця гри почати, щоб побачити рядок у сцені: де гравець стоїть, яку подію запускати й що має бути ввімкнено,
//! і сам плагін-стартер для RPG Maker MV/MZ (текст плагіна збігається з TS до символу).

use crate::model::{GameFile, PageInfo};
use crate::rpgmaker::page_info;
use crate::scene::{scene_address, SceneAddress};
use serde_json::{json, Map, Number, Value};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JumpKind {
    Map,
    Common,
    Troop,
}
impl JumpKind {
    pub fn as_str(self) -> &'static str {
        match self {
            JumpKind::Map => "map",
            JumpKind::Common => "common",
            JumpKind::Troop => "troop",
        }
    }
}

/// Що потрібно тестовому плагіну, щоб запустити гру всередині однієї сцени.
#[derive(Clone, Debug, PartialEq)]
pub struct JumpTarget {
    pub kind: JumpKind,
    pub map_id: u64,
    /// Де стоїть гравець: клітинка події.
    pub x: Number,
    pub y: Number,
    pub event_index: u64,
    pub event_id: Number,
    pub page: u64,
    pub common: u64,
    /// Загін (бій), чия сторінка події виконується, для `Troop`.
    pub troop: u64,
    /// Команда, з якої почати (0 — початок сторінки події).
    pub index: u64,
    /// Слот збереження, з якого почати; 0 — нова гра.
    pub slot: u64,
    /// Що потрібно сторінці події, щоб бути активною: ставиться перед стартом, щоб сцена виглядала як у грі.
    pub setup: Option<PageInfo>,
}

/// Число так, як його друкує `JSON.stringify` у JS: ціле без `.0`.
fn js_number(f: f64) -> Number {
    if f.fract() == 0.0 && f.abs() < 1e15 {
        Number::from(f as i64)
    } else {
        Number::from_f64(f).unwrap_or_else(|| Number::from(0))
    }
}

impl JumpTarget {
    /// JSON з тим самим порядком полів, що й в TS (`setup` перший, коли він є).
    pub fn to_json(&self) -> Value {
        let mut m = Map::new();
        if let Some(s) = &self.setup {
            let mut st = Map::new();
            st.insert("switches".into(), json!(s.switches));
            if let Some(v) = &s.variable {
                st.insert("variable".into(), json!({ "id": v.id, "min": js_number(v.min) }));
            }
            if let Some(ss) = s.self_switch.as_deref().filter(|x| !x.is_empty()) {
                st.insert("selfSwitch".into(), json!(ss));
            }
            if let Some(i) = s.item.filter(|i| *i != 0) {
                st.insert("item".into(), json!(i));
            }
            if let Some(a) = s.actor.filter(|a| *a != 0) {
                st.insert("actor".into(), json!(a));
            }
            m.insert("setup".into(), Value::Object(st));
        }
        m.insert("kind".into(), json!(self.kind.as_str()));
        m.insert("mapId".into(), json!(self.map_id));
        m.insert("x".into(), Value::Number(self.x.clone()));
        m.insert("y".into(), Value::Number(self.y.clone()));
        m.insert("eventIndex".into(), json!(self.event_index));
        m.insert("eventId".into(), Value::Number(self.event_id.clone()));
        m.insert("page".into(), json!(self.page));
        m.insert("common".into(), json!(self.common));
        m.insert("troop".into(), json!(self.troop));
        m.insert("index".into(), json!(self.index));
        m.insert("slot".into(), json!(self.slot));
        Value::Object(m)
    }
}

/// З якого місця почати для рядка `key` файлу `file`. `from_line`: з самої команди, інакше з початку її сторінки. None, коли рядок не має
/// сцени, в якій гра може початися (рядки бази, інші формати). Рядок бою починає бій того загону.
pub fn jump_target(file: &str, key: &str, game: &[GameFile], from_line: bool, slot: u64) -> Option<JumpTarget> {
    let a = scene_address(file, key)?;
    let zero = || Number::from(0);
    match a {
        SceneAddress::Troop { troop, page, index } => Some(JumpTarget { kind: JumpKind::Troop, map_id: 0, x: zero(), y: zero(), event_index: 0, event_id: zero(), page, common: 0, troop, index: if from_line { index } else { 0 }, slot, setup: None }),
        SceneAddress::Common { common, index } => Some(JumpTarget { kind: JumpKind::Common, map_id: 0, x: zero(), y: zero(), event_index: 0, event_id: zero(), page: 0, common, troop: 0, index: if from_line { index } else { 0 }, slot, setup: None }),
        SceneAddress::Map { map_id, event_index, page, index } => {
            let events = game.iter().find(|f| f.name == file).and_then(|f| f.json.get("events")).and_then(Value::as_array);
            let ev = events.and_then(|e| e.get(event_index as usize)).filter(|e| e.is_object())?;
            let pg = ev.get("pages").and_then(Value::as_array).and_then(|p| p.get(page as usize)).filter(|p| p.is_object());
            let num = |k: &str, fallback: Number| ev.get(k).and_then(Value::as_f64).map_or(fallback, js_number);
            Some(JumpTarget {
                kind: JumpKind::Map,
                map_id,
                x: num("x", zero()),
                y: num("y", zero()),
                event_index,
                event_id: num("id", Number::from(event_index)),
                page,
                common: 0,
                troop: 0,
                index: if from_line { index } else { 0 },
                slot,
                setup: pg.map(|p| page_info(p, ev)),
            })
        }
    }
}

/// Назва, під якою плагін записано в js/plugins.js.
pub const JUMP_PLUGIN: &str = "TranslyJump";

/// Файл плагіна (RPG Maker MV і MZ). Він пропускає екран заголовка, ставить гравця на мапу події (чи завантажує збереження) і,
/// коли мапу показано, запускає сторінку події з обраної команди. Звичайний ES2015: старий NW.js не має `?.`.
pub fn jump_plugin(target: &JumpTarget) -> String {
    TEMPLATE.replace("@@TARGET@@", &crate::js::stringify(&target.to_json()))
}

const TEMPLATE: &str =r##"/*:
 * @plugindesc Transly: starts the game inside one scene so a translation can be checked. Added by Transly; "Повернути оригінали" removes it.
 * @author Transly
 */
(function () {
  'use strict';
  var J = @@TARGET@@;
  var armed = true;
  var armedBattle = true;

  // show: also say it in the game itself (once a map or a battle is open), so the tester sees why the start is not where it was asked for.
  function complain(what, show) {
    try { console.error('Transly: ' + what); } catch (e) { /* no console */ }
    if (show) { try { $gameMessage.add('Transly: ' + what); } catch (e) { /* no message window yet */ } }
  }

  // A fresh game has no switches on and may have an empty party: put in what the event page needs, so the
  // characters appear as they would in the game, and make sure there is someone to walk the map.
  function prepare() {
    try {
      var s = J.setup;
      if (s) {
        for (var i = 0; i < s.switches.length; i++) $gameSwitches.setValue(s.switches[i], true);
        if (s.variable && $gameVariables.value(s.variable.id) < s.variable.min) $gameVariables.setValue(s.variable.id, s.variable.min);
        if (s.selfSwitch && J.kind === 'map') $gameSelfSwitches.setValue([J.mapId, J.eventId, s.selfSwitch], true);
        if (s.item && $dataItems[s.item] && !$gameParty.hasItem($dataItems[s.item])) $gameParty.gainItem($dataItems[s.item], 1);
        if (s.actor) $gameParty.addActor(s.actor);
      }
      if ($gameParty.members().length === 0 && $dataActors[1]) $gameParty.addActor(1);
    } catch (e) { complain(String(e)); }
  }

  function enter() {
    prepare();
    if (J.kind === 'map') $gamePlayer.reserveTransfer(J.mapId, J.x, J.y, 2, 2);
    else if (J.kind === 'troop') $gamePlayer.reserveTransfer($dataSystem.startMapId, $dataSystem.startX, $dataSystem.startY, 2, 2);
    SceneManager.goto(Scene_Map);
  }

  function newGame() {
    DataManager.setupNewGame();
    enter();
  }

  function begin() {
    if (J.slot > 0) {
      try {
        var loaded = DataManager.loadGame(J.slot);
        if (loaded && typeof loaded.then === 'function') {
          loaded.then(enter, function () { complain('не вдалося завантажити збереження ' + J.slot + ', починаю нову гру'); newGame(); });
          return;
        }
        if (loaded !== false) { enter(); return; }
      } catch (e) { complain(String(e)); }
      complain('не вдалося завантажити збереження ' + J.slot + ', починаю нову гру');
    }
    newGame();
  }

  // A battle row: fight that troop and run the chosen event page of it as soon as the battle opens.
  function battle() {
    BattleManager.setup(J.troop, false, true);
    BattleManager.onEncounter();
    SceneManager.push(Scene_Battle);
  }

  function run() {
    if (J.kind === 'troop') { battle(); return; }
    var list = null, eventId = 0;
    if (J.kind === 'map') {
      var ev = $dataMap.events[J.eventIndex];
      list = ev && ev.pages[J.page] ? ev.pages[J.page].list : null;
      eventId = J.eventId;
    } else {
      var ce = $dataCommonEvents[J.common];
      list = ce ? ce.list : null;
    }
    if (!list) { complain('сцену не знайдено: гра змінилася після останнього відкриття?', true); return; }
    $gameMap._interpreter.setup(list, eventId);
    $gameMap._interpreter._index = Math.min(J.index, list.length - 1);
  }

  // A game whose engine differs from the stock one must not end up on a black screen: say what went wrong and play on.
  function guarded(fn) { try { fn(); } catch (e) { complain('не вдалося почати зі сцени (' + String(e) + ')', true); } }

  var bootStart = Scene_Boot.prototype.start;
  Scene_Boot.prototype.start = function () {
    bootStart.call(this);
    begin();
  };

  var battleStart = Scene_Battle.prototype.start;
  Scene_Battle.prototype.start = function () {
    battleStart.call(this);
    if (J.kind !== 'troop' || !armedBattle) return;
    armedBattle = false;
    var troop = $dataTroops[J.troop], pg = troop && troop.pages[J.page];
    if (!pg) { complain('сцену не знайдено: гра змінилася після останнього відкриття?', true); return; }
    guarded(function () {
      $gameTroop._interpreter.setup(pg.list, 0);
      $gameTroop._interpreter._index = Math.min(J.index, pg.list.length - 1);
    });
  };

  var mapStart = Scene_Map.prototype.start;
  Scene_Map.prototype.start = function () {
    mapStart.call(this);
    if (armed && (J.kind !== 'map' || $gameMap.mapId() === J.mapId)) {
      armed = false;
      guarded(run);
    }
  };
})();
"##;

/// Вибраний перекладачем герой для тестового запуску: веде групу чи грає один.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hero {
    /// Номер героя в `Actors.json`.
    pub actor: u64,
    /// `true` — у групі лише він; `false` — він стає першим, решта групи лишається як у новій грі.
    pub solo: bool,
}

/// Перемикачі роду гри (у Fear & Hunger 2 — `MALE_CLASS` і `FEMALE_CLASS`): екран вибору героя вмикає один із них, і плагін гри за ним
/// розкриває форми `\SEX[…|…]`. Запуск зі сцени екран вибору оминає, тому плагін старту вмикає потрібний перемикач сам.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GenderSwitches {
    pub male: u64,
    pub female: u64,
    /// Рід обраного героя.
    pub is_female: bool,
}

/// Дописує в готовий плагін старту (зі сцени чи з бази) вибір героя: після `DataManager.setupNewGame()` група перебудовується,
/// щоб гравець керував обраним героєм, а коли відомі перемикачі роду, вмикається той, що відповідає героєві. Без героя плагін
/// не змінюється (див. `jump_plugin`).
pub fn with_hero(plugin: &str, hero: Hero, gender: Option<GenderSwitches>) -> String {
    let switches = match gender {
        Some(g) => format!(
            "\n      // рід героя, як після екрана вибору героя: вмикається один із двох перемикачів\n      $gameSwitches.setValue({}, {});\n      $gameSwitches.setValue({}, {});",
            g.male, !g.is_female, g.female, g.is_female
        ),
        None => String::new(),
    };
    let block = format!(
        r##"  'use strict';
  // Transly: герой, за якого перекладач перевіряє сцену, стає першим у групі.
  var HERO = {{ actor: {}, solo: {} }};
  var setupNewGameOrig = DataManager.setupNewGame;
  DataManager.setupNewGame = function () {{
    setupNewGameOrig.apply(this, arguments);
    try {{
      if (!$dataActors[HERO.actor]) {{ console.error('Transly: героя ' + HERO.actor + ' у грі нема'); return; }}
      var ids = $gameParty.members().map(function (m) {{ return m.actorId(); }});
      for (var i = 0; i < ids.length; i++) $gameParty.removeActor(ids[i]);
      $gameParty.addActor(HERO.actor);
      if (!HERO.solo) for (var k = 0; k < ids.length; k++) if (ids[k] !== HERO.actor) $gameParty.addActor(ids[k]);
      $gamePlayer.refresh();{switches}
    }} catch (e) {{ try {{ console.error('Transly: ' + String(e)); }} catch (x) {{ /* no console */ }} }}
  }};
"##,
        hero.actor, hero.solo
    );
    plugin.replacen("  'use strict';\n", &block, 1)
}

/* ---------- рядки бази: предмети, навички, вороги, стани ---------- */

/// Що показати в грі для рядка бази (лише Rust-версія): меню з вибраним предметом (опис стоїть у верхньому вікні) чи бій, де видно потрібний напис.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DbTarget {
    /// `menu` — відкрити меню предметів чи навичок із вибраним записом; `battle` — почати бій.
    pub kind: &'static str,
    /// Файл бази без розширення: Items, Weapons, Armors, Skills, Enemies, States.
    pub file: &'static str,
    pub id: u64,
    pub field: String,
}

impl DbTarget {
    pub fn to_json(&self) -> Value {
        json!({ "db": true, "kind": self.kind, "file": self.file, "id": self.id, "field": self.field })
    }
}

/// Рядок бази, який можна показати в самій грі: з `Items.json` і т. д. і ключем `[N].поле`. Предмети, зброя, броня — меню предметів;
/// назва й опис навички — меню навичок, а повідомлення навички — бій, де персонаж її застосовує; вороги — бій із цим ворогом;
/// стани — бій, де на персонажі з'являється стан. Решта (імена героїв, класи) в грі окремого місця не має: `None`.
pub fn db_jump_target(file: &str, key: &str) -> Option<DbTarget> {
    let rest = key.strip_prefix('[')?;
    let (id, field) = rest.split_once("].")?;
    let id: u64 = id.parse().ok()?;
    if id == 0 || field.contains('.') || field.contains('[') {
        return None;
    }
    let (file, kind): (&'static str, &'static str) = match (file, field) {
        ("Items.json", _) => ("Items", "menu"),
        ("Weapons.json", _) => ("Weapons", "menu"),
        ("Armors.json", _) => ("Armors", "menu"),
        ("Skills.json", "name" | "description") => ("Skills", "menu"),
        ("Skills.json", _) => ("Skills", "battle"),
        ("Enemies.json", _) => ("Enemies", "battle"),
        ("States.json", _) => ("States", "battle"),
        _ => return None,
    };
    Some(DbTarget { kind, file, id, field: field.to_string() })
}

/// Файл плагіна для рядка бази (RPG Maker MV і MZ): пропускає екран заголовка, дає персонажам предмет чи навичку й відкриває потрібний екран.
pub fn jump_plugin_db(target: &DbTarget) -> String {
    DB_TEMPLATE.replace("@@TARGET@@", &crate::js::stringify(&target.to_json()))
}

const DB_TEMPLATE: &str = r##"/*:
 * @plugindesc Transly: opens the game on the item menu or in a battle so a translation can be checked. Added by Transly; "Повернути оригінали" removes it.
 * @author Transly
 */
(function () {
  'use strict';
  var J = @@TARGET@@;
  var armed = true, picks = 0, picked = false, battleDone = false, skillDone = false;

  function complain(what, show) {
    try { console.error('Transly: ' + what); } catch (e) { /* no console */ }
    if (show) { try { $gameMessage.add('Transly: ' + what); } catch (e) { /* no message window yet */ } }
  }
  function guarded(fn, scene) {
    try { fn(); } catch (e) { complain('не вдалося показати запис (' + String(e) + ')', true); }
  }

  function list() {
    var map = { Items: $dataItems, Weapons: $dataWeapons, Armors: $dataArmors, Skills: $dataSkills, Enemies: $dataEnemies, States: $dataStates };
    return map[J.file];
  }
  function record() { var l = list(); return l ? l[J.id] : null; }

  // A fresh game: someone has to be in the party; the item is put in the bag and the skill is learned, so the menus can show them.
  function prepare() {
    try {
      DataManager.setupNewGame();
      if ($gameParty.members().length === 0 && $dataActors[1]) $gameParty.addActor(1);
      var rec = record();
      if (!rec) { complain('запис ' + J.file + ' ' + J.id + ' не знайдено: гра змінилася після останнього відкриття?'); return; }
      if (J.file === 'Items') $gameParty.gainItem(rec, 1);
      else if (J.file === 'Weapons' || J.file === 'Armors') $gameParty.gainItem(rec, 1);
      else if (J.file === 'Skills' && $gameParty.members()[0]) $gameParty.members()[0].learnSkill(J.id);
    } catch (e) { complain(String(e)); }
  }

  function symbolOf(rec) {
    if (J.file === 'Weapons') return 'weapon';
    if (J.file === 'Armors') return 'armor';
    return rec && rec.itypeId === 2 ? 'keyItem' : 'item';
  }

  // The troop that shows the enemy (or the first one with enemies when the row is not about an enemy).
  function troopId() {
    var t = $dataTroops || [], first = 0;
    for (var i = 1; i < t.length; i++) {
      if (!t[i] || !t[i].members || t[i].members.length === 0) continue;
      if (!first) first = i;
      if (J.file === 'Enemies') {
        for (var m = 0; m < t[i].members.length; m++) if (t[i].members[m].enemyId === J.id) return i;
      }
    }
    return first || 1;
  }

  function startBattle() {
    BattleManager.setup(troopId(), false, true);
    BattleManager.onEncounter();
    SceneManager.push(Scene_Battle);
  }

  function openMenu() {
    if (J.file === 'Skills') {
      var actor = $gameParty.members()[0];
      if (actor) $gameParty.setMenuActor(actor);
      SceneManager.push(Scene_Skill);
    } else {
      SceneManager.push(Scene_Item);
    }
  }

  // The first scene after the title screen: the map (so the menu has somewhere to return to) or the battle.
  var bootStart = Scene_Boot.prototype.start;
  Scene_Boot.prototype.start = function () {
    bootStart.call(this);
    prepare();
    $gamePlayer.reserveTransfer($dataSystem.startMapId, $dataSystem.startX, $dataSystem.startY, 2, 2);
    SceneManager.goto(Scene_Map);
  };

  var mapStart = Scene_Map.prototype.start;
  Scene_Map.prototype.start = function () {
    mapStart.call(this);
    if (!armed) return;
    armed = false;
    guarded(function () { if (J.kind === 'battle') startBattle(); else openMenu(); });
  };

  // The item menu: choose the category of the item, then the item itself, so its description is in the top window.
  var itemUpdate = typeof Scene_Item !== 'undefined' ? Scene_Item.prototype.update : null;
  if (itemUpdate) Scene_Item.prototype.update = function () {
    itemUpdate.call(this);
    if (J.kind !== 'menu' || J.file === 'Skills' || picked || !this._itemWindow || !this._categoryWindow) return;
    picks++;
    var scene = this;
    guarded(function () {
      var rec = record();
      if (!rec) { picked = true; return; }
      if (picks === 2) {
        var idx = scene._categoryWindow.findSymbol(symbolOf(rec));
        if (idx >= 0) scene._categoryWindow.select(idx);
      } else if (picks === 4) {
        scene.onCategoryOk();
      } else if (picks === 6) {
        var at = scene._itemWindow._data ? scene._itemWindow._data.indexOf(rec) : -1;
        if (at >= 0) scene._itemWindow.select(at); else complain('предмет не знайдено у списку', true);
        picked = true;
      }
    });
  };

  // The skill menu: the skill type of the skill, then the skill itself.
  var skillUpdate = typeof Scene_Skill !== 'undefined' ? Scene_Skill.prototype.update : null;
  if (skillUpdate) Scene_Skill.prototype.update = function () {
    skillUpdate.call(this);
    if (J.kind !== 'menu' || J.file !== 'Skills' || skillDone || !this._itemWindow || !this._skillTypeWindow) return;
    picks++;
    var scene = this;
    guarded(function () {
      var rec = record();
      if (!rec) { skillDone = true; return; }
      if (picks === 2) {
        var idx = scene._skillTypeWindow.findExt ? scene._skillTypeWindow.findExt(rec.stypeId) : -1;
        if (idx >= 0) scene._skillTypeWindow.select(idx);
      } else if (picks === 4) {
        scene.commandSkill();
      } else if (picks === 6) {
        var at = scene._itemWindow._data ? scene._itemWindow._data.indexOf(rec) : -1;
        if (at >= 0) scene._itemWindow.select(at); else complain('навичку не знайдено у списку', true);
        skillDone = true;
      }
    });
  };

  // A battle: a skill is used at once by the first hero, so its messages show; a state is put on the first hero.
  var battleStart = Scene_Battle.prototype.start;
  Scene_Battle.prototype.start = function () {
    battleStart.call(this);
    if (battleDone || J.kind !== 'battle') return;
    battleDone = true;
    var scene = this;
    guarded(function () {
      var hero = $gameParty.members()[0];
      if (!hero) { complain('у загоні нікого нема', true); return; }
      if (J.file === 'Skills') {
        hero.forceAction(J.id, 0);
        BattleManager.forceAction(hero);
      } else if (J.file === 'States') {
        hero.addState(J.id);
        if (scene._logWindow && scene._logWindow.displayAffectedStatus) scene._logWindow.displayAffectedStatus(hero);
      }
    });
  };
})();
"##;
