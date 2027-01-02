//! Стан застосунку без малювання: проєкт, рядки гри, вибір. Тестується без вікна.

use std::path::{Path, PathBuf};
use transly_core::model::{Entry, GameFile, Unit};
use transly_core::progress::{row_state, RowState};
use transly_core::build::{build, file_text, BuildOptions};
use transly_core::projname::name_from_folder;
use transly_core::project::{deserialize, empty_project, serialize, FileView, SavedProject};
use transly_core::ingest::{ingest_note, ingest_quiet, plan_ingest};
use transly_core::journal::{commit_rows, record_change};
use transly_core::historyview::{history_rows, HistoryRow};
use transly_core::tm::{FindOpts, TmEntry, TmIndex};
#[cfg(test)]
use transly_core::tm::TmMatch;
use transly_core::groups::RowRef;
use transly_core::comments::{delete_comment, edit_comment, reply_to, resolve_thread, threads_of, Thread};
use transly_core::workflow::add_comment;
use transly_core::glossary::{prepare_text, term_ranges_in, Term};
use transly_core::qa::{check, default_qa, Issue, UnitLike};
use transly_core::termedit::{ban_translation, save_term, SaveResult, TermForm};
use transly_core::readgame::read_game;
use transly_core::rpgmaker::ExtractOptions;
use transly_core::workflow::{edit, reconcile, submit, Stage, SubmitOptions, SubmitResult};
mod search;
#[allow(unused_imports)]
pub use search::*;
use crate::plugins::PluginHost;
use transly_core::filesync::{FilesReport, FilesState};
use transly_platform::github::{github_project_at, github_sync, github_versions, GithubSettings, GithubVersion, HttpApi};
use transly_platform::{apply_data, apply_jump, close_game_process, launch_child, register_picked_exe, restore_jump, plugin_listed, list_json, read_text, register_picked, restore_data, OutFile, Picked, Roots};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowStatus {
    Untranslated,
    Draft,
    Sent,
    Approved,
}

/// Що перекладач обрав у вікні збірки.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BuildChoice {
    pub only_approved: bool,
    pub include_drafts: bool,
    pub block_errors: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SettingsView {
    pub name: String,
    pub source_lang: String,
    pub target_lang: String,
    pub who: String,
    pub tolerance_pct: f64,
    pub block_errors: bool,
    pub propagate: bool,
    /// Головним рядком повторів автоматично стає перший перекладений, а потім — вичитаний.
    pub auto_main: bool,
    /// Однакові рядки: `ask` (спитати), `auto` (копіювати самі), `off`.
    pub link_mode: String,
    pub line_limit: f64,
    /// Звідки береться показувана назва: `folder`, `game` чи `custom` (`projname::NameSource`).
    pub name_from: String,
    /// Своя назва (вживається, коли `name_from` — `custom`).
    pub title: String,
    /// Свої літери значка (порожньо — перші літери назви).
    pub icon_text: String,
    /// Колір акценту, вибраний вручну; `None` — за назвою.
    pub hue: Option<u32>,
    /// Назва папки гри й назва, якою гра себе називає: лише для показу.
    pub folder_name: String,
    pub game_title: String,
    /// Синхронізація з GitHub (сторінка «GitHub» налаштувань проєкту): репозиторій, гілка, тека, чи тримати оригінали. Токен не зберігається ніде.
    pub gh_repo: String,
    pub gh_branch: String,
    pub gh_dir: String,
    pub gh_originals: bool,
}

impl SettingsView {
    /// Чи відрізняються налаштування, що правляться в «Налаштуваннях проєкту» (усе, крім «Ваше ім'я»).
    pub fn project_differs(&self, o: &SettingsView) -> bool {
        (&self.name_from, &self.title, &self.icon_text, self.hue, self.tolerance_pct.to_bits(), self.block_errors, &self.link_mode, self.auto_main, &self.source_lang, &self.target_lang, self.line_limit.to_bits())
            != (&o.name_from, &o.title, &o.icon_text, o.hue, o.tolerance_pct.to_bits(), o.block_errors, &o.link_mode, o.auto_main, &o.source_lang, &o.target_lang, o.line_limit.to_bits())
            || (&self.gh_repo, &self.gh_branch, &self.gh_dir, self.gh_originals) != (&o.gh_repo, &o.gh_branch, &o.gh_dir, o.gh_originals)
    }

    /// Чи відрізняються загальні налаштування («Ваше ім'я»).
    pub fn general_differs(&self, o: &SettingsView) -> bool {
        self.who != o.who
    }
}

#[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Counts {
    pub total: usize,
    pub draft: usize,
    pub sent: usize,
    pub approved: usize,
}

/// Один рядок сцени для вкладки «Сцена».
#[derive(Clone, Debug)]
pub struct ActivityItem {
    pub id: String,
    pub title: String,
    pub when: String,
    pub label: &'static str,
    pub sample: Vec<(String, String)>,
    pub more: usize,
}

#[derive(Clone, Debug)]
pub struct GroupInfo {
    pub id: String,
    pub name: String,
    pub color: String,
    pub rows: usize,
    pub translated: usize,
}

#[derive(Clone, Debug)]
pub struct SceneLine {
    pub row: usize,
    pub speaker: String,
    pub source: String,
    pub target: String,
    pub status: RowStatus,
    pub current: bool,
    /// У яких гілках (вибору й умов) стоїть репліка, від зовнішньої до внутрішньої; порожньо, коли вона в основному потоці.
    pub path: Vec<transly_core::scenebranch::BranchStep>,
}

/// Картинка з файлів гри до рядка.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Pic {
    Icon { n: usize, label: String },
    Face { name: String, index: usize, label: String },
    Enemy { name: String, label: String },
    /// Тег `<Picture: назва>` у примітці: `img/pictures/назва.png`.
    Picture { name: String, label: String },
}

#[derive(Clone, Debug)]
pub struct SceneView {
    pub title: String,
    pub lines: Vec<SceneLine>,
    pub prev: Option<usize>,
    pub next: Option<usize>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Filter {
    All,
    Untranslated,
    Draft,
    Sent,
    Approved,
    /// Рядки із зауваженнями QA (помилки й поради).
    Problems,
}

impl Filter {
    pub const ALL: [Filter; 6] = [Filter::All, Filter::Untranslated, Filter::Draft, Filter::Sent, Filter::Approved, Filter::Problems];
    pub fn label(self) -> &'static str {
        match self {
            Filter::All => "Усі",
            Filter::Untranslated => "Без перекладу",
            Filter::Draft => "Чернетки",
            Filter::Sent => "Надіслано",
            Filter::Approved => "Вичитано",
            Filter::Problems => "З проблемами",
        }
    }
    fn takes(self, s: RowStatus) -> bool {
        matches!((self, s), (Filter::All, _) | (Filter::Untranslated, RowStatus::Untranslated) | (Filter::Draft, RowStatus::Draft) | (Filter::Sent, RowStatus::Sent) | (Filter::Approved, RowStatus::Approved))
    }
}

/// Рядки поточного файлу після фільтра й пошуку (кеш: перераховується, лише коли щось змінилось).
#[derive(Default)]
struct Visible {
    key: (usize, u8, String, u64),
    rows: Vec<usize>,
    counts: [usize; 6],
    /// Номер перерахунку: кеші груп і показаного порядку бачать, що рядки змінились.
    gen: u64,
}

/// Групи однакових рядків файлу серед видимих: перший рядок групи (головний за порядком) і решта; перераховується разом із `Visible`.
#[derive(Default)]
struct GroupIdx {
    gen: u64,
    file: usize,
    /// У порядку появи: (перший рядок, інші рядки з таким самим оригіналом).
    list: Vec<(usize, Vec<usize>)>,
    /// Рядок → (перший рядок групи, розмір групи) для рядків у групах із 2+ рядків.
    info: std::collections::HashMap<usize, (usize, usize)>,
}

/// Порядок, у якому рядки показуються: групи згорнуті до першого рядка, розгорнуті — з рештою одразу під ним.
#[derive(Default)]
struct Disp {
    key: (u64, usize, u64, Option<usize>),
    rows: Vec<usize>,
    /// Розгорнуті групи (перші рядки).
    open: std::collections::HashSet<usize>,
    sorted: bool,
    pos: std::collections::HashMap<usize, usize>,
}

/// Що відомо про групу, до якої входить рядок.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SameGroup {
    pub head: usize,
    pub n: usize,
    pub open: bool,
}

/// Кеш приміток QA файлу: (файл, rev) і примітки (рядок, текст, помилка?).
/// Примітки QA одного файлу, рядок за рядком. Правка одного рядка (`put`) не скидає кеш, а лише записує ключ рядка: перевіряється тільки він
/// (на 100 тис. рядків повна перевірка файлу — секунди, і її не можна робити після кожного Enter).
#[derive(Default)]
struct QaCache {
    f: usize,
    rev: u64,
    valid: bool,
    /// Лише рядки, що мають примітки: рядок → (текст, помилка?).
    rows: std::collections::BTreeMap<usize, Vec<(String, bool)>>,
    /// Ключі рядків, змінених відтоді, як кеш був вірним для попередньої версії змін.
    dirty: Vec<String>,
    /// Готовий плаский список і множина рядків з помилками для малювання (перебудовуються лише коли щось змінилось).
    flat: Option<std::rc::Rc<Vec<(usize, String, bool)>>>,
    bad: Option<std::rc::Rc<std::collections::HashMap<usize, bool>>>,
}

/// Підсумок збірки для діалогу: версія змін, параметри, результат (збирання на великому проєкті ≈0,6 с, тож рахується лише коли щось змінилось, а не щокадру).
type BuildPrev = Option<(u64, [bool; 3], Result<(usize, usize, usize), String>)>;
/// План переносу для показу «як у грі»: (зміна даних, чи є ширини літер) і сам план (`None`, коли переносу нема).
type WrapViewPlan = ((u64, bool), Option<std::rc::Rc<transly_core::wrap::WrapPlan>>);
/// Гілки команд сцен файлу: (файл, ключ списку команд → шляхи кожної команди). Рахується один раз на файл, а не на сцену.
type BranchCache = (usize, std::collections::HashMap<String, std::rc::Rc<Vec<Vec<transly_core::scenebranch::BranchStep>>>>);
/// Шрифти гри для «Як у грі»: головний, добір для літер без нього (назва файлу, байти) і чи системний із засічками першим.
pub type GameFontStack = (Option<Vec<u8>>, Vec<(String, std::sync::Arc<Vec<u8>>)>, bool);
/// Чим виміряно знімок ширин літер: тека гри, розмір шрифту вікна, чи є власний шрифт гри.
pub type GlyphKey = (Option<PathBuf>, i64, bool, u64);
type PreviewJob = (u64, [bool; 3], std::sync::mpsc::Receiver<Result<(usize, usize, usize), String>>);
/// Рядок правила QA для діалогу «Правила QA»: (id, назва, пояснення, рівень, рядків, виправних).
pub type QaRuleRow = (String, String, String, String, usize, usize);

/// Стан блоку «Відновити з попередньої версії» на сторінці GitHub.
#[derive(Default)]
pub struct GhRestore {
    /// Версії (коміти) гілки, найновіші першими; `None` — ще не завантажено.
    pub versions: Option<Vec<GithubVersion>>,
    /// Обрана версія (номер у `versions`) і її проєкт, коли вже прочитаний.
    pub picked: Option<usize>,
    pub old: Option<Box<SavedProject>>,
    /// Що змінить відновлення обраної версії (рахується, коли проєкт версії прочитано).
    pub summary: Option<transly_core::restore::RestoreSummary>,
    /// Повертати разом із глосарієм і пам'яттю перекладів.
    pub with_glossary: bool,
    /// Крок підтвердження натиснуто один раз.
    pub armed: bool,
    pub error: String,
}

/// Герої бази й перемикачі роду для ревізії `rev` (див. `AppState::actors`).
#[derive(Default)]
struct HeroCache {
    rev: u64,
    actors: Option<Vec<(u64, String)>>,
    switches: Option<Option<(u64, u64)>>,
}

pub struct AppState {
    words_cache: std::cell::RefCell<WordsCache>,
    hint_scan: std::cell::RefCell<HintScan>,
    /// Недавні ігри (нові спереду, не більше `RECENT_MAX`): список у меню «Файл» і на порожньому екрані.
    pub recent: Vec<PathBuf>,
    /// Чи має файл картинки гри (мініатюри в таблиці): рахується раз на файл.
    pics_files: std::cell::RefCell<std::collections::HashMap<usize, bool>>,
    build_prev: std::cell::RefCell<BuildPrev>,
    /// Ширини літер шрифту гри для перенесення в пікселях: (чим виміряно, знімок). Ставить інтерфейс, коли шрифт гри відомий.
    glyphs: Option<(GlyphKey, std::sync::Arc<transly_core::wrap::GlyphWidths>)>,
    /// Ширина вікна гри й розмір шрифту з `System.json` (`advanced.screenWidth`, `advanced.fontSize`), коли вони там є.
    game_px: Option<(i64, i64)>,
    /// Гілки команд сцени, що її показано: (файл, ключ списку команд, шляхи); перераховується лише при зміні сцени.
    branch_cache: std::cell::RefCell<Option<BranchCache>>,
    /// Підрахунок для вікна збірки, що йде у фоновому потоці: (версія проєкту, параметри, канал результату).
    build_prev_job: std::cell::RefCell<Option<PreviewJob>>,
    /// Тека даних гри, з якої справді прочитано файли при відкритті (туди ж пишеться збірка); `None` — не визначено
    data_dir: std::cell::RefCell<Option<PathBuf>>,
    qa_view_cache: std::cell::RefCell<Option<(u64, usize, Vec<QaRuleRow>)>>,
    /// Фільтр «Мовець» і «Довжина» (0 усі, 1 далеко від оригіналу, 2 довші, 3 коротші).
    /// Скільки масових дій записано в стек скасування (за зміною показується «Скасувати» у сповіщенні).
    pub undo_count: u64,
    /// Розібраний файл бази даних, з якого щойно брали картинки рядка: (назва файлу, JSON).
    db_cache: std::cell::RefCell<Option<(String, serde_json::Value)>>,
    names_cache: std::cell::RefCell<Option<(usize, transly_core::gamenames::GameNameIndex)>>,
    /// Герої бази й перемикачі роду: читаються з гри лише раз на «ревізію» (відкриття, оновлення гри, правка), а не щокадру: (ревізія, герої, перемикачі).
    hero_cache: std::cell::RefCell<HeroCache>,
    /// Розв'язувач записів для підкреслення складових (перебудовується, коли змінилась версія змін)
    lex_res: std::cell::RefCell<Option<(u64, std::rc::Rc<transly_core::lexrule::ProjectResolver>)>>,
    /// Розібрані довідкові мови (раніше розбирались заново щокадру: 78 мс на виклик при 3 мовах по 90 тис. рядків); скидається, коли міняється проєкт чи довідка
    ref_cache: std::cell::RefCell<Option<Option<std::rc::Rc<transly_core::reference::ReferenceBundle>>>>,
    /// Індекс слів оригіналів для підрахунку вживання записів глосарія і підрахунки за поточним `rev`.
    usage_cache: std::cell::RefCell<UsageCache>,
    /// Групи однакових оригіналів, найбільші першими (для набору рядків із цим `stamp`).
    links_cache: std::cell::RefCell<Option<(usize, Vec<LinkGroup>)>>,
    /// Індекс однакових оригіналів: будується один раз на набір рядків (на 100 тис. рядків це сотні мілісекунд), а не щокадру.
    link_index: std::cell::RefCell<Option<(usize, std::rc::Rc<transly_core::links::LinkIndex>)>>,
    /// Реле-синхронізація: адреса, пароль, як часто й коли востаннє (лишається на цьому пристрої, у файл проєкту не потрапляє).
    pub relay: RelayCfg,
    relay_rx: Option<std::sync::mpsc::Receiver<Result<transly_platform::relay::SyncReport, String>>>,
    pub speaker_filter: Option<String>,
    speakers_cache: std::cell::RefCell<(u64, usize, bool)>,
    tm_cache: std::cell::RefCell<Option<(u64, TmIndex)>>,
    /// Остання зміна перекладу терміна: за нею пропонуються заміни в рядках.
    pub last_term_change: Option<transly_core::termsync::TermChange>,
    auto_limit: std::cell::RefCell<Option<usize>>,
    /// Показувати лише рядки цієї групи.
    pub group_filter: Option<String>,
    /// Показувати лише ці рядки (пункт зі сповіщень: «3 помилки QA», «Зміни від Олі» тощо); діє в кожному файлі, де такі рядки є.
    pub rows_filter: Option<RowsFilter>,
    /// Сповіщення: що потребує уваги й що зробили інші; рахується частинами між кадрами, коли дані не змінюються.
    pub inbox: Inbox,
    row_memo: RowMemo,
    frame_caches: std::cell::RefCell<FrameCaches>,
    /// Скільки примар із пам'яті ще можна порахувати в цьому кадрі, і чи лишились непораховані (тоді інтерфейс просить ще кадр).
    ghost_budget: std::cell::Cell<u8>,
    ghost_more: std::cell::Cell<bool>,
    /// Конструкції, які ще не в глосарії: шукаються у фоні (див. `mine_cards`).
    mine_cache: std::cell::RefCell<MineCache>,
    auto_cache: std::cell::RefCell<AutoCache>,
    dismissed: Dismissed,
    /// Довідкові мови, сховані в редагуванні (особисте налаштування вигляду, файл `ref-hidden.txt` поруч із програмою).
    ref_hidden: std::collections::BTreeSet<String>,
    /// Довідкові мови, закріплені під оригіналом у «Редагуванні» (решта — лише за наведенням на чип мови)
    ref_pinned: std::collections::BTreeSet<String>,
    scene_cache: std::cell::RefCell<(usize, Option<transly_core::scene::SceneIndex>)>,
    /// Ключ рядка → його номер у файлі, для файлу `scene_cache`: сцена знаходить свої рядки без проходу по всьому файлу.
    scene_pos: std::cell::RefCell<std::rc::Rc<std::collections::HashMap<String, usize>>>,
    /// Що й як копіювати з вибраних рядків (панель «Копіювати…»).
    pub copy_opts: CopyOpts,
    /// План переносу рядків для показу «як у грі»: (зміна даних, чи є ширини літер) → план (`None`, коли переносу нема).
    wrap_plan_cache: std::cell::RefCell<Option<WrapViewPlan>>,
    undo: transly_core::undostack::UndoStack,
    pub host: PluginHost,
    pub sync_state: FilesState,
    sync_rx: Option<std::sync::mpsc::Receiver<Result<FilesReport, String>>>,
    /// Відновлення з попередньої версії на GitHub: список версій, обрана, її проєкт і підсумок змін (див. `GhRestore`).
    pub gh_restore: GhRestore,
    gh_versions_rx: Option<std::sync::mpsc::Receiver<Result<Vec<GithubVersion>, String>>>,
    gh_old_rx: Option<std::sync::mpsc::Receiver<(String, Result<SavedProject, String>)>>,
    /// Підсумок перенесення перекладів після оновлення гри (порожній, коли гра не змінилась).
    pub last_note: String,
    qa_cache: std::cell::RefCell<QaCache>,
    /// Збірка в гру, що триває у фоні (інтерфейс не завмирає).
    build_job: Option<BuildJob>,
    /// Гра, запущена з цього застосунку (щоб її можна було закрити чи перезапустити), і те, як її запускали.
    /// Пачки термінів, додані цілим файлом («Скасувати» їх прибирає): ключ — службовий id в лінії скасування, значення — пари (оригінал, переклад).
    term_batches: std::collections::HashMap<String, Vec<(String, String)>>,
    game_proc: Option<std::process::Child>,
    last_play: Option<AfterBuild>,
    build_started: Option<std::time::Instant>,
    pub game_raw: Vec<(String, String)>,
    /// Збереження проєкту в окремому потоці: результат (шлях чи помилка) забирає `save_poll`
    save_rx: Option<std::sync::mpsc::Receiver<Result<String, String>>>,
    save_again: bool,
    save_started: Option<std::time::Instant>,
    /// Знімок рядків гри вже як текст JSON: рядки гри між збереженнями не змінюються, тож збирається раз (скидається, коли гру перечитано)
    snapshot_text: Option<std::sync::Arc<String>>,
    pub dirty: bool,
    pub filter: Filter,
    pub search: String,
    /// Збільшується при кожній правці: за ним скидаються кеші.
    pub rev: u64,
    /// Замок гри, що відкрита в цьому вікні: (файл, коли востаннє оновлено), щоб інше вікно Transly знало, що гру вже відкрито.
    game_lock: Option<(PathBuf, i64)>,
    /// Власні керівні коди плагінів відкритої гри (розібрано з `js/plugins/*.js`, лише читання).
    pub game_codes: Vec<transly_core::gamecodes::GameCode>,
    /// Попередження, що ту саму гру відкрито в іншому вікні (показується один раз після відкриття).
    pub lock_warning: Option<String>,
    vis: std::cell::RefCell<Visible>,
    gidx: std::cell::RefCell<GroupIdx>,
    disp: std::cell::RefCell<Disp>,
    /// Групувати однакові рядки списку й таблиці (за замовчуванням так).
    pub group_same: bool,
    group_open: std::collections::HashSet<(usize, usize)>,
    group_ver: u64,
    roots: Roots,
    picked: Picked,
    pub project: Option<SavedProject>,
    pub views: Vec<FileView>,
    pub dir: Option<PathBuf>,
    pub file: Option<usize>,
    pub row: Option<usize>,
    /// Відкриті вкладки-файли (номери), у порядку відкриття.
    /// Коли проєкт востаннє збережено (мс від 1970).
    pub saved_ms: Option<i64>,
    /// Коли проєкт востаннє збирали в гру і скільки рядків у збірці (з налаштувань проєкту).
    pub session_start: i64,
    pub session_edits: usize,
}

impl Default for AppState {
    fn default() -> Self {
        let file = local_file("picked-folders.json").unwrap_or_else(|| std::env::temp_dir().join("transly-picked-folders.json"));
        AppState { game_lock: None, game_codes: Vec::new(), lock_warning: None, term_batches: Default::default(), words_cache: Default::default(), hint_scan: Default::default(), recent: recent_games(), pics_files: Default::default(), build_prev: Default::default(), glyphs: None, game_px: None, branch_cache: Default::default(), build_prev_job: Default::default(), data_dir: Default::default(), qa_view_cache: Default::default(), undo_count: 0, db_cache: std::cell::RefCell::new(None), names_cache: std::cell::RefCell::new(None), hero_cache: std::cell::RefCell::new(HeroCache { rev: u64::MAX, ..Default::default() }), lex_res: std::cell::RefCell::new(None), ref_cache: std::cell::RefCell::new(None), usage_cache: Default::default(), links_cache: std::cell::RefCell::new(None), link_index: std::cell::RefCell::new(None), relay: RelayCfg::load(), relay_rx: None, speaker_filter: None, speakers_cache: std::cell::RefCell::new((u64::MAX, 0, false)), tm_cache: std::cell::RefCell::new(None), last_term_change: None, auto_limit: std::cell::RefCell::new(None), group_filter: None, rows_filter: None, inbox: Inbox::load(), row_memo: RowMemo::load(), frame_caches: Default::default(), ghost_budget: std::cell::Cell::new(0), ghost_more: std::cell::Cell::new(false), mine_cache: Default::default(), auto_cache: Default::default(), dismissed: Dismissed::load(), ref_pinned: local_file("ref-pinned.txt").and_then(|p| std::fs::read_to_string(p).ok()).map(|t| t.lines().map(str::trim).filter(|l| !l.is_empty()).map(String::from).collect()).unwrap_or_default(), ref_hidden: local_file("ref-hidden.txt").and_then(|p| std::fs::read_to_string(p).ok()).map(|t| t.lines().map(str::trim).filter(|l| !l.is_empty()).map(String::from).collect()).unwrap_or_default(), scene_cache: std::cell::RefCell::new((usize::MAX, None)), scene_pos: Default::default(), copy_opts: CopyOpts::load(), wrap_plan_cache: Default::default(), undo: Default::default(), host: PluginHost::open(plugins_dir()), sync_state: FilesState::default(), sync_rx: None, gh_restore: GhRestore { with_glossary: true, ..Default::default() }, gh_versions_rx: None, gh_old_rx: None, last_note: String::new(), qa_cache: Default::default(), build_job: None, game_proc: None, last_play: None, build_started: None, game_raw: vec![], save_rx: None, save_again: false, save_started: None, snapshot_text: None, dirty: false, filter: Filter::All, search: String::new(), rev: 0, vis: Default::default(), gidx: Default::default(), disp: Default::default(), group_same: true, group_open: Default::default(), group_ver: 0, roots: Roots::default(), picked: Picked::open(file), project: None, views: vec![], dir: None, file: None, row: None, saved_ms: None, session_start: now_ms(), session_edits: 0 }
    }
}

/// Де лежить проєкт: поруч із текою гри (не всередині неї).
fn project_path(dir: &Path, name: &str) -> PathBuf {
    dir.parent().unwrap_or(dir).join(format!("{name}.transly.json"))
}

/// Назва файлу проєкту береться з теки гри (не з назви проєкту, яку можна змінити чи імпортувати зі старої програми): так проєкт пишеться туди ж, звідки відкривається.
pub(crate) fn folder_project_path(dir: &Path) -> PathBuf {
    let name = name_from_folder(&dir.to_string_lossy());
    project_path(dir, &if name.is_empty() { "Новий проєкт".to_string() } else { name })
}

/// Файл проєкту для відкриття: за назвою теки; а коли поруч є новіший `*.transly.json`, що належить цій грі (збережений ще під назвою проєкту), — він.
fn find_project_file(dir: &Path) -> PathBuf {
    let main = folder_project_path(dir);
    let folder = name_from_folder(&dir.to_string_lossy());
    let main_time = std::fs::metadata(&main).and_then(|m| m.modified()).ok();
    let mut best: Option<(std::time::SystemTime, PathBuf)> = main_time.map(|t| (t, main.clone()));
    let Ok(rd) = std::fs::read_dir(dir.parent().unwrap_or(dir)) else { return main };
    for e in rd.flatten() {
        let p = e.path();
        if p == main || !p.file_name().is_some_and(|n| n.to_string_lossy().ends_with(".transly.json")) {
            continue;
        }
        let Ok(t) = e.metadata().and_then(|m| m.modified()) else { continue };
        if best.as_ref().is_some_and(|(bt, _)| t <= *bt) {
            continue;
        }
        // належить цій грі: у проєкті записано назву її теки (або назва проєкту збігається з нею)
        let owns = std::fs::read_to_string(&p).ok().and_then(|x| serde_json::from_str::<serde_json::Value>(&x).ok()).is_some_and(|v| {
            v.pointer("/settings/folderName").and_then(|n| n.as_str()).is_some_and(|n| n.trim() == folder) || v.get("name").and_then(|n| n.as_str()).is_some_and(|n| n.trim() == folder)
        });
        if owns {
            best = Some((t, p));
        }
    }
    best.map_or(main, |(_, p)| p)
}

/// Файл у теці даних програми (`%LOCALAPPDATA%/Transly`); у тестах її немає.
/// Оригінали рядків, які вже мають переклад (за файлами): зміни саме в них у файлі гри пояснюються нашою збіркою. Коли хоч для одного перекладеного
/// рядка оригінал невідомий, у множині стоїть позначка `\0`: тоді нічого не вважаємо «новим оригіналом».
fn translated_sources(p: &SavedProject) -> std::collections::HashMap<String, std::collections::HashSet<String>> {
    let snap: Option<indexmap::IndexMap<String, Vec<Unit>>> = p.snapshot.as_ref().and_then(|v| serde_json::from_value(v.clone()).ok());
    let mut out: std::collections::HashMap<String, std::collections::HashSet<String>> = Default::default();
    for (file, ents) in &p.files {
        let old: std::collections::HashMap<&str, &str> = snap.as_ref().and_then(|s| s.get(file)).map(|us| us.iter().map(|u| (u.key.as_str(), u.source.as_str())).collect()).unwrap_or_default();
        let set = out.entry(file.clone()).or_default();
        for (key, e) in ents {
            if transly_core::js::trim(&e.target).is_empty() {
                continue;
            }
            match e.src.as_deref().or_else(|| old.get(key.as_str()).copied()) {
                Some(s) => {
                    set.insert(s.to_string());
                }
                None => {
                    set.insert("\0".to_string());
                }
            }
        }
    }
    out
}

fn string_leaves(v: &serde_json::Value, path: &mut String, out: &mut std::collections::HashMap<String, String>) {
    match v {
        serde_json::Value::String(s) => {
            out.insert(path.clone(), s.clone());
        }
        serde_json::Value::Array(a) => {
            for (i, x) in a.iter().enumerate() {
                let n = path.len();
                path.push_str(&format!("[{i}]"));
                string_leaves(x, path, out);
                path.truncate(n);
            }
        }
        serde_json::Value::Object(m) => {
            for (k, x) in m {
                let n = path.len();
                path.push('.');
                path.push_str(k);
                string_leaves(x, path, out);
                path.truncate(n);
            }
        }
        _ => {}
    }
}

/// Файл гри новіший за резервну копію оригіналу? Так, коли в ньому змінилися (чи з'явилися) рядки, яких наш переклад не торкався: нашу збірку
/// такі зміни не пояснюють, значить, гру оновили. Запису про те, що ми писали в цей файл, може не бути (стара збірка іншої програми), тому
/// судимо за самими рядками. `explained` — оригінали рядків, що мають переклад: їхня заміна в файлі — наша.
pub(crate) fn live_is_newer(saved: &str, live: &str, explained: Option<&std::collections::HashSet<String>>) -> bool {
    if explained.is_some_and(|e| e.contains("\0")) {
        return false;
    }
    let (Ok(a), Ok(b)) = (serde_json::from_str::<serde_json::Value>(saved), serde_json::from_str::<serde_json::Value>(live)) else { return false };
    let (mut ma, mut mb) = (std::collections::HashMap::new(), std::collections::HashMap::new());
    string_leaves(&a, &mut String::new(), &mut ma);
    string_leaves(&b, &mut String::new(), &mut mb);
    if ma.len() != mb.len() {
        return true;
    }
    ma.iter().any(|(path, old)| match mb.get(path) {
        None => true,
        Some(new) => new != old && !explained.is_some_and(|e| e.contains(old)),
    })
}

/// Ширина вікна гри й розмір шрифту з `System.json` (`advanced.screenWidth`, `advanced.fontSize`; є в RPG Maker MV 1.6+ і MZ).
fn game_px_of(raw: &[(String, String)]) -> Option<(i64, i64)> {
    let text = &raw.iter().find(|(n, _)| n.rsplit('/').next() == Some("System.json"))?.1;
    let adv = serde_json::from_str::<serde_json::Value>(text).ok()?.get("advanced")?.clone();
    let n = |k: &str| adv.get(k).and_then(|v| v.as_f64()).filter(|f| f.is_finite() && *f > 0.0).map(|f| f.round() as i64);
    Some((n("screenWidth").unwrap_or(816).clamp(320, 4096), n("fontSize").unwrap_or(28).clamp(10, 96)))
}

/// Вікно й шрифт гри: `System.json`, а потім те, що задають плагіни (`js/plugins.js`: ширина екрана, розмір шрифту повідомлень) — плагін виконується
/// пізніше й перемагає. Без жодного джерела лишається стандартне вікно MV.
fn game_px_with_plugins(system: Option<(i64, i64)>, hint: transly_platform::ScreenHint) -> Option<(i64, i64)> {
    if hint.width.is_none() && hint.font.is_none() {
        return system;
    }
    let (w, f) = system.unwrap_or((816, 28));
    Some((hint.width.unwrap_or(w).clamp(320, 4096), hint.font.unwrap_or(f).clamp(10, 96)))
}

fn game_files_of(raw: &[(String, String)]) -> Vec<GameFile> {
    raw.iter().map(|(n, t)| if n.to_lowercase().ends_with(".json") { GameFile { name: n.clone(), json: serde_json::from_str(t).unwrap_or(serde_json::Value::Null), text: None } } else { GameFile { name: n.clone(), json: serde_json::Value::Null, text: Some(t.clone()) } }).collect()
}

/// Що й як копіювати з вибраних рядків (запам'ятовується між запусками): оригінал, переклад, ключ, номер рядка;
/// вигляд: 0 — рядками, 1 — таблицею, 2 — для перевірки штучним інтелектом.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CopyOpts {
    pub orig: bool,
    pub tr: bool,
    pub key: bool,
    pub num: bool,
    pub fmt: u8,
}

impl Default for CopyOpts {
    fn default() -> Self {
        CopyOpts { orig: true, tr: true, key: false, num: false, fmt: 0 }
    }
}

impl CopyOpts {
    pub fn load() -> CopyOpts {
        let Some(t) = local_file("copy-opts.txt").and_then(|p| std::fs::read_to_string(p).ok()) else { return CopyOpts::default() };
        let b: Vec<char> = t.trim().chars().collect();
        if b.len() < 5 {
            return CopyOpts::default();
        }
        CopyOpts { orig: b[0] == '1', tr: b[1] == '1', key: b[2] == '1', num: b[3] == '1', fmt: b[4].to_digit(10).map_or(0, |d| d.min(2) as u8) }
    }

    pub fn save(&self) {
        if let Some(p) = local_file("copy-opts.txt") {
            let _ = std::fs::create_dir_all(p.parent().unwrap_or(std::path::Path::new(".")));
            let on = |b: bool| if b { '1' } else { '0' };
            let _ = std::fs::write(p, format!("{}{}{}{}{}", on(self.orig), on(self.tr), on(self.key), on(self.num), self.fmt));
        }
    }
}

/// Скільки живе замок гри без оновлення (мс): вікно, що його тримає, оновлює замок частіше.
const LOCK_TTL_MS: i64 = 120_000;
const LOCK_BEAT_MS: i64 = 45_000;

/// Файл замка гри в теці даних застосунку: назва залежить від шляху до теки гри.
fn game_lock_path(dir: &Path) -> Option<PathBuf> {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    dir.to_string_lossy().to_lowercase().hash(&mut h);
    local_file(&format!("open-{:016x}.lock", h.finish()))
}

/// Чи тримає замок інше вікно: файл «номер процесу, коли оновлено» свіжий і не наш.
fn lock_is_foreign(path: &Path, me: u32, now: i64) -> bool {
    let Ok(t) = std::fs::read_to_string(path) else { return false };
    let mut it = t.split_whitespace();
    let (Some(pid), Some(at)) = (it.next().and_then(|p| p.parse::<u32>().ok()), it.next().and_then(|a| a.parse::<i64>().ok())) else { return false };
    pid != me && now - at < LOCK_TTL_MS
}

fn write_lock(path: &Path, me: u32, now: i64) {
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let _ = std::fs::write(path, format!("{me} {now}"));
}

pub(crate) fn local_file(name: &str) -> Option<PathBuf> {
    plugins_dir().and_then(|p| p.parent().map(|d| d.join(name)))
}

/// Остання відкрита гра (тека) з файлу `path`; `None`, коли файлу немає чи теки вже нема.
pub(crate) fn read_last_game(path: &Path) -> Option<PathBuf> {
    let t = std::fs::read_to_string(path).ok()?;
    let p = PathBuf::from(t.trim());
    p.is_dir().then_some(p)
}

/// Запам'ятати теку гри, щоб після перезапуску (зокрема після оновлення) вона відкрилась сама.
pub(crate) fn write_last_game(path: &Path, dir: &Path) {
    let _ = std::fs::create_dir_all(path.parent().unwrap_or(Path::new(".")));
    let _ = std::fs::write(path, dir.to_string_lossy().as_bytes());
}

/// Показує файл у провіднику системи (виділеним, де це можливо).
pub(crate) fn reveal_in_explorer(path: &Path) {
    #[cfg(target_os = "windows")]
    {
        let _ = std::process::Command::new("explorer").arg(format!("/select,{}", path.display())).spawn();
    }
    #[cfg(target_os = "macos")]
    {
        let _ = std::process::Command::new("open").arg("-R").arg(path).spawn();
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        let dir = if path.is_dir() { path } else { path.parent().unwrap_or(path) };
        let _ = std::process::Command::new("xdg-open").arg(dir).spawn();
    }
}

/// Назва гри для списків: за текою («MyGame/data» → «MyGame»).
pub(crate) fn game_title(dir: &Path) -> String {
    let n = name_from_folder(&dir.to_string_lossy());
    if n.is_empty() { dir.file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default() } else { n }
}

/// Скільки недавніх ігор пам'ятаємо.
pub(crate) const RECENT_MAX: usize = 8;

/// Недавні ігри з файлу `path` (по теці в рядку): лише наявні теки, без повторів.
pub(crate) fn read_recent(path: &Path) -> Vec<PathBuf> {
    let t = std::fs::read_to_string(path).unwrap_or_default();
    let mut out: Vec<PathBuf> = Vec::new();
    for l in t.lines().map(str::trim).filter(|l| !l.is_empty()) {
        let p = PathBuf::from(l);
        if p.is_dir() && !out.contains(&p) {
            out.push(p);
        }
    }
    out.truncate(RECENT_MAX);
    out
}

/// Ставить `dir` першою в списку недавніх (без повторів, не більше `RECENT_MAX`).
pub(crate) fn bump_recent(list: &mut Vec<PathBuf>, dir: &Path) {
    list.retain(|p| p != dir);
    list.insert(0, dir.to_path_buf());
    list.truncate(RECENT_MAX);
}

pub(crate) fn write_recent(path: &Path, list: &[PathBuf]) {
    let _ = std::fs::create_dir_all(path.parent().unwrap_or(Path::new(".")));
    let _ = std::fs::write(path, list.iter().map(|p| p.to_string_lossy().to_string()).collect::<Vec<_>>().join("\n"));
}

/// Недавні ігри з теки даних програми (у тестах їх немає).
pub(crate) fn recent_games() -> Vec<PathBuf> {
    local_file("recent-games.txt").map(|p| read_recent(&p)).unwrap_or_default()
}

/// Остання відкрита гра в теці даних програми (у тестах її немає).
pub(crate) fn last_game() -> Option<PathBuf> {
    read_last_game(&local_file("last-game.txt")?)
}

/// Тека установлених плагінів у теці даних користувача.
fn plugins_dir() -> Option<PathBuf> {
    if cfg!(test) {
        return None;
    }
    let base = std::env::var_os("LOCALAPPDATA").or_else(|| std::env::var_os("XDG_DATA_HOME")).map(PathBuf::from).or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local").join("share")))?;
    Some(base.join("Transly").join("plugins"))
}

/// Налаштування реле-синхронізації: лежать окремо від проєкту, у теці даних програми (`relay.json`).
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct RelayCfg {
    pub url: String,
    pub passphrase: String,
    /// Як часто синхронізувати само, хвилин (0 — лише вручну).
    #[serde(rename = "everyMin")]
    pub every_min: u32,
    pub last: i64,
}

impl RelayCfg {
    fn path() -> Option<PathBuf> {
        plugins_dir().and_then(|p| p.parent().map(|d| d.join("relay.json")))
    }

    pub fn load() -> RelayCfg {
        Self::path().and_then(|p| std::fs::read_to_string(p).ok()).and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
    }

    pub fn save(&self) {
        if let Some(p) = Self::path() {
            let _ = std::fs::create_dir_all(p.parent().unwrap_or(Path::new(".")));
            let _ = std::fs::write(p, serde_json::to_string_pretty(self).unwrap_or_default());
        }
    }

    pub fn configured(&self) -> bool {
        transly_platform::relay::url_problem(&self.url).is_none() && self.passphrase.chars().count() >= 8
    }
}

/// Скільки записів бази (предмети, зброя, броня, навички) мають і опис, і текст у примітці до першого тегу: ознака гри, де плагін дописує опис із примітки.
fn note_lead_count(raw: &[(String, String)]) -> usize {
    let mut n = 0;
    for (name, text) in raw {
        let base = name.rsplit('/').next().unwrap_or(name);
        if !matches!(base, "Items.json" | "Weapons.json" | "Armors.json" | "Skills.json") || !text.contains("\"note\"") {
            continue;
        }
        let Ok(serde_json::Value::Array(rows)) = serde_json::from_str::<serde_json::Value>(text) else { continue };
        n += rows.iter().filter(|r| r.get("description").and_then(|d| d.as_str()).is_some_and(|d| !d.is_empty()) && r.get("note").and_then(|x| x.as_str()).and_then(transly_core::rpgmaker::note_lead).is_some()).count();
    }
    n
}

/// Скільки таких записів достатньо, щоб увімкнути продовження описів із приміток само.
const NOTE_LEAD_MIN: usize = 3;

/// Параметри витягання рядків за налаштуваннями проєкту. Коли про команди плагінів ще не питали, шукає команди, схожі на текст для гравця
/// (файли розбираються по одному й лише ті, де є код 356): повертає й їхні назви.
fn plugin_options(settings: &serde_json::Map<String, serde_json::Value>, raw: &[(String, String)]) -> (ExtractOptions, Option<Vec<String>>) {
    let mut names: Vec<String> = settings.get("pluginCommands").and_then(|v| v.as_array()).map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default();
    // продовження описів у примітках: вибір проєкту, а коли його ще нема, гра сама показує, що так влаштована (багато предметів із текстом у примітці)
    let note_descriptions = settings.get("noteDescriptions").and_then(|v| v.as_bool()).unwrap_or_else(|| note_lead_count(raw) >= NOTE_LEAD_MIN);
    if settings.get("pluginsAsked").and_then(|v| v.as_bool()).unwrap_or(false) {
        return (ExtractOptions { plugin_commands: names, note_descriptions }, None);
    }
    let mut scan = transly_core::plugins::PluginScan::default();
    for (n, t) in raw {
        if !n.to_lowercase().ends_with(".json") || !t.contains("356") {
            continue;
        }
        if let Ok(json) = serde_json::from_str::<serde_json::Value>(t) {
            scan.add(&GameFile { name: n.clone(), json, text: None });
        }
    }
    let likely: Vec<String> = scan.finish().into_iter().filter(|c| c.likely).map(|c| c.name).collect();
    for n in &likely {
        if !names.contains(n) {
            names.push(n.clone());
        }
    }
    (ExtractOptions { plugin_commands: names, note_descriptions }, Some(likely))
}

/// Знімає префікс `\\?\` довгих шляхів Windows (для показу й порівняння).
fn norm_path_prefix(p: &str) -> String {
    p.strip_prefix(r"\\?\").unwrap_or(p).to_string()
}

/// Файли гри (назва, сирий текст) і рядки, зчитані з теки.
type LoadedDir = (Vec<(String, String)>, Vec<FileView>);
/// Вибір параметрів витягання рядків за прочитаним сирим текстом файлів гри.
type PickOptions<'a> = &'a mut dyn FnMut(&[(String, String)]) -> ExtractOptions;

/// Годинник змін. Строго зростає: дві дії в одну й ту саму мілісекунду (швидкий тест, подвійний клік) мають різний час, інакше при злитті «хто пізніше»
/// нічия лишала б старішу дію (наприклад, знятий внесок, якого щойно надіслали).
/// Індекс слів оригіналів і позиції (файл, рядок) його рядків.
type UsageIndex = (transly_core::termusage::WordIndex, Vec<(usize, usize)>);

/// Що показує меню запуску про останню збірку.
#[derive(Clone, Debug)]
pub enum BuildStatus {
    Never,
    Fresh { when: String },
    Stale { when: String, changed: String, rows: Vec<transly_core::groups::RowRef> },
}

/// Дані картки «Копії»: рядки з таким самим оригіналом.
#[derive(Clone, Debug, PartialEq)]
pub struct CopiesInfo {
    pub others: usize,
    pub fills: usize,
    pub updates: usize,
    pub edited: usize,
    pub is_main: bool,
    pub unlinked: bool,
    /// Чий переклад беруть за зразок, коли це не цей рядок (файл і ключ).
    pub main_ref: Option<String>,
}

/// Набір рядків, на яких зупинено таблицю: назва для підказки й самі рядки (файл, ключ).
#[derive(Clone, Debug)]
pub struct RowsFilter {
    pub title: String,
    rows: std::collections::HashSet<(String, String)>,
    /// Номер набору: щоб кеш видимих рядків бачив, що набір інший, навіть коли назва й розмір ті самі.
    gen: u32,
}

impl RowsFilter {
    pub fn has(&self, file: &str, key: &str) -> bool {
        self.rows.contains(&(file.to_string(), key.to_string()))
    }

    /// Чи є в наборі хоч один рядок цього файлу.
    pub fn touches(&self, file: &str) -> bool {
        self.rows.iter().any(|(f, _)| f == file)
    }
}

/// На якому рядку кожен файл покинули (`rowmemo.ts`): вкладка відкривається там, де зупинився перекладач. Лежить на цьому пристрої (`rowat.json` у теці даних
/// програми), окремо для кожного проєкту, у файл проєкту не потрапляє.
#[derive(Default)]
pub struct RowMemo {
    by_project: std::collections::HashMap<String, std::collections::HashMap<String, String>>,
    /// Що було вибрано в попередньому кадрі: змінилось — запам'ятовуємо.
    last: (Option<usize>, Option<usize>),
    dirty: Option<std::time::Instant>,
}

impl RowMemo {
    fn path() -> Option<PathBuf> {
        plugins_dir().and_then(|p| p.parent().map(|d| d.join("rowat.json")))
    }

    fn load() -> RowMemo {
        let by_project = Self::path().and_then(|p| std::fs::read_to_string(p).ok()).and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
        RowMemo { by_project, ..Default::default() }
    }

    fn save(&self) {
        if let Some(p) = Self::path() {
            let _ = std::fs::create_dir_all(p.parent().unwrap_or(Path::new(".")));
            let _ = std::fs::write(p, serde_json::to_string(&self.by_project).unwrap_or_default());
        }
    }
}

/// Пропозиції конструкцій («take … off»), знайдені у фоновому потоці на легкій копії перекладених рядків; шукаються знову, коли змінились терміни,
/// або (не частіше ніж раз на 10 с) коли змінились рядки, і лише тоді, коли пропозиції хтось просить.
#[derive(Default)]
struct MineCache {
    stamp: u64,
    rev_seen: u64,
    started: Option<std::time::Instant>,
    list: std::sync::Arc<Vec<transly_core::mine::ConstructionSuggestion>>,
    have: bool,
    pending: Option<std::sync::mpsc::Receiver<Vec<transly_core::mine::ConstructionSuggestion>>>,
}

/// Як часто (мс) пропозиції конструкцій шукаються знову, коли змінюються самі рядки.
const MINE_AGAIN: std::time::Duration = std::time::Duration::from_secs(10);
/// Скільки перекладених рядків переглядає пошук конструкцій.
const MINE_ROWS: usize = 20000;

/// Назви з гри в оригіналі рядка з їхнім перекладом, і мовці файлу з числом рядків.
#[cfg(test)]
type NamesInRow = Vec<(transly_core::gamenames::GameName, String)>;
type SpeakerCounts = Vec<(String, usize)>;

/// Що зробив ремонт збігу з пам'яті.
enum MatchRepair {
    Fixed(String),
    /// Збіг відрізняється частиною, якої не вдалося перекласти: підказки нема.
    Drop,
    Keep,
}

/// Підказки зі слів: переклад рядків, складений зі слів, яких навчились (фонова задача, як автословник): (файл, ключ рядка) → (переклад, довіра).
type WordHints = std::collections::HashMap<(String, String), (String, i64)>;

/// Результат фонового розрахунку: підказки зі слів, вивчені слова й переклади частин у дужках.
type WordsOut = (WordHints, transly_core::autofill::WordDict, indexmap::IndexMap<String, String>);

#[derive(Default)]
struct WordsCache {
    stamp: u64,
    rev_seen: u64,
    started: Option<std::time::Instant>,
    map: std::sync::Arc<WordHints>,
    /// Вивчені слова «оригінал → переклад» (малі літери): ними ремонтуються підказки з пам'яті.
    dict: std::sync::Arc<transly_core::autofill::WordDict>,
    /// Вивчені переклади частин у дужках («left arm» → «ліва рука»).
    brackets: std::sync::Arc<indexmap::IndexMap<String, String>>,
    have: bool,
    pending: Option<std::sync::mpsc::Receiver<WordsOut>>,
}

/// Знімок сканування підказок файлу: які рядки вже переглянуто й що для них знайшлося.
#[derive(Default)]
struct HintScan {
    key: Option<(usize, u64)>,
    next: usize,
    found: Vec<(usize, Ghost)>,
    total: usize,
}

/// Автословник: те саме, що `MineCache`, для пар «слово → слово».
#[derive(Default)]
struct AutoCache {
    stamp: u64,
    rev_seen: u64,
    started: Option<std::time::Instant>,
    dict: std::sync::Arc<transly_core::autodict::AutoDict>,
    have: bool,
    pending: Option<std::sync::mpsc::Receiver<transly_core::autodict::AutoDict>>,
}

/// Скільки надісланих і вичитаних рядків переглядає автословник.
const AUTO_ROWS: usize = 60000;

/// Найнижчий збіг пам'яті перекладів, з якого рядок отримує підказку.
pub const HINT_MEMORY_MIN: f64 = 70.0;

/// Скільки рядків проєкту переглядає розрахунок підказок зі слів.
const WORDS_ROWS: usize = 120000;

/// Відкладені пропозиції («Не зараз»): `конструкція:…`, `автословник:…` окремо для кожного проєкту; файл `dismissed.json` у теці даних програми.
#[derive(Default)]
struct Dismissed {
    by_project: std::collections::HashMap<String, std::collections::HashSet<String>>,
}

impl Dismissed {
    fn load() -> Dismissed {
        let by_project = local_file("dismissed.json").and_then(|p| std::fs::read_to_string(p).ok()).and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
        Dismissed { by_project }
    }

    fn save(&self) {
        if let Some(p) = local_file("dismissed.json") {
            let _ = std::fs::create_dir_all(p.parent().unwrap_or(Path::new(".")));
            let _ = std::fs::write(p, serde_json::to_string(&self.by_project).unwrap_or_default());
        }
    }
}

/// Те, що малюється щокадру, а рахується по всіх рядках: кеші за версією змін (`rev`). Без них кадр на 100 тис. рядків займав би десятки мілісекунд.
#[derive(Default)]
struct FrameCaches {
    counts: Option<(u64, std::rc::Rc<Vec<Counts>>)>,
    /// Підказки пам'яті для вибраного рядка: (файл, рядок, версія).
    #[cfg(test)]
    tm: Option<((usize, usize, u64), Vec<TmMatch>)>,
    #[cfg(test)]
    names: Option<((usize, usize, u64), NamesInRow)>,
    speakers: Option<((usize, u64), SpeakerCounts)>,
    /// Примари з однаковим оригіналом для файлу: (файл, версія) → рядок → примара; і примари з пам'яті, що вже порахували для цієї версії (рядок → примара чи нічого).
    twin_ghosts: Option<((usize, u64), GhostMap)>,
    mem_ghosts: Option<(u64, MemGhosts)>,
    /// Останні дії: (версія, хвилина) — «щойно / 5 хв тому» оновлюється раз на хвилину.
    activity: Option<((u64, i64), Vec<ActivityItem>)>,
}

/// Скільки чекати після останньої зміни, перш ніж перераховувати сповіщення (так само, як у вебі): поки перекладач пише, список не смикається й не гальмує.
const INBOX_QUIET: std::time::Duration = std::time::Duration::from_millis(2500);

/// Сповіщення: список пунктів, помилки QA всього проєкту (прохід по рядках іде частинами) і час, коли новини востаннє позначено прочитаними.
#[derive(Default)]
pub struct Inbox {
    /// Готовий список для кнопки-дзвоника.
    pub items: Vec<transly_core::inbox::InboxItem>,
    /// Коли перекладач останнього разу позначив новини прочитаними (мс); нове — те, що пізніше. Лежить у теці даних програми.
    pub seen: i64,
    /// Помилки QA за останнім завершеним проходом.
    errors: Vec<RowRef>,
    /// Для якого стану даних іде прохід: версія змін, кількість файлів.
    stamp: (u64, usize),
    /// Коли дані востаннє змінились: прохід починається, коли минуло `INBOX_QUIET`.
    since: Option<std::time::Instant>,
    /// Де прохід: (файл, рядок); `None`, коли він скінчився або ще не починався.
    at: Option<(usize, usize)>,
    found: Vec<RowRef>,
    qa: Option<transly_core::qa::QaOptions>,
    /// Тека гри, для якої йде прохід: інший проєкт — інший прохід, навіть коли версія змін збіглась.
    dir: Option<PathBuf>,
    /// Чи дані змінились і список треба перерахувати.
    pending: bool,
    /// Лічильник наборів рядків (див. `RowsFilter`).
    gen: u32,
}

impl Inbox {
    fn path() -> Option<PathBuf> {
        plugins_dir().and_then(|p| p.parent().map(|d| d.join("inbox.json")))
    }

    /// Читає час «прочитано»; коли його ще не було, починає рахувати новини від цієї миті (і запам'ятовує її).
    fn load() -> Inbox {
        let saved = Self::path().and_then(|p| std::fs::read_to_string(p).ok()).and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok()).and_then(|v| v.get("seen").and_then(|s| s.as_i64())).filter(|s| *s > 0);
        let ib = Inbox { seen: saved.unwrap_or_else(now_ms), ..Default::default() };
        if saved.is_none() {
            ib.save();
        }
        ib
    }

    fn save(&self) {
        if let Some(p) = Self::path() {
            let _ = std::fs::create_dir_all(p.parent().unwrap_or(Path::new(".")));
            let _ = std::fs::write(p, serde_json::json!({ "seen": self.seen }).to_string());
        }
    }

    /// Скільки пунктів і чи серед них є помилка QA (тоді бейдж червоний).
    #[cfg(test)]
    pub fn badge(&self) -> (usize, bool) {
        (self.items.len(), self.items.iter().any(|i| i.kind == transly_core::inbox::InboxKind::Error))
    }
}

/// Кеш вживання записів: індекс слів (будується один раз на набір рядків) із позиціями рядків і готові числа для поточної версії змін.
#[derive(Default)]
struct UsageCache {
    stamp: usize,
    /// Індекс будується у фоновому потоці (на 100 тис. рядків це майже секунда): `pending` — чим він займається й для якого набору рядків.
    pending: Option<(usize, std::sync::mpsc::Receiver<UsageIndex>)>,
    index: Option<UsageIndex>,
    rev: u64,
    by_term: std::collections::HashMap<String, UsageCounts>,
    /// Записи, переклад яких десь відрізняється від запису (для чипа «Розбіжності»); для `(stamp, rev)`.
    diffs: Option<(usize, u64, std::collections::HashSet<String>)>,
}

/// Скільки рядків має запис і як вони перекладені: як у записі, іншим шляхом, ще без перекладу.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct UsageCounts {
    pub rows: usize,
    pub main: usize,
    pub alt: usize,
    pub other: usize,
    pub none: usize,
}

/// Звідки взято примару: рядок з таким самим оригіналом чи пам'ять перекладів.
#[derive(Clone, Debug, PartialEq)]
pub enum GhostFrom {
    /// Еталон групи однакових оригіналів: файл, ключ і номер рядка в цьому файлі (з 1).
    Twin { file: String, key: String, row: usize },
    /// Найближчий збіг пам'яті перекладів, у відсотках.
    Memory(i64),
    /// Підказка з пам'яті, у якій слово, що відрізняється від збереженого оригіналу, замінено за словником (глосарій, вивчені слова); число — довіра, відсотки.
    MemoryWords(i64),
    /// Переклад, складений зі слів, яких перекладач уже навчив застосунок; число — довіра, відсотки (див. `transly_core::autofill::words_trust`).
    Words(i64),
}

/// Примара: переклад, який можна взяти в порожній рядок, але який не записано в проєкт, поки його не прийняли.
#[derive(Clone, Debug, PartialEq)]
pub struct Ghost {
    pub text: String,
    pub from: GhostFrom,
}

/// Чи переклад-еталон годиться як підказка для рядка з тим самим оригіналом: у ньому є всі коди оригіналу (`\c[2]`…) і його довжина
/// не відрізняється від оригіналу в рази (для коротких оригіналів довжина не перевіряється).
pub(crate) fn twin_sane(source: &str, target: &str) -> bool {
    if !transly_core::controlcodes::missing_codes(source, target).is_empty() {
        return false;
    }
    let (s, t) = (transly_core::controlcodes::display_length(source), transly_core::controlcodes::display_length(target));
    s < 12 || ((t as f32) >= s as f32 * 0.45 && (t as f32) <= s as f32 * 3.0)
}

impl Ghost {
    /// Довіра до підказки, відсотки: повтор 100, пам'ять за збігом, переклад зі слів за найслабшим словом.
    pub fn trust(&self) -> i64 {
        match &self.from {
            GhostFrom::Twin { .. } => 100,
            GhostFrom::Memory(score) => (*score).clamp(0, 100),
            GhostFrom::MemoryWords(t) => (*t).clamp(0, 100),
            GhostFrom::Words(t) => (*t).clamp(0, 100),
        }
    }

    /// Джерело одним словом для підпису біля відсотка: «повтор рядка 1», «пам'ять», «зі слів».
    pub fn source_label(&self, here: &str) -> String {
        match &self.from {
            GhostFrom::Twin { file, row, .. } if file == here => format!("повтор рядка {row}"),
            GhostFrom::Twin { file, row, .. } => format!("повтор {} · рядок {row}", file.trim_end_matches(".json")),
            GhostFrom::Memory(_) => "пам’ять".to_string(),
            GhostFrom::MemoryWords(_) => "пам’ять + слова".to_string(),
            GhostFrom::Words(_) => "зі слів".to_string(),
        }
    }

    /// Коротко, звідки: «як рядок 1», «як Map001 · рядок 3», «пам'ять 82 %». `here` — файл рядка, для якого показано примару.
    pub fn label(&self, here: &str) -> String {
        match &self.from {
            GhostFrom::Twin { file, row, .. } if file == here => format!("як рядок {row}"),
            GhostFrom::Twin { file, row, .. } => format!("як {} · рядок {row}", file.trim_end_matches(".json")),
            GhostFrom::Memory(score) => format!("пам’ять {score} %"),
            GhostFrom::MemoryWords(t) => format!("пам’ять + слова {t} %"),
            GhostFrom::Words(t) => format!("зі слів {t} %"),
        }
    }
}

type GhostMap = std::rc::Rc<std::collections::HashMap<usize, Ghost>>;
type MemGhosts = std::collections::HashMap<(usize, usize), Option<Ghost>>;

/// Що робити, коли фонова збірка скінчиться.
#[derive(Clone)]
pub enum AfterBuild {
    Nothing,
    /// Запустити гру.
    Play,
    /// Покласти в гру тестовий плагін старту зі сцени й запустити гру.
    Jump(String, String),
}

struct BuildDone {
    files: Vec<OutFile>,
    included: usize,
    skipped: usize,
    unsupported: usize,
}

struct BuildJob {
    rx: std::sync::mpsc::Receiver<BuildDone>,
    then: AfterBuild,
}

/// Нитка вивченої пари в одному рядку (для малювання й карток).
#[derive(Clone, Debug)]
pub struct LearnedView {
    pub en: String,
    pub uk: String,
    pub key: String,
    pub rows: usize,
    pub of: usize,
    pub share: f64,
    pub sure: bool,
    /// Де слово в оригіналі й де його відповідник у перекладі (UTF-16); `None` — переклад передає слово інакше.
    pub src: (usize, usize),
    pub dst: Option<(usize, usize)>,
}

/// Рядок групи однакових оригіналів у діалозі «Поширити переклад…».
#[derive(Clone, Debug)]
pub struct LinkItem {
    pub file: String,
    pub key: String,
    /// Слово про стан: «без перекладу», «інший», «змінено пізніше».
    pub state: &'static str,
    /// Змінено пізніше за еталон: за замовчуванням не позначається.
    pub edited: bool,
    /// Вичитано: за замовчуванням не позначається, а після заміни стане чернеткою.
    pub approved: bool,
    pub target: String,
}

/// Усе, що показує діалог «Зв’язані рядки»: оригінал групи, еталон (текст і файл, чи його обрав перекладач) і рядки, які можна оновити.
#[derive(Clone, Debug)]
pub struct LinkSync {
    pub file: String,
    pub key: String,
    pub text: String,
    pub reference: String,
    pub ref_file: String,
    pub main: bool,
    pub items: Vec<LinkItem>,
}

/// Група рядків з однаковим оригіналом (`ctx.links().clusters()` у вебі): текст, скільки рядків, перший рядок (файл, ключ).
#[derive(Clone, Debug)]
pub struct LinkGroup {
    pub text: String,
    pub count: usize,
    pub file: String,
    pub key: String,
}

pub fn now_ms() -> i64 {
    use std::sync::atomic::{AtomicI64, Ordering};
    static LAST: AtomicI64 = AtomicI64::new(0);
    let wall = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64);
    let mut prev = LAST.load(Ordering::Relaxed);
    loop {
        let next = wall.max(prev + 1);
        match LAST.compare_exchange_weak(prev, next, Ordering::Relaxed, Ordering::Relaxed) {
            Ok(_) => return next,
            Err(p) => prev = p,
        }
    }
}

/// Що показує меню складеного рядка.
pub struct LexRowInfo {
    pub lock: bool,
    pub rule_off: bool,
    pub parts: Vec<transly_core::lexrule::Seg>,
    pub texts: Vec<String>,
}

/// Ручні винятки на складеному рядку (динамічний глосарій). Інтерфейс для них (меню на рядку) додається наступним кроком.
#[derive(Clone, Debug, PartialEq)]
pub enum LexAction {
    Lock(bool),
    Detach([usize; 2]),
    Override([usize; 2], String),
    Restore([usize; 2]),
    RuleOff(bool),
}

impl AppState {
    pub fn is_open(&self) -> bool {
        self.project.is_some()
    }

    /// Відкриває папку гри: читає її файли й будує рядки. Повертає число файлів із текстом.
    /// Читає теку гри по одному файлу: у пам'яті лишаються лише рядки й сирий текст файлу (для збірки), а розібраний JSON
    /// (у кілька разів більший за текст) відкидається одразу. Вбудовані формати читає ядро, решта — обробники плагінів.
    fn load_dir(&self, dir: &Path, explained: &std::collections::HashMap<String, std::collections::HashSet<String>>, pick: PickOptions) -> Result<LoadedDir, String> {
        register_picked(&self.roots, &self.picked, dir);
        let d = dir.to_string_lossy().to_string();
        let exts: Vec<String> = self.host.reg.extensions();
        let listed = list_json(&self.roots, &d, Some(exts))?;
        // як у старому застосунку: лише файли з відомим форматом; для RPG Maker перевага папці `data`, коли обрано цілу гру
        // (інакше файли з однаковою назвою з `data1`, резервних тек тощо рахувались би двічі); решта файлів — за відносним шляхом
        // шляхи з платформи мають префікс `\\?\`: для порівняння його знімаємо
        let norm = |t: &str| t.replace('\\', "/").trim_start_matches("//?/").to_string();
        // платформа віддає канонічні шляхи (довгі імена, `\?\`): корінь теж канонічний, інакше на Windows із короткими іменами (RUNNER~1) префікс не знімався б
        let root_n = norm(&std::fs::canonicalize(dir).map(|p| p.to_string_lossy().to_string()).unwrap_or_else(|_| d.clone()));
        let rel = |path: &str| -> String {
            let p = norm(path);
            p.strip_prefix(root_n.as_str()).unwrap_or(&p).trim_start_matches('/').to_string()
        };
        let is_rpg = |n: &str| transly_core::engine::format_of(n) == Some("rpgmaker");
        let mut items: Vec<(String, String, Option<String>)> = Vec::new(); // (назва в проєкті, шлях, оригінал)
        let readable: Vec<&transly_platform::JsonFile> = listed.iter().filter(|f| transly_core::engine::format_of(&f.name).is_some() || self.host.reg.handler_of(&f.name).is_some()).collect();
        let rpg: Vec<&transly_platform::JsonFile> = readable.iter().copied().filter(|f| is_rpg(&f.name)).collect();
        // файли гри RPG Maker лежать у `data` (чи `www/data`); коли обрано саму теку `data`, вони в корені вибору. Якщо є справжня тека
        // `data`, файли поза нею (зокрема зайві копії в корені від старої збірки) не читаються: вони дублювали б файли й підміняли б
        // оригінали перекладом. Із кількох таких тек (`data` і `www/data`) береться найближча до кореня.
        let dir_of = |f: &transly_platform::JsonFile| -> String { rel(&f.path).rsplit_once('/').map(|(d, _)| d.to_string()).unwrap_or_default() };
        let is_data = |d: &str| d == "data" || d.ends_with("/data");
        let best_data: Option<String> = rpg.iter().map(|f| dir_of(f)).filter(|d| is_data(d)).min_by_key(|d| (d.matches('/').count(), d.clone()));
        let in_data: Vec<&transly_platform::JsonFile> = match &best_data {
            Some(b) => rpg.iter().copied().filter(|f| &dir_of(f) == b).collect(),
            None => rpg.iter().copied().filter(|f| dir_of(f).is_empty()).collect(),
        };
        let mut chosen: Vec<&transly_platform::JsonFile> = if !in_data.is_empty() { in_data } else if !rpg.is_empty() { rpg.clone() } else { readable.clone() };
        // збірка пише туди, звідки прочитано файли гри RPG Maker (а не вгадує теку за `System.json`: у деяких іграх, як-от Fear & Hunger 2, так вона потрапляла в корінь гри, і гра її не бачила)
        *self.data_dir.borrow_mut() = chosen.iter().find(|f| is_rpg(&f.name)).and_then(|f| Path::new(&f.path).parent().map(|p| PathBuf::from(norm_path_prefix(&p.to_string_lossy()))));
        // у грі RPG Maker файли, які бере формат плагіна, лишаються (інші сторонні файли ні)
        if !rpg.is_empty() {
            chosen.extend(readable.iter().copied().filter(|f| !is_rpg(&f.name) && self.host.reg.handler_of(&f.name).is_some()));
        }
        for f in chosen {
            let name = if is_rpg(&f.name) { f.name.clone() } else { rel(&f.path) };
            items.push((name, f.path.clone(), f.orig.clone()));
        }
        // параметри плагінів гри (`js/plugins.js`): тексти меню налаштувань тощо; лежать поза `data`, читаються разом з резервною копією оригіналу
        if !rpg.is_empty() {
            if let Some(pf) = transly_platform::plugins_js_file(&self.roots, &d) {
                items.push((pf.name, pf.path, pf.orig));
            }
        }
        items.sort_by(|a, b| transly_core::collate::locale_compare(&a.0, &b.0));
        let mut raw: Vec<(String, String)> = Vec::new();
        for (name, path, orig) in &items {
            // файл гри міг уже містити переклад (збірка пише в нього): оригінал береться з резервної копії поруч, але якщо гра
            // оновилась і змінила рядки, яких наш переклад не торкався, то новий оригінал — сам файл гри
            let text = match orig {
                Some(o) => {
                    let saved = read_text(&self.roots, o)?;
                    let live = read_text(&self.roots, path)?;
                    // новим оригіналом файл вважається лише коли: запису про нашу збірку в цей файл нема (інакше вирішує він), проєкт знає перекладені рядки
                    // файлу (без цього нашу збірку не відрізнити від оновлення гри) і є рядок, зміну якого наш переклад не пояснює
                    let known = explained.get(name).is_some_and(|e| !e.is_empty() && !e.contains("\0"));
                    let unwritten = || Path::new(path).parent().is_some_and(|d| !transly_platform::read_written(d).contains_key(name.rsplit('/').next().unwrap_or(name)));
                    if saved != live && known && name.to_lowercase().ends_with(".json") && unwritten() && live_is_newer(&saved, &live, explained.get(name)) { live } else { saved }
                }
                None => read_text(&self.roots, path)?,
            };
            raw.push((name.clone(), text));
        }
        let opts = pick(&raw);
        let views = self.build_views(&raw, &opts);
        Ok((raw, views))
    }

    /// Рядки всіх файлів гри з сирого тексту. Вбудовані формати читає ядро, решта — обробники плагінів; `opts` — які команди
    /// плагінів гри (код 356) несуть текст для гравця.
    fn build_views(&self, raw: &[(String, String)], opts: &ExtractOptions) -> Vec<FileView> {
        // назви мап беруться з MapInfos.json: він невеликий, тримається окремо
        let infos: Option<GameFile> = raw.iter().find(|(n, _)| n.rsplit('/').next().unwrap_or(n) == "MapInfos.json").map(|(n, t)| GameFile { name: n.clone(), json: serde_json::from_str(t).unwrap_or(serde_json::Value::Null), text: None });
        let mut views: Vec<FileView> = Vec::new();
        for (name, text) in raw {
            let gf = if name.to_lowercase().ends_with(".json") { GameFile { name: name.clone(), json: serde_json::from_str(text).unwrap_or(serde_json::Value::Null), text: None } } else { GameFile { name: name.clone(), json: serde_json::Value::Null, text: Some(text.clone()) } };
            if transly_core::engine::format_of(name).is_some() {
                let batch: Vec<GameFile> = match &infos {
                    Some(i) if i.name != gf.name => vec![i.clone(), gf],
                    _ => vec![gf],
                };
                views.extend(read_game(&batch, opts).into_iter().filter(|v| &v.name == name));
            } else if let Some(h) = self.host.reg.handler_of(name) {
                let units = h.extract(&gf, opts);
                if !units.is_empty() {
                    views.push(FileView { name: name.clone(), units, label: None });
                }
            }
        }
        views
    }

    /// Команди плагінів, чий текст витягається (налаштування проєкту `pluginCommands`).
    fn extract_options(&self) -> ExtractOptions {
        let names = self.project.as_ref().and_then(|p| p.settings.get("pluginCommands")).and_then(|v| v.as_array()).map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default();
        let note_descriptions = self.note_descriptions_on();
        ExtractOptions { plugin_commands: names, note_descriptions }
    }

    /// Чи тексти з приміток (продовження описів предметів, зброї, броні, навичок) входять у рядки для перекладу.
    pub fn note_descriptions_on(&self) -> bool {
        self.project.as_ref().and_then(|p| p.settings.get("noteDescriptions")).and_then(|v| v.as_bool()).unwrap_or(false)
    }

    /// Вмикає чи вимикає продовження описів із приміток і заново читає рядки гри (переклади лишаються на місцях).
    pub fn set_note_descriptions(&mut self, on: bool) -> String {
        let Some(p) = self.project.as_mut() else { return "Проєкт не відкрито".into() };
        p.settings.insert("noteDescriptions".into(), serde_json::json!(on));
        self.reread_rows("Продовження описів")
    }

    /// Команди плагінів, що трапляються в грі, і чи несуть вони текст (для вікна «Тексти плагінів»).
    pub fn plugin_candidates(&self) -> Vec<transly_core::plugins::PluginCandidate> {
        transly_core::plugins::plugin_candidates(&self.game_files())
    }

    /// Які команди вже вибрано і чи користувача про це питали.
    pub fn plugin_choice(&self) -> (Vec<String>, bool) {
        let st = self.project.as_ref().map(|p| &p.settings);
        let names = st.and_then(|m| m.get("pluginCommands")).and_then(|v| v.as_array()).map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default();
        (names, st.and_then(|m| m.get("pluginsAsked")).and_then(|v| v.as_bool()).unwrap_or(false))
    }

    /// Записує вибір команд і заново читає рядки гри: тексти цих команд з'являються в таблиці (переклади лишаються на місцях).
    pub fn set_plugin_commands(&mut self, names: &[String]) -> String {
        let Some(p) = self.project.as_mut() else { return "Проєкт не відкрито".into() };
        p.settings.insert("pluginCommands".into(), serde_json::json!(names));
        p.settings.insert("pluginsAsked".into(), serde_json::json!(true));
        self.reread_rows("Тексти плагінів")
    }

    /// Заново читає рядки гри за поточними параметрами витягання; нові рядки з'являються, переклади лишаються. Повідомлення про зміну кількості рядків.
    fn reread_rows(&mut self, what: &str) -> String {
        let opts = self.extract_options();
        let before: usize = self.views.iter().map(|v| v.units.len()).sum();
        let cur = self.file.and_then(|f| self.views.get(f).map(|v| v.name.clone()));
        let views = self.build_views(&self.game_raw, &opts);
        let after: usize = views.iter().map(|v| v.units.len()).sum();
        let Some(p) = self.project.as_mut() else { return "Проєкт не відкрито".into() };
        for v in &views {
            let entries = p.files.entry(v.name.clone()).or_default();
            reconcile(&v.units, entries, now_ms());
        }
        self.views = views;
        self.snapshot_text = None;
        *self.link_index.borrow_mut() = None;
        *self.links_cache.borrow_mut() = None;
        self.file = cur.and_then(|n| self.views.iter().position(|v| v.name == n)).or(if self.views.is_empty() { None } else { Some(0) });
        self.row = None;
        *self.scene_cache.borrow_mut() = (usize::MAX, None);
        *self.branch_cache.borrow_mut() = None;
        *self.names_cache.borrow_mut() = None;
        self.pics_files.borrow_mut().clear();
        *self.db_cache.borrow_mut() = None;
        *self.auto_limit.borrow_mut() = None;
        self.rev += 1;
        self.dirty = true;
        if after >= before { format!("{what}: рядків у грі стало {after} (було {before})") } else { format!("{what}: рядків стало {after} (було {before}); переклади лишились у проєкті") }
    }

    /// Файли гри для збірки: розбираються з сирого тексту лише коли потрібні й одразу відпускаються.
    pub fn game_files(&self) -> Vec<GameFile> {
        game_files_of(&self.game_raw)
    }

    /// Позначає гру відкритою в цьому вікні; якщо її вже тримає інше вікно Transly, готує попередження (зміни двох вікон можуть перезаписати одна одну).
    fn claim_game_lock(&mut self, dir: &Path) {
        let now = now_ms();
        self.release_game_lock();
        let Some(path) = game_lock_path(dir) else { return };
        let me = std::process::id();
        if lock_is_foreign(&path, me, now) {
            self.lock_warning = Some("Цю гру вже відкрито в іншому вікні Transly. Зміни двох вікон можуть перезаписати одна одну: працюйте в одному".into());
        }
        write_lock(&path, me, now);
        self.game_lock = Some((path, now));
    }

    /// Оновлює замок (раз на кілька секунд), поки гра відкрита.
    pub fn lock_heartbeat(&mut self) {
        let now = now_ms();
        if let Some((path, at)) = self.game_lock.as_mut() {
            if now - *at >= LOCK_BEAT_MS {
                write_lock(path, std::process::id(), now);
                *at = now;
            }
        }
    }

    /// Знімає замок (вихід із застосунку, перехід на іншу гру).
    pub fn release_game_lock(&mut self) {
        if let Some((path, _)) = self.game_lock.take() {
            if !lock_is_foreign(&path, std::process::id(), now_ms()) {
                let _ = std::fs::remove_file(path);
            }
        }
    }

    pub fn open_game(&mut self, dir: &Path) -> Result<usize, String> {
        // правки, ще не записані автозбереженням, не губляться при переході до іншої гри; не вдалося зберегти — нічого не відкриваємо
        if self.project.is_some() && self.dirty {
            self.save_project().map_err(|e| format!("Поточний проєкт не вдалося зберегти ({e}); нову гру не відкрито, щоб не втратити правки"))?;
        }
        let d = dir.to_string_lossy().to_string();
        let name = name_from_folder(&d);
        let name = if name.is_empty() { "Новий проєкт".to_string() } else { name };
        // проєкт, збережений раніше, підхоплюється; рядки, чий оригінал змінився, повертаються в чернетки
        let path = find_project_file(dir);
        let mut unreadable = String::new();
        let mut project = match std::fs::read_to_string(&path) {
            Ok(t) => match deserialize(&t, Some(now_ms())) {
                Ok(p) => p,
                Err(e) => {
                    // нечитний файл ніколи не перезаписується мовчки: копія лишається поруч, а проєкт починається порожнім
                    let keep = path.with_extension(format!("unreadable-{}.json", now_ms()));
                    unreadable = match std::fs::copy(&path, &keep) {
                        Ok(_) => format!("Збережений проєкт не вдалося прочитати ({e}). Його копію збережено: {}", keep.display()),
                        Err(c) => return Err(format!("Збережений проєкт не вдалося прочитати ({e}), а копію зробити не вдалося ({c}). Нічого не змінено")),
                    };
                    empty_project(&name, "en", "uk")
                }
            },
            Err(_) => {
                // новий проєкт: копії (рядки з однаковим оригіналом) заповнюються самі; проєкти, що вже є, лишаються як були («питати»)
                let mut p = empty_project(&name, "en", "uk");
                p.settings.insert("linkMode".into(), serde_json::json!("auto"));
                p
            }
        };
        // назва теки гри — те, як зветься проєкт, поки перекладач не дасть свою (як `noteFolderName` у вебі)
        if !name.is_empty() && project.settings.get("folderName").and_then(|v| v.as_str()) != Some(name.as_str()) {
            project.settings.insert("folderName".into(), serde_json::json!(name));
            project.settings_at = Some(now_ms());
        }
        // команди плагінів із текстом: у проєкті вже обрані, а при першому відкритті (про них ще не питали) беруться схожі на текст для гравця,
        // як у старому застосунку (без цього тексти GabText тощо не потрапили б у таблицю)
        let mut auto: Option<Vec<String>> = None;
        let settings = project.settings.clone();
        let explained = translated_sources(&project);
        let (files, mut views) = self.load_dir(dir, &explained, &mut |raw| {
            let (opts, likely) = plugin_options(&settings, raw);
            auto = likely;
            opts
        })?;
        let mut auto_note = String::new();
        if !settings.contains_key("noteDescriptions") {
            let n = note_lead_count(&files);
            project.settings.insert("noteDescriptions".into(), serde_json::json!(n >= NOTE_LEAD_MIN));
            if n >= NOTE_LEAD_MIN {
                auto_note = format!("Додано продовження описів із приміток предметів ({n}): у цій грі опис дописується з примітки (змінити: Інструменти → Тексти плагінів). ");
            }
        }
        if let Some(likely) = auto {
            let mut chosen: Vec<String> = settings.get("pluginCommands").and_then(|v| v.as_array()).map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default();
            for n in &likely {
                if !chosen.contains(n) {
                    chosen.push(n.clone());
                }
            }
            project.settings.insert("pluginCommands".into(), serde_json::json!(chosen));
            project.settings.insert("pluginsAsked".into(), serde_json::json!(true));
            if !likely.is_empty() {
                auto_note.push_str(&format!("Додано тексти команд плагінів: {} (змінити: Інструменти → Тексти плагінів). ", likely.join(", ")));
            }
        }
        // файл гри міг уже містити наш переклад: оригіналом лишається збережений у проєкті, а не переклад
        let old_snap: Option<indexmap::IndexMap<String, Vec<Unit>>> = project.snapshot.as_ref().and_then(|v| serde_json::from_value(v.clone()).ok());
        let kept = transly_core::workflow::keep_saved_sources(&mut views, &project.files, old_snap.as_ref());
        if kept > 0 {
            auto_note.push_str(&format!("У {kept} рядках файл гри вже містив переклад: оригінал узято зі збереженого в проєкті. "));
        }
        for v in &views {
            if let Some(entries) = project.files.get_mut(&v.name) {
                reconcile(&v.units, entries, now_ms());
            }
        }
        // гра могла оновитися: переклади зіставляються з новими рядками за текстом оригіналу (ключі зсуваються)
        self.claim_game_lock(dir);
        self.scan_game_codes(dir);
        self.last_note = format!("{auto_note}{unreadable}");
        *self.scene_cache.borrow_mut() = (usize::MAX, None);
        *self.branch_cache.borrow_mut() = None;
        *self.names_cache.borrow_mut() = None;
        self.pics_files.borrow_mut().clear();
        *self.auto_limit.borrow_mut() = None;
        // довідкові мови теж слідують за рядками, коли гру оновлено (раніше вони лишались на старих ключах і показувались не до того рядка)
        if let Some(snap) = old_snap.as_ref() {
            let bundle: Option<transly_core::reference::ReferenceBundle> = project.reference.as_ref().and_then(|v| serde_json::from_value(v.clone()).ok());
            if let Some(b) = bundle {
                project.reference = serde_json::to_value(transly_core::reference::rekey(&b, snap, &views)).ok();
            }
        }
        if old_snap.is_some() {
            let plan = plan_ingest(old_snap.as_ref(), &views, &project.files, now_ms());
            if !plan.changes.is_empty() {
                let mut seed = 1u32;
                let mut rand = move || {
                    seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
                    seed >> 8
                };
                commit_rows(&mut project.files, &plan.changes, "rekey", "Ви", now_ms(), None, &mut rand);
            }
            if !ingest_quiet(&plan.report) {
                self.last_note = ingest_note(&plan.report);
            }
        }
        // знімок рядків гри пишеться у файл проєкту лише під час збереження: у пам'яті він удвічі збільшував би проєкт
        project.snapshot = None;
        let n = views.len();
        self.game_px = game_px_with_plugins(game_px_of(&files), transly_platform::plugin_screen_hint(dir));
        self.game_raw = files;
        self.views = views;
        self.snapshot_text = None;
        *self.link_index.borrow_mut() = None;
        *self.links_cache.borrow_mut() = None;
        self.set_project(project);
        self.dir = Some(dir.to_path_buf());
        if let Some(p) = local_file("last-game.txt") {
            write_last_game(&p, dir);
        }
        bump_recent(&mut self.recent, dir);
        if let Some(p) = local_file("recent-games.txt") {
            write_recent(&p, &self.recent);
        }
        self.file = if n > 0 { Some(0) } else { None };
        self.session_start = now_ms();
        self.session_edits = 0;
        self.saved_ms = std::fs::metadata(&path).and_then(|m| m.modified()).ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_millis() as i64);
        self.row = None;
        self.dirty = false;
        self.rev += 1;
        Ok(n)
    }

    pub fn file_names(&self) -> Vec<String> {
        self.views.iter().map(|v| v.name.clone()).collect()
    }

    pub fn row_count(&self, f: usize) -> usize {
        self.views.get(f).map_or(0, |v| v.units.len())
    }

    fn entry(&self, f: usize, r: usize) -> Option<&Entry> {
        let v = self.views.get(f)?;
        self.project.as_ref()?.files.get(&v.name)?.get(&v.units.get(r)?.key)
    }

    /// Для рядка опису предмета (`[N].description`): продовження опису з примітки (`[N].note`) у тому ж файлі: (номер рядка, оригінал, переклад).
    pub fn note_continuation(&self, f: usize, r: usize) -> Option<(usize, String, String)> {
        let v = self.views.get(f)?;
        let id = v.units.get(r)?.key.strip_suffix(".description")?.to_string();
        let key = format!("{id}.note");
        let pos = v.units.iter().position(|u| u.key == key)?;
        Some((pos, v.units[pos].source.clone(), self.target_of(f, pos)))
    }

    pub fn source_of(&self, f: usize, r: usize) -> String {
        self.views.get(f).and_then(|v| v.units.get(r)).map_or(String::new(), |u| u.source.clone())
    }

    pub fn target_of(&self, f: usize, r: usize) -> String {
        self.entry(f, r).map_or(String::new(), |e| e.target.clone())
    }

    pub fn row_view(&self, f: usize, r: usize) -> (String, String, RowStatus) {
        let st = match row_state(self.entry(f, r)) {
            RowState::Untranslated => RowStatus::Untranslated,
            RowState::Draft => RowStatus::Draft,
            RowState::Sent => RowStatus::Sent,
            RowState::Approved => RowStatus::Approved,
        };
        (self.source_of(f, r), self.target_of(f, r), st)
    }

    fn unit(&self, f: usize, r: usize) -> Option<&Unit> {
        self.views.get(f)?.units.get(r)
    }

    fn put(&mut self, f: usize, key_file: String, key: String, e: Entry) {
        // кеші по всіх рядках, вірні для поточної версії, лишаються вірними й для наступної, якщо врахувати саме цей рядок:
        // QA запам'ятовує ключ рядка (див. `file_issues`), індекс пам'яті перекладів міняє одну пару (а не будується з нуля після кожного Enter)
        let carry = {
            let c = self.qa_cache.borrow();
            c.valid && c.f == f && c.rev == self.rev && c.dirty.len() < 200
        };
        let touched = carry.then(|| key.clone());
        let tm_valid = self.tm_cache.borrow().as_ref().is_some_and(|c| c.0 == self.rev);
        let tm_pair = tm_valid.then(|| {
            let source = self.views.get(f).and_then(|v| v.units.iter().find(|u| u.key == key)).map(|u| u.source.clone()).unwrap_or_default();
            let old = self.project.as_ref().and_then(|p| p.files.get(&key_file)).and_then(|m| m.get(&key)).map(|x| x.target.clone()).unwrap_or_default();
            (source, old, key_file.clone(), e.target.clone())
        });
        if let Some(p) = self.project.as_mut() {
            p.files.entry(key_file).or_default().insert(key, e);
        }
        self.rev += 1;
        self.dirty = true;
        if let Some(k) = touched {
            let mut c = self.qa_cache.borrow_mut();
            c.rev = self.rev;
            c.dirty.push(k);
        }
        if let Some((source, old, file, new)) = tm_pair {
            if let Some((rev, idx)) = self.tm_cache.borrow_mut().as_mut() {
                if !old.is_empty() {
                    idx.remove(&TmEntry { s: source.clone(), t: old, src: file.clone() });
                }
                idx.add(TmEntry { s: source, t: new, src: file });
                *rev = self.rev;
            }
        }
    }

    /// Правка перекладу рядка (чернетка).
    pub fn edit(&mut self, f: usize, r: usize, text: &str) {
        let Some(u) = self.unit(f, r).cloned() else { return };
        let name = self.views[f].name.clone();
        if self.entry(f, r).map_or(text.is_empty(), |e| e.target == text) {
            return;
        }
        let now = now_ms();
        let next = edit(self.entry(f, r), &u, text, Stage::Translate, now);
        let next = record_change(self.entry(f, r), &next, "правка", text, &self.who(), now, None);
        self.put(f, name, u.key, next);
        self.session_edits += 1;
    }

    /// Рядки-продовження описів (`[N].note`), чий опис (`[N].description`) є в тому ж файлі: продовження → його опис. Їх показує картка опису.
    pub fn merged_continuations(&self, f: usize) -> std::collections::HashMap<usize, usize> {
        let Some(v) = self.views.get(f) else { return Default::default() };
        if !self.note_descriptions_on() {
            return Default::default();
        }
        let index: std::collections::HashMap<&str, usize> = v.units.iter().enumerate().map(|(i, u)| (u.key.as_str(), i)).collect();
        v.units.iter().enumerate().filter_map(|(i, u)| index.get(format!("{}.description", u.key.strip_suffix(".note")?).as_str()).map(|p| (i, *p))).collect()
    }

    /// Чи ввімкнено автоматичний вибір головного рядка повторів (за замовчуванням так).
    pub fn auto_main_on(&self) -> bool {
        self.project.as_ref().and_then(|p| p.settings.get("autoMain")).and_then(|v| v.as_bool()).unwrap_or(true)
    }

    /// У рядка є повтори, і жоден із них ще не надісланий (це перший переклад у групі).
    fn no_sent_twin(&self, f: usize, r: usize) -> bool {
        let (Some(p), Some(u)) = (self.project.as_ref(), self.unit(f, r)) else { return false };
        let idx = self.links();
        transly_core::links::link_view(p, &idx, &self.views[f].name, &u.key).is_some_and(|v| v.reference.is_none())
    }

    /// Автоматичний головний: перший надісланий рядок групи (`approved == false`) стає головним, а коли інший рядок вичитано
    /// (`approved == true`) — він замінює головного, який ще не вичитаний. Відокремлені рядки не чіпає.
    pub fn auto_main(&mut self, f: usize, r: usize, approved: bool) {
        if !self.auto_main_on() {
            return;
        }
        let Some(u) = self.unit(f, r).cloned() else { return };
        let file = self.views[f].name.clone();
        let Some(p) = self.project.as_ref() else { return };
        let idx = self.links();
        let Some(v) = transly_core::links::link_view(p, &idx, &file, &u.key) else { return };
        if v.rows[v.self_i].state == transly_core::links::LinkState::Unlinked || v.rows[v.self_i].target.trim().is_empty() {
            return;
        }
        let take = match v.main {
            Some(m) if m == v.self_i => false,
            Some(m) => approved && v.rows[m].status != transly_core::model::Status::Appr,
            None => true,
        };
        if !take {
            return;
        }
        let now = now_ms();
        if let Some(p) = self.project.as_mut() {
            transly_core::links::set_main(p, &file, &u.key, &u.source, now);
            self.rev += 1;
            self.dirty = true;
        }
    }

    /// Надсилає рядок і, коли повторам є що отримати, одразу поширює на них переклад (одна дія «Скасувати»). Повертає, скільки повторів оновлено.
    pub fn submit_and_spread(&mut self, f: usize, r: usize, text: &str) -> Result<usize, String> {
        self.submit(f, r, text)?;
        if self.link_mode() == transly_core::links::LinkMode::Off {
            return Ok(0);
        }
        Ok(self.apply_links(f, r, false))
    }

    /// Надсилає рядок на вичитку (з перевіркою QA за правилами ядра).
    pub fn submit(&mut self, f: usize, r: usize, text: &str) -> Result<(), String> {
        let first = self.no_sent_twin(f, r);
        self.edit(f, r, text);
        let Some(u) = self.unit(f, r).cloned() else { return Err("Немає рядка".into()) };
        let name = self.views[f].name.clone();
        let block = self.settings_view().is_none_or(|v| v.block_errors);
        let opts = SubmitOptions { qa: self.qa_options(), block_errors: block };
        match submit(self.entry(f, r), &u, Stage::Translate, now_ms(), &opts) {
            SubmitResult::Ok(e) => {
                let e = record_change(self.entry(f, r), &e, "надіслано", &e.target.clone(), &self.who(), now_ms(), None);
                self.put(f, name, u.key.clone(), e);
                if first {
                    self.auto_main(f, r, false);
                }
                self.after_send_links(f, &u.key);
                Ok(())
            }
            SubmitResult::Err(m) => Err(m),
        }
    }

    /// Вичитує (затверджує) надісланий рядок.
    pub fn approve_row(&mut self, f: usize, r: usize) -> Result<(), String> {
        let Some(u) = self.unit(f, r).cloned() else { return Err("Немає рядка".into()) };
        let name = self.views[f].name.clone();
        let block = self.settings_view().is_none_or(|v| v.block_errors);
        let opts = SubmitOptions { qa: self.qa_options(), block_errors: block };
        match transly_core::workflow::approve_entry(self.entry(f, r), &u, now_ms(), &opts) {
            SubmitResult::Ok(e) => {
                let e = record_change(self.entry(f, r), &e, "вичитано", &e.target.clone(), &self.who(), now_ms(), None);
                self.put(f, name, u.key, e);
                self.auto_main(f, r, true);
                Ok(())
            }
            SubmitResult::Err(m) => Err(m),
        }
    }

    /// Назва мапи («Зал») для файлів `MapNNN`: оригінал рядка `displayName`.
    pub fn map_title(&self, f: usize) -> Option<String> {
        let v = self.views.get(f)?;
        if !v.name.rsplit('/').next()?.starts_with("Map") {
            return None;
        }
        let u = v.units.iter().find(|u| u.key == "displayName")?;
        (!u.source.is_empty()).then(|| u.source.clone())
    }

    pub fn status_of(&self, f: usize, r: usize) -> RowStatus {
        // без копій оригіналу й перекладу (`row_view` їх клонує): це викликається для кожного рядка файлу
        match row_state(self.entry(f, r)) {
            RowState::Untranslated => RowStatus::Untranslated,
            RowState::Draft => RowStatus::Draft,
            RowState::Sent => RowStatus::Sent,
            RowState::Approved => RowStatus::Approved,
        }
    }

    fn refresh_visible(&self, f: usize) {
        let key = (f, Filter::ALL.iter().position(|x| *x == self.filter).unwrap_or(0) as u8, format!("{}\u{1}{}\u{1}{}\u{1}{}", self.search, self.group_filter.clone().unwrap_or_default(), self.speaker_filter.clone().unwrap_or_default(), self.rows_filter.as_ref().map_or(0, |r| r.gen)), self.rev);
        if self.vis.borrow().key == key {
            return;
        }
        let q = self.search.to_lowercase();
        let gen = self.vis.borrow().gen + 1;
        let mut v = Visible { key, gen, ..Default::default() };
        let in_group: Option<std::collections::HashSet<String>> = self.group_filter.as_ref().and_then(|id| {
            let p = self.project.as_ref()?;
            let data = transly_core::groups::GroupData::of(p);
            let name = &self.views.get(f)?.name;
            Some(transly_core::groups::rows_of_group(&data, &self.views, id).into_iter().filter(|r| &r.file == name).map(|r| r.key).collect())
        });
        // рядки із зауваженнями QA рахуються лише коли це потрібно (фільтр «З проблемами» показує число завжди, тож кеш QA греться заздалегідь)
        let bad_rows = Some(self.file_bad_rows(f));
        let name = self.views.get(f).map(|v| v.name.as_str()).unwrap_or_default();
        let listed = self.rows_filter.as_ref().filter(|rf| rf.touches(name));
        for r in 0..self.row_count(f) {
            let st = self.status_of(f, r);
            if let Some(rf) = listed {
                if !self.unit(f, r).is_some_and(|u| rf.has(name, &u.key)) {
                    continue;
                }
            }
            if let Some(set) = &in_group {
                if !self.unit(f, r).is_some_and(|u| set.contains(&u.key)) {
                    continue;
                }
            }
            if let Some(who) = &self.speaker_filter {
                if &self.speaker_of_row(f, r) != who {
                    continue;
                }
            }
            if !q.is_empty() {
                let (src, tgt, _) = self.row_view(f, r);
                let k = self.unit(f, r).map_or("", |u| u.key.as_str());
                if !(src.to_lowercase().contains(&q) || tgt.to_lowercase().contains(&q) || k.to_lowercase().contains(&q)) {
                    continue;
                }
            }
            v.counts[0] += 1;
            v.counts[match st {
                RowStatus::Untranslated => 1,
                RowStatus::Draft => 2,
                RowStatus::Sent => 3,
                RowStatus::Approved => 4,
            }] += 1;
            let has_problem = bad_rows.as_ref().is_some_and(|m| m.contains_key(&r));
            if has_problem {
                v.counts[5] += 1;
            }
            if if self.filter == Filter::Problems { has_problem } else { self.filter.takes(st) } {
                v.rows.push(r);
            }
        }
        // продовження опису з примітки показано в картці самого опису й правиться там, тож окремим рядком воно не показується ні в списку,
        // ні в таблиці, ні у фільтрах і пошуку: якщо під фільтр чи пошук підпало лише продовження, у списку стоїть його опис.
        // Набір рядків (наприклад, із QA чи заміни) показує рядки як є.
        if listed.is_none() {
            let pairs = self.merged_continuations(f);
            if !pairs.is_empty() {
                let rows: std::collections::BTreeSet<usize> = v.rows.iter().map(|r| pairs.get(r).copied().unwrap_or(*r)).collect();
                v.rows = rows.into_iter().collect();
            }
        }
        *self.vis.borrow_mut() = v;
    }

    /// Групи однакових рядків серед видимих рядків файлу (кеш за номером перерахунку).
    fn refresh_groups(&self, f: usize) {
        self.refresh_visible(f);
        let gen = self.vis.borrow().gen;
        {
            let g = self.gidx.borrow();
            if g.gen == gen && g.file == f && gen != 0 {
                return;
            }
        }
        let vis = self.vis.borrow();
        let mut first: std::collections::HashMap<&str, usize> = std::collections::HashMap::new();
        let mut list: Vec<(usize, Vec<usize>)> = Vec::new();
        for &r in &vis.rows {
            let src = self.unit(f, r).map(|u| u.source.as_str()).unwrap_or("");
            if src.trim().is_empty() {
                list.push((r, Vec::new()));
                continue;
            }
            match first.get(src) {
                Some(&i) => list[i].1.push(r),
                None => {
                    first.insert(src, list.len());
                    list.push((r, Vec::new()));
                }
            }
        }
        let mut info = std::collections::HashMap::new();
        for (head, kids) in &list {
            if !kids.is_empty() {
                let n = kids.len() + 1;
                info.insert(*head, (*head, n));
                for k in kids {
                    info.insert(*k, (*head, n));
                }
            }
        }
        *self.gidx.borrow_mut() = GroupIdx { gen, file: f, list, info };
    }

    /// Порядок показу з урахуванням груп (лише коли групування ввімкнено).
    fn refresh_disp(&self, f: usize) {
        self.refresh_groups(f);
        let gen = self.vis.borrow().gen;
        let key = (gen, f, self.group_ver, self.row);
        if self.disp.borrow().key == key && self.disp.borrow().rows.len() + self.disp.borrow().open.len() > 0 {
            return;
        }
        let g = self.gidx.borrow();
        let sel_head = self.row.and_then(|r| g.info.get(&r)).filter(|(h, _)| Some(*h) != self.row).map(|(h, _)| *h);
        let mut d = Disp { key, ..Default::default() };
        d.rows.reserve(self.vis.borrow().rows.len());
        for (head, kids) in &g.list {
            d.rows.push(*head);
            if !kids.is_empty() && (self.group_open.contains(&(f, *head)) || sel_head == Some(*head)) {
                d.open.insert(*head);
                d.rows.extend(kids.iter().copied());
            }
        }
        d.sorted = d.rows.windows(2).all(|w| w[0] < w[1]);
        if !d.sorted {
            d.pos = d.rows.iter().enumerate().map(|(i, r)| (*r, i)).collect();
        }
        *self.disp.borrow_mut() = d;
    }

    pub fn visible_len(&self, f: usize) -> usize {
        if self.group_same {
            self.refresh_disp(f);
            return self.disp.borrow().rows.len();
        }
        self.refresh_visible(f);
        self.vis.borrow().rows.len()
    }

    /// Де рядок `r` серед показаних рядків файлу (до чого прокручувати таблицю); `None`, коли його фільтр ховає чи він у згорнутій групі.
    pub fn visible_pos(&self, f: usize, r: usize) -> Option<usize> {
        if self.group_same {
            self.refresh_disp(f);
            let d = self.disp.borrow();
            return if d.sorted { d.rows.binary_search(&r).ok() } else { d.pos.get(&r).copied() };
        }
        self.refresh_visible(f);
        self.vis.borrow().rows.binary_search(&r).ok()
    }

    /// Показані рядки файлу одним зрізом: для проходу по всіх, без звернення до кешу на кожен рядок.
    pub fn with_visible<R>(&self, f: usize, g: impl FnOnce(&[usize]) -> R) -> R {
        if self.group_same {
            self.refresh_disp(f);
            return g(&self.disp.borrow().rows);
        }
        self.refresh_visible(f);
        g(&self.vis.borrow().rows)
    }

    pub fn visible_at(&self, f: usize, i: usize) -> Option<usize> {
        if self.group_same {
            self.refresh_disp(f);
            return self.disp.borrow().rows.get(i).copied();
        }
        self.refresh_visible(f);
        self.vis.borrow().rows.get(i).copied()
    }

    /// Усі рядки файлу, що проходять фільтр і пошук (разом із прихованими у згорнутих групах): для «позначити все».
    pub fn visible_all(&self, f: usize) -> Vec<usize> {
        self.refresh_visible(f);
        self.vis.borrow().rows.clone()
    }

    /// Скільки рядків файлу проходить фільтр і пошук (разом із прихованими в згорнутих групах).
    pub fn visible_all_len(&self, f: usize) -> usize {
        self.refresh_visible(f);
        self.vis.borrow().rows.len()
    }

    /// До якої групи однакових рядків належить рядок (коли групування ввімкнено й групу видно).
    pub fn group_info(&self, f: usize, r: usize) -> Option<SameGroup> {
        if !self.group_same {
            return None;
        }
        self.refresh_disp(f);
        let (head, n) = *self.gidx.borrow().info.get(&r)?;
        Some(SameGroup { head, n, open: self.disp.borrow().open.contains(&head) })
    }

    /// Розгортає чи згортає групу з першим рядком `head`. Згортаючи групу, у якій вибрано один із прихованих рядків, вибір переходить на перший.
    pub fn toggle_group(&mut self, f: usize, head: usize) {
        let key = (f, head);
        let was_open = self.group_info(f, head).is_some_and(|g| g.open);
        if was_open {
            self.group_open.remove(&key);
            if self.row.is_some_and(|r| r != head && self.gidx.borrow().info.get(&r).is_some_and(|(h, _)| *h == head)) {
                self.row = Some(head);
            }
        } else {
            self.group_open.insert(key);
        }
        self.group_ver += 1;
    }

    /// Розгортає чи згортає всі групи файлу.
    pub fn set_all_groups(&mut self, f: usize, open: bool) {
        self.refresh_groups(f);
        let heads: Vec<usize> = self.gidx.borrow().list.iter().filter(|(_, k)| !k.is_empty()).map(|(h, _)| *h).collect();
        for h in heads {
            if open {
                self.group_open.insert((f, h));
            } else {
                self.group_open.remove(&(f, h));
            }
        }
        if !open {
            if let Some(r) = self.row {
                let head = self.gidx.borrow().info.get(&r).map(|(h, _)| *h);
                if let Some(h) = head {
                    self.row = Some(h);
                }
            }
        }
        self.group_ver += 1;
    }

    /// Скільки рядків файлу в кожному фільтрі (за порядком `Filter::ALL`; пошук враховується).
    pub fn filter_counts(&self, f: usize) -> [usize; 6] {
        self.refresh_visible(f);
        self.vis.borrow().counts
    }

    /// Рядки кожного файлу за станами, одним проходом: кеш за `rev` (з нього ж виходять підсумки рядка стану й відсотки дерева файлів).
    pub fn file_counts(&self) -> std::rc::Rc<Vec<Counts>> {
        if let Some((rev, v)) = self.frame_caches.borrow().counts.as_ref() {
            if *rev == self.rev {
                return v.clone();
            }
        }
        let v: Vec<Counts> = self
            .views
            .iter()
            .enumerate()
            .map(|(f, view)| {
                let mut c = Counts { total: view.units.len(), ..Default::default() };
                for r in 0..view.units.len() {
                    match row_state(self.entry(f, r)) {
                        RowState::Draft => c.draft += 1,
                        RowState::Sent => c.sent += 1,
                        RowState::Approved => c.approved += 1,
                        RowState::Untranslated => {}
                    }
                }
                c
            })
            .collect();
        let v = std::rc::Rc::new(v);
        self.frame_caches.borrow_mut().counts = Some((self.rev, v.clone()));
        v
    }

    /// Рядки кожного файлу за станами: усього, чернетки, надіслані, вичитані.
    pub fn file_status_counts(&self) -> std::rc::Rc<Vec<Counts>> {
        self.file_counts()
    }

    /// (усього, перекладено) для кожного файлу.
    pub fn file_progress(&self) -> Vec<(usize, usize)> {
        self.file_counts().iter().map(|c| (c.total, c.draft + c.sent + c.approved)).collect()
    }

    /// Терміни глосарія проєкту.
    pub fn terms(&self) -> Vec<Term> {
        self.project.as_ref().map(|p| p.terms.iter().filter_map(|t| serde_json::from_value(t.clone()).ok()).collect()).unwrap_or_default()
    }

    /// Скільки рядків гри мають слово (за правилами глосарія) і скільки з них вже перекладено інакше, ніж `uk`.
    pub fn term_effect(&self, en: &str, uk: &str) -> (usize, usize) {
        let el = en.trim().to_lowercase();
        if el.is_empty() {
            return (0, 0);
        }
        let (mut all, mut diff) = (0, 0);
        for (f, v) in self.views.iter().enumerate() {
            for (r, u) in v.units.iter().enumerate() {
                if !u.source.to_lowercase().contains(&el) || term_ranges_in(&prepare_text(&u.source), en).is_empty() {
                    continue;
                }
                all += 1;
                let t = self.entry(f, r).map(|e| e.target.clone()).unwrap_or_default();
                if !t.trim().is_empty() && term_ranges_in(&prepare_text(&t), uk).is_empty() {
                    diff += 1;
                }
            }
        }
        (all, diff)
    }

    fn term_skip_key(&self, f: usize, r: usize, en: &str) -> Option<String> {
        let v = self.views.get(f)?;
        Some(format!("{}|{}|{}", v.name, v.units.get(r)?.key, en.trim().to_lowercase()))
    }

    /// Чи слово позначено «не термін тут» у цьому рядку (виняток зберігається локально, як відкладені пропозиції).
    pub fn is_term_skipped(&self, f: usize, r: usize, en: &str) -> bool {
        self.term_skip_key(f, r, en).is_some_and(|k| self.is_dismissed("termskip", &k))
    }

    /// «Не термін тут»: у цьому рядку слово не підкреслюється й QA не вимагає для нього переклад із глосарія.
    pub fn skip_term_here(&mut self, f: usize, r: usize, en: &str) -> String {
        let Some(k) = self.term_skip_key(f, r, en) else { return String::new() };
        self.dismiss("termskip", &k);
        self.rev += 1;
        format!("Готово. «{}» у цьому рядку більше не вважається терміном", en.trim())
    }

    fn drop_skipped_terms(&self, f: usize, r: usize, v: &mut Vec<Issue>) {
        v.retain(|i| {
            if i.key != "term" && i.key != "term-ban" {
                return true;
            }
            let en = i.message.split_once('«').and_then(|(_, t)| t.split_once('»')).map(|(en, _)| en.to_string());
            !en.is_some_and(|en| self.is_term_skipped(f, r, &en))
        });
    }

    /// Забороняє переклад `bad` для терміна `en`: QA підсвічує його в перекладах рядків із цим словом.
    pub fn ban_term_translation(&mut self, en: &str, bad: &str) -> String {
        let Some(p) = self.project.as_mut() else { return "Проєкт не відкрито".into() };
        match ban_translation(p, en, bad.trim(), now_ms()) {
            None => "Спершу додайте слово до глосарія, тоді його переклад можна заборонити".into(),
            Some(false) => "Цей переклад уже заборонено".into(),
            Some(true) => {
                self.rev += 1;
                self.dirty = true;
                format!("Додано заборону. «{}» для «{}» тепер підсвічує QA", bad.trim(), en.trim())
            }
        }
    }

    /// Пара «слово → переклад» для слова з клітинки таблиці: зі слова оригіналу (`en`) переклад беремо з глосарія чи вивчених пар рядка,
    /// зі слова перекладу (`uk`) — слово оригіналу тим самим шляхом. Чого не знайдено, те порожнє.
    pub fn pair_for_word(&self, f: usize, r: usize, en: Option<&str>, uk: Option<&str>) -> (String, String) {
        let terms = self.terms();
        let low = |s: &str| s.trim().to_lowercase();
        if let Some(en) = en {
            let known = terms.iter().find(|t| low(&t.en) == low(en)).map(|t| t.uk.clone()).or_else(|| self.learned_threads(f, r, &self.target_of(f, r)).into_iter().find(|l| low(&l.en) == low(en)).map(|l| l.uk));
            return (en.trim().to_string(), known.unwrap_or_default());
        }
        let uk = uk.unwrap_or_default();
        let known = terms.iter().find(|t| low(&t.uk) == low(uk)).map(|t| t.en.clone()).or_else(|| self.learned_threads(f, r, &self.target_of(f, r)).into_iter().find(|l| low(&l.uk) == low(uk)).map(|l| l.en));
        (known.unwrap_or_default(), uk.trim().to_string())
    }

    /// Додає термін із редактора й розповідає про наслідки: скільки рядків мають слово й скільки з них перекладено інакше.
    pub fn add_term_from_editor(&mut self, en: &str, uk: &str) -> String {
        let (en, uk) = (en.trim(), uk.trim());
        let had = self.terms().iter().any(|t| t.en.trim().to_lowercase() == en.to_lowercase());
        let msg = self.add_term(en, uk);
        if msg == "Такий термін уже є" || msg == "Потрібні обидва слова" {
            return msg;
        }
        let (all, diff) = self.term_effect(en, uk);
        let head = if had { "Термін змінено" } else { "Додано термін" };
        let tail = if diff > 0 { format!(", у {diff} із них перекладено інакше (Інструменти → Оновити за глосарієм)") } else { String::new() };
        format!("{head}. «{en} → {uk}»: у проєкті {} із цим словом{tail}", transly_core::plural::plural(all as i64, ["рядок", "рядки", "рядків"]))
    }

    /// Записи глосарія з усіма полями (категорія, примітка, рід, час зміни).
    pub fn glossary_terms(&self) -> Vec<transly_core::glossary::GlossaryTerm> {
        self.project.as_ref().map(|p| p.terms.iter().filter_map(|t| serde_json::from_value(t.clone()).ok()).collect()).unwrap_or_default()
    }

    /// Додає чи змінює термін. Повертає повідомлення для рядка стану.
    pub fn add_term(&mut self, en: &str, uk: &str) -> String {
        let prev: Option<Term> = self.terms().into_iter().find(|t| t.en.trim().to_lowercase() == en.trim().to_lowercase());
        if prev.as_ref().is_some_and(|t| t.uk.trim() == uk.trim()) {
            return "Такий термін уже є".into();
        }
        let form = TermForm { en: en.into(), uk: uk.into(), ..Default::default() };
        self.save_term_form(&form, prev.as_ref().map(|t| t.en.as_str()))
    }

    /// Зберігає запис за формою: новий (`was` = None) або зміна наявного (`was` — його первісне слово). Повідомлення для рядка стану.
    pub fn save_term_form(&mut self, form: &TermForm, was: Option<&str>) -> String {
        let prev: Option<Term> = was.and_then(|w| self.terms().into_iter().find(|t| t.en.trim().to_lowercase() == w.trim().to_lowercase()));
        let Some(p) = self.project.as_mut() else { return "Проєкт не відкрито".into() };
        // слово, що вже є в глосарії, редагується (інший переклад замінює старий), а не відхиляється
        let res = save_term(p, form, now_ms(), was);
        self.rev += 1;
        self.dirty = true;
        match res {
            Some(SaveResult::Added) => "Термін додано".into(),
            Some(SaveResult::Changed) => {
                let alt = prev.as_ref().and_then(|t| t.alt.clone()).unwrap_or_default();
                let next = self.terms().into_iter().find(|t| t.en.trim().to_lowercase() == form.en.trim().to_lowercase());
                if let (Some(pv), Some(nx)) = (prev, next) {
                    let nalt = nx.alt.clone().unwrap_or_default();
                    self.last_term_change = transly_core::termsync::term_change(
                        Some(&transly_core::termsync::TermRendering { en: &pv.en, uk: &pv.uk, alt: &alt }),
                        &transly_core::termsync::TermRendering { en: &nx.en, uk: &nx.uk, alt: &nalt },
                    );
                }
                let found = self.last_term_change.as_ref().map_or(0, |c| self.term_sync(c).total);
                if found > 0 { format!("Термін змінено. Рядків зі старою формою: {found} (Інструменти → Оновити за глосарієм)") } else { "Термін змінено".into() }
            }
            Some(SaveResult::Exists) => "Такий термін уже є".into(),
            None => "Потрібні обидва слова".into(),
        }
    }

    /// Як запис глосарія вживається в грі (лічильники), або `None`, поки будується індекс слів (він будується у фоні).
    pub fn usage_counts(&self, t: &transly_core::glossary::GlossaryTerm) -> Option<UsageCounts> {
        let stamp = self.views.iter().map(|v| v.units.len()).sum::<usize>() + self.views.len();
        let mut c = self.usage_cache.borrow_mut();
        if c.index.is_some() && c.stamp != stamp {
            c.index = None;
            c.by_term.clear();
            c.diffs = None;
        }
        if c.index.is_none() {
            // набір рядків змінився, а індекс для іншого набору ще будується: його результат не потрібен
            if c.pending.as_ref().is_some_and(|(st, _)| *st != stamp) {
                c.pending = None;
            }
            if c.pending.is_none() {
                let rows: Vec<(String, String, String)> = self.views.iter().flat_map(|v| v.units.iter().map(move |u| (v.name.clone(), u.key.clone(), u.source.clone()))).collect();
                let pos: Vec<(usize, usize)> = self.views.iter().enumerate().flat_map(|(f, v)| (0..v.units.len()).map(move |r| (f, r))).collect();
                let (tx, rx) = std::sync::mpsc::channel();
                std::thread::spawn(move || {
                    let ix = transly_core::termusage::WordIndex::of(rows.iter().map(|(f, k, s)| (f.as_str(), k.as_str(), s.as_str())));
                    let _ = tx.send((ix, pos));
                });
                c.pending = Some((stamp, rx));
            }
            let got = c.pending.as_ref().and_then(|(_, rx)| rx.try_recv().ok());
            if let Some(done) = got {
                c.index = Some(done);
                c.stamp = stamp;
                c.pending = None;
                c.by_term.clear();
            }
        }
        if c.rev != self.rev {
            c.by_term.clear();
            c.rev = self.rev;
        }
        if !c.by_term.contains_key(&t.en) {
            let term = Term { en: t.en.clone(), uk: t.uk.clone(), alt: t.alt.clone(), qa: t.qa, ban: t.ban.clone() };
            let u = c.index.as_ref().map(|(ix, pos)| transly_core::termusage::term_usage_at(ix, |at| pos.get(at).and_then(|&(f, r)| self.entry(f, r)).map(|e| e.target.as_str()), &term));
            if let Some(u) = u {
                c.by_term.insert(t.en.clone(), UsageCounts { rows: u.rows.len(), main: u.main, alt: u.alt, other: u.other, none: u.none });
            }
        }
        c.by_term.get(&t.en).copied()
    }

    /// Скільки рядків гри мають запис глосарія і чи збігається їхній переклад із записом (`usageLine` у вебі):
    /// «2 рядки · усюди як у записі», «3 рядки · 1 інакше», «ще ніде не вживається». Порожньо, поки індекс будується.
    pub fn usage_line(&self, t: &transly_core::glossary::GlossaryTerm) -> String {
        match self.usage_counts(t) {
            None => String::new(),
            Some(u) if u.rows == 0 => "ще ніде не вживається".into(),
            Some(u) => format!("{} · {}", transly_core::plural::plural(u.rows as i64, ["рядок", "рядки", "рядків"]), if u.other > 0 { format!("{} інакше", u.other) } else { "усюди як у записі".to_string() }),
        }
    }

    /// Записи, перекладені десь не так, як у них сказано (чип «Розбіжності»); `None`, поки індекс слів будується.
    pub fn terms_with_differences(&self, terms: &[transly_core::glossary::GlossaryTerm]) -> Option<std::collections::HashSet<String>> {
        let stamp = self.views.iter().map(|v| v.units.len()).sum::<usize>() + self.views.len();
        if let Some((st, rev, set)) = self.usage_cache.borrow().diffs.as_ref() {
            if *st == stamp && *rev == self.rev {
                return Some(set.clone());
            }
        }
        let mut set = std::collections::HashSet::new();
        for t in terms {
            let u = self.usage_counts(t)?;
            if u.other > 0 {
                set.insert(t.en.clone());
            }
        }
        self.usage_cache.borrow_mut().diffs = Some((stamp, self.rev, set.clone()));
        Some(set)
    }

    /// Індекс однакових оригіналів набору рядків (кеш за кількістю рядків і файлів; скидається при відкритті гри).
    pub fn links(&self) -> std::rc::Rc<transly_core::links::LinkIndex> {
        let stamp = self.views.iter().map(|v| v.units.len()).sum::<usize>() + self.views.len();
        let mut c = self.link_index.borrow_mut();
        match c.as_ref() {
            Some((s, idx)) if *s == stamp => idx.clone(),
            _ => {
                let idx = std::rc::Rc::new(transly_core::links::LinkIndex::new(&self.views));
                *c = Some((stamp, idx.clone()));
                idx
            }
        }
    }

    /// Групи рядків з однаковим оригіналом, найбільші першими; `q` — частина тексту. Повертає перші `limit` і скільки їх усього.
    pub fn link_groups(&self, q: &str, limit: usize) -> (Vec<LinkGroup>, usize) {
        let stamp = self.views.iter().map(|v| v.units.len()).sum::<usize>() + self.views.len();
        if self.links_cache.borrow().as_ref().is_none_or(|c| c.0 != stamp) {
            let idx = self.links();
            let mut all: Vec<LinkGroup> = idx.clusters().filter_map(|(text, rows)| rows.first().map(|f| LinkGroup { text: text.clone(), count: rows.len(), file: f.file.clone(), key: f.key.clone() })).collect();
            all.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| a.text.cmp(&b.text)));
            *self.links_cache.borrow_mut() = Some((stamp, all));
        }
        let cache = self.links_cache.borrow();
        let Some((_, all)) = cache.as_ref() else { return (Vec::new(), 0) };
        let q = q.trim().to_lowercase();
        let hits: Vec<&LinkGroup> = all.iter().filter(|g| q.is_empty() || g.text.to_lowercase().contains(&q)).collect();
        (hits.iter().take(limit).map(|g| (*g).clone()).collect(), hits.len())
    }

    /// Скільки груп однакових рядків у проєкті.
    pub fn link_group_count(&self) -> usize {
        self.link_groups("", 0).1
    }

    /// Пошук у пам'яті перекладів за словом: збіги (не більше `limit`) і скільки пар у пам'яті всього.
    pub fn tm_search(&self, q: &str, limit: usize) -> (Vec<TmEntry>, usize) {
        self.ensure_tm();
        let cache = self.tm_cache.borrow();
        match cache.as_ref() {
            Some((_, idx)) => (if q.trim().is_empty() { Vec::new() } else { idx.search(q, limit) }, idx.size()),
            None => (Vec::new(), 0),
        }
    }

    /// Індекс слів для вживання ще будується (інтерфейс тоді перемальовується трохи згодом).
    pub fn usage_pending(&self) -> bool {
        self.usage_cache.borrow().index.is_none()
    }

    /// Видаляє запис глосарія (слід лишається, щоб копія з іншого пристрою не повернулась).
    pub fn remove_glossary_term(&mut self, en: &str) -> String {
        let Some(p) = self.project.as_mut() else { return "Проєкт не відкрито".into() };
        let done = transly_core::termedit::remove_term(p, en, now_ms());
        self.rev += 1;
        self.dirty = true;
        if done { "Запис видалено".into() } else { "Такого запису немає".into() }
    }

    /// Терміни глосарія в оригіналі рядка: (початок, кінець у UTF-16, номер терміна).
    pub fn source_marks(&self, f: usize, r: usize) -> Vec<(usize, usize, usize)> {
        let p = prepare_text(&self.source_of(f, r));
        let mut out = Vec::new();
        for (i, t) in self.terms().iter().enumerate() {
            if self.is_term_skipped(f, r, &t.en) {
                continue;
            }
            for (a, b) in term_ranges_in(&p, &t.en) {
                out.push((a, b, i));
            }
        }
        out.sort();
        out
    }

    /// Примітки QA до тексту рядка за правилами ядра.
    pub fn issues(&self, f: usize, r: usize, text: &str) -> Vec<Issue> {
        let Some(u) = self.unit(f, r) else { return vec![] };
        let mut v = check(&UnitLike::from(u), text, &self.qa_options());
        if !text.is_empty() {
            v.extend(self.host.qa_issues(UnitLike::from(u).kind.as_deref(), &u.source, text));
        }
        self.drop_skipped_terms(f, r, &mut v);
        self.drop_seen_issues(f, r, &mut v);
        v
    }

    /// Примітки, які перекладач уже бачив: проігноровані кнопкою «Лишити так» (`Entry.ign`) і поради вичитаного рядка
    /// (вичитувач їх бачив і затвердив). Помилки лишаються, доки їх не виправлено.
    fn drop_seen_issues(&self, f: usize, r: usize, v: &mut Vec<Issue>) {
        let Some(e) = self.entry(f, r) else { return };
        let approved = row_state(Some(e)) == RowState::Approved;
        let ign = e.ign.clone().unwrap_or_default();
        v.retain(|i| !(i.severity == transly_core::qa::Severity::Warn && (approved || ign.contains(&i.key) || self.is_dismissed("qa", &i.key))));
    }

    /// «Не питати»: порада цього виду більше не показується в жодному рядку проєкту (лежить на цьому пристрої, як і інші відкладені; повертається через «Скинути відкладене»).
    pub fn mute_issue_kind(&mut self, key: &str) {
        self.dismiss("qa", key);
        self.rev += 1;
    }

    /// «Лишити так»: порада QA більше не показується для цього рядка (ключ правила зберігається в `Entry.ign`, зливається об'єднанням).
    pub fn ignore_issue(&mut self, f: usize, r: usize, key: &str) {
        let Some(u) = self.unit(f, r).cloned() else { return };
        let name = self.views[f].name.clone();
        let Some(e) = self.entry(f, r).cloned() else { return };
        let next = transly_core::workflow::set_ignored(&e, key, true, now_ms());
        self.put(f, name, u.key, next);
    }

    /// Збіги з пам'яті перекладів для оригіналу рядка (пари — з перекладених рядків проєкту й імпортованої пам'яті). Індекс
    /// будується раз на зміну даних, а не на кожен кадр.
    fn ensure_tm(&self) {
        if self.tm_cache.borrow().as_ref().is_none_or(|c| c.0 != self.rev) {
            let mut idx = TmIndex::new(false);
            for v in self.views.iter() {
                let Some(ents) = self.project.as_ref().and_then(|p| p.files.get(&v.name)) else { continue };
                for u in &v.units {
                    if let Some(e) = ents.get(&u.key).filter(|e| !e.target.is_empty()) {
                        idx.add(TmEntry { s: u.source.clone(), t: e.target.clone(), src: v.name.clone() });
                    }
                }
            }
            for m in self.project.as_ref().map(|p| p.memory.as_slice()).unwrap_or_default() {
                if let (Some(sv), Some(tv)) = (m.get("s").and_then(|v| v.as_str()), m.get("t").and_then(|v| v.as_str())) {
                    idx.add(TmEntry { s: sv.into(), t: tv.into(), src: "Імпорт".into() });
                }
            }
            *self.tm_cache.borrow_mut() = Some((self.rev, idx));
        }
    }

    #[cfg(test)]
    pub fn tm_matches(&self, f: usize, r: usize) -> Vec<TmMatch> {
        let key = (f, r, self.rev);
        if let Some((k, v)) = self.frame_caches.borrow().tm.as_ref() {
            if *k == key {
                return v.clone();
            }
        }
        let v = self.tm_matches_now(f, r);
        self.frame_caches.borrow_mut().tm = Some((key, v.clone()));
        v
    }

    #[cfg(test)]
    fn tm_matches_now(&self, f: usize, r: usize) -> Vec<TmMatch> {
        self.ensure_tm();
        let own_s = self.source_of(f, r);
        let own_t = self.target_of(f, r);
        let cache = self.tm_cache.borrow();
        let Some((_, idx)) = cache.as_ref() else { return vec![] };
        let mut found = idx.find(&own_s, &FindOpts { min: Some(60.0), limit: Some(40), exclude: None });
        // власний запис рядка не підказка самому собі
        found.retain(|m| !(m.s == own_s && m.t == own_t));
        // однакові пари (оригінал і переклад) з різних рядків — одна підказка, а не шість однакових карток
        let mut seen = std::collections::HashSet::new();
        found.retain(|m| seen.insert((m.s.clone(), m.t.clone())));
        found.truncate(6);
        found
    }

    /// Історія правок рядка, нові першими.
    pub fn history(&self, f: usize, r: usize) -> Vec<HistoryRow> {
        let e = self.entry(f, r);
        history_rows(e.and_then(|e| e.history.as_deref()).unwrap_or(&[]), e.map_or("", |e| e.target.as_str()))
    }

    pub fn threads(&self, f: usize, r: usize) -> Vec<Thread> {
        threads_of(self.entry(f, r).and_then(|e| e.comments.as_deref()))
    }

    pub fn comment(&mut self, f: usize, r: usize, text: &str) {
        let Some(u) = self.unit(f, r).cloned() else { return };
        let name = self.views[f].name.clone();
        let next = add_comment(self.entry(f, r), &self.who(), text, now_ms(), None);
        self.put(f, name, u.key, next);
    }

    /// Відповідь у гілці `parent` (id кореневого коментаря).
    pub fn reply(&mut self, f: usize, r: usize, parent: &str, text: &str) {
        let Some(u) = self.unit(f, r).cloned() else { return };
        let name = self.views[f].name.clone();
        let next = reply_to(self.entry(f, r), parent, &self.who(), text, now_ms());
        self.put(f, name, u.key, next);
    }

    /// Закрити (`on`) чи відкрити знову гілку з коренем `root`.
    pub fn resolve(&mut self, f: usize, r: usize, root: &str, on: bool) {
        let Some(u) = self.unit(f, r).cloned() else { return };
        let Some(e) = self.entry(f, r).cloned() else { return };
        let name = self.views[f].name.clone();
        let next = resolve_thread(&e, root, on, &self.who(), now_ms());
        self.put(f, name, u.key, next);
    }

    /// Змінити текст свого коментаря (час правки запам'ятовується, і в заголовку з'являється «змінено»).
    pub fn edit_comment_text(&mut self, f: usize, r: usize, id: &str, text: &str) {
        let Some(u) = self.unit(f, r).cloned() else { return };
        let Some(e) = self.entry(f, r).cloned() else { return };
        let name = self.views[f].name.clone();
        let next = edit_comment(&e, id, text, now_ms());
        self.put(f, name, u.key, next);
    }

    /// Видалити коментар (запис лишається з позначкою, щоб видалення дійшло до інших пристроїв).
    pub fn remove_comment(&mut self, f: usize, r: usize, id: &str) {
        let Some(u) = self.unit(f, r).cloned() else { return };
        let Some(e) = self.entry(f, r).cloned() else { return };
        let name = self.views[f].name.clone();
        let next = delete_comment(&e, id, now_ms());
        self.put(f, name, u.key, next);
    }

    /// Примітки QA одного рядка: (текст, помилка?). Порожньо для рядка без перекладу.
    fn row_issues(&self, f: usize, r: usize, qa: &transly_core::qa::QaOptions) -> Vec<(String, bool)> {
        let Some(e) = self.entry(f, r).filter(|e| !e.target.is_empty()) else { return Vec::new() };
        let Some(u) = self.unit(f, r) else { return Vec::new() };
        let mut all = check(&UnitLike::from(u), &e.target, qa);
        all.extend(self.host.qa_issues(UnitLike::from(u).kind.as_deref(), &u.source, &e.target));
        self.drop_skipped_terms(f, r, &mut all);
        self.drop_seen_issues(f, r, &mut all);
        all.into_iter().map(|i| (i.message, i.severity == transly_core::qa::Severity::Bad)).collect()
    }

    /// Примітки QA по всіх перекладених рядках файлу: (рядок, текст, помилка?). Файл перевіряється повністю один раз; далі після правки одного рядка
    /// перевіряється лише він, а будь-яка інша зміна (терміни, налаштування, масова дія) скидає кеш.
    pub fn file_issues(&self, f: usize) -> std::rc::Rc<Vec<(usize, String, bool)>> {
        let mut c = self.qa_cache.borrow_mut();
        if !(c.valid && c.f == f && c.rev == self.rev) {
            let qa = self.qa_options();
            let mut rows = std::collections::BTreeMap::new();
            for r in 0..self.row_count(f) {
                let list = self.row_issues(f, r, &qa);
                if !list.is_empty() {
                    rows.insert(r, list);
                }
            }
            *c = QaCache { f, rev: self.rev, valid: true, rows, ..Default::default() };
        } else if !c.dirty.is_empty() {
            let qa = self.qa_options();
            let keys = std::mem::take(&mut c.dirty);
            for key in keys {
                let Some(r) = self.views.get(f).and_then(|v| v.units.iter().position(|u| u.key == key)) else { continue };
                let list = self.row_issues(f, r, &qa);
                if list.is_empty() {
                    c.rows.remove(&r);
                } else {
                    c.rows.insert(r, list);
                }
            }
            c.flat = None;
            c.bad = None;
        }
        if c.flat.is_none() {
            let flat: Vec<(usize, String, bool)> = c.rows.iter().flat_map(|(r, list)| list.iter().map(|(m, bad)| (*r, m.clone(), *bad))).collect();
            c.flat = Some(std::rc::Rc::new(flat));
        }
        c.flat.clone().unwrap_or_default()
    }

    /// Рядки файлу, що мають примітки QA (для червоного трикутника й підсвічення в таблиці).
    pub fn file_bad_rows(&self, f: usize) -> std::rc::Rc<std::collections::HashMap<usize, bool>> {
        let flat = self.file_issues(f);
        let mut c = self.qa_cache.borrow_mut();
        if c.bad.is_none() {
            // рядок → є помилка (а не лише порада)
            let mut m: std::collections::HashMap<usize, bool> = std::collections::HashMap::new();
            for (r, _, bad) in flat.iter() {
                *m.entry(*r).or_insert(false) |= *bad;
            }
            c.bad = Some(std::rc::Rc::new(m));
        }
        c.bad.clone().unwrap_or_default()
    }

    /// Налаштування QA проєкту: допуск довжини й межа рядка.
    pub fn qa_options(&self) -> transly_core::qa::QaOptions {
        let mut qa = default_qa();
        qa.terms = self.terms();
        if let Some(p) = &self.project {
            if let Some(t) = p.settings.get("tolerancePct").and_then(|v| v.as_f64()) {
                qa.tolerance_pct = t;
            }
            let raw = p.settings.get("lineLimit").and_then(|v| v.as_f64()).unwrap_or(0.0);
            let limit = if raw < 0.0 {
                0.0
            } else if raw > 0.0 {
                raw
            } else {
                let mut c = self.auto_limit.borrow_mut();
                *c.get_or_insert_with(|| transly_core::wrap::auto_line_limit(&self.views)) as f64
            };
            qa.line_limit = Some(limit).filter(|l| *l > 0.0);
            qa.wrap = Some(transly_core::wrap::WrapPlan { settings: self.wrap_settings(), limit, disabled: raw < 0.0, measure: self.glyphs().map(transly_core::wrap::measure_from) });
            qa.rules = Some(transly_core::qaconfig::qa_of(p.settings.get("qa")));
        }
        qa
    }

    /// Ім'я перекладача для записів історії.
    pub fn who(&self) -> String {
        self.project.as_ref().and_then(|p| p.settings.get("who")).and_then(|v| v.as_str()).filter(|w| !w.is_empty()).unwrap_or("Ви").to_string()
    }

    /// Як виглядав би проєкт із цими (ще не збереженими) налаштуваннями: (назва, літери значка, відтінок акценту). Не чіпає проєкт.
    pub fn settings_preview(&self, v: &SettingsView) -> (String, String, u32) {
        use transly_core::projname::{icon_letters, title_from, NameSource};
        let from = match v.name_from.as_str() {
            "game" => NameSource::Game,
            "custom" => NameSource::Custom,
            _ => NameSource::Folder,
        };
        let title = title_from(from, &v.title, &v.folder_name, &v.game_title, &v.name);
        // літери рахує ядро за легким проєктом без файлів: назва вже вибрана, лишається лише «свої літери»
        let mut slim = transly_core::project::empty_project(&v.name, &v.source_lang, &v.target_lang);
        slim.settings.insert("nameFrom".into(), serde_json::json!("custom"));
        slim.settings.insert("title".into(), serde_json::json!(title));
        slim.settings.insert("iconText".into(), serde_json::json!(v.icon_text));
        let hue = crate::theme::project_hue(&title, v.hue.map(|h| serde_json::json!(h)).as_ref());
        (title, icon_letters(&slim), hue)
    }

    /// Налаштування, які показує вікно.
    pub fn settings_view(&self) -> Option<SettingsView> {
        let p = self.project.as_ref()?;
        let get = |k: &str| p.settings.get(k);
        Some(SettingsView {
            name: p.name.clone(),
            source_lang: p.source_lang.clone(),
            target_lang: p.target_lang.clone(),
            who: self.who(),
            tolerance_pct: get("tolerancePct").and_then(|v| v.as_f64()).unwrap_or(25.0),
            block_errors: get("blockErrors").and_then(|v| v.as_bool()).unwrap_or(true),
            propagate: get("propagate").and_then(|v| v.as_bool()).unwrap_or(true),
            auto_main: get("autoMain").and_then(|v| v.as_bool()).unwrap_or(true),
            link_mode: match transly_core::links::link_mode_of(Some(&p.settings)) {
                transly_core::links::LinkMode::Ask => "ask",
                transly_core::links::LinkMode::Auto => "auto",
                transly_core::links::LinkMode::Off => "off",
            }
            .to_string(),
            line_limit: get("lineLimit").and_then(|v| v.as_f64()).unwrap_or(0.0),
            name_from: transly_core::projname::name_source_of(p).as_str().to_string(),
            title: get("title").and_then(|v| v.as_str()).unwrap_or("").to_string(),
            icon_text: get("iconText").and_then(|v| v.as_str()).unwrap_or("").to_string(),
            hue: get("hue").and_then(|v| v.as_f64()).map(|h| h.round().clamp(0.0, 359.0) as u32),
            folder_name: get("folderName").and_then(|v| v.as_str()).unwrap_or("").trim().to_string(),
            game_title: transly_core::projname::game_title_of(p.snapshot.as_ref()),
            gh_repo: get("githubRepo").and_then(|v| v.as_str()).unwrap_or("").to_string(),
            gh_branch: get("githubBranch").and_then(|v| v.as_str()).unwrap_or("").to_string(),
            gh_dir: get("githubDir").and_then(|v| v.as_str()).unwrap_or("").to_string(),
            gh_originals: get("githubOriginals").and_then(|v| v.as_bool()).unwrap_or(false),
        })
    }

    pub fn apply_settings(&mut self, v: &SettingsView) {
        let Some(p) = self.project.as_mut() else { return };
        p.name = v.name.clone();
        p.source_lang = v.source_lang.clone();
        p.target_lang = v.target_lang.clone();
        p.settings.insert("who".into(), serde_json::json!(v.who));
        p.settings.insert("tolerancePct".into(), serde_json::json!(v.tolerance_pct));
        p.settings.insert("blockErrors".into(), serde_json::json!(v.block_errors));
        p.settings.insert("propagate".into(), serde_json::json!(v.link_mode != "off"));
        p.settings.insert("linkMode".into(), serde_json::json!(v.link_mode));
        p.settings.insert("autoMain".into(), serde_json::json!(v.auto_main));
        p.settings.insert("lineLimit".into(), serde_json::json!(v.line_limit));
        p.settings.insert("githubRepo".into(), serde_json::json!(v.gh_repo));
        p.settings.insert("githubBranch".into(), serde_json::json!(v.gh_branch));
        p.settings.insert("githubDir".into(), serde_json::json!(v.gh_dir));
        p.settings.insert("githubOriginals".into(), serde_json::json!(v.gh_originals));
        // вигляд: назва (звідки), значок і колір; порожнє й типове не пишеться (як у вебі: `delete st.nameFrom`, `st.title`, `st.iconText`, `st.hue`)
        if v.name_from == "folder" {
            p.settings.remove("nameFrom");
        } else {
            p.settings.insert("nameFrom".into(), serde_json::json!(v.name_from));
        }
        for (key, val) in [("title", v.title.trim().to_string()), ("iconText", v.icon_text.trim().chars().take(2).collect::<String>())] {
            if val.is_empty() {
                p.settings.remove(key);
            } else {
                p.settings.insert(key.into(), serde_json::json!(val));
            }
        }
        match v.hue {
            Some(h) => p.settings.insert("hue".into(), serde_json::json!(h)),
            None => p.settings.remove("hue"),
        };
        p.settings_at = Some(now_ms());
        self.rev += 1;
        self.dirty = true;
    }

    /// Відкриває проєкт зі збереженого файлу (наприклад, із старого застосунку) для поточної гри: переклади, налаштування, тема й
    /// решта беруться з файлу. Проєкт, що був поруч із грою, спершу копіюється в `*.before-open-<час>.json`.
    pub fn open_project_file(&mut self, path: &Path) -> Result<String, String> {
        let dir = self.dir.clone().ok_or("Спершу відкрийте гру")?;
        let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
        let loaded = deserialize(&text, Some(now_ms()))?;
        let name = name_from_folder(&dir.to_string_lossy());
        let target = project_path(&dir, &if name.is_empty() { "Новий проєкт".to_string() } else { name });
        if target.exists() {
            let keep = target.with_extension(format!("before-open-{}.json", now_ms()));
            std::fs::copy(&target, &keep).map_err(|e| format!("Не вдалося зберегти копію поточного проєкту: {e}"))?;
        }
        std::fs::write(&target, text).map_err(|e| e.to_string())?;
        let rows: usize = loaded.files.values().map(|f| f.len()).sum();
        self.open_game(&dir)?;
        Ok(format!("Відкрито проєкт «{}»: збережених рядків {rows}", self.project.as_ref().map_or("", |p| p.name.as_str())))
    }

    /// Зливає проєкт із файлу в поточний (новіша правка кожного рядка виграє). Повертає підсумок.
    pub fn merge_file(&mut self, path: &Path) -> Result<String, String> {
        let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
        let other = deserialize(&text, Some(now_ms()))?;
        let cur = self.project.as_ref().ok_or("Проєкт не відкрито")?;
        let m = transly_core::project::merge_projects(cur, &other, 0);
        let msg = format!("Злито: конфліктів {}{}", m.conflicts.len(), if m.dropped_by_reset > 0 { format!(", відкинуто скиданням {}", m.dropped_by_reset) } else { String::new() });
        self.set_project(m.project);
        self.rev += 1;
        self.dirty = true;
        Ok(msg)
    }

    /// Налаштування синхронізації з GitHub, збережені в проєкті (токен не зберігається ніде).
    pub fn github_settings(&self) -> GithubSettings {
        let get = |k: &str| self.project.as_ref().and_then(|p| p.settings.get(k)).and_then(|v| v.as_str()).unwrap_or("").to_string();
        GithubSettings { repo: get("githubRepo"), branch: get("githubBranch"), dir: get("githubDir"), originals: self.project.as_ref().and_then(|p| p.settings.get("githubOriginals")).and_then(|v| v.as_bool()).unwrap_or(false) }
    }

    /// Починає синхронізацію в окремому потоці (мережа не блокує вікно). Результат забирає `finish_sync`.
    pub fn start_sync(&mut self, token: String) -> Result<(), String> {
        if self.sync_rx.is_some() {
            return Err("Синхронізація вже триває".into());
        }
        let project = self.project.clone().ok_or("Проєкт не відкрито")?;
        let cfg = self.github_settings();
        if cfg.repo.trim().is_empty() {
            return Err("Вкажіть репозиторій у налаштуваннях синхронізації".into());
        }
        if token.trim().is_empty() {
            return Err("Вкажіть токен GitHub".into());
        }
        let state = self.sync_state.clone();
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let mut api = HttpApi::new(token.trim());
            let _ = tx.send(github_sync(&mut api, &cfg, &state, &project, 0, now_ms()));
        });
        self.sync_rx = Some(rx);
        Ok(())
    }

    pub fn syncing(&self) -> bool {
        self.sync_rx.is_some() || self.relay_rx.is_some()
    }

    /// Починає обмін із реле в окремому потоці (мережа не блокує вікно). Результат забирає `finish_sync`.
    pub fn start_relay_sync(&mut self) -> Result<(), String> {
        if self.syncing() {
            return Err("Синхронізація вже триває".into());
        }
        let project = self.project.clone().ok_or("Проєкт не відкрито")?;
        if let Some(p) = transly_platform::relay::url_problem(&self.relay.url) {
            return Err(p.into());
        }
        let keys = transly_platform::relay::derive_keys(&self.relay.passphrase)?;
        let (url, since) = (self.relay.url.trim().to_string(), self.relay.last);
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let mut t = transly_platform::relay::HttpTransport::new(&url);
            let _ = tx.send(transly_platform::relay::sync_once(&mut t, &keys, &project, since, now_ms()));
        });
        self.relay_rx = Some(rx);
        Ok(())
    }

    fn finish_relay(&mut self) -> Option<String> {
        let res = self.relay_rx.as_ref()?.try_recv().ok()?;
        self.relay_rx = None;
        Some(match res {
            Err(e) => e,
            Ok(rep) => {
                let mut parts: Vec<String> = Vec::new();
                if rep.got_snapshot {
                    parts.push("отримано оригінальні рядки".into());
                }
                if rep.conflicts > 0 {
                    parts.push(format!("конфліктів: {} (лишилась новіша правка)", rep.conflicts));
                }
                if rep.dropped_by_reset > 0 {
                    parts.push(transly_core::project::reset_note(rep.dropped_by_reset));
                }
                if let Some(live) = &self.project {
                    // за час запиту перекладач міг друкувати: результат зливається з поточним проєктом, а не замінює його
                    let mut merged = transly_core::session::adopt_synced(live, &rep.project, false);
                    transly_core::stamps::stamp(&mut merged, transly_core::stamps::StampKind::Copy, "синхронізація", now_ms(), None);
                    self.set_project(merged);
                }
                self.relay.last = now_ms();
                self.relay.save();
                self.rev += 1;
                self.dirty = true;
                format!("Синхронізовано{}", if parts.is_empty() { String::new() } else { format!(": {}", parts.join(", ")) })
            }
        })
    }


    /// Забирає результат синхронізації, коли він готовий: зливає з проєктом, яким він став за час запиту.
    /// Завантажує в окремому потоці список версій (комітів) гілки з перекладом. Результат забирає `poll_gh_restore`.
    pub fn start_gh_versions(&mut self, token: String) -> Result<(), String> {
        if self.gh_versions_rx.is_some() {
            return Err("Список версій уже завантажується".into());
        }
        self.project.as_ref().ok_or("Проєкт не відкрито")?;
        let cfg = self.github_settings();
        if cfg.repo.trim().is_empty() {
            return Err("Вкажіть репозиторій у налаштуваннях синхронізації".into());
        }
        if token.trim().is_empty() {
            return Err("Вкажіть токен GitHub".into());
        }
        self.gh_restore = GhRestore { with_glossary: self.gh_restore.with_glossary, ..Default::default() };
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let mut api = HttpApi::new(token.trim());
            let _ = tx.send(github_versions(&mut api, &cfg, 40));
        });
        self.gh_versions_rx = Some(rx);
        Ok(())
    }

    /// Обирає версію зі списку й читає її проєкт у фоні (лише читання з GitHub).
    pub fn pick_gh_version(&mut self, i: usize, token: String) -> Result<(), String> {
        let sha = self.gh_restore.versions.as_ref().and_then(|v| v.get(i)).map(|v| v.sha.clone()).ok_or("Немає такої версії")?;
        let cfg = self.github_settings();
        self.gh_restore.picked = Some(i);
        self.gh_restore.old = None;
        self.gh_restore.summary = None;
        self.gh_restore.armed = false;
        self.gh_restore.error.clear();
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let mut api = HttpApi::new(token.trim());
            let r = github_project_at(&mut api, &cfg, &sha, now_ms());
            let _ = tx.send((sha, r));
        });
        self.gh_old_rx = Some(rx);
        Ok(())
    }

    /// Чи йде мережева робота відновлення (список чи читання версії).
    pub fn gh_restore_busy(&self) -> bool {
        self.gh_versions_rx.is_some() || self.gh_old_rx.is_some()
    }

    /// Забирає результати фонових запитів відновлення; повертає повідомлення про помилку, коли вона є.
    pub fn poll_gh_restore(&mut self) -> Option<String> {
        if let Some(rx) = &self.gh_versions_rx {
            if let Ok(res) = rx.try_recv() {
                self.gh_versions_rx = None;
                match res {
                    Ok(v) => self.gh_restore.versions = Some(v),
                    Err(e) => self.gh_restore.error = e,
                }
            }
        }
        if let Some(rx) = &self.gh_old_rx {
            if let Ok((sha, res)) = rx.try_recv() {
                self.gh_old_rx = None;
                // відповідь для іншої версії, ніж обрана зараз, відкидається
                let current = self.gh_restore.picked.and_then(|i| self.gh_restore.versions.as_ref().and_then(|v| v.get(i))).map(|v| v.sha.clone());
                if current.as_deref() == Some(sha.as_str()) {
                    match res {
                        Ok(old) => {
                            self.gh_restore.summary = self.project.as_ref().map(|p| transly_core::restore::plan_restore(p, &old, now_ms()).1);
                            self.gh_restore.old = Some(Box::new(old));
                        }
                        Err(e) => self.gh_restore.error = e,
                    }
                }
            }
        }
        None
    }

    /// Повертає переклади (і за потреби глосарій) до обраної версії: спершу зберігає й копіює файл проєкту, потім записує зміни однією дією журналу
    /// (рядки можна скасувати). Глосарій і пам'ять скасуванням не повертаються, їх можна взяти з копії.
    pub fn apply_gh_restore(&mut self, with_glossary: bool) -> String {
        let Some(old) = self.gh_restore.old.clone() else { return "Спершу оберіть версію".into() };
        if self.project.is_none() {
            return "Проєкт не відкрито".into();
        }
        let saved = self.save_project();
        let backup = match (&saved, self.dir.as_ref()) {
            (Ok(_), Some(dir)) => {
                let path = folder_project_path(dir);
                let b = path.with_extension(format!("json.bak-github-{}", now_ms()));
                std::fs::copy(&path, &b).ok().map(|_| b)
            }
            _ => None,
        };
        let Some(backup) = backup else { return format!("Відновлення скасовано: не вдалося зберегти копію проєкту перед змінами{}", saved.err().map(|e| format!(" ({e})")).unwrap_or_default()) };
        let now = now_ms();
        let who = self.who();
        let (changes, sum) = {
            let Some(p) = self.project.as_ref() else { return "Проєкт не відкрито".into() };
            transly_core::restore::plan_restore(p, &old, now)
        };
        let mut rand = Self::seeded_rand();
        let id = match self.project.as_mut() {
            Some(p) if !changes.is_empty() => Some(commit_rows(&mut p.files, &changes, "github-restore", &who, now, Some("відновлено з попередньої версії"), &mut rand)),
            _ => None,
        };
        if let Some(id) = id {
            self.note_undo(&id);
        }
        if let (true, Some(p)) = (with_glossary, self.project.as_mut()) {
            transly_core::restore::restore_glossary(p, &old);
        }
        self.rev += 1;
        self.dirty = true;
        *self.ref_cache.borrow_mut() = None;
        self.gh_restore.armed = false;
        self.gh_restore.summary = self.project.as_ref().map(|p| transly_core::restore::plan_restore(p, &old, now_ms()).1);
        format!("Відновлено з попередньої версії: рядків {} у файлах {}{}. Копія проєкту до змін: {}. Рядки можна скасувати («Скасувати»)", sum.rows, sum.files, if with_glossary { ", глосарій і пам’ять повернуто" } else { "" }, backup.display())
    }

    pub fn finish_sync(&mut self) -> Option<String> {
        if let Some(m) = self.finish_relay() {
            return Some(m);
        }
        let res = self.sync_rx.as_ref()?.try_recv().ok()?;
        self.sync_rx = None;
        Some(match res {
            Err(e) => e,
            Ok(rep) => self.adopt(rep),
        })
    }

    fn adopt(&mut self, rep: FilesReport) -> String {
        let msg = format!("Синхронізовано: отримано файлів {}, надіслано {}, конфліктів {}", rep.pulled, rep.pushed, rep.conflicts);
        if let Some(live) = &self.project {
            // за час запиту перекладач міг друкувати: результат зливається з поточним проєктом, а не замінює його
            self.set_project(transly_core::session::adopt_synced(live, &rep.project, false));
        }
        self.sync_state = rep.state;
        self.rev += 1;
        self.dirty = true;
        msg
    }

    /// Застосовує команду плагіна «замінити»: показує, скільки рядків зміниться, і записує однією дією журналу.
    pub fn run_replace(&mut self, steps: &[transly_core::commands::ReplaceStep], apply: bool) -> Result<usize, String> {
        let p = self.project.as_ref().ok_or("Проєкт не відкрито")?;
        let found = transly_core::commands::plan_steps(&self.views, p, steps, 100_000);
        if !apply || found.is_empty() {
            return Ok(found.len());
        }
        let changes: Vec<transly_core::journal::RowChange> = found
            .iter()
            .filter_map(|m| {
                let cur = p.files.get(&m.file)?.get(&m.key)?;
                Some(transly_core::journal::RowChange { file: m.file.clone(), key: m.key.clone(), next: Entry { target: m.after.clone(), mt: now_ms(), ..cur.clone() }, text: m.after.clone(), what: None })
            })
            .collect();
        let who = self.who();
        let mut seed = 7u32;
        let mut rand = move || {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            seed >> 8
        };
        let n = changes.len();
        let p = self.project.as_mut().ok_or("Проєкт не відкрито")?;
        let id = commit_rows(&mut p.files, &changes, "replace", &who, now_ms(), None, &mut rand);
        self.note_undo(&id);
        self.rev += 1;
        self.dirty = true;
        Ok(n)
    }

    /// Додає терміни глосарія плагіна до проєкту.
    pub fn import_plugin_glossary(&mut self, plugin: &str, gid: &str) -> String {
        let Some(p) = self.project.as_mut() else { return "Проєкт не відкрито".into() };
        match self.host.import_glossary(p, plugin, gid, now_ms()) {
            Ok((added, differ)) => {
                self.rev += 1;
                self.dirty = true;
                format!("Додано термінів: {added}{}", if differ > 0 { format!(" (ще {differ} відрізняються від ваших і лишені як є)") } else { String::new() })
            }
            Err(e) => e,
        }
    }

    fn seeded_rand() -> impl FnMut() -> u32 {
        let mut seed = (now_ms() as u32) | 1;
        move || {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            seed >> 8
        }
    }

    /// Надсилає всі чернетки (файлу `only` чи всього проєкту) однією дією журналу; рядки з помилкою QA лишаються.
    pub fn bulk_send(&mut self, only: Option<usize>) -> String {
        self.bulk(only, false)
    }

    /// Затверджує всі надіслані рядки (вичитка) однією дією журналу.
    pub fn bulk_approve(&mut self, only: Option<usize>) -> String {
        self.bulk(only, true)
    }

    /// Надсилає (чернетки) чи вичитує (надіслані) вибрані рядки файлу однією дією журналу.
    pub fn bulk_rows(&mut self, f: usize, rows: &std::collections::HashSet<usize>, approve: bool) -> String {
        self.bulk_in(Some(f), Some(rows), approve)
    }

    /// Чи рядок позначено системним (гра бере його як є: переклад порожній, стан «вичитано»).
    pub fn is_system_row(&self, f: usize, r: usize) -> bool {
        transly_core::progress::is_system(self.entry(f, r))
    }

    /// Позначає вибрані рядки системними (`on`) чи повертає їх у роботу. Рядок із готовим перекладом не чіпається, щоб не втратити переклад.
    /// Одна дія журналу, її можна скасувати.
    pub fn set_system(&mut self, f: usize, rows: &std::collections::HashSet<usize>, on: bool) -> String {
        let now = now_ms();
        let (mut changes, mut has_text, mut same) = (Vec::new(), 0usize, 0usize);
        {
            let Some(p) = self.project.as_ref() else { return "Проєкт не відкрито".into() };
            let Some(v) = self.views.get(f) else { return "Немає файлу".into() };
            let ents = p.files.get(&v.name);
            let mut sorted: Vec<usize> = rows.iter().copied().collect();
            sorted.sort_unstable();
            for r in sorted {
                let Some(u) = v.units.get(r) else { continue };
                let prev = ents.and_then(|m| m.get(&u.key));
                let system = transly_core::progress::is_system(prev);
                if system == on {
                    same += 1;
                    continue;
                }
                if on {
                    if prev.is_some_and(|e| !e.target.is_empty()) {
                        has_text += 1;
                        continue;
                    }
                    let next = transly_core::workflow::mark_system(prev, u, now);
                    changes.push(transly_core::journal::RowChange { file: v.name.clone(), key: u.key.clone(), text: String::new(), next, what: Some("позначено системним: лишається як в оригіналі".into()) });
                } else if let Some(prev) = prev {
                    let next = transly_core::workflow::unmark_system(prev, now);
                    changes.push(transly_core::journal::RowChange { file: v.name.clone(), key: u.key.clone(), text: String::new(), next, what: Some("системний рядок повернуто в роботу".into()) });
                }
            }
        }
        if changes.is_empty() {
            return match (has_text, same) {
                (n, _) if n > 0 => format!("Не позначено: у цих рядках ({n}) уже є переклад. Очистіть переклад, якщо рядок справді системний"),
                (_, n) if n > 0 => if on { "Ці рядки вже системні".into() } else { "Серед вибраних системних рядків нема".into() },
                _ => "Нічого не змінено".into(),
            };
        }
        let n = changes.len();
        let who = self.who();
        let mut rand = Self::seeded_rand();
        let Some(p) = self.project.as_mut() else { return "Проєкт не відкрито".into() };
        let id = commit_rows(&mut p.files, &changes, "system", &who, now, None, &mut rand);
        self.note_undo(&id);
        self.rev += 1;
        self.dirty = true;
        let skipped = if has_text > 0 { format!(", пропущено з перекладом: {has_text}") } else { String::new() };
        if on { format!("Позначено системними: {n}{skipped}. Можна скасувати («Скасувати»)") } else { format!("Повернуто в роботу: {n}. Можна скасувати («Скасувати»)") }
    }

    /// «З пам'яті» на вибраних рядках: у порожні підставляється найближчий збіг із пам'яті перекладів від 70 % (одна дія журналу, її можна скасувати).
    pub fn bulk_memory(&mut self, f: usize, rows: &std::collections::HashSet<usize>) -> String {
        self.ensure_tm();
        let now = now_ms();
        let mut changes = Vec::new();
        {
            let Some(p) = self.project.as_ref() else { return "Проєкт не відкрито".into() };
            let Some(v) = self.views.get(f) else { return "Немає файлу".into() };
            let cache = self.tm_cache.borrow();
            let Some((_, idx)) = cache.as_ref() else { return "Пам'ять перекладів порожня".into() };
            let ents = p.files.get(&v.name);
            let mut sorted: Vec<usize> = rows.iter().copied().collect();
            sorted.sort_unstable();
            for r in sorted {
                let Some(u) = v.units.get(r) else { continue };
                let prev = ents.and_then(|m| m.get(&u.key));
                if prev.is_some_and(|e| !e.target.is_empty()) || transly_core::progress::is_system(prev) {
                    continue;
                }
                let Some(m) = idx.find(&u.source, &FindOpts { min: Some(70.0), limit: Some(1), exclude: None }).into_iter().next() else { continue };
                let next = edit(prev, u, &m.t, Stage::Translate, now);
                changes.push(transly_core::journal::RowChange { file: v.name.clone(), key: u.key.clone(), text: m.t.clone(), next, what: Some(format!("підставлено з пам’яті ({}%)", m.score)) });
            }
        }
        if changes.is_empty() {
            return "Збігів від 70% для порожніх вибраних рядків немає".into();
        }
        let n = changes.len();
        let who = self.who();
        let p = self.project.as_mut().expect("проєкт відкрито");
        let id = commit_rows(&mut p.files, &changes, "memory", &who, now, None, &mut Self::seeded_rand());
        self.note_undo(&id);
        self.rev += 1;
        self.dirty = true;
        format!("Підставлено з пам’яті: {n}")
    }

    fn bulk(&mut self, only: Option<usize>, approve: bool) -> String {
        self.bulk_in(only, None, approve)
    }

    fn bulk_in(&mut self, only: Option<usize>, rows: Option<&std::collections::HashSet<usize>>, approve: bool) -> String {
        let Some(p) = self.project.as_ref() else { return "Проєкт не відкрито".into() };
        let opts = SubmitOptions { qa: self.qa_options(), block_errors: self.settings_view().is_none_or(|v| v.block_errors) };
        let now = now_ms();
        let (mut changes, mut blocked) = (Vec::new(), 0usize);
        let mut approved_at: Vec<(usize, usize)> = Vec::new();
        for (fi, v) in self.views.iter().enumerate() {
            if only.is_some_and(|o| o != fi) {
                continue;
            }
            let Some(ents) = p.files.get(&v.name) else { continue };
            for (ri, u) in v.units.iter().enumerate() {
                if rows.is_some_and(|set| !set.contains(&ri)) {
                    continue;
                }
                let Some(e) = ents.get(&u.key) else { continue };
                let st = row_state(Some(e));
                if (approve && st != RowState::Sent) || (!approve && st != RowState::Draft) {
                    continue;
                }
                let res = if approve { transly_core::workflow::approve_entry(Some(e), u, now, &opts) } else { submit(Some(e), u, Stage::Translate, now, &opts) };
                match res {
                    SubmitResult::Ok(next) => {
                        approved_at.push((fi, ri));
                        changes.push(transly_core::journal::RowChange { file: v.name.clone(), key: u.key.clone(), text: next.target.clone(), next, what: None })
                    }
                    SubmitResult::Err(_) => blocked += 1,
                }
            }
        }
        if changes.is_empty() {
            return if blocked > 0 { format!("Нічого не {}: {blocked} з помилками QA", if approve { "вичитано" } else { "надіслано" }) } else { "Немає рядків для цієї дії".into() };
        }
        let n = changes.len();
        let who = self.who();
        let p = self.project.as_mut().expect("проєкт відкрито");
        let id = commit_rows(&mut p.files, &changes, if approve { "approve" } else { "send" }, &who, now, None, &mut Self::seeded_rand());
        self.note_undo(&id);
        self.rev += 1;
        self.dirty = true;
        // вичитаний рядок повторів стає головним (на великих масових діях не чіпаємо: це по рядку й коштує індексу)
        if approve && approved_at.len() <= 300 {
            for (fi, ri) in approved_at {
                self.auto_main(fi, ri, true);
            }
        }
        format!("{}: {n}{}", if approve { "Вичитано" } else { "Надіслано" }, if blocked > 0 { format!(", з помилками QA лишилось {blocked}") } else { String::new() })
    }

    /// Скасовує найновішу масову дію цього сеансу (далі — попередні; після перезапуску лінія береться з журналу).
    pub fn undo_last(&mut self) -> String {
        let who = self.who();
        let Some(p) = self.project.as_mut() else { return "Проєкт не відкрито".into() };
        if !self.undo.used {
            let ids: Vec<String> = transly_core::journal::journal_batches(&self.views, &p.files, 50).into_iter().map(|b| b.id).collect();
            self.undo.seed(&ids);
        }
        let Some(id) = self.undo.take_undo() else { return "Немає дій для скасування".into() };
        if id.starts_with("glossfile:") {
            self.undo.undone(&id, &id);
            return self.terms_batch_step(&id, true);
        }
        let Some(p) = self.project.as_mut() else { return "Проєкт не відкрито".into() };
        let r = transly_core::journal::undo_journal(&mut p.files, &id, &who, now_ms(), &mut Self::seeded_rand());
        self.undo.undone(&id, &r.batch);
        self.rev += 1;
        self.dirty = true;
        transly_core::journal::undo_report(&r)
    }

    /// Повторює скасоване.
    pub fn redo_last(&mut self) -> String {
        let who = self.who();
        let Some(id) = self.undo.take_redo() else { return "Немає що повторювати".into() };
        if id.starts_with("glossfile:") {
            self.undo.redone(&id, &id);
            return self.terms_batch_step(&id, false);
        }
        let Some(p) = self.project.as_mut() else { return "Проєкт не відкрито".into() };
        let r = transly_core::journal::undo_journal(&mut p.files, &id, &who, now_ms(), &mut Self::seeded_rand());
        self.undo.redone(&id, &r.batch);
        self.rev += 1;
        self.dirty = true;
        transly_core::journal::undo_report(&r)
    }

    /// Пропозиції правил, виведені з перекладених рядків (динамічний глосарій). Рахується з рядків, нічого не зберігає.
    pub fn lex_proposals(&self) -> Vec<transly_core::lexinfer::RuleProposal> {
        let Some(p) = self.project.as_ref() else { return vec![] };
        transly_core::lexinfer::infer(p, &self.views)
    }

    /// Правила проєкту (для показу й вибору).
    pub fn lex_rules(&self) -> Vec<transly_core::lex::Rule> {
        self.project.as_ref().map(|p| transly_core::lex::lex_of(p).rules.into_values().collect()).unwrap_or_default()
    }

    /// Резервна копія файлу проєкту перед першим прийняттям правила: `project.json.bak-glossary-<мс>` поруч.
    fn backup_before_glossary(&self) {
        let Some(dir) = self.dir.as_ref() else { return };
        let path = folder_project_path(dir);
        if path.is_file() && self.project.as_ref().is_some_and(|p| transly_core::lex::lex_of(p).rules.is_empty()) {
            let _ = std::fs::copy(&path, path.with_extension(format!("json.bak-glossary-{}", now_ms())));
        }
    }

    /// Приймає пропозицію: нові записи, правило й прив'язки рядків. **Текст перекладу не змінюється.**
    pub fn lex_adopt(&mut self, prop: &transly_core::lexinfer::RuleProposal) -> String {
        if self.project.is_none() {
            return "Проєкт не відкрито".into();
        }
        self.backup_before_glossary();
        let now = now_ms();
        let mut rand = Self::seeded_rand();
        let id = transly_core::lex::make_id('r', ((rand() as u64) << 16) ^ rand() as u64);
        let a = {
            let p = self.project.as_ref().expect("проєкт відкрито");
            transly_core::lexinfer::prepare_adoption(p, &self.views, prop, &id, now)
        };
        let p = self.project.as_mut().expect("проєкт відкрито");
        if let Err(e) = transly_core::lexinfer::apply_adoption(p, &a, now, &mut rand) {
            return e;
        }
        self.rev += 1;
        self.dirty = true;
        *self.names_cache.borrow_mut() = None;
        format!("Правило «{}» прийнято: прив’язано рядків {}, нових записів {}{}", a.rule.name, a.links.len(), a.terms.len(), if a.skipped.is_empty() { String::new() } else { format!(", без прив’язки {}", a.skipped.len()) })
    }

    /// План оновлення залежних рядків після зміни запису чи правила.
    pub fn lex_refresh_plan(&self, include_proofread: bool) -> transly_core::lexsync::RefreshPlan {
        let Some(p) = self.project.as_ref() else { return Default::default() };
        transly_core::lexsync::refresh(p, &self.views, include_proofread)
    }

    /// Застосовує план оновлення однією дією журналу (її можна скасувати).
    pub fn lex_apply_refresh(&mut self, plan: &transly_core::lexsync::RefreshPlan) -> String {
        if plan.changes.is_empty() {
            return "Нічого оновлювати".into();
        }
        let now = now_ms();
        let who = self.who();
        let n = plan.changes.len();
        let p = self.project.as_mut().expect("проєкт відкрито");
        let id = commit_rows(&mut p.files, &plan.changes, "lexrefresh", &who, now, None, &mut Self::seeded_rand());
        self.note_undo(&id);
        self.rev += 1;
        self.dirty = true;
        format!("Оновлено за глосарієм рядків: {n}")
    }

    /// Складені переклади для неперекладених рядків (за правилами проєкту).
    pub fn lex_generated(&self) -> Vec<transly_core::lexinfer::Generated> {
        let Some(p) = self.project.as_ref() else { return vec![] };
        transly_core::lexinfer::generate(p, &self.views, &|_, _| vec![])
    }

    /// Записує обрані складені переклади чернетками однією дією журналу.
    pub fn lex_apply_generated(&mut self, picked: &[transly_core::lexinfer::Generated]) -> String {
        let now = now_ms();
        let mut changes = Vec::new();
        {
            let Some(p) = self.project.as_ref() else { return "Проєкт не відкрито".into() };
            for g in picked {
                let Some(v) = self.views.iter().find(|v| v.name == g.file) else { continue };
                let Some(u) = v.units.iter().find(|u| u.key == g.key) else { continue };
                let prev = p.files.get(&g.file).and_then(|m| m.get(&g.key));
                if prev.is_some_and(|e| !e.target.trim().is_empty()) {
                    continue; // чужого перекладу не перезаписуємо
                }
                let next = edit(prev, u, &g.text, Stage::Translate, now);
                changes.push(transly_core::journal::RowChange { file: g.file.clone(), key: g.key.clone(), text: g.text.clone(), next, what: None });
            }
        }
        if changes.is_empty() {
            return "Нічого не записано".into();
        }
        let n = changes.len();
        let who = self.who();
        let p = self.project.as_mut().expect("проєкт відкрито");
        let id = commit_rows(&mut p.files, &changes, "lexgen", &who, now, None, &mut Self::seeded_rand());
        self.note_undo(&id);
        self.rev += 1;
        self.dirty = true;
        format!("Складено з частин глосарія: {n} (чернетки)")
    }

    /// Складові рядка, взяті з глосарія, і стан зв'язку (для підкреслення в таблиці). `None`, коли рядок не складений, правило чи оригінал
    /// не збігаються або текст правили руками (тоді підкреслювати нічого).
    pub fn lex_segments(&self, f: usize, r: usize) -> Option<(Vec<transly_core::lexrule::Seg>, transly_core::lex::LinkState)> {
        let p = self.project.as_ref()?;
        let name = &self.views.get(f)?.name;
        let u = self.views.get(f)?.units.get(r)?;
        let e = p.files.get(name)?.get(&u.key)?;
        let c = transly_core::lex::cmp_of(&e.extra)?;
        let rule_id = c.rule.as_deref()?;
        let lex = transly_core::lex::lex_of(p);
        if !lex.rules.get(rule_id).is_some_and(|r| !r.off) {
            return None;
        }
        let res = {
            let mut cache = self.lex_res.borrow_mut();
            if cache.as_ref().is_none_or(|(rev, _)| *rev != self.rev) {
                *cache = Some((self.rev, std::rc::Rc::new(transly_core::lexrule::ProjectResolver::new(p))));
            }
            cache.as_ref().map(|(_, r)| r.clone())?
        };
        let b = transly_core::lexrule::parse(rule_id, &u.source, &lex.rules, res.as_ref())?;
        let (text, segs) = transly_core::lexrule::render_spans(&b, &lex.rules, &c.parts);
        if text != e.target {
            return None;
        }
        Some((segs, transly_core::lex::link_state(&c, &e.target)))
    }

    /// Чи рядок складений із глосарія (має склад).
    pub fn lex_row_composed(&self, f: usize, r: usize) -> bool {
        let (Some(p), Some(v)) = (self.project.as_ref(), self.views.get(f)) else { return false };
        v.units.get(r).and_then(|u| p.files.get(&v.name)?.get(&u.key)).is_some_and(|e| e.extra.contains_key("cmp"))
    }

    /// Для меню рядка: заблокований, правило вимкнене для рядка, складові з їхнім поточним текстом.
    pub fn lex_row_info(&self, f: usize, r: usize) -> Option<LexRowInfo> {
        let (p, v) = (self.project.as_ref()?, self.views.get(f)?);
        let u = v.units.get(r)?;
        let e = p.files.get(&v.name)?.get(&u.key)?;
        let c = transly_core::lex::cmp_of(&e.extra)?;
        let parts = self.lex_row_parts(f, r);
        let texts = parts.iter().map(|s| e.target.chars().skip(s.start).take(s.end - s.start).collect()).collect();
        let rule_off = c.rule.as_ref().is_some_and(|rule| c.off.contains(rule));
        Some(LexRowInfo { lock: c.lock, rule_off, parts, texts })
    }

    /// Складові складеного рядка (для вибору, що від'єднати чи перевизначити).
    pub fn lex_row_parts(&self, f: usize, r: usize) -> Vec<transly_core::lexrule::Seg> {
        let (Some(p), Some(v)) = (self.project.as_ref(), self.views.get(f)) else { return vec![] };
        let Some(u) = v.units.get(r) else { return vec![] };
        transly_core::lexedit::parts_of_row(p, &self.views, &v.name, &u.key).unwrap_or_default()
    }

    /// Ручний виняток на рядку; записується однією дією журналу (її можна скасувати).
    pub fn lex_row_action(&mut self, f: usize, r: usize, action: LexAction) -> String {
        use transly_core::lexedit as ed;
        let now = now_ms();
        let (Some(p), Some(v)) = (self.project.as_ref(), self.views.get(f)) else { return "Проєкт не відкрито".into() };
        let Some(u) = v.units.get(r) else { return "Рядка нема".into() };
        let (file, key) = (v.name.clone(), u.key.clone());
        let res = match &action {
            LexAction::Lock(l) => ed::lock(p, &self.views, &file, &key, *l),
            LexAction::Detach(s) => ed::detach_part(p, &self.views, &file, &key, *s),
            LexAction::Override(s, t) => ed::override_part(p, &self.views, &file, &key, *s, t, now),
            LexAction::Restore(s) => ed::restore_part(p, &self.views, &file, &key, *s, now),
            LexAction::RuleOff(o) => ed::set_rule_off_for_row(p, &self.views, &file, &key, *o),
        };
        let next = match res {
            Ok(n) => n,
            Err(ed::EditError::NotComposed) => return "Цей рядок не складений із глосарія".into(),
            Err(ed::EditError::SourceChanged) => return "Оригінал змінився: склад застарів".into(),
            Err(_) => return "Не вдалося змінити склад рядка".into(),
        };
        let text = next.target.clone();
        let who = self.who();
        let change = transly_core::journal::RowChange { file, key, text, next, what: None };
        let p = self.project.as_mut().expect("проєкт відкрито");
        let id = commit_rows(&mut p.files, &[change], "lexedit", &who, now, None, &mut Self::seeded_rand());
        self.note_undo(&id);
        self.rev += 1;
        self.dirty = true;
        match action {
            LexAction::Lock(true) => "Рядок заблоковано від автоматичних змін".into(),
            LexAction::Lock(false) => "Рядок розблоковано".into(),
            LexAction::Detach(_) => "Складову від’єднано від глосарія".into(),
            LexAction::Override(..) => "Складову перевизначено".into(),
            LexAction::Restore(_) => "Успадкування від глосарія повернуто".into(),
            LexAction::RuleOff(true) => "Правило вимкнене для цього рядка".into(),
            LexAction::RuleOff(false) => "Правило знову діє для цього рядка".into(),
        }
    }

    /// Залежності запису глосарія (рядки зі складом, правила, сутність) за ключем `en`.
    pub fn lex_term_deps(&self, en: &str) -> transly_core::lex::TermDeps {
        self.project.as_ref().map(|p| transly_core::lex::term_deps(p, en)).unwrap_or_default()
    }

    /// Скільки рядків складено за кожним правилом: `id правила → кількість`.
    pub fn lex_rule_counts(&self) -> std::collections::HashMap<String, usize> {
        let mut m = std::collections::HashMap::new();
        let Some(p) = self.project.as_ref() else { return m };
        for entries in p.files.values() {
            for e in entries.values() {
                if let Some(r) = transly_core::lex::cmp_of(&e.extra).and_then(|c| c.rule) {
                    *m.entry(r).or_insert(0) += 1;
                }
            }
        }
        m
    }

    /// Вмикає чи вимикає правило (`off`); вимкнене правило не оновлює рядки й не складає нових.
    pub fn lex_set_rule_off(&mut self, id: &str, off: bool) {
        let Some(p) = self.project.as_mut() else { return };
        let mut lex = transly_core::lex::lex_of(p);
        if let Some(r) = lex.rules.get_mut(id) {
            r.off = off;
            r.mt = now_ms();
            if transly_core::lex::set_lex(p, &lex).is_ok() {
                self.rev += 1;
                self.dirty = true;
            }
        }
    }

    /// Переходить на `delta` рядків у списку, що проходить фільтр і пошук (межі не перескакує). Повертає, чи рядок змінився.
    pub fn step_row(&mut self, delta: isize) -> bool {
        let Some(f) = self.file else { return false };
        let n = self.visible_len(f);
        if n == 0 {
            return false;
        }
        let cur = self.row.and_then(|r| (0..n).find(|i| self.visible_at(f, *i) == Some(r)));
        let next = match cur {
            Some(i) => (i as isize + delta).clamp(0, n as isize - 1) as usize,
            None => if delta >= 0 { 0 } else { n - 1 },
        };
        let target = self.visible_at(f, next);
        let changed = target != self.row;
        self.row = target;
        changed
    }

    /// Внески до рядка (надіслані переклади від усіх перекладачів) з підрахунком голосів.
    pub fn contributions(&self, f: usize, r: usize) -> Vec<(transly_core::variants::Variant, transly_core::variants::Tally)> {
        let e = self.entry(f, r);
        let who = self.who();
        transly_core::variants::sent_variants(e).into_iter().map(|v| {
            let t = transly_core::variants::tally_of(e, &v.id, &who);
            (v, t)
        }).collect()
    }

    /// Голос за внесок (+1) чи проти (-1); той самий голос ще раз знімає його.
    pub fn vote_variant(&mut self, f: usize, r: usize, id: &str, v: i8) {
        let Some(u) = self.unit(f, r).cloned() else { return };
        let Some(e) = self.entry(f, r).cloned() else { return };
        let name = self.views[f].name.clone();
        let next = transly_core::variants::cast_vote(&e, id, &self.who(), v, now_ms());
        self.put(f, name, u.key, next);
    }

    /// Зняти внесок із картки (рядок, що його тримає, не знімається).
    pub fn drop_variant(&mut self, f: usize, r: usize, id: &str) {
        let Some(u) = self.unit(f, r).cloned() else { return };
        let Some(e) = self.entry(f, r).cloned() else { return };
        let name = self.views[f].name.clone();
        let next = transly_core::variants::set_dropped(&e, id, &self.who(), false, now_ms());
        self.put(f, name, u.key, next);
    }

    /// Галочка внеску: переклад іде в рядок і рядок вичитано; галочка вичитаного повертає рядок на доопрацювання.
    pub fn tick_variant(&mut self, f: usize, r: usize, id: &str) -> Result<(), String> {
        let Some(v) = self.contributions(f, r).into_iter().map(|c| c.0).find(|v| v.id == id) else { return Err("Внесок не знайдено".into()) };
        if v.approved {
            let Some(u) = self.unit(f, r).cloned() else { return Err("Немає рядка".into()) };
            let Some(e) = self.entry(f, r).cloned() else { return Err("Немає рядка".into()) };
            let name = self.views[f].name.clone();
            let next = transly_core::workflow::send_back(&e, now_ms());
            self.put(f, name, u.key, next);
            return Ok(());
        }
        if !v.current {
            self.submit(f, r, &v.text)?;
        }
        self.approve_row(f, r)
    }

    /// Ім'я героя за номером для `\N[n]`: переклад, а коли його нема, оригінал імені з `Actors.json`.
    pub fn actor_name(&self, n: usize) -> Option<String> {
        let fi = self.views.iter().position(|v| v.name.rsplit('/').next() == Some("Actors.json"))?;
        let key = format!("[{n}].name");
        let ri = self.views[fi].units.iter().position(|u| u.key == key)?;
        let tr = self.target_of(fi, ri);
        Some(if tr.is_empty() { self.source_of(fi, ri) } else { tr })
    }

    /// Картинки до рядка з файлів самої гри: піктограма предмета, обличчя персонажа чи репліки, вороги, `<Picture: назва>` у примітці.
    /// Чи мають рядки файлу картинки гри (довідник з іконками, обличчями чи ворогами, або репліки з лицем): тоді в таблиці є колонка мініатюр.
    pub fn file_has_pics(&self, f: usize) -> bool {
        if let Some(b) = self.pics_files.borrow().get(&f) {
            return *b;
        }
        let Some(v) = self.views.get(f) else { return false };
        let file = v.name.rsplit('/').next().unwrap_or(&v.name);
        let b = ["Items.json", "Weapons.json", "Armors.json", "Skills.json", "States.json", "Actors.json", "Enemies.json"].contains(&file) || v.units.iter().any(|u| u.face.is_some());
        self.pics_files.borrow_mut().insert(f, b);
        b
    }

    pub fn pics_of(&self, f: usize, r: usize) -> Vec<Pic> {
        let Some(u) = self.unit(f, r) else { return Vec::new() };
        let mut out: Vec<Pic> = Vec::new();
        if let Some(face) = u.face.as_deref() {
            if let Some((name, idx)) = face.rsplit_once('#') {
                if let Ok(i) = idx.parse::<usize>() {
                    out.push(Pic::Face { name: name.to_string(), index: i, label: String::new() });
                }
            }
        }
        let Some(view) = self.views.get(f) else { return out };
        let file = view.name.rsplit('/').next().unwrap_or(&view.name).to_string();
        let key = u.key.as_str();
        let Some(idx) = key.strip_prefix('[').and_then(|k| k.split_once("].")).and_then(|(n, _)| n.parse::<usize>().ok()) else { return out };
        if !self.game_raw.iter().any(|(n, _)| n == &view.name) {
            return out;
        }
        let mut cache = self.db_cache.borrow_mut();
        if cache.as_ref().is_none_or(|(n, _)| n != &view.name) {
            let json = self.game_raw.iter().find(|(n, _)| n == &view.name).and_then(|(_, t)| serde_json::from_str::<serde_json::Value>(t).ok()).unwrap_or(serde_json::Value::Null);
            *cache = Some((view.name.clone(), json));
        }
        let Some(row) = cache.as_ref().and_then(|(_, j)| j.as_array()).and_then(|a| a.get(idx)).and_then(|v| v.as_object()) else { return out };
        let label = row.get("name").and_then(|v| v.as_str()).unwrap_or("").to_string();
        if let Some(note) = row.get("note").and_then(|v| v.as_str()) {
            static PIC_TAG: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
            let re = PIC_TAG.get_or_init(|| regex::Regex::new(r"(?i)<\s*Picture\s*:\s*([^<>]+?)\s*>").expect("візерунок"));
            for m in re.captures_iter(note) {
                let name = m[1].to_string();
                if name.contains(['\\', '/']) || name.contains("..") || out.len() >= 4 {
                    continue;
                }
                out.push(Pic::Picture { name: name.clone(), label: name });
            }
        }
        let num = |k: &str| row.get(k).and_then(|v| v.as_f64()).unwrap_or(0.0);
        let text = |k: &str| row.get(k).and_then(|v| v.as_str()).filter(|s| !s.is_empty()).map(String::from);
        if ["Items.json", "Weapons.json", "Armors.json", "Skills.json", "States.json"].contains(&file.as_str()) {
            if num("iconIndex") > 0.0 {
                out.push(Pic::Icon { n: num("iconIndex") as usize, label });
            }
        } else if file == "Actors.json" {
            if let Some(name) = text("faceName") {
                out.push(Pic::Face { name, index: num("faceIndex") as usize, label });
            }
        } else if file == "Enemies.json" {
            if let Some(name) = text("battlerName") {
                out.push(Pic::Enemy { name, label });
            }
        }
        out
    }

    /// Шрифт гри: у `fonts/gamefont.css` (RPG Maker MV/MZ) назва файлу в `url(…)`. Підтримуються TTF і OTF (egui не читає WOFF);
    /// шукається в обраній теці, в `www` усередині неї й у батьківській. Повертає назву файлу і його байти.
    pub fn game_font(&self) -> Option<(String, Vec<u8>)> {
        let dir = self.dir.as_ref()?;
        let mut bases: Vec<PathBuf> = vec![dir.clone(), dir.join("www")];
        if let Some(p) = dir.parent() {
            bases.push(p.to_path_buf());
            bases.push(p.join("www"));
        }
        for b in &bases {
            let b_s = b.to_string_lossy().to_string();
            let Ok(css) = transly_platform::read_image(&self.roots, &b_s, "fonts/gamefont.css") else { continue };
            let css = String::from_utf8_lossy(&css).to_string();
            let mut rest = css.as_str();
            while let Some(p) = rest.find("url(") {
                rest = &rest[p + 4..];
                let end = rest.find(')').unwrap_or(rest.len());
                let name = rest[..end].trim().trim_matches(|c| c == '"' || c == '\'');
                let lower = name.to_lowercase();
                if lower.ends_with(".ttf") || lower.ends_with(".otf") {
                    if let Ok(bytes) = transly_platform::read_image(&self.roots, &b_s, &format!("fonts/{name}")) {
                        return Some((name.to_string(), bytes));
                    }
                }
                rest = &rest[end.min(rest.len())..];
            }
        }
        None
    }

    /// Інші шрифти (TTF/OTF) із теки `fonts/` гри, крім головного: гра добирає з них літери, яких нема в `GameFont` (кирилицю). Стандартний шрифт
    /// RPG Maker (`mplus-…`) іде в кінці, решта за назвою. Читається лише тека `fonts` біля гри, не більше чотирьох файлів.
    pub fn game_font_files(&self) -> Vec<(String, std::sync::Arc<Vec<u8>>)> {
        let Some(dir) = self.dir.as_ref() else { return Vec::new() };
        let main = self.game_font().map(|(n, _)| n.to_lowercase());
        let mut bases: Vec<PathBuf> = vec![dir.clone(), dir.join("www")];
        if let Some(p) = dir.parent() {
            bases.push(p.to_path_buf());
            bases.push(p.join("www"));
        }
        for b in &bases {
            let b_s = b.to_string_lossy().to_string();
            let Ok(names) = transly_platform::list_names(&self.roots, &b.join("fonts").to_string_lossy()) else { continue };
            let mut files: Vec<String> = names
                .into_iter()
                .filter(|n| !n.contains('/') && (n.to_lowercase().ends_with(".ttf") || n.to_lowercase().ends_with(".otf")) && Some(n.to_lowercase()) != main)
                .collect();
            if files.is_empty() {
                continue;
            }
            let stock = |n: &str| n.to_lowercase().starts_with("mplus");
            files.sort_by(|a, b| stock(a).cmp(&stock(b)).then(a.to_lowercase().cmp(&b.to_lowercase())));
            return files
                .into_iter()
                .take(4)
                .filter_map(|n| transly_platform::read_image(&self.roots, &b_s, &format!("fonts/{n}")).ok().filter(|bytes| bytes.len() < 16_000_000).map(|bytes| (n, std::sync::Arc::new(bytes))))
                .collect();
        }
        Vec::new()
    }

    /// Який шрифт добирає літери, яких нема в шрифті гри: `None` — автоматично (системний шрифт із засічками, тобто Times New Roman, як у браузері гри; потім шрифти
    /// теки `fonts/`); назва файлу з теки гри — спершу він.
    pub fn fallback_font_choice(&self) -> Option<String> {
        self.project.as_ref()?.settings.get("fallbackFont")?.as_str().filter(|s| !s.is_empty() && *s != "system").map(String::from)
    }

    pub fn set_fallback_font_choice(&mut self, choice: Option<String>) {
        let Some(p) = self.project.as_mut() else { return };
        match choice {
            Some(c) => p.settings.insert("fallbackFont".into(), serde_json::json!(c)),
            None => p.settings.remove("fallbackFont"),
        };
        self.dirty = true;
    }

    /// Шрифти для «Як у грі» з урахуванням вибору перекладача: (головний, добір для літер без нього, чи системний із засічками першим).
    /// Без вибору першим іде системний шрифт із засічками; обраний файл теки `fonts/` ставиться перед ним.
    pub fn game_font_stack(&self) -> GameFontStack {
        let mut extras = self.game_font_files();
        let mut system_first = true;
        if let Some(c) = self.fallback_font_choice() {
            if let Some(i) = extras.iter().position(|(n, _)| *n == c) {
                let f = extras.remove(i);
                extras.insert(0, f);
                system_first = false;
            }
        }
        (self.game_font().map(|(_, b)| b), extras, system_first)
    }

    /// PNG із теки гри (`img/…`). Шукає в теці, яку відкрито, і в її батьківській (для MV файли лежать у `www`). Зашифровані картинки
    /// RPG Maker (`.rpgmvp` MV, `.png_` MZ) розшифровуються без ключа: після 16 байтів заголовка перші 16 байтів PNG замінено, а вони в усіх PNG однакові.
    pub fn game_image(&self, rel: &str) -> Option<Vec<u8>> {
        let dir = self.dir.as_ref()?;
        let mut bases: Vec<PathBuf> = vec![dir.clone()];
        if let Some(p) = dir.parent() {
            bases.push(p.to_path_buf());
        }
        let stem = rel.strip_suffix(".png").unwrap_or(rel);
        for (ext, packed) in [(".png", false), (".rpgmvp", true), (".png_", true)] {
            let r = format!("{stem}{ext}");
            let Some(bytes) = bases.iter().find_map(|b| transly_platform::read_image(&self.roots, &b.to_string_lossy(), &r).ok()) else { continue };
            if !packed {
                return Some(bytes);
            }
            const PNG_HEAD: [u8; 16] = [0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44, 0x52];
            if bytes.len() > 32 {
                let mut png = bytes[16..].to_vec();
                png[..16].copy_from_slice(&PNG_HEAD);
                return Some(png);
            }
        }
        None
    }

    #[cfg(test)]
    /// Нитки рядка: кожен запис глосарія, що є в оригіналі, і чи передає його переклад (власний відповідник, варіант, нічого, ще не перекладено).
    pub fn strands(&self, f: usize, r: usize) -> Vec<(transly_core::strands::Strand, Term)> {
        let terms = self.terms();
        let (src, tgt) = (self.source_of(f, r), self.target_of(f, r));
        transly_core::strands::strands_of(&src, &tgt, &terms).into_iter().filter_map(|s| terms.get(s.term).cloned().map(|t| (s, t))).collect()
    }

    #[cfg(test)]
    /// Назви, які гра визначає сама (предмети, навички, персонажі…) і які згадано в оригіналі рядка, з їхніми поточними перекладами.
    pub fn game_names_in(&self, f: usize, r: usize) -> Vec<(transly_core::gamenames::GameName, String)> {
        let key = (f, r, self.rev);
        if let Some((k, v)) = self.frame_caches.borrow().names.as_ref() {
            if *k == key {
                return v.clone();
            }
        }
        let v = self.game_names_now(f, r);
        self.frame_caches.borrow_mut().names = Some((key, v.clone()));
        v
    }

    #[cfg(test)]
    fn game_names_now(&self, f: usize, r: usize) -> Vec<(transly_core::gamenames::GameName, String)> {
        let stamp = self.views.iter().map(|v| v.units.len()).sum::<usize>() + self.views.len();
        let mut cache = self.names_cache.borrow_mut();
        if cache.as_ref().is_none_or(|(s, _)| *s != stamp) {
            *cache = Some((stamp, transly_core::gamenames::GameNameIndex::new(&self.views, 3)));
        }
        let Some((_, idx)) = cache.as_ref() else { return Vec::new() };
        let own = self.unit(f, r).map(|u| u.key.clone());
        let src = self.source_of(f, r);
        idx.find(&src)
            .into_iter()
            .filter(|g| !(self.views.get(f).is_some_and(|v| v.name == g.file) && own.as_deref() == Some(g.key.as_str())))
            .map(|g| {
                let tr = self.views.iter().position(|v| v.name == g.file).and_then(|fi| self.views[fi].units.iter().position(|u| u.key == g.key).map(|ri| self.target_of(fi, ri))).unwrap_or_default();
                (g, tr)
            })
            .collect()
    }

    /// Легка копія лише надісланих і вичитаних рядків (до `limit`) для фонового потоку: оригінали й записи, без решти проєкту.
    fn slim_translated(&self, limit: usize) -> (Vec<FileView>, SavedProject) {
        let (mut views, mut saved, mut n) = (Vec::new(), transly_core::project::empty_project("", "", ""), 0usize);
        let Some(p) = self.project.as_ref() else { return (views, saved) };
        for v in &self.views {
            let Some(ents) = p.files.get(&v.name) else { continue };
            let (mut units, mut slim) = (Vec::new(), indexmap::IndexMap::new());
            for u in &v.units {
                if n >= limit {
                    break;
                }
                if let Some(e) = ents.get(&u.key).filter(|e| !e.target.trim().is_empty() && matches!(e.status, transly_core::model::Status::Done | transly_core::model::Status::Appr)) {
                    units.push(u.clone());
                    slim.insert(u.key.clone(), e.clone());
                    n += 1;
                }
            }
            if !units.is_empty() {
                saved.files.insert(v.name.clone(), slim);
                views.push(FileView { name: v.name.clone(), units, label: v.label.clone() });
            }
        }
        (views, saved)
    }

    /// Автословник: пари «слово → слово», виведені з надісланих і вичитаних рядків; (словник, чи ще рахується). Рахується у фоні, як пошук конструкцій;
    /// заново — коли змінились терміни, або (не частіше ніж раз на 10 с) коли змінились рядки.
    pub fn auto_dict(&self) -> (std::sync::Arc<transly_core::autodict::AutoDict>, bool) {
        use std::hash::{Hash, Hasher};
        let mut c = self.auto_cache.borrow_mut();
        if let Some(rx) = c.pending.as_ref() {
            match rx.try_recv() {
                Ok(d) => {
                    c.dict = std::sync::Arc::new(d);
                    c.have = true;
                    c.pending = None;
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    c.have = true;
                    c.pending = None;
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {}
            }
        }
        if self.project.is_none() || self.views.is_empty() {
            return (c.dict.clone(), false);
        }
        let terms: Vec<String> = self.terms().into_iter().map(|t| t.en).collect();
        let mut h = std::collections::hash_map::DefaultHasher::new();
        (&terms, self.views.len()).hash(&mut h);
        let stamp = h.finish();
        let stale = !c.have || c.stamp != stamp || (c.rev_seen != self.rev && c.started.is_none_or(|t| t.elapsed() >= MINE_AGAIN));
        if stale && c.pending.is_none() {
            let (views, saved) = self.slim_translated(AUTO_ROWS);
            let (tx, rx) = std::sync::mpsc::channel();
            std::thread::spawn(move || {
                let _ = tx.send(transly_core::autodict::learn_dictionary(&views, &saved, &terms, AUTO_ROWS));
            });
            c.stamp = stamp;
            c.rev_seen = self.rev;
            c.started = Some(std::time::Instant::now());
            c.pending = Some(rx);
        }
        (c.dict.clone(), c.pending.is_some() && !c.have)
    }

    /// Кандидати в глосарій з автословника без відкладених («Не зараз»): словник, номери його пар за впевненістю й частотою, чи ще рахується.
    pub fn auto_candidates(&self) -> (std::sync::Arc<transly_core::autodict::AutoDict>, Vec<usize>, bool) {
        let (d, running) = self.auto_dict();
        // слово, що щойно стало записом, зникає зі списку одразу, не чекаючи, поки фон перерахує словник
        let known: std::collections::HashSet<String> = self.terms().iter().flat_map(|t| transly_core::glossary::word_tokens(&t.en).into_iter().map(|x| x.keys[0].clone())).collect();
        let idx = (0..d.pairs.len()).filter(|i| !known.contains(&d.pairs[*i].key) && !self.is_dismissed("auto", &d.pairs[*i].key)).collect();
        (d, idx, running)
    }

    /// Новий кадр: бюджет обчислень примар із пам'яті (по кілька рядків за кадр, щоб таблиця не гальмувала).
    pub fn begin_frame(&self) {
        self.ghost_budget.set(5);
    }

    /// Чи є ще непораховані примари (інтерфейс тоді просить перемалювання).
    pub fn take_ghost_more(&self) -> bool {
        self.ghost_more.replace(false)
    }

    /// Примари однакових оригіналів для файлу: порожній рядок групи, де вже є еталон (головний чи надісланий останнім). Режим «не чіпати» примар не дає.
    fn twin_ghosts(&self, f: usize) -> GhostMap {
        if let Some(((cf, rev), m)) = self.frame_caches.borrow().twin_ghosts.as_ref() {
            if *cf == f && *rev == self.rev {
                return m.clone();
            }
        }
        let mut out: std::collections::HashMap<usize, Ghost> = std::collections::HashMap::new();
        if let (Some(p), Some(v)) = (self.project.as_ref(), self.views.get(f)) {
            if self.link_mode() != transly_core::links::LinkMode::Off {
                let idx = self.links();
                let mut by_cluster: std::collections::HashMap<String, Option<(transly_core::links::LinkView, usize)>> = std::collections::HashMap::new();
                for (r, u) in v.units.iter().enumerate() {
                    if self.entry(f, r).is_some_and(|e| !e.target.trim().is_empty()) {
                        continue;
                    }
                    let Some((text, _)) = idx.cluster_of(&v.name, &u.key) else { continue };
                    let slot = by_cluster.entry(text.to_string()).or_insert_with(|| {
                        let view = transly_core::links::link_view(p, &idx, &v.name, &u.key)?;
                        let rf = view.reference?;
                        Some((view, rf))
                    });
                    let Some((view, rf)) = slot.as_ref() else { continue };
                    let Some(me) = view.rows.iter().find(|x| x.file == v.name && x.key == u.key) else { continue };
                    if me.state != transly_core::links::LinkState::Empty {
                        continue;
                    }
                    let rr = &view.rows[*rf];
                    // еталон групи, що явно недописаний (без кодів оригіналу чи в рази коротший), не розмножується як підказка з довірою 100 %
                    if !twin_sane(&u.source, &rr.target) {
                        continue;
                    }
                    let row = self.views.iter().find(|x| x.name == rr.file).and_then(|x| x.units.iter().position(|y| y.key == rr.key)).map_or(0, |i| i + 1);
                    out.insert(r, Ghost { text: rr.target.clone(), from: GhostFrom::Twin { file: rr.file.clone(), key: rr.key.clone(), row } });
                }
            }
        }
        let m = std::rc::Rc::new(out);
        self.frame_caches.borrow_mut().twin_ghosts = Some(((f, self.rev), m.clone()));
        m
    }

    /// Примара порожнього рядка: спершу еталон групи однакових оригіналів, потім найближчий збіг пам'яті перекладів від 80 %. Рядок із перекладом примари не має.
    pub fn ghost_of(&self, f: usize, r: usize) -> Option<Ghost> {
        if self.entry(f, r).is_some_and(|e| !e.target.trim().is_empty()) {
            return None;
        }
        if let Some(g) = self.twin_ghosts(f).get(&r) {
            return Some(g.clone());
        }
        // спершу слова: коли фонові результати щойно прийшли, вони скидають кеш збігів, і пам'ять рахується вже з ними
        let words = self.words_ghost(f, r);
        let memory = self.memory_ghost(f, r);
        // підказка з вищою довірою виграє: близька пам'ять добра, переклад зі слів — запасний
        match (memory, words) {
            (Some(m), Some(w)) => Some(if w.trust() > m.trust() { w } else { m }),
            (m, w) => m.or(w),
        }
    }

    /// Підказка з пам'яті перекладів (збіг від 70 %), порахована не більше кількох рядків за кадр і запам'ятована.
    fn memory_ghost(&self, f: usize, r: usize) -> Option<Ghost> {
        if let Some((rev, m)) = self.frame_caches.borrow().mem_ghosts.as_ref() {
            if *rev == self.rev {
                if let Some(g) = m.get(&(f, r)) {
                    return g.clone();
                }
            }
        }
        // не вистачило бюджету кадру — порахуємо в наступних (рядки, що вже в пам'яті, не рахуються вдруге)
        let left = self.ghost_budget.get();
        if left == 0 {
            self.ghost_more.set(true);
            return None;
        }
        self.ghost_budget.set(left - 1);
        self.ensure_tm();
        let source = self.source_of(f, r);
        let found: Vec<_> = self.tm_cache.borrow().as_ref().map(|(_, idx)| idx.find(&source, &FindOpts { min: Some(HINT_MEMORY_MIN), limit: Some(6), exclude: None })).unwrap_or_default();
        // кращий збіг може не піддаватись ремонту, а наступний (інша частина того ж імені) піддасться: беремо першого придатного
        let mut raw: Option<Ghost> = None;
        let mut ghost: Option<Ghost> = None;
        for m in found {
            match self.repair_match(&source, &m.s, &m.t) {
                MatchRepair::Fixed(fixed) => {
                    ghost = Some(Ghost { text: fixed, from: GhostFrom::MemoryWords((m.score + (100 - m.score) / 2).min(95)) });
                    break;
                }
                MatchRepair::Keep => {
                    raw.get_or_insert(Ghost { text: m.t, from: GhostFrom::Memory(m.score) });
                }
                MatchRepair::Drop => {}
            }
        }
        let ghost = ghost.or(raw);
        let mut c = self.frame_caches.borrow_mut();
        if c.mem_ghosts.as_ref().is_none_or(|(rev, _)| *rev != self.rev) {
            c.mem_ghosts = Some((self.rev, Default::default()));
        }
        if let Some((_, m)) = c.mem_ghosts.as_mut() {
            m.insert((f, r), ghost.clone());
        }
        ghost
    }

    /// Чи ще рахуються підказки зі слів (інтерфейс тоді перемальовується трохи згодом, щоб підхопити результат).
    pub fn words_pending(&self) -> bool {
        self.words_cache.borrow().pending.is_some()
    }

    /// Чи складаються два рядки з тих самих слів (без урахування регістру): різниця лише в числах, знаках чи кодах.
    fn same_words(a: &str, b: &str) -> bool {
        let words = |s: &str| {
            let mut w: Vec<String> = transly_core::autofill::tokenize(s).into_iter().filter(|t| t.word).map(|t| t.text.to_lowercase()).collect();
            w.sort();
            w
        };
        words(a) == words(b)
    }

    /// Ремонт збігу з пам'яті: спершу за частинами в дужках («[head]» → «[left arm]»), далі за окремими словами (глосарій, вивчені слова).
    fn repair_match(&self, new_source: &str, old_source: &str, old_target: &str) -> MatchRepair {
        if new_source.trim() == old_source.trim() {
            return MatchRepair::Keep;
        }
        let mut words: std::collections::HashMap<String, String> = std::collections::HashMap::new();
        for t in self.terms() {
            let toks = transly_core::autofill::tokenize(&t.en);
            if toks.len() == 1 && toks[0].word && !t.uk.trim().is_empty() {
                words.insert(t.en.trim().to_lowercase(), t.uk.trim().to_lowercase());
            }
        }
        let (learned, brackets) = {
            let c = self.words_cache.borrow();
            (c.dict.clone(), c.brackets.clone())
        };
        let plain = |w: &str| brackets.get(w).cloned().or_else(|| words.get(w).cloned());
        let by_bracket = transly_core::autofill::numbered_lookup(&plain);
        match transly_core::autofill::repair_brackets(new_source, old_source, old_target, &by_bracket) {
            transly_core::autofill::BracketRepair::Fixed(t) => return MatchRepair::Fixed(t),
            // рядки відрізняються лише частиною в дужках, якої не вдалося перекласти: збіг дав би хибний кінець
            transly_core::autofill::BracketRepair::Unfixable => return MatchRepair::Drop,
            transly_core::autofill::BracketRepair::NotApplicable => {}
        }
        let lookup = |w: &str| words.get(w).cloned().or_else(|| learned.get(w).cloned());
        match transly_core::autofill::repair_by_words(new_source, old_source, old_target, &lookup) {
            Some(t) => MatchRepair::Fixed(t),
            // ремонт не вдався, а слова в рядках різні (Rifleman → Pillarman): переклад старого рядка був би очевидно хибним, тож підказки немає;
            // лишається збіг лише тоді, коли рядки відрізняються не словами (числа, розділові знаки, коди, регістр)
            None if Self::same_words(new_source, old_source) => MatchRepair::Keep,
            None => MatchRepair::Drop,
        }
    }

    /// Підказка зі слів для порожнього рядка: з фонового розрахунку (`words_hints`).
    fn words_ghost(&self, f: usize, r: usize) -> Option<Ghost> {
        let v = self.views.get(f)?;
        let key = &v.units.get(r)?.key;
        let map = self.words_hints();
        map.get(&(v.name.clone(), key.clone())).map(|(text, t)| Ghost { text: text.clone(), from: GhostFrom::Words(*t) })
    }

    /// Переклади зі слів для всіх порожніх рядків проєкту. Рахується у фоні (вивчення слів по всьому проєкту довге), не частіше ніж раз на 10 с, коли змінились рядки,
    /// або одразу, коли змінились терміни.
    fn words_hints(&self) -> std::sync::Arc<WordHints> {
        use std::hash::{Hash, Hasher};
        let mut c = self.words_cache.borrow_mut();
        if let Some(rx) = c.pending.as_ref() {
            match rx.try_recv() {
                Ok((m, d, b)) => {
                    c.map = std::sync::Arc::new(m);
                    c.dict = std::sync::Arc::new(d);
                    c.brackets = std::sync::Arc::new(b);
                    // збіги з пам'яті, пораховані до появи цих слів, ремонтувались без них: рахуємо наново
                    self.frame_caches.borrow_mut().mem_ghosts = None;
                    c.have = true;
                    c.pending = None;
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    c.have = true;
                    c.pending = None;
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {}
            }
        }
        if self.project.is_none() || self.views.is_empty() {
            return c.map.clone();
        }
        let terms: Vec<String> = self.terms().into_iter().map(|t| format!("{}={}", t.en, t.uk)).collect();
        let mut h = std::collections::hash_map::DefaultHasher::new();
        (&terms, self.views.len(), self.dir.as_ref()).hash(&mut h);
        let stamp = h.finish();
        let stale = !c.have || c.stamp != stamp || (c.rev_seen != self.rev && c.started.is_none_or(|t| t.elapsed() >= MINE_AGAIN));
        if stale && c.pending.is_none() {
            let (views, saved) = self.slim_for_hints(WORDS_ROWS);
            let (tx, rx) = std::sync::mpsc::channel();
            std::thread::spawn(move || {
                let opts = transly_core::autofill::FillOpts { drafts: true };
                let learned = transly_core::autofill::learn_detailed(&views, &saved, opts);
                let mut out: WordHints = WordHints::new();
                for p in transly_core::autofill::proposals(&views, &saved, Some(&learned.dict), WORDS_ROWS, opts) {
                    let trust = match p.from {
                        transly_core::autofill::ProposalFrom::Same => 90,
                        transly_core::autofill::ProposalFrom::Words => i64::from(transly_core::autofill::words_trust(&p.source, &learned)),
                    };
                    out.insert((p.file, p.key), (p.target, trust));
                }
                let brackets = transly_core::autofill::learn_brackets(&views, &saved, opts);
                // сусідні рядки з тим самим іменем («Heartless one [head]» → «Heartless one [right arm]»): вища довіра, ніж у складання зі слів
                for (file, key, target, trust) in transly_core::autofill::sibling_proposals(&views, &saved, &brackets, opts) {
                    out.insert((file, key), (target, trust));
                }
                let _ = tx.send((out, learned.dict, brackets));
            });
            c.stamp = stamp;
            c.rev_seen = self.rev;
            c.started = Some(std::time::Instant::now());
            c.pending = Some(rx);
        }
        c.map.clone()
    }

    /// Легка копія проєкту для розрахунку підказок зі слів: усі рядки (оригінали) і записи з перекладом. Не більше `limit` рядків.
    fn slim_for_hints(&self, limit: usize) -> (Vec<FileView>, SavedProject) {
        let (mut views, mut saved, mut n) = (Vec::new(), transly_core::project::empty_project("", "", ""), 0usize);
        let Some(p) = self.project.as_ref() else { return (views, saved) };
        saved.terms = p.terms.clone();
        // уся база проєкту: імпортована пам'ять перекладів теж вчить слова й частини в дужках
        saved.memory = p.memory.clone();
        for v in &self.views {
            let ents = p.files.get(&v.name);
            let mut units = Vec::new();
            let mut slim = indexmap::IndexMap::new();
            for u in &v.units {
                if n >= limit {
                    break;
                }
                units.push(u.clone());
                if let Some(e) = ents.and_then(|m| m.get(&u.key)).filter(|e| !e.target.trim().is_empty()) {
                    slim.insert(u.key.clone(), e.clone());
                }
                n += 1;
            }
            if !units.is_empty() {
                saved.files.insert(v.name.clone(), slim);
                views.push(FileView { name: v.name.clone(), units, label: v.label.clone() });
            }
        }
        (views, saved)
    }

    /// Скільки рядків файлу `f` уже переглянуто сканом підказок, скільки всього й чи скан закінчено.
    pub fn hint_scan_progress(&self, f: usize) -> (usize, usize, bool) {
        let sc = self.hint_scan.borrow();
        if sc.key != Some((f, self.rev)) {
            return (0, self.row_count(f), false);
        }
        (sc.next, sc.total, sc.next >= sc.total)
    }

    /// Переглядає наступні рядки файлу (не більше `budget` розрахунків пам'яті за раз) і збирає підказки для порожніх. Викликається кожен кадр, поки відкрито
    /// вікно прийняття; повертає, чи скан закінчено.
    pub fn hint_scan_step(&self, f: usize, budget: usize) -> bool {
        let n = self.row_count(f);
        let mut sc = self.hint_scan.borrow_mut();
        if sc.key != Some((f, self.rev)) {
            *sc = HintScan { key: Some((f, self.rev)), next: 0, found: Vec::new(), total: n };
        }
        self.ghost_budget.set(budget.min(255) as u8);
        while sc.next < n {
            // порожній рядок із розрахунком пам'яті забирає бюджет; коли його не лишилось, чекаємо наступного кадру
            let before = self.ghost_budget.get();
            if before == 0 {
                break;
            }
            let r = sc.next;
            if let Some(g) = self.ghost_of(f, r) {
                sc.found.push((r, g));
            }
            if self.ghost_more.get() {
                // не вистачило бюджету саме на цей рядок: лишаємо його на наступний кадр
                self.ghost_more.set(false);
                break;
            }
            sc.next += 1;
        }
        sc.next >= n
    }

    /// Підказки файлу, знайдені скануванням (рядок, підказка), у порядку рядків.
    pub fn hint_rows(&self, f: usize) -> Vec<(usize, Ghost)> {
        let sc = self.hint_scan.borrow();
        if sc.key == Some((f, self.rev)) { sc.found.clone() } else { Vec::new() }
    }

    /// Текст рядків для буфера обміну за вибором перекладача (`opts`): що брати (оригінал, переклад, ключ, номер) і в якому вигляді
    /// (рядками, таблицею, для перевірки штучним інтелектом). Порядок — як у списку рядків. Порожній, коли нічого не вибрано.
    pub fn rows_copy_text(&self, f: usize, rows: &[usize], opts: &CopyOpts) -> String {
        if !(opts.orig || opts.tr || opts.key || opts.num) {
            return String::new();
        }
        let flat = |s: &str| s.replace(['\t', '\r'], " ").replace('\n', " / ");
        let mut rows: Vec<usize> = rows.to_vec();
        rows.sort_by_key(|r| self.visible_pos(f, *r).unwrap_or(usize::MAX));
        let (sl, tl) = self.project.as_ref().map_or(("EN".to_string(), "UK".to_string()), |p| (p.source_lang.to_uppercase(), p.target_lang.to_uppercase()));
        let mut out = String::new();
        match opts.fmt {
            1 => {
                let head: Vec<&str> = [(opts.num, "№"), (opts.key, "Ключ"), (opts.orig, "Оригінал"), (opts.tr, "Переклад")].into_iter().filter(|(on, _)| *on).map(|(_, n)| n).collect();
                out.push_str(&head.join("\t"));
                out.push('\n');
                for r in &rows {
                    let mut cells: Vec<String> = Vec::new();
                    if opts.num {
                        cells.push((r + 1).to_string());
                    }
                    if opts.key {
                        cells.push(self.key_of(f, *r));
                    }
                    if opts.orig {
                        cells.push(flat(&self.source_of(f, *r)));
                    }
                    if opts.tr {
                        cells.push(flat(&self.target_of(f, *r)));
                    }
                    out.push_str(&cells.join("\t"));
                    out.push('\n');
                }
            }
            2 => {
                out.push_str(&format!("Перевір пунктуацію, орфографію й узгодженість перекладу ({tl}) з оригіналом ({sl}). Керівні коди гри (наприклад \\C[2], \\N[1]) не чіпай. Для кожного рядка поверни номер і виправлений переклад, а якщо все добре, напиши «ок».\n\n"));
                for (n, r) in rows.iter().enumerate() {
                    let mut tag: Vec<String> = Vec::new();
                    if opts.num {
                        tag.push(format!("№ {}", r + 1));
                    }
                    if opts.key {
                        tag.push(self.key_of(f, *r));
                    }
                    let tag = if tag.is_empty() { String::new() } else { format!(" ({})", tag.join(", ")) };
                    let (src, tgt) = (self.source_of(f, *r), self.target_of(f, *r));
                    out.push_str(&format!("{}.{tag}\n", n + 1));
                    if opts.orig {
                        out.push_str(&format!("   [{sl}] {}\n", src.replace('\n', "\n   ")));
                    }
                    if opts.tr {
                        out.push_str(&format!("   [{tl}] {}\n", if tgt.is_empty() { "—".to_string() } else { tgt.replace('\n', "\n   ") }));
                    }
                }
            }
            _ => {
                for r in &rows {
                    let mut tag: Vec<String> = Vec::new();
                    if opts.num {
                        tag.push((r + 1).to_string());
                    }
                    if opts.key {
                        tag.push(self.key_of(f, *r));
                    }
                    let (src, tgt) = (flat(&self.source_of(f, *r)), flat(&self.target_of(f, *r)));
                    let body = match (opts.orig, opts.tr) {
                        (true, true) => format!("{src} → {}", if tgt.is_empty() { "—" } else { &tgt }),
                        (true, false) => src,
                        (false, true) => tgt,
                        (false, false) => String::new(),
                    };
                    out.push_str(&match (tag.is_empty(), body.is_empty()) {
                        (true, _) => body,
                        (false, true) => tag.join(" · "),
                        (false, false) => format!("{}: {body}", tag.join(" · ")),
                    });
                    out.push('\n');
                }
            }
        }
        out
    }

    /// Приймає підказки файлу з довірою від `min` відсотків одним записом журналу: рядки стають чернетками, «Скасувати» повертає. Повертає, скільки заповнено.
    pub fn accept_hints(&mut self, f: usize, min: i64) -> usize {
        let picked: Vec<(usize, Ghost)> = self.hint_rows(f).into_iter().filter(|(_, g)| g.trust() >= min).collect();
        if picked.is_empty() {
            return 0;
        }
        let name = self.views[f].name.clone();
        let now = now_ms();
        let mut changes = Vec::new();
        for (r, g) in &picked {
            let Some(u) = self.unit(f, *r).cloned() else { continue };
            // чужого перекладу не перезаписуємо
            if self.entry(f, *r).is_some_and(|e| !e.target.trim().is_empty()) {
                continue;
            }
            let next = edit(self.entry(f, *r), &u, &g.text, Stage::Translate, now);
            changes.push(transly_core::journal::RowChange { file: name.clone(), key: u.key.clone(), text: g.text.clone(), next, what: Some(format!("прийнято підказку: {} · {}%", g.source_label(&name), g.trust())) });
        }
        let n = changes.len();
        if n == 0 {
            return 0;
        }
        let who = self.who();
        let mut rand = Self::seeded_rand();
        let Some(p) = self.project.as_mut() else { return 0 };
        let id = commit_rows(&mut p.files, &changes, "autofill", &who, now, None, &mut rand);
        self.note_undo(&id);
        self.rev += 1;
        self.dirty = true;
        n
    }

    /// Скільки примар однакових оригіналів у файлі (їх можна прийняти всі разом).
    pub fn twin_ghost_count(&self, f: usize) -> usize {
        self.twin_ghosts(f).len()
    }

    /// Приймає примару: переклад стає чернеткою (один запис журналу зі «Скасувати»).
    pub fn accept_ghost(&mut self, f: usize, r: usize) -> bool {
        let Some(g) = self.ghost_of(f, r) else { return false };
        let Some(u) = self.unit(f, r).cloned() else { return false };
        let (name, now, who) = (self.views[f].name.clone(), now_ms(), self.who());
        let next = edit(self.entry(f, r), &u, &g.text, Stage::Translate, now);
        let change = transly_core::journal::RowChange { file: name, key: u.key.clone(), text: g.text.clone(), next, what: Some(format!("прийнято примару ({})", g.label(&self.views[f].name))) };
        let mut rand = Self::seeded_rand();
        let kind = match g.from { GhostFrom::Memory(_) | GhostFrom::MemoryWords(_) => "memory", GhostFrom::Words(_) => "words", GhostFrom::Twin { .. } => "twin" };
        let Some(p) = self.project.as_mut() else { return false };
        let id = commit_rows(&mut p.files, &[change], kind, &who, now, None, &mut rand);
        self.note_undo(&id);
        self.rev += 1;
        self.dirty = true;
        true
    }

    /// Нитки вивчених пар у рядку для малювання (пунктиром): слово оригіналу, його місце в перекладі (`dst`) і підсумок пари. Не показуються слова, що вже є записами
    /// глосарія (їхні нитки суцільні), і пари, які відкладено («Не так»).
    pub fn learned_threads(&self, f: usize, r: usize, target: &str) -> Vec<LearnedView> {
        let (d, running) = self.auto_dict();
        let _ = running;
        if d.pairs.is_empty() {
            return Vec::new();
        }
        let known: std::collections::HashSet<String> = self.terms().iter().flat_map(|t| transly_core::glossary::word_tokens(&t.en).into_iter().map(|x| x.keys[0].clone())).collect();
        d.threads(&self.source_of(f, r), target)
            .into_iter()
            .filter_map(|t| {
                let p = &d.pairs[t.pair];
                (!known.contains(&p.key) && !self.is_dismissed("auto", &p.key)).then(|| LearnedView { en: p.en.clone(), uk: p.uk.clone(), key: p.key.clone(), rows: p.rows, of: p.of, share: p.share, sure: p.sure(), src: t.src, dst: t.dst })
            })
            .collect()
    }

    /// Відомі переклади слова з вивченого словника: (переклад, у скількох рядках), найчастіший перший. Порожньо, коли слово не вивчене.
    pub fn known_translations(&self, en: &str) -> Vec<(String, usize)> {
        let Some(tok) = transly_core::glossary::word_tokens(en).into_iter().next() else { return Vec::new() };
        let (d, _) = self.auto_dict();
        let Some(p) = d.pair_for(&tok.keys[0]) else { return Vec::new() };
        std::iter::once((p.uk.clone(), p.rows)).chain(p.alts.iter().cloned()).collect()
    }

    /// Певні пари вивченого словника, що трапляються в файлі `f` і ще не є записами глосарія (їх можна затвердити одним кліком).
    pub fn file_term_pairs(&self, f: usize) -> Vec<(String, String)> {
        let Some(name) = self.views.get(f).map(|v| v.name.clone()) else { return Vec::new() };
        let (d, idx, _) = self.auto_candidates();
        idx.into_iter().map(|i| &d.pairs[i]).filter(|p| p.sure() && p.refs.iter().any(|r| r.file == name)).map(|p| (p.en.clone(), p.uk.clone())).collect()
    }

    /// Затверджує всі певні пари файлу як записи глосарія. Повертає, скільки додано.
    pub fn approve_file_terms(&mut self, f: usize) -> usize {
        let pairs = self.file_term_pairs(f);
        for (en, uk) in &pairs {
            self.auto_add(en, uk, &[]);
        }
        pairs.len()
    }

    /// Пари «оригінал → переклад» з рядків файлів, які можна внести в глосарій: короткі (до 6 слів і 60 знаків, без переносів), перекладені,
    /// не системні, з літерами; повтор оригіналу в межах вибору — перший переклад. Повертає пари, скільки довгих пропущено, скільки
    /// оригіналів мають кілька різних перекладів.
    pub fn glossary_pairs_of_files(&self, files: &[usize]) -> (Vec<(String, String)>, usize, usize) {
        let mut seen: std::collections::HashMap<String, usize> = Default::default();
        let (mut pairs, mut long, mut conflicts): (Vec<(String, String)>, usize, usize) = (Vec::new(), 0, 0);
        for &f in files {
            for r in 0..self.row_count(f) {
                let Some(u) = self.unit(f, r) else { continue };
                let (src, tgt) = (u.source.trim(), self.target_of(f, r));
                let tgt = tgt.trim();
                if tgt.is_empty() || self.is_system_row(f, r) || !src.chars().any(char::is_alphabetic) || src.to_lowercase() == tgt.to_lowercase() {
                    continue;
                }
                if src.contains('\n') || tgt.contains('\n') || src.split_whitespace().count() > 6 || src.chars().count() > 60 || tgt.chars().count() > 90 {
                    long += 1;
                    continue;
                }
                match seen.get(&src.to_lowercase()) {
                    Some(&i) => {
                        if pairs[i].1.to_lowercase() != tgt.to_lowercase() {
                            conflicts += 1;
                        }
                    }
                    None => {
                        seen.insert(src.to_lowercase(), pairs.len());
                        pairs.push((src.to_string(), tgt.to_string()));
                    }
                }
            }
        }
        (pairs, long, conflicts)
    }

    /// Скільки НОВИХ термінів дасть «усе в глосарій» для цих файлів (для підпису в меню).
    pub fn glossary_new_count(&self, files: &[usize]) -> usize {
        let Some(p) = self.project.as_ref() else { return 0 };
        let (pairs, _, _) = self.glossary_pairs_of_files(files);
        let brought: Vec<transly_core::glossaries::BroughtTerm> = pairs.iter().map(|(en, uk)| transly_core::glossaries::BroughtTerm { en: en.clone(), uk: uk.clone(), alt: None, note: None }).collect();
        transly_core::glossaries::plan_glossary_import(&p.terms, &brought).add.len()
    }

    /// Усі переклади файлів → терміни глосарія одним кліком. Існуючі терміни не змінюються. Дія стає в лінію «Скасувати».
    pub fn files_to_glossary(&mut self, files: &[usize]) -> String {
        let (pairs, long, conflicts) = self.glossary_pairs_of_files(files);
        let Some(p) = self.project.as_mut() else { return "Проєкт не відкрито".into() };
        if pairs.is_empty() {
            return "У цьому файлі нема коротких перекладених рядків для глосарія".into();
        }
        let brought: Vec<transly_core::glossaries::BroughtTerm> = pairs.iter().map(|(en, uk)| transly_core::glossaries::BroughtTerm { en: en.clone(), uk: uk.clone(), alt: None, note: None }).collect();
        let plan = transly_core::glossaries::plan_glossary_import(&p.terms, &brought);
        let before: std::collections::HashSet<String> = p.terms.iter().filter_map(|t| t.get("en").and_then(|v| v.as_str()).map(|e| e.trim().to_lowercase())).collect();
        let added = transly_core::glossaries::apply_glossary_import(p, &plan, now_ms());
        let added_pairs: Vec<(String, String)> = plan.add.iter().filter(|b| !before.contains(&b.en.trim().to_lowercase())).map(|b| (b.en.clone(), b.uk.clone())).collect();
        let (same, differ) = (plan.same.len(), plan.differ.len());
        self.rev += 1;
        self.dirty = true;
        if !added_pairs.is_empty() {
            let id = format!("glossfile:{}", now_ms());
            self.term_batches.insert(id.clone(), added_pairs);
            self.note_undo(&id);
        }
        let mut tail = Vec::new();
        if same > 0 {
            tail.push(format!("уже були: {same}"));
        }
        if differ > 0 {
            tail.push(format!("з іншим перекладом (не змінено): {differ}"));
        }
        if conflicts > 0 {
            tail.push(format!("кілька перекладів одного слова (взято перший): {conflicts}"));
        }
        if long > 0 {
            tail.push(format!("довгих пропущено: {long}"));
        }
        format!("У глосарій додано термінів: {added}{}", if tail.is_empty() { String::new() } else { format!(" ({})", tail.join("; ")) })
    }

    /// Скасовує або повторює пачку термінів, додану цілим файлом.
    fn terms_batch_step(&mut self, id: &str, undo: bool) -> String {
        let Some(pairs) = self.term_batches.get(id).cloned() else { return "Немає дій для скасування".into() };
        let Some(p) = self.project.as_mut() else { return "Проєкт не відкрито".into() };
        let now = now_ms();
        let mut n = 0;
        for (en, uk) in &pairs {
            if undo {
                if transly_core::termedit::remove_term(p, en, now) {
                    n += 1;
                }
            } else if save_term(p, &TermForm { en: en.clone(), uk: uk.clone(), ..Default::default() }, now, None) == Some(SaveResult::Added) {
                n += 1;
            }
        }
        self.rev += 1;
        self.dirty = true;
        if undo { format!("З глосарія прибрано термінів: {n}") } else { format!("У глосарій повернуто термінів: {n}") }
    }

    /// Додає пару як запис глосарія; конкуруючі переклади (якщо вибрано один) стають альтернативами запису.
    pub fn auto_add(&mut self, en: &str, uk: &str, alts: &[String]) -> String {
        let form = TermForm { en: en.into(), uk: uk.into(), alt: (!alts.is_empty()).then(|| alts.join(", ")), ..Default::default() };
        self.save_term_form(&form, None)
    }

    /// «Додати всі певні»: усі пари, де від 90 % рядків згодні й конкурентів нема. Повертає слова оригіналу доданих записів (для «Скасувати»).
    pub fn auto_add_sure(&mut self) -> Vec<String> {
        let (d, idx, _) = self.auto_candidates();
        let mut done = Vec::new();
        for p in idx.iter().map(|i| &d.pairs[*i]).filter(|p| p.sure()) {
            self.auto_add(&p.en, &p.uk, &[]);
            done.push(p.en.clone());
        }
        done
    }

    /// Прибирає записи, додані «Додати всі певні» (слід лишається, як при звичайному видаленні).
    pub fn auto_undo(&mut self, ens: &[String]) -> usize {
        let Some(p) = self.project.as_mut() else { return 0 };
        let n = ens.iter().filter(|en| transly_core::termedit::remove_term(p, en, now_ms())).count();
        self.rev += 1;
        self.dirty = true;
        n
    }

    /// Показує пропозиції знову (для тестів).
    #[cfg(test)]
    pub fn clear_dismissed(&mut self) {
        self.dismissed.by_project.clear();
    }

    pub fn is_dismissed(&self, kind: &str, key: &str) -> bool {
        let Some(p) = self.project.as_ref() else { return false };
        self.dismissed.by_project.get(&p.name).is_some_and(|s| s.contains(&format!("{kind}:{key}")))
    }

    /// «Не зараз»: пропозицію сховано назавжди для цього проєкту (лежить на цьому пристрої, у проєкт не пишеться).
    pub fn dismiss(&mut self, kind: &str, key: &str) {
        let Some(p) = self.project.as_ref() else { return };
        self.dismissed.by_project.entry(p.name.clone()).or_default().insert(format!("{kind}:{key}"));
        self.dismissed.save();
    }

    /// Конструкції («take … off»), які рядки вже передають одним словом, а в глосарії їх ще немає: (список, чи ще шукаються).
    /// Пошук іде у фоні на копії лише надісланих і вичитаних рядків (до 20 000), тож інтерфейс не завмирає; результат лишається, поки не змінились терміни.
    pub fn mine_cards(&self) -> (std::sync::Arc<Vec<transly_core::mine::ConstructionSuggestion>>, bool) {
        use std::hash::{Hash, Hasher};
        let mut c = self.mine_cache.borrow_mut();
        if let Some(rx) = c.pending.as_ref() {
            match rx.try_recv() {
                Ok(list) => {
                    c.list = std::sync::Arc::new(list);
                    c.have = true;
                    c.pending = None;
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    c.have = true;
                    c.pending = None;
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {}
            }
        }
        if self.project.is_none() || self.views.is_empty() {
            return (c.list.clone(), false);
        }
        let terms: Vec<String> = self.terms().into_iter().map(|t| t.en).collect();
        let mut h = std::collections::hash_map::DefaultHasher::new();
        (&terms, self.views.len()).hash(&mut h);
        let stamp = h.finish();
        let stale = !c.have || c.stamp != stamp || (c.rev_seen != self.rev && c.started.is_none_or(|t| t.elapsed() >= MINE_AGAIN));
        if stale && c.pending.is_none() {
            let (views, saved) = self.slim_translated(MINE_ROWS);
            let (tx, rx) = std::sync::mpsc::channel();
            std::thread::spawn(move || {
                let _ = tx.send(transly_core::mine::mine_constructions(&views, &saved, &terms, &mut || {}, MINE_ROWS, 2500));
            });
            c.stamp = stamp;
            c.rev_seen = self.rev;
            c.started = Some(std::time::Instant::now());
            c.pending = Some(rx);
        }
        (c.list.clone(), c.pending.is_some() && !c.have)
    }

    /// Відкриває перший рядок зі списку посилань (файл за назвою, рядок за ключем).
    pub fn open_ref(&mut self, file: &str, key: &str) -> bool {
        let Some(fi) = self.views.iter().position(|v| v.name == file) else { return false };
        let Some(ri) = self.views[fi].units.iter().position(|u| u.key == key) else { return false };
        self.filter = Filter::All;
        self.search.clear();
        self.group_filter = None;
        self.rows_filter = None;
        self.speaker_filter = None;
        self.file = Some(fi);
        self.row = Some(ri);
        true
    }

    /// Відкриває файл на тому рядку, де його востаннє покинули (коли такий рядок ще є).
    pub fn switch_file(&mut self, f: usize) {
        self.file = Some(f);
        self.row = self.remembered_row(f);
    }

    fn remembered_row(&self, f: usize) -> Option<usize> {
        let v = self.views.get(f)?;
        let key = self.row_memo.by_project.get(&self.project.as_ref()?.name)?.get(&v.name)?;
        v.units.iter().position(|u| &u.key == key)
    }

    /// Запам'ятовує, на якому рядку стоїть відкритий файл, і раз на 2 с, коли це змінилось, записує на диск. Викликається щокадру: коштує порівняння двох чисел.
    pub fn remember_row(&mut self) {
        let cur = (self.file, self.row);
        if cur != self.row_memo.last {
            self.row_memo.last = cur;
            if let (Some(f), Some(r), Some(p)) = (cur.0, cur.1, self.project.as_ref()) {
                if let Some((v, u)) = self.views.get(f).and_then(|v| v.units.get(r).map(|u| (v, u))) {
                    self.row_memo.by_project.entry(p.name.clone()).or_default().insert(v.name.clone(), u.key.clone());
                    self.row_memo.dirty.get_or_insert_with(std::time::Instant::now);
                }
            }
        }
        if self.row_memo.dirty.is_some_and(|t| t.elapsed() >= std::time::Duration::from_secs(2)) {
            self.row_memo.dirty = None;
            self.row_memo.save();
        }
    }

    /// Показує набір рядків із сповіщень: відкриває перший з них і лишає в таблицях лише рядки набору (там, де вони є).
    pub fn show_rows(&mut self, title: &str, rows: &[RowRef]) -> String {
        let Some(first) = rows.iter().find(|r| self.views.iter().any(|v| v.name == r.file && v.units.iter().any(|u| u.key == r.key))) else { return "Тут ще немає рядків".into() };
        let (file, key) = (first.file.clone(), first.key.clone());
        let set: std::collections::HashSet<(String, String)> = rows.iter().map(|r| (r.file.clone(), r.key.clone())).collect();
        self.open_ref(&file, &key);
        self.inbox.gen += 1;
        self.rows_filter = Some(RowsFilter { title: title.to_string(), rows: set, gen: self.inbox.gen });
        format!("Показано лише: {title}")
    }

    /// Позначає новини від інших прочитаними: з цієї миті нове — лише те, що зроблять далі.
    pub fn inbox_mark_read(&mut self) {
        self.inbox.seen = now_ms();
        self.inbox.save();
        self.inbox_rebuild();
    }

    fn inbox_rebuild(&mut self) {
        let who = self.who();
        let Some(p) = self.project.as_ref() else {
            self.inbox.items.clear();
            return;
        };
        self.inbox.items = transly_core::inbox::inbox_of(&transly_core::inbox::InboxInput { views: &self.views, saved: p, who: &who, seen: self.inbox.seen, errors: self.inbox.errors.clone() });
    }

    /// Робить частину роботи над сповіщеннями: коли дані 2,5 с не змінювались, проходить по рядках у пошуках помилок QA (не довше `budget` за раз), потім перераховує список.
    /// Повертає, через скільки викликати знову (`ZERO` — прохід іде, перемалювати одразу); `None` — робити нічого.
    pub fn inbox_step(&mut self, budget: std::time::Duration) -> Option<std::time::Duration> {
        if self.project.is_none() || self.views.is_empty() {
            self.inbox.items.clear();
            self.inbox.errors.clear();
            self.inbox.stamp = (u64::MAX, 0);
            self.inbox.pending = false;
            return None;
        }
        let now = std::time::Instant::now();
        if self.inbox.stamp != (self.rev, self.views.len()) || self.inbox.dir != self.dir {
            self.inbox.stamp = (self.rev, self.views.len());
            self.inbox.dir = self.dir.clone();
            self.inbox.since = Some(now);
            self.inbox.at = None;
            self.inbox.qa = None;
            self.inbox.pending = true;
        }
        if !self.inbox.pending {
            return None;
        }
        let quiet = if cfg!(test) { std::time::Duration::ZERO } else { INBOX_QUIET };
        let waited = self.inbox.since.map_or(quiet, |t| now.duration_since(t));
        if self.inbox.at.is_none() {
            if waited < quiet {
                return Some(quiet - waited);
            }
            self.inbox.qa = Some(self.qa_options());
            self.inbox.found.clear();
            self.inbox.at = Some((0, 0));
        }
        let (mut f, mut r) = self.inbox.at.unwrap_or((0, 0));
        let p = self.project.as_ref()?;
        let Inbox { qa, found, .. } = &mut self.inbox;
        let qa = qa.get_or_insert_with(default_qa);
        let mut n = 0u32;
        while f < self.views.len() {
            let v = &self.views[f];
            let ents = p.files.get(&v.name);
            while r < v.units.len() {
                let u = &v.units[r];
                if transly_core::queue::row_in_queue(transly_core::queue::QueueKind::Error, u, ents.and_then(|m| m.get(&u.key)), qa) {
                    found.push(RowRef { file: v.name.clone(), key: u.key.clone() });
                }
                r += 1;
                n += 1;
                if n.is_multiple_of(128) && now.elapsed() >= budget {
                    self.inbox.at = Some((f, r));
                    return Some(std::time::Duration::ZERO);
                }
            }
            f += 1;
            r = 0;
        }
        self.inbox.errors = std::mem::take(&mut self.inbox.found);
        self.inbox.at = None;
        self.inbox.qa = None;
        self.inbox.pending = false;
        self.inbox_rebuild();
        None
    }

    fn note_undo(&mut self, id: &str) {
        self.undo.record(id);
        self.undo_count += 1;
    }

    /// Перехід до наступного/попереднього рядка черги по всьому проєкту (без перекладу, помилка QA, порада, на вичитку, змінений оригінал).
    /// Скидає фільтри таблиці, щоб рядок було видно. Повертає повідомлення.
    pub fn jump_queue(&mut self, kind: transly_core::queue::QueueKind, forward: bool) -> String {
        use transly_core::queue::{next_in, position_of, queue_rows};
        let Some(p) = self.project.as_ref() else { return "Проєкт не відкрито".into() };
        let rows = queue_rows(&self.views, p, kind, &self.qa_options());
        let here = self.file.zip(self.row).and_then(|(f, r)| self.views.get(f).and_then(|v| v.units.get(r).map(|u| (v.name.as_str(), u.key.as_str()))));
        let at = position_of(&self.views, here);
        let (label_empty, title) = kind.label();
        let Some((hit, place)) = next_in(&rows, at, forward) else { return label_empty.to_string() };
        let Some(fi) = self.views.iter().position(|v| v.name == hit.file) else { return label_empty.to_string() };
        let Some(ri) = self.views[fi].units.iter().position(|u| u.key == hit.key) else { return label_empty.to_string() };
        self.filter = Filter::All;
        self.search.clear();
        self.group_filter = None;
        self.rows_filter = None;
        self.speaker_filter = None;
        self.file = Some(fi);
        self.row = Some(ri);
        format!("{title}: {place} з {}", rows.len())
    }

    /// Імпорт пам'яті перекладів: рядки «оригінал, табуляція, переклад».
    pub fn import_memory(&mut self, text: &str) -> String {
        let Some(p) = self.project.as_mut() else { return "Проєкт не відкрито".into() };
        let (mut added, mut rejected) = (0usize, 0usize);
        for line in text.lines() {
            if line.trim().is_empty() {
                continue;
            }
            let mut it = line.split('\t');
            let (sv, tv) = (it.next().unwrap_or("").trim(), it.next().unwrap_or("").trim());
            if sv.is_empty() || tv.is_empty() {
                rejected += 1;
                continue;
            }
            let have = p.memory.iter().any(|m| m.get("s").and_then(|v| v.as_str()) == Some(sv) && m.get("t").and_then(|v| v.as_str()) == Some(tv));
            if !have {
                p.memory.push(serde_json::json!({ "s": sv, "t": tv, "mt": now_ms() }));
                added += 1;
            }
        }
        self.rev += 1;
        self.dirty = true;
        format!("Імпортовано пар: {added}{}", if rejected > 0 { format!(", пропущено рядків без табуляції: {rejected}") } else { String::new() })
    }

    /// Імпорт глосарія з таблиці (CSV/TSV чи HTML): нові терміни додаються, наявні з іншим перекладом не змінюються.
    pub fn import_terms_table(&mut self, text: &str) -> String {
        let rows = if text.trim_start().starts_with('<') { transly_core::termtable::parse_html_table(text) } else { transly_core::termtable::parse_delimited(text) };
        let table = transly_core::termtable::terms_from_table(&rows, now_ms(), false);
        if table.terms.is_empty() {
            return "У таблиці не знайдено термінів: потрібна колонка «Оригінал» і хоча б одна «Переклад»".into();
        }
        let Some(p) = self.project.as_mut() else { return "Проєкт не відкрито".into() };
        let brought: Vec<transly_core::glossaries::BroughtTerm> = table.terms.iter().map(|t| transly_core::glossaries::BroughtTerm { en: t.en.clone(), uk: t.uk.clone(), alt: t.alt.clone(), note: t.note.clone() }).collect();
        let plan = transly_core::glossaries::plan_glossary_import(&p.terms, &brought);
        let added = transly_core::glossaries::apply_glossary_import(p, &plan, now_ms());
        self.rev += 1;
        self.dirty = true;
        format!("Додано термінів: {added}, уже є: {}, з іншим перекладом (не змінено): {}, пропущено рядків: {}", plan.same.len(), plan.differ.len(), table.skipped)
    }

    /// Гілки (вибори й умови) команд списку `list_key` у файлі `f`. Файл гри розбирається один раз: одразу для всіх сцен файлу.
    fn branch_paths(&self, f: usize, list_key: &str) -> Option<std::rc::Rc<Vec<Vec<transly_core::scenebranch::BranchStep>>>> {
        if let Some((cf, map)) = self.branch_cache.borrow().as_ref() {
            if *cf == f {
                return map.get(list_key).cloned();
            }
        }
        let mut map = std::collections::HashMap::new();
        let v = self.views.get(f)?;
        if let Some(root) = self.game_raw.iter().find(|(n, _)| *n == v.name).and_then(|(_, text)| serde_json::from_str::<serde_json::Value>(text).ok()) {
            for u in &v.units {
                let Some((lk, _)) = transly_core::scene::unit_command(&u.key) else { continue };
                if map.contains_key(&lk) {
                    continue;
                }
                if let Some(list) = transly_core::scenebranch::find_list(&root, &lk) {
                    map.insert(lk, std::rc::Rc::new(transly_core::scenebranch::command_paths(list)));
                }
            }
        }
        // розібрати не вдалося (чи сцен нема): порожній кеш теж кеш, інакше файл розбирався б у кожному кадрі
        let got = map.get(list_key).cloned();
        *self.branch_cache.borrow_mut() = Some((f, map));
        got
    }

    /// Індекс сцен і позицій рядків файлу `f` (будується раз на файл).
    fn ensure_scene_cache(&self, f: usize) {
        if self.scene_cache.borrow().0 == f {
            return;
        }
        let Some(v) = self.views.get(f) else { return };
        *self.scene_pos.borrow_mut() = std::rc::Rc::new(v.units.iter().enumerate().map(|(i, u)| (u.key.clone(), i)).collect());
        *self.scene_cache.borrow_mut() = (f, transly_core::scene::build_scene_index(&v.units));
    }

    /// Сцена вибраного рядка: назва, рядки в порядку гри (з перекладами) і перші рядки сусідніх сцен.
    pub fn scene_view(&self, f: usize, r: usize) -> Option<SceneView> {
        self.views.get(f)?;
        let key = self.unit(f, r)?.key.clone();
        self.ensure_scene_cache(f);
        let cache = self.scene_cache.borrow();
        let idx = cache.1.as_ref()?;
        let sc = transly_core::scene::scene_at(Some(idx), &key)?;
        let pos = self.scene_pos.borrow().clone();
        let at_key = |u: &Unit| pos.get(u.key.as_str()).copied();
        let lines = sc
            .units
            .iter()
            .filter_map(|u| {
                let ri = at_key(u)?;
                let path = transly_core::scene::unit_command(&u.key).and_then(|(lk, idx)| self.branch_paths(f, &lk).and_then(|p| p.get(idx).cloned())).unwrap_or_default();
                Some(SceneLine { row: ri, speaker: self.speaker_of_row(f, ri), source: u.source.clone(), target: self.target_of(f, ri), status: self.status_of(f, ri), current: ri == r, path })
            })
            .collect();
        let first_row = |s: Option<&transly_core::scene::SceneInfo>| s.and_then(|s| s.units.first()).and_then(at_key);
        Some(SceneView {
            title: transly_core::scene::scene_title(sc),
            lines,
            prev: first_row(transly_core::scene::step_scene(Some(idx), &key, -1)),
            next: first_row(transly_core::scene::step_scene(Some(idx), &key, 1)),
        })
    }

    /// Програма гри, обрана перекладачем (зберігається в проєкті).
    pub fn game_exe(&self) -> Option<String> {
        self.project.as_ref()?.settings.get("gameExe")?.as_str().filter(|e| !e.is_empty()).map(String::from)
    }

    /// Запам'ятовує програму гри (після вибору в діалозі): дозволяє її теку платформі.
    pub fn set_game_exe(&mut self, exe: &Path) {
        register_picked_exe(&self.roots, &self.picked, exe);
        if let Some(p) = self.project.as_mut() {
            p.settings.insert("gameExe".into(), serde_json::json!(exe.to_string_lossy()));
            self.dirty = true;
        }
    }

    /// Запускає гру з обраного місця: збирає переклад (з чернетками), кладе в гру тестовий плагін старту зі сцени й запускає програму.
    pub fn play_from(&mut self, f: usize, r: usize, from_line: bool) -> Result<String, String> {
        self.game_exe().ok_or("Спершу оберіть програму гри")?;
        self.dir.as_ref().ok_or("Проєкт не відкрито")?;
        let key = self.unit(f, r).map(|u| u.key.clone()).ok_or("Немає рядка")?;
        let file = self.views[f].name.clone();
        // рядок сцени (репліка, подія): гра починається в ній; рядок бази (предмет, навичка, ворог, стан): меню предметів чи навичок, чи бій
        let (src, place) = match transly_core::jump::jump_target(&file, &key, &self.game_files(), from_line, 0) {
            Some(t) => (transly_core::jump::jump_plugin(&t), "зі сцени".to_string()),
            None => {
                let d = transly_core::jump::db_jump_target(&file, &key).ok_or("З цього рядка гру запустити не можна: це не рядок сцени, предмета, зброї, броні, навички, ворога чи стану")?;
                let place = match (d.file, d.kind) {
                    ("Skills", "menu") => "в меню навичок",
                    (_, "menu") => "в меню предметів",
                    _ => "у бою",
                };
                (transly_core::jump::jump_plugin_db(&d), place.to_string())
            }
        };
        // герой, обраний для запуску, веде групу (чи грає сам)
        let src = match self.play_hero() {
            Some(h) => {
                // рід ставиться лише коли перекладач його обрав для героя (і гра має перемикачі роду)
                let gender = self.gender_switches().zip(self.hero_gender(h.actor)).map(|((male, female), is_female)| transly_core::jump::GenderSwitches { male, female, is_female });
                transly_core::jump::with_hero(&src, h, gender)
            }
            None => src,
        };
        self.start_build(self.build_defaults(), AfterBuild::Jump(src, place))
    }

    /// Герої бази (`Actors.json`): номер і ім'я (переклад, а коли його нема, оригінал), у порядку бази.
    pub fn actors(&self) -> Vec<(u64, String)> {
        {
            let mut c = self.hero_cache.borrow_mut();
            if c.rev != self.rev {
                *c = HeroCache { rev: self.rev, ..Default::default() };
            }
            if let Some(v) = &c.actors {
                return v.clone();
            }
        }
        let v = self.actors_uncached();
        self.hero_cache.borrow_mut().actors = Some(v.clone());
        v
    }

    fn actors_uncached(&self) -> Vec<(u64, String)> {
        let Some(fi) = self.views.iter().position(|v| v.name.rsplit('/').next() == Some("Actors.json")) else { return Vec::new() };
        self.views[fi]
            .units
            .iter()
            .enumerate()
            .filter_map(|(ri, u)| {
                let id: u64 = u.key.strip_prefix('[')?.strip_suffix("].name")?.parse().ok()?;
                let tr = self.target_of(fi, ri);
                Some((id, if tr.is_empty() { self.source_of(fi, ri) } else { tr }))
            })
            .collect()
    }

    /// Рядок імені героя в `Actors.json`: (файл, рядок) — звідси беруться його обличчя й переклад імені.
    pub fn actor_row(&self, id: u64) -> Option<(usize, usize)> {
        let fi = self.views.iter().position(|v| v.name.rsplit('/').next() == Some("Actors.json"))?;
        let key = format!("[{id}].name");
        Some((fi, self.views[fi].units.iter().position(|u| u.key == key)?))
    }

    /// Чи в запуску герой «лише він» (типово так): не залежить від того, чи герой уже обраний.
    pub fn play_solo(&self) -> bool {
        self.project.as_ref().and_then(|p| p.settings.get("playSolo")).and_then(|v| v.as_bool()).unwrap_or(true)
    }

    /// Запам'ятовує «лише він / він веде групу»; обраному героєві режим застосовується одразу.
    pub fn set_play_solo(&mut self, solo: bool) {
        let hero = self.play_hero();
        let Some(p) = self.project.as_mut() else { return };
        p.settings.insert("playSolo".into(), serde_json::json!(solo));
        self.dirty = true;
        if let Some(h) = hero {
            self.set_play_hero(Some(transly_core::jump::Hero { solo, ..h }));
        }
    }

    /// Герой, за якого перекладач запускає гру зі сцени (зберігається в проєкті): `None` — як у грі. Героя, якого в базі вже нема, не віддає.
    pub fn play_hero(&self) -> Option<transly_core::jump::Hero> {
        let v = self.project.as_ref()?.settings.get("playHero")?;
        let actor = v.get("actor")?.as_u64()?;
        let solo = v.get("solo").and_then(|x| x.as_bool()).unwrap_or(false);
        self.actors().iter().any(|(id, _)| *id == actor).then_some(transly_core::jump::Hero { actor, solo })
    }

    /// Перемикачі роду гри: номери перемикачів `MALE_CLASS` і `FEMALE_CLASS` із `System.json` (за назвою). `None`, коли таких нема:
    /// тоді рід героя в запуску не ставиться.
    pub fn gender_switches(&self) -> Option<(u64, u64)> {
        {
            let mut c = self.hero_cache.borrow_mut();
            if c.rev != self.rev {
                *c = HeroCache { rev: self.rev, ..Default::default() };
            }
            if let Some(v) = &c.switches {
                return *v;
            }
        }
        let v = self.gender_switches_uncached();
        self.hero_cache.borrow_mut().switches = Some(v);
        v
    }

    fn gender_switches_uncached(&self) -> Option<(u64, u64)> {
        // лише `System.json`: цей виклик іде щокадру для кожного героя в списку, а розбір усіх файлів гри (`game_files`) — це секунди
        let text = self.game_raw.iter().find(|(n, _)| n.rsplit('/').next() == Some("System.json")).map(|(_, t)| t)?;
        let names = serde_json::from_str::<serde_json::Value>(text).ok()?.get("switches")?.as_array()?.clone();
        let find = |want: &str| names.iter().position(|n| n.as_str().is_some_and(|n| n.trim().eq_ignore_ascii_case(want))).map(|i| i as u64);
        Some((find("MALE_CLASS")?, find("FEMALE_CLASS")?))
    }

    /// Рід героя для запуску, який позначив перекладач: `Some(false)` — чоловічий, `Some(true)` — жіночий, `None` — не обрано (перемикачі роду не чіпаються).
    /// Читає й старий запис `heroFemale` (там рід був завжди).
    pub fn hero_gender(&self, actor: u64) -> Option<bool> {
        let st = &self.project.as_ref()?.settings;
        let key = actor.to_string();
        if let Some(v) = st.get("heroGender").and_then(|v| v.get(&key)).and_then(|v| v.as_str()) {
            return match v {
                "f" => Some(true),
                "m" => Some(false),
                _ => None,
            };
        }
        st.get("heroFemale").and_then(|v| v.get(&key)).and_then(|v| v.as_bool())
    }

    /// Запам'ятовує рід героя; `None` знімає вибір.
    pub fn set_hero_gender(&mut self, actor: u64, gender: Option<bool>) {
        let Some(p) = self.project.as_mut() else { return };
        let key = actor.to_string();
        if let Some(old) = p.settings.get_mut("heroFemale").and_then(|v| v.as_object_mut()) {
            old.remove(&key);
        }
        let slot = p.settings.entry("heroGender").or_insert_with(|| serde_json::json!({}));
        if let Some(m) = slot.as_object_mut() {
            match gender {
                Some(f) => m.insert(key, serde_json::json!(if f { "f" } else { "m" })),
                None => m.remove(&key),
            };
            self.dirty = true;
        }
    }

    /// Запам'ятовує героя для запуску зі сцени (`None` — «як у грі»).
    pub fn set_play_hero(&mut self, hero: Option<transly_core::jump::Hero>) {
        let Some(p) = self.project.as_mut() else { return };
        match hero {
            Some(h) => p.settings.insert("playHero".into(), serde_json::json!({ "actor": h.actor, "solo": h.solo })),
            None => p.settings.remove("playHero"),
        };
        self.dirty = true;
    }

    /// Прибирає тестовий плагін зі старту з гри.
    pub fn remove_jump_plugin(&mut self) -> Result<String, String> {
        let dir = self.dir.as_ref().ok_or("Проєкт не відкрито")?;
        let changed = restore_jump(&self.roots, &dir.to_string_lossy())?;
        Ok(if changed { "Тестовий плагін прибрано з гри".into() } else { "Тестового плагіна в грі не було".into() })
    }

    /// Хто говорить у рядку: власне ім'я з гри, потім відображення перекладача (надруковане ім'я, обличчя, позначка, подія).
    pub fn speaker_of_row(&self, f: usize, r: usize) -> String {
        let Some(u) = self.unit(f, r) else { return String::new() };
        let row = transly_core::speakers::SpeakerRow { speaker: &u.speaker, face: u.face.as_deref(), event: u.event.as_deref(), note: u.note.as_deref(), source: Some(&u.source) };
        transly_core::speakers::speaker_of(&row, self.project.as_ref().and_then(|p| p.speakers.as_ref()))
    }

    /// Кандидати в мовці з рядків гри (імена в тексті, обличчя, позначки, події) і вже задане ім'я кожного.
    pub fn speaker_candidates(&self) -> Vec<(transly_core::speakers::SpeakerCandidate, String)> {
        let map = self.project.as_ref().and_then(|p| p.speakers.as_ref());
        transly_core::speakers::speaker_candidates(&self.views, 3)
            .into_iter()
            .map(|c| {
                let name = map.and_then(|m| m.get(&c.key)).and_then(|v| v.get("name")).and_then(|n| n.as_str()).unwrap_or("").to_string();
                (c, name)
            })
            .collect()
    }

    /// Записує імена мовців: порожнє ім'я прибирає відображення.
    pub fn set_speakers(&mut self, names: &[(String, String)]) -> String {
        let Some(p) = self.project.as_mut() else { return "Проєкт не відкрито".into() };
        let now = now_ms();
        let map = p.speakers.get_or_insert_with(Default::default);
        let mut changed = 0;
        for (key, name) in names {
            let name = transly_core::js::trim(name);
            let cur = map.get(key).and_then(|v| v.get("name")).and_then(|n| n.as_str()).unwrap_or("");
            if cur == name {
                continue;
            }
            changed += 1;
            if name.is_empty() {
                map.shift_remove(key);
            } else {
                map.insert(key.clone(), serde_json::json!({ "name": name, "mt": now }));
            }
        }
        if changed > 0 {
            self.rev += 1;
            self.dirty = true;
        }
        format!("Імен мовців змінено: {changed}")
    }

    /// Додає довідкову мову: тека тієї самої гри іншою мовою; кожен рядок зіставляється з її рядком за ключем чи вирівнюванням.
    pub fn import_reference(&mut self, dir: &Path, lang: &str) -> Result<String, String> {
        let lang = transly_core::js::trim(lang).to_lowercase();
        if lang.is_empty() {
            return Err("Вкажіть код мови, наприклад ru або pl".into());
        }
        let opts = self.extract_options();
        // читання теки довідкової мови не повинне переносити «теку гри» (її використовують збірка, запуск і переглядач коду)
        let game_dir = self.data_dir.borrow().clone();
        let loaded = self.load_dir(dir, &Default::default(), &mut |_| opts.clone());
        *self.data_dir.borrow_mut() = game_dir;
        let (_, ref_views) = loaded?;
        let mut texts: indexmap::IndexMap<String, transly_core::reference::Reference> = indexmap::IndexMap::new();
        let mut n = 0;
        for v in &self.views {
            let Some(rv) = ref_views.iter().find(|r| r.name == v.name) else { continue };
            let r = transly_core::reference::align_reference(&v.units, &rv.units);
            n += r.len();
            texts.insert(v.name.clone(), r);
        }
        if n == 0 {
            return Err("У цій теці не знайдено рядків, що відповідають вашій грі".into());
        }
        let p = self.project.as_mut().ok_or("Проєкт не відкрито")?;
        let cur: Option<transly_core::reference::ReferenceBundle> = p.reference.as_ref().and_then(|v| serde_json::from_value(v.clone()).ok());
        let bundle = transly_core::reference::with_reference(cur.as_ref(), transly_core::reference::ReferenceSet { lang: lang.clone(), texts });
        p.reference = serde_json::to_value(&bundle).ok();
        *self.ref_cache.borrow_mut() = None;
        self.rev += 1;
        self.dirty = true;
        Ok(format!("Довідкова мова «{lang}»: зіставлено рядків {n}"))
    }

    /// Підставляє проєкт і скидає кеші, що залежать від його вмісту.
    fn set_project(&mut self, p: SavedProject) {
        self.project = Some(p);
        *self.ref_cache.borrow_mut() = None;
    }

    /// Довідкові мови проєкту, розібрані один раз (а не щокадру).
    fn reference_bundle(&self) -> Option<std::rc::Rc<transly_core::reference::ReferenceBundle>> {
        let mut c = self.ref_cache.borrow_mut();
        if c.is_none() {
            let b: Option<transly_core::reference::ReferenceBundle> = self.project.as_ref().and_then(|p| p.reference.as_ref()).and_then(|x| serde_json::from_value(x.clone()).ok());
            *c = Some(b.map(std::rc::Rc::new));
        }
        c.as_ref().and_then(|b| b.clone())
    }

    /// Довідкові мови з кількістю зіставлених рядків: (код, рядків).
    pub fn reference_info(&self) -> Vec<(String, usize)> {
        let Some(b) = self.reference_bundle() else { return vec![] };
        std::iter::once((&b.lang, &b.texts)).chain(b.extra.iter().flatten().map(|s| (&s.lang, &s.texts))).map(|(l, t)| (l.clone(), t.values().map(|m| m.len()).sum())).collect()
    }

    /// Чи сховано довідкову мову в редагуванні.
    pub fn reference_hidden(&self, lang: &str) -> bool {
        self.ref_hidden.contains(lang)
    }

    /// Чи закріплена довідка цієї мови під оригіналом.
    pub fn reference_pinned(&self, lang: &str) -> bool {
        self.ref_pinned.contains(lang)
    }

    /// Закріплює чи відкріплює довідку мови під оригіналом (запам'ятовується).
    pub fn toggle_reference_pin(&mut self, lang: &str) {
        if !self.ref_pinned.remove(lang) {
            self.ref_pinned.insert(lang.to_string());
        }
        if let Some(p) = local_file("ref-pinned.txt") {
            let _ = std::fs::create_dir_all(p.parent().unwrap_or(std::path::Path::new(".")));
            let _ = std::fs::write(p, self.ref_pinned.iter().cloned().collect::<Vec<_>>().join("\n"));
        }
    }

    /// Показує чи ховає довідкову мову в редагуванні (запам'ятовується).
    pub fn toggle_reference(&mut self, lang: &str) {
        if !self.ref_hidden.remove(lang) {
            self.ref_hidden.insert(lang.to_string());
        }
        if let Some(p) = local_file("ref-hidden.txt") {
            let _ = std::fs::create_dir_all(p.parent().unwrap_or(std::path::Path::new(".")));
            let _ = std::fs::write(p, self.ref_hidden.iter().cloned().collect::<Vec<_>>().join("\n"));
        }
    }

    /// Прибирає довідкову мову з проєкту (її можна додати знову).
    pub fn remove_reference(&mut self, lang: &str) -> String {
        let Some(p) = self.project.as_mut() else { return "Проєкт не відкрито".into() };
        let cur: Option<transly_core::reference::ReferenceBundle> = p.reference.as_ref().and_then(|v| serde_json::from_value(v.clone()).ok());
        p.reference = transly_core::reference::without_reference(cur.as_ref(), lang).and_then(|b| serde_json::to_value(&b).ok());
        *self.ref_cache.borrow_mut() = None;
        self.rev += 1;
        self.dirty = true;
        format!("Довідкову мову «{lang}» прибрано")
    }

    /// Коди довідкових мов, доданих до проєкту.
    pub fn reference_langs(&self) -> Vec<String> {
        let Some(b) = self.reference_bundle() else { return vec![] };
        std::iter::once(b.lang.clone()).chain(b.extra.iter().flatten().map(|s| s.lang.clone())).collect()
    }

    /// Довідкові переклади рядка: (код мови, текст).
    pub fn references_of(&self, f: usize, r: usize) -> Vec<(String, String)> {
        let Some(v) = self.views.get(f) else { return vec![] };
        let Some(u) = v.units.get(r) else { return vec![] };
        let Some(b) = self.reference_bundle() else { return vec![] };
        let sets = std::iter::once((&b.lang, &b.texts)).chain(b.extra.iter().flatten().map(|s| (&s.lang, &s.texts)));
        sets.filter_map(|(lang, texts)| texts.get(&v.name).and_then(|m| m.get(&u.key)).map(|t| (lang.clone(), t.clone()))).collect()
    }

    /// Групи проєкту: (id, назва, колір, рядків, перекладено).
    pub fn groups_view(&self) -> Vec<GroupInfo> {
        let Some(p) = self.project.as_ref() else { return vec![] };
        let data = transly_core::groups::GroupData::of(p);
        let rows = transly_core::groups::group_rows(&data, &self.views);
        transly_core::groups::live_groups(&data)
            .into_iter()
            .map(|g| {
                let rs = rows.get(&g.id).cloned().unwrap_or_default();
                let pr = transly_core::groups::rows_progress(&rs, &p.files);
                GroupInfo { id: g.id, name: g.name, color: g.color.unwrap_or_default(), rows: pr.total, translated: pr.translated }
            })
            .collect()
    }

    fn with_groups<R>(&mut self, f: impl FnOnce(&mut transly_core::groups::GroupData, &[FileView]) -> R) -> Option<R> {
        let p = self.project.as_mut()?;
        let mut data = transly_core::groups::GroupData::of(p);
        let r = f(&mut data, &self.views);
        data.apply(p);
        self.rev += 1;
        self.dirty = true;
        Some(r)
    }

    fn rand_suffix() -> String {
        let mut r = Self::seeded_rand();
        (0..4).map(|_| char::from_digit(r() % 36, 36).unwrap_or('0')).collect()
    }

    pub fn create_group(&mut self, name: &str) -> String {
        let suffix = Self::rand_suffix();
        let now = now_ms();
        match self.with_groups(|d, _| transly_core::groups::create_group(d, name, now, None, &suffix)).flatten() {
            Some(g) => format!("Група «{}»", g.name),
            None => "Назва групи порожня".into(),
        }
    }

    pub fn delete_group(&mut self, id: &str) {
        let now = now_ms();
        if self.group_filter.as_deref() == Some(id) {
            self.group_filter = None;
        }
        self.with_groups(|d, _| transly_core::groups::delete_group(d, id, now));
    }

    /// Кладе рядок (`scope` 0), його сцену (1) чи його файл (2) у групу (None — поза групами). Повертає, скільки рядків змінилося.
    pub fn place_in_group(&mut self, f: usize, r: usize, scope: u8, id: Option<&str>) -> usize {
        let (Some(file), Some(key)) = (self.views.get(f).map(|v| v.name.clone()), self.unit(f, r).map(|u| u.key.clone())) else { return 0 };
        let now = now_ms();
        let rows: Vec<transly_core::groups::RowRef> = match scope {
            0 => vec![transly_core::groups::RowRef { file: file.clone(), key }],
            1 => self.scene_view(f, r).map(|sv| sv.lines.iter().filter_map(|l| self.unit(f, l.row).map(|u| transly_core::groups::RowRef { file: file.clone(), key: u.key.clone() })).collect()).unwrap_or_default(),
            _ => vec![],
        };
        let before = self.groups_view().iter().map(|g| g.rows).sum::<usize>();
        let n = self.with_groups(|d, views| {
            if scope == 2 {
                transly_core::groups::place_file(d, &file, id, now);
                0
            } else {
                transly_core::groups::place_rows(d, views, &rows, id, now)
            }
        });
        let after = self.groups_view().iter().map(|g| g.rows).sum::<usize>();
        let _ = before;
        n.filter(|n| *n > 0).unwrap_or_else(|| after.abs_diff(before))
    }

    /// Автоматичні групи: за мовцями (`by_speaker`) чи за сценами. Створює групи з рядками й повертає їх кількість.
    pub fn auto_groups(&mut self, by_speaker: bool) -> usize {
        let now = now_ms();
        let speakers = self.project.as_ref().and_then(|p| p.speakers.clone());
        let auto = if by_speaker { transly_core::groups::group_by_speaker(&self.views, speakers.as_ref()) } else { transly_core::groups::group_by_scene(&self.views) };
        let suffixes: Vec<String> = (0..auto.len()).map(|_| Self::rand_suffix()).collect();
        let n = auto.len().min(200);
        self.with_groups(|d, views| {
            for (a, sfx) in auto.iter().zip(&suffixes).take(200) {
                let name = match &a.sub {
                    Some(sub) => format!("{sub}: {}", a.name),
                    None => a.name.clone(),
                };
                if let Some(g) = transly_core::groups::create_group(d, &name, now, None, sfx) {
                    transly_core::groups::place_rows(d, views, &a.rows, Some(&g.id), now);
                }
            }
        });
        n
    }

    /// Гілки перекладу: (назва, рядків, поточна).
    pub fn branches_view(&self) -> Vec<(String, usize, bool)> {
        let Some(p) = self.project.as_ref() else { return vec![] };
        let cur = transly_core::branches::branch_of(p);
        transly_core::branches::branch_names(p).into_iter().map(|n| (transly_core::branches::rows_in(p, &n), n)).map(|(c, n)| { let is = n == cur; (n, c, is) }).collect()
    }

    /// «Від»: з якої гілки зроблено цю (для основної — «основна», для невідомої — «—»).
    pub fn branch_from(&self, name: &str) -> String {
        if name == transly_core::branches::MAIN {
            return "основна".into();
        }
        self.project.as_ref().and_then(|p| p.branches.as_ref()).and_then(|b| b.get(name)).and_then(|b| b.from.clone()).unwrap_or_else(|| "—".into())
    }

    /// «Скинути проєкт»: порожній проєкт на місці поточного; назва, колір і папка гри лишаються (`KEEP_ON_RESET` у вебі). Гра перечитується з диска.
    pub fn reset_project(&mut self) -> Result<String, String> {
        let old = self.project.take().ok_or("Проєкт не відкрито")?;
        let dir = self.dir.clone().ok_or("Гру не відкрито")?;
        let mut fresh = transly_core::project::empty_project(&old.name, &old.source_lang, &old.target_lang);
        fresh.reset_epoch = old.reset_epoch.max(now_ms());
        for k in ["nameFrom", "title", "folderName", "iconText", "hue"] {
            if let Some(v) = old.settings.get(k) {
                fresh.settings.insert(k.into(), v.clone());
            }
        }
        self.set_project(fresh);
        self.dirty = true;
        self.save_project()?;
        self.open_game(&dir)?;
        Ok("Проєкт скинуто".into())
    }

    pub fn current_branch(&self) -> String {
        self.project.as_ref().map(transly_core::branches::branch_of).unwrap_or_default()
    }

    fn set_project_branch(&mut self, r: Result<SavedProject, String>) -> Result<(), String> {
        let np = r?;
        self.set_project(np);
        self.rev += 1;
        self.dirty = true;
        Ok(())
    }

    pub fn create_branch(&mut self, name: &str) -> Result<(), String> {
        let p = self.project.as_ref().ok_or("Проєкт не відкрито")?;
        let r = transly_core::branches::create_branch(p, name, now_ms());
        self.set_project_branch(r)
    }

    pub fn switch_branch(&mut self, name: &str) -> Result<(), String> {
        let p = self.project.as_ref().ok_or("Проєкт не відкрито")?;
        let r = transly_core::branches::switch_branch(p, name);
        self.set_project_branch(r)
    }

    pub fn delete_branch(&mut self, name: &str) -> Result<(), String> {
        let p = self.project.as_ref().ok_or("Проєкт не відкрито")?;
        let r = transly_core::branches::delete_branch(p, name, now_ms());
        self.set_project_branch(r)
    }

    /// Зливає гілку в поточну: нові й змінені рядки беруться, конфлікти й вичитані лишаються. Одна дія журналу з «Скасувати».
    pub fn merge_branch(&mut self, source: &str) -> Result<String, String> {
        let p = self.project.as_ref().ok_or("Проєкт не відкрито")?;
        let rows = transly_core::branches::diff_branches(p, source)?;
        let conflicts = rows.iter().filter(|r| r.kind == transly_core::branches::DiffKind::Conflict).count();
        let plan = transly_core::branches::plan_merge(p, &rows, &transly_core::branches::default_decision, now_ms());
        let n = plan.changes.len();
        let who = self.who();
        let mut rand = Self::seeded_rand();
        let p = self.project.as_mut().ok_or("Проєкт не відкрито")?;
        if n > 0 {
            let id = commit_rows(&mut p.files, &plan.changes, &plan.kind, &who, now_ms(), None, &mut rand);
            self.note_undo(&id);
            self.rev += 1;
            self.dirty = true;
        }
        Ok(format!("Злито рядків: {n}; конфліктів лишилось (поточна гілка збережена): {conflicts}"))
    }

    /// Рядки з таким самим оригіналом: (усього інших, порожніх, старіших, змінених після еталона). None, коли двійників нема чи еталона ще нема.
    pub fn link_info(&self, f: usize, r: usize) -> Option<(usize, usize, usize, usize)> {
        let p = self.project.as_ref()?;
        let key = self.unit(f, r)?.key.clone();
        let idx = self.links();
        let others = idx.others(&self.views[f].name, &key);
        if others == 0 {
            return None;
        }
        match transly_core::links::plan_link_sync(p, &idx, &self.views[f].name, &key) {
            Some(plan) => Some((others, plan.fills.len(), plan.updates.len(), plan.edited.len())),
            None => Some((others, 0, 0, 0)),
        }
    }

    /// Головний рядок гнізда і чи цей рядок від'єднаний: (цей рядок головний, від'єднаний).
    #[cfg(test)]
    pub fn link_flags(&self, f: usize, r: usize) -> Option<(bool, bool)> {
        self.copies_info(f, r).map(|i| (i.is_main, i.unlinked))
    }

    /// Усе про копії рядка для картки «Копії»: скільки їх, що з ними не так, чи цей рядок головний (або окремий), і чий він наслідує.
    pub fn copies_info(&self, f: usize, r: usize) -> Option<CopiesInfo> {
        let (others, fills, updates, edited) = self.link_info(f, r)?;
        let p = self.project.as_ref()?;
        let key = self.unit(f, r)?.key.clone();
        let idx = self.links();
        let v = transly_core::links::link_view(p, &idx, &self.views[f].name, &key)?;
        let is_main = v.main == Some(v.self_i);
        let unlinked = v.rows[v.self_i].state == transly_core::links::LinkState::Unlinked;
        // головний рядок для людини: «Map001 · рядок 2» (а не службовий ідентифікатор)
        let main_ref = v.reference.filter(|i| *i != v.self_i).map(|i| {
            let r = &v.rows[i];
            let row = self.views.iter().find(|x| x.name == r.file).and_then(|x| x.units.iter().position(|y| y.key == r.key)).map_or(0, |p| p + 1);
            format!("{} · рядок {row}", r.file.trim_end_matches(".json"))
        });
        Some(CopiesInfo { others, fills, updates, edited, is_main, unlinked, main_ref })
    }

    /// «Показати ще»: таблиця з оригіналом рядка в пошуку (без інших фільтрів), щоб було видно всі копії; пошук тримається й
    /// у решті файлів. Повертає, що вписано в пошук.
    pub fn show_copies(&mut self, f: usize, r: usize) -> String {
        let src = self.source_of(f, r);
        let q = if src.contains('\n') { src.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("").to_string() } else { src.trim().to_string() };
        self.filter = Filter::All;
        self.group_filter = None;
        self.speaker_filter = None;
        self.rows_filter = None;
        self.search = q.clone();
        q
    }

    /// Копіює переклад рядка в його двійників (порожні й старіші; змінені — лише з `with_edited`). Чернетки, одна дія журналу зі «Скасувати».
    pub fn apply_links(&mut self, f: usize, r: usize, with_edited: bool) -> usize {
        let Some(p) = self.project.as_ref() else { return 0 };
        let Some(key) = self.unit(f, r).map(|u| u.key.clone()) else { return 0 };
        let idx = self.links();
        let Some(plan) = transly_core::links::plan_link_sync(p, &idx, &self.views[f].name, &key) else { return 0 };
        let Some(rf) = plan.view.reference else { return 0 };
        let reference = plan.view.rows[rf].target.clone();
        let mut pick: Vec<usize> = plan.fills.iter().chain(plan.updates.iter()).copied().collect();
        if with_edited {
            pick.extend(plan.edited.iter().copied());
        }
        let rows: Vec<&transly_core::links::LinkRowView> = pick.iter().map(|&i| &plan.view.rows[i]).collect();
        let changes = transly_core::links::link_changes(&reference, &rows, now_ms());
        let n = changes.len();
        if n == 0 {
            return 0;
        }
        let who = self.who();
        let mut rand = Self::seeded_rand();
        let Some(p) = self.project.as_mut() else { return 0 };
        let id = commit_rows(&mut p.files, &changes, "links", &who, now_ms(), None, &mut rand);
        self.note_undo(&id);
        self.rev += 1;
        self.dirty = true;
        n
    }

    /// Що поширить «Поширити переклад…» для групи однакових рядків: еталон і рядки, які можна оновити (порожні, старіші, змінені пізніше).
    /// `Err` — слово для користувача, чому діалог не потрібен.
    pub fn link_sync(&self, file: &str, key: &str) -> Result<LinkSync, String> {
        use transly_core::links::LinkState;
        let p = self.project.as_ref().ok_or("Проєкт не відкрито")?;
        let idx = self.links();
        let plan = transly_core::links::plan_link_sync(p, &idx, file, key).ok_or("Для цих рядків немає чого поширювати: жоден не надіслано")?;
        let rf = plan.view.reference.ok_or("Для цих рядків немає чого поширювати: жоден не надіслано")?;
        let mut order: Vec<usize> = plan.fills.iter().chain(plan.updates.iter()).chain(plan.edited.iter()).copied().collect();
        if order.is_empty() {
            return Err("Зв’язані рядки вже однакові".into());
        }
        let word = |s: LinkState| match s {
            LinkState::Main => "еталон",
            LinkState::Same => "такий самий",
            LinkState::Empty => "без перекладу",
            LinkState::Differs => "інший",
            LinkState::Edited => "змінено пізніше",
            LinkState::Unlinked => "відв’язано",
            LinkState::Draft => "чернетка",
        };
        let items: Vec<LinkItem> = order.drain(..).map(|i| &plan.view.rows[i]).map(|r| LinkItem { file: r.file.clone(), key: r.key.clone(), state: word(r.state), edited: r.state == LinkState::Edited, approved: r.status == transly_core::model::Status::Appr, target: r.target.clone() }).collect();
        Ok(LinkSync { file: file.to_string(), key: key.to_string(), text: plan.view.text.clone(), reference: plan.view.rows[rf].target.clone(), ref_file: plan.view.rows[rf].file.clone(), main: plan.view.main.is_some(), items })
    }

    /// Записує еталон у позначені рядки групи: чернетки, одна дія журналу зі «Скасувати». Скільки рядків змінено.
    pub fn apply_link_picks(&mut self, file: &str, key: &str, picked: &std::collections::HashSet<(String, String)>) -> usize {
        let Some(p) = self.project.as_ref() else { return 0 };
        let idx = self.links();
        let Some(plan) = transly_core::links::plan_link_sync(p, &idx, file, key) else { return 0 };
        let Some(rf) = plan.view.reference else { return 0 };
        let reference = plan.view.rows[rf].target.clone();
        let rows: Vec<&transly_core::links::LinkRowView> = plan.fills.iter().chain(plan.updates.iter()).chain(plan.edited.iter()).map(|&i| &plan.view.rows[i]).filter(|r| picked.contains(&(r.file.clone(), r.key.clone()))).collect();
        let changes = transly_core::links::link_changes(&reference, &rows, now_ms());
        let n = changes.len();
        if n == 0 {
            return 0;
        }
        let who = self.who();
        let mut rand = Self::seeded_rand();
        let Some(p) = self.project.as_mut() else { return 0 };
        let id = commit_rows(&mut p.files, &changes, "links", &who, now_ms(), None, &mut rand);
        self.note_undo(&id);
        self.rev += 1;
        self.dirty = true;
        n
    }

    /// Правила форми: (id, назва, пояснення, рівень, рядків із приміткою у файлі, виправних).
    pub fn qa_rules_view(&self, f: usize) -> Vec<QaRuleRow> {
        if let Some((rev, file, rows)) = self.qa_view_cache.borrow().as_ref() {
            if *rev == self.rev && *file == f {
                return rows.clone();
            }
        }
        let rows = self.qa_rules_compute(f);
        *self.qa_view_cache.borrow_mut() = Some((self.rev, f, rows.clone()));
        rows
    }

    fn qa_rules_compute(&self, f: usize) -> Vec<QaRuleRow> {
        let Some(p) = self.project.as_ref() else { return vec![] };
        let opts = self.qa_options();
        let rules = transly_core::qaconfig::qa_of(p.settings.get("qa"));
        let stats = self.views.get(f).map(|v| transly_core::qaadvice::rule_stats(v, &p.files, &opts)).unwrap_or_default();
        transly_core::qarules::all_rules()
            .map(|r| {
                let st = stats.iter().find(|s| s.id == r.id);
                (r.id.to_string(), r.title.to_string(), r.explain.to_string(), rules.sev[r.id].as_str().to_string(), st.map_or(0, |s| s.rows), st.map_or(0, |s| s.fixable))
            })
            .collect()
    }

    pub fn set_rule_level(&mut self, id: &str, level: &str) {
        let Some(l) = transly_core::qarules::RuleSeverity::parse(level) else { return };
        let Some(p) = self.project.as_mut() else { return };
        let q = transly_core::qaconfig::with_rule_level(p.settings.get("qa"), id, l);
        p.settings.insert("qa".into(), q);
        p.settings_at = Some(now_ms());
        self.rev += 1;
        self.dirty = true;
    }

    /// Виправляє правило в усіх файлах однією дією журналу.
    pub fn fix_qa_rule(&mut self, id: &str) -> usize {
        self.fix_qa_rule_as(id, false)
    }

    /// Те саме, але правило типографіки (типово вимкнене) вмикається лише на час виправлення: в налаштуваннях проєкту воно не вмикається.
    pub fn fix_qa_rule_forced(&mut self, id: &str) -> usize {
        self.fix_qa_rule_as(id, true)
    }

    fn fix_qa_rule_as(&mut self, id: &str, force: bool) -> usize {
        let Some(p) = self.project.as_ref() else { return 0 };
        let mut opts = self.qa_options();
        if force {
            if let Some(r) = opts.rules.as_mut() {
                r.sev.insert(id.to_string(), transly_core::qarules::RuleSeverity::Warn);
            }
        }
        let changes = transly_core::qaadvice::fix_rule(&self.views, &p.files, id, &opts, now_ms());
        let n = changes.len();
        if n == 0 {
            return 0;
        }
        let who = self.who();
        let mut rand = Self::seeded_rand();
        let Some(p) = self.project.as_mut() else { return 0 };
        let cid = commit_rows(&mut p.files, &changes, "qafix", &who, now_ms(), None, &mut rand);
        self.note_undo(&cid);
        self.rev += 1;
        self.dirty = true;
        n
    }

    /// Налаштування перенесення рядків проєкту.
    pub fn wrap_settings(&self) -> transly_core::wrapconfig::WrapSettings {
        let raw = self.project.as_ref().and_then(|p| p.settings.get("wrap"));
        let mut w = transly_core::wrapconfig::wrap_of(raw);
        // гра міряє рядки в пікселях, тож без явного вибору в проєкті ширина лічиться в пікселях (символи залишаються вибором перекладача)
        if raw.and_then(|r| r.get("unit")).is_none() {
            w.unit = transly_core::wrapconfig::WrapUnit::Px;
        }
        // вікно й шрифт беруться з гри (`System.json`), поки перекладач не задав свої
        if let (None, Some((width, font))) = (raw.and_then(|r| r.get("px")), self.game_px) {
            w.px = transly_core::wrapconfig::Px { width, font };
        }
        // перенос слів по складах («ве-лики») за потреби щільно заповнювати рядок: без явного вибору в проєкті слова переносяться, коли це краще заповнює рядок
        if raw.and_then(|r| r.get("hyphen")).is_none() {
            w.hyphen = transly_core::wrapconfig::HyphenMode::Fill;
        }
        w
    }

    /// Ширини літер шрифту гри: чим виміряно (щоб не міряти двічі) і сам знімок.
    pub fn glyph_key(&self) -> Option<&GlyphKey> {
        self.glyphs.as_ref().map(|(k, _)| k)
    }

    pub fn set_glyphs(&mut self, key: GlyphKey, g: std::sync::Arc<transly_core::wrap::GlyphWidths>) {
        self.glyphs = Some((key, g));
    }

    pub fn glyphs(&self) -> Option<std::sync::Arc<transly_core::wrap::GlyphWidths>> {
        self.glyphs.as_ref().map(|(_, g)| g.clone())
    }

    pub fn set_wrap_settings(&mut self, w: &transly_core::wrapconfig::WrapSettings) {
        let Some(p) = self.project.as_mut() else { return };
        p.settings.insert("wrap".into(), serde_json::to_value(w).unwrap_or_default());
        p.settings_at = Some(now_ms());
        self.rev += 1;
        self.dirty = true;
    }

    /// План переносу для показу рядків «як у грі»: рахується раз на зміну даних чи налаштувань.
    fn wrap_view_plan(&self) -> Option<std::rc::Rc<transly_core::wrap::WrapPlan>> {
        let key = (self.rev, self.glyphs.is_some());
        if let Some((k, plan)) = self.wrap_plan_cache.borrow().as_ref() {
            if *k == key {
                return plan.clone();
            }
        }
        let plan = self.qa_options().wrap.filter(|p| !p.disabled).map(std::rc::Rc::new);
        *self.wrap_plan_cache.borrow_mut() = Some((key, plan.clone()));
        plan
    }

    /// Переклад рядка так, як його розіб'є перенос для гри (дефіс у кінці рядка, де слово розірвано). `None`: рядок не повідомлення, перенос
    /// вимкнено чи текст уже такий, як його розіб'є перенос.
    pub fn wrap_view_text(&self, f: usize, r: usize, text: &str) -> Option<String> {
        if text.trim().is_empty() {
            return None;
        }
        let u = self.unit(f, r)?;
        let plan = self.wrap_view_plan()?;
        let m = transly_core::wrap::MessageLike { kind: Some(transly_core::build::kind_str(&u.kind).into()), key: Some(u.key.clone()), face: u.face.clone(), source: Some(u.source.clone()) };
        if !transly_core::wrap::is_message_unit(&m) {
            return None;
        }
        let r = transly_core::wrap::wrap_message(&plan, &m, text);
        (r.text != text).then_some(r.text)
    }

    /// Показує, що з текстом зробить перенос за поточними налаштуваннями (для прикладу в діалозі).
    pub fn wrap_preview(&self, text: &str, face: bool) -> (String, usize) {
        let opts = self.qa_options();
        let Some(plan) = opts.wrap else { return (text.to_string(), 0) };
        let m = transly_core::wrap::MessageLike { kind: Some("dialogue".into()), key: None, face: face.then(|| "Face".to_string()), source: None };
        let r = transly_core::wrap::wrap_message(&plan, &m, text);
        let n = r.text.split('\n').count();
        (r.text, n)
    }

    /// Що гілка `source` внесла б у поточну.
    pub fn branch_diff(&self, source: &str) -> Result<Vec<transly_core::branches::DiffRow>, String> {
        let p = self.project.as_ref().ok_or("Проєкт не відкрито")?;
        transly_core::branches::diff_branches(p, source)
    }

    /// Злиття з вибором по рядках: `pick(id)` дає рішення (None — типове: нові й змінені беруться, конфлікти лишаються).
    pub fn merge_branch_with(&mut self, source: &str, pick: &dyn Fn(&str) -> Option<transly_core::branches::Decision>) -> Result<String, String> {
        use transly_core::branches::{default_decision, row_id};
        let p = self.project.as_ref().ok_or("Проєкт не відкрито")?;
        let rows = transly_core::branches::diff_branches(p, source)?;
        let decide = |r: &transly_core::branches::DiffRow| pick(&row_id(&r.file, &r.key)).or_else(|| default_decision(r));
        let plan = transly_core::branches::plan_merge(p, &rows, &decide, now_ms());
        let n = plan.changes.len();
        if n > 0 {
            let who = self.who();
            let mut rand = Self::seeded_rand();
            let p = self.project.as_mut().ok_or("Проєкт не відкрито")?;
            let id = commit_rows(&mut p.files, &plan.changes, &plan.kind, &who, now_ms(), None, &mut rand);
            self.note_undo(&id);
            self.rev += 1;
            self.dirty = true;
        }
        Ok(format!("Злито рядків: {n}"))
    }

    pub fn rename_branch(&mut self, from: &str, to: &str) -> Result<(), String> {
        let p = self.project.as_ref().ok_or("Проєкт не відкрито")?;
        let r = transly_core::branches::rename_branch(p, from, to);
        self.set_project_branch(r)
    }

    /// Тести старого режиму: копії лише підказуються («питати»), а не заповнюються самі.
    #[cfg(test)]
    pub fn ask_links(&mut self) {
        if let Some(p) = self.project.as_mut() {
            p.settings.insert("linkMode".into(), serde_json::json!("ask"));
        }
        self.rev += 1;
    }

    pub fn link_mode(&self) -> transly_core::links::LinkMode {
        transly_core::links::link_mode_of(self.project.as_ref().map(|p| &p.settings))
    }

    /// Після надсилання: за режимом проєкту двійники рядка заповнюються (`ask`: лише порожні; `auto`: і старіші) як чернетки.
    fn after_send_links(&mut self, f: usize, key: &str) {
        let mode = self.link_mode();
        if mode == transly_core::links::LinkMode::Off {
            return;
        }
        // режим «після надсилання заповнювати порожні» більше не пише чернеток: порожні двійники показано примарами, їх приймає перекладач (див. `ghost_of`)
        if mode == transly_core::links::LinkMode::Ask {
            let n = self.twin_ghost_count(f);
            if n > 0 {
                self.last_note = format!("Однакові рядки: {} показано підказками (Tab приймає, «Прийняти підказки» — усі разом)", transly_core::plural::plural(n as i64, ["порожній", "порожні", "порожніх"]));
            }
            return;
        }
        let Some(p) = self.project.as_ref() else { return };
        let file = self.views[f].name.clone();
        let idx = self.links();
        let sync = transly_core::links::after_send(p, &idx, mode, &file, key, now_ms());
        if sync.changes.is_empty() {
            return;
        }
        let who = self.who();
        let mut rand = Self::seeded_rand();
        let Some(p) = self.project.as_mut() else { return };
        let id = commit_rows(&mut p.files, &sync.changes, "links", &who, now_ms(), None, &mut rand);
        self.note_undo(&id);
        self.last_note = format!("Однакові рядки: заповнено {}{}", sync.filled + sync.updated, if sync.pending > 0 { format!(", чекає вашого рішення {}", sync.pending) } else { String::new() });
        self.rev += 1;
        self.dirty = true;
    }


    /// 0 — зробити головним, 1 — зняти головного, 2 — не йти за двійниками, 3 — знову йти.
    pub fn link_action(&mut self, f: usize, r: usize, what: u8) {
        let Some(u) = self.unit(f, r).cloned() else { return };
        let file = self.views[f].name.clone();
        let now = now_ms();
        let Some(p) = self.project.as_mut() else { return };
        match what {
            0 => transly_core::links::set_main(p, &file, &u.key, &u.source, now),
            1 => transly_core::links::clear_main(p, &u.source, now),
            2 => transly_core::links::unlink_row(p, &file, &u.key, &u.source, now),
            _ => transly_core::links::relink_row(p, &file, &u.key, now),
        }
        self.rev += 1;
        self.dirty = true;
    }

    /// Рядки зі старою формою терміна й пропонована заміна.
    pub fn term_sync(&self, change: &transly_core::termsync::TermChange) -> transly_core::termsync::TermSync {
        match self.project.as_ref() {
            Some(p) => transly_core::termsync::propose_term_sync(&self.views, p, change, 500, None),
            None => transly_core::termsync::TermSync { proposals: vec![], total: 0, truncated: false },
        }
    }

    /// Застосовує вибрані заміни (`choice` — вибір форми на кожен проміжок, -1 = запропонована). Одна дія журналу зі «Скасувати».
    pub fn apply_term_sync(&mut self, picks: &[(transly_core::termsync::TermProposal, Vec<i64>)]) -> usize {
        let Some(p) = self.project.as_ref() else { return 0 };
        let refs: Vec<(&transly_core::termsync::TermProposal, Vec<i64>)> = picks.iter().map(|(a, b)| (a, b.clone())).collect();
        let changes = transly_core::termsync::term_changes(&refs, p, now_ms());
        let n = changes.len();
        if n == 0 {
            return 0;
        }
        let who = self.who();
        let mut rand = Self::seeded_rand();
        let Some(p) = self.project.as_mut() else { return 0 };
        let id = commit_rows(&mut p.files, &changes, "terms", &who, now_ms(), None, &mut rand);
        self.note_undo(&id);
        self.rev += 1;
        self.dirty = true;
        n
    }

    /// Останні масові дії проєкту: (id, заголовок, коли, підпис кнопки, кілька прикладів рядків).
    pub fn activity(&self) -> Vec<ActivityItem> {
        let key = (self.rev, now_ms() / 60_000);
        if let Some((k, v)) = self.frame_caches.borrow().activity.as_ref() {
            if *k == key {
                return v.clone();
            }
        }
        let v = self.activity_now();
        self.frame_caches.borrow_mut().activity = Some((key, v.clone()));
        v
    }

    fn activity_now(&self) -> Vec<ActivityItem> {
        let Some(p) = self.project.as_ref() else { return vec![] };
        let now = now_ms() as f64;
        transly_core::journal::journal_batches(&self.views, &p.files, 60)
            .into_iter()
            .map(|b| ActivityItem {
                title: transly_core::journal::batch_title(&b),
                when: transly_core::stamps::ago(b.at as f64, now),
                label: transly_core::journal::batch_undo_label(&b),
                sample: b.items.iter().take(6).map(|i| (i.source.clone(), i.target.clone())).collect(),
                more: b.total.saturating_sub(b.items.len()),
                id: b.id,
            })
            .collect()
    }

    /// Скасовує (чи повторює) одну дію з журналу: рядки, змінені після неї, не чіпаються.
    pub fn undo_batch(&mut self, id: &str) -> String {
        let who = self.who();
        let Some(p) = self.project.as_mut() else { return "Проєкт не відкрито".into() };
        let r = transly_core::journal::undo_journal(&mut p.files, id, &who, now_ms(), &mut Self::seeded_rand());
        self.rev += 1;
        self.dirty = true;
        transly_core::journal::undo_report(&r)
    }

    /// Апостроф проєкту й слова, які дозволено лишати латинкою: (апостроф, слова по одному в рядку).
    pub fn qa_keep(&self) -> (String, String) {
        let Some(p) = self.project.as_ref() else { return ("any".into(), String::new()) };
        let r = transly_core::qaconfig::qa_of(p.settings.get("qa"));
        let mut words: Vec<String> = r.keep.into_iter().collect();
        words.sort();
        (r.apostrophe, transly_core::qaconfig::keep_to_text(&words))
    }

    /// Власні правила «не можна → краще так» проєкту.
    pub fn qa_custom(&self) -> Vec<transly_core::qarules::CustomRule> {
        self.project.as_ref().map(|p| transly_core::qaconfig::custom_rules(p.settings.get("qa"))).unwrap_or_default()
    }

    /// Запам'ятовує власні правила (порожній список прибирає ключ з налаштувань).
    pub fn set_qa_custom(&mut self, rules: &[transly_core::qarules::CustomRule]) {
        let Some(p) = self.project.as_mut() else { return };
        let q = transly_core::qaconfig::with_custom(p.settings.get("qa"), rules);
        p.settings.insert("qa".into(), q);
        p.settings_at = Some(now_ms());
        self.rev += 1;
        self.dirty = true;
    }

    /// Вибір лапок, тире й трьох крапок проєкту.
    pub fn qa_typo(&self) -> transly_core::qarules::Typo {
        self.project.as_ref().map(|p| transly_core::qaconfig::qa_of(p.settings.get("qa")).typo).unwrap_or_default()
    }

    /// Запам'ятовує вибір типографіки; типовий вибір зберігається як «не згадано».
    pub fn set_qa_typo(&mut self, t: &transly_core::qarules::Typo) {
        let Some(p) = self.project.as_mut() else { return };
        let d = transly_core::qarules::Typo::default();
        let mut q: serde_json::Map<String, serde_json::Value> = p.settings.get("qa").and_then(|v| v.as_object()).cloned().unwrap_or_default();
        for (key, val, def) in [("quotes", &t.quotes, &d.quotes), ("ellipsis", &t.ellipsis, &d.ellipsis)] {
            if val == def {
                q.shift_remove(key);
            } else {
                q.insert(key.into(), serde_json::json!(val));
            }
        }
        p.settings.insert("qa".into(), serde_json::Value::Object(q));
        p.settings_at = Some(now_ms());
        self.rev += 1;
        self.dirty = true;
    }

    pub fn set_qa_keep(&mut self, apostrophe: &str, words: &str) {
        let Some(p) = self.project.as_mut() else { return };
        let mut q: serde_json::Map<String, serde_json::Value> = p.settings.get("qa").and_then(|v| v.as_object()).cloned().unwrap_or_default();
        let list = transly_core::qaconfig::keep_from_text(words);
        if list.is_empty() {
            q.shift_remove("keep");
        } else {
            q.insert("keep".into(), serde_json::json!(list));
        }
        if apostrophe == "any" || !transly_core::qaconfig::valid_apostrophe(apostrophe) {
            q.shift_remove("apostrophe");
        } else {
            q.insert("apostrophe".into(), serde_json::json!(apostrophe));
        }
        p.settings.insert("qa".into(), serde_json::Value::Object(q));
        p.settings_at = Some(now_ms());
        self.rev += 1;
        self.dirty = true;
    }

    /// Вид тексту рядка (діалог, назва, опис…) словом.
    pub fn kind_label(&self, f: usize, r: usize) -> &'static str {
        self.unit(f, r).map_or("", |u| u.kind.label())
    }

    /// Запускає гру як є: збирає переклад із чернетками й стартує програму гри (без переходу до сцени).
    pub fn play_game(&mut self) -> Result<String, String> {
        self.game_exe().ok_or("Спершу оберіть програму гри")?;
        self.start_build(self.build_defaults(), AfterBuild::Play)
    }

    /// Сцени файлу: (назва, перший рядок, скільки рядків).
    /// Чи є у файлі сцени (кнопка «Сцени файлу» й картка показуються лише тоді).
    pub fn has_scenes(&self, f: usize) -> bool {
        if self.views.get(f).is_none() {
            return false;
        }
        self.ensure_scene_cache(f);
        self.scene_cache.borrow().1.as_ref().is_some_and(|i| !i.scenes.is_empty())
    }

    pub fn scenes_list(&self, f: usize) -> Vec<(String, usize, usize)> {
        if self.views.get(f).is_none() {
            return vec![];
        }
        self.ensure_scene_cache(f);
        let cache = self.scene_cache.borrow();
        let Some(idx) = cache.1.as_ref() else { return vec![] };
        let pos = self.scene_pos.borrow().clone();
        idx.scenes.iter().map(|sc| (transly_core::scene::scene_title(sc), sc.units.first().and_then(|u| pos.get(u.key.as_str()).copied()).unwrap_or(0), sc.units.len())).collect()
    }

    /// Стан останньої збірки для меню запуску: чи була вона, чи свіжа, і що змінилось після неї.
    pub fn build_status(&self) -> BuildStatus {
        let Some((at, rows)) = self.last_build() else { return BuildStatus::Never };
        let when = {
            let local = chrono::DateTime::from_timestamp_millis(at).map(|d| d.with_timezone(&chrono::Local).format("%d.%m, %H:%M").to_string()).unwrap_or_default();
            format!("{local} · {} · {}", transly_core::stamps::ago(at as f64, now_ms() as f64), transly_core::plural::plural(rows as i64, ["рядок", "рядки", "рядків"]))
        };
        let Some(p) = self.project.as_ref() else { return BuildStatus::Never };
        let d = transly_core::stamps::built_drift(p, at);
        if d.n == 0 {
            return BuildStatus::Fresh { when };
        }
        let parts = [(d.approved > 0).then(|| format!("{} вичитано", d.approved)), (d.sent > 0).then(|| format!("{} надіслано", d.sent))].into_iter().flatten().collect::<Vec<_>>().join(", ");
        let rows = d.rows.iter().map(|r| transly_core::groups::RowRef { file: r.file.clone(), key: r.key.clone() }).collect();
        BuildStatus::Stale { when, changed: format!("Після неї змінено {}: {parts}", transly_core::plural::plural(d.n as i64, ["рядок", "рядки", "рядків"])), rows }
    }

    /// Остання збірка в гру: (коли, скільки рядків).
    pub fn last_build(&self) -> Option<(i64, usize)> {
        let b = self.project.as_ref()?.settings.get("lastBuild")?;
        Some((b.get("at")?.as_i64()?, b.get("rows")?.as_u64()? as usize))
    }

    /// Підпис формату файлу гри для рядка стану.
    pub fn format_label(&self, f: usize) -> &'static str {
        match self.views.get(f).and_then(|v| transly_core::engine::format_of(&v.name)) {
            Some("rpgmaker") => "RPG Maker MV · UTF-8",
            Some("gettext") => "gettext · UTF-8",
            Some("csv") => "CSV · UTF-8",
            Some("renpy") => "Ren’Py · UTF-8",
            Some("locale-json") => "JSON · UTF-8",
            _ => "UTF-8",
        }
    }

    /// Чи є в файлі рядки з мовцем (тоді в таблиці з'являється колонка «Мовець»). Кеш за зміною даних.
    pub fn file_has_speakers(&self, f: usize) -> bool {
        let c = *self.speakers_cache.borrow();
        if c.0 == self.rev && c.1 == f {
            return c.2;
        }
        let any = (0..self.row_count(f)).any(|r| !self.speaker_of_row(f, r).is_empty());
        *self.speakers_cache.borrow_mut() = (self.rev, f, any);
        any
    }

    /// Мовці файлу для фільтра: (ім'я, скільки рядків), найрозмовніші першими.
    pub fn file_speakers(&self, f: usize) -> Vec<(String, usize)> {
        if let Some(((cf, rev), v)) = self.frame_caches.borrow().speakers.as_ref() {
            if *cf == f && *rev == self.rev {
                return v.clone();
            }
        }
        let v = self.file_speakers_now(f);
        self.frame_caches.borrow_mut().speakers = Some(((f, self.rev), v.clone()));
        v
    }

    fn file_speakers_now(&self, f: usize) -> Vec<(String, usize)> {
        let mut by: indexmap::IndexMap<String, usize> = indexmap::IndexMap::new();
        for r in 0..self.row_count(f) {
            let who = self.speaker_of_row(f, r);
            if !who.is_empty() {
                *by.entry(who).or_insert(0) += 1;
            }
        }
        let mut v: Vec<(String, usize)> = by.into_iter().collect();
        v.sort_by_key(|a| std::cmp::Reverse(a.1));
        v
    }

    pub fn key_of(&self, f: usize, r: usize) -> String {
        self.unit(f, r).map_or(String::new(), |u| u.key.clone())
    }

    pub fn progress(&self) -> Counts {
        self.file_counts().iter().fold(Counts::default(), |a, c| Counts { total: a.total + c.total, draft: a.draft + c.draft, sent: a.sent + c.sent, approved: a.approved + c.approved })
    }

    /// Записує `transly-project.json` поруч із текою гри (не всередині неї).
    /// Іде збереження в окремому потоці.
    pub fn saving(&self) -> bool {
        self.save_rx.is_some()
    }

    /// Скільки триває поточне збереження.
    pub fn saving_for(&self) -> Option<std::time::Duration> {
        self.save_rx.as_ref().and(self.save_started).map(|t| t.elapsed())
    }

    fn snapshot_text(&mut self) -> std::sync::Arc<String> {
        if let Some(t) = &self.snapshot_text {
            return t.clone();
        }
        let snap: indexmap::IndexMap<&str, &[Unit]> = self.views.iter().map(|v| (v.name.as_str(), v.units.as_slice())).collect();
        let t = std::sync::Arc::new(serde_json::to_string(&snap).unwrap_or_else(|_| "{}".into()));
        self.snapshot_text = Some(t.clone());
        t
    }

    /// Запускає збереження проєкту у фоні (вікно не чекає запису на диск): у потік іде копія даних. Ще не завершене збереження не дублюється, а запам'ятовується «ще раз».
    pub fn save_start(&mut self) -> Result<(), String> {
        if self.save_rx.is_some() {
            self.save_again = true;
            return Ok(());
        }
        let snap = self.snapshot_text();
        let (Some(p), Some(dir)) = (self.project.as_ref(), &self.dir) else { return Err("Проєкт не відкрито".into()) };
        let path = folder_project_path(dir);
        let mut copy = p.clone();
        copy.snapshot = None;
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let res = (|| {
                let mut text = serialize(&copy);
                // знімок рядків гри вписується в кінець (порядок ключів у JSON не важливий)
                if text.ends_with('}') {
                    text.pop();
                    text.push_str(",\"snapshot\":");
                    text.push_str(&snap);
                    text.push('}');
                }
                // спершу тимчасовий файл, потім заміна: збій посеред запису не псує проєкт
                let tmp = path.with_extension("json.tmp");
                std::fs::write(&tmp, text).map_err(|e| e.to_string())?;
                std::fs::rename(&tmp, &path).map_err(|e| e.to_string())?;
                Ok(path.to_string_lossy().to_string())
            })();
            let _ = tx.send(res);
        });
        self.save_rx = Some(rx);
        self.save_started = Some(std::time::Instant::now());
        self.dirty = false;
        Ok(())
    }

    /// Забирає результат фонового збереження, коли воно скінчилось; після помилки зміни знову вважаються незбереженими. Якщо за час запису були нові зміни, одразу запускає наступне.
    pub fn save_poll(&mut self) -> Option<Result<String, String>> {
        let res = match self.save_rx.as_ref()?.try_recv() {
            Ok(r) => r,
            Err(std::sync::mpsc::TryRecvError::Empty) => return None,
            Err(std::sync::mpsc::TryRecvError::Disconnected) => Err("Збереження перервано".to_string()),
        };
        self.save_rx = None;
        self.save_started = None;
        match &res {
            Ok(_) => self.saved_ms = Some(now_ms()),
            Err(_) => self.dirty = true,
        }
        if std::mem::take(&mut self.save_again) && self.dirty {
            let _ = self.save_start();
        }
        Some(res)
    }

    /// Дочекатися кінця фонового збереження (перед синхронним, на виході).
    pub fn save_wait(&mut self) {
        if let Some(rx) = self.save_rx.take() {
            match rx.recv() {
                Ok(Ok(_)) => self.saved_ms = Some(now_ms()),
                _ => self.dirty = true,
            }
            self.save_started = None;
            self.save_again = false;
        }
    }

    pub fn save_project(&mut self) -> Result<String, String> {
        self.save_wait();
        let (Some(p), Some(dir)) = (self.project.as_mut(), &self.dir) else { return Err("Проєкт не відкрито".into()) };
        let path = folder_project_path(dir);
        let snap: indexmap::IndexMap<&str, &[Unit]> = self.views.iter().map(|v| (v.name.as_str(), v.units.as_slice())).collect();
        p.snapshot = serde_json::to_value(&snap).ok();
        let text = serialize(p);
        p.snapshot = None;
        // спершу тимчасовий файл, потім заміна: збій посеред запису не псує проєкт
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, text).map_err(|e| e.to_string())?;
        std::fs::rename(&tmp, &path).map_err(|e| e.to_string())?;
        self.dirty = false;
        self.saved_ms = Some(now_ms());
        Ok(path.to_string_lossy().to_string())
    }

    /// Параметри збірки за замовчуванням (з налаштувань проєкту).
    pub fn build_defaults(&self) -> BuildChoice {
        BuildChoice { only_approved: false, include_drafts: true, block_errors: self.settings_view().is_none_or(|v| v.block_errors) }
    }

    #[cfg(test)]
    fn build_result(&self, c: &BuildChoice) -> Result<transly_core::build::BuildResult, String> {
        let p = self.project.as_ref().ok_or("Проєкт не відкрито")?;
        let opts = BuildOptions { only_approved: c.only_approved, include_drafts: c.include_drafts && !c.only_approved, block_errors: c.block_errors, qa: self.qa_options() };
        Ok(build(&self.game_files(), &self.views, p, &opts))
    }

    /// Скільки рядків потрапить у збірку з такими параметрами: (у грі, поза збіркою, заблоковано помилками QA). Нічого не пишеться.
    /// Рахує на місці (для тестів); інтерфейс користується `build_preview_bg`.
    #[cfg(test)]
    pub fn build_preview(&self, c: &BuildChoice) -> Result<(usize, usize, usize), String> {
        let key = [c.only_approved, c.include_drafts, c.block_errors];
        if let Some((rev, k, res)) = self.build_prev.borrow().as_ref() {
            if *rev == self.rev && *k == key {
                return res.clone();
            }
        }
        let res = self.build_result(c).map(|r| (r.included, r.skipped, r.blocked.len()));
        *self.build_prev.borrow_mut() = Some((self.rev, key, res.clone()));
        res
    }

    /// Те саме, що `build_preview`, але без зупинки інтерфейсу: підрахунок (це повна збірка в пам'яті) іде у фоновому потоці, а доки він
    /// не скінчився, повертається `None` (вікно показує «Рахую…» і перемальовується). Готовий результат кешується до наступної правки.
    pub fn build_preview_bg(&self, c: &BuildChoice) -> Option<Result<(usize, usize, usize), String>> {
        let key = [c.only_approved, c.include_drafts, c.block_errors];
        if let Some((rev, k, res)) = self.build_prev.borrow().as_ref() {
            if *rev == self.rev && *k == key {
                return Some(res.clone());
            }
        }
        let mut job = self.build_prev_job.borrow_mut();
        if let Some((rev, k, rx)) = job.as_ref() {
            if *rev == self.rev && *k == key {
                let res = match rx.try_recv() {
                    Ok(res) => res,
                    Err(std::sync::mpsc::TryRecvError::Empty) => return None,
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => Err("Не вдалося порахувати: потік підрахунку завершився з помилкою".to_string()),
                };
                *job = None;
                *self.build_prev.borrow_mut() = Some((self.rev, key, res.clone()));
                return Some(res);
            }
        }
        let Some(p) = self.project.clone() else { return Some(Err("Проєкт не відкрито".into())) };
        let views = self.views.clone();
        let raw = self.game_raw.clone();
        let qa = self.qa_options();
        let (tolerance_pct, terms, line_limit, rules) = (qa.tolerance_pct, qa.terms, qa.line_limit, qa.rules);
        let wrap = qa.wrap.map(|w| (w.settings, w.limit, w.disabled));
        let glyphs = self.glyphs();
        let (only_approved, include_drafts, block_errors) = (c.only_approved, c.include_drafts && !c.only_approved, c.block_errors);
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let qa = transly_core::qa::QaOptions { tolerance_pct, terms, line_limit, wrap: wrap.map(|(settings, limit, disabled)| transly_core::wrap::WrapPlan { settings, limit, disabled, measure: glyphs.map(transly_core::wrap::measure_from) }), rules };
            let opts = BuildOptions { only_approved, include_drafts, block_errors, qa };
            let res = build(&game_files_of(&raw), &views, &p, &opts);
            let _ = tx.send(Ok((res.included, res.skipped, res.blocked.len())));
        });
        *job = Some((self.rev, key, rx));
        None
    }

    /// Тека, куди пишеться збірка й звідки повертаються оригінали: справжня тека даних гри (`data` чи `www/data`, якщо обрано
    /// всю гру), інакше сама обрана тека. Раніше файли клались у корінь гри, поряд із `data`, і гра їх не бачила.
    /// Файл (чи тека даних, якщо файл віртуальний) для «Показати в провіднику».
    pub fn file_location(&self, i: usize) -> Option<PathBuf> {
        let data = self.data_target().ok()?;
        let name = self.views.get(i)?.name.clone();
        let p = data.join(&name);
        Some(if p.exists() { p } else { data })
    }

    /// Пошук тексту у файлах `js` гри (плагіни й `plugins.js`), лише читання: показує, де плагін використовує слово (наприклад, перевіряє оригінальний текст пункту меню).
    pub fn search_game_js(&self, needle: &str, case_sensitive: bool) -> Result<transly_platform::JsSearch, String> {
        let dir = self.data_target()?;
        transly_platform::search_game_js(&self.roots, &dir.to_string_lossy(), needle, case_sensitive, 300)
    }

    /// Файли даних гри, у яких є рядки для перекладу (для переглядача коду).
    pub fn game_data_names(&self) -> Vec<String> {
        self.views.iter().map(|v| v.name.clone()).collect()
    }

    fn game_file_named(&self, name: &str) -> Option<GameFile> {
        let raw: Vec<(String, String)> = self.game_raw.iter().filter(|(n, _)| n == name).cloned().collect();
        game_files_of(&raw).into_iter().next()
    }

    /// Файл даних гри з підставленими текстами довідкової мови (як їх записала б збірка): значення тих самих місць іншою мовою.
    pub fn game_data_view_in(&self, name: &str, lang: &str) -> Option<String> {
        let gf = self.game_file_named(name)?;
        let b = self.reference_bundle()?;
        let sets = std::iter::once((&b.lang, &b.texts)).chain(b.extra.iter().flatten().map(|s| (&s.lang, &s.texts)));
        let texts = sets.into_iter().find(|(l, _)| l.as_str() == lang).and_then(|(_, t)| t.get(name))?;
        Some(transly_core::locate::view_text_with(&gf, texts))
    }

    /// Текст файлу даних гри так, як його показує переглядач коду (JSON — відформатований).
    pub fn game_data_view(&self, name: &str) -> Option<String> {
        self.game_file_named(name).map(|f| transly_core::locate::view_text(&f))
    }

    /// Рядок — опис для вікна підказки (`description` предмета, зброї, навички…): гра показує його у два рядки.
    pub fn is_help_row(&self, f: usize, r: usize) -> bool {
        self.unit(f, r).is_some_and(|u| transly_core::wrap::is_help_unit(&transly_core::wrap::MessageLike { kind: Some(transly_core::build::kind_str(&u.kind).into()), key: Some(u.key.clone()), face: None, source: None }))
    }

    /// Де в файлі гри лежить значення цього рядка: (файл, рядок у `game_data_view`, ключ). Той самий код, яким збірка пише переклад.
    pub fn row_code_location(&self, f: usize, r: usize) -> Option<(String, usize, String)> {
        let name = self.views.get(f)?.name.clone();
        let key = self.unit(f, r)?.key.clone();
        let gf = self.game_file_named(&name)?;
        let line = transly_core::locate::locate_unit(&gf, &key)?;
        Some((name, line, key))
    }

    /// js-файли гри для переглядача коду (шляхи відносно теки `js`).
    pub fn game_js_files(&self) -> Result<Vec<String>, String> {
        let dir = self.data_target()?;
        transly_platform::list_game_js(&self.roots, &dir.to_string_lossy())
    }

    /// Текст js-файлу гри (лише читання).
    pub fn game_js_read(&self, rel: &str) -> Result<String, String> {
        let dir = self.data_target()?;
        transly_platform::read_game_js(&self.roots, &dir.to_string_lossy(), rel)
    }

    /// Читає плагіни гри й запам'ятовує їхні власні керівні коди; QA відтоді знає й ці коди. Помилки читання не шкодять: лишаються стандартні.
    fn scan_game_codes(&mut self, dir: &Path) {
        let mut found: Vec<transly_core::gamecodes::GameCode> = Vec::new();
        let d = dir.to_string_lossy().to_string();
        if let Ok(files) = transly_platform::list_game_js(&self.roots, &d) {
            for rel in files.iter().filter(|f| f.starts_with("plugins/")).take(300) {
                let Ok(src) = transly_platform::read_game_js(&self.roots, &d, rel) else { continue };
                let name = rel.trim_start_matches("plugins/");
                for c in transly_core::gamecodes::scan_plugin(name, &src) {
                    if !found.iter().any(|x| x.name.eq_ignore_ascii_case(&c.name)) {
                        found.push(c);
                    }
                }
            }
        }
        transly_core::controlcodes::set_game_codes(&found);
        self.game_codes = found;
    }

    /// Усі збіги тексту в js гри (до 5000) для переглядача коду.
    pub fn game_js_all_hits(&self, needle: &str, case_sensitive: bool) -> Result<transly_platform::JsSearch, String> {
        let dir = self.data_target()?;
        transly_platform::search_game_js(&self.roots, &dir.to_string_lossy(), needle, case_sensitive, 5000)
    }

    fn data_target(&self) -> Result<PathBuf, String> {
        let dir = self.dir.as_ref().ok_or("Проєкт не відкрито")?;
        if let Some(d) = self.data_dir.borrow().as_ref().filter(|d| d.is_dir()) {
            return Ok(d.clone());
        }
        let found = transly_platform::data_folder(dir).or_else(|| [dir.join("data"), dir.join("www").join("data")].into_iter().find(|p| p.is_dir()));
        Ok(found.unwrap_or_else(|| dir.clone()))
    }

    /// Для тестів: збірка в гру, що чекає на завершення фонового потоку. Повертає підсумок.
    #[cfg(test)]
    pub fn build_with(&mut self, c: &BuildChoice) -> Result<String, String> {
        self.start_build(*c, AfterBuild::Nothing)?;
        loop {
            if let Some(m) = self.poll_build() {
                return if m.starts_with("Збірка не вдалася") { Err(m) } else { Ok(m) };
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }

    /// Чи триває збірка у фоні.
    pub fn building(&self) -> bool {
        self.build_job.is_some()
    }

    /// Поточна збірка потрібна для запуску гри (а не лише для запису перекладу у файл чи теку).
    pub fn build_is_for_run(&self) -> bool {
        self.build_job.as_ref().is_some_and(|j| !matches!(j.then, AfterBuild::Nothing))
    }

    /// Скільки секунд іде поточна збірка (для кнопки «Збираю… N с»).
    pub fn build_seconds(&self) -> Option<u64> {
        self.build_job.as_ref().and(self.build_started).map(|t| t.elapsed().as_secs())
    }

    /// Чи гра, запущена з застосунку, ще працює.
    pub fn game_running(&mut self) -> bool {
        match self.game_proc.as_mut().map(|c| c.try_wait()) {
            Some(Ok(None)) => true,
            Some(_) => {
                self.game_proc = None;
                false
            }
            None => false,
        }
    }

    /// Зупиняє збірку, що йде: її результат відкидається, у гру нічого не записується. Сам потік збірки добігає у фоні й нічого не змінює.
    pub fn cancel_build(&mut self) -> String {
        if self.build_job.take().is_some() {
            self.build_started = None;
            "Збірку зупинено. У гру нічого не записано".into()
        } else {
            "Збірка не йде".into()
        }
    }

    /// Негайно закриває гру, запущену з застосунку (без збереження в самій грі).
    pub fn close_game(&mut self) -> String {
        match self.game_proc.take() {
            Some(mut c) => {
                close_game_process(&mut c);
                "Гру закрито".into()
            }
            None => "Гра не запущена з цього застосунку".into(),
        }
    }

    /// Закриває гру й запускає її знову з новою збіркою тим самим способом, яким запускали (з нуля чи зі сцени).
    pub fn restart_game(&mut self) -> Result<String, String> {
        let then = self.last_play.clone().unwrap_or(AfterBuild::Play);
        self.close_game();
        self.start_build(self.build_defaults(), then)
    }

    /// Починає збірку у фоновому потоці: інтерфейс не завмирає. Коли скінчиться, `poll_build` запише файли в гру й виконає `then`.
    pub fn start_build(&mut self, c: BuildChoice, then: AfterBuild) -> Result<String, String> {
        if self.build_job.is_some() {
            return Err("Збірка вже триває: зачекайте, поки скінчиться".into());
        }
        let p = self.project.clone().ok_or("Проєкт не відкрито")?;
        let views = self.views.clone();
        let raw = self.game_raw.clone();
        // налаштування перевірки їдуть у потік частинами: «міра ширини» в них не потокобезпечна (тут її й нема)
        let qa = self.qa_options();
        let (tolerance_pct, terms, line_limit, rules) = (qa.tolerance_pct, qa.terms, qa.line_limit, qa.rules);
        let wrap = qa.wrap.map(|w| (w.settings, w.limit, w.disabled));
        let glyphs = self.glyphs();
        let (only_approved, include_drafts, block_errors) = (c.only_approved, c.include_drafts && !c.only_approved, c.block_errors);
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let qa = transly_core::qa::QaOptions { tolerance_pct, terms, line_limit, wrap: wrap.map(|(settings, limit, disabled)| transly_core::wrap::WrapPlan { settings, limit, disabled, measure: glyphs.map(transly_core::wrap::measure_from) }), rules };
            let opts = BuildOptions { only_approved, include_drafts, block_errors, qa };
            let res = build(&game_files_of(&raw), &views, &p, &opts);
            let files = res.files.iter().map(|f| OutFile { name: f.name.rsplit('/').next().unwrap_or(&f.name).to_string(), content: file_text(f) }).collect();
            let _ = tx.send(BuildDone { files, included: res.included, skipped: res.skipped, unsupported: res.unsupported.len() });
        });
        let launching = !matches!(then, AfterBuild::Nothing);
        self.build_started = Some(std::time::Instant::now());
        self.build_job = Some(BuildJob { rx, then });
        Ok(if launching { "Збираю переклад, потім запущу гру…".into() } else { "Збираю переклад…".into() })
    }

    /// Дописує фонову збірку, коли вона скінчилась: пише файли в гру, ставить тестовий плагін, запускає гру. Повертає повідомлення для рядка стану.
    pub fn poll_build(&mut self) -> Option<String> {
        let job = self.build_job.as_ref()?;
        let done = match job.rx.try_recv() {
            Ok(d) => d,
            Err(std::sync::mpsc::TryRecvError::Empty) => return None,
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                self.build_job = None;
                return Some("Збірка перервалась: потік збірки завершився з помилкою. Спробуйте ще раз".into());
            }
        };
        let job = self.build_job.take()?;
        let result = (|| -> Result<String, String> {
            let dir = self.data_target()?;
            let n = apply_data(&self.roots, &dir.to_string_lossy(), &done.files)?;
            let unsupported = if done.unsupported == 0 { String::new() } else { format!(", без запису (немає плагіна формату): {}", done.unsupported) };
            if let Some(p) = self.project.as_mut() {
                p.settings.insert("lastBuild".into(), serde_json::json!({ "at": now_ms(), "rows": done.included }));
                self.dirty = true;
            }
            let none = if done.included == 0 { ". Жодного перекладеного рядка в гру не потрапило: перекладів ще нема або їх відхилено" } else { "" };
            let built = format!("Збірка: записано {n} файлів у {}, рядків у грі {}, поза збіркою {}{unsupported}{none}", dir.display(), done.included, done.skipped);
            // звичайна збірка чи запуск гри «з нуля» не повинні тягнути старий тестовий плагін старту зі сцени: інакше гра знову почнеться
            // з тієї сцени, яку перевіряли минулого разу (а в збірці для гравців його взагалі не має бути)
            let cleaned = if matches!(job.then, AfterBuild::Nothing | AfterBuild::Play) { restore_jump(&self.roots, &dir.to_string_lossy()).unwrap_or(false) } else { false };
            let built = if cleaned { format!("{built}. Тестовий плагін старту зі сцени прибрано з гри") } else { built };
            match job.then {
                AfterBuild::Nothing => Ok(built),
                AfterBuild::Play | AfterBuild::Jump(..) => {
                    let exe = self.game_exe().ok_or("Спершу оберіть програму гри")?;
                    // старт зі сцени потребує тестового плагіна в js/plugins.js; не вийшов — гру все одно запускаємо (переклад уже в ній), а причину кажемо
                    let (from_scene, note) = match &job.then {
                        AfterBuild::Jump(src, place) => match apply_jump(&self.roots, &dir.to_string_lossy(), src) {
                            Ok(()) => (format!(" {place}"), String::new()),
                            Err(e) => (String::new(), format!(" Туди стартувати не вдалося: {e}")),
                        },
                        _ => (String::new(), String::new()),
                    };
                    self.game_proc = Some(launch_child(&self.roots, &exe)?);
                    self.last_play = Some(job.then.clone());
                    // форми за родом `\SEX[а|б]` у грі розгортає лише плагін; без нього гравець бачить сирі «[а|б]»
                    let gender = if done.files.iter().any(|f| f.content.to_lowercase().contains("\\sex[")) && plugin_listed(&self.roots, &dir.to_string_lossy(), "gender") == Some(false) {
                        " Увага: в перекладі є форми за родом \\SEX[…|…], а плагіна TerminaGender у js/plugins.js немає чи він вимкнений: у грі видно сирі «[а|б]». Поверніть рядок плагіна в plugins.js"
                    } else {
                        ""
                    };
                    Ok(format!("Гру запущено{from_scene}. {built}.{note}{gender}"))
                }
            }
        })();
        Some(result.unwrap_or_else(|e| format!("Збірка не вдалася: {e}")))
    }

    /// Повертає оригінальні файли гри з резервної копії.
    pub fn restore_originals(&mut self) -> Result<String, String> {
        let dir = self.data_target()?;
        let n = restore_data(&self.roots, &dir.to_string_lossy())?;
        Ok(format!("Повернуто оригіналів: {n}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn game(base: &Path) -> PathBuf {
        let data = base.join("MyGame").join("data");
        std::fs::create_dir_all(&data).unwrap();
        std::fs::write(data.join("Actors.json"), r#"[null,{"id":1,"name":"Hero","nickname":"","profile":"Brave","note":""}]"#).unwrap();
        data
    }

    fn quoted_game(base: &Path) -> PathBuf {
        let data = base.join("MyGame").join("data");
        std::fs::create_dir_all(&data).unwrap();
        for n in 1..=3 {
            std::fs::write(
                data.join(format!("Map00{n}.json")),
                r#"{"displayName":"Hall","events":[null,{"id":1,"name":"EV","x":1,"y":1,"pages":[{"conditions":{},"list":[{"code":102,"indent":0,"parameters":[["Yes","\"...\"","...","No"],-1,0,2,0]},{"code":0,"indent":0,"parameters":[]}]}]}]}"#,
            )
            .unwrap();
        }
        data
    }

    fn quoted_rows(s: &AppState) -> Vec<(usize, usize)> {
        s.views.iter().enumerate().flat_map(|(f, v)| v.units.iter().enumerate().filter(|(_, u)| u.source == "\"...\"").map(move |(r, _)| (f, r))).collect()
    }

    /// Варіант вибору `"..."` (рядок без літер, але в лапках) потрапляє в список; голі `...` лишаються схованими.
    /// Один переклад копіюється на всіх двійників однією дією, правило «Лапки» робить із них «...», а «Скасувати» повертає все.
    #[test]
    fn quoted_punctuation_choices_are_listed_and_filled_for_all_copies_at_once() {
        let base = std::env::temp_dir().join(format!("transly-quoted-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let mut s = AppState::default();
        s.open_game(&quoted_game(&base)).unwrap();
        s.ask_links();
        let rows = quoted_rows(&s);
        assert_eq!(rows.len(), 3, "по одному в кожній мапі: {rows:?}");
        assert!(s.views.iter().all(|v| v.units.iter().all(|u| u.source != "...")), "голі крапки лишаються схованими");
        let total = s.progress().total;
        let (f, r) = rows[0];
        s.submit(f, r, "\"...\"").unwrap();
        assert_eq!(s.apply_links(f, r, false), 2, "два двійники отримали переклад");
        for (f, r) in &rows {
            assert_eq!(s.target_of(*f, *r), "\"...\"");
        }
        // прямі лапки з крапками не дають жодного зауваження за типовими правилами QA
        assert!(s.issues(f, r, "\"...\"").is_empty(), "{:?}", s.issues(f, r, "\"...\"").iter().map(|i| i.key.clone()).collect::<Vec<_>>());
        let n = s.fix_qa_rule_forced("uk-quotes");
        assert_eq!(n, 3, "лапки виправлено в усіх трьох рядках одразу");
        for (f, r) in &rows {
            assert_eq!(s.target_of(*f, *r), "«...»");
        }
        s.undo_last();
        for (f, r) in &rows {
            assert_eq!(s.target_of(*f, *r), "\"...\"", "«Скасувати» повертає прямі лапки");
        }
        assert_eq!(s.progress().total, total);
        let _ = std::fs::remove_dir_all(&base);
    }

    /// Проєкт, відкритий до цієї зміни (без рядків `"..."`), після повторного читання отримує їх, а наявні переклади й лічильники не губляться.
    #[test]
    fn a_project_saved_before_gets_the_quoted_rows_without_losing_translations() {
        let base = std::env::temp_dir().join(format!("transly-quoted-old-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let mut s = AppState::default();
        s.open_game(&quoted_game(&base)).unwrap();
        let rows = quoted_rows(&s);
        let yes = (0..s.views[0].units.len()).find(|r| s.views[0].units[*r].source == "Yes").unwrap();
        s.edit(0, yes, "Так");
        // імітація старого проєкту: рядків `"..."` у збереженому файлі й списку немає
        for v in &mut s.views {
            v.units.retain(|u| u.source != "\"...\"");
        }
        if let Some(p) = s.project.as_mut() {
            for ents in p.files.values_mut() {
                ents.retain(|k, _| !k.contains("choice[1]"));
            }
        }
        let before = s.progress().total;
        assert!(quoted_rows(&s).is_empty());
        let msg = s.set_plugin_commands(&[]);
        let after = s.progress().total;
        assert_eq!(quoted_rows(&s).len(), rows.len(), "{msg}");
        assert_eq!(after, before + rows.len(), "лічильник «усього» зріс рівно на нові рядки");
        let yes = (0..s.views[0].units.len()).find(|r| s.views[0].units[*r].source == "Yes").unwrap();
        assert_eq!(s.target_of(0, yes), "Так", "наявний переклад не втрачено");
        let p = s.progress();
        assert!(p.draft + p.sent + p.approved >= 1);
        let _ = std::fs::remove_dir_all(&base);
    }

    /// «Усі переклади файлу → у глосарій»: короткі перекладені рядки стають термінами, довгі й порожні пропускаються, наявні не змінюються;
    /// «Скасувати» прибирає додане, «Повторити» повертає.
    #[test]
    fn a_whole_file_goes_to_the_glossary_in_one_action_and_can_be_undone() {
        let base = std::env::temp_dir().join(format!("transly-file2gloss-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let data = base.join("MyGame").join("data");
        std::fs::create_dir_all(&data).unwrap();
        std::fs::write(data.join("Items.json"), r#"[null,
          {"id":1,"name":"Potion","description":"Restores a little bit of health to the hero today.","note":""},
          {"id":2,"name":"Elixir","description":"","note":""},
          {"id":3,"name":"Ether","description":"","note":""},
          {"id":4,"name":"Scroll","description":"","note":""}]"#).unwrap();
        let mut s = AppState::default();
        s.open_game(&data).unwrap();
        let f = s.file_names().iter().position(|n| n == "Items.json").unwrap();
        let row = |s: &AppState, en: &str| (0..s.row_count(f)).find(|r| s.source_of(f, *r) == en).unwrap();
        for (en, uk) in [("Potion", "Зілля"), ("Elixir", "Еліксир"), ("Restores a little bit of health to the hero today.", "Відновлює трохи здоровʼя героя сьогодні.")] {
            let r = row(&s, en);
            s.edit(f, r, uk);
        }
        s.add_term("Elixir", "Еліксир");
        assert_eq!(s.glossary_new_count(&[f]), 1, "Potion — єдиний новий: Elixir уже є, довгий опис пропущено, Ether і Scroll без перекладу");
        let msg = s.files_to_glossary(&[f]);
        assert!(msg.starts_with("У глосарій додано термінів: 1"), "{msg}");
        assert!(msg.contains("уже були: 1") && msg.contains("довгих пропущено: 1"), "{msg}");
        assert!(s.terms().iter().any(|t| t.en == "Potion" && t.uk == "Зілля"));
        assert_eq!(s.glossary_new_count(&[f]), 0, "вдруге нових нема");
        s.undo_last();
        assert!(!s.terms().iter().any(|t| t.en == "Potion"), "«Скасувати» прибрало додане");
        assert!(s.terms().iter().any(|t| t.en == "Elixir"), "раніше наявний термін лишився");
        s.redo_last();
        assert!(s.terms().iter().any(|t| t.en == "Potion" && t.uk == "Зілля"), "«Повторити» повернуло");
        let _ = std::fs::remove_dir_all(&base);
    }

    /// Недописаний еталон групи (без кодів оригіналу чи в рази коротший) не стає підказкою з довірою 100 %; повноцінний — стає.
    #[test]
    fn a_broken_group_reference_is_not_offered_as_a_hint() {
        let src = "Use a \\c[2]Match\\c[0] to light the candle?";
        assert!(!twin_sane(src, "Скористатися"), "один слівце замість речення, без кодів");
        assert!(!twin_sane(src, "Скористайтеся сірником, щоб запалити свічку?"), "кодів оригіналу нема");
        assert!(!twin_sane("The old man walks slowly down the road", "Йде"), "в рази коротший");
        assert!(twin_sane(src, "Скористайтеся \\c[2]сірником\\c[0], щоб запалити свічку?"));
        assert!(twin_sane("Yes", "Так"), "короткі оригінали не перевіряються за довжиною");
    }

    /// Недавні ігри: нова спереду, повторів нема, зниклі теки відпадають, не більше восьми.
    #[test]
    fn recent_games_keep_the_newest_first_without_repeats() {
        let base = std::env::temp_dir().join(format!("transly-app-recent-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let dirs: Vec<PathBuf> = (0..10).map(|i| { let d = base.join(format!("g{i}")); std::fs::create_dir_all(&d).unwrap(); d }).collect();
        let mut list = Vec::new();
        for d in &dirs {
            bump_recent(&mut list, d);
        }
        bump_recent(&mut list, &dirs[3]);
        assert_eq!(list.len(), RECENT_MAX);
        assert_eq!(list[0], dirs[3]);
        assert_eq!(list.iter().filter(|p| **p == dirs[3]).count(), 1);
        let file = base.join("recent.txt");
        write_recent(&file, &list);
        std::fs::remove_dir_all(&dirs[9]).unwrap();
        let back = read_recent(&file);
        assert!(!back.contains(&dirs[9]), "зниклу теку не показуємо");
        assert_eq!(back[0], dirs[3]);
        let _ = std::fs::remove_dir_all(&base);
    }

    /// Відкриття іншої гри не губить правки, зроблені менш ніж за 20 с до того (автозбереження ще не спрацювало).
    #[test]
    fn opening_another_game_saves_the_unsaved_edits_first() {
        let base = std::env::temp_dir().join(format!("transly-app-switch-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let a = game(&base.join("a"));
        let b = game(&base.join("b"));
        let mut s = AppState::default();
        s.open_game(&a).unwrap();
        s.edit(0, 0, "Герой");
        assert!(s.dirty);
        s.open_game(&b).unwrap();
        s.open_game(&a).unwrap();
        assert_eq!(s.entry(0, 0).unwrap().target, "Герой", "переклад пережив перемикання між іграми");
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn build_writes_into_the_game_and_restore_brings_originals_back_and_project_reloads() {
        let base = std::env::temp_dir().join(format!("transly-app-build-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let data = game(&base);
        let mut s = AppState::default();
        s.open_game(&data).unwrap();
        s.submit(0, 0, "Герой").unwrap();
        let before = std::fs::read_to_string(data.join("Actors.json")).unwrap();
        let msg = s.build_with(&s.build_defaults()).unwrap();
        assert!(msg.contains("записано"), "{msg}");
        let built = std::fs::read_to_string(data.join("Actors.json")).unwrap();
        assert!(built.contains("Герой") && !before.contains("Герой"));
        s.save_project().unwrap();
        assert!(!s.dirty);
        // новий сеанс підхоплює збережений проєкт
        let mut s2 = AppState::default();
        s2.open_game(&data).unwrap();
        assert_eq!(s2.target_of(0, 0), "Герой");
        s2.restore_originals().unwrap();
        assert_eq!(std::fs::read_to_string(data.join("Actors.json")).unwrap(), before);
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn memory_history_and_comments_work() {
        let base = std::env::temp_dir().join(format!("transly-app-memhist-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let data = base.join("MyGame").join("data");
        std::fs::create_dir_all(&data).unwrap();
        std::fs::write(data.join("Actors.json"), r#"[null,{"id":1,"name":"Brave Hero","nickname":"","profile":"","note":""},{"id":2,"name":"Brave Hero","nickname":"","profile":"","note":""}]"#).unwrap();
        let mut s = AppState::default();
        s.open_game(&data).unwrap();
        s.ask_links();
        assert!(s.row_count(0) >= 2);
        s.submit(0, 0, "Хоробрий герой").unwrap();
        let m = s.tm_matches(0, 1);
        assert!(m.iter().any(|x| x.t == "Хоробрий герой" && x.score >= 90), "{m:?}");
        s.edit(0, 0, "Хоробра героїня");
        assert!(!s.history(0, 0).is_empty());
        s.comment(0, 0, "Перевірити рід");
        assert_eq!(s.threads(0, 0).len(), 1);
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn a_comment_can_be_edited_and_keeps_the_time_of_the_edit() {
        let base = std::env::temp_dir().join(format!("transly-app-cmedit-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let data = game(&base);
        let mut s = AppState::default();
        s.open_game(&data).unwrap();
        s.comment(0, 0, "Питання");
        let root = s.threads(0, 0)[0].root.clone();
        let id = transly_core::workflow::comment_id(&root);
        s.edit_comment_text(0, 0, &id, "Інше питання");
        let after = s.threads(0, 0)[0].root.clone();
        assert_eq!(after.text, "Інше питання");
        assert!(after.ed.is_some_and(|e| e > after.at), "час правки запам'ятовується: {after:?}");
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn a_thread_gets_a_reply_closes_reopens_and_a_comment_can_be_removed() {
        let base = std::env::temp_dir().join(format!("transly-app-thread-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let data = game(&base);
        let mut s = AppState::default();
        s.open_game(&data).unwrap();
        s.comment(0, 0, "Питання");
        let root = s.threads(0, 0)[0].id.clone();
        s.reply(0, 0, &root, "Відповідь");
        let t = &s.threads(0, 0)[0];
        assert_eq!((t.replies.len(), t.resolved), (1, false));
        s.resolve(0, 0, &root, true);
        assert!(s.threads(0, 0)[0].resolved);
        s.resolve(0, 0, &root, false);
        assert!(!s.threads(0, 0)[0].resolved);
        let reply_id = transly_core::workflow::comment_id(&s.threads(0, 0)[0].replies[0]);
        s.remove_comment(0, 0, &reply_id);
        assert!(s.threads(0, 0)[0].replies.is_empty());
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn the_usage_line_counts_rows_with_the_entry_and_those_translated_another_way() {
        let base = std::env::temp_dir().join(format!("transly-app-usage-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let data = game(&base);
        let mut s = AppState::default();
        s.open_game(&data).unwrap();
        s.add_term("Hero", "Герой");
        let t = s.glossary_terms().into_iter().find(|t| t.en == "Hero").unwrap();
        // індекс будується у фоні: чекаємо (до 5 с)
        for _ in 0..500 {
            if !s.usage_line(&t).is_empty() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        // оригінал «Hero» є в одному рядку, ще не перекладеному: «усюди як у записі»
        assert_eq!(s.usage_line(&t), "1 рядок · усюди як у записі");
        s.edit(0, 0, "Лицар");
        assert_eq!(s.usage_line(&t), "1 рядок · 1 інакше");
        s.edit(0, 0, "Герой");
        assert_eq!(s.usage_line(&t), "1 рядок · усюди як у записі");
        let none = transly_core::glossary::GlossaryTerm { en: "dragon".into(), uk: "дракон".into(), alt: None, qa: None, mt: 0, note: None, gender: None, kind: None, ban: None };
        assert_eq!(s.usage_line(&none), "ще ніде не вживається");
        let _ = std::fs::remove_dir_all(&base);
    }

    /// Час побудови індексу слів на 100 тис. рядків (для довідки): `cargo test -p transly-app usage_index_build -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn usage_index_build_time_on_100k_rows() {
        let words = ["the", "hero", "took", "his", "boots", "off", "and", "sat", "down", "by", "red", "apple", "tree", "Please", "take", "cloak", "wise", "tired", "quiet", "traveller"];
        let texts: Vec<String> = (0..100_000).map(|i| (0..9).map(|k| words[(i * 7 + k * 3) % words.len()]).collect::<Vec<_>>().join(" ")).collect();
        let t0 = std::time::Instant::now();
        let ix = transly_core::termusage::WordIndex::of(texts.iter().enumerate().map(|(i, s)| ("f", Box::leak(i.to_string().into_boxed_str()) as &str, s.as_str())));
        eprintln!("INDEX 100k rows: {:?}, rows {}", t0.elapsed(), ix.rows.len());
    }

    #[test]
    fn identical_rows_memory_search_and_differences_feed_the_glossary_chips() {
        let base = std::env::temp_dir().join(format!("transly-app-glchips-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let data = base.join("MyGame").join("data");
        std::fs::create_dir_all(&data).unwrap();
        std::fs::write(data.join("Actors.json"), r#"[null,{"id":1,"name":"Brave Hero","nickname":"","profile":"","note":""},{"id":2,"name":"Brave Hero","nickname":"","profile":"","note":""},{"id":3,"name":"Wise Mage","nickname":"","profile":"","note":""}]"#).unwrap();
        let mut s = AppState::default();
        s.open_game(&data).unwrap();
        // однакові оригінали: одна група з двох рядків
        let (groups, total) = s.link_groups("", 10);
        assert_eq!((total, groups.len(), groups[0].count), (1, 1, 2), "{groups:?}");
        assert_eq!(s.link_groups("mage", 10).1, 0);
        assert_eq!(s.link_groups("hero", 10).1, 1);
        // пам'ять: порожній запит не шукає, а розмір видно
        s.submit(0, 0, "Хоробрий лицар").unwrap();
        let (none, size) = s.tm_search("", 5);
        assert!(none.is_empty() && size >= 1);
        assert!(s.tm_search("hero", 5).0.iter().any(|e| e.t == "Хоробрий лицар"));
        // розбіжності: запис «Hero → Герой», а рядок перекладено інакше
        s.add_term("Hero", "Герой");
        let terms = s.glossary_terms();
        let mut diffs = None;
        for _ in 0..500 {
            diffs = s.terms_with_differences(&terms);
            if diffs.is_some() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(diffs.unwrap().contains("Hero"), "переклад «Хоробрий лицар» не має «Герой»");
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn a_glossary_entry_is_added_changed_with_its_fields_and_removed() {
        let base = std::env::temp_dir().join(format!("transly-app-glossary-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let data = game(&base);
        let mut s = AppState::default();
        s.open_game(&data).unwrap();
        let form = TermForm { en: "apple".into(), uk: "яблуко".into(), alt: Some("яблучко; яблуня".into()), kind: Some("Items".into()), note: Some("плід".into()), qa: Some(false), gender: None };
        assert_eq!(s.save_term_form(&form, None), "Термін додано");
        let t = s.glossary_terms().into_iter().find(|t| t.en == "apple").unwrap();
        assert_eq!((t.kind.as_deref(), t.note.as_deref(), t.qa, t.alt.as_ref().map(Vec::len)), (Some("Items"), Some("плід"), Some(false), Some(2)));
        // той самий запис, інший переклад: зміна, а не відмова
        let again = TermForm { uk: "яблука".into(), ..form.clone() };
        assert!(s.save_term_form(&again, Some("apple")).starts_with("Термін змінено"));
        assert_eq!(s.glossary_terms().iter().filter(|t| t.en == "apple").count(), 1);
        assert_eq!(s.glossary_terms().iter().find(|t| t.en == "apple").unwrap().uk, "яблука");
        assert_eq!(s.remove_glossary_term("apple"), "Запис видалено");
        assert!(s.glossary_terms().iter().all(|t| t.en != "apple"));
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn settings_change_who_and_qa_and_survive_a_reload() {
        let base = std::env::temp_dir().join(format!("transly-app-settings-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let data = game(&base);
        let mut s = AppState::default();
        s.open_game(&data).unwrap();
        let mut v = s.settings_view().unwrap();
        assert_eq!(v.who, "Ви");
        v.who = "Анна".into();
        v.tolerance_pct = 10.0;
        v.line_limit = 5.0;
        s.apply_settings(&v);
        assert!(s.dirty);
        assert_eq!(s.who(), "Анна");
        assert_eq!(s.qa_options().tolerance_pct, 10.0);
        assert_eq!(s.qa_options().line_limit, Some(5.0));
        s.edit(0, 0, "Герой");
        assert_eq!(s.history(0, 0)[0].rec.who, "Анна");
        s.save_project().unwrap();
        let mut s2 = AppState::default();
        s2.open_game(&data).unwrap();
        assert_eq!(s2.settings_view().unwrap().who, "Анна");
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn merging_another_project_keeps_the_newer_row() {
        let base = std::env::temp_dir().join(format!("transly-app-merge-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let data = game(&base);
        let mut a = AppState::default();
        a.open_game(&data).unwrap();
        a.edit(0, 0, "Старе");
        let other_path = base.join("other.transly.json");
        let mut b = AppState::default();
        b.open_game(&data).unwrap();
        b.edit(0, 0, "Нове");
        std::fs::write(&other_path, serialize(b.project.as_ref().unwrap())).unwrap();
        // у b правка пізніша: після злиття в a має лишитись «Нове»
        std::thread::sleep(std::time::Duration::from_millis(5));
        b.edit(0, 0, "Найновіше");
        std::fs::write(&other_path, serialize(b.project.as_ref().unwrap())).unwrap();
        let msg = a.merge_file(&other_path).unwrap();
        assert!(msg.starts_with("Злито"), "{msg}");
        assert_eq!(a.target_of(0, 0), "Найновіше");
        assert!(a.dirty);
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn an_updated_game_moves_translations_to_the_shifted_rows() {
        let base = std::env::temp_dir().join(format!("transly-app-ingest-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let data = base.join("MyGame").join("data");
        std::fs::create_dir_all(&data).unwrap();
        let actors = |names: &[&str]| format!("[null,{}]", names.iter().enumerate().map(|(i, n)| format!(r#"{{"id":{},"name":"{n}","nickname":"","profile":"","note":""}}"#, i + 1)).collect::<Vec<_>>().join(","));
        std::fs::write(data.join("Actors.json"), actors(&["Alpha", "Beta"])).unwrap();
        let mut s = AppState::default();
        s.open_game(&data).unwrap();
        let ri = (0..s.row_count(0)).find(|r| s.source_of(0, *r) == "Beta").unwrap();
        s.edit(0, ri, "Бета");
        s.save_project().unwrap();
        // нова версія гри: перед Beta вставлено нового героя, ключі зсунулись
        std::fs::write(data.join("Actors.json"), actors(&["Alpha", "Newcomer", "Beta"])).unwrap();
        let mut s2 = AppState::default();
        s2.open_game(&data).unwrap();
        let rj = (0..s2.row_count(0)).find(|r| s2.source_of(0, *r) == "Beta").unwrap();
        assert_eq!(s2.target_of(0, rj), "Бета");
        let rn = (0..s2.row_count(0)).find(|r| s2.source_of(0, *r) == "Newcomer").unwrap();
        assert_eq!(s2.target_of(0, rn), "");
        assert!(!s2.last_note.is_empty());
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn a_plugin_format_is_read_and_a_replace_command_runs() {
        let base = std::env::temp_dir().join(format!("transly-app-plugfmt-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let plug = base.join("plug");
        std::fs::create_dir_all(&plug).unwrap();
        let manifest = r#"{"manifestVersion":1,"id":"acme.lang","name":"Lang","version":"1.0.0","contributes":{"formats":[{"id":"lang","label":"Lang","extensions":[".lang"],"text":true,"spec":{"type":"keyvalue"}}]}}"#;
        std::fs::write(plug.join("transly-plugin.json"), manifest).unwrap();
        let data = game(&base);
        std::fs::write(data.join("ui.lang"), "menu.start=Start game
menu.quit=Quit game
").unwrap();
        let mut s = AppState { host: PluginHost::open(Some(base.join("store"))), ..Default::default() };
        s.host.install(&plug).unwrap();
        s.open_game(&data).unwrap();
        let fi = s.file_names().iter().position(|n| n == "ui.lang").expect("файл плагіна прочитано");
        assert_eq!(s.row_count(fi), 2);
        s.edit(fi, 0, "Почати гру");
        s.edit(fi, 1, "Вийти з гри");
        let step = transly_core::commands::ReplaceStep { find: "гру".into(), replace: "партію".into(), whole_word: false, case_sensitive: false };
        assert_eq!(s.run_replace(std::slice::from_ref(&step), false).unwrap(), 1, "перегляд нічого не пише");
        assert_eq!(s.target_of(fi, 0), "Почати гру");
        assert_eq!(s.run_replace(&[step], true).unwrap(), 1);
        assert_eq!(s.target_of(fi, 0), "Почати партію");
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn plugin_qa_rules_and_glossaries_work() {
        let base = std::env::temp_dir().join(format!("transly-app-plugqa-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let plug = base.join("plug");
        std::fs::create_dir_all(&plug).unwrap();
        let terms = "Hero	Герой
";
        std::fs::write(plug.join("terms.tsv"), terms).unwrap();
        let sum = format!("sha256-{}", transly_core::package::sha256_hex(terms.as_bytes()));
        let manifest = format!(r#"{{"manifestVersion":1,"id":"acme.qa","name":"QA","version":"1.0.0","files":{{"terms.tsv":"{sum}"}},"contributes":{{"glossaries":[{{"id":"g","title":"Терміни","file":"terms.tsv"}}],"qaRules":[{{"id":"noword","title":"Без слова","severity":"bad","check":{{"type":"forbid","items":[{{"find":"заборонено"}}],"message":"Слово заборонене"}}}}]}}}}"#);
        std::fs::write(plug.join("transly-plugin.json"), manifest).unwrap();
        let data = game(&base);
        let mut s = AppState { host: PluginHost::open(Some(base.join("store"))), ..Default::default() };
        s.host.install(&plug).unwrap();
        s.open_game(&data).unwrap();
        let issues = s.issues(0, 0, "Це заборонено тут");
        assert!(issues.iter().any(|i| i.key == "acme.qa:noword" && i.message.contains("заборонене")), "{issues:?}");
        assert!(s.issues(0, 0, "Це добре").iter().all(|i| i.key != "acme.qa:noword"));
        s.host.set_enabled("acme.qa", false);
        assert!(s.issues(0, 0, "Це заборонено тут").iter().all(|i| i.key != "acme.qa:noword"), "вимкнений плагін не перевіряє");
        s.host.set_enabled("acme.qa", true);
        s.edit(0, 0, "Це заборонено тут");
        assert!(s.file_issues(0).iter().any(|i| i.2), "помилка плагіна в списку файлу");
        assert!(s.import_plugin_glossary("acme.qa", "g").contains("Додано термінів: 1"));
        assert_eq!(s.terms().len(), 1);
        assert!(s.import_plugin_glossary("acme.qa", "g").contains("Додано термінів: 0"), "вдруге нічого нового");
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn bulk_send_approve_and_undo() {
        let base = std::env::temp_dir().join(format!("transly-app-bulk-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let data = base.join("MyGame").join("data");
        std::fs::create_dir_all(&data).unwrap();
        std::fs::write(data.join("Actors.json"), r#"[null,{"id":1,"name":"One","nickname":"","profile":"","note":""},{"id":2,"name":"Two","nickname":"","profile":"","note":""}]"#).unwrap();
        let mut s = AppState::default();
        s.open_game(&data).unwrap();
        s.edit(0, 0, "Один");
        s.edit(0, 1, "Два");
        assert_eq!(s.progress().draft, 2);
        let m = s.bulk_send(None);
        assert!(m.starts_with("Надіслано: 2"), "{m}");
        assert_eq!(s.progress().sent, 2);
        assert_eq!(s.bulk_send(None), "Немає рядків для цієї дії");
        let m = s.bulk_approve(Some(0));
        assert!(m.starts_with("Вичитано: 2"), "{m}");
        assert_eq!(s.progress().approved, 2);
        // скасування вичитки, потім надсилання
        assert!(s.undo_last().starts_with("Скасовано"), "перше скасування");
        assert_eq!(s.progress().sent, 2);
        assert!(s.redo_last().starts_with("Повторено"));
        assert_eq!(s.progress().approved, 2);
        assert_eq!(s.redo_last(), "Немає що повторювати");
        let _ = std::fs::remove_dir_all(&base);
    }

    /// Підказка зі слів: рядок «Red Blue» складається зі слів, яких навчили; приймається за порогом довіри одним записом, «Скасувати» повертає.
    #[test]
    fn hints_from_known_words_are_found_scanned_and_accepted_by_trust() {
        let base = std::env::temp_dir().join(format!("transly-app-fill-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let data = base.join("MyGame").join("data");
        std::fs::create_dir_all(&data).unwrap();
        let row = |i: usize, n: &str| format!(r#"{{"id":{i},"name":"{n}","nickname":"","profile":"","note":""}}"#);
        std::fs::write(data.join("Actors.json"), format!("[null,{},{},{},{}]", row(1, "Red"), row(2, "Blue"), row(3, "Red Blue"), row(4, "Blue Red"))).unwrap();
        let mut s = AppState::default();
        s.open_game(&data).unwrap();
        let at = |s: &AppState, name: &str| (0..s.row_count(0)).find(|r| s.source_of(0, *r) == name).unwrap();
        let (red, blue, rb) = (at(&s, "Red"), at(&s, "Blue"), at(&s, "Red Blue"));
        s.edit(0, red, "Червоний");
        s.edit(0, blue, "Синій");
        // фоновий розрахунок слів: чекаємо, поки підказка з'явиться
        let mut g = None;
        for _ in 0..500 {
            s.begin_frame();
            g = s.ghost_of(0, rb);
            if g.is_some() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let g = g.expect("підказка зі слів для «Red Blue»");
        assert!(matches!(g.from, GhostFrom::Words(_)), "{g:?}");
        assert!(g.text.to_lowercase().contains("червон") && g.text.to_lowercase().contains("син"), "{g:?}");
        assert!((60..=85).contains(&g.trust()), "довіра зі слів між 60 і 85: {}", g.trust());
        assert_eq!(g.source_label("Actors.json"), "зі слів");
        // скан файлу збирає підказки всіх порожніх рядків
        for _ in 0..200 {
            if s.hint_scan_step(0, 60) {
                break;
            }
        }
        let rows = s.hint_rows(0);
        assert!(rows.iter().any(|(r, _)| *r == rb), "{rows:?}");
        // вищий поріг нічого не бере, нижчий записує чернетки одним записом
        assert_eq!(s.accept_hints(0, 99), 0);
        let n = s.accept_hints(0, 60);
        assert!(n >= 1, "{n}");
        assert!(!s.target_of(0, rb).is_empty());
        assert!(s.undo_last().starts_with("Скасовано"));
        assert!(s.target_of(0, rb).is_empty());
        let _ = std::fs::remove_dir_all(&base);
    }

    /// Збіг з пам'яті, що відрізняється відомим словом, ремонтується: «[torso]» → «[head]» дає «[голова]» замість старого «[тулуб]» (сам збіг був би хибним).
    #[test]
    fn a_memory_match_is_repaired_with_the_known_word() {
        let base = std::env::temp_dir().join(format!("transly-app-repair-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let data = base.join("MyGame").join("data");
        std::fs::create_dir_all(&data).unwrap();
        let row = |i: usize, n: &str| format!(r#"{{"id":{i},"name":"{n}","nickname":"","profile":"","note":""}}"#);
        std::fs::write(data.join("Actors.json"), format!("[null,{},{}]", row(1, "Heartless one [torso]"), row(2, "Heartless one [head]"))).unwrap();
        let mut s = AppState::default();
        s.open_game(&data).unwrap();
        s.add_term("torso", "тулуб");
        s.add_term("head", "голова");
        s.import_memory("Heartless one [torso]\tБезсерда [тулуб]");
        let head = (0..s.row_count(0)).find(|r| s.source_of(0, *r) == "Heartless one [head]").unwrap();
        s.begin_frame();
        let g = s.ghost_of(0, head).expect("підказка з пам'яті");
        assert_eq!(g.text, "Безсерда [голова]", "{g:?}");
        assert!(matches!(g.from, GhostFrom::MemoryWords(_)), "{g:?}");
        assert!(g.trust() > 74, "після ремонту довіра вища за сирий збіг: {}", g.trust());
        assert_eq!(g.source_label("Actors.json"), "пам’ять + слова");
        let _ = std::fs::remove_dir_all(&base);
    }

    /// «Sylvian trooper [left arm]»: збіг з пам'яті «Sylvian trooper [head] → Чотарка Сильвіян [голова]» ремонтується за частиною в дужках, вивченою з інших рядків
    /// («[left arm]» → «[ліва рука]»); хибний кінець «[голова]» не лишається.
    #[test]
    fn a_memory_match_is_repaired_with_a_bracket_part_learned_from_other_rows() {
        let base = std::env::temp_dir().join(format!("transly-app-bracket-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let data = base.join("MyGame").join("data");
        std::fs::create_dir_all(&data).unwrap();
        let row = |i: usize, n: &str| format!(r#"{{"id":{i},"name":"{n}","nickname":"","profile":"","note":""}}"#);
        let names = ["Sylvian trooper [head]", "Guard [left arm]", "Woodsman [left arm]", "Guard [head]", "Woodsman [head]", "Sylvian trooper [left arm]"];
        let rows: Vec<String> = names.iter().enumerate().map(|(i, n)| row(i + 1, n)).collect();
        std::fs::write(data.join("Actors.json"), format!("[null,{}]", rows.join(","))).unwrap();
        let mut s = AppState::default();
        s.open_game(&data).unwrap();
        let at = |s: &AppState, n: &str| (0..s.row_count(0)).find(|r| s.source_of(0, *r) == n).unwrap();
        for (n, t) in [("Sylvian trooper [head]", "Чотарка Сильвіян [голова]"), ("Guard [left arm]", "Вартовий [ліва рука]"), ("Woodsman [left arm]", "Лісник [ліва рука]"), ("Guard [head]", "Вартовий [голова]"), ("Woodsman [head]", "Лісник [голова]")] {
            let r = at(&s, n);
            s.edit(0, r, t);
        }
        let target = at(&s, "Sylvian trooper [left arm]");
        let mut got = None;
        for _ in 0..500 {
            s.begin_frame();
            got = s.ghost_of(0, target);
            if matches!(&got, Some(g) if g.text == "Чотарка Сильвіян [ліва рука]") {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let g = got.expect("підказка");
        assert_eq!(g.text, "Чотарка Сильвіян [ліва рука]", "{g:?}");
        assert!(matches!(g.from, GhostFrom::MemoryWords(_) | GhostFrom::Words(_)), "{g:?}");
        let _ = std::fs::remove_dir_all(&base);
    }

    /// «Heartless one [right arm]»: найближчі збіги — сусідні частини того ж імені, а «[right arm]» перекладено лише в одному іншому рядку; підказка все одно складається.
    #[test]
    fn a_bracket_label_seen_once_elsewhere_still_repairs_a_sibling_match() {
        let base = std::env::temp_dir().join(format!("transly-app-bracket1-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let data = base.join("MyGame").join("data");
        std::fs::create_dir_all(&data).unwrap();
        let row = |i: usize, n: &str| format!(r#"{{"id":{i},"name":"{n}","nickname":"","profile":"","note":""}}"#);
        let names = ["Heartless one [torso]", "Heartless one [head]", "Heartless one [left arm]", "Guard [right arm]", "Guard [head]", "Guard [torso]", "Guard [left arm]", "Heartless one [right arm]"];
        let rows: Vec<String> = names.iter().enumerate().map(|(i, n)| row(i + 1, n)).collect();
        std::fs::write(data.join("Actors.json"), format!("[null,{}]", rows.join(","))).unwrap();
        let mut s = AppState::default();
        s.open_game(&data).unwrap();
        let at = |s: &AppState, n: &str| (0..s.row_count(0)).find(|r| s.source_of(0, *r) == n).unwrap();
        for (n, t) in [("Heartless one [torso]", "Безсерда [тулуб]"), ("Heartless one [head]", "Безсерда [голова]"), ("Heartless one [left arm]", "Безсерда [ліва рука]"), ("Guard [right arm]", "Вартовий [права рука]"), ("Guard [head]", "Вартовий [голова]"), ("Guard [torso]", "Вартовий [тулуб]"), ("Guard [left arm]", "Вартовий [ліва рука]")] {
            let r = at(&s, n);
            s.edit(0, r, t);
        }
        let target = at(&s, "Heartless one [right arm]");
        let mut got = None;
        for _ in 0..500 {
            s.begin_frame();
            got = s.ghost_of(0, target);
            if matches!(&got, Some(g) if g.text == "Безсерда [права рука]") {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let g = got.expect("підказка");
        assert_eq!(g.text, "Безсерда [права рука]", "{g:?}");
        let _ = std::fs::remove_dir_all(&base);
    }

    /// «Heartless one [upper right arm part]» схожий на сусіда з тим самим іменем занадто мало для пам'яті (поріг 70 %), але підказка складається з сусіднього рядка.
    #[test]
    fn a_long_bracket_label_is_still_composed_from_a_sibling() {
        let base = std::env::temp_dir().join(format!("transly-app-sibling-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let data = base.join("MyGame").join("data");
        std::fs::create_dir_all(&data).unwrap();
        let row = |i: usize, n: &str| format!(r#"{{"id":{i},"name":"{n}","nickname":"","profile":"","note":""}}"#);
        let names = ["Heartless one [head]", "Guard [head]", "Guard [upper right arm part]", "Woodsman [upper right arm part]", "Heartless one [upper right arm part]"];
        let rows: Vec<String> = names.iter().enumerate().map(|(i, n)| row(i + 1, n)).collect();
        std::fs::write(data.join("Actors.json"), format!("[null,{}]", rows.join(","))).unwrap();
        let mut s = AppState::default();
        s.open_game(&data).unwrap();
        let at = |s: &AppState, n: &str| (0..s.row_count(0)).find(|r| s.source_of(0, *r) == n).unwrap();
        for (n, t) in [("Heartless one [head]", "Безсерда [голова]"), ("Guard [head]", "Вартовий [голова]"), ("Guard [upper right arm part]", "Вартовий [верхня права частина руки]"), ("Woodsman [upper right arm part]", "Лісник [верхня права частина руки]")] {
            let r = at(&s, n);
            s.edit(0, r, t);
        }
        let target = at(&s, "Heartless one [upper right arm part]");
        let mut got = None;
        for _ in 0..500 {
            s.begin_frame();
            got = s.ghost_of(0, target);
            if matches!(&got, Some(g) if g.text == "Безсерда [верхня права частина руки]") {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let g = got.expect("підказка");
        assert_eq!(g.text, "Безсерда [верхня права частина руки]", "{g:?}");
        assert!(g.trust() >= 88, "{g:?}");
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn the_dynamic_glossary_links_updates_and_undoes_through_the_app_state() {
        let base = std::env::temp_dir().join(format!("transly-app-lex-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let data = base.join("MyGame").join("data");
        std::fs::create_dir_all(&data).unwrap();
        let row = |i: usize, n: &str| format!(r#"{{"id":{i},"name":"{n}","nickname":"","profile":"","note":""}}"#);
        std::fs::write(data.join("Actors.json"), format!("[null,{},{},{},{}]", row(1, "Guard [Torso]"), row(2, "Guard [Head]"), row(3, "Guard [Leg]"), row(4, "Gentleman [Head]"))).unwrap();
        let mut s = AppState::default();
        s.open_game(&data).unwrap();
        let at = |s: &AppState, name: &str| (0..s.row_count(0)).find(|r| s.source_of(0, *r) == name).unwrap();
        for (src, dst) in [("Guard [Torso]", "Вартовий [Тулуб]"), ("Guard [Head]", "Вартовий [Голова]"), ("Guard [Leg]", "Вартовий [Нога]")] {
            let r = at(&s, src);
            s.edit(0, r, dst);
        }
        // рядки мають стати «надісланими»: правило вчиться лише з надісланих і вичитаних
        let _ = s.bulk_send(None);
        let props = s.lex_proposals();
        assert_eq!(props.len(), 1, "{props:#?}");
        let before: Vec<String> = (0..s.row_count(0)).map(|r| s.target_of(0, r)).collect();
        let m = s.lex_adopt(&props[0]);
        assert!(m.starts_with("Правило"), "{m}");
        let after: Vec<String> = (0..s.row_count(0)).map(|r| s.target_of(0, r)).collect();
        assert_eq!(before, after, "прийняття не змінює переклад");
        assert_eq!(s.lex_rules().len(), 1);
        // «Gentleman» ще невідомий; коли запис з'являється, для нового рядка пропонується складений переклад
        s.add_term("Gentleman", "Джентльмен");
        // запис без виду не підходить слотові виду; пропозиція з видом додається формою
        let g = s.lex_generated();
        assert!(g.iter().all(|x| x.key != "[4].name" || x.text.contains("Джентльмен")), "{g:?}");
        // зміна запису «Torso» → «Торс» оновлює залежний рядок за зв'язком
        let form = transly_core::termedit::TermForm { en: "Torso".into(), uk: "Торс".into(), ..Default::default() };
        let _ = s.save_term_form(&form, Some("Torso"));
        let plan = s.lex_refresh_plan(false);
        assert_eq!(plan.changes.len(), 1, "{plan:#?}");
        let m = s.lex_apply_refresh(&plan);
        assert!(m.starts_with("Оновлено за глосарієм"), "{m}");
        let torso = at(&s, "Guard [Torso]");
        assert_eq!(s.target_of(0, torso), "Вартовий [Торс]");
        assert!(s.undo_last().starts_with("Скасовано"));
        assert_eq!(s.target_of(0, torso), "Вартовий [Тулуб]", "скасування повернуло текст");
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn manual_exceptions_on_a_composed_row_are_undoable_and_survive_updates() {
        let base = std::env::temp_dir().join(format!("transly-app-lexedit-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let data = base.join("MyGame").join("data");
        std::fs::create_dir_all(&data).unwrap();
        let row = |i: usize, n: &str| format!(r#"{{"id":{i},"name":"{n}","nickname":"","profile":"","note":""}}"#);
        std::fs::write(data.join("Actors.json"), format!("[null,{},{},{}]", row(1, "Guard [Torso]"), row(2, "Guard [Head]"), row(3, "Guard [Leg]"))).unwrap();
        let mut s = AppState::default();
        s.open_game(&data).unwrap();
        let at = |s: &AppState, name: &str| (0..s.row_count(0)).find(|r| s.source_of(0, *r) == name).unwrap();
        for (src, dst) in [("Guard [Torso]", "Вартовий [Тулуб]"), ("Guard [Head]", "Вартовий [Голова]"), ("Guard [Leg]", "Вартовий [Нога]")] {
            let r = at(&s, src);
            s.edit(0, r, dst);
        }
        let _ = s.bulk_send(None);
        let props = s.lex_proposals();
        s.lex_adopt(&props[0]);
        let r = at(&s, "Guard [Torso]");
        let torso = s.lex_row_parts(0, r).into_iter().find(|x| x.en == "torso").expect("складова").src;
        assert!(s.lex_row_action(0, r, LexAction::Override(torso, "Корпус".into())).contains("перевизначено"));
        assert_eq!(s.target_of(0, r), "Вартовий [Корпус]");
        // зміна головного слова: перевизначення лишається
        let form = transly_core::termedit::TermForm { en: "Guard".into(), uk: "Сторож".into(), ..Default::default() };
        let _ = s.save_term_form(&form, Some("Guard"));
        let plan = s.lex_refresh_plan(false);
        let _ = s.lex_apply_refresh(&plan);
        assert_eq!(s.target_of(0, r), "Сторож [Корпус]");
        // скасування повертає попередній стан (оновлення, потім перевизначення)
        assert!(s.undo_last().starts_with("Скасовано"));
        assert_eq!(s.target_of(0, r), "Вартовий [Корпус]");
        // перевизначення на іншому рядку скасовується одразу після дії
        let r2 = at(&s, "Guard [Head]");
        let head = s.lex_row_parts(0, r2).into_iter().find(|x| x.en == "head").expect("складова").src;
        let before = s.target_of(0, r2);
        assert!(s.lex_row_action(0, r2, LexAction::Override(head, "Макітра".into())).contains("перевизначено"));
        assert_ne!(s.target_of(0, r2), before);
        assert!(s.undo_last().starts_with("Скасовано"));
        assert_eq!(s.target_of(0, r2), before, "скасування повернуло текст");
        assert!(s.lex_row_action(0, r, LexAction::Lock(true)).contains("заблоковано"));
        let (a, b, c) = (s.lex_row_parts(0, r).first().map(|x| x.src), s.lex_row_parts(0, r).last().map(|x| x.src), 0);
        let _ = c;
        if let (Some(a), Some(b)) = (a, b) {
            // від'єднання, повернення успадкування, вимкнення правила для рядка
            assert!(s.lex_row_action(0, r, LexAction::Detach(a)).contains("від’єднано"));
            assert!(s.lex_row_action(0, r, LexAction::Restore(a)).contains("повернуто"));
            assert!(s.lex_row_action(0, r, LexAction::RuleOff(true)).contains("вимкнене"));
            assert!(s.lex_row_action(0, r, LexAction::RuleOff(false)).contains("знову діє"));
            let _ = b;
        }
        let _ = std::fs::remove_dir_all(&base);
    }

    /// Вимір: довідкові мови не гальмують кадр (`references_of` викликається щокадру в редакторі). `cargo test -p transly-app --release references_cost -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn references_cost() {
        let base = std::env::temp_dir().join(format!("transly-app-refcost-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let data = base.join("MyGame").join("data");
        std::fs::create_dir_all(&data).unwrap();
        let items: Vec<String> = (1..=30000).map(|i| format!(r#"{{"id":{i},"name":"Thing number {i}","description":"Take the thing {i} off carefully","note":""}}"#)).collect();
        std::fs::write(data.join("Items.json"), format!("[null,{}]", items.join(","))).unwrap();
        let mut s = AppState::default();
        s.open_game(&data).unwrap();
        for lang in ["ru", "pl", "de"] {
            s.import_reference(&base.join("MyGame"), lang).unwrap();
        }
        let t = std::time::Instant::now();
        for r in 0..200 {
            let _ = s.references_of(0, r);
        }
        println!("  references_of x200 (3 мови по 90 тис. рядків): {:.0} мс, на виклик {:.2} мс", t.elapsed().as_secs_f32() * 1000.0, t.elapsed().as_secs_f32() * 1000.0 / 200.0);
        let t = std::time::Instant::now();
        for _ in 0..200 {
            let _ = s.reference_langs();
        }
        println!("  reference_langs x200: {:.0} мс", t.elapsed().as_secs_f32() * 1000.0);
    }

    #[test]
    fn reference_languages_survive_a_game_update_and_a_restart() {
        let base = std::env::temp_dir().join(format!("transly-app-refupd-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let game = base.join("MyGame");
        let data = game.join("data");
        std::fs::create_dir_all(&data).unwrap();
        let row = |i: usize, n: &str| format!(r#"{{"id":{i},"name":"{n}","nickname":"","profile":"","note":""}}"#);
        std::fs::write(data.join("Actors.json"), format!("[null,{},{},{}]", row(1, "Hero"), row(2, "Mage"), row(3, "Thief"))).unwrap();
        let ru = base.join("RU");
        std::fs::create_dir_all(ru.join("data")).unwrap();
        std::fs::write(ru.join("data").join("Actors.json"), format!("[null,{},{},{}]", row(1, "Герой"), row(2, "Маг"), row(3, "Злодій"))).unwrap();
        let mut s = AppState::default();
        s.open_game(&data).unwrap();
        s.import_reference(&ru, "ru").unwrap();
        let at = |s: &AppState, name: &str| (0..s.row_count(0)).find(|r| s.source_of(0, *r) == name).unwrap();
        assert_eq!(s.references_of(0, at(&s, "Mage")), vec![("ru".to_string(), "Маг".to_string())]);
        // збереження (фонове й синхронне) і виклик закриття
        s.save_start().unwrap();
        s.save_wait();
        s.save_project().unwrap();
        drop(s);
        // гру оновлено: новий рядок на початку, ключі зсунулись
        std::fs::write(data.join("Actors.json"), format!("[null,{},{},{},{}]", row(1, "Brand new"), row(2, "Hero"), row(3, "Mage"), row(4, "Thief"))).unwrap();
        let mut s2 = AppState::default();
        s2.open_game(&data).unwrap();
        for (name, want) in [("Hero", "Герой"), ("Mage", "Маг"), ("Thief", "Злодій")] {
            assert_eq!(s2.references_of(0, at(&s2, name)), vec![("ru".to_string(), want.to_string())], "{name}: довідка йде за рядком");
        }
        assert!(s2.references_of(0, at(&s2, "Brand new")).is_empty(), "новий рядок довідки не має");
        assert_eq!(s2.reference_langs(), vec!["ru".to_string()]);
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn stepping_follows_the_filter() {
        let base = std::env::temp_dir().join(format!("transly-app-step-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let data = game(&base);
        let mut s = AppState::default();
        s.open_game(&data).unwrap();
        assert!(s.step_row(1));
        assert_eq!(s.row, Some(0));
        assert!(s.step_row(1));
        assert_eq!(s.row, Some(1));
        s.edit(0, 1, "x");
        s.filter = Filter::Untranslated;
        s.row = Some(0);
        assert!(!s.step_row(1), "у фільтрі лише один рядок: далі нема куди");
        assert_eq!(s.row, Some(0), "рядок з перекладом не входить у фільтр");
        s.row = Some(0);
        assert!(!s.step_row(-1), "на початку списку далі нема куди");
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn build_choices_change_what_goes_into_the_game() {
        let base = std::env::temp_dir().join(format!("transly-app-buildopts-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let data = game(&base);
        let mut s = AppState::default();
        s.open_game(&data).unwrap();
        s.edit(0, 0, "Герой");
        let drafts = BuildChoice { only_approved: false, include_drafts: true, block_errors: true };
        let no_drafts = BuildChoice { include_drafts: false, ..drafts };
        let only_appr = BuildChoice { only_approved: true, ..drafts };
        assert_eq!(s.build_preview(&drafts).unwrap().0, 1);
        assert_eq!(s.build_preview(&no_drafts).unwrap().0, 0, "чернетки не беруться");
        s.submit(0, 0, "Герой").unwrap();
        assert_eq!(s.build_preview(&no_drafts).unwrap().0, 1);
        assert_eq!(s.build_preview(&only_appr).unwrap().0, 0, "лише вичитані");
        s.bulk_approve(None);
        assert_eq!(s.build_preview(&only_appr).unwrap().0, 1);
        assert!(s.build_with(&only_appr).unwrap().contains("рядків у грі 1"));
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn memory_and_term_tables_import() {
        let base = std::env::temp_dir().join(format!("transly-app-import-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let data = game(&base);
        let mut s = AppState::default();
        s.open_game(&data).unwrap();
        let src = s.source_of(0, 0);
        let m = s.import_memory(&format!("{src}\tЗбережений переклад\nбез табуляції\n\n{src}\tЗбережений переклад"));
        assert!(m.starts_with("Імпортовано пар: 1"), "{m}");
        assert!(m.contains("пропущено рядків без табуляції: 1"), "{m}");
        assert!(s.tm_matches(0, 0).iter().any(|x| x.t == "Збережений переклад"), "пам'ять працює в підказках");
        let t = s.import_terms_table("Оригінал;Переклад;Опис\nsword;меч;зброя\nshield;щит;\n");
        assert!(t.starts_with("Додано термінів: 2"), "{t}");
        assert_eq!(s.terms().len(), 2);
        let again = s.import_terms_table("Оригінал;Переклад\nsword;клинок\n");
        assert!(again.contains("з іншим перекладом (не змінено): 1"), "{again}");
        assert!(s.import_terms_table("Оригінал;Опис\nx;y\n").starts_with("У таблиці не знайдено"));
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn the_scene_tab_lists_the_event_lines_and_neighbours() {
        let base = std::env::temp_dir().join(format!("transly-app-scene-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let data = base.join("MyGame").join("data");
        std::fs::create_dir_all(&data).unwrap();
        let cmd = |code: i64, p: &str| format!(r#"{{"code":{code},"indent":0,"parameters":[{p}]}}"#);
        let page = |texts: &[&str]| {
            let mut l: Vec<String> = Vec::new();
            for t in texts {
                l.push(cmd(101, r#""",0,0,2,"Анна""#));
                l.push(cmd(401, &format!("\"{t}\"")));
            }
            l.push(cmd(0, ""));
            format!(r#"{{"conditions":{{}},"list":[{}],"trigger":0}}"#, l.join(","))
        };
        let ev = |id: i64, texts: &[&str]| format!(r#"{{"id":{id},"name":"EV{id}","x":1,"y":1,"pages":[{}]}}"#, page(texts));
        std::fs::write(data.join("Map001.json"), format!(r#"{{"displayName":"Town","events":[null,{},{}]}}"#, ev(1, &["Hello there", "Come in"]), ev(2, &["Second scene"]))).unwrap();
        let mut s = AppState::default();
        s.open_game(&data).unwrap();
        let f = s.file_names().iter().position(|n| n == "Map001.json").unwrap();
        let r = (0..s.row_count(f)).find(|r| s.source_of(f, *r) == "Hello there").unwrap();
        let v = s.scene_view(f, r).expect("сцена є");
        assert_eq!(v.lines.len(), 2);
        assert!(v.lines[0].current && !v.lines[1].current);
        assert!(v.prev.is_none());
        let next = v.next.expect("є наступна сцена");
        assert_eq!(s.source_of(f, next), "Second scene");
        let _ = std::fs::remove_dir_all(&base);
    }

    #[cfg(windows)]
    #[test]
    fn play_from_a_scene_builds_installs_the_plugin_and_launches() {
        let base = std::env::temp_dir().join(format!("transly-app-play-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let game_dir = base.join("MyGame");
        let data = game_dir.join("data");
        std::fs::create_dir_all(&data).unwrap();
        std::fs::create_dir_all(game_dir.join("js").join("plugins")).unwrap();
        std::fs::write(game_dir.join("js").join("plugins.js"), "var $plugins =\n[\n];\n").unwrap();
        std::fs::write(data.join("System.json"), r#"{"gameTitle":"G"}"#).unwrap();
        let cmd = |code: i64, p: &str| format!(r#"{{"code":{code},"indent":0,"parameters":[{p}]}}"#);
        let list = [cmd(101, r#""",0,0,2,"Анна""#), cmd(401, r#""Hello""#), cmd(0, "")].join(",");
        std::fs::write(data.join("Map001.json"), format!(r#"{{"displayName":"T","events":[null,{{"id":1,"name":"EV1","x":3,"y":4,"pages":[{{"conditions":{{}},"list":[{list}],"trigger":0}}]}}]}}"#)).unwrap();
        let marker = base.join("started.txt");
        let exe = game_dir.join("Game.cmd");
        std::fs::write(&exe, format!("@echo ok> \"{}\"\r\n", marker.display())).unwrap();
        let mut s = AppState::default();
        s.open_game(&data).unwrap();
        let f = s.file_names().iter().position(|n| n == "Map001.json").unwrap();
        let r = (0..s.row_count(f)).find(|r| s.source_of(f, *r) == "Hello").unwrap();
        assert!(s.play_from(f, r, true).unwrap_err().contains("програму гри"));
        s.set_game_exe(&exe);
        s.edit(f, r, "Привіт");
        assert!(s.play_from(f, r, true).unwrap().contains("Збираю"));
        assert!(s.building(), "збірка йде у фоні");
        let msg = loop {
            if let Some(m) = s.poll_build() {
                break m;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        };
        assert!(msg.contains("запущено"), "{msg}");
        let plugin = std::fs::read_to_string(game_dir.join("js").join("plugins").join("TranslyJump.js")).unwrap();
        assert!(plugin.contains("\"mapId\":1") && plugin.contains("\"eventIndex\":1"));
        assert!(std::fs::read_to_string(game_dir.join("js").join("plugins.js")).unwrap().contains("TranslyJump"));
        assert!(std::fs::read_to_string(data.join("Map001.json")).unwrap().contains("Привіт"), "переклад зібрано в гру");
        for _ in 0..50 {
            if marker.exists() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        assert!(marker.exists(), "програму гри запущено");
        assert!(s.remove_jump_plugin().unwrap().contains("прибрано"));
        assert!(!game_dir.join("js").join("plugins").join("TranslyJump.js").exists());
        let _ = std::fs::remove_dir_all(&base);
    }

    /// Гра, запущена з застосунку, видна як «працює», закривається негайно й перезапускається; збірку можна зупинити, нічого не записавши.
    #[cfg(unix)]
    #[test]
    fn a_running_game_can_be_closed_and_restarted_and_a_build_can_be_stopped() {
        use std::os::unix::fs::PermissionsExt;
        let base = std::env::temp_dir().join(format!("transly-app-gamectl-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let game_dir = base.join("MyGame");
        let data = game_dir.join("data");
        std::fs::create_dir_all(&data).unwrap();
        std::fs::write(data.join("System.json"), r#"{"gameTitle":"G"}"#).unwrap();
        let cmd = |code: i64, p: &str| format!(r#"{{"code":{code},"indent":0,"parameters":[{p}]}}"#);
        let list = [cmd(101, r#""",0,0,2,"""#), cmd(401, r#""Hello""#), cmd(0, "")].join(",");
        std::fs::write(data.join("Map001.json"), format!(r#"{{"displayName":"T","events":[null,{{"id":1,"name":"EV1","x":1,"y":1,"pages":[{{"conditions":{{}},"list":[{list}],"trigger":0}}]}}]}}"#)).unwrap();
        let runs = game_dir.join("runs.txt");
        let exe = game_dir.join("game.sh");
        // «гра» працює довго: дописує рядок у файл при кожному запуску й спить
        std::fs::write(&exe, format!("#!/bin/sh\necho start >> \"{}\"\nsleep 60\n", runs.display())).unwrap();
        std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o755)).unwrap();
        let mut s = AppState::default();
        s.open_game(&data).unwrap();
        s.set_game_exe(&exe);
        let wait = |s: &mut AppState| loop {
            if let Some(m) = s.poll_build() {
                break m;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        };
        let starts = |p: &std::path::Path| std::fs::read_to_string(p).unwrap_or_default().lines().count();
        let wait_starts = |n: usize| {
            for _ in 0..200 {
                if starts(&runs) >= n {
                    return;
                }
                std::thread::sleep(std::time::Duration::from_millis(25));
            }
            panic!("гру не запущено {n}-й раз");
        };
        assert!(!s.game_running(), "спершу гра не запущена");
        s.play_game().unwrap();
        assert!(s.building() && s.build_seconds().is_some(), "збірка йде");
        assert!(wait(&mut s).contains("запущено"));
        wait_starts(1);
        assert!(s.game_running(), "гра працює");
        // перезапуск: стару гру закрито, нову запущено знову
        s.restart_game().unwrap();
        assert!(wait(&mut s).contains("запущено"));
        wait_starts(2);
        assert!(s.game_running());
        // негайне закриття
        assert!(s.close_game().contains("закрито"));
        assert!(!s.game_running(), "гру закрито");
        assert!(s.close_game().contains("не запущена"));
        // зупинка збірки: нічого не записано й не запущено
        let before = starts(&runs);
        s.play_game().unwrap();
        assert!(s.cancel_build().contains("зупинено"));
        assert!(!s.building() && s.poll_build().is_none());
        std::thread::sleep(std::time::Duration::from_millis(300));
        assert_eq!(starts(&runs), before, "після зупинки збірки гру не запущено");
        assert!(!s.game_running());
        let _ = std::fs::remove_dir_all(&base);
    }

    /// Ширина вікна гри береться з плагіна (YEP_CoreEngine), а не лише з `System.json`: від неї залежить, де гра ламає рядки.
    #[test]
    fn the_wrap_width_follows_the_screen_size_set_by_a_plugin() {
        let base = std::env::temp_dir().join(format!("transly-app-screenhint-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let game_dir = base.join("MyGame");
        let data = game_dir.join("data");
        std::fs::create_dir_all(&data).unwrap();
        std::fs::create_dir_all(game_dir.join("js")).unwrap();
        std::fs::write(data.join("System.json"), r#"{"gameTitle":"G"}"#).unwrap();
        let cmd = |code: i64, p: &str| format!(r#"{{"code":{code},"indent":0,"parameters":[{p}]}}"#);
        let list = [cmd(101, r#""",0,0,2,"""#), cmd(401, r#""Hello""#), cmd(0, "")].join(",");
        std::fs::write(data.join("Map001.json"), format!(r#"{{"displayName":"T","events":[null,{{"id":1,"name":"EV1","x":1,"y":1,"pages":[{{"conditions":{{}},"list":[{list}],"trigger":0}}]}}]}}"#)).unwrap();
        let mut s = AppState::default();
        s.open_game(&data).unwrap();
        assert_eq!(s.wrap_settings().px.width, 816, "без плагіна — стандартне вікно MV");
        std::fs::write(game_dir.join("js").join("plugins.js"), "var $plugins =\n[\n{\"name\":\"YEP_CoreEngine\",\"status\":true,\"description\":\"\",\"parameters\":{\"Screen Width\":\"960\"}}\n];\n").unwrap();
        let mut s = AppState::default();
        s.open_game(&data).unwrap();
        assert_eq!(s.wrap_settings().px.width, 960, "ширину задав плагін");
        let _ = std::fs::remove_dir_all(&base);
    }

    /// Тексти з параметрів плагінів (`js/plugins.js`) стають файлом проєкту, шукаються, перекладаються й потрапляють у гру збіркою;
    /// «Відновити оригінали» повертає оригінальний `plugins.js`.
    #[test]
    fn plugin_parameters_are_translated_found_and_built_into_plugins_js() {
        let base = std::env::temp_dir().join(format!("transly-app-plugintext-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let game_dir = base.join("MyGame");
        let data = game_dir.join("data");
        std::fs::create_dir_all(&data).unwrap();
        std::fs::create_dir_all(game_dir.join("js")).unwrap();
        std::fs::write(data.join("System.json"), r#"{"gameTitle":"G"}"#).unwrap();
        let cmd = |code: i64, p: &str| format!(r#"{{"code":{code},"indent":0,"parameters":[{p}]}}"#);
        let list = [cmd(101, r#""",0,0,2,"""#), cmd(401, r#""Hello""#), cmd(0, "")].join(",");
        std::fs::write(data.join("Map001.json"), format!(r#"{{"displayName":"T","events":[null,{{"id":1,"name":"EV1","x":1,"y":1,"pages":[{{"conditions":{{}},"list":[{list}],"trigger":0}}]}}]}}"#)).unwrap();
        let original = "var $plugins =\n[\n{\"name\":\"Options\",\"status\":true,\"description\":\"\",\"parameters\":{\"Help\":\"A list of all of the game's settings.\",\"Size\":\"28\"}}\n];\n";
        std::fs::write(game_dir.join("js").join("plugins.js"), original).unwrap();
        let mut s = AppState::default();
        s.open_game(&data).unwrap();
        let f = s.file_names().iter().position(|n| n == "plugins.js").expect("plugins.js у списку файлів");
        assert_eq!(s.row_count(f), 1, "лише текст, без чисел");
        assert!(s.source_of(f, 0).starts_with("A list of all"));
        s.submit(f, 0, "Перелік усіх налаштувань гри.").unwrap();
        s.start_build(s.build_defaults(), AfterBuild::Nothing).unwrap();
        loop {
            if s.poll_build().is_some() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let built = std::fs::read_to_string(game_dir.join("js").join("plugins.js")).unwrap();
        assert!(built.contains("Перелік усіх налаштувань гри.") && built.contains("\"Size\":\"28\""), "{built}");
        assert!(!data.join("plugins.js").exists(), "у data нічого зайвого");
        // після збірки оригінал береться з резервної копії, а не з перекладеного файлу
        let mut s = AppState::default();
        s.open_game(&data).unwrap();
        let f = s.file_names().iter().position(|n| n == "plugins.js").unwrap();
        assert!(s.source_of(f, 0).starts_with("A list of all"), "оригінал, а не переклад: {}", s.source_of(f, 0));
        assert!(s.restore_originals().is_ok());
        assert_eq!(std::fs::read_to_string(game_dir.join("js").join("plugins.js")).unwrap(), original, "оригінал повернуто");
        let _ = std::fs::remove_dir_all(&base);
    }

    /// Системний рядок: «вичитаний» без перекладу (у прогресі зроблений, гра бере оригінал), не заповнюється пам'яттю, вписаний переклад робить його звичайним,
    /// готовий переклад не стирається, а дію можна скасувати.
    #[test]
    fn a_system_row_counts_as_done_keeps_the_original_and_never_loses_a_translation() {
        let base = std::env::temp_dir().join(format!("transly-app-system-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let data = game(&base);
        let mut s = AppState::default();
        s.open_game(&data).unwrap();
        let f = s.file_names().iter().position(|n| n == "Actors.json").unwrap();
        let rows: std::collections::HashSet<usize> = (0..s.row_count(f)).collect();
        let (done0, total0) = { let (t, d) = s.file_progress()[f]; (d, t) };
        let msg = s.set_system(f, &rows, true);
        assert!(msg.starts_with("Позначено системними: "), "{msg}");
        assert!(s.is_system_row(f, 0));
        assert_eq!(s.target_of(f, 0), "", "переклад порожній: у грі лишається оригінал");
        assert_eq!(s.status_of(f, 0), RowStatus::Approved, "затверджений");
        let (t1, d1) = s.file_progress()[f];
        assert_eq!((t1, d1), (total0, total0), "усі рядки зроблені (було {done0} із {total0})");
        // пам'ять не заповнює системні рядки
        assert!(s.bulk_memory(f, &rows).starts_with("Збігів"), "нічого не підставлено");
        assert_eq!(s.target_of(f, 0), "");
        // скасування повертає рядки в роботу
        let r = s.undo_last();
        assert!(!s.is_system_row(f, 0), "{r}");
        assert_eq!(s.status_of(f, 0), RowStatus::Untranslated);
        // рядок із готовим перекладом не чіпається
        s.submit(f, 0, "Герой").unwrap();
        let msg = s.set_system(f, &rows, true);
        assert!(msg.contains("пропущено з перекладом: 1"), "{msg}");
        assert_eq!(s.target_of(f, 0), "Герой", "переклад не втрачено");
        assert!(!s.is_system_row(f, 0));
        // переклад, вписаний у системний рядок, знімає позначку
        s.edit(f, 0, "");
        s.set_system(f, &rows, true);
        assert!(s.is_system_row(f, 0));
        s.edit(f, 0, "Новий переклад");
        assert!(!s.is_system_row(f, 0), "після вписаного тексту рядок звичайний");
        assert_eq!(s.target_of(f, 0), "Новий переклад");
        let _ = std::fs::remove_dir_all(&base);
    }

    /// Відновлення з попередньої версії GitHub: переклади повертаються однією дією (її можна скасувати), глосарій теж, копія проєкту лежить поруч.
    #[test]
    fn restoring_an_earlier_github_version_is_one_undoable_action_with_a_backup() {
        let base = std::env::temp_dir().join(format!("transly-app-ghrestore-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let data = game(&base);
        let mut s = AppState::default();
        s.open_game(&data).unwrap();
        let f = s.file_names().iter().position(|n| n == "Actors.json").unwrap();
        let rows: Vec<usize> = (0..s.row_count(f)).collect();
        let (a, b) = (rows[0], rows[1]);
        s.submit(f, a, "Старий герой").unwrap();
        s.add_term("hero", "герой");
        // «попередня версія»: так проєкт виглядав на коміті
        let old = s.project.clone().unwrap();
        s.submit(f, a, "Новий герой").unwrap();
        s.submit(f, b, "Пізніший переклад").unwrap();
        s.add_term("brave", "хоробрий");
        s.gh_restore.old = Some(Box::new(old));
        let msg = s.apply_gh_restore(true);
        assert!(msg.starts_with("Відновлено з попередньої версії: рядків 2 у файлах 1"), "{msg}");
        assert_eq!(s.target_of(f, a), "Старий герой");
        assert_eq!(s.target_of(f, b), "", "рядка ще не було в тій версії: очищено");
        assert_eq!(s.project.as_ref().unwrap().terms.len(), 1, "глосарій тієї версії");
        let backup = std::fs::read_dir(data.parent().unwrap()).unwrap().flatten().any(|e| e.file_name().to_string_lossy().contains(".bak-github-"));
        assert!(backup, "копія проєкту перед змінами лежить поруч");
        // «Скасувати» повертає рядки (глосарій лишається з версії: його повертає лише копія)
        s.undo_last();
        assert_eq!(s.target_of(f, a), "Новий герой");
        assert_eq!(s.target_of(f, b), "Пізніший переклад");
        let _ = std::fs::remove_dir_all(&base);
    }

    /// Герої читаються з гри раз на ревізію, а не щокадру; після правки імені героя й після оновлення гри список свіжий.
    #[test]
    fn the_hero_list_is_remembered_but_follows_edits_and_game_updates() {
        let base = std::env::temp_dir().join(format!("transly-app-herocache-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let game_dir = base.join("MyGame");
        let data = game_dir.join("data");
        std::fs::create_dir_all(&data).unwrap();
        std::fs::write(data.join("System.json"), r#"{"gameTitle":"G","switches":["","MALE_CLASS","FEMALE_CLASS"]}"#).unwrap();
        let write_actors = |names: &[&str]| {
            let list: Vec<String> = names.iter().enumerate().map(|(i, n)| format!(r#"{{"id":{},"name":"{n}","nickname":"","profile":"","note":""}}"#, i + 1)).collect();
            std::fs::write(data.join("Actors.json"), format!("[null,{}]", list.join(","))).unwrap();
        };
        write_actors(&["Hero", "Marina"]);
        let mut s = AppState::default();
        s.open_game(&game_dir).unwrap();
        let first = s.actors();
        assert_eq!(first, vec![(1, "Hero".to_string()), (2, "Marina".to_string())]);
        assert_eq!(s.actors(), first, "другий виклик віддає запам'ятоване");
        assert_eq!(s.gender_switches(), Some((1, 2)));
        // перекладач дає героєві ім'я: список це бачить
        let (fi, ri) = s.actor_row(1).unwrap();
        s.edit(fi, ri, "Герой");
        assert_eq!(s.actors()[0], (1, "Герой".to_string()));
        // гра оновилась: з'явився третій герой — повторне відкриття бачить його
        write_actors(&["Hero", "Marina", "Dan"]);
        s.open_game(&game_dir).unwrap();
        assert_eq!(s.actors().len(), 3);
        let _ = std::fs::remove_dir_all(&base);
    }

    /// Гра «з нуля» й герой, обраний для сцени (Linux/macOS: програму гри заміняє скрипт).
    #[cfg(unix)]
    #[test]
    fn the_chosen_hero_goes_into_the_scene_start_and_a_normal_launch_removes_the_test_plugin() {
        use std::os::unix::fs::PermissionsExt;
        let base = std::env::temp_dir().join(format!("transly-app-hero-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let game_dir = base.join("MyGame");
        let data = game_dir.join("data");
        std::fs::create_dir_all(&data).unwrap();
        std::fs::create_dir_all(game_dir.join("js").join("plugins")).unwrap();
        std::fs::write(game_dir.join("js").join("plugins.js"), "var $plugins =\n[\n];\n").unwrap();
        std::fs::write(data.join("System.json"), r#"{"gameTitle":"G","switches":["","MALE_CLASS","FEMALE_CLASS"]}"#).unwrap();
        std::fs::write(data.join("Actors.json"), r#"[null,{"id":1,"name":"Hero","nickname":"","profile":"","note":""},{"id":2,"name":"Marina","nickname":"","profile":"","note":""}]"#).unwrap();
        let cmd = |code: i64, p: &str| format!(r#"{{"code":{code},"indent":0,"parameters":[{p}]}}"#);
        let list = [cmd(101, r#""",0,0,2,"Анна""#), cmd(401, r#""Hello""#), cmd(0, "")].join(",");
        std::fs::write(data.join("Map001.json"), format!(r#"{{"displayName":"T","events":[null,{{"id":1,"name":"EV1","x":3,"y":4,"pages":[{{"conditions":{{}},"list":[{list}],"trigger":0}}]}}]}}"#)).unwrap();
        let exe = game_dir.join("game.sh");
        let ran = game_dir.join("ran.txt");
        std::fs::write(&exe, format!("#!/bin/sh\necho ok > \"{}\"\n", ran.display())).unwrap();
        std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o755)).unwrap();
        let mut s = AppState::default();
        s.open_game(&data).unwrap();
        s.set_game_exe(&exe);
        let wait = |s: &mut AppState| loop {
            if let Some(m) = s.poll_build() {
                break m;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        };
        assert_eq!(s.actors(), vec![(1, "Hero".to_string()), (2, "Marina".to_string())]);
        assert!(s.play_hero().is_none(), "типово — як у грі");
        s.set_play_hero(Some(transly_core::jump::Hero { actor: 9, solo: true }));
        assert!(s.play_hero().is_none(), "героя, якого в базі нема, не віддаємо");
        assert!(s.play_solo(), "типово лише він");
        assert_eq!(s.gender_switches(), Some((1, 2)), "перемикачі роду знайдено за назвою");
        assert_eq!(s.hero_gender(2), None, "рід не обрано, доки перекладач його не поставить");
        s.set_hero_gender(2, Some(true));
        assert_eq!((s.hero_gender(2), s.hero_gender(1)), (Some(true), None));
        s.set_play_hero(Some(transly_core::jump::Hero { actor: 2, solo: true }));
        s.set_play_solo(false);
        assert_eq!(s.play_hero(), Some(transly_core::jump::Hero { actor: 2, solo: false }), "режим застосовано до обраного героя");

        let f = s.file_names().iter().position(|n| n == "Map001.json").unwrap();
        let r = (0..s.row_count(f)).find(|r| s.source_of(f, *r) == "Hello").unwrap();
        s.play_from(f, r, true).unwrap();
        assert!(wait(&mut s).contains("запущено"));
        let plugin_path = game_dir.join("js").join("plugins").join("TranslyJump.js");
        let plugin = std::fs::read_to_string(&plugin_path).unwrap();
        assert!(plugin.contains("var HERO = { actor: 2, solo: false };"), "герой у плагіні старту");
        assert!(plugin.contains("$gameSwitches.setValue(1, false);") && plugin.contains("$gameSwitches.setValue(2, true);"), "рід героя (жінка) — вмикається FEMALE_CLASS");

        // «Збірка (гра)»: гра запускається як є, без тестового старту зі сцени
        s.play_game().unwrap();
        let msg = wait(&mut s);
        assert!(msg.contains("запущено") && msg.contains("плагін старту зі сцени прибрано"), "{msg}");
        assert!(!plugin_path.exists());
        assert!(!std::fs::read_to_string(game_dir.join("js").join("plugins.js")).unwrap().contains("TranslyJump"));

        s.set_play_hero(None);
        s.play_from(f, r, true).unwrap();
        wait(&mut s);
        assert!(!std::fs::read_to_string(&plugin_path).unwrap().contains("HERO"), "без героя плагін як раніше");
        // скрипт «гри» запущено у фоні: дочекатися, щоб тека не зникла під ним
        for _ in 0..50 {
            if ran.exists() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        let _ = std::fs::remove_dir_all(&base);
    }

    /// Є форми за родом, а плагіна роду в `plugins.js` нема (чи він вимкнений): запуск каже про це, інакше в грі видно сирі «[а|б]».
    #[test]
    #[cfg(unix)]
    fn a_launch_warns_when_gender_forms_have_no_gender_plugin() {
        use std::os::unix::fs::PermissionsExt;
        let base = std::env::temp_dir().join(format!("transly-app-gender-warn-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let game_dir = base.join("MyGame");
        let data = game_dir.join("data");
        std::fs::create_dir_all(&data).unwrap();
        std::fs::create_dir_all(game_dir.join("js").join("plugins")).unwrap();
        let plugins = game_dir.join("js").join("plugins.js");
        std::fs::write(&plugins, "var $plugins =\n[\n];\n").unwrap();
        std::fs::write(data.join("System.json"), r#"{"gameTitle":"G"}"#).unwrap();
        let cmd = |code: i64, p: &str| format!(r#"{{"code":{code},"indent":0,"parameters":[{p}]}}"#);
        let list = [cmd(101, r#""",0,0,2,"Анна""#), cmd(401, r#""Ти \\SEX[повинен|повинна] йти""#), cmd(0, "")].join(",");
        std::fs::write(data.join("Map001.json"), format!(r#"{{"displayName":"T","events":[null,{{"id":1,"name":"EV1","x":3,"y":4,"pages":[{{"conditions":{{}},"list":[{list}],"trigger":0}}]}}]}}"#)).unwrap();
        let exe = game_dir.join("game.sh");
        std::fs::write(&exe, "#!/bin/sh\ntrue\n").unwrap();
        std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o755)).unwrap();
        let mut s = AppState::default();
        s.open_game(&data).unwrap();
        s.set_game_exe(&exe);
        let wait = |s: &mut AppState| loop {
            if let Some(m) = s.poll_build() {
                break m;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        };
        let f = s.file_names().iter().position(|n| n == "Map001.json").unwrap();
        let r = (0..s.row_count(f)).find(|r| s.source_of(f, *r).contains("SEX")).unwrap();
        s.edit(f, r, "Ти \\SEX[повинен|повинна] йти");
        s.play_game().unwrap();
        let msg = wait(&mut s);
        assert!(msg.contains("запущено") && msg.contains("TerminaGender") && msg.contains("сирі"), "{msg}");
        std::fs::write(&plugins, "var $plugins =\n[\n{\"name\":\"TerminaGender\",\"status\":true,\"description\":\"\",\"parameters\":{}}\n];\n").unwrap();
        s.play_game().unwrap();
        let msg = wait(&mut s);
        assert!(msg.contains("запущено") && !msg.contains("TerminaGender"), "плагін на місці — застереження нема: {msg}");
        std::thread::sleep(std::time::Duration::from_millis(200)); // скрипт «гри» ще стартує у фоні: тека не повинна зникнути під ним
        let _ = std::fs::remove_dir_all(&base);
    }

    /// Вимірювання на великій синтетичній грі: `cargo test -p transly-app --release freeze_probe -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn freeze_probe() {
        use std::time::Instant;
        let base = std::env::temp_dir().join(format!("transly-app-probe-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let data = base.join("MyGame").join("data");
        std::fs::create_dir_all(&data).unwrap();
        std::fs::write(data.join("System.json"), r#"{"gameTitle":"G","switches":["","MALE_CLASS","FEMALE_CLASS"]}"#).unwrap();
        std::fs::write(data.join("Actors.json"), r#"[null,{"id":1,"name":"Levi","nickname":"","profile":"","note":""},{"id":2,"name":"Marina","nickname":"","profile":"","note":""}]"#).unwrap();
        let cmd = |code: i64, p: &str| format!(r#"{{"code":{code},"indent":0,"parameters":[{p}]}}"#);
        for m in 1..=60 {
            let mut events = Vec::new();
            for e in 1..=60 {
                let mut list = Vec::new();
                for l in 0..28 {
                    list.push(cmd(101, r#""",0,0,2,"Anna""#));
                    list.push(cmd(401, &format!(r#""Line {m} {e} {l}: some words to translate here, and a few more words""#)));
                }
                list.push(cmd(0, ""));
                events.push(format!(r#"{{"id":{e},"name":"EV{e}","x":1,"y":1,"pages":[{{"conditions":{{}},"list":[{}],"trigger":0}}]}}"#, list.join(",")));
            }
            std::fs::write(data.join(format!("Map{m:03}.json")), format!(r#"{{"displayName":"M{m}","events":[null,{}]}}"#, events.join(","))).unwrap();
        }
        let t = Instant::now();
        let mut s = AppState::default();
        s.open_game(&data).unwrap();
        let total: usize = (0..s.file_names().len()).map(|f| s.row_count(f)).sum();
        println!("відкрито: {total} рядків за {:.2} с", t.elapsed().as_secs_f32());
        let t = Instant::now();
        let n = s.game_files().len();
        println!("game_files() ({n} файлів): {:.3} с на ОДИН виклик", t.elapsed().as_secs_f32());
        let t = Instant::now();
        let g = s.gender_switches();
        println!("gender_switches() = {g:?}: {:.4} с на ОДИН виклик", t.elapsed().as_secs_f32());
        let t = Instant::now();
        for _ in 0..100 {
            let _ = (s.actors(), s.play_hero(), s.gender_switches(), s.hero_gender(1));
        }
        println!("100 «кадрів» списку героїв (actors + play_hero + gender_switches): {:.3} с", t.elapsed().as_secs_f32());
        let t = Instant::now();
        let _ = s.build_preview_bg(&s.build_defaults());
        println!("build_preview_bg, перший виклик (запуск потоку): {:.4} с", t.elapsed().as_secs_f32());
        // переклади в 6000 рядках: збірка (QA, перенесення рядків) працює саме з перекладеними
        let t = Instant::now();
        for f in 0..s.file_names().len().min(8) {
            for r in 0..s.row_count(f).min(750) {
                if !s.source_of(f, r).is_empty() {
                    s.edit(f, r, "Якийсь переклад тексту, ще кілька слів для довжини");
                }
            }
        }
        println!("переклади в рядках внесено за {:.2} с", t.elapsed().as_secs_f32());
        let t = Instant::now();
        let r = s.build_preview(&s.build_defaults());
        println!("build_preview (перший виклик, на потоці інтерфейсу) = {r:?}: {:.2} с", t.elapsed().as_secs_f32());
        let t = Instant::now();
        let _ = s.build_preview(&s.build_defaults());
        println!("build_preview (повторний, з кешу): {:.4} с", t.elapsed().as_secs_f32());
        // обличчя героя на тлі відкритої мапи: кожен кадр pics_of по черзі для героя й для поточного рядка
        let fa = s.file_names().iter().position(|n| n == "Actors.json").unwrap();
        let fm = s.file_names().iter().position(|n| n == "Map001.json").unwrap();
        let (ra, _) = s.actor_row(1).unwrap();
        let _ = ra;
        let t = Instant::now();
        for _ in 0..3 {
            let (fi, ri) = s.actor_row(1).unwrap();
            let _ = s.pics_of(fi, ri);
            let _ = s.pics_of(fm, 1);
        }
        println!("3 «кадри» pics_of (герой + поточний рядок мапи): {:.2} с", t.elapsed().as_secs_f32());
        let _ = fa;
        let _ = std::fs::remove_dir_all(&base);
    }

    /// Показ «як у грі»: повідомлення виводиться розбитим так, як його розіб'є перенос для гри; коротке чи не повідомлення лишається як є.
    #[test]
    fn a_message_is_shown_as_the_wrap_will_break_it() {
        let base = std::env::temp_dir().join(format!("transly-app-wrapview-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let data = game(&base);
        let cmd = |code: i64, p: &str| format!(r#"{{"code":{code},"indent":0,"parameters":[{p}]}}"#);
        let list = [cmd(101, r#""",0,0,2,"Анна""#), cmd(401, r#""A long line of words to translate here""#), cmd(0, "")].join(",");
        std::fs::write(data.join("Map001.json"), format!(r#"{{"displayName":"T","events":[null,{{"id":1,"name":"EV1","x":1,"y":1,"pages":[{{"conditions":{{}},"list":[{list}],"trigger":0}}]}}]}}"#)).unwrap();
        let mut s = AppState::default();
        s.open_game(&data).unwrap();
        let f = s.file_names().iter().position(|n| n == "Map001.json").unwrap();
        let dialogue = (0..s.row_count(f)).find(|r| s.source_of(f, *r).starts_with("A long")).unwrap();
        let name = (0..s.row_count(f)).find(|r| s.kind_label(f, *r) != "діалог").unwrap();
        let long = "Слово ".repeat(40);
        assert!(s.wrap_view_text(f, dialogue, "Привіт").is_none(), "коротке не міняється");
        assert!(s.wrap_view_text(f, dialogue, "   ").is_none(), "порожнє не міняється");
        let shown = s.wrap_view_text(f, dialogue, long.trim()).expect("довге розбито на рядки");
        assert!(shown.contains('\n') && shown.lines().all(|l| l.chars().count() <= 60), "{shown}");
        assert_eq!(transly_core::wrap::unwrap(&shown), long.trim(), "текст не загубився");
        assert!(s.wrap_view_text(f, name, long.trim()).is_none(), "не повідомлення (назва) не розбивається");
        let _ = std::fs::remove_dir_all(&base);
    }

    /// Репліка після розповіді лишається на новому рядку й у перегляді «як у грі» (і в збірці): сірий текст не доточується до білого рядка.
    #[test]
    fn a_reply_stays_on_its_own_line_in_the_game_view() {
        let base = std::env::temp_dir().join(format!("transly-app-speechbreak-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let data = game(&base);
        let cmd = |code: i64, p: &str| format!(r#"{{"code":{code},"indent":0,"parameters":[{p}]}}"#);
        let list = [
            cmd(101, r#""",0,0,2,"""#),
            cmd(401, r#""You hear voices from the beheaded wizard...""#),
            cmd(401, r#""\\c[7]\"See. This is what you get for not listening me. You deserve""#),
            cmd(401, r#""every bit of what is coming, you MAGGOT!\"\\c[0]""#),
            cmd(0, ""),
        ]
        .join(",");
        std::fs::write(data.join("Map001.json"), format!(r#"{{"displayName":"T","events":[null,{{"id":1,"name":"EV1","x":1,"y":1,"pages":[{{"conditions":{{}},"list":[{list}],"trigger":0}}]}}]}}"#)).unwrap();
        let mut s = AppState::default();
        s.open_game(&data).unwrap();
        let f = s.file_names().iter().position(|n| n == "Map001.json").unwrap();
        let r = (0..s.row_count(f)).find(|r| s.source_of(f, *r).starts_with("You hear")).unwrap();
        let tr = "У вашій свідомості лунає голос відтятої голови чародія...\n\\c[7]«Бачиш. От собі й маєш за непослух. Ти заслуговуєш на це, СЛИМАЧЕ!»\\c[0]";
        let shown = s.wrap_view_text(f, r, tr).unwrap_or_else(|| tr.to_string());
        let first = shown.lines().next().unwrap();
        assert!(!first.contains('«') && !first.contains("\\c[7]"), "репліку доточено до білого рядка: {shown}");
        assert!(shown.lines().any(|l| l.starts_with("\\c[7]«")), "{shown}");
        // у перекладі все в одному рядку, а в оригіналі два абзаци: розрив береться з оригіналу
        let flat = "У вашій свідомості лунає голос відтятої голови чародія... \\c[7]«Бачиш. От собі й маєш за непослух. Ти заслуговуєш на це, СЛИМАЧЕ!»\\c[0]";
        let shown = s.wrap_view_text(f, r, flat).expect("розрив додано з оригіналу");
        assert!(!shown.lines().next().unwrap().contains('«'), "два абзаци: {shown}");
        assert!(shown.lines().any(|l| l.starts_with("\\c[7]«")), "{shown}");
        let _ = std::fs::remove_dir_all(&base);
    }

    /// Вимірювання режиму «Сцена» на великому файлі: `cargo test -p transly-app --release scene_probe -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn scene_probe() {
        use std::time::Instant;
        let base = std::env::temp_dir().join(format!("transly-app-sceneprobe-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let data = base.join("MyGame").join("data");
        std::fs::create_dir_all(&data).unwrap();
        std::fs::write(data.join("System.json"), r#"{"gameTitle":"G"}"#).unwrap();
        let cmd = |code: i64, p: &str| format!(r#"{{"code":{code},"indent":0,"parameters":[{p}]}}"#);
        for (name, events, lines) in [("Map001", 400usize, 60usize), ("Map002", 12, 40)] {
            let mut evs = Vec::new();
            for e in 1..=events {
                let mut list = Vec::new();
                for l in 0..lines {
                    list.push(cmd(101, r#""",0,0,2,"Anna""#));
                    list.push(cmd(401, &format!(r#""Line {e} {l}: some words to translate here, and a few more""#)));
                    if l % 7 == 0 {
                        list.push(cmd(102, r#"["Yes","No"],1,0,2,0"#));
                        list.push(r#"{"code":402,"indent":0,"parameters":[0,"Yes"]}"#.to_string());
                        list.push(cmd(401, &format!(r#""Answer {e} {l}""#)));
                        list.push(r#"{"code":404,"indent":0,"parameters":[]}"#.to_string());
                    }
                }
                list.push(cmd(0, ""));
                evs.push(format!(r#"{{"id":{e},"name":"EV{e}","x":1,"y":1,"pages":[{{"conditions":{{}},"list":[{}],"trigger":0}}]}}"#, list.join(",")));
            }
            std::fs::write(data.join(format!("{name}.json")), format!(r#"{{"displayName":"M","events":[null,{}]}}"#, evs.join(","))).unwrap();
        }
        let t = Instant::now();
        let mut s = AppState::default();
        s.open_game(&data).unwrap();
        println!("відкрито за {:.2} с", t.elapsed().as_secs_f32());
        let f = s.file_names().iter().position(|n| n == "Map001.json").unwrap();
        let n = s.row_count(f);
        println!("Map001: {n} рядків");
        let t = Instant::now();
        println!("has_scenes (перший, будує індекс) = {}: {:.3} с", s.has_scenes(f), t.elapsed().as_secs_f32());
        let t = Instant::now();
        for _ in 0..20 {
            let _ = s.has_scenes(f);
        }
        println!("has_scenes ×20 (кеш): {:.4} с", t.elapsed().as_secs_f32());
        let t = Instant::now();
        let list = s.scenes_list(f);
        println!("scenes_list: {} сцен, {:.3} с", list.len(), t.elapsed().as_secs_f32());
        let t = Instant::now();
        for _ in 0..5 {
            let _ = s.scenes_list(f);
        }
        println!("scenes_list ×5: {:.3} с (один кадр списку сцен)", t.elapsed().as_secs_f32());
        for r in [0usize, n / 2, n - 1] {
            let t = Instant::now();
            let v = s.scene_view(f, r);
            println!("scene_view(рядок {r}) перший: {} рядків сцени, {:.3} с", v.as_ref().map_or(0, |v| v.lines.len()), t.elapsed().as_secs_f32());
            let t = Instant::now();
            for _ in 0..10 {
                let _ = s.scene_view(f, r);
            }
            println!("scene_view ×10 (як 10 кадрів): {:.3} с → {:.1} мс на кадр", t.elapsed().as_secs_f32(), t.elapsed().as_secs_f32() * 100.0);
        }
        // перемикання між двома файлами скидає кеш індексу сцен
        let f2 = s.file_names().iter().position(|n| n == "Map002.json").unwrap();
        let t = Instant::now();
        for _ in 0..4 {
            let _ = s.has_scenes(f);
            let _ = s.has_scenes(f2);
        }
        println!("8 перемикань Map001↔Map002 (has_scenes): {:.3} с", t.elapsed().as_secs_f32());
        let _ = std::fs::remove_dir_all(&base);
    }

    /// Підрахунок для вікна збірки не зупиняє інтерфейс: спершу `None`, потім ті самі числа, що дає звичайний підрахунок.
    #[test]
    fn the_build_preview_is_counted_in_the_background() {
        let base = std::env::temp_dir().join(format!("transly-app-prevbg-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let data = game(&base);
        let mut s = AppState::default();
        s.open_game(&data).unwrap();
        s.edit(0, 0, "Герой");
        let c = s.build_defaults();
        let want = s.build_preview(&c).unwrap();
        s.rev += 1; // кеш старий: рахується заново
        let mut got = None;
        for _ in 0..1000 {
            if let Some(r) = s.build_preview_bg(&c) {
                got = Some(r);
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert_eq!(got.expect("порахувало").unwrap(), want);
        assert!(s.build_preview_bg(&c).is_some(), "тепер із кешу одразу");
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn speakers_are_named_and_shown() {
        let base = std::env::temp_dir().join(format!("transly-app-spk-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let data = base.join("MyGame").join("data");
        std::fs::create_dir_all(&data).unwrap();
        let cmd = |code: i64, p: &str| format!(r#"{{"code":{code},"indent":0,"parameters":[{p}]}}"#);
        let mut l: Vec<String> = Vec::new();
        for t in ["One", "Two", "Three"] {
            l.push(cmd(101, r#""Face1",2,0,2"#));
            l.push(cmd(401, &format!("\"{t}\"")));
        }
        l.push(cmd(0, ""));
        std::fs::write(data.join("Map001.json"), format!(r#"{{"displayName":"T","events":[null,{{"id":1,"name":"EV1","x":1,"y":1,"pages":[{{"conditions":{{}},"list":[{}],"trigger":0}}]}}]}}"#, l.join(","))).unwrap();
        let mut s = AppState::default();
        s.open_game(&data).unwrap();
        let f = s.file_names().iter().position(|n| n == "Map001.json").unwrap();
        let one = (0..s.row_count(f)).find(|r| s.source_of(f, *r) == "One").unwrap();
        assert_eq!(s.speaker_of_row(f, one), "");
        let cands = s.speaker_candidates();
        let face = cands.iter().find(|c| c.0.key.starts_with("face:")).unwrap_or_else(|| panic!("обличчя в кандидатах: {:?}", cands.iter().map(|c| c.0.key.clone()).collect::<Vec<_>>()));
        assert_eq!(face.0.count, 3);
        let key = face.0.key.clone();
        assert!(s.set_speakers(&[(key.clone(), "Анна".into())]).ends_with(": 1"));
        assert_eq!(s.speaker_of_row(f, one), "Анна");
        assert!(s.set_speakers(&[(key.clone(), "Анна".into())]).ends_with(": 0"), "без змін");
        s.set_speakers(&[(key.clone(), String::new())]);
        assert_eq!(s.speaker_of_row(f, one), "");
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn a_reference_language_is_aligned_and_shown() {
        let base = std::env::temp_dir().join(format!("transly-app-ref-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let en = game(&base);
        let ru = base.join("Ru").join("data");
        std::fs::create_dir_all(&ru).unwrap();
        std::fs::write(ru.join("Actors.json"), r#"[null,{"id":1,"name":"Герой","nickname":"","profile":"Храбрый","note":""}]"#).unwrap();
        let mut s = AppState::default();
        s.open_game(&en).unwrap();
        assert!(s.import_reference(&ru, "").is_err());
        let msg = s.import_reference(&ru, "RU").unwrap();
        assert!(msg.contains("«ru»"), "{msg}");
        let hero = (0..s.row_count(0)).find(|r| s.source_of(0, *r) == "Hero").unwrap();
        assert_eq!(s.references_of(0, hero), vec![("ru".to_string(), "Герой".to_string())]);
        s.save_project().unwrap();
        let mut s2 = AppState::default();
        s2.open_game(&en).unwrap();
        assert_eq!(s2.references_of(0, hero).len(), 1, "довідка переживає перезапуск");
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn groups_collect_rows_and_filter_the_list() {
        let base = std::env::temp_dir().join(format!("transly-app-groups-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let data = game(&base);
        let mut s = AppState::default();
        s.open_game(&data).unwrap();
        assert_eq!(s.create_group("Головні"), "Група «Головні»");
        assert_eq!(s.create_group("  "), "Назва групи порожня");
        let id = s.groups_view()[0].id.clone();
        assert_eq!(s.place_in_group(0, 0, 0, Some(&id)), 1);
        let g = &s.groups_view()[0];
        assert_eq!((g.rows, g.translated), (1, 0));
        s.group_filter = Some(id.clone());
        assert_eq!(s.visible_len(0), 1, "у списку лише рядки групи");
        s.group_filter = None;
        assert_eq!(s.visible_len(0), s.row_count(0));
        assert_eq!(s.place_in_group(0, 0, 0, None), 1, "рядок виходить із групи");
        assert_eq!(s.groups_view()[0].rows, 0);
        assert!(s.auto_groups(false) == 0, "без сцен автогруп за сценами нема");
        s.delete_group(&id);
        assert!(s.groups_view().is_empty());
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn branches_switch_and_merge() {
        let base = std::env::temp_dir().join(format!("transly-app-branch-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let data = game(&base);
        let mut s = AppState::default();
        s.open_game(&data).unwrap();
        s.edit(0, 0, "Основа");
        assert_eq!(s.current_branch(), "main");
        s.create_branch("варіант").unwrap();
        assert_eq!(s.current_branch(), "варіант");
        s.edit(0, 1, "Тільки тут");
        assert!(s.create_branch("варіант").is_err());
        s.switch_branch("main").unwrap();
        assert_eq!(s.target_of(0, 1), "");
        s.rename_branch("варіант", "стиль").unwrap();
        s.rename_branch("стиль", "варіант").unwrap();
        let msg = s.merge_branch("варіант").unwrap();
        assert!(msg.starts_with("Злито рядків: 1"), "{msg}");
        assert_eq!(s.target_of(0, 1), "Тільки тут");
        assert!(!s.undo_last().is_empty());
        assert_eq!(s.target_of(0, 1), "");
        assert!(s.delete_branch("main").is_err());
        s.delete_branch("варіант").unwrap();
        assert_eq!(s.branches_view().len(), 1);
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn identical_sources_are_filled_from_the_reference() {
        let base = std::env::temp_dir().join(format!("transly-app-links-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let data = base.join("MyGame").join("data");
        std::fs::create_dir_all(&data).unwrap();
        let cmd = |code: i64, p: &str| format!(r#"{{"code":{code},"indent":0,"parameters":[{p}]}}"#);
        let page = |t: &str| format!(r#"{{"conditions":{{}},"list":[{},{},{}],"trigger":0}}"#, cmd(101, r#""",0,0,2"#), cmd(401, &format!("\"{t}\"")), cmd(0, ""));
        let ev = |id: i64| format!(r#"{{"id":{id},"name":"EV{id}","x":1,"y":1,"pages":[{}]}}"#, page("Welcome to the village, traveler"));
        std::fs::write(data.join("Map001.json"), format!(r#"{{"displayName":"T","events":[null,{},{},{}]}}"#, ev(1), ev(2), ev(3))).unwrap();
        let mut s = AppState::default();
        s.open_game(&data).unwrap();
        let f = s.file_names().iter().position(|n| n == "Map001.json").unwrap();
        let rows: Vec<usize> = (0..s.row_count(f)).filter(|r| s.source_of(f, *r) == "Welcome to the village, traveler").collect();
        assert_eq!(rows.len(), 3);
        let mut v = s.settings_view().unwrap();
        v.link_mode = "off".into();
        s.apply_settings(&v);
        assert_eq!(s.link_info(f, rows[0]), Some((2, 0, 0, 0)), "еталона ще нема");
        s.edit(f, rows[0], "Ласкаво просимо, мандрівнику");
        s.submit(f, rows[0], "Ласкаво просимо, мандрівнику").unwrap();
        assert_eq!(s.link_info(f, rows[0]), Some((2, 2, 0, 0)));
        assert_eq!(s.apply_links(f, rows[0], false), 2);
        assert_eq!(s.target_of(f, rows[2]), "Ласкаво просимо, мандрівнику");
        assert_eq!(s.apply_links(f, rows[0], false), 0, "повторно нічого");
        assert!(!s.undo_last().is_empty());
        assert_eq!(s.target_of(f, rows[2]), "");
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn qa_rules_levels_and_fix() {
        let base = std::env::temp_dir().join(format!("transly-app-qarules-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let data = game(&base);
        let mut s = AppState::default();
        s.open_game(&data).unwrap();
        let v = s.qa_rules_view(0);
        assert_eq!(v.len(), transly_core::qarules::all_rules().count());
        let (id, def) = (v[0].0.clone(), v[0].3.clone());
        s.set_rule_level(&id, "off");
        assert_eq!(s.qa_rules_view(0)[0].3, "off");
        s.set_rule_level(&id, &def);
        assert_eq!(s.qa_rules_view(0)[0].3, def);
        assert_eq!(s.fix_qa_rule(&id), 0, "нічого виправляти");
        let _ = std::fs::remove_dir_all(&base);
    }

    /// Коли відомі ширини літер шрифту гри, рядок міряється в пікселях вікна (780 без портрета), а не в символах.
    #[test]
    fn the_wrap_counts_pixels_when_the_glyph_widths_are_known() {
        let base = std::env::temp_dir().join(format!("transly-app-wrappx-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let data = game(&base);
        let mut s = AppState::default();
        s.open_game(&data).unwrap();
        let text = "слово ".repeat(40);
        let by_chars = s.wrap_preview(text.trim(), false).1;
        // кожна літера й пробіл по 10 px: у вікно 816 − 36 = 780 вміщається 78 знаків
        s.set_glyphs((None, 28, true, 0), std::sync::Arc::new(transly_core::wrap::GlyphWidths::new(28.0, Default::default(), 10.0)));
        let (t, by_px) = s.wrap_preview(text.trim(), false);
        assert!(by_px < by_chars, "у пікселях рядків менше: {by_px} проти {by_chars}");
        assert!(t.split('\n').all(|l| l.chars().count() <= 78), "{t}");
        // з портретом вікно вужче на 168 px (≈ 17 знаків)
        let with_face = s.wrap_preview(text.trim(), true).0;
        assert!(with_face.split('\n').all(|l| l.chars().count() <= 61), "{with_face}");
        // вибір «у символах» у проєкті повертає старий облік
        let mut w = s.wrap_settings();
        w.unit = transly_core::wrapconfig::WrapUnit::Chars;
        s.set_wrap_settings(&w);
        assert_eq!(s.wrap_preview(text.trim(), false).1, by_chars);
        let _ = std::fs::remove_dir_all(&base);
    }

    /// Без явного вибору в проєкті слова переносяться по складах («пі-дверта-ється»), а рядок міряється в пікселях.
    #[test]
    fn words_are_hyphenated_by_default_when_the_project_does_not_choose() {
        let base = std::env::temp_dir().join(format!("transly-app-hyph-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let data = game(&base);
        let mut s = AppState::default();
        s.open_game(&data).unwrap();
        let w = s.wrap_settings();
        assert_eq!(w.hyphen, transly_core::wrapconfig::HyphenMode::Fill);
        assert_eq!(w.unit, transly_core::wrapconfig::WrapUnit::Px);
        // 10 px на літеру: вікно 780 px = 78 знаків; слово, що не влізло, розривається дефісом
        s.set_glyphs((None, 28, true, 0), std::sync::Arc::new(transly_core::wrap::GlyphWidths::new(28.0, Default::default(), 10.0)));
        let text = format!("{} підвертається раз у житті", "слово ".repeat(11).trim_end());
        let (out, _) = s.wrap_preview(&text, false);
        assert!(out.lines().next().unwrap().ends_with('-'), "{out}");
        // явний вибір «не переносити» повагано
        let mut w = s.wrap_settings();
        w.hyphen = transly_core::wrapconfig::HyphenMode::Off;
        s.set_wrap_settings(&w);
        assert!(!s.wrap_preview(&text, false).0.contains('-'));
        let _ = std::fs::remove_dir_all(&base);
    }

    /// Розмір шрифту й ширина вікна беруться з `System.json` гри, поки перекладач не задав свої.
    #[test]
    fn the_window_and_the_font_come_from_the_game_unless_the_translator_sets_them() {
        let base = std::env::temp_dir().join(format!("transly-app-gamepx-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let data = game(&base);
        std::fs::write(data.join("System.json"), r#"{"gameTitle":"G","advanced":{"screenWidth":960,"screenHeight":540,"fontSize":26}}"#).unwrap();
        let mut s = AppState::default();
        s.open_game(&data).unwrap();
        let px = s.wrap_settings().px;
        assert_eq!((px.width, px.font), (960, 26));
        let mut w = s.wrap_settings();
        w.px = transly_core::wrapconfig::Px { width: 816, font: 28 };
        s.set_wrap_settings(&w);
        let px = s.wrap_settings().px;
        assert_eq!((px.width, px.font), (816, 28), "явний вибір перекладача сильніший");
        let _ = std::fs::remove_dir_all(&base);
    }

    /// Шрифти з теки `fonts/` гри: головний із `gamefont.css`, решта (крім стандартного `mplus-…` — він в кінці) для літер, яких нема в головному.
    #[test]
    fn the_game_fonts_folder_gives_the_fallback_fonts_and_the_translator_can_pick_one() {
        let base = std::env::temp_dir().join(format!("transly-app-fonts-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let data = game(&base);
        let root = data.parent().unwrap().to_path_buf();
        let fonts = root.join("www").join("fonts");
        std::fs::create_dir_all(&fonts).unwrap();
        std::fs::write(fonts.join("gamefont.css"), "@font-face { font-family: GameFont; src: url(\"Cardo-Regular.ttf\"); }").unwrap();
        for n in ["Cardo-Regular.ttf", "CrimsonText-Regular.ttf", "mplus-1m-regular.ttf", "readme.txt"] {
            std::fs::write(fonts.join(n), n.as_bytes()).unwrap();
        }
        let mut s = AppState::default();
        s.open_game(&root).unwrap();
        let names: Vec<String> = s.game_font_files().into_iter().map(|(n, _)| n).collect();
        assert_eq!(names, ["CrimsonText-Regular.ttf", "mplus-1m-regular.ttf"], "головний шрифт і не-шрифти пропущено, стандартний в кінці");
        let (main, extras, system_first) = s.game_font_stack();
        assert_eq!((main.as_deref(), extras.len(), system_first), (Some(&b"Cardo-Regular.ttf"[..]), 2, true), "без вибору першим системний шрифт із засічками");
        // вибір файла ставить його першим, перед системним
        s.set_fallback_font_choice(Some("mplus-1m-regular.ttf".into()));
        let (_, extras, system_first) = s.game_font_stack();
        assert_eq!((extras[0].0.as_str(), system_first), ("mplus-1m-regular.ttf", false));
        s.set_fallback_font_choice(None);
        assert_eq!(s.fallback_font_choice(), None);
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn wrap_settings_roundtrip_and_preview() {
        let base = std::env::temp_dir().join(format!("transly-app-wrap-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let data = game(&base);
        let mut s = AppState::default();
        s.open_game(&data).unwrap();
        let mut w = s.wrap_settings();
        assert_eq!(w.mode, transly_core::wrapconfig::WrapMode::Build);
        w.max_lines = 3;
        s.set_wrap_settings(&w);
        assert_eq!(s.wrap_settings().max_lines, 3);
        let (t, n) = s.wrap_preview("слово слово слово слово слово слово слово слово слово слово слово слово слово слово слово", false);
        assert!(n >= 2, "довгий текст переноситься: {t}");
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn branch_conflicts_follow_the_pick() {
        let base = std::env::temp_dir().join(format!("transly-app-conflict-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let data = game(&base);
        let mut s = AppState::default();
        s.open_game(&data).unwrap();
        s.edit(0, 0, "Старий");
        s.create_branch("b").unwrap();
        s.edit(0, 0, "Їхній");
        s.switch_branch("main").unwrap();
        s.edit(0, 0, "Мій");
        let rows = s.branch_diff("b").unwrap();
        assert!(rows.iter().any(|r| r.kind == transly_core::branches::DiffKind::Conflict), "{rows:?}");
        s.merge_branch_with("b", &|_| None).unwrap();
        assert_eq!(s.target_of(0, 0), "Мій", "без вибору лишається мій");
        s.merge_branch_with("b", &|_| Some(transly_core::branches::Decision::Theirs)).unwrap();
        assert_eq!(s.target_of(0, 0), "Їхній");
        let _ = std::fs::remove_dir_all(&base);
    }

    /// Проєкт, назва якого відрізняється від назви теки гри (імпорт зі старої програми, перейменування), пишеться туди ж, звідки відкривається:
    /// інакше після перезапуску зміни «зникали» (писались в один файл, читались з іншого).
    #[test]
    fn a_project_with_another_name_is_saved_where_it_is_opened_from() {
        let base = std::env::temp_dir().join(format!("transly-app-othername-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let data = game(&base);
        let mut s = AppState::default();
        s.open_game(&data).unwrap();
        s.project.as_mut().unwrap().name = "Зовсім інша назва".into();
        s.edit(0, 0, "Переклад");
        s.save_project().unwrap();
        let mut s2 = AppState::default();
        s2.open_game(&data).unwrap();
        assert_eq!(s2.target_of(0, 0), "Переклад", "зміни не загубилися після перезапуску");
        // і проєкт, збережений раніше під своєю назвою (стара поведінка), теж підхоплюється: береться новіший файл
        let other = project_path(&data, "Зовсім інша назва");
        let folder = project_path(&data, &name_from_folder(&data.to_string_lossy()));
        std::fs::copy(&folder, &other).unwrap();
        std::fs::remove_file(&folder).unwrap();
        let mut s3 = AppState::default();
        s3.open_game(&data).unwrap();
        assert_eq!(s3.target_of(0, 0), "Переклад", "проєкт під старою назвою знайдено за назвою теки гри");
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn an_unreadable_project_is_kept_not_overwritten() {
        let base = std::env::temp_dir().join(format!("transly-app-unreadable-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let data = game(&base);
        let mut s = AppState::default();
        s.open_game(&data).unwrap();
        s.edit(0, 0, "Переклад");
        s.save_project().unwrap();
        let path = project_path(&data, &name_from_folder(&data.to_string_lossy()));
        std::fs::write(&path, "{ це не json").unwrap();
        let mut s2 = AppState::default();
        s2.open_game(&data).unwrap();
        assert!(s2.last_note.contains("не вдалося прочитати"), "{}", s2.last_note);
        let kept = std::fs::read_dir(path.parent().unwrap()).unwrap().filter_map(|e| e.ok()).any(|e| e.file_name().to_string_lossy().contains("unreadable-") && std::fs::read_to_string(e.path()).is_ok_and(|t| t == "{ це не json"));
        assert!(kept, "копію нечитного файлу збережено");
        let _ = std::fs::remove_dir_all(&base);
    }

    fn rss_mb() -> f64 {
        let out = std::process::Command::new("powershell").args(["-NoProfile", "-Command", &format!("(Get-Process -Id {}).WorkingSet64", std::process::id())]).output().unwrap();
        String::from_utf8_lossy(&out.stdout).trim().parse::<f64>().unwrap_or(0.0) / 1048576.0
    }

    /// Виміряти пам'ять на великому проєкті: `cargo test -p transly-app --release memory_on_a_big_project -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn memory_on_a_big_project() {
        let base = std::env::temp_dir().join(format!("transly-app-big-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let data = base.join("MyGame").join("data");
        std::fs::create_dir_all(&data).unwrap();
        let cmd = |code: i64, p: &str| format!(r#"{{"code":{code},"indent":0,"parameters":[{p}]}}"#);
        for m in 1..=30 {
            let mut events = String::from("null");
            for e in 1..=120 {
                let mut l: Vec<String> = Vec::new();
                for i in 0..30 {
                    l.push(cmd(101, r#""Face",0,0,2,"Speaker""#));
                    l.push(cmd(401, &format!("\"Line number {i} of event {e} in map {m}: the traveler walked into the old village and met a friend.\"")));
                }
                l.push(cmd(0, ""));
                events += &format!(r#",{{"id":{e},"name":"EV{e}","x":1,"y":1,"pages":[{{"conditions":{{}},"list":[{}],"trigger":0}}]}}"#, l.join(","));
            }
            std::fs::write(data.join(format!("Map{m:03}.json")), format!(r#"{{"displayName":"Map {m}","events":[{events}]}}"#)).unwrap();
        }
        println!("до відкриття: {:.0} МБ", rss_mb());
        let mut s = AppState::default();
        s.open_game(&data).unwrap();
        let rows: usize = (0..s.file_names().len()).map(|f| s.row_count(f)).sum();
        println!("рядків {rows}; після відкриття: {:.0} МБ", rss_mb());
        for f in 0..s.file_names().len() {
            let _ = s.visible_len(f);
            let _ = s.progress();
        }
        println!("після таблиць: {:.0} МБ", rss_mb());
        s.save_project().unwrap();
        println!("після збереження: {:.0} МБ", rss_mb());
        let _ = std::fs::remove_dir_all(&base);
    }

    /// Збірка в гру іде у фоні: виклик повертається одразу, друга збірка поки перша йде відхиляється, а коли вона скінчилась — файли в грі й підсумок у повідомленні.
    #[test]
    fn the_build_runs_in_the_background_and_lands_in_the_game_files() {
        let base = std::env::temp_dir().join(format!("transly-app-bgbuild-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let data = game(&base);
        let mut s = AppState::default();
        s.open_game(&data).unwrap();
        s.submit(0, 0, "Герой").unwrap();
        assert!(!s.building());
        assert!(s.start_build(s.build_defaults(), AfterBuild::Nothing).unwrap().contains("Збираю"));
        assert!(s.building());
        assert!(s.start_build(s.build_defaults(), AfterBuild::Nothing).unwrap_err().contains("вже триває"));
        let msg = loop {
            if let Some(m) = s.poll_build() {
                break m;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        };
        assert!(msg.contains("записано 1 файлів") && msg.contains("рядків у грі 1"), "{msg}");
        assert!(!s.building());
        assert!(std::fs::read_to_string(data.join("Actors.json")).unwrap().contains("Герой"));
        assert!(s.last_build().is_some(), "час останньої збірки записано");
        let _ = std::fs::remove_dir_all(&base);
    }

    /// Гру оновили, а резервна копія оригіналу лишилась старою (запису про нашу збірку нема): новий текст, якого наш переклад не торкався, береться з файлу гри,
    /// а переклад, який збірка вже записала, і далі пояснює різницю, тож оригіналом лишається копія.
    #[test]
    fn a_game_update_beats_a_stale_backup_but_our_own_build_does_not() {
        let base = std::env::temp_dir().join(format!("transly-app-stale-backup-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let data = base.join("MyGame").join("data");
        std::fs::create_dir_all(&data).unwrap();
        let items = |desc: &str| serde_json::json!([null, {"id": 1, "name": "Film reel", "description": desc, "iconIndex": 0, "note": ""}, {"id": 2, "name": "Key", "description": "Opens a door.", "iconIndex": 0, "note": ""}]).to_string();
        let v1 = "A regular 8mm film reel.\nThe label has writing.";
        std::fs::write(data.join("Items.json"), items(v1)).unwrap();
        let mut s = AppState::default();
        s.open_game(&data).unwrap();
        let key_row = (0..s.row_count(0)).find(|r| s.source_of(0, *r) == "Key").unwrap();
        s.submit(0, key_row, "Ключ").unwrap();
        s.build_with(&s.build_defaults()).unwrap();
        s.save_project().unwrap();
        // перша перевірка: наша власна збірка в файлі гри, копія оригіналу поруч: оригіналом лишається копія (ключ не став «Ключ»)
        let mut s2 = AppState::default();
        s2.open_game(&data).unwrap();
        let kr = (0..s2.row_count(0)).find(|r| s2.target_of(0, *r) == "Ключ").expect("переклад на місці");
        assert_eq!(s2.source_of(0, kr), "Key", "наша збірка не стає оригіналом");
        // гру оновили: у файлі інший опис (третій рядок), а запис про нашу збірку загубився (стара програма чи ручне копіювання)
        let v2 = "A regular 8mm film reel.\nThe label has writing.\n\"What does fast exposure look like?\"";
        std::fs::write(data.join("Items.json"), items(v2)).unwrap();
        let written = data.with_file_name("data.transly-written");
        let _ = std::fs::remove_file(&written);
        let mut s3 = AppState::default();
        s3.open_game(&data).unwrap();
        let desc = (0..s3.row_count(0)).map(|r| s3.source_of(0, r)).find(|t| t.starts_with("A regular")).expect("рядок опису");
        assert!(desc.ends_with("look like?\""), "новий опис із файлу гри: {desc}");
        let _ = std::fs::remove_dir_all(&base);
    }

    /// Гра, де опис предмета дописується з примітки (як «Fear & Hunger 2»): застосунок сам помічає це за кількома предметами, показує продовження окремим рядком,
    /// записує переклад назад у примітку, не чіпаючи теги, і дає це вимкнути.
    #[test]
    fn the_continuation_of_a_description_in_the_note_is_found_translated_and_written_back() {
        let base = std::env::temp_dir().join(format!("transly-app-notedesc-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let data = base.join("MyGame").join("data");
        std::fs::create_dir_all(&data).unwrap();
        let tale = "The first chapter of an old fairytale used to scare children from\nwandering off on their own. This particular copy seems faithful to the";
        let items = serde_json::json!([null,
            {"id": 1, "description": tale, "name": "Tale 1", "note": "\noriginal, unlike the modern watered down versions of the story.\n\n\n<Picture: icon_blank_book>"},
            {"id": 2, "description": tale, "name": "Tale 2", "note": "\noriginal, unlike the modern watered down versions of the story.\n\n\n<Picture: icon_blank_book>"},
            {"id": 3, "description": "A regular 8mm film reel. The label has writing: \"Slow Exposure/ \nSubject 17\". Someone has written the following on top of the label:", "name": "Film reel", "note": "\n\"What does fast exposure look like?\"\n\n\n\n<Picture: icon_film_reel>\n<Menu Category: Items>"}
        ]);
        std::fs::write(data.join("Items.json"), items.to_string()).unwrap();
        let mut s = AppState::default();
        s.open_game(&data).unwrap();
        assert!(s.note_descriptions_on(), "гра з описами в примітках розпізнана");
        assert!(s.last_note.contains("продовження описів"), "{}", s.last_note);
        let r = (0..s.row_count(0)).find(|r| s.source_of(0, *r) == "\"What does fast exposure look like?\"").expect("третій рядок опису є серед рядків");
        s.submit(0, r, "«Що таке швидка експозиція?»").unwrap();
        s.build_with(&s.build_defaults()).unwrap();
        let built: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(data.join("Items.json")).unwrap()).unwrap();
        assert_eq!(built[3]["note"], "\n«Що таке швидка експозиція?»\n\n\n\n<Picture: icon_film_reel>\n<Menu Category: Items>");
        assert_eq!(built[3]["description"], items[3]["description"], "опис не змінено");
        // вимкнути: рядків «продовження опису» не лишається в таблиці, переклад у проєкті зберігається
        s.set_note_descriptions(false);
        assert!(!s.note_descriptions_on());
        assert!((0..s.row_count(0)).all(|r| s.source_of(0, r) != "\"What does fast exposure look like?\""));
        let _ = std::fs::remove_dir_all(&base);
    }

    /// Вимір: скільки триває збірка в гру на великому проєкті (кнопка «Запустити» робить її у потоці інтерфейсу).
    /// `cargo test -p transly-app --release build_time_on_a_big_project -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn build_time_on_a_big_project() {
        let base = std::env::temp_dir().join(format!("transly-app-bigbuild-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let data = base.join("MyGame").join("data");
        std::fs::create_dir_all(&data).unwrap();
        let cmd = |code: i64, p: &str| format!(r#"{{"code":{code},"indent":0,"parameters":[{p}]}}"#);
        for m in 1..=30 {
            let mut events = String::from("null");
            for e in 1..=120 {
                let mut l: Vec<String> = Vec::new();
                for i in 0..30 {
                    l.push(cmd(101, r#""Face",0,0,2,"Speaker""#));
                    l.push(cmd(401, &format!("\"Line number {i} of event {e} in map {m}: the traveler walked into the old village and met a friend.\"")));
                }
                l.push(cmd(0, ""));
                events += &format!(r#",{{"id":{e},"name":"EV{e}","x":1,"y":1,"pages":[{{"conditions":{{}},"list":[{}],"trigger":0}}]}}"#, l.join(","));
            }
            std::fs::write(data.join(format!("Map{m:03}.json")), format!(r#"{{"displayName":"Map {m}","events":[{events}]}}"#)).unwrap();
        }
        let mut s = AppState::default();
        s.open_game(&data).unwrap();
        for f in 0..s.file_names().len() {
            for r in (0..s.row_count(f)).step_by(3) {
                s.edit(f, r, "Рядок перекладу для перевірки швидкості збірки, мандрівник зайшов у старе село і зустрів друга.");
            }
        }
        let t = std::time::Instant::now();
        let c = s.build_defaults();
        let res = s.build_result(&c).map(|r| r.included);
        println!("збірка в пам'яті: {:?} (рядків {:?})", t.elapsed(), res);
        let t = std::time::Instant::now();
        let msg = s.build_with(&c).unwrap();
        println!("build_with повністю: {:?} — {msg}", t.elapsed());
        let _ = std::fs::remove_dir_all(&base);
    }

    /// Замок гри: інше вікно з тією самою грою дає попередження; наше власне й прострочений замок — ні.
    /// Власні коди плагінів гри підхоплюються при відкритті: QA відтоді не вважає їх загубленими чи невідомими.
    #[test]
    fn custom_codes_from_game_plugins_are_found_when_the_game_opens() {
        let base = std::env::temp_dir().join(format!("transly-gamecodes-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let data = base.join("MyGame").join("data");
        std::fs::create_dir_all(&data).unwrap();
        std::fs::create_dir_all(base.join("MyGame").join("js").join("plugins")).unwrap();
        std::fs::write(base.join("MyGame").join("js").join("plugins.js"), "var $plugins =\n[\n];\n").unwrap();
        std::fs::write(data.join("System.json"), r#"{"gameTitle":"G"}"#).unwrap();
        std::fs::write(data.join("Items.json"), r#"[null,{"id":1,"name":"A","description":"","note":"","price":1}]"#).unwrap();
        std::fs::write(base.join("MyGame").join("js").join("plugins").join("Fonts.js"), "Window_Base.prototype.convertEscapeCharacters = function(t){ t = t.replace(/\\\\FB/gi, 'x'); return t; };").unwrap();
        let mut st = AppState::default();
        st.open_game(&data).unwrap();
        assert!(st.game_codes.iter().any(|c| c.name == "FB" && c.plugin == "Fonts.js"), "знайдено: {:?}", st.game_codes);
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn a_game_open_in_another_window_is_noticed_through_a_lock_file() {
        let base = std::env::temp_dir().join(format!("transly-lock-{}", std::process::id()));
        std::fs::create_dir_all(&base).unwrap();
        let lock = base.join("open.lock");
        let (me, other, now) = (7u32, 9u32, 1_000_000i64);
        assert!(!lock_is_foreign(&lock, me, now), "замка нема");
        write_lock(&lock, other, now - 5_000);
        assert!(lock_is_foreign(&lock, me, now), "інший процес тримає свіжий замок");
        assert!(!lock_is_foreign(&lock, other, now), "свій замок не чужий");
        write_lock(&lock, other, now - LOCK_TTL_MS - 1);
        assert!(!lock_is_foreign(&lock, me, now), "прострочений замок (вікно закрито без зняття) не лякає");
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn link_modes_main_and_unlink() {
        let base = std::env::temp_dir().join(format!("transly-app-linkmodes-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let data = base.join("MyGame").join("data");
        std::fs::create_dir_all(&data).unwrap();
        let cmd = |code: i64, p: &str| format!(r#"{{"code":{code},"indent":0,"parameters":[{p}]}}"#);
        let page = |t: &str| format!(r#"{{"conditions":{{}},"list":[{},{},{}],"trigger":0}}"#, cmd(101, r#""",0,0,2"#), cmd(401, &format!("\"{t}\"")), cmd(0, ""));
        let ev = |id: i64| format!(r#"{{"id":{id},"name":"EV{id}","x":1,"y":1,"pages":[{}]}}"#, page("Welcome to the village, traveler"));
        std::fs::write(data.join("Map001.json"), format!(r#"{{"displayName":"T","events":[null,{},{},{}]}}"#, ev(1), ev(2), ev(3))).unwrap();
        let mut s = AppState::default();
        s.open_game(&data).unwrap();
        s.ask_links();
        let f = s.file_names().iter().position(|n| n == "Map001.json").unwrap();
        let rows: Vec<usize> = (0..s.row_count(f)).filter(|r| s.source_of(f, *r) == "Welcome to the village, traveler").collect();
        // режим «спитати»: після надсилання порожні двійники показуються примарами (чернеток не пишемо), від'єднаний рядок примари не має
        assert_eq!(s.link_mode(), transly_core::links::LinkMode::Ask);
        s.link_action(f, rows[2], 2);
        assert_eq!(s.link_flags(f, rows[2]), Some((false, true)));
        s.submit(f, rows[0], "Ласкаво просимо").unwrap();
        assert_eq!(s.target_of(f, rows[1]), "", "примара не записується в проєкт");
        let g = s.ghost_of(f, rows[1]).expect("примара для порожнього двійника");
        assert_eq!(g.text, "Ласкаво просимо");
        assert_eq!(g.label("Map001.json"), format!("як рядок {}", rows[0] + 1));
        assert!(s.ghost_of(f, rows[2]).is_none(), "від'єднаний рядок примари не має");
        assert!(s.ghost_of(f, rows[0]).is_none(), "рядок із перекладом примари не має");
        assert!(s.accept_ghost(f, rows[1]));
        assert_eq!(s.target_of(f, rows[1]), "Ласкаво просимо", "прийнята примара стала чернеткою");
        assert_eq!(s.row_view(f, rows[1]).2, RowStatus::Draft);
        assert_eq!(s.target_of(f, rows[2]), "", "від'єднаний рядок не чіпається");
        s.link_action(f, rows[2], 3);
        s.link_action(f, rows[1], 0);
        assert_eq!(s.link_flags(f, rows[1]), Some((true, false)));
        s.link_action(f, rows[1], 1);
        assert_eq!(s.link_flags(f, rows[1]), Some((false, false)));
        // режим «вимкнено»
        let mut v = s.settings_view().unwrap();
        v.link_mode = "off".into();
        s.apply_settings(&v);
        assert_eq!(s.link_mode(), transly_core::links::LinkMode::Off);
        s.submit(f, rows[2], "Інакше").unwrap();
        assert_eq!(s.target_of(f, rows[0]), "Ласкаво просимо");
        let _ = std::fs::remove_dir_all(&base);
    }

    /// Однаковий оригінал у різних файлах: переклад в одному файлі стає підказкою в іншому (чернетка, надісланий, вичитаний).
    #[test]
    fn a_translation_in_one_file_becomes_a_hint_in_another() {
        let base = std::env::temp_dir().join(format!("transly-app-crossfile-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let data = base.join("MyGame").join("data");
        std::fs::create_dir_all(&data).unwrap();
        let cmd = |code: i64, p: &str| format!(r#"{{"code":{code},"indent":0,"parameters":[{p}]}}"#);
        let page = |t: &str| format!(r#"{{"conditions":{{}},"list":[{},{},{}],"trigger":0}}"#, cmd(101, r#""",0,0,2"#), cmd(401, &format!("\"{t}\"")), cmd(0, ""));
        let map = |t: &str| format!(r#"{{"displayName":"T","events":[null,{{"id":1,"name":"EV1","x":1,"y":1,"pages":[{}]}}]}}"#, page(t));
        std::fs::write(data.join("Map001.json"), map("Welcome to the village, traveler")).unwrap();
        std::fs::write(data.join("Map002.json"), map("Welcome to the village, traveler")).unwrap();
        std::fs::write(data.join("Map003.json"), map("Welcome to the village, traveler!")).unwrap();
        let mut s = AppState::default();
        s.open_game(&data).unwrap();
        s.ask_links();
        let find = |s: &AppState, name: &str| {
            let f = s.file_names().iter().position(|n| n == name).unwrap();
            let r = (0..s.row_count(f)).find(|r| s.source_of(f, *r).starts_with("Welcome")).unwrap();
            (f, r)
        };
        let (f1, r1) = find(&s, "Map001.json");
        let (f2, r2) = find(&s, "Map002.json");
        let (f3, r3) = find(&s, "Map003.json");
        s.ghost_budget.set(200);
        // чернетка в першому файлі
        s.edit(f1, r1, "Ласкаво просимо до села, мандрівнику");
        let g2 = s.ghost_of(f2, r2);
        let g3 = s.ghost_of(f3, r3);
        assert_eq!(g2.map(|g| g.text), Some("Ласкаво просимо до села, мандрівнику".into()), "чернетка з іншого файлу стає підказкою");
        assert!(g3.is_some(), "майже однаковий рядок (з «!») теж отримує підказку з пам'яті");
        s.ghost_budget.set(200);
        // надісланий
        s.submit(f1, r1, "Ласкаво просимо до села, мандрівнику").unwrap();
        let g2 = s.ghost_of(f2, r2);
        assert!(g2.is_some(), "надісланий переклад теж підказка в іншому файлі");
        // «×N» і групи повторів зараз лише в межах одного файлу
        assert!(s.group_info(f1, r1).is_none(), "група повторів не охоплює інші файли");
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn changing_a_term_offers_to_update_the_rows() {
        let base = std::env::temp_dir().join(format!("transly-app-termsync-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let data = game(&base);
        let mut s = AppState::default();
        s.open_game(&data).unwrap();
        let hero = (0..s.row_count(0)).find(|r| s.source_of(0, *r) == "Hero").unwrap();
        s.add_term("Hero", "Лицар");
        s.edit(0, hero, "Лицар прийшов");
        let msg = s.add_term("Hero", "Герой");
        assert!(msg.contains("Рядків зі старою формою: 1"), "{msg}");
        let change = s.last_term_change.clone().unwrap();
        let sync = s.term_sync(&change);
        assert_eq!(sync.total, 1);
        let picks: Vec<_> = sync.proposals.iter().map(|p| (p.clone(), vec![-1i64; p.spans.len()])).collect();
        assert_eq!(s.apply_term_sync(&picks), 1);
        assert_eq!(s.target_of(0, hero), "Герой прийшов");
        assert!(!s.undo_last().is_empty());
        assert_eq!(s.target_of(0, hero), "Лицар прийшов");
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn activity_lists_batches_and_undoes_one() {
        let base = std::env::temp_dir().join(format!("transly-app-activity-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let data = game(&base);
        let mut s = AppState::default();
        s.open_game(&data).unwrap();
        s.edit(0, 0, "Один");
        s.edit(0, 1, "Два");
        assert!(s.bulk_send(None).contains('2') || s.activity().iter().any(|a| a.title.to_lowercase().contains("надісл")));
        let list = s.activity();
        assert!(!list.is_empty(), "є дії в журналі");
        let first = list[0].clone();
        assert!(!first.when.is_empty() && !first.sample.is_empty());
        let msg = s.undo_batch(&first.id);
        assert!(msg.starts_with("Скасовано"), "{msg}");
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn qa_keep_words_and_apostrophe_roundtrip() {
        let base = std::env::temp_dir().join(format!("transly-app-keep-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let data = game(&base);
        let mut s = AppState::default();
        s.open_game(&data).unwrap();
        assert_eq!(s.qa_keep(), ("any".to_string(), String::new()));
        s.set_qa_keep("ʼ", "HP, mp\nGold");
        let (a, w) = s.qa_keep();
        assert_eq!(a, "ʼ");
        assert_eq!(w, "gold\nhp\nmp");
        s.set_qa_keep("any", "");
        assert_eq!(s.qa_keep(), ("any".to_string(), String::new()));
        let _ = std::fs::remove_dir_all(&base);
    }

    /// Остання гра запам'ятовується файлом і повертається, поки тека є.
    #[test]
    fn the_last_game_is_remembered_between_launches() {
        let base = std::env::temp_dir().join(format!("transly-app-lastgame-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let game = base.join("MyGame");
        std::fs::create_dir_all(&game).unwrap();
        let file = base.join("data").join("last-game.txt");
        assert_eq!(read_last_game(&file), None, "файлу ще немає");
        write_last_game(&file, &game);
        assert_eq!(read_last_game(&file), Some(game.clone()));
        std::fs::remove_dir_all(&game).unwrap();
        assert_eq!(read_last_game(&file), None, "теки вже нема: не відкриваємо");
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn scenes_list_names_each_event_page() {
        let base = std::env::temp_dir().join(format!("transly-app-sceneslist-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let data = base.join("MyGame").join("data");
        std::fs::create_dir_all(&data).unwrap();
        let cmd = |code: i64, p: &str| format!(r#"{{"code":{code},"indent":0,"parameters":[{p}]}}"#);
        let page = |t: &str| format!(r#"{{"conditions":{{}},"list":[{},{},{}],"trigger":0}}"#, cmd(101, r#""",0,0,2"#), cmd(401, &format!("\"{t}\"")), cmd(0, ""));
        let ev = |id: i64, t: &str| format!(r#"{{"id":{id},"name":"EV{id}","x":1,"y":1,"pages":[{}]}}"#, page(t));
        std::fs::write(data.join("Map001.json"), format!(r#"{{"displayName":"T","events":[null,{},{}]}}"#, ev(1, "One line"), ev(2, "Two line"))).unwrap();
        let mut s = AppState::default();
        s.open_game(&data).unwrap();
        let f = s.file_names().iter().position(|n| n == "Map001.json").unwrap();
        let list = s.scenes_list(f);
        assert_eq!(list.len(), 2, "{list:?}");
        assert_eq!(s.source_of(f, list[1].1), "Two line");
        let _ = std::fs::remove_dir_all(&base);
    }

    /// Перевірка на справжній грі: `TRANSLY_GAME=<тека data> cargo test -p transly-app --release real_game -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn real_game() {
        let Some(dir) = std::env::var_os("TRANSLY_GAME").map(PathBuf::from) else { return };
        let mut s = AppState::default();
        s.open_game(&dir).unwrap();
        let per: Vec<(String, usize)> = (0..s.file_names().len()).map(|f| (s.file_names()[f].clone(), s.row_count(f))).collect();
        let total: usize = per.iter().map(|p| p.1).sum();
        println!("файлів {}, рядків {total}, пам'ять {:.0} МБ", per.len(), rss_mb());
        let mut top = per.clone();
        top.sort_by_key(|p| std::cmp::Reverse(p.1));
        for (n, c) in top.iter().take(8) {
            println!("  {n}: {c}");
        }
        println!("{}", s.last_note);
    }

    #[test]
    fn a_whole_game_folder_reads_data_once_and_originals_from_the_backup() {
        let base = std::env::temp_dir().join(format!("transly-app-wholegame-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let www = base.join("www");
        for d in ["data", "data1", "data.transly-orig"] {
            std::fs::create_dir_all(www.join(d)).unwrap();
        }
        let actors = |n: &str| format!(r#"[null,{{"id":1,"name":"{n}","nickname":"","profile":"","note":""}}]"#);
        std::fs::write(www.join("data").join("Actors.json"), actors("Герой")).unwrap();
        std::fs::write(www.join("data1").join("Actors.json"), actors("Spare")).unwrap();
        std::fs::write(www.join("data.transly-orig").join("Actors.json"), actors("Hero")).unwrap();
        let mut s = AppState::default();
        s.open_game(&www).unwrap();
        assert_eq!(s.file_names(), vec!["Actors.json".to_string()], "data1 і резервна тека не рахуються окремо");
        let r = (0..s.row_count(0)).find(|r| s.source_of(0, *r) == "Hero");
        assert!(r.is_some(), "оригінал береться з резервної копії, а не з перекладеного файлу");
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn building_into_a_game_opened_by_its_root_writes_into_data_and_never_duplicates_files() {
        let base = std::env::temp_dir().join(format!("transly-app-rootbuild-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let data = game(&base);
        let root = data.parent().unwrap().to_path_buf();
        let mut s = AppState::default();
        s.open_game(&root).unwrap();
        s.submit(0, 0, "Герой").unwrap();
        s.build_with(&BuildChoice { only_approved: false, include_drafts: true, block_errors: false }).unwrap();
        assert!(!root.join("Actors.json").exists(), "файли гри не кладуться поряд із текою data");
        assert!(std::fs::read_to_string(data.join("Actors.json")).unwrap().contains("Герой"), "переклад у теці data");
        let mut again = AppState::default();
        again.open_game(&root).unwrap();
        assert_eq!(again.file_names().iter().filter(|n| *n == "Actors.json").count(), 1, "файл у списку один");
        let r = (0..again.row_count(0)).find(|r| again.source_of(0, *r) == "Hero");
        assert!(r.is_some(), "оригінал береться з резервної копії");
        let _ = std::fs::remove_dir_all(&base);
    }

    /// Fear & Hunger 2: у теці даних немає `System.json` там, де його шукала збірка, і файли лягали в корінь гри (гра їх не бачила).
    /// Збірка має писати в ту теку, з якої прочитано файли гри.
    #[test]
    fn building_writes_where_the_game_files_were_read_even_without_system_json() {
        let base = std::env::temp_dir().join(format!("transly-app-nosys-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let data = game(&base);
        let root = data.parent().unwrap().to_path_buf();
        // розкладка як у грі: корінь → www/data, без System.json
        let www = root.join("www").join("data");
        std::fs::create_dir_all(&www).unwrap();
        for e in std::fs::read_dir(&data).unwrap().flatten() {
            if e.file_name() != "System.json" && e.path().is_file() {
                std::fs::copy(e.path(), www.join(e.file_name())).unwrap();
            }
        }
        std::fs::remove_dir_all(&data).unwrap();
        assert!(!www.join("System.json").exists());
        let mut s = AppState::default();
        s.open_game(&root).unwrap();
        s.submit(0, 0, "Герой").unwrap();
        let msg = s.build_with(&BuildChoice { only_approved: false, include_drafts: true, block_errors: false }).unwrap();
        assert!(!root.join("Actors.json").exists(), "файли гри не кладуться в корінь гри");
        assert!(std::fs::read_to_string(www.join("Actors.json")).unwrap().contains("Герой"), "переклад у теці, з якої читали гру");
        assert!(msg.contains("www"), "повідомлення називає теку даних: {msg}");
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn stray_copies_outside_data_and_a_second_data_folder_do_not_duplicate_files_or_replace_originals() {
        let base = std::env::temp_dir().join(format!("transly-app-stray-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let data = game(&base);
        let root = data.parent().unwrap().to_path_buf();
        // зайва копія в корені гри (так збірка колись клала файли) з готовим перекладом
        std::fs::write(root.join("Actors.json"), r#"[null,{"id":1,"name":"Герой","nickname":"","profile":"Хоробрий","note":""}]"#).unwrap();
        // і друга тека даних глибше
        std::fs::create_dir_all(root.join("www").join("data")).unwrap();
        std::fs::write(root.join("www").join("data").join("Actors.json"), r#"[null,{"id":1,"name":"Other","nickname":"","profile":"x","note":""}]"#).unwrap();
        let mut s = AppState::default();
        s.open_game(&root).unwrap();
        assert_eq!(s.file_names().iter().filter(|n| *n == "Actors.json").count(), 1, "файл у списку один: {:?}", s.file_names());
        assert!((0..s.row_count(0)).any(|r| s.source_of(0, r) == "Hero"), "оригінал із найближчої теки data, а не з копії в корені");
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn a_saved_project_file_is_adopted_for_the_game() {
        let base = std::env::temp_dir().join(format!("transly-app-adopt-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let data = game(&base);
        let mut a = AppState::default();
        a.open_game(&data).unwrap();
        a.edit(0, 0, "Мій переклад");
        a.project.as_mut().unwrap().settings.insert("hue".into(), serde_json::json!(48));
        let saved = a.save_project().unwrap();
        let copy = base.join("old-app.json");
        std::fs::copy(&saved, &copy).unwrap();
        std::fs::remove_file(&saved).unwrap();
        let mut b = AppState::default();
        b.open_game(&data).unwrap();
        assert_eq!(b.target_of(0, 0), "", "новий проєкт порожній");
        let msg = b.open_project_file(&copy).unwrap();
        assert!(msg.contains("збережених рядків"), "{msg}");
        assert_eq!(b.target_of(0, 0), "Мій переклад");
        assert_eq!(b.project.as_ref().unwrap().settings.get("hue").and_then(|h| h.as_i64()), Some(48), "тема з файлу");
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn terms_are_marked_in_the_source_and_qa_reads_them() {
        let base = std::env::temp_dir().join(format!("transly-app-terms-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let data = game(&base);
        let mut s = AppState::default();
        s.open_game(&data).unwrap();
        let src = s.source_of(0, 0);
        assert!(s.source_marks(0, 0).is_empty());
        assert_eq!(s.add_term(&src, "Герой"), "Термін додано");
        assert_eq!(s.add_term(&src, "Герой"), "Такий термін уже є");
        assert!(s.add_term(&src, "Інший").starts_with("Термін змінено"));
        assert_eq!(s.terms().len(), 1);
        assert!(!s.source_marks(0, 0).is_empty());
        assert!(s.issues(0, 0, "Інший").iter().all(|i| i.key != "term"));
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn open_edit_submit_save() {
        let base = std::env::temp_dir().join(format!("transly-app-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let data = game(&base);
        let mut s = AppState::default();
        assert!(s.open_game(&data).unwrap() >= 1);
        assert!(s.row_count(0) >= 1);
        assert_eq!(s.progress().total, s.views.iter().map(|v| v.units.len()).sum::<usize>());
        s.edit(0, 0, "Герой");
        assert_eq!(s.target_of(0, 0), "Герой");
        assert_eq!(s.progress().draft, 1);
        s.submit(0, 0, "Герой").unwrap();
        assert_eq!(s.progress().sent, 1);
        let c = s.filter_counts(0);
        assert_eq!(c[0], s.row_count(0));
        assert_eq!(c[3], 1, "один надісланий");
        s.filter = Filter::Sent;
        assert_eq!(s.visible_len(0), 1);
        s.search = "нема-такого".into();
        assert_eq!(s.visible_len(0), 0);
        s.search.clear();
        s.filter = Filter::All;
        assert_eq!(s.file_progress()[0].1, 1);
        let saved = s.save_project().unwrap();
        assert!(std::fs::read_to_string(saved).unwrap().contains("Герой"));
        let _ = std::fs::remove_dir_all(&base);
    }
}
