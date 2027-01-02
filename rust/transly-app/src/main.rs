//! Transly (нативна версія), етап 3. Вигляд перенесено зі старого інтерфейсу (`mockup/workspace.html`, `app/src/ui/theme.css`):
//! рядок меню, панель інструментів, смуга інструментів, дерево файлів, сітка рядків із вкладкою, хлібними крихтами й фільтрами,
//! інспектор рядка праворуч і рядок стану. Уся логіка — в `transly-core`, доступ до файлів — через `transly-platform`.

// у випуску без чорного вікна консолі
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod gameview;
mod codeview;
mod usearch;
mod glossary_panel;
mod dialog;
mod icons;
mod stshell;
mod terms_ui;
mod layout;
mod lexscreen;
mod links_dialog;
mod pictures;
mod plugins;
mod secret;
mod state;
mod theme;
mod underline;
mod winchrome;
#[cfg(test)]
mod overlap_audit;

use eframe::egui::{self, pos2, vec2, Align2, Color32, CornerRadius, FontId, Rect, RichText, Sense, Stroke, StrokeKind};
use state::{AppState, Filter, RowStatus};
use theme::*;
use layout::PainterExt;
pub(crate) use dialog::{dlg, dlg_footer};

/// Вікно «Оновити за глосарієм»: зміна терміна й рядки (пропозиція, вибрано, вибір форми на кожен проміжок).
type TermSyncWin = (transly_core::termsync::TermChange, Vec<(transly_core::termsync::TermProposal, bool, Vec<i64>)>);

/// Літера «ґ» без окремої клавіші. Стандартна українська розкладка Windows має її на клавіші «\\» (Shift дає «Ґ»), а розширена й
/// багато нестандартних — на «Ctrl+Alt+г» (AltGr). Якщо система передала натискання без тексту (літера не з латиниці, вікно без системної
/// рамки, службова клавіша Ctrl+G дає керівний символ), вставляємо літеру самі. Коли текст прийшов, нічого не додаємо, щоб не вийшло «ґґ».
/// Ctrl+Alt+клавіша «г» (фізично «G») ніколи не доходить як швидка клавіша: інакше вона збігалась би з Ctrl+G («термін»), бо egui
/// не відрізняє зайвий Alt.
fn add_missing_ge(events: &mut Vec<egui::Event>) {
    let has_text = events.iter().any(|e| matches!(e, egui::Event::Text(_)));
    let mut extra = Vec::new();
    let mut altgr_g = false;
    for e in events.iter() {
        if let egui::Event::Key { key, physical_key, pressed: true, repeat: false, modifiers } = e {
            let is = |k: egui::Key| *key == k || *physical_key == Some(k);
            // «\» без модифікаторів (стандартна українська розкладка)
            let plain_backslash = is(egui::Key::Backslash) && !modifiers.ctrl && !modifiers.alt && !modifiers.command && !modifiers.mac_cmd;
            if plain_backslash && !has_text {
                extra.push(egui::Event::Text(if modifiers.shift { "Ґ" } else { "ґ" }.into()));
            }
            // Ctrl+Alt+«г» (AltGr): клавіша G фізично; текст мала дати система, а коли не дала — вставляємо «ґ» (з Shift — «Ґ»)
            if is(egui::Key::G) && modifiers.ctrl && modifiers.alt && !modifiers.mac_cmd {
                altgr_g = true;
                if !has_text {
                    extra.push(egui::Event::Text(if modifiers.shift { "Ґ" } else { "ґ" }.into()));
                }
            }
        }
    }
    if altgr_g {
        events.retain(|e| !matches!(e, egui::Event::Key { key, physical_key, modifiers, .. } if (*key == egui::Key::G || *physical_key == Some(egui::Key::G)) && modifiers.ctrl && modifiers.alt));
    }
    events.extend(extra);
}

/// Розмір вікна з минулого разу: «ширина висота розгорнуте». Менше за мінімальний чи безглуздо великий розмір відкидається.
fn parse_window_geom(t: &str) -> Option<(f32, f32, bool)> {
    let mut it = t.split_whitespace();
    let (w, h): (f32, f32) = (it.next()?.parse().ok()?, it.next()?.parse().ok()?);
    let max = it.next() == Some("1");
    ((1000.0..=10000.0).contains(&w) && (600.0..=10000.0).contains(&h)).then_some((w, h, max))
}

fn window_geom_file() -> Option<std::path::PathBuf> {
    state::local_file("window.txt")
}

/// Через скільки після останнього натискання набране в полі стає чернеткою.
const DRAFT_IDLE: std::time::Duration = std::time::Duration::from_millis(1000);

fn main() -> eframe::Result {
    let (w, h, max) = window_geom_file().and_then(|p| std::fs::read_to_string(p).ok()).and_then(|t| parse_window_geom(&t)).unwrap_or((1360.0, 800.0, false));
    let opts = eframe::NativeOptions { viewport: egui::ViewportBuilder::default().with_inner_size([w, h]).with_maximized(max).with_min_inner_size([1000.0, 600.0]).with_title("Transly").with_decorations(!winchrome::own_chrome_chosen()), ..Default::default() };
    eframe::run_native("Transly", opts, Box::new(|cc| {
        theme::apply(&cc.egui_ctx);
        let mut app = App::default();
        // `transly-app <тека гри>`: відкрити гру одразу; без аргумента відкривається остання гра (так оновлення програми не змушує обирати теку знову)
        let dir = std::env::args_os().nth(1).map(std::path::PathBuf::from).filter(|d| d.is_dir()).or_else(state::last_game);
        if let Some(dir) = dir {
            app.message = match app.st.open_game(&dir) {
                Ok(n) => format!("Відкрито: {n} файлів із текстом"),
                Err(e) => e,
            };
            if let Some(w) = app.st.lock_warning.take() {
                app.message = w;
            }
        }
        // токен GitHub — зі сховища облікових даних Windows
        app.token = secret::load_token();
        app.token_stored = app.token.clone();
        Ok(Box::new(app))
    }))
}

/// Одне сповіщення: текст, скільки живе (с) і скільки вже, чи є в нього «Скасувати».
/// Поява сповіщення (с), гасіння перед зникненням (с) і відстань, з якої воно виїжджає зліва (px).
const TOAST_IN: f32 = 0.22;
const TOAST_OUT: f32 = 0.30;
const TOAST_SLIDE: f32 = 28.0;

fn ease_out(t: f32) -> f32 {
    1.0 - (1.0 - t).powi(3)
}

#[derive(Clone, Debug)]
struct ToastItem {
    text: String,
    age: f32,
    life: f32,
    undoable: bool,
    /// Тривала дія (оновлення, синхронізація): без відліку, шкала біжить, поки дія триває
    busy: bool,
}

/// Скільки сповіщення висить: звичайне 4 с, помилка 8 с, довший текст — довше (читати), «Скасувати» — ще 2 с.
fn toast_life(text: &str, kind: u8, undoable: bool) -> f32 {
    let base = if kind == 2 { 8.0 } else { 4.0 };
    let extra = (text.chars().count().saturating_sub(40)) as f32 * 0.05;
    (base + extra + if undoable { 2.0 } else { 0.0 }).min(15.0)
}

/// Логотип застосунку (`.topbar .logo`): квадрат 20×20 із заокругленням 8 і діагональним градієнтом від суцільного кольору теми до акценту,
/// всередині біла літера «T» (mono 11, вага 600). Стоїть першим у верхній панелі, ліворуч від меню, як у вебі й у IntelliJ.
fn app_logo(ui: &mut egui::Ui) {
    let (r, resp) = ui.allocate_exact_size(vec2(20.0, 20.0), Sense::hover());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, true, "Transly"));
    let (c0, c1) = (theme::accent_solid(), theme::accent());
    let rad = crate::theme::R2 as f32;
    // контур із заокругленими кутами; кожна вершина фарбується за положенням уздовж діагоналі 135°
    let mut pts: Vec<egui::Pos2> = Vec::new();
    for (cx, cy, a0) in [(r.right() - rad, r.top() + rad, -90.0_f32), (r.right() - rad, r.bottom() - rad, 0.0), (r.left() + rad, r.bottom() - rad, 90.0), (r.left() + rad, r.top() + rad, 180.0)] {
        for k in 0..=6 {
            let a = (a0 + 90.0 * k as f32 / 6.0).to_radians();
            pts.push(pos2(cx + rad * a.cos(), cy + rad * a.sin()));
        }
    }
    let color_at = |p: egui::Pos2| {
        let t = (((p.x - r.left()) + (p.y - r.top())) / (r.width() + r.height())).clamp(0.0, 1.0);
        Color32::from_rgb(
            (c0.r() as f32 + (c1.r() as f32 - c0.r() as f32) * t) as u8,
            (c0.g() as f32 + (c1.g() as f32 - c0.g() as f32) * t) as u8,
            (c0.b() as f32 + (c1.b() as f32 - c0.b() as f32) * t) as u8,
        )
    };
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(r.center(), color_at(r.center()));
    for p in &pts {
        mesh.colored_vertex(*p, color_at(*p));
    }
    let n = pts.len() as u32;
    for i in 0..n {
        mesh.add_triangle(0, 1 + i, 1 + (i + 1) % n);
    }
    ui.painter().add(egui::Shape::mesh(mesh));
    ui.painter().text(r.center(), Align2::CENTER_CENTER, "T", mp(11.0), Color32::WHITE);
}

/// Крапка «є нова версія» на кнопці меню; під час оновлення (`pulse`) пульсує.
fn update_dot(ui: &egui::Ui, c: egui::Pos2, pulse: bool) {
    let k = if pulse {
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(if cfg!(test) { 500 } else { 33 }));
        1.0 + 0.45 * (ui.input(|i| i.time) as f32 * 5.0).sin()
    } else {
        1.0
    };
    ui.painter().circle_filled(c, 3.0 * k, accent_text());
}

/// Рядок у `perf.log` (до 200 КБ, далі файл починається заново); у тестах нічого не пише.
fn perf_log(line: &str) {
    if cfg!(test) {
        return;
    }
    let Some(path) = state::local_file("perf.log") else { return };
    if std::fs::metadata(&path).is_ok_and(|m| m.len() > 200_000) {
        let _ = std::fs::remove_file(&path);
    }
    use std::io::Write;
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&path) {
        let _ = writeln!(f, "{} {line}", chrono::Local::now().format("%Y-%m-%d %H:%M:%S"));
    }
}

/// Вид сповіщення за текстом: 2 — помилка, 1 — успіх, 0 — звичайне.
fn toast_kind(text: &str) -> u8 {
    let t = text.to_lowercase();
    if t.contains("помилк") || t.contains("не вдалося") || t.starts_with("не ") || t.contains("не можна") || t.contains("відхилен") || t.contains("недоступн") {
        2
    } else if ["надіслано", "збережено", "автозбережено", "вичитано", "готово", "скопійовано", "прийнято", "записано", "додано", "скасовано", "оновлено", "синхронізовано"].iter().any(|p| t.starts_with(p)) {
        1
    } else {
        0
    }
}

/// Перше речення жирним заголовком, решта — текстом: «Не вдалося надіслати: у рядку помилка» → («Не вдалося надіслати», «у рядку помилка»).
fn toast_split(text: &str) -> (&str, &str) {
    for sep in [". ", ": "] {
        if let Some(p) = text.find(sep) {
            if p > 0 && text[..p].chars().count() <= 60 {
                return (&text[..p + usize::from(sep == ". ")], text[p + 2..].trim());
            }
        }
    }
    (text, "")
}

struct App {
    st: AppState,
    last_save: std::time::Instant,
    draft: String,
    draft_for: Option<(usize, usize)>,
    message: String,
    /// Глосарій у лівій панелі: пошук, вибраний чип (Усе, Слова, Конструкції, Рядки, Пам’ять, Розбіжності), форма запису, запис, що чекає другого кліку «Видалити».
    gl_query: String,
    gl_show: usize,
    /// Які чипи показує стара панель (екран «Глосарій» лишає в ній лише «Рядки», «Пам'ять», «Розбіжності»); `None` — усі
    gl_only: Option<Vec<usize>>,
    /// Вкладка екрана «Глосарій» (0 — записи й правила, 1 — пам'ять, повтори, розбіжності) і форма запису у вікні
    lex_tab: usize,
    lex_form_dlg: bool,
    gl_form: Option<glossary_panel::GlForm>,
    gl_del: Option<String>,
    gl_mem_asked: bool,
    rows_scroll_to: Option<bool>,
    /// Тека гри, для якої вже встановлено її шрифт
    game_font_for: Option<std::path::PathBuf>,
    /// Вибір перекладача, який шрифт добирає літери, яких нема в шрифті гри (див. `AppState::fallback_font_choice`).
    font_choice: Option<String>,
    /// Вікно гри з `Window.png` (None — ще не читалось; Some(None) — у грі його немає)
    skin_cache: Option<Option<gameview::Skin>>,
    /// Прокрутку «до активного рядка» зроблено жестом: гортати плавно (а не стрибком)
    rows_anim_req: bool,
    /// «До активного рядка» з жесту по бігунку: середина рядка стає на одній висоті з рисками бігунка (а не посередині списку).
    rows_grip: bool,
    /// Триває плавна прокрутка списку рядків: (звідки, куди, час початку)
    rows_anim: Option<(f32, f32, f64)>,
    /// Останній зсув прокрутки списку рядків (початок плавної прокрутки)
    rows_off: f32,
    /// Виділення рядків таблиці протягуванням по номерах і рядок, від якого тягне Shift; куди прокрутити таблицю, поки вказівник біля краю.
    drag_sel: Option<layout::DragSel>,
    sel_last: Option<usize>,
    grid_scroll: Option<f32>,
    /// Для якого (файл, рядок) таблицю вже прокручено так, щоб рядок було видно.
    grid_seen: (usize, Option<usize>),
    keys_win: bool,
    rail: usize,
    run_cfg: usize,
    tree_closed: std::collections::HashSet<usize>,
    scene_mode: bool,
    keep_edit: Option<(String, String)>,
    typo_edit: Option<transly_core::qarules::Typo>,
    /// Власні правила QA, що редагуються на сторінці «Правила QA».
    custom_edit: Option<Vec<transly_core::qarules::CustomRule>>,
    /// Меню правого кліка на рядках: де показати, у якому файлі й для яких рядків (виділених чи одного).
    row_menu: Option<(egui::Pos2, usize, Vec<usize>)>,
    /// Панель «Копіювати…»: де відкрита, файл і рядки.
    copy_win: Option<(egui::Pos2, usize, Vec<usize>)>,
    /// Нитка, що тягнеться: (файл, рядок, поле: 0 оригінал / 1 переклад, початок і кінець слова в символах).
    thread_drag: Option<(usize, usize, u8, usize, usize)>,
    /// Вибрані файли в списку зліва (Ctrl/Shift-клік, Ctrl+A), якір для діапазону й прохання «вибрати всі» на наступному кадрі.
    files_sel: std::collections::BTreeSet<usize>,
    files_anchor: Option<usize>,
    files_all: bool,
    /// Виділене слово в оригіналі «Редагування»: (файл, рядок, початок, кінець у символах).
    src_sel: Option<(usize, usize, usize, usize)>,
    /// Виділене в полі перекладу: (файл, рядок, текст).
    tr_sel: Option<(usize, usize, String)>,
    term_menu: Option<(egui::Pos2, String, String)>,
    /// Слово під вказівником у клітинці таблиці, на якому відкрили меню рядка: його пара для пунктів про термін.
    row_menu_term: Option<(String, String)>,
    term_pop: Option<terms_ui::TermPop>,
    term_card: Option<terms_ui::TermCard>,
    /// Запит «до активного» для списку: 2 — файли, 3 — сцени, 4 — записи глосарія (наступний кадр прокручує список до активного елемента).
    locate: Option<u8>,
    /// Ширина колонки «Мовець» у таблиці: (файл, кількість рядків, ширина).
    who_w_cache: (usize, usize, f32),
    /// Чернетка в редагуванні: рядок, якому належить текст у полі, що було завантажено, що було минулого кадру й коли текст останній раз міняли.
    dr: Option<(usize, usize)>,
    dr_loaded: String,
    dr_prev: String,
    dr_touch: Option<std::time::Instant>,
    /// поле перекладу продовження опису з примітки: (файл, рядок `[N].note`, збережене, набране)
    cont_buf: Option<(usize, usize, String, String)>,
    dr_edit: bool,
    /// Скільки рядків вміщає список на екрані (для PageUp/PageDown): оновлюється таблицею й списком рядків.
    page_rows: usize,
    /// Розмір вікна (поза розгорнутим станом) і чи воно розгорнуте: запам'ятовується на виході.
    win_geom: (Option<(f32, f32)>, bool),
    activity_win: bool,
    tsync_win: Option<TermSyncWin>,
    wrap_edit: Option<(transly_core::wrapconfig::WrapSettings, String, bool)>,
    br_win: Option<String>,
    merge_win: Option<(String, Vec<transly_core::branches::DiffRow>, std::collections::HashMap<String, transly_core::branches::Decision>)>,
    rename_win: Option<(String, String)>,
    groups_win: Option<String>,
    /// Вікно «Пошук у файлах гри (js)»: запит, регістр, результат останнього пошуку.
    ref_win: Option<String>,
    spk_win: Option<Vec<(transly_core::speakers::SpeakerCandidate, String)>>,
    import_win: Option<(u8, String)>,
    build_win: Option<state::BuildChoice>,
    /// Загальні налаштування («Файл → Налаштування…»): чернетка, що правиться у вікні.
    app_set: Option<state::SettingsView>,
    nav_proj: stshell::StNav,
    nav_app: stshell::StNav,
    reset_arm: Option<std::time::Instant>,
    esc_at: Option<std::time::Instant>,
    imp_terms: String,
    imp_tm: String,
    /// Вікно «Прийняти підказки» і найнижча довіра (відсотки), з якої вони приймаються.
    hints_open: bool,
    hint_min: i64,
    links_win: Option<links_dialog::LinksWin>,
    /// Власний заголовок вікна (кнопки в застосунку) чи системний.
    chrome_own: bool,
    settings: Option<state::SettingsView>,
    focus: bool,
    was_edit: u8,
    /// Картинки гри (піктограми, обличчя, вороги) як текстури; None — файлу в теці гри немає.
    pic_tex: std::collections::HashMap<String, Option<egui::TextureHandle>>,
    /// Повнорозмірна картинка великого перегляду (одна; звільняється з його закриттям)
    pic_full: Option<(String, egui::TextureHandle)>,
    /// Вікно «Тексти плагінів»: вибрані назви команд.
    plug_win: Option<std::collections::BTreeSet<String>>,
    /// Команди плагінів гри з текстом, знайдені один раз на час відкритої сторінки «Мови» (скан файлів дорогий).
    lang_cands: Option<Vec<transly_core::plugins::PluginCandidate>>,
    upd: UpdUi,
    /// Перекладач попросив перезапуститись для оновлення (виконується на початку наступного кадру).
    update_install_now: bool,
    /// Вікно реле-синхронізації: правка адреси, пароля й періоду.
    /// Чернетка налаштувань реле у вікні «Налаштування» (сторінка «Власний сервер»).
    relay_draft: Option<state::RelayCfg>,
    /// Вікно «Конструкції»: знайдені пропозиції; відкладені («Не зараз») пам'ятаються до кінця сеансу.
    mine_win: bool,
    /// Слова, додані кнопкою «Додати всі певні» в автословнику: «Скасувати» прибирає саме їх.
    auto_added: Vec<String>,
    /// Рядки, де перекладач вибрав «Лишити так» для підказки узгодженості (до закриття застосунку): (файл, рядок, слово).
    guard_off: std::collections::HashSet<(usize, usize, String)>,
    /// Сповіщення внизу: (текст, коли з'явилось, чи можна скасувати); останнє показане повідомлення й лічильник скасувань.
    /// Сповіщення стопкою внизу зліва (найновіше внизу) і чи вказівник над якимось із них (тоді час не йде).
    toasts: Vec<ToastItem>,
    toast_hover: bool,
    /// Рядок розділів головного меню розгорнуто (замість проєкту й гілки)
    menu_row: bool,
    menu_row_seen: bool,
    toast_seen: (String, u64),
    /// «Пошук скрізь»: (запит, вибраний результат); None — закрито.
    search_win: Option<usearch::SearchUi>,
    code_win: Option<codeview::CodeWin>,
    /// Легенда значків стану (кнопка «?» у нижній смузі).
    legend_open: bool,
    /// Меню правого кліка по підкресленню зауваження: (рядок, правило, де відкрито).
    ul_menu: Option<(usize, String, egui::Pos2)>,
    /// Поточний рядок редагування — опис для вікна підказки: оригіналу теж рахується вужча ширина вікна.
    orig_help: bool,
    /// Зауваження QA поля перекладу: кеш за (файл, рядок, ревізія проєкту, текст), щоб не рахувати правила й різниці кожного кадру.
    issues_cache: Option<(usize, usize, u64, String, Vec<transly_core::qa::Issue>)>,
    /// Останні запити єдиного пошуку (у пам'яті, до закриття застосунку).
    search_history: Vec<String>,
    /// Відмічені прапорцями рядки таблиці: (файл, рядки).
    checked: (usize, std::collections::HashSet<usize>),
    /// Репліка сцени, що набирається: (рядок, текст); пишеться в проєкт при виході з поля.
    scene_draft: Option<(usize, String)>,
    /// Клітинка перекладу, що редагується в таблиці: (файл, рядок).
    cell_edit: Option<(usize, usize)>,
    cell_focus: bool,
    /// Розділи правої колонки (Активність, Пов’язане, Обговорення) окремо для таблиці й «Редагування».
    right_secs: [[bool; 4]; 2],
    /// Розділ «Картинки»: вибрана плитка, збільшення на місці (×2) і повноекранний перегляд.
    pic_sel: usize,
    /// Екран «Глосарій» на весь центр, вибраний запис, пошук, поле правки, приховані пропозиції, перегляд оновлення
    lex_open: bool,
    lex_sel: Option<String>,
    lex_q: String,
    lex_edit: String,
    lex_hidden: std::collections::HashSet<String>,
    lex_preview: Option<lexscreen::LexPreview>,
    /// Поля «Новий запис» і підтвердження видалення в екрані глосарія
    lex_new: (String, String),
    lex_del: bool,
    /// Вікно «Перевизначити складову»: (файл, рядок, позиція складової, текст)
    lex_override: Option<(usize, usize, [usize; 2], String)>,
    /// Рядок, для якого вибрано `pic_sel` (при зміні рядка вибір скидається на першу картинку)
    pic_sel_row: (usize, usize),
    /// Ліва колонка: «Файли» разом із «Рядками» чи «Сценами» (файли зверху), частка висоти верхньої картки.
    left_both: bool,
    /// Висоти рядків таблиці (за номером рядка файлу; 0 — ще не виміряно), для якого файлу й ширини вони виміряні, і накопичені висоти за видимими рядками.
    grid_h: Vec<f32>,
    grid_h_key: (usize, u32, bool),
    grid_pre: Vec<f32>,
    left_split: f32,
    /// Пошук у «Файлах» і «Сценах» (у «Рядках» — `st.search`), який із трьох пошуків відкрито й де треба поставити курсор.
    win_q: [String; 2],
    win_search: [bool; 3],
    win_focus: Option<usize>,
    pic_view: Option<pictures::PicView>,
    /// Файли й режими (таблиця чи редагування), для яких розділ «Картинки» уже вмикався сам (раз за сеанс), щоб не вмикати його знову після того, як його сховали.
    comment: String,
    /// Робоче вікно: остання панель, куди клацнули (спершу центр).
    pane: Pane,
    /// Чи відкрита ліва колонка (клік по активній кнопці смужки ховає її) і ширини колонок цього кадру (ліва, права).
    left_open: bool,
    panel_w: (f32, f32),
    /// Права колонка не вміщається в цьому вікні (полотну лишалось би замало місця): показується лише смужка значків.
    squeeze_right: bool,
    /// Показувати в таблиці колонку ключів («[1].name»).
    show_keys: bool,
    /// Список «Рядки»: щільно (вибраний — повна картка) чи картками.
    compact_rows: bool,
    /// Зебра в списку «Рядки».
    rows_zebra: bool,
    /// Показувати в таблиці колонку кількості знаків («104/6»).
    show_counts: bool,
    /// Ліва колонка згорнута через брак місця: праву відкрито силою, а таблиці однаково лишалось би замало.
    squeeze_left: bool,
    /// Перекладач сам відкрив праву колонку у вузькому вікні: тримати її попри брак місця.
    right_force: bool,
    /// Останній ввід — клавіша Tab (а не клік): тоді навколо віджета з фокусом малюється кільце, як `:focus-visible` у вебі.
    kb_nav: bool,
    /// Віджет, що мав фокус у попередньому кадрі (щоб помітити зміну фокусу).
    last_focus: Option<egui::Id>,
    /// Гілка, у якій відкрито поле відповіді, і текст відповіді; коментар, що чекає другого кліку «Видалити»; чи розкрито «Розв’язані».
    reply_to: Option<String>,
    reply_text: String,
    del_confirm: Option<String>,
    /// Коментар, що правиться, і його текст у полі.
    cm_editing: Option<String>,
    cm_edit_text: String,
    /// Записи історії, показані проти поточного тексту («Порівняти з поточним»), і для якого рядка.
    hist_cmp: std::collections::HashSet<usize>,
    hist_for: Option<(usize, usize)>,
    closed_open: bool,
    token: String,
    /// Токен, що вже лежить у сховищі облікових даних (щоб писати лише зміни).
    token_stored: String,
}

/// Відповіді потоків оновлення.
enum UpdMsg {
    Checked(Result<transly_platform::selfupdate::Latest, String>),
    Downloaded(Result<(std::path::PathBuf, String), String>),
}

/// Як часто застосунок сам питає, чи є нова збірка.
/// Позначка в наборі вибору вікна «Тексти плагінів»: увімкнено продовження описів із приміток (не назва команди).
const NOTE_FLAG: &str = "\u{1}note-descriptions";

const UPDATE_EVERY: std::time::Duration = std::time::Duration::from_secs(30 * 60);

/// Стан оновлення. Порядок дій: перевірка (при старті й кожні 30 хв) → нова збірка сама завантажується у фоні → «Перезапустити й оновити»
/// (або вона встановиться, коли ви закриєте застосунок) → після запуску видно, чи вдалося.
struct UpdUi {
    repo: String,
    status: String,
    latest: Option<transly_platform::selfupdate::Latest>,
    rx: Option<std::sync::mpsc::Receiver<UpdMsg>>,
    /// Остання перевірка (раз за сеанс при старті, далі кожні `UPDATE_EVERY`).
    last_check: Option<std::time::Instant>,
    /// Поточна відповідь тиха (без повідомлення, коли нового нема).
    silent: bool,
    /// Завантажений файл нової збірки й її номер: готовий до встановлення.
    ready: Option<(std::path::PathBuf, String)>,
    /// Перекладач уже натиснув «Оновити», а файл ще завантажується: перезапуститись одразу, як завантажиться.
    want_install: bool,
    /// Номер збірки, про яку вже сказано «завантажено» (щоб не повторювати).
    told: Option<String>,
    /// Установлення почалось: при виході вдруге помічника не запускаємо.
    installing: bool,
    /// Підсумок попередньої заміни файлу вже прочитано.
    reported: bool,
}

impl Default for UpdUi {
    fn default() -> Self {
        UpdUi { repo: transly_platform::selfupdate::update_repo().into(), status: String::new(), latest: None, rx: None, last_check: None, silent: false, ready: None, want_install: false, told: None, installing: false, reported: false }
    }
}

/// Кольори ниток рядка (`--s0…--s5` у вебі).
/// Колір тексту примари (не збереженого, підказаного перекладу).
pub(crate) const GHOST_INK: Color32 = Color32::from_rgb(0x9a, 0xa1, 0xaa);
/// Колір слова-терміна: один для всіх (колір акценту теми). Стани різняться лише так: термін є (акцент), розбіжність із глосарієм (бурштиновий), припущення (сірий пунктир).
pub(crate) fn term_color(_i: usize) -> Color32 {
    theme::accent()
}

fn source_job_sized(text: &str, marks: &[(usize, usize, usize)], size: f32, line_height: Option<f32>) -> egui::text::LayoutJob {
    use egui::text::{LayoutJob, TextFormat};
    let base = TextFormat { font_id: FontId::proportional(theme::snap(size)), color: TEXT, line_height, ..Default::default() };
    let mut job = LayoutJob::default();
    let (mut buf, mut cur_mark): (String, Option<usize>) = (String::new(), None);
    let mut u16pos = 0;
    let flush = |job: &mut LayoutJob, buf: &mut String, mark: Option<usize>| {
        if buf.is_empty() {
            return;
        }
        let mut f = base.clone();
        if let Some(i) = mark {
            f.underline = Stroke::new(1.5_f32, term_color(i));
        }
        job.append(buf, 0.0, f);
        buf.clear();
    };
    for c in text.chars() {
        let mark = marks.iter().find(|(a, b, _)| u16pos >= *a && u16pos < *b).map(|m| m.2);
        if mark != cur_mark {
            flush(&mut job, &mut buf, cur_mark);
            cur_mark = mark;
        }
        buf.push(c);
        u16pos += c.len_utf16();
    }
    flush(&mut job, &mut buf, cur_mark);
    job
}

/// Кольори вікна повідомлень RPG Maker (`\C[n]`): близькі до тих, що показує гра, але не точні для ігор із власним скіном.
const GAME_COLORS: [(u8, u8, u8); 32] = [
    (0xff, 0xff, 0xff), (0x20, 0xa0, 0xd6), (0xff, 0x78, 0x4c), (0x66, 0xcc, 0x40), (0x99, 0xcc, 0xff), (0xcc, 0xc0, 0xff), (0xff, 0xff, 0xa0), (0x80, 0x80, 0x80),
    (0xc0, 0xc0, 0xc0), (0x20, 0x80, 0xcc), (0xff, 0x38, 0x20), (0x00, 0xa0, 0x40), (0x60, 0x80, 0xc0), (0x80, 0x60, 0xc0), (0xff, 0xcc, 0x20), (0x00, 0x00, 0x00),
    (0x84, 0xaa, 0xff), (0xff, 0xff, 0x40), (0xff, 0x20, 0x20), (0x20, 0x20, 0x40), (0xe0, 0x80, 0x40), (0xf0, 0xc0, 0x40), (0x40, 0x40, 0xc0), (0x20, 0xe0, 0x20),
    (0x40, 0x80, 0xc0), (0x80, 0x40, 0xc0), (0xc0, 0x40, 0x80), (0x80, 0x80, 0x40), (0xc0, 0xc0, 0x00), (0x40, 0xc0, 0xc0), (0x40, 0x40, 0x80), (0x60, 0x20, 0x60),
];

impl Default for App {
    fn default() -> Self {
        App { st: AppState::default(), last_save: std::time::Instant::now(), draft: String::new(), draft_for: None, message: String::new(), gl_query: String::new(), gl_show: 0, gl_form: None, gl_del: None, gl_mem_asked: false, rows_scroll_to: None, game_font_for: None, font_choice: None, skin_cache: None, rows_anim_req: false, rows_grip: false, rows_anim: None, rows_off: 0.0, drag_sel: None, sel_last: None, grid_scroll: None, grid_seen: (usize::MAX, None), keys_win: false, rail: 0, run_cfg: 1, tree_closed: Default::default(), scene_mode: false, keep_edit: None, typo_edit: None, row_menu: None, copy_win: None, thread_drag: None, files_sel: Default::default(), files_anchor: None, files_all: false, src_sel: None, tr_sel: None, term_menu: None, row_menu_term: None, term_pop: None, term_card: None, locate: None, who_w_cache: (usize::MAX, 0, 100.0), dr: None, dr_loaded: String::new(), dr_prev: String::new(), dr_touch: None, cont_buf: None, dr_edit: false, page_rows: 10, win_geom: (None, false), activity_win: false, tsync_win: None, wrap_edit: None, br_win: None, merge_win: None, rename_win: None, groups_win: None, ref_win: None, spk_win: None, import_win: None, build_win: None, app_set: None, nav_proj: stshell::StNav::new("look"), nav_app: stshell::StNav::new("general"), reset_arm: None, esc_at: None, imp_terms: String::new(), imp_tm: String::new(), hints_open: false, hint_min: 90, links_win: None, chrome_own: winchrome::own_chrome_chosen(), settings: None, focus: false, was_edit: 0, pic_tex: Default::default(), pic_full: None, plug_win: None, lang_cands: None, upd: UpdUi::default(), update_install_now: false, relay_draft: None, mine_win: false, auto_added: Vec::new(), guard_off: Default::default(), toasts: Vec::new(), toast_hover: false, toast_seen: (String::new(), 0), search_win: None, code_win: None, legend_open: false, ul_menu: None, custom_edit: None, orig_help: false, issues_cache: None, search_history: Vec::new(), checked: (0, Default::default()), scene_draft: None, cell_edit: None, cell_focus: false, right_secs: [[false; 4]; 2], pic_sel: 0, lex_open: false, lex_sel: None, lex_q: String::new(), lex_edit: String::new(), lex_hidden: Default::default(), gl_only: None, lex_tab: 0, lex_form_dlg: false, lex_preview: None, lex_new: (String::new(), String::new()), lex_del: false, lex_override: None, pic_sel_row: (usize::MAX, usize::MAX), left_both: false, menu_row: false, menu_row_seen: false, grid_h: Vec::new(), grid_h_key: (usize::MAX, 0, false), grid_pre: Vec::new(), left_split: 0.4, win_q: Default::default(), win_search: [false; 3], win_focus: None, pic_view: None, comment: String::new(), pane: Pane::Centre, left_open: true, panel_w: (306.0, 396.0), squeeze_right: false, show_keys: false, compact_rows: true, rows_zebra: true, show_counts: false, squeeze_left: false, right_force: false, kb_nav: false, last_focus: None, reply_to: None, reply_text: String::new(), del_confirm: None, cm_editing: None, cm_edit_text: String::new(), hist_cmp: Default::default(), hist_for: None, closed_open: false, token: String::new(), token_stored: String::new() }
    }
}

/// Шрифт інтерфейсу (Inter) заданого розміру.
pub(crate) fn ip(size: f32) -> FontId {
    FontId::proportional(theme::snap(size))
}

/// Шрифт інтерфейсу з вагою: 500 — Medium, 600 і вище — SemiBold (як `font-weight` у вебі), решта — звичайний.
pub(crate) fn ipw(size: f32, weight: u16) -> FontId {
    let size = theme::snap(size);
    if !theme::weights_ready() {
        return ip(size);
    }
    match weight {
        500 => FontId::new(size, egui::FontFamily::Name("InterMedium".into())),
        600..=900 => FontId::new(size, egui::FontFamily::Name("InterSemiBold".into())),
        _ => ip(size),
    }
}

/// Моноширинний шрифт (ключі, числа).
pub(crate) fn mp(size: f32) -> FontId {
    FontId::monospace(theme::snap(size))
}


/// Колір `top` поверх `base` з непрозорістю `a`.
fn over_color(base: Color32, top: Color32, a: f32) -> Color32 {
    let f = |b: u8, t: u8| (b as f32 * (1.0 - a) + t as f32 * a).round() as u8;
    Color32::from_rgb(f(base.r(), top.r()), f(base.g(), top.g()), f(base.b(), top.b()))
}

/// Горизонтальний градієнт у прямокутнику.
/// Підсвічення вікна, як `.ide` у вебі: еліпс `radii` від `center` (верх вікна), прозорість `.16` у центрі, `.075` на 48 % радіуса, нуль на краю.
/// Вершини непрозорі: колір тла `ground` змішано з `c` у гамма-просторі, як це робить CSS (прозорі вершини різні бекенди змішують по-різному, і світіння
/// виходило втричі яскравішим). Малювати слід одразу над суцільним тлом.
fn glow(painter: &egui::Painter, center: egui::Pos2, radii: egui::Vec2, c: Color32, ground: Color32) {
    use egui::epaint::{Mesh, Vertex, WHITE_UV};
    let mix = |a: f32| {
        let f = |g: u8, t: u8| (g as f32 * (1.0 - a) + t as f32 * a).round() as u8;
        Color32::from_rgb(f(ground.r(), c.r()), f(ground.g(), c.g()), f(ground.b(), c.b()))
    };
    let mut mesh = Mesh::default();
    mesh.vertices.push(Vertex { pos: center, uv: WHITE_UV, color: mix(0.16 * theme::GLOW_GAIN) });
    let n = 64usize;
    // кільця: 48 % радіуса (.075) і край (0); нижня половина еліпса
    for (scale, alpha) in [(0.48_f32, 0.075_f32 * theme::GLOW_GAIN), (1.0, 0.0)] {
        for i in 0..=n {
            let t = std::f32::consts::PI * i as f32 / n as f32;
            mesh.vertices.push(Vertex { pos: pos2(center.x + radii.x * scale * t.cos(), center.y + radii.y * scale * t.sin()), uv: WHITE_UV, color: mix(alpha) });
        }
    }
    for i in 0..n {
        let (a0, a1) = (1 + i as u32, 2 + i as u32);
        mesh.indices.extend([0, a0, a1]);
        let (b0, b1) = (1 + (n as u32 + 1) + i as u32, 2 + (n as u32 + 1) + i as u32);
        mesh.indices.extend([a0, b0, b1, a0, b1, a1]);
    }
    painter.add(egui::Shape::mesh(mesh));
}

/// Число з пробілами між тисячами (22 000 → «22 000»).
fn fmt_n(n: usize) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push('\u{a0}');
        }
        out.push(c);
    }
    out
}

/// Текст, скорочений з «…» до ширини `max_w` (шрифт верхньої панелі 13), щоб таблетки не виштовхували перемикач режимів.
fn fit_text(ui: &egui::Ui, text: &str, max_w: f32) -> String {
    fit_font(ui, text, max_w, ip(13.0))
}

/// Скорочує текст до ширини `max_w` з «…» (бінарним пошуком по довжині: рядки бувають у сотні знаків).
/// Команди палітри Ctrl+K: (назва, клавіша чи підказка, номер для `run_command`).
const PALETTE_COMMANDS: &[(&str, &str, u8)] = &[
    ("Зберегти проєкт", "Ctrl+S", 0),
    ("Відкрити гру…", "", 1),
    ("Налаштування проєкту…", "", 2),
    ("Налаштування застосунку…", "", 3),
    ("Глосарій", "F4", 4),
    ("Збірка в гру…", "▶", 5),
    ("Відновити оригінали гри", "", 6),
    ("Режим: Таблиця", "F1", 7),
    ("Режим: Редагування", "F2", 8),
    ("Режим: Сцена", "F3", 9),
    ("Правила QA…", "", 10),
    ("Знайти й замінити…", "", 11),
    ("Гілки перекладу…", "", 12),
    ("Добірки…", "", 13),
    ("Мовці…", "", 14),
    ("Додати довідкову мову…", "", 15),
    ("Прийняти підказки…", "", 16),
    ("Перенесення рядків…", "", 17),
    ("Гарячі клавіші", "", 18),
    ("Імпорт пам’яті й глосарія…", "", 19),
    ("Об’єднувати однакові рядки: увімкнути чи вимкнути", "", 20),
    ("Пошук у коді гри…", "", 21),
    ("Код гри…", "", 22),
];

fn fit_font(ui: &egui::Ui, text: &str, max_w: f32, font: FontId) -> String {
    let width = |s: &str| ui.painter().layout_no_wrap(s.to_string(), font.clone(), TEXT).size().x;
    if width(text) <= max_w {
        return text.to_string();
    }
    let chars: Vec<char> = text.chars().collect();
    let (mut lo, mut hi) = (0usize, chars.len());
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        let s: String = chars[..mid].iter().collect::<String>() + "…";
        if width(&s) <= max_w {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    chars[..lo].iter().collect::<String>() + "…"
}

/// Таблетка верхньої панелі: аватар з літерами проєкту чи піктограма, назва, стрілка; рамка — для головної дії.
fn pill(ui: &mut egui::Ui, avatar: Option<&str>, icon: Option<&str>, text: &str, caret: bool, border: bool) -> egui::Response {
    // розміри з комп'ютерних стилів веба: кнопка 28, заокруглення 8, шрифт 13; аватар 26 (відступ 4, проміжок 8); піктограма 16 (відступ 6 чи 12 у «збірки», проміжок 8 чи 7)
    let galley = ui.painter().layout_no_wrap(text.to_string(), FontId::proportional(crate::theme::snap(13.0)), if border { Color32::from_rgb(0xc7, 0xca, 0xd1) } else { TEXT });
    let (pad_l, lead, pad_r) = if avatar.is_some() { (4.0, 26.0 + 8.0, 6.0) } else if icon.is_some() { if border { (12.0, 16.0 + 7.0, 10.0) } else { (6.0, 16.0 + 8.0, 6.0) } } else { (10.0, 0.0, 6.0) };
    let w = pad_l + lead + galley.size().x + if caret { 8.0 + 10.0 } else { 0.0 } + pad_r;
    let (rect, resp) = ui.allocate_exact_size(vec2(w, 28.0), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, text));
    if border || resp.hovered() {
        ui.painter().rect_filled(rect, CornerRadius::same(8), over_ground_at(rect.center(), 0.07));
    }
    if let Some(letters) = avatar {
        let c = pos2(rect.left() + pad_l + 13.0, rect.center().y);
        theme::set_glow_x(c.x + 60.0); // як `--gx` у вебі: середина аватара + 60
        // піктограма проєкту — закруглений квадрат 26×26 (радіус 8, як кнопки), а не коло
        ui.painter().rect_filled(Rect::from_center_size(c, vec2(26.0, 26.0)), CornerRadius::same(8), accent_solid());
        ui.painter().text(c, Align2::CENTER_CENTER, letters, FontId::monospace(crate::theme::snap(11.0)), Color32::WHITE);
    } else if let Some(ic) = icon {
        icons::paint(ui, Rect::from_center_size(pos2(rect.left() + pad_l + 8.0, rect.center().y), vec2(16.0, 16.0)), ic, MUTE);
    }
    ui.painter().galley(pos2(rect.left() + pad_l + lead, rect.center().y - galley.size().y / 2.0), galley.clone(), TEXT);
    if caret {
        icons::paint(ui, Rect::from_center_size(pos2(rect.left() + pad_l + lead + galley.size().x + 8.0 + 5.0, rect.center().y), vec2(10.0, 10.0)), "caret", MUTE);
    }
    resp
}

/// Єдина кнопка «запустити вибране»: ліворуч зелений ▶ з назвою вибраного (клік запускає), праворуч стрілка (клік розкриває список вибору).
/// Повертає (чи запускати, відповідь для списку: прямокутник на всю кнопку, клік зі стрілки).
/// Що зараз робить кнопка запуску (як у IntelliJ IDEA): готова, іде збірка (секунд), гра працює.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum RunState {
    Idle,
    Building(u64),
    Game,
}

/// Червона квадратна кнопка «Зупинити» поруч із запуском: з'являється, лише поки йде збірка чи працює гра.
fn stop_button(ui: &mut egui::Ui, name: &str, tip: &str) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(28.0, 28.0), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, name));
    let fill = BAD.gamma_multiply(if resp.hovered() { 0.32 } else { 0.16 });
    ui.painter().rect_filled(rect, CornerRadius::same(8), fill);
    icons::paint(ui, Rect::from_center_size(rect.center(), vec2(16.0, 16.0)), "stop", BAD);
    resp.on_hover_text(tip)
}

/// Яка з двох кнопок верхньої панелі: запуск гри чи збірка. Обидві без підписів (підказка в наведенні).
/// Що показує блок «Відновити з попередньої версії» на сторінці GitHub (знімок стану, щоб малювати без позичання `self`).
struct GhRestoreView {
    /// (дата, автор, перший рядок опису) кожної версії; `None` — список ще не завантажено.
    versions: Option<Vec<(String, String, String)>>,
    picked: Option<usize>,
    summary: Option<transly_core::restore::RestoreSummary>,
    with_glossary: bool,
    armed: bool,
    error: String,
    busy: bool,
    loaded: bool,
}

/// Дія, яку натиснули в блоці відновлення.
enum GhAct {
    List,
    Pick(usize),
    Glossary(bool),
    Arm,
    Apply,
}

/// «Робоче вікно» (`html[data-pane]` у вебі): остання панель, куди клацнули. Вибране в ньому — кольору теми, в інших — сіре.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Pane {
    Files,
    Rows,
    Scenes,
    Glossary,
    Centre,
    Right,
}

/// Яке вікно відкриває кнопка смужки зліва.
pub(crate) fn pane_of_rail(rail: usize) -> Pane {
    match rail {
        0 => Pane::Files,
        1 => Pane::Rows,
        2 => Pane::Scenes,
        _ => Pane::Glossary,
    }
}

/// Слово головного меню у верхній стрічці: без фону, фон лише при наведенні й поки меню відкрито; пункти — з `add` (як у меню-рядку).
fn top_menu(ui: &mut egui::Ui, text: &str, dot: Option<bool>, add: impl FnOnce(&mut egui::Ui)) -> bool {
    let idx = ui.painter().add(egui::Shape::Noop);
    let w = ui.painter().layout_no_wrap(text.to_string(), ip(12.5), TEXT).size().x + 22.0;
    let btn = egui::Button::new(RichText::new(text).size(crate::theme::snap(12.5)).color(TEXT)).frame(false).min_size(vec2(w, 28.0));
    // тіло меню викликається лише поки список відкрито: так видно, що він відкритий (`r.inner` для цього ненадійний)
    let mut shown = false;
    let r = egui::menu::menu_custom_button(ui, btn, |ui| {
        shown = true;
        menu_style(ui);
        add(ui);
    });
    // назва для доступності відрізняється від сторінок налаштувань з тими самими словами («Файл», «Вигляд»)
    r.response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, format!("Меню {text}")));
    if let Some(pulse) = dot {
        update_dot(ui, pos2(r.response.rect.right() - 6.0, r.response.rect.top() + 7.0), pulse);
    }
    if r.response.hovered() || shown {
        ui.painter().set(idx, egui::Shape::rect_filled(r.response.rect, CornerRadius::same(8), if shown { over_ground_at(r.response.rect.center(), 0.12) } else { over_ground_at(r.response.rect.center(), 0.07) }));
    }
    shown
}

/// Випадний список під кнопкою: відкривається кліком, закривається кліком у списку чи поза ним.
fn pop(ui: &egui::Ui, resp: &egui::Response, id: &str, add: impl FnOnce(&mut egui::Ui)) {
    let pid = ui.make_persistent_id(id);
    if resp.clicked() {
        ui.memory_mut(|m| m.toggle_popup(pid));
    }
    egui::popup::popup_below_widget(ui, pid, resp, egui::popup::PopupCloseBehavior::CloseOnClick, |ui| {
        menu_style(ui);
        add(ui);
    });
}

/// Список над кнопкою, вирівняний за її лівим краєм (капсула «Повтори» в нижній панелі поля).
/// Поле знака: текст редагується у власному буфері, а значення приймається, коли поле втрачає фокус (чи Enter) і текст допустимий;
/// недопустимий повертається до збереженого. Повертає нове значення лише в момент прийняття.
fn sign_field(ui: &mut egui::Ui, id: &str, label: &str, shown: &str, width: f32, hint: &str, ok: impl Fn(&str) -> bool) -> Option<String> {
    let key = ui.make_persistent_id(("sign-field", id));
    let mut buf: String = ui.data_mut(|d| d.get_temp::<(String, String)>(key)).filter(|(s, _)| s == shown).map(|(_, b)| b).unwrap_or_else(|| shown.to_string());
    let resp = ui.add(egui::TextEdit::singleline(&mut buf).desired_width(width).font(egui::FontId::monospace(14.0)).hint_text(RichText::new(hint).color(DIM)));
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::TextEdit, true, label));
    let mut out = None;
    if resp.lost_focus() && buf != shown {
        if ok(buf.trim_matches(|c: char| c == ' ' && hint.is_empty())) {
            out = Some(buf.clone());
        } else {
            buf = shown.to_string();
        }
    }
    ui.data_mut(|d| d.insert_temp(key, (shown.to_string(), buf)));
    out
}

fn pop_left_up(ui: &egui::Ui, resp: &egui::Response, id: &str, width: f32, add: impl FnOnce(&mut egui::Ui)) {
    let pid = ui.make_persistent_id(id);
    if resp.clicked() {
        ui.memory_mut(|m| m.toggle_popup(pid));
    }
    if !ui.memory(|m| m.is_popup_open(pid)) {
        return;
    }
    let frame = egui::Frame::popup(ui.style());
    let inner = width - frame.total_margin().sum().x;
    egui::Area::new(pid).kind(egui::UiKind::Popup).order(egui::Order::Foreground).fixed_pos(resp.rect.left_top() - vec2(0.0, 6.0)).pivot(Align2::LEFT_BOTTOM).show(ui.ctx(), |ui| {
        frame.show(ui, |ui| {
            menu_style(ui);
            ui.set_width(inner);
            add(ui);
        });
    });
    if ui.input(|i| i.key_pressed(egui::Key::Escape)) || resp.clicked_elsewhere() {
        ui.memory_mut(|m| m.close_popup());
    }
}

/// `pop_right`, але список можна відкрити вгору (для кнопок у нижньому рядку).
fn pop_right_at(ui: &egui::Ui, resp: &egui::Response, id: &str, width: f32, up: bool, add: impl FnOnce(&mut egui::Ui)) {
    let pid = ui.make_persistent_id(id);
    if resp.clicked() {
        ui.memory_mut(|m| m.toggle_popup(pid));
    }
    if !ui.memory(|m| m.is_popup_open(pid)) {
        return;
    }
    let frame = egui::Frame::popup(ui.style());
    let inner = width - frame.total_margin().sum().x;
    let area = egui::Area::new(pid).kind(egui::UiKind::Popup).order(egui::Order::Foreground).fixed_pos(if up { resp.rect.right_top() - vec2(0.0, 6.0) } else { resp.rect.right_bottom() + vec2(0.0, 6.0) }).pivot(if up { Align2::RIGHT_BOTTOM } else { Align2::RIGHT_TOP }).show(ui.ctx(), |ui| {
        frame.show(ui, |ui| {
            menu_style(ui);
            ui.set_width(inner);
            add(ui);
        });
    });
    // як `CloseOnClick`: клік будь-де, крім самої кнопки (клік по пункту теж закриває список), і Esc
    let _ = area;
    if ui.input(|i| i.key_pressed(egui::Key::Escape)) || resp.clicked_elsewhere() {
        ui.memory_mut(|m| m.close_popup());
    }
}

/// Список під кнопкою, вирівняний за її лівим краєм, із заданою шириною (`.cfgpop`: 290, поля 4). Не закривається від кліків усередині нього (перемикачі, мітки):
/// лише клік поза ним і поза кнопкою чи Esc.
/// Пункти, що мають закривати список, роблять це самі (`close_popup`).
fn pop_left_keep(ui: &egui::Ui, resp: &egui::Response, id: &str, width: f32, add: impl FnOnce(&mut egui::Ui)) {
    let pid = ui.make_persistent_id(id);
    if resp.clicked() {
        ui.memory_mut(|m| m.toggle_popup(pid));
    }
    if !ui.memory(|m| m.is_popup_open(pid)) {
        return;
    }
    let frame = egui::Frame::popup(ui.style()).inner_margin(egui::Margin::same(4));
    let inner = width - frame.total_margin().sum().x;
    let area = egui::Area::new(pid).kind(egui::UiKind::Popup).order(egui::Order::Foreground).fixed_pos(resp.rect.left_bottom() + vec2(0.0, 6.0)).show(ui.ctx(), |ui| {
        frame.show(ui, |ui| {
            menu_style(ui);
            ui.set_min_width(inner);
            ui.set_max_width(inner);
            add(ui);
        });
    });
    let outside = ui.input(|i| i.pointer.any_click() && i.pointer.interact_pos().is_some_and(|p| !area.response.rect.contains(p) && !resp.rect.contains(p)));
    if ui.input(|i| i.key_pressed(egui::Key::Escape)) || outside {
        ui.memory_mut(|m| m.close_popup());
    }
}

/// Рядок вибору конфігурації (`.cfg-row`): значок 16, назва (вага 500) і приглушений рядок під нею (відступ 24); вибраний —
/// заливка 15 % з кільцем 26 %; праворуч зелений ▶ (з'являється при наведенні й на вибраному) запускає саме цю конфігурацію.
/// Повертає (вибрати, запустити).
fn cfg_row(ui: &mut egui::Ui, icon: &str, title: &str, sub: &str, on: bool) -> (bool, bool) {
    let w = ui.available_width();
    let go_w = 34.0;
    let tg = ui.painter().layout(title.to_string(), ipw(13.0, 500), TEXT, w - 20.0 - 24.0 - go_w);
    let sg = ui.painter().layout(sub.to_string(), ip(12.5), MUTE, w - 20.0 - 24.0 - go_w);
    let title_h = tg.size().y.max(16.0);
    let (rect, _) = ui.allocate_exact_size(vec2(w, 6.0 + title_h + 1.0 + sg.size().y.max(12.0 * 1.35) + 6.0), Sense::hover());
    let go_r = Rect::from_min_max(pos2(rect.right() - go_w, rect.top()), rect.right_bottom());
    let main_r = Rect::from_min_max(rect.left_top(), pos2(go_r.left(), rect.bottom()));
    let main = ui.interact(main_r, ui.id().with(("cfg-main", title)), Sense::click());
    let go = ui.interact(go_r, ui.id().with(("cfg-go", title)), Sense::click());
    main.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::RadioButton, true, on, format!("{title}: {sub}")));
    go.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, format!("Запустити «{title}»")));
    let hov = main.hovered() || go.hovered();
    let hl = rect.shrink2(vec2(2.0, 1.0));
    if on {
        ui.painter().rect(hl, CornerRadius::same(8), over_color(PANEL, Color32::WHITE, 0.15), Stroke::new(1.0_f32, over_color(PANEL, Color32::WHITE, 0.26)), StrokeKind::Inside);
    } else if hov {
        ui.painter().rect_filled(hl, CornerRadius::same(8), over_color(PANEL, Color32::WHITE, 0.08));
    }
    let top = rect.top() + 6.0;
    icons::paint(ui, Rect::from_min_size(pos2(rect.left() + 10.0, top + (title_h - 16.0) / 2.0), vec2(16.0, 16.0)), icon, if on { TEXT } else { MUTE });
    ui.painter().galley(pos2(rect.left() + 34.0, top + (title_h - tg.size().y) / 2.0), tg, TEXT);
    ui.painter().galley(pos2(rect.left() + 34.0, top + title_h + 1.0), sg, MUTE);
    if hov || on {
        icons::paint(ui, Rect::from_center_size(go_r.center(), vec2(12.0, 12.0)), "play", if go.hovered() { OK } else { OK.gamma_multiply(0.85) });
    }
    (main.clicked(), go.clicked())
}

/// Приклад тексту для попереднього перегляду на сторінці «Перенесення рядків».
const WRAP_SAMPLE: &str = "Мандрівник дістався перекладацького містечка наприкінці осені, і там на нього чекав старий друг, якого він не бачив багато років.";

impl App {
    /// Панель «Копіювати…»: що брати (оригінал, переклад, ключ, № рядка), у якому вигляді (рядками, таблицею, для ШІ), що вийде, кнопка «Копіювати».
    /// Вибір запам'ятовується між запусками.
    fn copy_panel_ui(&mut self, ctx: &egui::Context) {
        let Some((pos, f, rows)) = self.copy_win.clone() else { return };
        let n = rows.len();
        let mut opts = self.st.copy_opts;
        let mut go = false;
        let preview = {
            let few: Vec<usize> = rows.iter().copied().take(3).collect();
            let mut t = self.st.rows_copy_text(f, &few, &opts);
            if opts.fmt == 2 {
                // для ШІ в перегляді показуємо лише список, без довгої інструкції
                if let Some(i) = t.find("\n\n") {
                    t = t[i + 2..].to_string();
                }
            }
            let t = t.trim_end().to_string();
            if n > 3 { format!("{t}\n… ще {}", n - 3) } else { t }
        };
        let area = egui::Area::new(egui::Id::new("copy-panel")).order(egui::Order::Foreground).fixed_pos(pos).constrain(true).show(ctx, |ui| {
            egui::Frame::new().fill(PANEL).stroke(Stroke::new(1.0_f32, EDGE)).corner_radius(CornerRadius::same(R3)).shadow(ctx.style().visuals.popup_shadow).inner_margin(egui::Margin::same(6)).show(ui, |ui| {
                menu_style(ui);
                ui.set_width(340.0);
                inbox_head(ui, "ЩО");
                for (on, label) in [(&mut opts.orig, "Оригінал"), (&mut opts.tr, "Переклад"), (&mut opts.key, "Ключ"), (&mut opts.num, "№ рядка")] {
                    if menu_item_m(ui, "", label, "", true, if *on { 2 } else { 3 }).clicked() {
                        *on = !*on;
                    }
                }
                menu_sep(ui);
                inbox_head(ui, "ЯК");
                let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::hover());
                let seg = Rect::from_min_max(pos2(rect.left() + 6.0, rect.top() + 4.0), pos2(rect.right() - 6.0, rect.bottom() - 4.0));
                let third = seg.width() / 3.0;
                ui.painter().rect_stroke(seg, CornerRadius::same(8), Stroke::new(1.0_f32, LINE), StrokeKind::Inside);
                for (i, text) in ["Рядками", "Таблицею", "Для ШІ"].into_iter().enumerate() {
                    let r = Rect::from_min_size(pos2(seg.left() + i as f32 * third, seg.top()), vec2(third, seg.height()));
                    let resp = ui.interact(r, ui.id().with(("copy-fmt", i)), Sense::click());
                    resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::RadioButton, true, opts.fmt as usize == i, text));
                    let on = opts.fmt as usize == i;
                    if on {
                        ui.painter().rect_filled(r.shrink(1.0), CornerRadius::same(7), over_color(PANEL, Color32::WHITE, 0.12));
                    } else if resp.hovered() {
                        ui.painter().rect_filled(r.shrink(1.0), CornerRadius::same(7), over_color(PANEL, Color32::WHITE, 0.06));
                    }
                    let g = ui.painter().layout_no_wrap(text.to_string(), ip(12.5), if on { TEXT } else { MUTE });
                    ui.painter().galley(r.center() - g.size() / 2.0, g, if on { TEXT } else { MUTE });
                    if resp.clicked() {
                        opts.fmt = i as u8;
                    }
                }
                menu_sep(ui);
                inbox_head(ui, "ВИЙДЕ");
                egui::Frame::new().fill(BG).stroke(Stroke::new(1.0_f32, LINE)).corner_radius(CornerRadius::same(8)).inner_margin(egui::Margin::symmetric(10, 7)).outer_margin(egui::Margin::symmetric(8, 2)).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    let shown = if preview.is_empty() { "Оберіть, що копіювати".to_string() } else { preview.clone() };
                    ui.add(egui::Label::new(RichText::new(shown).monospace().size(crate::theme::snap(11.5)).color(MUTE)).wrap());
                });
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.add_space(8.0);
                    let enabled = opts.orig || opts.tr || opts.key || opts.num;
                    let label = format!("Копіювати {} {}", n, transly_core::plural::plural_form(n as i64, ["рядок", "рядки", "рядків"]));
                    let b = ui.add_enabled(enabled, egui::Button::new(RichText::new(label).color(Color32::WHITE)).fill(accent_solid()).min_size(vec2(0.0, 28.0)));
                    go = b.clicked();
                    ui.add_space(6.0);
                    ui.label(RichText::new("вибір запам'ятається").size(crate::theme::snap(11.5)).color(MUTE));
                });
                ui.add_space(4.0);
            });
        });
        if opts != self.st.copy_opts {
            self.st.copy_opts = opts;
            opts.save();
        }
        if go {
            let text = self.st.rows_copy_text(f, &rows, &opts);
            ctx.copy_text(text);
            self.message = format!("Скопійовано: {} {}", n, transly_core::plural::plural_form(n as i64, ["рядок", "рядки", "рядків"]));
            self.copy_win = None;
        } else if (ctx.input(|i| i.pointer.any_pressed()) && !area.response.contains_pointer()) || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.copy_win = None;
        }
    }

    /// Меню правого кліка на рядках: копіювання (оригінали, переклади, пари, таблиця, для перевірки ШІ) і масові дії над тими самими рядками.
    fn row_menu_ui(&mut self, ctx: &egui::Context) {
        let Some((pos, f, rows)) = self.row_menu.clone() else { return };
        let n = rows.len();
        let mut act: Option<u8> = None;
        let term_pair = self.row_menu_term.clone();
        let area = egui::Area::new(egui::Id::new("row-menu")).order(egui::Order::Foreground).fixed_pos(pos).constrain(true).show(ctx, |ui| {
            egui::Frame::new().fill(PANEL).stroke(Stroke::new(1.0_f32, EDGE)).corner_radius(CornerRadius::same(R3)).shadow(ctx.style().visuals.popup_shadow).inner_margin(egui::Margin::same(6)).show(ui, |ui| {
                menu_style(ui);
                ui.set_min_width(300.0);
                if let Some((en, uk)) = &term_pair {
                    let a = self.term_menu_items(ui, en, uk);
                    if a != 0 {
                        act = Some(30 + a);
                    }
                    menu_sep(ui);
                }
                inbox_head(ui, &format!("{} {}", n, transly_core::plural::plural_form(n as i64, ["рядок", "рядки", "рядків"])));
                if mi(ui, "Копіювати…", true).on_hover_text("Що саме копіювати (оригінал, переклад, ключ, номер) і в якому вигляді; вибір запам'ятовується").clicked() {
                    act = Some(0);
                }
                menu_sep(ui);
                for (i, label) in ["Надіслати", "Вичитати", "Підставити з пам’яті"].iter().enumerate() {
                    if mi(ui, *label, true).clicked() {
                        act = Some(10 + i as u8);
                    }
                }
                // системний рядок: гра бере його як є, він «затверджений» без перекладу й не заповнюється повторами та пам'яттю
                let (sys_n, plain_n) = rows.iter().fold((0usize, 0usize), |(s, p), r| if self.st.is_system_row(f, *r) { (s + 1, p) } else { (s, p + 1) });
                if mi(ui, format!("Системний: лишити як в оригіналі  ({plain_n})"), plain_n > 0).on_hover_text("Рядок затверджується без перекладу: гра використовує його як є, він не рахується недоробленим, не заповнюється повторами чи пам'яттю. Рядки, де вже є переклад, пропускаються").clicked() {
                    act = Some(14);
                }
                if sys_n > 0 && mi(ui, format!("Повернути системні в роботу  ({sys_n})"), true).clicked() {
                    act = Some(15);
                }
                // підказки для порожніх рядків усього файлу (повтори, пам'ять, знайомі слова): вікно з порогом довіри
                let has_empty = self.st.file_progress().get(f).is_some_and(|(total, done)| total > done);
                if mi(ui, "Прийняти підказки…", has_empty).on_hover_text("Переклад для порожніх рядків файлу з повторів, пам'яті й знайомих слів: оберіть, від скількох відсотків довіри приймати").clicked() {
                    act = Some(13);
                }
                menu_sep(ui);
                let run_label = match self.st.play_hero().and_then(|h| self.st.actors().into_iter().find(|(id, _)| *id == h.actor).map(|(_, n)| n)) {
                    Some(name) => format!("Запустити гру звідси  ({name})"),
                    None => "Запустити гру звідси".to_string(),
                };
                if mi(ui, run_label, n >= 1).on_hover_text("Гра починається з цього рядка; персонажа вибирають біля кнопки «Запустити»").clicked() {
                    act = Some(40);
                }
                menu_sep(ui);
                let all = self.st.visible_all(f).len();
                if mi(ui, format!("Виділити всі рядки  ({all})   Ctrl+A"), all > n).on_hover_text("Усі рядки, видимі за поточним фільтром і пошуком у цьому файлі").clicked() {
                    act = Some(21);
                }
                if mi(ui, "Зняти виділення", n > 1 || !self.checked.1.is_empty()).clicked() {
                    act = Some(20);
                }
            });
        });
        let outside = ctx.input(|i| i.pointer.any_pressed()) && !area.response.contains_pointer();
        if act.is_some() || outside || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.row_menu = None;
            self.row_menu_term = None;
        }
        match act {
            Some(k @ 31..=37) => {
                let (en, uk) = term_pair.unwrap_or_default();
                // 36 (поле в меню) і 37 (відомий переклад): переклад узято з меню, додаємо одразу
                if k >= 36 {
                    let picked = ctx.data_mut(|d| d.get_temp::<String>(egui::Id::new("term-picked"))).unwrap_or_default();
                    self.term_act(2, en, picked);
                } else {
                    self.term_act(k - 30, en, uk);
                }
            }
            Some(0) => self.copy_win = Some((pos, f, rows.clone())),
            Some(10) | Some(11) => {
                let set: std::collections::HashSet<usize> = rows.iter().copied().collect();
                self.message = self.st.bulk_rows(f, &set, act == Some(11));
                self.checked.1.clear();
                self.draft_for = None;
            }
            Some(12) => {
                let set: std::collections::HashSet<usize> = rows.iter().copied().collect();
                self.message = self.st.bulk_memory(f, &set);
                self.checked.1.clear();
            }
            Some(13) => self.hints_open = true,
            Some(14) | Some(15) => {
                let set: std::collections::HashSet<usize> = rows.iter().copied().collect();
                self.message = self.st.set_system(f, &set, act == Some(14));
                self.checked.1.clear();
                self.draft_for = None;
            }
            Some(20) => self.checked.1.clear(),
            Some(21) => self.checked = (f, self.st.visible_all(f).into_iter().collect()),
            Some(40) => {
                if let Some(r) = rows.first().copied() {
                    self.run_from(f, r);
                }
            }
            _ => {}
        }
    }

    /// Записує недіслане набране в полі редагування чернеткою рядка (стан «чернетка»), якщо воно відрізняється від завантаженого і збереженого досі.
    /// Зберігає набране в полі перекладу продовження опису (якщо воно змінилося й рядок ніхто не правив ззовні).
    fn flush_cont(&mut self) {
        if let Some((f, r, loaded, cur)) = self.cont_buf.take() {
            if cur != loaded && self.st.target_of(f, r) == loaded {
                self.st.edit(f, r, &cur);
                self.cont_buf = Some((f, r, cur.clone(), cur));
            } else {
                self.cont_buf = Some((f, r, loaded, cur));
            }
        }
    }

    fn flush_draft(&mut self) {
        self.flush_cont();
        if !self.dr_edit {
            return;
        }
        if let Some((f, r)) = self.dr {
            if self.draft != self.dr_loaded && self.st.target_of(f, r) == self.dr_loaded {
                self.st.edit(f, r, &self.draft.clone());
                self.dr_loaded = self.draft.clone();
            }
        }
    }

    /// Стежить за набраним у полі: через секунду після останньої зміни текст стає чернеткою рядка, щоб його не втратити.
    fn track_draft(&mut self, ctx: &egui::Context) {
        if !self.dr_edit || self.dr.is_none() || self.draft_for != self.dr {
            return;
        }
        if self.draft != self.dr_prev {
            self.dr_prev = self.draft.clone();
            self.dr_touch = Some(std::time::Instant::now());
        }
        if let Some(t) = self.dr_touch {
            if t.elapsed() >= DRAFT_IDLE {
                self.flush_draft();
                self.dr_touch = None;
            } else {
                ctx.request_repaint_after(DRAFT_IDLE + std::time::Duration::from_millis(50));
            }
        }
    }

    /// Меню кнопки «Збірка» (`#cfgpop`): стан останньої збірки й «Налаштувати збірку…».
    fn build_menu(&mut self, ui: &mut egui::Ui) {
        use state::BuildStatus;
        inbox_head(ui, "Остання збірка");
        let status = self.st.build_status();
        let (tone, icon, title, lines): (Color32, &str, &str, Vec<(String, Color32)>) = match &status {
            BuildStatus::Never => (WARN, "file", "Збірки ще не було", vec![("Тут буде видно, чи зібраний переклад актуальний".into(), MUTE)]),
            BuildStatus::Fresh { when } => (OK, "check", "Збірка свіжа", vec![(when.clone(), MUTE), ("Після неї нічого не змінювалось".into(), MUTE)]),
            BuildStatus::Stale { when, changed, .. } => (WARN, "warn", "Збірка застаріла", vec![(when.clone(), MUTE), (changed.clone(), WARN)]),
        };
        // `.bs`: колонки 40 + 1fr, проміжок 12, відступи 6 12 8; плитка 40×40 (r12) із заливкою 14 % кольору стану
        let text_w = ui.available_width() - 24.0 - 40.0 - 12.0;
        let tg = ui.painter().layout(title.to_string(), ipw(13.0, 500), TEXT, text_w);
        let lg: Vec<_> = lines.iter().map(|(t, c)| (ui.painter().layout(t.clone(), ip(12.5), *c, text_w), *c)).collect();
        let body_h = tg.size().y + lg.iter().map(|(g, _)| 2.0 + g.size().y).sum::<f32>();
        let (blk, _) = ui.allocate_exact_size(vec2(ui.available_width(), 6.0 + body_h.max(40.0) + 8.0), Sense::hover());
        let tile = Rect::from_min_size(pos2(blk.left() + 12.0, blk.top() + 6.0), vec2(40.0, 40.0));
        ui.painter().rect_filled(tile, CornerRadius::same(12), over_color(PANEL, tone, 0.14));
        icons::paint(ui, Rect::from_center_size(tile.center(), vec2(20.0, 20.0)), icon, tone);
        let mut y = blk.top() + 6.0;
        let x = tile.right() + 12.0;
        let th = tg.size().y;
        ui.painter().galley(pos2(x, y), tg, TEXT);
        y += th;
        for (g, _) in lg {
            y += 2.0;
            let h = g.size().y;
            ui.painter().galley(pos2(x, y), g, MUTE);
            y += h;
        }
        if let BuildStatus::Stale { rows, .. } = &status {
            let (br, _) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::hover());
            let mut bx = br.left() + 12.0 + 40.0 + 12.0;
            let mut build_now = false;
            let mut show = false;
            let mut place = |ui: &mut egui::Ui, label: &str, primary: bool| -> bool {
                let g = ui.painter().layout_no_wrap(label.to_string(), ipw(12.5, 500), Color32::WHITE);
                let r = Rect::from_min_size(pos2(bx, br.top() + 2.0), vec2(g.size().x + 22.0, 26.0));
                bx += r.width() + 8.0;
                let resp = ui.interact(r, ui.id().with(("bs", label)), Sense::click());
                resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, label));
                let fill = if primary { if resp.hovered() { theme::accent_hover() } else { theme::accent_solid() } } else if resp.hovered() { BTN_HOVER } else { BTN };
                ui.painter().rect(r, CornerRadius::same(8), fill, Stroke::new(1.0_f32, if primary { Color32::TRANSPARENT } else { LINE }), StrokeKind::Inside);
                ui.painter().galley(pos2(r.left() + 11.0, r.center().y - g.size().y / 2.0), g, if primary { Color32::WHITE } else { TEXT });
                resp.clicked()
            };
            build_now |= place(ui, "Зібрати зараз", true);
            show |= place(ui, "Що змінилося", false);
            if build_now {
                self.build_win = Some(self.st.build_defaults());
                ui.memory_mut(|m| m.close_popup());
            }
            if show {
                self.message = self.st.show_rows("Змінено після збірки", rows);
                ui.memory_mut(|m| m.close_popup());
            }
        }
        menu_sep(ui);
        menu_sep(ui);
        if inbox_item(ui, None, "Налаштувати збірку…", "").clicked() {
            self.build_win = Some(self.st.build_defaults());
            ui.memory_mut(|m| m.close_popup());
        }
    }

    /// Меню кнопки «Запустити» (`#runpop`): що запускати (гра з початку чи поточна сцена) і за якого персонажа.
    fn run_menu(&mut self, ui: &mut egui::Ui) {
        let items = [("Гра з початку", "Переклад із чернетками, для тестування", "game"), ("З поточної сцени", "Де видно цей рядок", "flag")];
        let mut run = None;
        for (i, (name, sub, ic)) in items.iter().enumerate() {
            let idx = i + 1;
            let (pick, go) = cfg_row(ui, ic, name, sub, self.run_cfg == idx);
            if pick {
                self.run_cfg = idx;
                ui.memory_mut(|m| m.close_popup());
            }
            if go {
                self.run_cfg = idx;
                run = Some(idx);
                ui.memory_mut(|m| m.close_popup());
            }
        }
        // персонаж, за якого починається гра (для «Поточна сцена»): список розкривається тут, щоб його можна було вибрати й без відкритого рядка в сцені
        let actors = self.st.actors();
        if !actors.is_empty() {
            menu_sep(ui);
            let hero_name = self.st.play_hero().and_then(|h| actors.iter().find(|(id, _)| *id == h.actor).map(|(_, n)| n.clone())).unwrap_or_else(|| "Як у грі".into());
            let open_id = egui::Id::new("cfg-hero-open");
            let open = ui.data(|d| d.get_temp::<bool>(open_id)).unwrap_or(false);
            if inbox_item(ui, Some("flag"), "Персонаж", &hero_name).clicked() {
                ui.data_mut(|d| d.insert_temp(open_id, !open));
            }
            if open {
                self.hero_menu(ui, &actors);
            }
        }
        if run.is_some() {
            self.run_selected();
        }
    }
}

/// Заголовок розділу в списку (`.pj-h`): відступи 6 зверху, 2 знизу, 10 ліворуч, 12 пікселів, приглушений.
/// Пункт нижнього рядка: значок 13 px і текст 11 px, відступ 5 по боках, підсвітка при наведенні.
fn status_chip(ui: &mut egui::Ui, icon: &str, text: &str, ink: Color32, name: &str) -> egui::Response {
    status_chip_with(ui, |ui, c| icons::paint(ui, Rect::from_center_size(c, vec2(13.0, 13.0)), icon, ink), text, ink, name)
}

/// Те саме зі своїм значком (наприклад, значок стану з єдиної системи).
fn status_chip_with(ui: &mut egui::Ui, paint_icon: impl FnOnce(&egui::Ui, egui::Pos2), text: &str, ink: Color32, name: &str) -> egui::Response {
    let g = ui.painter().layout_no_wrap(text.to_string(), ip(11.0), ink);
    let (r, resp) = ui.allocate_exact_size(vec2(g.size().x + 10.0 + 13.0 + 5.0, 20.0), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, name));
    if resp.hovered() {
        ui.painter().rect_filled(r, CornerRadius::same(crate::theme::R2), GHOST_HOVER);
    }
    paint_icon(ui, pos2(r.left() + 5.0 + 6.5, r.center().y));
    ui.painter().galley(pos2(r.left() + 5.0 + 13.0 + 5.0, r.center().y - g.size().y / 2.0), g, ink);
    resp
}

fn inbox_head(ui: &mut egui::Ui, text: &str) {
    let g = ui.painter().layout_no_wrap(text.to_string(), ip(12.5), MUTE);
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 6.0 + g.size().y + 2.0), Sense::hover());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, true, text));
    ui.painter().galley(pos2(r.left() + 10.0, r.top() + 6.0), g, MUTE);
}

/// Пункт списку сповіщень (`.cfgpop button`): відступи 8×10, назва (вага 500) зі значком 16 і приглушений рядок під нею (12 пікселів, міжрядкова 1,35).
fn inbox_item(ui: &mut egui::Ui, icon: Option<&str>, title: &str, sub: &str) -> egui::Response {
    let w = ui.available_width();
    let lead = if icon.is_some() { 16.0 + 8.0 } else { 0.0 };
    let tg = ui.painter().layout(title.to_string(), ipw(13.0, 500), TEXT, w - 20.0 - lead);
    let sg = (!sub.is_empty()).then(|| ui.painter().layout(sub.to_string(), ip(12.5), MUTE, w - 20.0));
    let title_h = tg.size().y.max(16.0);
    let sub_h = sg.as_ref().map_or(0.0, |g| 2.0 + g.size().y.max(12.0 * 1.35));
    let (rect, resp) = ui.allocate_exact_size(vec2(w, 8.0 + title_h + sub_h + 8.0), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, if sub.is_empty() { title.to_string() } else { format!("{title}: {sub}") }));
    if resp.hovered() {
        ui.painter().rect_filled(rect, CornerRadius::same(8), over_color(PANEL, Color32::WHITE, 0.07));
    }
    let top = rect.top() + 8.0;
    if let Some(ic) = icon {
        icons::paint(ui, Rect::from_min_size(pos2(rect.left() + 10.0, top + (title_h - 16.0) / 2.0), vec2(16.0, 16.0)), ic, MUTE);
    }
    ui.painter().galley(pos2(rect.left() + 10.0 + lead, top + (title_h - tg.size().y) / 2.0), tg, TEXT);
    if let Some(g) = sg {
        ui.painter().galley(pos2(rect.left() + 10.0 + lead, top + title_h + 2.0), g, MUTE);
    }
    resp
}

/// Пункт меню: один рядок, ліворуч колонка під значок, сполучення клавіш простим сірим текстом справа.
fn menu_item(ui: &mut egui::Ui, icon: &str, title: &str, key: &str, enabled: bool) -> egui::Response {
    menu_item_m(ui, icon, title, key, enabled, 0)
}

/// Те саме зі станом пункту: `mark` 1 — поточний, 2 — увімкнено (обидва з галочкою), 3 — вимкнено (без значка).
fn menu_item_m(ui: &mut egui::Ui, icon: &str, title: &str, key: &str, enabled: bool, mark: u8) -> egui::Response {
    let w = ui.available_width();
    let tg = ui.painter().layout_no_wrap(title.to_string(), ip(13.0), if enabled { TEXT } else { DIM });
    let kg = ui.painter().layout_no_wrap(key.to_string(), ip(12.5), if enabled { MUTE } else { DIM });
    let need = 12.0 + 28.0 + tg.size().x + if key.is_empty() { 0.0 } else { 28.0 + kg.size().x } + 14.0;
    let (rect, resp) = ui.allocate_exact_size(vec2(w.max(need), 32.0), if enabled { Sense::click() } else { Sense::hover() });
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, title));
    if enabled && resp.hovered() {
        ui.painter().rect_filled(rect.shrink2(vec2(4.0, 1.0)), CornerRadius::same(8), over_color(PANEL, Color32::WHITE, 0.07));
    }
    let c = pos2(rect.left() + 12.0 + 8.0, rect.center().y);
    // галочка — поточний режим чи увімкнений прапорець; інакше значок дії (якщо є)
    if mark == 1 || mark == 2 {
        icons::paint(ui, Rect::from_center_size(c, vec2(14.0, 14.0)), "check", TEXT);
    } else if !icon.is_empty() && mark == 0 {
        icons::paint(ui, Rect::from_center_size(c, vec2(16.0, 16.0)), icon, if enabled { MUTE } else { DIM });
    }
    ui.painter().galley(pos2(rect.left() + 12.0 + 28.0, rect.center().y - tg.size().y / 2.0), tg, TEXT);
    if !key.is_empty() {
        ui.painter().galley(pos2(rect.right() - 14.0 - kg.size().x, rect.center().y - kg.size().y / 2.0), kg, MUTE);
    }
    resp
}

/// Розділ меню: лише лінія між групами (заголовків груп немає).
fn menu_group(ui: &mut egui::Ui, first: bool) {
    if !first {
        menu_sep(ui);
    }
}

/// Рядок підменю, оформлений як решта пунктів меню (значок у колонці, назва, стрілка там, де в інших сполучення клавіш).
fn submenu_row(ui: &mut egui::Ui, icon: &str, title: &str, add: impl FnOnce(&mut egui::Ui)) {
    let text_color = ui.visuals().override_text_color;
    ui.scope(|ui| {
        {
            // власний текст і стрілку егуі робимо прозорими (малюємо свої), а вкладений список повертає звичайний колір тексту
            let v = ui.visuals_mut();
            for w in [&mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active, &mut v.widgets.open] {
                w.weak_bg_fill = Color32::TRANSPARENT;
                w.bg_fill = Color32::TRANSPARENT;
                w.fg_stroke = Stroke::new(1.0_f32, Color32::TRANSPARENT);
            }
            v.override_text_color = Some(Color32::TRANSPARENT);
        }
        let sp = ui.spacing_mut();
        sp.button_padding = vec2(40.0, 0.0);
        sp.interact_size.y = 32.0;
        let r = ui.menu_button(title, |ui| {
            ui.visuals_mut().override_text_color = text_color;
            add(ui);
        });
        let rect = r.response.rect;
        if r.response.hovered() || r.inner.is_some() {
            ui.painter().rect_filled(Rect::from_min_max(pos2(rect.left() + 4.0, rect.top() + 1.0), pos2(rect.right() - 4.0, rect.bottom() - 1.0)), CornerRadius::same(8), over_color(PANEL, Color32::WHITE, 0.07));
        }
        icons::paint(ui, Rect::from_center_size(pos2(rect.left() + 20.0, rect.center().y), vec2(16.0, 16.0)), icon, MUTE);
        let tg = ui.painter().layout_no_wrap(title.to_string(), ip(13.0), TEXT);
        ui.painter().galley(pos2(rect.left() + 40.0, rect.center().y - tg.size().y / 2.0), tg, TEXT);
        icons::paint(ui, Rect::from_center_size(pos2(rect.right() - 20.0, rect.center().y), vec2(12.0, 12.0)), "right", MUTE);
    });
}

/// Вигляд випадних меню, як `.mdd`/`.mi` у вебі: ширина від 260, пункти без проміжків, наведення — біле 7 %, без рамок і заливки.
pub(crate) fn menu_style(ui: &mut egui::Ui) {
    ui.set_min_width(260.0);
    let sp = ui.spacing_mut();
    sp.item_spacing = vec2(0.0, 0.0);
    sp.button_padding = vec2(12.0, 7.0);
    sp.interact_size.y = 32.0;
    let v = ui.visuals_mut();
    for w in [&mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active, &mut v.widgets.open] {
        w.weak_bg_fill = Color32::TRANSPARENT;
        w.bg_fill = Color32::TRANSPARENT;
        w.bg_stroke = Stroke::NONE;
        w.corner_radius = CornerRadius::same(8);
    }
    v.widgets.hovered.weak_bg_fill = over_color(PANEL, Color32::WHITE, 0.07);
    v.widgets.hovered.bg_fill = over_color(PANEL, Color32::WHITE, 0.07);
    v.widgets.open.weak_bg_fill = over_color(PANEL, Color32::WHITE, 0.07);
    // вибраний пункт: ледь помітна заливка кольору теми й текст кольору теми (а не суцільна яскрава смуга)
    v.selection.bg_fill = over_color(PANEL, accent(), 0.16);
    v.selection.stroke = Stroke::new(1.0_f32, accent_text());
}

/// Розділювач у меню (`.msep`): лінія 1 `#43454a`, поля 5 зверху й знизу, 8 з боків.
pub(crate) fn menu_sep(ui: &mut egui::Ui) {
    ui.add_space(5.0);
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
    ui.painter().hline((r.left() + 8.0)..=(r.right() - 8.0), r.center().y, Stroke::new(1.0_f32, crate::theme::MENU_SEP));
    ui.add_space(5.0);
}

/// Пункт меню (`.mi`): висота 32, відступи 12; ліворуч назва, праворуч сполучення клавіш приглушене. «Назва  (Ctrl+K)» розкладається на назву й сполучення.
pub(crate) fn mi(ui: &mut egui::Ui, label: impl AsRef<str>, enabled: bool) -> egui::Response {
    let label = label.as_ref();
    let (name, sc) = match label.rfind("  (") {
        Some(i) if label.ends_with(')') => (&label[..i], &label[i + 3..label.len() - 1]),
        _ => (label, ""),
    };
    let ng = ui.painter().layout_no_wrap(name.to_string(), ip(12.5), if enabled { TEXT } else { DIM });
    let sg = ui.painter().layout_no_wrap(sc.to_string(), ip(12.5), MUTE);
    let w = (24.0 + ng.size().x + if sc.is_empty() { 0.0 } else { 24.0 + sg.size().x }).max(ui.available_width());
    let (rect, resp) = ui.allocate_exact_size(vec2(w, 32.0), if enabled { Sense::click() } else { Sense::hover() });
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, label));
    if enabled && resp.hovered() {
        ui.painter().rect_filled(rect, CornerRadius::same(8), over_color(PANEL, Color32::WHITE, 0.07));
    }
    ui.painter().galley(pos2(rect.left() + 12.0, rect.center().y - ng.size().y / 2.0), ng, if enabled { TEXT } else { DIM });
    if !sc.is_empty() {
        ui.painter().galley(pos2(rect.right() - 12.0 - sg.size().x, rect.center().y - sg.size().y / 2.0), sg, MUTE);
    }
    resp
}

/// Сторінка «Небезпечна зона» (спільна для обох вікон налаштувань): попередження й кнопка скидання з підтвердженням другим кліком. Повертає `true`, коли кнопку натиснуто.
fn danger_page(ui: &mut egui::Ui, armed: bool) -> bool {
    stshell::warn_banner(ui, true, "Скинути проєкт", "Видаляє весь переклад, глосарій та імпортовану пам’ять у цьому застосунку. Назва, колір і папка гри лишаються. Відновити неможливо: спершу збережіть проєкт у файл.");
    let label = if armed { "Так, видалити весь переклад" } else { "Скинути проєкт…" };
    let b = ui.add(egui::Button::new(RichText::new(label).color(if armed { Color32::WHITE } else { Color32::from_rgb(0xff, 0x9a, 0xa5) })).fill(if armed { BAD } else { BTN }).stroke(Stroke::new(1.0_f32, theme::over(BG, BAD, 0.60))).min_size(vec2(0.0, 28.0)));
    if armed {
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(300));
    }
    b.clicked()
}

/// Що натиснули на сторінці «Розширення».
#[derive(Default)]
struct ExtOut {
    install: Option<std::path::PathBuf>,
    toggle: Option<String>,
    remove: Option<String>,
    gloss: Option<(String, String)>,
    run: Option<Vec<transly_core::commands::ReplaceStep>>,
}

/// Сторінка «Розширення» (загальні налаштування): картки встановлених плагінів із станом, «Вимкнути/Увімкнути» й «Видалити», встановлення з теки чи файлу, глосарії й команди плагінів.
fn extensions_page(ui: &mut egui::Ui, rows: &[plugins::PluginRow], glossaries: &[(String, String, String)], cmds: &[transly_core::commands::PluginCommand], out: &mut ExtOut) {
    stshell::sub(ui, &format!("Встановлені · {}", rows.len()), glossaries.is_empty() && !cmds.iter().any(|c| c.action == "replace"), |ui| {
        for r in rows {
            egui::Frame::new().fill(crate::theme::DIALOG_BG).corner_radius(CornerRadius::same(R2)).inner_margin(egui::Margin::symmetric(10, 8)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    // значок 34: дві літери назви на тлі кольору теми
                    let (ic, _) = ui.allocate_exact_size(vec2(34.0, 34.0), Sense::hover());
                    ui.painter().rect_filled(ic, CornerRadius::same(R2), theme::over(BG, accent(), 0.22));
                    let initials: String = r.name.split_whitespace().filter_map(|w| w.chars().next()).take(2).collect::<String>().to_uppercase();
                    ui.painter().text(ic.center(), Align2::CENTER_CENTER, initials, ipw(12.5, 600), accent());
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 2.0;
                        let (txt, col) = match r.state {
                            "enabled" => ("працює", OK),
                            "disabled" => ("вимкнено", MUTE),
                            "incompatible" => ("несумісний", WARN),
                            "missing-dependency" => ("бракує залежності", WARN),
                            _ => ("помилка", BAD),
                        };
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(&r.name).font(ipw(12.5, 500)).color(TEXT));
                            ui.label(RichText::new(txt).size(crate::theme::snap(11.0)).color(col));
                        });
                        ui.label(RichText::new(format!("{}{} · {}", r.id, if r.builtin { " · вбудований" } else { "" }, r.version)).size(crate::theme::snap(11.0)).color(MUTE));
                        if let Some(w) = &r.reason {
                            ui.label(RichText::new(w).size(crate::theme::snap(11.0)).color(WARN));
                        }
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if !r.builtin && plain_button(ui, "Видалити").clicked() {
                            out.remove = Some(r.id.clone());
                        }
                        if plain_button(ui, if r.enabled { "Вимкнути" } else { "Увімкнути" }).clicked() {
                            out.toggle = Some(r.id.clone());
                        }
                    });
                });
            });
        }
        stshell::acts(ui, |ui| {
            if plain_button(ui, "Встановити з теки…").clicked() {
                out.install = rfd::FileDialog::new().set_title("Тека плагіна (з transly-plugin.json)").pick_folder();
            }
            if plain_button(ui, "Встановити з файлу…").clicked() {
                out.install = rfd::FileDialog::new().add_filter("Пакет плагіна", &["zip", "transly-plugin"]).pick_file();
            }
        });
    });
    if !glossaries.is_empty() {
        let last = !cmds.iter().any(|c| c.action == "replace");
        stshell::sub(ui, "Глосарії плагінів", last, |ui| {
            for (pid, gid, title) in glossaries {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(title).color(TEXT));
                    ui.label(RichText::new(pid).size(crate::theme::snap(11.0)).color(MUTE));
                    if plain_button(ui, "Додати терміни").clicked() {
                        out.gloss = Some((pid.clone(), gid.clone()));
                    }
                });
            }
        });
    }
    if cmds.iter().any(|c| c.action == "replace") {
        stshell::sub(ui, "Команди плагінів", true, |ui| {
            for c in cmds.iter().filter(|c| c.action == "replace") {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(&c.title).color(TEXT));
                    ui.label(RichText::new(&c.plugin_name).size(crate::theme::snap(11.0)).color(MUTE));
                    if plain_button(ui, "Виконати").clicked() {
                        out.run = c.steps.clone();
                    }
                });
            }
        });
    }
}

fn primary_button(ui: &mut egui::Ui, text: &str) -> egui::Response {
    ui.add(egui::Button::new(RichText::new(text).color(Color32::WHITE)).fill(accent_solid()).stroke(Stroke::new(1.0_f32, accent_hover())).min_size(vec2(0.0, 28.0)))
}

fn plain_button(ui: &mut egui::Ui, text: &str) -> egui::Response {
    ui.add(egui::Button::new(text).min_size(vec2(0.0, 28.0)))
}

impl eframe::App for App {
    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        let t = std::time::Instant::now();
        self.flush_draft();
        self.st.save_wait();
        if self.st.dirty {
            let _ = self.st.save_project();
        }
        perf_log(&format!("вихід: збереження {} мс", t.elapsed().as_millis()));
        self.st.release_game_lock();
        self.update_on_exit();
        if let (Some((w, h)), Some(p)) = (self.win_geom.0, window_geom_file()) {
            let _ = std::fs::create_dir_all(p.parent().unwrap_or(std::path::Path::new(".")));
            let _ = std::fs::write(p, format!("{} {} {}", w.round(), h.round(), u8::from(self.win_geom.1)));
        }
    }

    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.st.lock_heartbeat();
        // розмір вікна запам'ятовується лише поза розгорнутим станом, щоб після «відновити» вікно мало звичайний розмір
        let (rect, max) = ctx.input(|i| (i.viewport().inner_rect, i.viewport().maximized.unwrap_or(false)));
        if let Some(r) = rect.filter(|_| !max) {
            self.win_geom.0 = Some((r.width(), r.height()));
        }
        self.win_geom.1 = max;
        self.frame(ctx);
    }
}

impl App {
    /// Відкрито діалог: у вебі тоді жодне вікно не світиться («діалог не змінює робоче вікно, але гасить підсвітку»).
    pub(crate) fn any_dialog(&self) -> bool {
        self.keys_win
            || self.activity_win
            || self.tsync_win.is_some()
            || self.br_win.is_some()
            || self.merge_win.is_some()
            || self.rename_win.is_some()
            || self.groups_win.is_some()
            || self.import_win.is_some()
            || self.build_win.is_some()
            || self.hints_open
            || self.links_win.is_some()
            || self.settings.is_some()
            || self.app_set.is_some()
            || self.mine_win
            || self.search_win.is_some()
            || self.pic_view.is_some()
    }

    /// Вікно «світиться» (вибране в ньому кольору теми): воно робоче й ніякого діалогу відкрито немає.
    pub(crate) fn lit(&self, pane: Pane) -> bool {
        self.pane == pane && !self.any_dialog()
    }

    /// Клавіатурний фокус: кільце кольору теми 2 px навколо віджета, на який перейшли клавішею Tab (`:focus-visible`), і «робоче вікно» за місцем фокусу.
    fn focus_ring(&mut self, ctx: &egui::Context) {
        let tab = ctx.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Key { key: egui::Key::Tab, pressed: true, .. })));
        if ctx.input(|i| i.pointer.any_pressed()) {
            self.kb_nav = false;
        } else if tab {
            self.kb_nav = true;
        }
        let focused = ctx.memory(|m| m.focused());
        let Some(id) = focused else {
            self.last_focus = None;
            return;
        };
        let Some(resp) = ctx.read_response(id) else { return };
        // робоче вікно: фокус перейшов у панель
        if self.last_focus != Some(id) {
            self.last_focus = Some(id);
            if self.kb_nav {
                let rect_of = |name: &str| ctx.data(|d| d.get_temp::<Rect>(egui::Id::new(name)));
                let c = resp.rect.center();
                if rect_of("pane-left").is_some_and(|r| r.contains(c)) {
                    self.pane = self.left_pane_at(ctx, c);
                } else if rect_of("pane-right").is_some_and(|r| r.contains(c)) {
                    self.pane = Pane::Right;
                } else if rect_of("pane-centre").is_some_and(|r| r.contains(c)) {
                    self.pane = Pane::Centre;
                }
            }
        }
        // кільце — лише від клавіатури (клік його не вмикає), як `:focus-visible`
        if self.kb_nav {
            ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::new("focus-ring"))).rect_stroke(resp.rect.expand(1.0), CornerRadius::same(8), Stroke::new(2.0_f32, accent()), egui::StrokeKind::Outside);
        }
    }

    /// Один кадр інтерфейсу (окремо від `eframe`, щоб його можна було ганяти в тестах).
    /// Кадр із сторожем: повільні кадри (понад 250 мс) і автозбереження дописуються в `perf.log` поруч із налаштуваннями (`%LOCALAPPDATA%\\Transly`), щоб причину гальм можна було прочитати з файлу.
    fn frame(&mut self, ctx: &egui::Context) {
        let t = std::time::Instant::now();
        ctx.input_mut(|i| add_missing_ge(&mut i.events));
        self.frame_inner(ctx);
        let ms = t.elapsed().as_millis();
        if ms >= 250 {
            perf_log(&format!("кадр {ms} мс (рядків у файлі {}, вікно {:?})", self.st.file.map_or(0, |f| self.st.row_count(f)), ctx.screen_rect().size()));
        }
    }

    fn frame_inner(&mut self, ctx: &egui::Context) {
        theme::sync_weights(ctx);
        // шрифт гри для «Як у грі»: ставиться один раз для кожної відкритої гри
        let font_choice = self.st.fallback_font_choice();
        if self.game_font_for != self.st.dir || self.font_choice != font_choice {
            self.game_font_for = self.st.dir.clone();
            self.font_choice = font_choice;
            self.skin_cache = None;
            let (main, extras, system_first) = self.st.game_font_stack();
            theme::set_game_fonts(ctx, main, extras, system_first);
        }
        self.refresh_glyphs(ctx);
        // рядок, з якого пішли, чи режим, який покинули: недіслане набране лишається чернеткою (поле нижче перезавантажиться зі збереженого)
        if let Some(msg) = self.st.poll_build() {
            self.message = msg;
        }
        self.st.poll_gh_restore();
        if self.st.gh_restore_busy() {
            ctx.request_repaint_after(std::time::Duration::from_millis(if cfg!(test) { 200 } else { 150 }));
        }
        if self.st.game_running() {
            // гру можуть закрити поза застосунком: кнопка має це помітити
            ctx.request_repaint_after(std::time::Duration::from_millis(if cfg!(test) { 500 } else { 1000 }));
        }
        if self.st.building() {
            ctx.request_repaint_after(std::time::Duration::from_millis(if cfg!(test) { 500 } else { 100 }));
        }
        if self.dr_edit && (self.draft_for != self.dr || self.st.file.zip(self.st.row) != self.dr || !(self.focus && !self.scene_mode)) {
            self.flush_draft();
        }
        // ширини колонок цього кадру: закрита колонка не займає місця, і полотно розтягується
        let mut right_open = self.right_secs[usize::from(self.focus && !self.scene_mode)].iter().any(|b| *b);
        if !right_open {
            self.right_force = false;
        }
        // у вузькому вікні права колонка згортається до смужки, коли полотну (таблиці) лишається замало місця
        let win_w = ctx.screen_rect().width();
        let (pl, pr) = layout::panel_widths(win_w, self.left_open, right_open);
        let min_canvas = if self.focus || self.scene_mode { 420.0 } else { 600.0 };
        self.squeeze_right = right_open && !self.right_force && win_w - 34.0 - pl - pr - 6.0 < min_canvas;
        if self.squeeze_right {
            right_open = false;
        }
        self.squeeze_left = self.left_open && right_open && win_w - 34.0 - layout::panel_widths(win_w, true, true).0 - layout::panel_widths(win_w, true, true).1 - 6.0 < min_canvas;
        self.panel_w = layout::panel_widths(win_w, self.left_open && !self.squeeze_left, right_open);
        ctx.data_mut(|d| d.insert_temp(egui::Id::new("panel-w"), self.panel_w));
        self.focus_ring(ctx);
        // робоче вікно: куди клацнули в попередньому кадрі (прямокутники панелей запам'ятовують самі панелі)
        if let Some(p) = ctx.input(|i| if i.pointer.any_pressed() { i.pointer.interact_pos() } else { None }) {
            let rect_of = |name: &str| ctx.data(|d| d.get_temp::<Rect>(egui::Id::new(name)));
            if rect_of("pane-left").is_some_and(|r| r.contains(p)) {
                self.pane = self.left_pane_at(ctx, p);
            } else if rect_of("pane-right").is_some_and(|r| r.contains(p)) {
                self.pane = Pane::Right;
            } else if rect_of("pane-centre").is_some_and(|r| r.contains(p)) {
                self.pane = Pane::Centre;
            }
        }
        // автозбереження: не рідше за раз на 20 с, коли є зміни
        if self.st.dirty && self.last_save.elapsed().as_secs() >= 20 {
            let t = std::time::Instant::now();
            if let Err(e) = self.st.save_start() {
                self.message = e;
            }
            self.last_save = std::time::Instant::now();
            if t.elapsed().as_millis() >= 100 {
                perf_log(&format!("запуск автозбереження (копія даних) {} мс", t.elapsed().as_millis()));
            }
        }
        // кінець фонового збереження: повідомлення й рядок стану оновлюються, вікно ніколи не чекало диска
        if let Some(res) = self.st.save_poll() {
            match res {
                Ok(_) => self.message = "Автозбережено".into(),
                Err(e) => {
                    self.message = format!("Не вдалося зберегти проєкт: {e}");
                    perf_log(&format!("помилка збереження: {e}"));
                }
            }
        }
        if self.st.saving() {
            ctx.request_repaint_after(std::time::Duration::from_millis(if cfg!(test) { 500 } else { 100 }));
        }
        ctx.request_repaint_after(std::time::Duration::from_secs(5));
        // тло оболонки під картками й між ними
        ctx.layer_painter(egui::LayerId::background()).rect_filled(ctx.screen_rect(), CornerRadius::ZERO, GROUND);
        // підсвічення від значка проєкту (відтінок теми) на всьому тлі: еліпс 520×190 від верху вікна, згасає до нуля, як `.ide` у вебі (merge.css)
        glow(&ctx.layer_painter(egui::LayerId::background()), pos2(theme::glow_center().0, theme::glow_center().1), vec2(theme::GLOW_RADII.0, theme::GLOW_RADII.1), accent(), GROUND);
        self.st.begin_frame();
        self.hotkeys(ctx);
        let title = self.st.project.as_ref().map_or("Transly".to_string(), transly_core::projname::project_title);
        // поки відкрито налаштування проєкту, колір пробується на всьому застосунку одразу; скасували — повертається збережений
        let hue = match &self.settings {
            Some(v) => self.st.settings_preview(v).2,
            None => theme::project_hue(&title, self.st.project.as_ref().and_then(|p| p.settings.get("hue"))),
        };
        if theme::set_hue(hue) {
            theme::apply_style(ctx);
        }
        self.topbar(ctx);
        if self.chrome_own {
            self.window_edges(ctx);
        }
        self.st.remember_row();
        if let Some(after) = self.st.inbox_step(std::time::Duration::from_millis(6)) {
            if after.is_zero() {
                ctx.request_repaint();
            } else {
                ctx.request_repaint_after(after);
            }
        }
        self.statusbar(ctx);
        if self.legend_open {
            let screen = ctx.screen_rect();
            let r = egui::Area::new(egui::Id::new("legend-pop")).order(egui::Order::Foreground).pivot(Align2::RIGHT_BOTTOM).fixed_pos(pos2(screen.right() - 10.0, screen.bottom() - 34.0)).show(ctx, |ui| {
                egui::Frame::new().fill(DIALOG_BG).stroke(Stroke::new(1.0_f32, theme::EDGE)).corner_radius(CornerRadius::same(R2)).shadow(ctx.style().visuals.popup_shadow).inner_margin(egui::Margin::symmetric(6, 6)).show(ui, |ui| {
                    ui.set_width(330.0);
                    ui.label(RichText::new("ЗНАЧКИ").font(ipw(11.0, 600)).color(DIM));
                    ui.add_space(2.0);
                    // (назва, стан, примітка QA, копія: Some(true) пов'язана, Some(false) відв'язана)
                    let rows: [(&str, RowStatus, Option<bool>, Option<bool>); 8] = [
                        ("Без перекладу", RowStatus::Untranslated, None, None),
                        ("Чернетка", RowStatus::Draft, None, None),
                        ("Надіслано на вичитку", RowStatus::Sent, None, None),
                        ("Вичитано", RowStatus::Approved, None, None),
                        ("Помилка: гра покаже неправильно", RowStatus::Untranslated, Some(true), None),
                        ("Порада: можна покращити", RowStatus::Untranslated, Some(false), None),
                        ("Пов’язана копія: переклад береться з головного", RowStatus::Untranslated, None, Some(true)),
                        ("Відв’язана копія: власний переклад", RowStatus::Untranslated, None, Some(false)),
                    ];
                    for (name, st, mark, copy) in rows {
                        let (rr, _) = ui.allocate_exact_size(vec2(ui.available_width(), 28.0), Sense::hover());
                        match copy {
                            Some(linked) => paint_copy_icon(ui, pos2(rr.left() + 14.0, rr.center().y), linked),
                            None => paint_state(ui, pos2(rr.left() + 14.0, rr.center().y), st, mark),
                        }
                        ui.painter().text(pos2(rr.left() + 32.0, rr.center().y), Align2::LEFT_CENTER, name, ip(12.5), TEXT);
                    }
                });
            });
            // клік поза легендою закриває її
            if ctx.input(|i| i.pointer.any_pressed()) {
                if let Some(p) = ctx.input(|i| i.pointer.interact_pos()) {
                    let near_btn = Rect::from_min_max(pos2(screen.right() - 40.0, screen.bottom() - 30.0), screen.right_bottom()).contains(p);
                    if !r.response.rect.contains(p) && !near_btn {
                        self.legend_open = false;
                    }
                }
            }
            if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
                self.legend_open = false;
            }
        }
        self.settings_window(ctx);
        self.app_settings_window(ctx);
        self.relay_auto();
        self.update_window(ctx);
        self.pic_viewer(ctx);
        self.hints_window(ctx);
        self.links_window(ctx);
        self.build_window(ctx);
        self.import_window(ctx);
        self.groups_window(ctx);
        self.branches_window(ctx);
        self.merge_window(ctx);
        self.rename_window(ctx);
        self.term_sync_window(ctx);
        self.activity_window(ctx);
        self.keys_window(ctx);
        self.search_window(ctx);
        self.code_window(ctx);
        self.mine_window(ctx);
        self.lex_preview_window(ctx);
        self.lex_override_window(ctx);
        self.lex_form_window(ctx);
        self.toast_ui(ctx);
        // токен записується у сховище, коли його перестали набирати
        if self.token != self.token_stored && !ctx.wants_keyboard_input() {
            secret::save_token(&self.token);
            self.token_stored = self.token.clone();
        }
        if let Some(msg) = self.st.finish_sync() {
            self.message = msg;
        }
        // перехід між режимами: ліворуч рядки («Редагування»), сцени («Сцена») або файли (таблиця)
        let mode = if self.scene_mode { 2 } else { u8::from(self.focus) };
        if mode != self.was_edit {
            self.was_edit = mode;
            self.rail = [0, 1, 2][mode as usize];
        }
        self.strip(ctx);
        if self.left_open && !self.squeeze_left {
            self.left_panel(ctx);
        }
        self.right_panel(ctx);
        self.editor(ctx);
        if self.st.take_ghost_more() {
            ctx.request_repaint();
        }
        if self.st.words_pending() {
            ctx.request_repaint_after(std::time::Duration::from_millis(if cfg!(test) { 500 } else { 150 }));
        }
        self.track_draft(ctx);
        self.row_menu_ui(ctx);
        self.copy_panel_ui(ctx);
        self.term_keys(ctx);
        self.term_menu_ui(ctx);
        self.term_pop_ui(ctx);
        self.term_card_ui(ctx);
    }

    /// Клавіші: Ctrl+Enter — надіслати й перейти далі, Ctrl+S — зберегти, F2 — «Фокус», стрілки вгору/вниз — між рядками (поки не набирається текст).
    fn hotkeys(&mut self, ctx: &egui::Context) {
        use egui::{Key, KeyboardShortcut, Modifiers};
        // Ctrl+F: пошук у вікні, де ви працюєте (файли, рядки чи сцени ліворуч; у таблиці — поле в її заголовку)
        if !self.any_dialog() && ctx.input_mut(|i| i.consume_shortcut(&KeyboardShortcut::new(Modifiers::COMMAND, Key::F))) && self.st.is_open() {
            let table = !self.focus && !self.scene_mode;
            let win = match self.pane {
                Pane::Files => 0,
                Pane::Scenes => 2,
                Pane::Rows => 1,
                _ => 1,
            };
            if win == 1 && table {
                self.win_search[1] = true;
                self.win_focus = Some(1);
            } else {
                // потрібне вікно має бути видно: відкриваємо колонку й вмикаємо його, якщо його там немає
                if !self.left_open || (!self.left_is_both() && self.rail != [0, 1, 2][win]) {
                    self.left_open = true;
                    self.left_both = false;
                    self.rail = [0, 1, 2][win];
                }
                self.win_search[win] = true;
                self.win_focus = Some(win);
            }
        }
        if ctx.input_mut(|i| i.consume_shortcut(&KeyboardShortcut::new(Modifiers::COMMAND | Modifiers::SHIFT, Key::Enter))) {
            // вичитати й перейти до наступного на вичитку
            if let Some((f, r)) = self.st.file.zip(self.st.row) {
                self.message = match self.st.approve_row(f, r) {
                    Ok(()) => self.st.jump_queue(transly_core::queue::QueueKind::Unreviewed, true),
                    Err(e) => e,
                };
                self.draft_for = None;
            }
        }
        if ctx.input_mut(|i| i.consume_shortcut(&KeyboardShortcut::new(Modifiers::COMMAND, Key::Enter))) {
            if let Some((f, r)) = self.st.file.zip(self.st.row) {
                self.message = match self.st.submit_and_spread(f, r, &self.draft) {
                    Ok(n) => {
                        self.st.step_row(1);
                        if n == 0 { "Надіслано".into() } else { format!("Надіслано · повтори оновлено: {n}") }
                    }
                    Err(e) => e,
                };
            }
        }
        // примара вибраного рядка в таблиці: Tab приймає й веде далі, Enter приймає (поки в жодному полі нема курсора й діалогу нема)
        if self.st.is_open() && self.cell_edit.is_none() && !self.focus && !self.scene_mode && !self.any_dialog() && ctx.memory(|m| m.focused().is_none()) {
            if let Some((f, r)) = self.st.file.zip(self.st.row) {
                if self.st.ghost_of(f, r).is_some() {
                    let tab = ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Tab));
                    let enter = !tab && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter));
                    if tab || enter {
                        self.st.accept_ghost(f, r);
                        self.draft_for = None;
                        self.message = "Підказку прийнято (чернетка)".into();
                        if tab {
                            self.st.step_row(1);
                        }
                    }
                }
            }
        }
        if ctx.input_mut(|i| i.consume_shortcut(&KeyboardShortcut::new(Modifiers::COMMAND, Key::K))) && self.st.is_open() {
            self.open_search("");
        }
        if ctx.input_mut(|i| i.consume_shortcut(&KeyboardShortcut::new(Modifiers::COMMAND, Key::S))) && self.st.is_open() {
            self.message = self.st.save_project().map(|p| format!("Збережено: {p}")).unwrap_or_else(|e| e);
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::F2)) {
            self.focus = !self.focus;
            self.scene_mode = false;
        }
        if self.st.is_open() && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::F1)) {
            self.focus = false;
            self.scene_mode = false;
        }
        if self.st.is_open() && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::F4)) {
            self.lex_open = !self.lex_open;
        }
        if self.st.is_open() && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::F3)) {
            self.focus = false;
            self.scene_mode = true;
        }
        {
            use transly_core::queue::QueueKind;
            let mut go: Option<(QueueKind, bool)> = None;
            let alt_shift = Modifiers { alt: true, shift: true, ..Default::default() };
            if ctx.input_mut(|i| i.consume_key(alt_shift, Key::ArrowDown)) {
                go = Some((QueueKind::Untranslated, true));
            } else if ctx.input_mut(|i| i.consume_key(alt_shift, Key::ArrowUp)) {
                go = Some((QueueKind::Untranslated, false));
            } else if ctx.input_mut(|i| i.consume_key(Modifiers::SHIFT, Key::F8)) {
                go = Some((QueueKind::Error, false));
            } else if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::F8)) {
                go = Some((QueueKind::Error, true));
            }
            if let Some((kind, fwd)) = go {
                self.message = self.st.jump_queue(kind, fwd);
                self.draft_for = None;
                self.cell_edit = None;
            }
        }
        if !ctx.wants_keyboard_input() {
            // Shift+↑/↓ тягне виділення від рядка, з якого почали (як у файлових менеджерах); Ctrl+A — усі видимі рядки; Esc знімає виділення
            let shift_step = if ctx.input_mut(|i| i.consume_key(Modifiers::SHIFT, Key::ArrowDown)) {
                Some(1)
            } else if ctx.input_mut(|i| i.consume_key(Modifiers::SHIFT, Key::ArrowUp)) {
                Some(-1)
            } else {
                None
            };
            if let (Some(d), Some(f)) = (shift_step, self.st.file) {
                let pos_of = |st: &AppState, r: Option<usize>| r.and_then(|r| st.visible_pos(f, r));
                let from = pos_of(&self.st, self.st.row);
                let anchor = if self.checked.0 == f && !self.checked.1.is_empty() { self.sel_last.or(from) } else { from };
                self.st.step_row(d);
                if let (Some(a), Some(b)) = (anchor, pos_of(&self.st, self.st.row)) {
                    let (lo, hi) = (a.min(b), a.max(b));
                    self.checked = (f, (lo..=hi).filter_map(|p| self.st.visible_at(f, p)).collect());
                    self.sel_last = Some(a);
                }
            }
            if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::ArrowDown)) {
                self.st.step_row(1);
            }
            if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::ArrowUp)) {
                self.st.step_row(-1);
            }
            // гортання сторінками: PageUp/PageDown — на екран рядків, Home/End — на початок і кінець файлу
            if self.st.is_open() && !self.any_dialog() {
                let page = self.page_rows.saturating_sub(1).max(1) as isize;
                let total = self.st.file.map_or(0, |f| self.st.visible_len(f)) as isize;
                let mut d = 0;
                if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::PageDown)) {
                    d = page;
                } else if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::PageUp)) {
                    d = -page;
                } else if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Home)) {
                    d = -total;
                } else if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::End)) {
                    d = total;
                }
                if d != 0 {
                    self.st.step_row(d);
                }
            }
            if let Some(f) = self.st.file.filter(|_| !self.any_dialog() && self.st.is_open()) {
                if ctx.input_mut(|i| i.consume_shortcut(&KeyboardShortcut::new(Modifiers::COMMAND, Key::A))) {
                    if self.pane == Pane::Files {
                        // у списку файлів Ctrl+A вибирає файли (їх порядок знає лише список: вибір добудовується на наступному кадрі)
                        self.files_all = true;
                    } else {
                        self.checked = (f, self.st.visible_all(f).into_iter().collect());
                    }
                }
                if self.pane == Pane::Files && !self.files_sel.is_empty() && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
                    self.files_sel.clear();
                }
                if !self.checked.1.is_empty() && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
                    self.checked.1.clear();
                }
            }
        }
        // папка гри (чи файл усередині неї), перетягнута на вікно, відкривається, як із «Відкрити гру…»
        let dropped: Vec<std::path::PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().filter_map(|f| f.path.clone()).collect());
        if let Some(p) = dropped.first() {
            let dir = if p.is_dir() { Some(p.clone()) } else { p.parent().map(|d| d.to_path_buf()) };
            if let Some(dir) = dir {
                self.open_dir(&dir);
            }
        }
        if ctx.input(|i| !i.raw.hovered_files.is_empty()) {
            let r = ctx.screen_rect();
            egui::Area::new(egui::Id::new("drop-hint")).order(egui::Order::Tooltip).fixed_pos(r.min).interactable(false).show(ctx, |ui| {
                ui.painter().rect_filled(r, CornerRadius::ZERO, Color32::from_rgba_unmultiplied(0x0b, 0x0c, 0x0e, 200));
                let inner = r.shrink(24.0);
                ui.painter().rect_stroke(inner, CornerRadius::same(R3), Stroke::new(2.0_f32, accent_ring()), StrokeKind::Inside);
                ui.painter().text(r.center() - vec2(0.0, 10.0), Align2::CENTER_CENTER, "Відпустіть, щоб відкрити гру", ipw(18.0, 600), TEXT);
                ui.painter().text(r.center() + vec2(0.0, 16.0), Align2::CENTER_CENTER, "Папка гри (для RPG Maker — «data»)", ip(13.0), MUTE);
            });
        }
    }

    /// Верхня панель, як у старому застосунку: логотип, меню, проєкт і гілка, режими, прогрес, збірка, запуск.
    /// Розміри — з розмірів старого застосунку в пунктах (знімок у пікселях ÷ 1,25).
    fn topbar(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::top("topbar").exact_height(40.0).show_separator_line(false).frame(egui::Frame::new().fill(Color32::TRANSPARENT).inner_margin(egui::Margin::symmetric(6, 0))).show(ctx, |ui| {
            // власний заголовок: смуга перетягування й три кнопки справа; решта панелі не заходить на місце кнопок
            if self.chrome_own {
                if self.any_dialog() {
                    // як у вебі (`html.dlg-open .wdrag`, кнопки вікна над підложкою): поки відкрито діалог, смуга перетягування й кнопки лежать над ним
                    egui::Area::new(egui::Id::new("window-controls-above")).order(egui::Order::Tooltip).fixed_pos(pos2(0.0, 0.0)).interactable(true).show(ctx, |ui| {
                        ui.set_clip_rect(ctx.screen_rect());
                        // область займає всю верхню панель: тільки так шар лежить під вказівником над підложкою діалогу
                        ui.allocate_exact_size(vec2(ctx.screen_rect().width(), 40.0), Sense::hover());
                        self.window_controls(ctx, ui);
                    });
                } else {
                    self.window_controls(ctx, ui);
                }
            }
            let mut inner;
            let ui: &mut egui::Ui = if self.chrome_own {
                let r = ui.max_rect();
                inner = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_max(r.min, pos2(r.right() - winchrome::WCTL_W, r.bottom()))).layout(*ui.layout()));
                &mut inner
            } else {
                ui
            };
            // поля 6 з обох боків: кнопка ≡ стоїть на одній лінії з кнопками лівої смужки (x 6…34), а крайня права — з правою смужкою
            ui.horizontal_centered(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                let can = self.st.is_open();
                ui.add_space(4.0);
                app_logo(ui);
                ui.add_space(2.0);
                // бургер ≡ розгортає рядок розділів «Файл · Перехід · Вигляд · Інструменти» на місці проєкту й гілки (варіант 9 власника); бургер, проєкт і гілка на цей час зникають
                // варіант У6: про нову версію говорить крапка біля бургера й біля «Файл» (під час оновлення пульсує); сам пункт — у «Файл»
                let upd_dot = self.update_ready().then(|| self.upd.rx.is_some());
                if self.menu_row {
                    let mut open = false;
                    let row = ui.scope(|ui| {
                        ui.spacing_mut().item_spacing.x = 2.0;
                        ui.spacing_mut().button_padding = vec2(9.0, 4.0);
                        open |= top_menu(ui, "Файл", upd_dot, |ui| self.menu_file(ui));
                        open |= top_menu(ui, "Перехід", None, |ui| self.menu_goto(ui));
                        open |= top_menu(ui, "Вигляд", None, |ui| self.menu_view(ui));
                        open |= top_menu(ui, "Інструменти", None, |ui| self.menu_tools(ui));
                    });
                    // повертається назад: після вибору пункту, Esc або кліку поза рядком
                    let outside = ctx.input(|i| i.pointer.any_pressed() && i.pointer.interact_pos().is_some_and(|p| !row.response.rect.contains(p)));
                    if open {
                        self.menu_row_seen = true;
                    } else if self.menu_row_seen || outside || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
                        self.menu_row = false;
                        self.menu_row_seen = false;
                    }
                } else {
                    let burger = icons::button(ui, "menu", "Головне меню", false, MUTE);
                    if let Some(pulse) = upd_dot {
                        update_dot(ui, burger.rect.right_top() + vec2(-5.0, 6.0), pulse);
                    }
                    if burger.clicked() {
                        self.menu_row = true;
                        self.menu_row_seen = false;
                    }
                    // усе зліва від перемикача режимів вміщується в межах до нього: довгі назви проєкту й гілки скорочуються
                    let budget = 400.0_f32;
                    let (proj_extra, branch_extra) = (62.0, 54.0);
                    let proj_max = if can { ((budget - proj_extra - branch_extra - 4.0) * 0.6).max(30.0) } else { (budget - proj_extra).max(30.0) };
                    let name = fit_text(ui, &self.st.project.as_ref().map_or("Transly".to_string(), transly_core::projname::project_title), proj_max);
                    let letters = self.st.project.as_ref().map_or("T".to_string(), transly_core::projname::icon_letters);
                    let resp = pill(ui, Some(&letters), None, &name, true, false);
                    pop(ui, &resp, "projpop", |ui| {
                        if mi(ui, "Відкрити гру…", true).clicked() {
                            self.open_dialog();
                        }
                        if mi(ui, "Зберегти", can).clicked() {
                            self.message = self.st.save_project().map(|p| format!("Збережено: {p}")).unwrap_or_else(|e| e);
                        }
                        if mi(ui, "Налаштування проєкту…", can).clicked() {
                            self.act_settings();
                        }
                    });
                    // гілка
                    if can {
                        let br_budget = 110.0_f32;
                        let br = fit_text(ui, &self.st.current_branch(), br_budget);
                        let resp = pill(ui, None, Some("branch"), &br, true, false);
                        if resp.clicked() {
                            self.br_win = Some(String::new());
                        }
                    }
                }
                ui.add_space(10.0);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    ui.add_enabled_ui(can, |ui| {
                        // справа наліво: селектор «що запускати», ■ (коли йде збірка чи гра), ▷ / ↻ — запуск як в IntelliJ IDEA
                        let secs = self.st.build_seconds().unwrap_or(0);
                        let building = self.st.building();
                        let for_run = self.st.build_is_for_run();
                        let rs = if building && for_run { RunState::Building(secs) } else if self.st.game_running() { RunState::Game } else { RunState::Idle };
                        let name = if self.run_cfg == 2 { "З поточної сцени" } else { "Гра з початку" };
                        let sel = pill(ui, None, Some("game"), name, true, false);
                        let sel = if ui.memory(|m| m.is_popup_open(ui.make_persistent_id("runpop"))) { sel } else { sel.on_hover_text("Що запускати") };
                        pop_left_keep(ui, &sel, "runpop", 290.0, |ui| self.run_menu(ui));
                        if (rs != RunState::Idle || building) && stop_button(ui, if building { "Зупинити збірку" } else { "Зупинити гру" }, if building { "Зупинити збірку: у гру нічого не запишеться" } else { "Закрити гру негайно (без збереження в самій грі)" }).clicked() {
                            self.message = if building { self.st.cancel_build() } else { self.st.close_game() };
                        }
                        match rs {
                            RunState::Building(_) => {
                                let (r, resp) = ui.allocate_exact_size(vec2(28.0, 28.0), Sense::hover());
                                resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, false, "Збірка перед запуском йде"));
                                egui::Spinner::new().size(14.0).color(accent_text()).paint_at(ui, Rect::from_center_size(r.center(), vec2(14.0, 14.0)));
                                ui.ctx().request_repaint();
                                resp.on_hover_text("Йде збірка перед запуском. Червона ■ поруч її зупиняє");
                            }
                            RunState::Game => {
                                if icons::button(ui, "refresh", "Перезапустити гру", false, OK).on_hover_text("Закрити гру й запустити знову з новою збіркою (так само, як запускали вперше)").clicked() {
                                    self.flush_draft();
                                    self.message = self.st.restart_game().unwrap_or_else(|e| e);
                                }
                            }
                            RunState::Idle => {
                                if icons::button(ui, "play", "Запустити гру", false, OK).on_hover_text("Запустити гру: з початку чи зі сцени поточного рядка (що саме — у селекторі справа)").clicked() {
                                    self.run_selected();
                                }
                            }
                        }
                    });
                    if can {
                        ui.add_space(10.0);
                        self.progress_chip(ui, ctx.screen_rect().width());
                    }
                });
            });
        });
    }

    /// Показник прогресу проєкту на верхній панелі («дві лінії», за вибором власника): верхня лінія — скільки перекладено взагалі, нижня розкладає
    /// перекладене за станами (вичитано, надіслано, чернетки) так, що навіть кілька рядків лишаються видимим відрізком (ширина за коренем із кількості,
    /// але не вужче 7 px); відсоток моноширинним шрифтом. Наведення на відрізок пояснює стан, клік показує в таблиці лише ці рядки.
    fn progress_chip(&mut self, ui: &mut egui::Ui, screen_w: f32) {
        let p = self.st.progress();
        let done = p.draft + p.sent + p.approved;
        let pct = (done * 100).checked_div(p.total).unwrap_or(0);
        let bar_w = if screen_w > 1500.0 { 150.0 } else if screen_w > 1180.0 { 120.0 } else { 90.0 };
        let lead = ui.painter().layout_no_wrap(format!("{pct}%"), mp(13.0), TEXT);
        let w = 8.0 + bar_w + 9.0 + lead.size().x + 8.0;
        let (rect, resp) = ui.allocate_exact_size(vec2(w, 28.0), Sense::hover());
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::ProgressIndicator, true, format!("Прогрес перекладу: {pct}%")));
        if resp.hovered() {
            ui.painter().rect_filled(rect, CornerRadius::same(8), over_ground_at(rect.center(), 0.07));
        }
        let cy = rect.center().y;
        // верхня лінія: перекладено до решти
        let top = Rect::from_min_size(pos2(rect.left() + 8.0, cy - 8.0), vec2(bar_w, 5.0));
        ui.painter().rect_filled(top, CornerRadius::same(3), TRACK);
        if done > 0 {
            let fw = (bar_w * done as f32 / p.total.max(1) as f32).max(3.0);
            ui.painter().rect_filled(Rect::from_min_size(top.min, vec2(fw, 5.0)), CornerRadius::same(3), theme::ST_DRAFT);
        }
        // нижня лінія: перекладене за станами, відрізки не вужчі за 7 px
        let parts: [(Color32, &str, usize, Filter); 3] = [
            (theme::ST_APPROVED, "Вичитано", p.approved, Filter::Approved),
            (theme::ST_SENT, "Надіслано", p.sent, Filter::Sent),
            (theme::ST_DRAFT, "Чернетки", p.draft, Filter::Draft),
        ];
        let weights: Vec<f32> = parts.iter().map(|x| (x.2 as f32).sqrt()).collect();
        let sum: f32 = weights.iter().sum();
        let mut widths: Vec<f32> = weights.iter().map(|wt| if sum > 0.0 { (wt / sum * bar_w).max(7.0) } else { 0.0 }).collect();
        let shown: Vec<usize> = (0..3).filter(|k| parts[*k].2 > 0).collect();
        let total_w: f32 = shown.iter().map(|k| widths[*k]).sum();
        if total_w > 0.0 {
            for k in &shown {
                widths[*k] *= bar_w / total_w;
            }
        }
        let mut hover_info: Option<(Color32, String, String, String, Rect)> = None;
        let low = Rect::from_min_size(pos2(rect.left() + 8.0, cy + 1.0), vec2(bar_w, 5.0));
        ui.painter().rect_filled(low, CornerRadius::same(3), TRACK);
        let mut x = low.left();
        let mut clicked: Option<Filter> = None;
        for k in shown {
            let (col, name, n, filter) = &parts[k];
            let seg = Rect::from_min_size(pos2(x, low.top()), vec2((widths[k] - 1.5).max(3.0), 5.0));
            // область наведення вища й ширша за сам відрізок, щоб у малий можна було влучити
            let hit = Rect::from_min_max(pos2(seg.left() - 1.5, rect.top() + 1.0), pos2(seg.right() + 1.5, rect.bottom() - 1.0));
            let sresp = ui.interact(hit.intersect(rect), ui.id().with(("progseg", k)), Sense::click());
            sresp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, format!("Показати рядки: {name} ({n})")));
            let fill = if sresp.hovered() { over_color(*col, Color32::WHITE, 0.25) } else { *col };
            ui.painter().rect_filled(if sresp.hovered() { seg.expand2(vec2(0.0, 1.5)) } else { seg }, CornerRadius::same(3), fill);
            let share = (*n * 100) as f32 / p.total.max(1) as f32;
            let share_txt = if share < 1.0 { "менше 1%".to_string() } else { format!("{}%", share.round() as i64) };
            // підказка без окремого вікна: один рядок ліворуч від смужки («● Надіслано 4 148 · 4%»)
            if sresp.hovered() {
                hover_info = Some((*col, name.to_string(), fmt_n(*n), share_txt.clone(), seg));
            }
            if sresp.clicked() {
                clicked = Some(*filter);
            }
            x += widths[k];
        }
        if let Some((col, name, count, share, seg)) = hover_info.clone() {
            // одна пілюля під відрізком із градієнтом кольору відрізка (зліва яскравіше, праворуч згасає в колір панелі)
            egui::Area::new(egui::Id::new("progress-pill")).order(egui::Order::Tooltip).fixed_pos(pos2((seg.left() - 6.0).max(6.0), rect.bottom() + 6.0)).interactable(false).show(ui.ctx(), |ui| {
                let parts = [(name.clone(), ipw(12.5, 500), TEXT), (count.clone(), mp(12.0), TEXT), (format!("· {share}"), mp(12.0), MUTE)];
                let gs: Vec<_> = parts.iter().map(|(t, f, c)| ui.painter().layout_no_wrap(t.clone(), f.clone(), *c)).collect();
                let w = 12.0 + 10.0 + 8.0 + gs.iter().map(|g| g.size().x).sum::<f32>() + 7.0 * 2.0 + 14.0;
                let (r, _) = ui.allocate_exact_size(vec2(w, 30.0), Sense::hover());
                let panel = Color32::from_rgb(0x25, 0x27, 0x2a);
                theme::paint_gradient_pill(ui.painter(), r, CornerRadius::same(8), theme::over(panel, col, 0.38), panel);
                ui.painter().rect_stroke(r, CornerRadius::same(8), Stroke::new(1.0_f32, Color32::from_rgb(0x42, 0x45, 0x4b)), StrokeKind::Inside);
                let mut x = r.left() + 12.0;
                ui.painter().circle_filled(pos2(x + 5.0, r.center().y), 5.0, col);
                x += 10.0 + 8.0;
                for (g, (_, _, c)) in gs.into_iter().zip(&parts) {
                    let gw = g.size().x;
                    ui.painter().galley(pos2(x, r.center().y - g.size().y / 2.0), g, *c);
                    x += gw + 7.0;
                }
            });
        }
        ui.painter().galley(pos2(top.right() + 9.0, cy - lead.size().y / 2.0), lead, TEXT);
        // верхня лінія й відсоток: загальне зведення
        let overall = ui.interact(Rect::from_min_max(pos2(top.left(), rect.top()), pos2(top.right(), cy - 1.0)), ui.id().with("progtop"), Sense::hover());
        overall.on_hover_text(format!("Перекладено {} з {} рядків: чернетки, надіслані й вичитані разом", fmt_n(done), fmt_n(p.total)));
        if let Some(f) = clicked {
            self.st.filter = f;
        }
    }

    /// Знайдено нову збірку, яку можна завантажити.
    fn update_ready(&self) -> bool {
        self.upd.latest.as_ref().is_some_and(|l| l.newer && l.asset.is_some())
    }

    fn menu_file(&mut self, ui: &mut egui::Ui) {
        menu_style(ui);
        self.menu_file2(ui);
    }

    /// Виконує команду палітри (Ctrl+K) за номером зі списку `PALETTE_COMMANDS`: ті самі дії, що й у меню.
    fn run_command(&mut self, id: u8) {
        match id {
            0 => self.message = self.st.save_project().map(|p| format!("Збережено: {p}")).unwrap_or_else(|e| e),
            1 => self.open_dialog(),
            2 => self.act_settings(),
            3 => self.app_set = self.st.settings_view(),
            4 => self.lex_open = true,
            5 => self.build_win = Some(self.st.build_defaults()),
            6 => self.act_restore(),
            7..=9 => {
                self.focus = id == 8;
                self.scene_mode = id == 9;
                self.pane = Pane::Centre;
            }
            10 => self.act_qa_rules(),
            11 => self.open_replace(),
            12 => self.br_win = Some(String::new()),
            13 => self.groups_win = Some(String::new()),
            14 | 15 => self.act_lang(),
            16 => self.hints_open = self.st.file.is_some(),
            17 => self.act_wrap(),
            18 => self.keys_win = true,
            19 => self.import_win = Some((0, String::new())),
            20 => self.st.group_same = !self.st.group_same,
            21 => self.open_js_search(),
            22 => self.open_code_view_for_row(),
            _ => {}
        }
    }

    /// Сповіщення стопкою внизу зліва (смуга типу, значок, перше речення жирним, дії під текстом, лінія часу): нове повідомлення; після масової дії з «Скасувати».
    /// Живе 6 с (помилка 10 с); поки вказівник над ним, час не йде.
    fn toast_ui(&mut self, ctx: &egui::Context) {
        let undo_now = self.st.undo_count;
        if (self.message.as_str(), undo_now) != (self.toast_seen.0.as_str(), self.toast_seen.1) {
            let undoable = undo_now != self.toast_seen.1;
            if !self.message.is_empty() {
                let kind = toast_kind(&self.message);
                // «Скасувати» лише в найновішого
                for t in &mut self.toasts {
                    t.undoable = false;
                }
                if let Some(same) = self.toasts.iter_mut().find(|t| t.text == self.message) {
                    same.age = 0.0;
                    same.life = toast_life(&same.text, kind, undoable);
                    same.undoable = undoable;
                } else {
                    self.toasts.push(ToastItem { text: self.message.clone(), age: 0.0, life: toast_life(&self.message, kind, undoable), undoable, busy: false });
                    if self.toasts.len() > 3 {
                        self.toasts.remove(0);
                    }
                }
            }
            self.toast_seen = (self.message.clone(), undo_now);
        }
        if !self.toast_hover {
            let dt = ctx.input(|i| i.stable_dt).min(0.25);
            for t in &mut self.toasts {
                t.age += dt;
            }
        }
        self.toasts.retain(|t| t.age < t.life);
        // тривалі дії показуються, доки тривають, і самі зникають, коли скінчаться
        let mut items: Vec<ToastItem> = Vec::new();
        if self.upd.rx.is_some() {
            items.push(ToastItem { text: "Оновлюю застосунок: завантажую нову збірку, проєкт буде збережено".into(), age: 0.0, life: f32::INFINITY, undoable: false, busy: true });
        }
        if self.st.building() {
            items.push(ToastItem { text: "Збірка триває: готую переклад для гри, можна працювати далі".into(), age: 0.0, life: f32::INFINITY, undoable: false, busy: true });
        }
        if self.st.syncing() {
            items.push(ToastItem { text: "Синхронізація: обмін змінами з іншими".into(), age: 0.0, life: f32::INFINITY, undoable: false, busy: true });
        }
        // збереження, що триває понад секунду (великий проєкт чи повільний диск), теж видно окремою карткою
        if self.st.saving_for().is_some_and(|d| d.as_secs_f32() > 1.0) {
            items.push(ToastItem { text: "Зберігаю проєкт: записую зміни на диск".into(), age: 0.0, life: f32::INFINITY, undoable: false, busy: true });
        }
        let n_busy = items.len();
        items.extend(self.toasts.iter().cloned());
        if items.is_empty() {
            self.toast_hover = false;
            return;
        }
        // поява й зникнення — плавні (кадр на 16 мс); решту часу кадри не потрібні, лише відлік. У тестах — рідко, щоб кадри доходили до спокою
        let animating = n_busy > 0 || self.toasts.iter().any(|t| t.age < TOAST_IN || t.life - t.age < TOAST_OUT);
        ctx.request_repaint_after(std::time::Duration::from_millis(if cfg!(test) { 500 } else if animating { 16 } else { 250 }));
        let mut undo = false;
        let mut close: Option<usize> = None;
        let mut hover = false;
        let paused = self.toast_hover;
        egui::Area::new(egui::Id::new("toast")).anchor(Align2::LEFT_BOTTOM, vec2(12.0 - TOAST_SLIDE, -36.0)).order(egui::Order::Foreground).show(ctx, |ui| {
            ui.spacing_mut().item_spacing.y = 8.0;
            for (i, t) in items.iter().enumerate() {
              // виїжджає зліва й проявляється; перед зникненням гасне (під курсором стоїть на місці)
              let appear = if t.busy { 1.0 } else { ease_out((t.age / TOAST_IN).clamp(0.0, 1.0)) };
              let fade = if paused { 1.0 } else { ((t.life - t.age) / TOAST_OUT).clamp(0.0, 1.0) };
              ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                ui.add_space(TOAST_SLIDE * appear);
                ui.set_opacity(appear * fade);
                ui.vertical(|ui| {
                let kind = toast_kind(&t.text);
                let (head, rest) = toast_split(&t.text);
                let tint = match kind {
                    2 => BAD,
                    1 => OK,
                    _ => accent(),
                };
                let w = 360.0_f32;
                let tw = w - 14.0 - 22.0 - 12.0 - 34.0;
                let hg = ui.painter().layout(head.to_string(), ipw(12.5, 700), Color32::WHITE, tw);
                let bg = (!rest.is_empty()).then(|| ui.painter().layout(rest.to_string(), ip(12.5), TEXT, tw));
                let act_h = if t.undoable { 26.0 } else { 0.0 };
                let h = (11.0 + hg.size().y + bg.as_ref().map_or(0.0, |g| 3.0 + g.size().y) + act_h + 13.0).max(46.0) + 8.0;
                // тінь як у вебі: 0 10px 30px rgba(0,0,0,.5)
                let at = ui.next_widget_position();
                ui.painter().add(egui::epaint::Shadow { offset: [0, 10], blur: 30, spread: 0, color: Color32::from_black_alpha(128) }.as_shape(Rect::from_min_size(at, vec2(w, h)), CornerRadius::same(12)));
                let r = crate::stshell::banner_box(ui, tint, w, h);
                if ui.rect_contains_pointer(r) {
                    hover = true;
                }
                let c = pos2(r.left() + 14.0 + 11.0, r.top() + 11.0 + 11.0);
                if t.busy {
                    // коло, що крутиться: тривала дія
                    let tm = ui.input(|i| i.time) as f32;
                    ui.painter().circle_stroke(c, 8.5, Stroke::new(2.0_f32, theme::over(theme::over(BG, tint, 0.14), tint, 0.30)));
                    let pts: Vec<egui::Pos2> = (0..=16).map(|k| { let a = tm * 5.0 + k as f32 * 0.22; c + vec2(a.cos(), a.sin()) * 8.5 }).collect();
                    ui.painter().add(egui::Shape::line(pts, Stroke::new(2.0_f32, tint)));
                } else {
                    ui.painter().circle_filled(c, 11.0, tint);
                    ui.painter().text(c, Align2::CENTER_CENTER, ["i", "✓", "!"][kind as usize], ipw(13.0, 800), Color32::from_rgb(0x16, 0x17, 0x18));
                }
                let x = r.left() + 14.0 + 22.0 + 12.0;
                let mut y = r.top() + 11.0;
                ui.painter().galley(pos2(x, y), hg.clone(), Color32::WHITE);
                y += hg.size().y;
                if let Some(g) = bg {
                    y += 3.0;
                    ui.painter().galley(pos2(x, y), g.clone(), TEXT);
                    y += g.size().y;
                }
                if t.undoable {
                    let g = ui.painter().layout_no_wrap("Скасувати".to_string(), ipw(12.5, 600), accent_text());
                    let br = Rect::from_min_size(pos2(x, y + 4.0), vec2(g.size().x + 8.0, 22.0));
                    let resp = ui.interact(br, ui.id().with(("toast-undo", i)), Sense::click());
                    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, "Скасувати"));
                    ui.painter().galley(pos2(br.left() + 4.0, br.center().y - g.size().y / 2.0), g.clone(), accent_text());
                    if resp.hovered() {
                        ui.painter().hline((br.left() + 4.0)..=(br.left() + 4.0 + g.size().x), br.center().y + g.size().y / 2.0, Stroke::new(1.0_f32, accent_text()));
                    }
                    if resp.clicked() {
                        undo = true;
                    }
                }
                if !t.busy {
                    let xr = Rect::from_center_size(pos2(r.right() - 8.0 - 11.0, r.top() + 11.0 + 11.0), vec2(22.0, 22.0));
                    let xresp = ui.interact(xr, ui.id().with(("toast-x", i)), Sense::click());
                    xresp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, "Закрити сповіщення"));
                    if xresp.hovered() {
                        ui.painter().rect_filled(xr, CornerRadius::same(crate::theme::R2), GHOST_HOVER);
                    }
                    icons::paint(ui, Rect::from_center_size(xr.center(), vec2(11.0, 11.0)), "close", if xresp.hovered() { TEXT } else { MUTE });
                    if xresp.clicked() {
                        close = Some(i - n_busy);
                    }
                }
                // шкала внизу, у відступах від заокруглень: скільки лишилось до зникнення; у тривалої дії — смуга, що біжить
                let track = Rect::from_min_max(pos2(r.left() + 16.0, r.bottom() - 9.0), pos2(r.right() - 14.0, r.bottom() - 6.0));
                let rail = theme::over(theme::over(BG, tint, 0.14), Color32::WHITE, 0.08);
                ui.painter().rect_filled(track, CornerRadius::same(crate::theme::R1), rail);
                if t.busy {
                    let tm = ui.input(|i| i.time) as f32;
                    let seg = track.width() * 0.32;
                    let x = track.left() - seg + (track.width() + seg) * (tm * 0.8).fract();
                    let part = Rect::from_min_max(pos2(x.max(track.left()), track.top()), pos2((x + seg).min(track.right()), track.bottom()));
                    ui.painter().rect_filled(part, CornerRadius::same(crate::theme::R1), Color32::WHITE);
                } else {
                    let left = (1.0 - t.age / t.life).clamp(0.0, 1.0);
                    ui.painter().rect_filled(Rect::from_min_size(track.min, vec2(track.width() * left, track.height())), CornerRadius::same(crate::theme::R1), Color32::WHITE);
                }
                });
              });
            }
        });
        self.toast_hover = hover;
        if undo {
            self.message = self.st.undo_last();
            self.toast_seen = (self.message.clone(), self.st.undo_count);
            for t in &mut self.toasts {
                t.undoable = false;
            }
            self.toasts.push(ToastItem { text: self.message.clone(), age: 0.0, life: toast_life(&self.message, toast_kind(&self.message), false), undoable: false, busy: false });
        } else if let Some(i) = close {
            self.toasts.remove(i);
        }
    }

    /// «Конструкції»: пропозиції записів у глосарій за вже перекладеними рядками; «Додати», «Показати» (перший рядок), «Не зараз».
    fn mine_window(&mut self, ctx: &egui::Context) {
        if !self.mine_win {
            return;
        }
        let (list, running) = self.st.mine_cards();
        if running {
            ctx.request_repaint_after(std::time::Duration::from_millis(150));
        }
        let mut open = true;
        let mut add: Option<usize> = None;
        let mut show: Option<usize> = None;
        let mut no: Option<usize> = None;
        let shown: Vec<&transly_core::mine::ConstructionSuggestion> = list.iter().filter(|x| !self.st.is_dismissed("mine", &x.en)).collect();
        dlg("Конструкції").open(&mut open).collapsible(false).default_width(560.0).default_height(460.0).show(ctx, |ui| {
            if shown.is_empty() {
                ui.add_space(8.0);
                ui.label(RichText::new(if running { "Шукаю конструкції…" } else { "Нових конструкцій не знайдено: або їх немає, або всі вже в глосарії." }).color(MUTE));
                return;
            }
            ui.label(RichText::new("Звороти, які ваші рядки вже передають одним словом. Додайте запис у глосарій, і QA стежитиме за цим словом.").color(MUTE));
            ui.add_space(6.0);
            egui::ScrollArea::vertical().auto_shrink([false; 2]).show(ui, |ui| {
                for (i, x) in shown.iter().take(20).enumerate() {
                    egui::Frame::new().fill(PANEL2).stroke(Stroke::new(1.0_f32, LINE)).corner_radius(CornerRadius::same(8)).inner_margin(egui::Margin::symmetric(12, 9)).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(&x.en).strong().color(TEXT));
                            ui.label(RichText::new("→").color(MUTE));
                            ui.label(RichText::new(&x.uk).strong().color(TEXT));
                        });
                        ui.label(RichText::new(format!("так уже перекладено в {} рядках", x.rows.len())).size(crate::theme::snap(11.0)).color(MUTE));
                        ui.horizontal(|ui| {
                            if primary_button(ui, "Додати").clicked() {
                                add = Some(i);
                            }
                            if plain_button(ui, &format!("Показати {}", x.rows.len())).clicked() {
                                show = Some(i);
                            }
                            if plain_button(ui, "Не зараз").clicked() {
                                no = Some(i);
                            }
                        });
                    });
                    ui.add_space(6.0);
                }
            });
        });
        if let Some(i) = add {
            let x = shown[i].clone();
            self.message = self.st.add_term(&x.en, &x.uk);
        } else if let Some(i) = show {
            let x = shown[i].clone();
            let rows: Vec<transly_core::groups::RowRef> = x.rows.iter().map(|r| transly_core::groups::RowRef { file: r.file.clone(), key: r.key.clone() }).collect();
            self.message = self.st.show_rows(&format!("«{}»: так уже перекладено", x.en), &rows);
            self.draft_for = None;
            self.cell_edit = None;
        } else if let Some(i) = no {
            let en = shown[i].en.clone();
            self.st.dismiss("mine", &en);
        }
        if !open {
            self.mine_win = false;
        }
    }

    fn menu_goto(&mut self, ui: &mut egui::Ui) {
        menu_style(ui);
        if mi(ui, "Пошук…  (Ctrl+K)", true).clicked() {
            self.open_search("");
            ui.close_menu();
        }
        menu_sep(ui);
        use transly_core::queue::QueueKind;
        for (kind, text) in [(QueueKind::Untranslated, "Наступний рядок без перекладу  (Alt+Shift+↓)"), (QueueKind::Error, "Наступна помилка QA  (F8)"), (QueueKind::Advice, "Наступна порада"), (QueueKind::Unreviewed, "Наступний на вичитку"), (QueueKind::SourceChanged, "Наступний зі зміненим оригіналом")] {
            if mi(ui, text, true).clicked() {
                self.message = self.st.jump_queue(kind, true);
                self.draft_for = None;
                self.cell_edit = None;
                ui.close_menu();
            }
        }
    }

    fn menu_view(&mut self, ui: &mut egui::Ui) {
        menu_style(ui);
        self.menu_view2(ui);
    }

    fn menu_tools(&mut self, ui: &mut egui::Ui) {
        menu_style(ui);
        self.menu_tools2(ui);
    }

    /// Меню «Файл» (скорочене): лише дії з файлами гри й проєкту; налаштування, імпорт й довідкові мови — в «Налаштуваннях» і палітрі; «Повернути оригінали гри» є і тут, і в палітрі.
    fn menu_file2(&mut self, ui: &mut egui::Ui) {
        if self.update_ready() {
            let busy = self.upd.rx.is_some();
            let (label, _sub) = if self.update_downloaded() { ("Перезапустити й оновити", "Нова версія вже завантажена: проєкт буде збережено") } else if busy { ("Оновлюю застосунок…", "Нова версія завантажується") } else { ("Оновити застосунок до нової версії", "Завантажити нову збірку й перезапустити") };
            if menu_item(ui, "refresh", label, "", !busy || self.update_downloaded()).clicked() {
                self.update_download();
                ui.close_menu();
            }
            menu_sep(ui);
        }
        let open = self.st.is_open();
        menu_group(ui, true);
        if menu_item(ui, "game", "Відкрити гру…", "", true).clicked() {
            self.open_dialog();
            ui.close_menu();
        }
        let recent: Vec<std::path::PathBuf> = self.st.recent.iter().filter(|p| self.st.dir.as_deref() != Some(p.as_path())).cloned().collect();
        if !recent.is_empty() {
            let mut pick: Option<std::path::PathBuf> = None;
            submenu_row(ui, "files", "Недавні ігри", |ui| {
                menu_style(ui);
                for p in &recent {
                    if mi(ui, state::game_title(p), true).on_hover_text(p.to_string_lossy()).clicked() {
                        pick = Some(p.clone());
                        ui.close_menu();
                    }
                }
            });
            if let Some(p) = pick {
                self.open_dir(&p);
                ui.close_menu();
            }
        }
        if menu_item(ui, "file", "Відкрити проєкт…", "", open).clicked() {
            if let Some(p) = rfd::FileDialog::new().add_filter("Проєкт Transly", &["json"]).pick_file() {
                self.message = self.st.open_project_file(&p).unwrap_or_else(|e| e);
                self.draft_for = None;
            }
            ui.close_menu();
        }
        if menu_item(ui, "db", "Зберегти проєкт", "", open).clicked() {
            self.message = self.st.save_project().map(|p| format!("Збережено: {p}")).unwrap_or_else(|e| e);
            ui.close_menu();
        }
        if menu_item(ui, "branch", "Об’єднати з іншим проєктом…", "", open).clicked() {
            self.act_merge();
            ui.close_menu();
        }
        if menu_item(ui, "restore", "Відновити оригінали гри", "", open).on_hover_text("Повертає в грі оригінальні файли (дані й js/plugins.js) із резервних копій, зроблених перед збіркою. Переклад у проєкті лишається").clicked() {
            self.act_restore();
            ui.close_menu();
        }
        menu_group(ui, false);
        if menu_item(ui, "sliders", "Налаштування…", "", open).clicked() {
            self.app_set = self.st.settings_view();
            ui.close_menu();
        }
        if menu_item(ui, "keys", "Гарячі клавіші", "", true).clicked() {
            self.keys_win = true;
            ui.close_menu();
        }
    }

    /// Меню «Вигляд»: лише перемикачі вигляду таблиці. Режими («Таблиця / Редагування / Сцена») — у списку біля назви файлу й на F1–F3; решта налаштувань вигляду — на сторінці «Вигляд» у налаштуваннях застосунку.
    fn menu_view2(&mut self, ui: &mut egui::Ui) {
        let open = self.st.is_open();
        let on = |b: bool| if b { 2 } else { 3 };
        if menu_item_m(ui, "copies", "Об’єднувати однакові рядки", "", open, on(self.st.group_same)).on_hover_text("Рядки з однаковим оригіналом показуються одним рядком").clicked() {
            self.st.group_same = !self.st.group_same;
            ui.close_menu();
        }
        if menu_item_m(ui, "json", "Показувати ключі", "", open, on(self.show_keys)).on_hover_text("Службова назва рядка в таблиці").clicked() {
            self.show_keys = !self.show_keys;
            ui.close_menu();
        }
        if menu_item_m(ui, "pencil", "Показувати кількість знаків", "", open, on(self.show_counts)).on_hover_text("Довжина оригіналу й перекладу").clicked() {
            self.show_counts = !self.show_counts;
            ui.close_menu();
        }
        if self.st.group_same {
            if let Some(f) = self.st.file {
                menu_group(ui, false);
                if menu_item(ui, "expand", "Розгорнути всі групи", "", open).clicked() {
                    self.st.set_all_groups(f, true);
                    ui.close_menu();
                }
                if menu_item(ui, "minus", "Згорнути всі групи", "", open).clicked() {
                    self.st.set_all_groups(f, false);
                    ui.close_menu();
                }
            }
        }
    }

    /// Меню «Інструменти» (скорочене): лише окремі інструменти. Правила QA, перенесення рядків, гілки, розширення, GitHub і власний сервер
    /// відкриваються з «Налаштувань» (і палітри Ctrl+K), гілки — ще й із верхньої стрічки; «Оновити за глосарієм» з'являється, лише коли є що оновлювати.
    fn menu_tools2(&mut self, ui: &mut egui::Ui) {
        let open = self.st.is_open();
        menu_group(ui, true);
        if menu_item(ui, "book", "Глосарій…", "F4", open).clicked() {
            self.lex_open = true;
            ui.close_menu();
        }
        // число знайдених конструкцій видно в меню; коли їх немає, пункт неактивний (раніше відкривалося вікно «нових не знайдено»)
        let (mined, mining) = if open { self.st.mine_cards() } else { (Default::default(), false) };
        let mine_label = if mining { "Конструкції…".to_string() } else { format!("Конструкції · {}", mined.len()) };
        if menu_item(ui, "wrap", &mine_label, "", open && (mining || !mined.is_empty())).clicked() {
            self.mine_win = true;
            ui.close_menu();
        }
        if self.st.last_term_change.is_some() && menu_item(ui, "refresh", "Застосувати зміни глосарія…", "", open).clicked() {
            self.open_term_sync();
            ui.close_menu();
        }
        if menu_item(ui, "plug", "Тексти з плагінів…", "", open).clicked() {
            self.act_lang();
            ui.close_menu();
        }
        if menu_item(ui, "code", "Код гри…", "", open).on_hover_text("Окреме вікно: файли js гри з підсвіткою збігів (лише читання)").clicked() {
            self.open_code_view_for_row();
            ui.close_menu();
        }
        menu_group(ui, false);
        if menu_item(ui, "rows", "Добірки…", "", open).clicked() {
            self.groups_win = Some(String::new());
            ui.close_menu();
        }
        if menu_item(ui, "person", "Мовці…", "", open).clicked() {
            self.act_lang();
            ui.close_menu();
        }
        // «Масові дії» — підменю: текст вирівняно з назвами інших пунктів (значок + 24)
        submenu_row(ui, "play", "Масові дії", |ui| self.menu_actions(ui));
        menu_group(ui, false);
        if menu_item(ui, "history", "Історія змін…", "", open).clicked() {
            self.activity_win = true;
            ui.close_menu();
        }
        if menu_item(ui, "cloud", if self.st.syncing() { "Синхронізація триває…" } else { "Синхронізація…" }, "", open).clicked() {
            self.act_sync();
            ui.close_menu();
        }
    }

    /// Список сповіщень (`#inboxpop`): «Потребує уваги», «Нове від інших» і «Позначити нове прочитаним»; порожній — «Усе гаразд». Клік по пункту показує його рядки.
    fn inbox_menu(&mut self, ui: &mut egui::Ui) {
        use transly_core::inbox::InboxKind;
        let items = self.st.inbox.items.clone();
        if items.is_empty() {
            inbox_head(ui, "Усе гаразд");
            let g = ui.painter().layout("Немає помилок QA, чернеток і рядків на вичитку, нових змін від інших теж.".to_string(), ip(13.0), MUTE, ui.available_width() - 24.0);
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), g.size().y + 14.0), Sense::hover());
            ui.painter().galley(pos2(r.left() + 12.0, r.top() + 4.0), g, MUTE);
            return;
        }
        let (state, news): (Vec<_>, Vec<_>) = items.iter().partition(|i| !i.news);
        let mut open: Option<&transly_core::inbox::InboxItem> = None;
        let mut read = false;
        let icon = |k: InboxKind| match k {
            InboxKind::Error => "warn",
            InboxKind::Draft => "pencil",
            InboxKind::Unreviewed => "check",
            InboxKind::Source => "refresh",
            InboxKind::Replies => "cmt",
            InboxKind::Others => "person",
        };
        if !state.is_empty() {
            inbox_head(ui, "Потребує уваги");
            for i in &state {
                if inbox_item(ui, Some(icon(i.kind)), &i.title, &i.sub).clicked() {
                    open = Some(i);
                }
            }
        }
        if !news.is_empty() {
            if !state.is_empty() {
                menu_sep(ui);
            }
            inbox_head(ui, "Нове від інших");
            for i in &news {
                if inbox_item(ui, Some(icon(i.kind)), &i.title, &i.sub).clicked() {
                    open = Some(i);
                }
            }
            menu_sep(ui);
            if inbox_item(ui, None, "Позначити нове прочитаним", "").clicked() {
                read = true;
            }
        }
        if read || open.is_some() {
            // і мишею, і з клавіатури пункт закриває список
            ui.memory_mut(|m| m.close_popup());
        }
        if read {
            self.st.inbox_mark_read();
        } else if let Some(i) = open {
            self.message = self.st.show_rows(&i.title, &i.rows);
            self.draft_for = None;
            self.cell_edit = None;
        }
    }

    fn menu_actions(&mut self, ui: &mut egui::Ui) {
        menu_style(ui);
            let f = self.st.file;
            if mi(ui, "Надіслати чернетки файлу", true).clicked() {
                self.message = self.st.bulk_send(f);
                ui.close_menu();
            }
            if mi(ui, "Надіслати чернетки проєкту", true).clicked() {
                self.message = self.st.bulk_send(None);
                ui.close_menu();
            }
            if mi(ui, "Вичитати надіслані файлу", true).clicked() {
                self.message = self.st.bulk_approve(f);
                ui.close_menu();
            }
            if mi(ui, "Вичитати надіслані проєкту", true).clicked() {
                self.message = self.st.bulk_approve(None);
                ui.close_menu();
            }
            menu_sep(ui);
            if mi(ui, "Прибрати тестовий плагін із гри", true).clicked() {
                self.message = self.st.remove_jump_plugin().unwrap_or_else(|e| e);
                ui.close_menu();
            }
            if mi(ui, "Скасувати останню дію", true).clicked() {
                self.message = self.st.undo_last();
                self.draft_for = None;
                ui.close_menu();
            }
            if mi(ui, "Повторити скасоване", true).clicked() {
                self.message = self.st.redo_last();
                self.draft_for = None;
                ui.close_menu();
            }
            if mi(ui, "Прийняти підказки…", self.st.file.is_some()).clicked() {
                self.hints_open = true;
                ui.close_menu();
            }
            if mi(ui, "Заміна…  (Ctrl+H)", true).clicked() {
                self.open_replace();
                ui.close_menu();
            }
    }

    /// Знімок ширин літер шрифту гри (для перенесення рядків у пікселях): міряється раз, а потім лише коли змінилась гра, розмір шрифту вікна чи з'явився шрифт гри.
    /// Шрифт гри (чи системний із засічками, яким гра добирає кирилицю) застосовується з наступного кадру, тому ключ містить, чи він уже є.
    fn refresh_glyphs(&mut self, ctx: &egui::Context) {
        let px = self.st.wrap_settings().px.font;
        let has_game = ctx.fonts(|f| f.families().contains(&egui::FontFamily::Name("GameFont".into())));
        let font = theme::game_font(ctx, px as f32);
        // підпис набору шрифтів: ширини кількох характерних літер змінюються, щойно egui застосує інший добір (він діє з наступного кадру)
        let sig = ctx.fonts(|f| ['ш', 'Ж', 'я', 'a', '—'].iter().fold(0u64, |h, c| h.wrapping_mul(1_000_003).wrapping_add(u64::from(f.glyph_width(&font, *c).to_bits()))));
        let key: state::GlyphKey = (self.st.dir.clone(), px, has_game, sig);
        if self.st.glyph_key() == Some(&key) {
            return;
        }
        // усе, що звичайно трапляється в тексті гри: ASCII, Latin-1, латиниця з надрядковими, кирилиця, загальна пунктуація («», —, …)
        let ranges = [(0x20u32, 0x7e), (0xa0, 0x17f), (0x400, 0x4ff), (0x2010, 0x205e), (0x20a0, 0x20bf)];
        let widths: std::collections::HashMap<char, f32> = ctx.fonts(|f| ranges.iter().flat_map(|(a, b)| (*a..=*b).filter_map(char::from_u32)).map(|c| (c, f.glyph_width(&font, c))).collect());
        let fallback = widths.get(&'м').copied().unwrap_or(px as f32 * 0.6);
        self.st.set_glyphs(key, std::sync::Arc::new(transly_core::wrap::GlyphWidths::new(px as f64, widths, fallback)));
        ctx.request_repaint();
    }

    /// Запускає гру з рядка `r` файлу `f` (сцена, репліка, предмет, бій): за вибраного персонажа, коли він обраний. Питає програму гри, якщо її ще не обрано.
    pub(crate) fn run_from(&mut self, f: usize, r: usize) {
        if self.st.game_exe().is_none() {
            if let Some(p) = rfd::FileDialog::new().set_title("Оберіть програму гри (Game.exe)").add_filter("Програма", &["exe"]).pick_file() {
                self.st.set_game_exe(&p);
            }
        }
        self.flush_draft();
        self.message = self.st.play_from(f, r, true).unwrap_or_else(|e| e);
    }

    /// Кнопка «Запуск»: те, що обрано в списку конфігурацій (як у старому застосунку).
    fn run_selected(&mut self) {
        if self.st.game_exe().is_none() {
            if let Some(p) = rfd::FileDialog::new().set_title("Оберіть програму гри (Game.exe)").add_filter("Програма", &["exe"]).pick_file() {
                self.st.set_game_exe(&p);
            }
        }
        self.flush_draft();
        self.message = if self.run_cfg != 2 {
            self.st.play_game().unwrap_or_else(|e| e)
        } else {
            match self.st.file.zip(self.st.row) {
                Some((f, r)) => self.st.play_from(f, r, true).unwrap_or_else(|e| e),
                None => "Виберіть рядок, зі сцени якого стартувати".into(),
            }
        };
    }

    // дії меню
    fn act_restore(&mut self) {
            self.message = self.st.restore_originals().unwrap_or_else(|e| e);
        
    }

    fn act_merge(&mut self) {
            if let Some(p) = rfd::FileDialog::new().add_filter("Проєкт Transly", &["json"]).pick_file() {
                self.message = self.st.merge_file(&p).unwrap_or_else(|e| e);
            }
        
    }

    /// «Синхронізація через GitHub…»: сторінка «GitHub» налаштувань проєкту.
    fn act_sync(&mut self) {
        self.settings = self.st.settings_view();
        self.nav_proj.cur = "github";
    }

    /// «Мови»: сторінка налаштувань проєкту з мовами гри, текстами плагінів, мовцями й довідковими мовами (окремих вікон більше немає).
    fn act_lang(&mut self) {
        self.settings = self.st.settings_view();
        self.nav_proj.cur = "lang";
    }

    /// Початковий вибір команд плагінів на сторінці «Мови»: збережений; якщо про це ще не питали — ще й ті, що схожі на текст для гравця; прапорець продовження описів.
    fn plug_default(&self, cands: &[transly_core::plugins::PluginCandidate]) -> std::collections::BTreeSet<String> {
        let (names, asked) = self.st.plugin_choice();
        let mut chosen: std::collections::BTreeSet<String> = names.into_iter().collect();
        if !asked {
            chosen.extend(cands.iter().filter(|c| c.likely).map(|c| c.name.clone()));
        }
        if self.st.note_descriptions_on() {
            chosen.insert(NOTE_FLAG.to_string());
        }
        chosen
    }

    /// «Перенесення рядків…»: сторінка «Перенесення рядків» налаштувань проєкту (окремого вікна більше немає).
    fn act_wrap(&mut self) {
        self.settings = self.st.settings_view();
        self.nav_proj.cur = "wrap";
    }

    /// «Правила QA…»: сторінка «Правила QA» налаштувань проєкту (окремого вікна більше немає).
    fn act_qa_rules(&mut self) {
        self.settings = self.st.settings_view();
        self.nav_proj.cur = "qa";
    }

    fn act_settings(&mut self) {
            self.settings = self.st.settings_view();
        
    }

    fn open_dialog(&mut self) {
        if let Some(dir) = rfd::FileDialog::new().set_title("Оберіть папку гри (data)").pick_folder() {
            self.open_dir(&dir);
        }
    }

    /// Відкриває гру з теки (із діалогу, зі списку недавніх чи перетягнуту на вікно).
    fn open_dir(&mut self, dir: &std::path::Path) {
        self.message = match self.st.open_game(dir) {
            Ok(n) => format!("Відкрито: {n} файлів із текстом{}", if self.st.last_note.is_empty() { String::new() } else { format!(". {}", self.st.last_note) }),
            Err(e) => e,
        };
        if let Some(w) = self.st.lock_warning.take() {
            self.message = w;
        }
        self.draft_for = None;
        self.checked = (usize::MAX, Default::default());
        self.cell_edit = None;
    }

    fn statusbar(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::bottom("status").exact_height(28.0).show_separator_line(false).frame(egui::Frame::new().fill(Color32::TRANSPARENT).inner_margin(egui::Margin { left: 10, right: 5, top: 0, bottom: 0 })).show(ctx, |ui| {
            ui.horizontal_centered(|ui| {
                ui.spacing_mut().item_spacing.x = 14.0;
                let small = |t: String, c: Color32| RichText::new(t).size(crate::theme::snap(11.0)).color(c);
                let now = chrono::Utc::now().timestamp_millis() as f64;
                let full = ui.max_rect();
                // праворуч: щит QA, сесія, лічильник вичитування (малюються першими, щоб знати, скільки місця лишилось ліворуч)
                let right = ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 14.0;
                    // «?»: легенда значків стану й проблем
                    {
                        let (r, resp) = ui.allocate_exact_size(vec2(20.0, 20.0), Sense::click());
                        resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, "Значки: що вони означають"));
                        let on = self.legend_open;
                        if on || resp.hovered() {
                            ui.painter().rect_filled(r, CornerRadius::same(6), over_color(BG, Color32::WHITE, if on { 0.14 } else { 0.08 }));
                        }
                        ui.painter().text(r.center(), Align2::CENTER_CENTER, "?", ipw(12.0, 600), if on { TEXT } else { MUTE });
                        if resp.on_hover_text("Що означають значки").clicked() {
                            self.legend_open = !self.legend_open;
                        }
                    }
                    // нова версія: тихий текст унизу справа, клік робить усе сам (завантажить, збереже проєкт, перезапустить), без кнопки й статусів
                    if self.update_ready() {
                        let busy = self.upd.rx.is_some() || self.upd.want_install;
                        let (label, ink) = if busy { ("Оновлюю: застосунок перезапуститься сам", MUTE) } else { ("Є нова версія · оновити", theme::accent_text()) };
                        let g = ui.painter().layout_no_wrap(label.to_string(), ip(11.0), ink);
                        let (r, resp) = ui.allocate_exact_size(vec2(g.size().x + 2.0, 20.0), if busy { Sense::hover() } else { Sense::click() });
                        resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, !busy, "Оновити застосунок: завантажити нову версію й перезапустити"));
                        ui.painter().galley(pos2(r.left() + 1.0, r.center().y - g.size().y / 2.0), g.clone(), ink);
                        if resp.hovered() && !busy {
                            ui.painter().hline(r.left() + 1.0..=r.right() - 1.0, r.center().y + g.size().y / 2.0 + 1.0, Stroke::new(1.0_f32, ink));
                        }
                        if resp.on_hover_text("Нова версія: клік завантажить її, збереже проєкт і перезапустить застосунок").clicked() {
                            self.update_download();
                        }
                    }
                    if self.st.is_open() {
                        // справа наліво: QA, «чекають вичитування», сесія
                        self.qa_chip(ui);
                        if let Some(f) = self.st.file {
                            let c = self.st.filter_counts(f);
                            if c[3] > 0 {
                                // рядки, що чекають вичитування: клік показує лише їх
                                let text = format!("{} {}", c[3], transly_core::plural::plural_form(c[3] as i64, ["чекає вичитування", "чекають вичитування", "чекають вичитування"]));
                                let r = status_chip_with(ui, |ui, c| paint_state(ui, c, RowStatus::Sent, None), &text, MUTE, &format!("Чекають вичитування: {}", c[3]));
                                if r.on_hover_text("Рядки, надіслані на вичитку, яких ще ніхто не вичитав. Клік показує лише їх").clicked() {
                                    self.st.filter = Filter::Sent;
                                }
                            }
                        }
                        // сесія: скільки змін зроблено від запуску застосунку і скільки він працює
                        let mins = ((now as i64 - self.st.session_start) / 60000).max(0);
                        let dur = if mins >= 60 { format!("{} год {} хв", mins / 60, mins % 60) } else { format!("{mins} хв") };
                        let text = format!("{} {} · {dur}", self.st.session_edits, transly_core::plural::plural_form(self.st.session_edits as i64, ["зміна", "зміни", "змін"]));
                        status_chip(ui, "history", &text, MUTE, "Сесія").on_hover_text("Сесія: зміни, зроблені від запуску застосунку, і скільки він працює");
                    }
                });
                let room_right = right.response.rect.left() - 14.0;
                // ліворуч: сегменти за важливістю; що не вміщається у вузькому вікні, зникає (раніше написи налазили один на одного)
                let mut segs: Vec<(u8, String, Color32)> = Vec::new();
                let mut dot = OK;
                let mut save_tip = String::new();
                if self.st.is_open() {
                    let (d, text) = if self.st.saving() {
                        (INFO, "Зберігаю…".to_string())
                    } else if self.st.dirty {
                        (WARN, "Не збережено".to_string())
                    } else if let Some(ms) = self.st.saved_ms {
                        let t = chrono::DateTime::from_timestamp_millis(ms).map(|d| d.with_timezone(&chrono::Local).format("%H:%M:%S").to_string()).unwrap_or_default();
                        let copy = transly_core::stamps::ago(ms as f64, chrono::Utc::now().timestamp_millis() as f64);
                        save_tip = format!("Копія для відкату: {copy}");
                        (OK, format!("Збережено о {t}"))
                    } else {
                        (OK, "Проєкт відкрито".to_string())
                    };
                    dot = d;
                    segs.push((0, text, if dot == OK { OK } else if dot == INFO { MUTE } else { WARN }));
                    // формат файлу — у підказці до стану збереження; де саме ви (файл, рядок, стан) уже видно в заголовку полотна
                    if let Some(f) = self.st.file {
                        save_tip = format!("{}{}{}", self.st.format_label(f), if save_tip.is_empty() { "" } else { " · " }, save_tip);
                    }
                    // службовий облік сесії — лише в підказці (раніше окремий напис унизу, що постійно змінювався)
                    let mins = ((now as i64 - self.st.session_start) / 60000).max(0);
                    save_tip = format!("{save_tip}\nСесія: {} {} · {mins} хв", self.st.session_edits, transly_core::plural::plural_form(self.st.session_edits as i64, ["зміна", "зміни", "змін"]));
                    let build = if self.st.building() { format!("Збираю… {} с", self.st.build_seconds().unwrap_or(0)) } else { match self.st.last_build() {
                        Some((at, rows)) => if rows > 0 { format!("Збірка {} · {} рядків", transly_core::stamps::ago(at as f64, now), fmt_n(rows)) } else { format!("Збірка {}", transly_core::stamps::ago(at as f64, now)) },
                        None => "Збірки ще не було".to_string(),
                    } };
                    segs.push((2, build, if matches!(self.st.build_status(), state::BuildStatus::Stale { .. }) { WARN } else { MUTE }));
                } else {
                    segs.push((0, "Гру не відкрито".into(), MUTE));
                }
                // скільки місця займає кожен сегмент; беремо за пріоритетом (0 — найважливіший), пропускаючи ті, що не влізли
                let widths: Vec<f32> = segs.iter().map(|(_, t, c)| ui.painter().layout_no_wrap(t.clone(), ip(11.0), *c).size().x + 14.0).collect();
                let mut order: Vec<usize> = (0..segs.len()).collect();
                order.sort_by_key(|i| segs[*i].0);
                let mut budget = (room_right - full.left()).max(0.0);
                let mut keep = vec![false; segs.len()];
                for i in order {
                    if widths[i] <= budget {
                        keep[i] = true;
                        budget -= widths[i];
                    }
                }
                let left_rect = Rect::from_min_max(full.min, pos2(room_right.max(full.left()), full.max.y));
                ui.scope_builder(egui::UiBuilder::new().max_rect(left_rect).layout(egui::Layout::left_to_right(egui::Align::Center)), |ui| {
                    ui.spacing_mut().item_spacing.x = 14.0;
                    ui.set_clip_rect(left_rect.intersect(ui.clip_rect()));
                    for (i, (pr, t, c)) in segs.iter().enumerate() {
                        if !keep[i] {
                            continue;
                        }
                        if *pr == 0 && self.st.is_open() {
                            if self.st.dirty && !self.st.saving() {
                                // «Не збережено»: дискета замість крапки
                                let (r, _) = ui.allocate_exact_size(vec2(12.0, 12.0), Sense::hover());
                                icons::paint(ui, r, "save", WARN);
                                ui.add_space(-8.0);
                            } else {
                                let (r, _) = ui.allocate_exact_size(vec2(8.0, 8.0), Sense::hover());
                                ui.painter().circle_filled(r.center(), 3.5, dot);
                                ui.add_space(-8.0);
                            }
                        }
                        if *pr == 2 {
                            // стан збірки: клік відкриває стан останньої збірки, «Зібрати зараз» і налаштування
                            let l = ui.add(egui::Label::new(small(t.clone(), *c)).sense(Sense::click()));
                            l.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, format!("Стан збірки: {t}")));
                            let l = l.on_hover_text("Стан останньої збірки; клік — зібрати переклад чи налаштувати збірку");
                            pop_left_up(ui, &l, "cfgpop", 290.0, |ui| self.build_menu(ui));
                            continue;
                        }
                        let l = ui.label(small(t.clone(), *c));
                        if *pr == 0 && !save_tip.is_empty() {
                            l.on_hover_text(save_tip.clone());
                        }
                    }
                });
            });
        });
    }

    /// Щит QA в нижньому рядку: скільки рядків із помилками в проєкті (червоним); без помилок — тиха зелена пташка. Клік відкриває список угору.
    fn qa_chip(&mut self, ui: &mut egui::Ui) {
        let errs: usize = self.st.inbox.items.iter().filter(|i| i.kind == transly_core::inbox::InboxKind::Error).map(|i| i.rows.len()).sum();
        let label = if errs == 0 { "QA чисто".to_string() } else { format!("{errs} {}", transly_core::plural::plural_form(errs as i64, ["помилка", "помилки", "помилок"])) };
        let ink = if errs == 0 { OK } else { Color32::from_rgb(0xff, 0xb3, 0xb8) };
        // чисто — зелена галочка; помилки — той самий червоний трикутник, що в рядках
        let resp = status_chip_with(ui, |ui, c| if errs == 0 { icons::paint(ui, Rect::from_center_size(c, vec2(13.0, 13.0)), "check", ink) } else { paint_state(ui, c, RowStatus::Untranslated, Some(true)) }, &label, ink, &format!("QA: {label}"));
        pop_right_at(ui, &resp.on_hover_text("Помилки QA в проєкті: клік показує, що потребує уваги"), "qapop", 340.0, true, |ui| self.inbox_menu(ui));
    }

    /// Дерево сторінок «Налаштувань проєкту»: усе, що стосується самого проєкту (воно лежить у `project.json`). Загальні налаштування — окреме вікно, сторінки не повторюються.
    const PROJECT_PAGES: &'static [stshell::Group] = &[
        ("Проєкт", &[("look", "Назва й вигляд", "palette"), ("branches", "Гілки", "branch"), ("folder", "Папка гри", "files"), ("file", "Файл", "file")]),
        ("Переклад", &[("lang", "Мови", "globe"), ("links", "Однакові рядки", "link")]),
        ("Перевірка", &[("qa", "Правила QA", "check-sq"), ("wrap", "Перенесення рядків", "wrap")]),
        ("Глосарій і пам’ять", &[("terms", "Імпорт глосарію", "book"), ("tm", "Імпорт пам’яті перекладів", "db")]),
        ("Підключення", &[("github", "GitHub", "cloud")]),
        ("Обережно", &[("danger", "Небезпечна зона", "warn")]),
    ];

    /// Дерево сторінок «Налаштувань»: те, що стосується застосунку й вас, а не окремого проєкту.
    const APP_PAGES: &'static [stshell::Group] = &[
        ("Застосунок", &[("general", "Загальні", "sliders"), ("look", "Вигляд", "scene"), ("ext", "Розширення", "plug"), ("update", "Оновлення застосунку", "refresh")]),
        ("Синхронізація", &[("server", "Власний сервер", "server")]),
    ];

    /// Записує в проєкт усе, що правиться в «Налаштуваннях проєкту» (вигляд, мови, перевірка, однакові рядки); «Ваше ім'я» належить загальним налаштуванням.
    fn apply_project(&mut self, v: &state::SettingsView) {
        if let Some(mut base) = self.st.settings_view() {
            base.name_from = v.name_from.clone();
            base.title = v.title.clone();
            base.icon_text = v.icon_text.clone();
            base.hue = v.hue;
            base.tolerance_pct = v.tolerance_pct;
            base.block_errors = v.block_errors;
            base.link_mode = v.link_mode.clone();
            base.source_lang = v.source_lang.clone();
            base.target_lang = v.target_lang.clone();
            base.line_limit = v.line_limit;
            base.gh_repo = v.gh_repo.clone();
            base.gh_branch = v.gh_branch.clone();
            base.gh_dir = v.gh_dir.clone();
            base.gh_originals = v.gh_originals;
            self.st.apply_settings(&base);
        }
    }

    /// Записує лише «Загальні» налаштування (ваше ім'я в коментарях та історії).
    fn apply_general(&mut self, v: &state::SettingsView) {
        if let Some(mut base) = self.st.settings_view() {
            base.who = v.who.clone();
            self.st.apply_settings(&base);
        }
    }

    /// Кнопки сторінок налаштувань, що відкривають окремі вікна й дії (одне місце для обох вікон налаштувань).
    fn settings_go(&mut self, g: &str) {
        match g {
            "project" => self.settings = self.st.settings_view(),
            "folder" => self.open_dialog(),
            "qa" => self.act_qa_rules(),
            "wrap" => self.act_wrap(),
            "branches" => self.br_win = Some(String::new()),
            "save" => self.message = self.st.save_project().map(|p| format!("Збережено: {p}")).unwrap_or_else(|e| e),
            "open" => {
                if let Some(p) = rfd::FileDialog::new().add_filter("Проєкт Transly", &["json"]).pick_file() {
                    self.message = self.st.open_project_file(&p).unwrap_or_else(|e| e);
                    self.draft_for = None;
                }
            }
            "update" => self.update_check(),
            "update-install" => self.update_download(),
            _ => {}
        }
    }

    /// Підтвердження «Скинути проєкт»: перший клік зводить кнопку, другий (не раніше ніж за 1,2 с і не пізніше ніж за 6 с) скидає (`armed` у `project-settings.ts`).
    fn reset_clicked(&mut self) {
        let now = std::time::Instant::now();
        match self.reset_arm {
            Some(t) if now.duration_since(t).as_millis() >= 1200 && now.duration_since(t).as_secs() < 6 => {
                self.reset_arm = None;
                self.settings = None;
                self.app_set = None;
                self.message = self.st.reset_project().unwrap_or_else(|e| e);
                self.draft_for = None;
            }
            Some(t) if now.duration_since(t).as_secs() < 6 => {}
            _ => self.reset_arm = Some(now),
        }
    }

    /// «Налаштування проєкту»: вікно `.st-dlg` зі сторінками «Назва й вигляд», «Гілки», «Папка гри», «GitHub», «Мови», «Небезпечна зона»; «Зберегти / Застосувати / Скасувати».
    fn settings_window(&mut self, ctx: &egui::Context) {
        let Some(mut v) = self.settings.clone() else {
            // вікно закрито: буфери сторінки «Мови» не живуть далі
            self.spk_win = None;
            self.plug_win = None;
            self.lang_cands = None;
            return;
        };
        let saved = self.st.settings_view();
        let dirty = saved.as_ref().is_some_and(|s| s.project_differs(&v));
        let (title, letters, hue) = self.st.settings_preview(&v);
        let auto_letters = self.st.settings_preview(&state::SettingsView { icon_text: String::new(), ..v.clone() }).1;
        let branches: Vec<(String, usize, bool, String)> = self.st.branches_view().into_iter().map(|(n, r, c)| { let from = self.st.branch_from(&n); (n, r, c, from) }).collect();
        let folder = self.st.dir.as_ref().map(|d| d.to_string_lossy().to_string()).unwrap_or_default();
        let syncing = self.st.syncing();
        let mut token = std::mem::take(&mut self.token);
        let mut nav = std::mem::replace(&mut self.nav_proj, stshell::StNav::new("look"));
        // відновлення з попередньої версії на GitHub: що показати (готуємо до замикання) і яку дію натиснули (виконуємо після)
        let gh_view: Option<GhRestoreView> = (nav.cur == "github").then(|| {
            let g = &self.st.gh_restore;
            GhRestoreView {
                versions: g.versions.as_ref().map(|v| v.iter().map(|x| (x.date.clone(), x.author.clone(), x.message.clone())).collect()),
                picked: g.picked,
                summary: g.summary.clone(),
                with_glossary: g.with_glossary,
                armed: g.armed,
                error: g.error.clone(),
                busy: self.st.gh_restore_busy(),
                loaded: g.old.is_some(),
            }
        });
        let mut gh_act: Option<GhAct> = None;
        // «Правила QA» розкриваються прямо на сторінці (раніше — кнопка «Налаштувати…» й окреме вікно): дані готуємо до замикання, дії застосовуємо після
        let qa_f = self.st.file.unwrap_or(0);
        let qa_rules = if nav.cur == "qa" { self.st.qa_rules_view(qa_f) } else { Vec::new() };
        let (mut qa_apo, qa_words) = self.keep_edit.take().unwrap_or_else(|| self.st.qa_keep());
        let qa_before = (qa_apo.clone(), qa_words.clone());
        let mut qa_typo = self.typo_edit.take().unwrap_or_else(|| self.st.qa_typo());
        let qa_typo_before = qa_typo.clone();
        let mut qa_custom = self.custom_edit.take().unwrap_or_else(|| self.st.qa_custom());
        let qa_custom_before = qa_custom.clone();
        let mut qa_set: Option<(String, &'static str)> = None;
        let mut qa_fix: Option<String> = None;
        // «Перенесення рядків» — теж прямо на сторінці: правки йдуть у `wrap_edit`, застосовуємо після замикання
        let (mut wr_w, mut wr_sample, mut wr_face) = self.wrap_edit.take().unwrap_or_else(|| (self.st.wrap_settings(), WRAP_SAMPLE.to_string(), false));
        let wr_before = wr_w.clone();
        let wr_preview = if nav.cur == "wrap" { self.st.wrap_preview(&wr_sample, wr_face) } else { (String::new(), 0) };
        // який шрифт добирає літери, яких нема в шрифті гри: автоматично, один зі шрифтів теки `fonts/` гри чи системний із засічками
        let fb_cur = self.st.fallback_font_choice();
        let fb_options: Vec<(String, Option<String>)> = if nav.cur == "wrap" {
            let mut v = vec![("автоматично (Times New Roman, як у Windows)".to_string(), None)];
            v.extend(self.st.game_font_files().into_iter().map(|(n, _)| (n.rsplit_once('.').map_or(n.clone(), |(a, _)| a.to_string()), Some(n))));
            v
        } else {
            Vec::new()
        };
        let mut fb_pick: Option<Option<String>> = None;
        // «Мови» теж прямо на сторінці: довідкові мови, мовці й команди плагінів. Дані готуємо до замикання (скан файлів — один раз), дії застосовуємо після
        let on_lang = nav.cur == "lang";
        let ref_have = if on_lang { self.st.reference_info() } else { Vec::new() };
        let ref_shown: Vec<bool> = ref_have.iter().map(|(c, _)| !self.st.reference_hidden(c)).collect();
        let mut ref_lang = self.ref_win.take().unwrap_or_default();
        let (mut ref_toggle, mut ref_remove): (Option<String>, Option<String>) = (None, None);
        let mut ref_pick: Option<(String, bool)> = None;
        let mut spk: Option<Vec<(transly_core::speakers::SpeakerCandidate, String)>> = if on_lang { Some(self.spk_win.take().unwrap_or_else(|| self.st.speaker_candidates())) } else { None };
        let mut spk_save = false;
        if !on_lang {
            self.lang_cands = None;
        } else if self.lang_cands.is_none() {
            self.lang_cands = Some(self.st.plugin_candidates());
        }
        let plug_cands = self.lang_cands.clone().unwrap_or_default();
        let (plug_saved, _) = self.st.plugin_choice();
        let plug_known: std::collections::HashSet<String> = plug_cands.iter().map(|c| c.name.clone()).collect();
        let plug_keep: Vec<String> = plug_saved.iter().filter(|n| !plug_known.contains(n.as_str())).cloned().collect();
        let mut plug_chosen: Option<std::collections::BTreeSet<String>> = if on_lang { Some(self.plug_win.take().unwrap_or_else(|| self.plug_default(&plug_cands))) } else { None };
        let mut plug_apply = false;
        let (mut apply, mut save, mut cancel) = (false, false, false);
        let mut branch_act: Option<(String, u8)> = None;
        let mut new_branch = false;
        let mut go: Option<&'static str> = None;
        let (mut import_terms, mut import_tm) = (false, false);
        let (mut imp_terms, mut imp_tm) = (std::mem::take(&mut self.imp_terms), std::mem::take(&mut self.imp_tm));
        let mut reset_click = false;
        let armed = self.reset_arm.is_some_and(|t| t.elapsed().as_secs() < 6);
        let esc_armed = self.esc_at.is_some_and(|t| t.elapsed().as_secs() < 4);
        let esc = stshell::StShell { key: "project", aria: "Налаштування проєкту", crumb: title.clone(), height: 700.0, groups: Self::PROJECT_PAGES, search: true, dirty, esc_armed }.show(
            ctx,
            &mut nav,
            |ui, page| match page {
                "look" => {
                    // «Так проєкт виглядає в шапці й у меню»: картка 12×14 з рамкою, значок 40, назва 15/600
                    let w = ui.available_width();
                    let tg = ui.painter().layout_no_wrap(title.clone(), ipw(15.0, 600), TEXT);
                    let sg = ui.painter().layout_no_wrap("Так проєкт виглядає в шапці й у меню".to_string(), ip(12.5), MUTE);
                    let (card, cresp) = ui.allocate_exact_size(vec2(w, 12.0 + 40.0 + 12.0 + 2.0), Sense::hover());
                    cresp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, true, format!("Проєкт: {title}")));
                    ui.painter().rect(card, CornerRadius::same(crate::theme::R3), BG, Stroke::new(1.0_f32, LINE), StrokeKind::Inside);
                    let av = Rect::from_min_size(pos2(card.left() + 15.0, card.top() + 13.0), vec2(40.0, 40.0));
                    ui.painter().rect_filled(av, CornerRadius::same(8), accent_solid());
                    ui.painter().text(av.center(), Align2::CENTER_CENTER, &letters, mp(if letters.chars().count() > 1 { 14.0 } else { 16.0 }), Color32::WHITE);
                    let tx = av.right() + 12.0;
                    let th = tg.size().y + sg.size().y;
                    let ty = card.center().y - th / 2.0;
                    ui.painter().clip_in(Rect::from_min_max(pos2(tx, card.top()), pos2(card.right() - 14.0, card.bottom()))).galley(pos2(tx, ty), tg.clone(), TEXT);
                    ui.painter().galley(pos2(tx, ty + tg.size().y), sg, MUTE);
                    ui.add_space(10.0);
                    stshell::sub(ui, "Назва проєкту", false, |ui| {
                        ui.spacing_mut().item_spacing.y = 6.0;
                        let (fname, gname) = (v.folder_name.clone(), v.game_title.clone());
                        let sample = |text: &str, none: &str| if text.is_empty() { RichText::new(none) } else { RichText::new(text) };
                        stshell::radio(ui, &mut v.name_from, "folder", "З папки гри", Some(sample(&fname, "папку ще не обрано")), !fname.is_empty());
                        stshell::radio(ui, &mut v.name_from, "game", "З назви в грі", Some(sample(&gname, "гра не називає себе")), !gname.is_empty());
                        ui.horizontal(|ui| {
                            stshell::radio(ui, &mut v.name_from, "custom", "Своя назва", None, true);
                            let r = stshell::input(ui, &mut v.title, "наприклад, Покинута хатина", ui.available_width());
                            r.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::TextEdit, true, "Назва, написана вручну"));
                            if r.changed() && !v.title.trim().is_empty() {
                                v.name_from = "custom".into();
                            }
                        });
                        stshell::hint(ui, "Назва лише підпис: переклад, злиття й синхронізація від неї не залежать, тож її можна міняти будь-коли.");
                    });
                    stshell::sub(ui, "Значок і колір", true, |ui| {
                        stshell::grid_row(ui, "Літери значка (1–2)", |ui| {
                            let mut t = v.icon_text.clone();
                            let r = stshell::input(ui, &mut t, "", ui.available_width());
                            v.icon_text = t.chars().take(2).collect();
                            r.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::TextEdit, true, "Літери значка"));
                        });
                        stshell::hint(ui, &if v.icon_text.trim().is_empty() { format!("Порожньо: перші літери назви ({auto_letters}).") } else { "Свої літери: вони не залежать від назви.".to_string() });
                        stshell::grid_row(ui, "Колір акценту", |ui| {
                            let mut h = hue as f32;
                            let sl = stshell::hue_slider(ui, &mut h);
                            sl.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Slider, true, "Колір акценту"));
                            if sl.changed() {
                                v.hue = Some(h.round() as u32);
                            }
                        });
                        ui.horizontal(|ui| {
                            let (sw, _) = ui.allocate_exact_size(vec2(16.0, 16.0), Sense::hover());
                            ui.painter().circle_filled(sw.center(), 8.0, accent());
                            ui.label(RichText::new(if v.hue.is_none() { format!("Колір береться з назви проєкту: {hue}°") } else { format!("Обрано вручну: {hue}°") }).size(crate::theme::snap(12.5)).color(MUTE));
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if ui.add_enabled(v.hue.is_some(), egui::Button::new("Як за назвою").min_size(vec2(0.0, 28.0))).clicked() {
                                    v.hue = None;
                                }
                            });
                        });
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 8.0;
                            for preset in [185u32, 215, 245, 275, 305, 335] {
                                let tk = transly_core::theme::theme_tokens(preset);
                                let c = tk.get("--accent").map_or(accent(), |hx| u32::from_str_radix(hx.trim_start_matches('#'), 16).map_or(accent(), |n| Color32::from_rgb((n >> 16) as u8, (n >> 8) as u8, n as u8)));
                                let (r, resp) = ui.allocate_exact_size(vec2(26.0, 26.0), Sense::click());
                                resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Button, true, preset == hue, format!("Відтінок {preset}°")));
                                ui.painter().circle_filled(r.center(), 13.0, c);
                                if preset == hue {
                                    ui.painter().circle_stroke(r.center(), 12.0, Stroke::new(2.0_f32, TEXT));
                                }
                                if resp.clicked() {
                                    v.hue = Some(preset);
                                }
                            }
                        });
                        stshell::hint(ui, "Колір береться з холодної частини кола, щоб його не сплутати зі статусами. Він міняється в усьому застосунку одразу і лишається, коли ви збережете.");
                    });
                }
                "branches" => {
                    // таблиця «Гілка / Від / Рядків / Дії» (`.pjs-brt`): рядки 36 заввишки з лінією знизу, поточна підсвічена
                    let w = ui.available_width();
                    let cols = [w * 0.30, w * 0.18, w * 0.16, w * 0.36];
                    let (hr, _) = ui.allocate_exact_size(vec2(w, 32.0), Sense::hover());
                    let mut x = hr.left() + 10.0;
                    for (i, t) in ["Гілка", "Від", "Рядків", ""].into_iter().enumerate() {
                        ui.painter().text(pos2(x, hr.center().y), Align2::LEFT_CENTER, t, ip(12.5), MUTE);
                        x += cols[i];
                    }
                    ui.painter().hline(hr.x_range(), hr.bottom() - 0.5, Stroke::new(1.0_f32, LINE));
                    ui.spacing_mut().item_spacing.y = 0.0;
                    for (n, rows, cur, from) in &branches {
                        let (r, _) = ui.allocate_exact_size(vec2(w, 40.0), Sense::hover());
                        if *cur {
                            ui.painter().rect_filled(r, CornerRadius::ZERO, theme::over(BG, accent(), 0.12));
                        }
                        ui.painter().hline(r.x_range(), r.bottom() - 0.5, Stroke::new(1.0_f32, LINE));
                        let mut x = r.left() + 10.0;
                        icons::paint(ui, Rect::from_center_size(pos2(x + 8.0, r.center().y), vec2(16.0, 16.0)), "branch", MUTE);
                        ui.painter().text(pos2(x + 24.0, r.center().y), Align2::LEFT_CENTER, n, ipw(13.0, 500), TEXT);
                        x += cols[0];
                        ui.painter().text(pos2(x, r.center().y), Align2::LEFT_CENTER, from, ip(13.0), TEXT);
                        x += cols[1];
                        ui.painter().text(pos2(x, r.center().y), Align2::LEFT_CENTER, format!("{rows} {}", transly_core::plural::plural_form(*rows as i64, ["рядок", "рядки", "рядків"])), ip(13.0), TEXT);
                        // дії праворуч: «поточна ✓» або «Перемкнути», «Перейменувати…», «Видалити»
                        let mut ui2 = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_max(pos2(r.right() - cols[3], r.top()), pos2(r.right() - 10.0, r.bottom()))).layout(egui::Layout::right_to_left(egui::Align::Center)));
                        ui2.spacing_mut().item_spacing.x = 6.0;
                        if n != "main" && !*cur && ui2.add(egui::Button::new("Видалити").min_size(vec2(0.0, 28.0))).clicked() {
                            branch_act = Some((n.clone(), 2));
                        }
                        if n != "main" && ui2.add(egui::Button::new("Перейменувати…").min_size(vec2(0.0, 28.0))).clicked() {
                            branch_act = Some((n.clone(), 3));
                        }
                        if *cur {
                            ui2.label(RichText::new("поточна ✓").size(crate::theme::snap(12.5)).color(OK));
                        } else if ui2.add(egui::Button::new("Перемкнути").min_size(vec2(0.0, 28.0))).clicked() {
                            branch_act = Some((n.clone(), 0));
                        }
                    }
                    ui.add_space(16.0);
                    stshell::acts(ui, |ui| {
                        if plain_button(ui, "+ Нова гілка…").clicked() {
                            new_branch = true;
                        }
                        if ui.add_enabled(branches.len() > 1, egui::Button::new("Злити гілку…").min_size(vec2(0.0, 28.0))).clicked() {
                            go = Some("branches");
                        }
                    });
                }
                "folder" => {
                    ui.label(RichText::new("Папка гри цього проєкту").size(crate::theme::snap(12.5)).color(TEXT));
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        let w = ui.available_width() - 8.0 - 90.0;
                        let (r, _) = ui.allocate_exact_size(vec2(w.max(120.0), 30.0), Sense::hover());
                        ui.painter().rect(r, CornerRadius::same(R2), theme::over(BG, Color32::WHITE, 0.03), Stroke::new(1.0_f32, LINE), StrokeKind::Inside);
                        ui.painter().clip_in(r.shrink2(vec2(10.0, 0.0))).text(pos2(r.left() + 10.0, r.center().y), Align2::LEFT_CENTER, &folder, ip(12.5), TEXT);
                        if plain_button(ui, "Змінити…").clicked() {
                            go = Some("folder");
                        }
                    });
                    stshell::hint(ui, "Папка запам’ятовується для проєкту й відновлюється під час запуску. Її назва стає назвою проєкту, поки ви не оберете іншу.");
                }
                "file" => {
                    stshell::hint(ui, "Проєкт зберігається поруч із грою. Файл проєкту можна передати на інший пристрій або відкрити з нього.");
                    stshell::acts(ui, |ui| {
                        if plain_button(ui, "Зберегти проєкт у файл").clicked() {
                            go = Some("save");
                        }
                        if plain_button(ui, "Імпортувати з файлу…").clicked() {
                            go = Some("open");
                        }
                    });
                }
                "lang" => {
                    stshell::sub(ui, "Мови гри", false, |ui| {
                        stshell::grid_row(ui, "Мова оригіналу", |ui| {
                            let w = ui.available_width();
                            stshell::input(ui, &mut v.source_lang, "", w);
                        });
                        stshell::grid_row(ui, "Мова перекладу", |ui| {
                            let w = ui.available_width();
                            stshell::input(ui, &mut v.target_lang, "", w);
                        });
                    });
                    stshell::sub(ui, "Тексти плагінів", false, |ui| {
                        stshell::hint(ui, "Частина ігор показує текст не вікнами повідомлень, а командами плагінів (спливаючі репліки, пункти меню). Позначте команди, чий текст треба перекладати.");
                        if let Some(chosen) = plug_chosen.as_mut() {
                            if plug_cands.is_empty() {
                                ui.label(RichText::new("У цій грі не знайдено команд плагінів із текстом.").color(MUTE));
                            }
                            egui::ScrollArea::vertical().id_salt("plug-cands").auto_shrink([false, true]).max_height(240.0).show(ui, |ui| {
                                for c in &plug_cands {
                                    let mut on = chosen.contains(&c.name);
                                    ui.horizontal(|ui| {
                                        if stshell::check(ui, &mut on, "").changed() {
                                            if on {
                                                chosen.insert(c.name.clone());
                                            } else {
                                                chosen.remove(&c.name);
                                            }
                                        }
                                        ui.vertical(|ui| {
                                            ui.label(RichText::new(&c.name).strong().color(TEXT));
                                            ui.label(RichText::new(format!("{} з текстом{}{}", c.with_text, if c.with_text < c.count { format!(" із {}", c.count) } else { String::new() }, if c.likely { " · схоже на текст для гравця" } else { "" })).size(crate::theme::snap(11.0)).color(MUTE));
                                            for x in c.samples.iter().take(3) {
                                                ui.label(RichText::new(format!("«{}»", x.replace('\n', " "))).size(crate::theme::snap(11.0)).color(DIM));
                                            }
                                        });
                                    });
                                    ui.add_space(4.0);
                                }
                            });
                            if !plug_keep.is_empty() {
                                ui.label(RichText::new(format!("Також увімкнено раніше: {}.", plug_keep.join(", "))).color(MUTE));
                            }
                            let mut note_on = chosen.contains(NOTE_FLAG);
                            if stshell::check(ui, &mut note_on, "Продовження описів із приміток предметів, зброї, броні й навичок").changed() {
                                if note_on {
                                    chosen.insert(NOTE_FLAG.to_string());
                                } else {
                                    chosen.remove(NOTE_FLAG);
                                }
                            }
                            stshell::hint(ui, "Якщо в грі опис предмета довший за два рядки, його продовження лежить на початку примітки (до першого рядка з «<»). Тоді воно з'являється окремим рядком «продовження опису».");
                            stshell::acts(ui, |ui| {
                                if crate::primary_button(ui, "Застосувати вибір").on_hover_text("Рядки гри читаються заново: тексти цих команд з'являться в таблиці, переклади лишаться на місцях").clicked() {
                                    plug_apply = true;
                                }
                            });
                        }
                    });
                    stshell::sub(ui, "Мовці", false, |ui| {
                        if let Some(list) = spk.as_mut() {
                            if list.is_empty() {
                                stshell::hint(ui, "Усі діалоги вже мають мовця. Тут з'являться імена, які можна визначити за текстом, обличчям, позначкою розробника чи подією.");
                            } else {
                                stshell::hint(ui, "Дайте ім'я тому, хто говорить: за ім'ям у тексті, обличчям, позначкою розробника чи подією. Імен мовців у грі на RPG Maker MV немає.");
                                egui::ScrollArea::vertical().id_salt("spk-cands").auto_shrink([false, true]).max_height(260.0).show(ui, |ui| {
                                    for (c, name) in list.iter_mut() {
                                        ui.horizontal(|ui| {
                                            let kind = match c.kind {
                                                transly_core::speakers::CandKind::Hdr => "імʼя в тексті",
                                                transly_core::speakers::CandKind::Face => "обличчя",
                                                transly_core::speakers::CandKind::Note => "позначка",
                                                transly_core::speakers::CandKind::Event => "подія",
                                            };
                                            ui.vertical(|ui| {
                                                ui.label(RichText::new(format!("{}  ({kind}, рядків: {})", c.label, c.count)).color(TEXT));
                                                ui.label(RichText::new(&c.sample).size(crate::theme::snap(11.0)).color(MUTE));
                                            });
                                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                                stshell::input(ui, name, "ім'я", 160.0);
                                            });
                                        });
                                        ui.separator();
                                    }
                                });
                                stshell::acts(ui, |ui| {
                                    if crate::primary_button(ui, "Зберегти імена").clicked() {
                                        spk_save = true;
                                    }
                                });
                            }
                        }
                    });
                    stshell::sub(ui, "Довідкові мови", true, |ui| {
                        stshell::hint(ui, "Додайте ту саму гру іншими мовами (наприклад, російською, польською): кожна з’явиться під оригіналом як довідка. Рядки вирівнюються автоматично, навіть якщо в тій версії є додані чи прибрані репліки.");
                        if ref_have.is_empty() {
                            ui.label(RichText::new("Довідкових мов ще немає.").color(MUTE));
                        }
                        for (i, (code, n)) in ref_have.iter().enumerate() {
                            ui.horizontal(|ui| {
                                let mut on = ref_shown[i];
                                if stshell::check(ui, &mut on, &format!("{} · {n} рядків", code.to_uppercase())).changed() {
                                    ref_toggle = Some(code.clone());
                                }
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    if plain_button(ui, "Прибрати").on_hover_text("Прибрати цю довідкову мову з проєкту (її можна додати знову)").clicked() {
                                        ref_remove = Some(code.clone());
                                    }
                                    if plain_button(ui, "Оновити…").on_hover_text("Зчитати цю мову з папки заново (потрібно, щоб зʼявились нові типи рядків)").clicked() {
                                        ref_pick = Some((code.clone(), false));
                                    }
                                });
                            });
                        }
                        stshell::grid_row(ui, "Код мови нової довідки", |ui| {
                            let w = ui.available_width();
                            stshell::input(ui, &mut ref_lang, "ru", w.min(120.0));
                        });
                        stshell::acts(ui, |ui| {
                            if ui.add_enabled(!ref_lang.trim().is_empty(), egui::Button::new(RichText::new("Додати: обрати папку…").color(Color32::WHITE)).fill(accent_solid()).min_size(vec2(0.0, 28.0))).clicked() {
                                ref_pick = Some((ref_lang.clone(), true));
                            }
                        });
                    });
                }
                "links" => {
                    stshell::grid_row(ui, "Автозаповнення однакових рядків після «Надіслати»", |ui| {
                        let name = |m: &str| match m {
                            "auto" => "заповнювати порожні й самому оновлювати різні (вичитані не чіпає)",
                            "off" => "не заповнювати",
                            _ => "заповнювати порожні чернетками, про різні питати (рекомендовано)",
                        };
                        egui::ComboBox::from_id_salt("link-mode").width(ui.available_width() - 8.0).wrap_mode(egui::TextWrapMode::Truncate).selected_text(name(&v.link_mode)).show_ui(ui, |ui| {
                            for m in ["ask", "auto", "off"] {
                                ui.selectable_value(&mut v.link_mode, m.to_string(), name(m));
                            }
                        });
                    });
                    stshell::check(ui, &mut v.auto_main, "Головним повтором автоматично стає перший перекладений рядок, а далі — вичитаний");
                    stshell::hint(ui, "Порожні зв’язані рядки заповнюються одразу після надсилання чернетками з позначкою «авто» (цю дію можна відмінити в повідомленні). Вичитаний рядок і рядок, який ви змінили пізніше, не перезаписуються без вашого вибору.");
                }
                "qa" => {
                    stshell::grid_row(ui, "Найдовший рядок (0 — без межі)", |ui| {
                        let w = ui.available_width();
                        stshell::number(ui, egui::DragValue::new(&mut v.line_limit).range(0.0..=500.0), w);
                    });
                    stshell::check(ui, &mut v.block_errors, "Не надсилати рядок із помилкою QA");
                    stshell::hint(ui, "Довжина тексту не обмежується: застосунок лише радить.");
                    ui.add_space(8.0);
                    stshell::sub(ui, "Знаки й слова, яких не можна", false, |ui| {
                        use transly_core::qarules::{CustomRule, RuleSeverity};
                        let level_of = |id: &str| qa_rules.iter().find(|r| r.0 == id).map_or("warn", |r| r.3.as_str()).to_string();
                        let lv_name = |l: &str| match l { "bad" => "Помилка", "off" => "Вимкнено", _ => "Порада" };
                        let mut lvl_pick: Option<(String, &'static str)> = None;
                        let level_combo = |ui: &mut egui::Ui, salt: &str, cur: &str| -> Option<&'static str> {
                            let mut pick = None;
                            egui::ComboBox::from_id_salt(salt).width(88.0).selected_text(lv_name(cur)).show_ui(ui, |ui| {
                                for (lv, label) in [("warn", "Порада"), ("bad", "Помилка"), ("off", "Вимкнено")] {
                                    if ui.selectable_label(cur == lv, label).clicked() {
                                        pick = Some(lv);
                                    }
                                }
                            });
                            pick
                        };
                        let head = |ui: &mut egui::Ui, t: &str| {
                            ui.label(RichText::new(t).size(crate::theme::snap(10.5)).color(DIM));
                        };
                        let mut del: Option<usize> = None;
                        egui::Grid::new("qa-signs").num_columns(6).spacing([8.0, 6.0]).show(ui, |ui| {
                            head(ui, "НЕ МОЖНА");
                            head(ui, "");
                            head(ui, "ЗАМІНИТИ НА");
                            head(ui, "ЦІЛЕ СЛОВО");
                            head(ui, "РІВЕНЬ");
                            head(ui, "");
                            ui.end_row();
                            // Апостроф: один знак; порожнє поле — будь-який правильний
                            ui.label(RichText::new("' ´ ` ‘ ʹ між літерами").monospace().color(MUTE));
                            ui.label(RichText::new("→").color(DIM));
                            let shown = if qa_apo == "any" { String::new() } else { qa_apo.clone() };
                            if let Some(t) = sign_field(ui, "sf-apo", "Апостроф: чим замінити", &shown, 210.0, "’ чи ʼ", |t| t.is_empty() || transly_core::qaconfig::valid_apostrophe(t)) {
                                qa_apo = if t.is_empty() { "any".into() } else { t };
                            }
                            ui.label("");
                            if let Some(lv) = level_combo(ui, "lv-apo", &level_of("uk-apostrophe")) {
                                lvl_pick = Some(("uk-apostrophe".into(), lv));
                            }
                            ui.label("");
                            ui.end_row();
                            // Лапки: відкривальна й закривальна окремо
                            ui.label(RichText::new("\" „ “ ” інші за обрані").monospace().color(MUTE));
                            ui.label(RichText::new("→").color(DIM));
                            let cur_q = qa_typo.quotes.clone();
                            if let Some(t) = sign_field(ui, "sf-q", "Лапки: чим замінити", &cur_q, 210.0, "«»", transly_core::qaconfig::valid_quotes) {
                                qa_typo.quotes = if t.chars().count() == 1 { format!("{t}{t}") } else { t };
                            }
                            ui.label("");
                            if let Some(lv) = level_combo(ui, "lv-quotes", &level_of("uk-quotes")) {
                                lvl_pick = Some(("uk-quotes".into(), lv));
                            }
                            ui.label("");
                            ui.end_row();
                            // Три крапки: «…» або «...»
                            ui.label(RichText::new(if qa_typo.ellipsis == "..." { "…" } else { "..." }).monospace().color(MUTE));
                            ui.label(RichText::new("→").color(DIM));
                            if let Some(t) = sign_field(ui, "sf-ell", "Три крапки: чим замінити", &qa_typo.ellipsis, 210.0, "… або ...", |t| transly_core::qarules::ELLIPSES.contains(&t)) {
                                qa_typo.ellipsis = t;
                            }
                            ui.label("");
                            if let Some(lv) = level_combo(ui, "lv-ell", &level_of("uk-ellipsis")) {
                                lvl_pick = Some(("uk-ellipsis".into(), lv));
                            }
                            ui.label("");
                            ui.end_row();
                            // власні правила
                            for (i, cr) in qa_custom.iter_mut().enumerate() {
                                let shown = cr.find.join(", ");
                                if let Some(t) = sign_field(ui, &format!("cf-{i}"), &format!("Правило {}: що не можна", i + 1), &shown, 190.0, "що не можна (через кому)", |_| true) {
                                    cr.find = t.split(',').map(|p| p.trim().to_string()).filter(|p| !p.is_empty()).collect();
                                }
                                ui.label(RichText::new("→").color(DIM));
                                let rep = cr.replace.clone();
                                if let Some(t) = sign_field(ui, &format!("cr-{i}"), &format!("Правило {}: чим замінити", i + 1), &rep, 210.0, "чим замінити", |_| true) {
                                    cr.replace = t;
                                }
                                ui.checkbox(&mut cr.whole, "");
                                let cur = cr.level.as_str();
                                if let Some(lv) = level_combo(ui, &format!("cl-{i}"), cur) {
                                    cr.level = RuleSeverity::parse(lv).unwrap_or(RuleSeverity::Warn);
                                }
                                if plain_button(ui, "Вилучити").clicked() {
                                    del = Some(i);
                                }
                                ui.end_row();
                            }
                        });
                        if lvl_pick.is_some() {
                            qa_set = lvl_pick;
                        }
                        if let Some(i) = del {
                            qa_custom.remove(i);
                        }
                        if plain_button(ui, "+ Додати правило").clicked() {
                            qa_custom.push(CustomRule { find: vec!["вельми".into()], replace: "дуже".into(), whole: true, level: RuleSeverity::Warn });
                        }
                        stshell::hint(ui, "Знак чи слово зліва підкреслюється в тексті, праворуч його заміна (Alt+Enter виправляє). Цілі слова порівнюються без урахування регістру. Інший знак апострофа чи лапок ставиться в усіх рядках одразу (можна скасувати).");
                    });
                    stshell::sub(ui, "Правила", true, |ui| {
                        for (id, title, explain, level, rows, fixable) in qa_rules.iter().filter(|r| !matches!(r.0.as_str(), "uk-apostrophe" | "uk-quotes" | "uk-ellipsis")) {
                            egui::Frame::new().fill(PANEL2).corner_radius(CornerRadius::same(R2)).inner_margin(egui::Margin::symmetric(10, 7)).show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.horizontal_wrapped(|ui| {
                                    ui.label(RichText::new(title).color(TEXT));
                                    ui.label(RichText::new(format!("рядків: {rows}")).size(crate::theme::snap(11.0)).color(MUTE));
                                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                        if *fixable > 0 && plain_button(ui, &format!("Виправити ({fixable})")).clicked() {
                                            qa_fix = Some(id.clone());
                                        }
                                        for (lv, label) in [("bad", "Помилка"), ("warn", "Порада"), ("off", "Вимкнено")] {
                                            if ui.selectable_label(level == lv, label).clicked() {
                                                qa_set = Some((id.clone(), lv));
                                            }
                                        }
                                    });
                                });
                                ui.label(RichText::new(explain).size(crate::theme::snap(11.0)).color(MUTE));
                            });
                            ui.add_space(4.0);
                        }
                    });
                }
                "wrap" => {
                    use transly_core::wrapconfig::{HyphenMode, WrapKeep, WrapMode, WrapUnit};
                    stshell::hint(ui, "Вікно повідомлення в грі не переносить рядки саме. Тут обираєте, хто це робить і як. Довжина перекладу ніколи не обмежується, це лише рекомендації.");
                    stshell::sub(ui, "Шрифт для літер, яких нема в шрифті гри", false, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            let mut sel = fb_cur.clone();
                            for (label, value) in &fb_options {
                                stshell::chip_val(ui, &mut sel, value.clone(), label);
                            }
                            if sel != fb_cur {
                                fb_pick = Some(sel);
                            }
                        });
                        // порівняння: той самий текст у розмірі шрифту гри кожним кандидатом, щоб звірити з літерами у вікні гри
                        for (label, family) in theme::comparison_families() {
                            ui.label(RichText::new(label).size(crate::theme::snap(11.0)).color(MUTE));
                            ui.label(RichText::new("кожному сенсі цих слів» — А як саме? Якщо навіть того не").font(egui::FontId::new(wr_w.px.font as f32, family)).color(TEXT));
                        }
                        stshell::hint(ui, "У шрифті гри (gamefont.css) може не бути кирилиці: гра тоді малює такі літери іншим шрифтом, а за його ширинами переносяться рядки. Типово це Times New Roman, як у браузері, що запускає гру (це припущення; звірте літери нижче з вікном гри). Якщо літери у вашій грі інші, оберіть шрифт зі списку (це файли з теки fonts вашої гри).");
                    });
                    stshell::sub(ui, "Ширина рядка", false, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            stshell::chip_val(ui, &mut wr_w.unit, WrapUnit::Px, "у пікселях гри (точно)");
                            stshell::chip_val(ui, &mut wr_w.unit, WrapUnit::Chars, "у символах");
                        });
                        if wr_w.unit == WrapUnit::Px {
                            stshell::grid_row(ui, "Вікно повідомлення: ширина й шрифт, px", |ui| {
                                ui.horizontal(|ui| {
                                    stshell::number(ui, egui::DragValue::new(&mut wr_w.px.width).range(320..=4096), 72.0);
                                    stshell::number(ui, egui::DragValue::new(&mut wr_w.px.font).range(10..=96), 72.0);
                                });
                            });
                            stshell::hint(ui, "Рядок міряється літерами шрифту гри (кирилиця зі шрифту із засічками, як у самій грі), тож місце заповнюється повністю. Типове вікно RPG Maker: 816 × шрифт 28; поля 18 з боків, портрет персонажа забирає ще 168.");
                        } else {
                            stshell::hint(ui, "Ширина в символах задається в «Правила QA → Найдовший рядок»: груба, бо літери мають різну ширину.");
                        }
                    });
                    stshell::sub(ui, "Коли переносити", false, |ui| {
                        stshell::radio_val(ui, &mut wr_w.mode, WrapMode::Build, "Під час збірки й запуску гри (рекомендовано)");
                        stshell::radio_val(ui, &mut wr_w.mode, WrapMode::Text, "У тексті, коли надсилаю рядок");
                        stshell::radio_val(ui, &mut wr_w.mode, WrapMode::Off, "Не переносити (лише попереджати)");
                    });
                    stshell::sub(ui, "Переніс слів", false, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            stshell::chip_val(ui, &mut wr_w.hyphen, HyphenMode::Off, "не переносити слова");
                            stshell::chip_val(ui, &mut wr_w.hyphen, HyphenMode::Needed, "лише коли треба");
                            stshell::chip_val(ui, &mut wr_w.hyphen, HyphenMode::Fill, "коли краще заповнює");
                        });
                        stshell::grid_row(ui, "Літер до / після переносу", |ui| {
                            ui.horizontal(|ui| {
                                stshell::number(ui, egui::DragValue::new(&mut wr_w.min_left).range(1..=6), 72.0);
                                stshell::number(ui, egui::DragValue::new(&mut wr_w.min_right).range(1..=6), 72.0);
                            });
                        });
                    });
                    stshell::sub(ui, "Розриви, які поставили ви", false, |ui| {
                        stshell::radio_val(ui, &mut wr_w.keep, WrapKeep::Long, "Зберігати, переносити лише задовгі (рекомендовано)");
                        stshell::radio_val(ui, &mut wr_w.keep, WrapKeep::Reflow, "Збирати текст заново завжди");
                        stshell::grid_row(ui, "Попереджати, коли рядків більше, ніж (0 — вимкнено)", |ui| {
                            let w = ui.available_width();
                            stshell::number(ui, egui::DragValue::new(&mut wr_w.max_lines).range(0..=12), w.min(72.0));
                        });
                    });
                    stshell::sub(ui, "Приклад", true, |ui| {
                        stshell::textarea(ui, &mut wr_sample, 3);
                        stshell::check(ui, &mut wr_face, "Поруч портрет персонажа");
                        ui.label(RichText::new(&wr_preview.0).monospace().color(TEXT));
                        ui.label(RichText::new(format!("Рядків: {}", wr_preview.1)).size(crate::theme::snap(11.0)).color(MUTE));
                    });
                }
                "terms" => {
                    stshell::hint(ui, "З файлу: таблиця Google Sheets, збережена як веб-сторінка (.html), або .csv / .tsv із колонками «Оригінал», «Переклад 1…», «Опис», «Розділ».");
                    stshell::acts(ui, |ui| {
                        if plain_button(ui, "Імпортувати з файлу…").clicked() {
                            if let Some(p) = rfd::FileDialog::new().add_filter("Текст і таблиці", &["txt", "tsv", "csv", "html", "htm"]).pick_file() {
                                imp_terms = std::fs::read_to_string(p).unwrap_or_default();
                                import_terms = !imp_terms.trim().is_empty();
                            }
                        }
                    });
                    stshell::hint(ui, "Або вставте рядки «англійською, табуляція, українською»:");
                    stshell::textarea(ui, &mut imp_terms, 4);
                    stshell::acts(ui, |ui| {
                        if ui.add_enabled(!imp_terms.trim().is_empty(), egui::Button::new("Імпортувати вставлені терміни").min_size(vec2(0.0, 28.0))).clicked() {
                            import_terms = true;
                        }
                    });
                }
                "tm" => {
                    stshell::hint(ui, "Рядки «оригінал, табуляція, переклад».");
                    stshell::textarea(ui, &mut imp_tm, 7);
                    stshell::acts(ui, |ui| {
                        if plain_button(ui, "Завантажити з файлу…").clicked() {
                            if let Some(p) = rfd::FileDialog::new().add_filter("Текст і таблиці", &["txt", "tsv", "csv"]).pick_file() {
                                imp_tm = std::fs::read_to_string(p).unwrap_or_default();
                            }
                        }
                        if ui.add_enabled(!imp_tm.trim().is_empty(), egui::Button::new("Імпортувати пари").min_size(vec2(0.0, 28.0))).clicked() {
                            import_tm = true;
                        }
                    });
                }
                "github" => {
                    stshell::warn_banner(ui, false, "Токен лишається тільки на цьому пристрої", "Дайте йому доступ лише до репозиторію з перекладом (право «Contents: Read and write»). Він не потрапляє у файл проєкту: лежить у сховищі облікових даних Windows і переживає оновлення програми.");
                    stshell::hint(ui, "Переклад зберігається у вашому репозиторії GitHub (краще приватному) звичайними файлами, а історія комітів показує, що й коли змінилося. Створіть репозиторій із файлом README, потім токен: GitHub → Settings → Developer settings → Fine-grained tokens.");
                    stshell::grid_row(ui, "Репозиторій (власник/назва)", |ui| {
                        let w = ui.available_width();
                        let r = stshell::input(ui, &mut v.gh_repo, "ivan/my-translation", w);
                        r.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::TextEdit, true, "Репозиторій GitHub"));
                    });
                    stshell::grid_row(ui, "Токен доступу", |ui| {
                        let w = ui.available_width();
                        let r = stshell::input_ex(ui, &mut token, "", w, true);
                        r.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::TextEdit, true, "Токен GitHub"));
                    });
                    stshell::grid_row(ui, "Гілка (необов’язково)", |ui| {
                        let w = ui.available_width();
                        stshell::input(ui, &mut v.gh_branch, "основна гілка репозиторію", w);
                    });
                    stshell::grid_row(ui, "Папка в репозиторії (необов’язково)", |ui| {
                        let w = ui.available_width();
                        stshell::input(ui, &mut v.gh_dir, "корінь репозиторію", w);
                    });
                    stshell::check(ui, &mut v.gh_originals, "Зберігати в репозиторії оригінальні рядки гри (лише для приватного; без них пристрій без гри, наприклад телефон, не покаже оригінал)");
                    stshell::acts(ui, |ui| {
                        let b = ui.add_enabled(!syncing, egui::Button::new(RichText::new("Синхронізувати з GitHub зараз").color(Color32::WHITE)).fill(accent_solid()).stroke(Stroke::NONE).min_size(vec2(0.0, 28.0)));
                        if b.clicked() {
                            go = Some("gh-sync");
                        }
                    });
                    stshell::hint(ui, if syncing { "Синхронізація триває…" } else { "Зміни полів застосуються перед синхронізацією." });
                    if let Some(g) = &gh_view {
                        stshell::sub(ui, "Відновити з попередньої версії", false, |ui| {
                            stshell::hint(ui, "Повертає переклади (і, за бажанням, глосарій та пам’ять) до стану на обраному коміті. Перед змінами застосунок зберігає копію проєкту, а рядки можна скасувати кнопкою «Скасувати». Потрібні репозиторій і токен вище.");
                            stshell::acts(ui, |ui| {
                                if ui.add_enabled(!g.busy, egui::Button::new("Показати версії").min_size(vec2(0.0, 28.0))).clicked() {
                                    gh_act = Some(GhAct::List);
                                }
                                if g.busy {
                                    ui.label(RichText::new("Завантажую з GitHub…").color(MUTE));
                                }
                            });
                            if !g.error.is_empty() {
                                ui.label(RichText::new(&g.error).size(crate::theme::snap(12.0)).color(WARN));
                            }
                            if let Some(versions) = &g.versions {
                                if versions.is_empty() {
                                    ui.label(RichText::new("У цій гілці й папці комітів нема.").color(MUTE));
                                }
                                egui::ScrollArea::vertical().id_salt("gh-versions").auto_shrink([false, true]).max_height(220.0).show(ui, |ui| {
                                    for (i, (date, author, msg)) in versions.iter().enumerate() {
                                        let when = date.replace('T', " ").trim_end_matches('Z').chars().take(16).collect::<String>();
                                        let line = format!("{when}   {}{}", msg, if author.is_empty() { String::new() } else { format!("   · {author}") });
                                        let r = ui.add(egui::SelectableLabel::new(g.picked == Some(i), RichText::new(line).size(crate::theme::snap(12.5))));
                                        r.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, true, g.picked == Some(i), format!("Версія {when}")));
                                        if r.clicked() && !g.busy {
                                            gh_act = Some(GhAct::Pick(i));
                                        }
                                    }
                                });
                            }
                            if g.picked.is_some() {
                                if let Some(s) = &g.summary {
                                    ui.add_space(6.0);
                                    if s.rows == 0 {
                                        ui.label(RichText::new("Переклади в цій версії такі самі, як зараз: рядків для відновлення нема.").color(MUTE));
                                    } else {
                                        ui.label(RichText::new(format!("Буде змінено рядків: {} у файлах: {}. Повернеться інший переклад: {}, з’явиться переклад: {}, буде очищено: {}, лише статус: {}.", s.rows, s.files, s.restored, s.filled, s.cleared, s.status_only)).size(crate::theme::snap(12.5)).color(TEXT));
                                    }
                                    ui.label(RichText::new(format!("Глосарій: зараз термінів {}, у тій версії {}. Пам’ять перекладів: зараз {}, тоді {}.", s.terms_now, s.terms_then, s.memory_now, s.memory_then)).size(crate::theme::snap(12.0)).color(MUTE));
                                    let mut wg = g.with_glossary;
                                    stshell::check(ui, &mut wg, "Повернути й глосарій та пам’ять перекладів (їх не можна скасувати кнопкою; лишиться лише копія проєкту)");
                                    if wg != g.with_glossary {
                                        gh_act = Some(GhAct::Glossary(wg));
                                    }
                                    stshell::acts(ui, |ui| {
                                        let label = if g.armed { "Так, відновити цю версію" } else { "Відновити цю версію…" };
                                        let b = ui.add_enabled(!g.busy && (s.rows > 0 || g.with_glossary), egui::Button::new(RichText::new(label).color(Color32::WHITE)).fill(if g.armed { BAD.gamma_multiply(0.8) } else { accent_solid() }).stroke(Stroke::NONE).min_size(vec2(0.0, 28.0)));
                                        if b.clicked() {
                                            gh_act = Some(if g.armed { GhAct::Apply } else { GhAct::Arm });
                                        }
                                        if g.armed {
                                            ui.label(RichText::new("Буде збережено копію проєкту; рядки можна скасувати.").color(MUTE));
                                        }
                                    });
                                } else if g.loaded || g.busy {
                                    ui.label(RichText::new("Читаю цю версію з GitHub…").color(MUTE));
                                }
                            }
                        });
                    }
                }
                _ => {
                    if danger_page(ui, armed) {
                        reset_click = true;
                    }
                }
            },
            |ui| {
                if stshell::bar_button(ui, "Скасувати", false, true).clicked() {
                    cancel = true;
                }
                if stshell::bar_button(ui, "Застосувати", false, dirty).clicked() {
                    apply = true;
                }
                if stshell::bar_button(ui, "Зберегти", true, true).clicked() {
                    save = true;
                }
            },
        );
        // мови: довідкові, мовці, команди плагінів
        if let Some(code) = ref_toggle {
            self.st.toggle_reference(&code);
        }
        if let Some(code) = ref_remove {
            self.message = self.st.remove_reference(&code);
        }
        if let Some((code, is_new)) = ref_pick {
            if let Some(dir) = rfd::FileDialog::new().set_title("Папка гри іншою мовою (data)").pick_folder() {
                self.message = self.st.import_reference(&dir, &code).unwrap_or_else(|e| e);
                if is_new {
                    ref_lang.clear();
                }
            }
        }
        self.ref_win = Some(ref_lang);
        if spk_save {
            if let Some(list) = &spk {
                let names: Vec<(String, String)> = list.iter().map(|(c, n)| (c.key.clone(), n.clone())).collect();
                self.message = self.st.set_speakers(&names);
            }
        }
        self.spk_win = spk;
        if plug_apply {
            if let Some(mut chosen) = plug_chosen.take() {
                let note_on = chosen.remove(NOTE_FLAG);
                let mut names = plug_keep.clone();
                names.extend(chosen.iter().cloned());
                self.message = self.st.set_plugin_commands(&names);
                if note_on != self.st.note_descriptions_on() {
                    self.message = self.st.set_note_descriptions(note_on);
                }
                self.draft_for = None;
                self.cell_edit = None;
                // вибір перечитується зі збереженого при наступному кадрі
            }
        } else {
            self.plug_win = plug_chosen;
        }
        // правила QA: зміни застосовуються одразу
        if let Some(c) = fb_pick {
            self.st.set_fallback_font_choice(c);
        }
        if let Some((id, lv)) = qa_set {
            self.st.set_rule_level(&id, lv);
        }
        if let Some(id) = qa_fix {
            let n = self.st.fix_qa_rule(&id);
            self.message = format!("Виправлено рядків: {n}");
        }
        if (qa_apo.clone(), qa_words.clone()) != qa_before {
            self.st.set_qa_keep(&qa_apo, &qa_words);
            // обрали інший знак апострофа: він одразу ставиться в усіх рядках (однією дією, її можна скасувати)
            if qa_apo != qa_before.0 && qa_apo != "any" {
                let n = self.st.fix_qa_rule("uk-apostrophe");
                self.message = if n == 0 { format!("Апостроф {qa_apo}: у рядках усе вже так") } else { format!("Апостроф {qa_apo} поставлено в рядках: {n}. Можна скасувати («Скасувати»)") };
            }
        }
        if qa_typo != qa_typo_before {
            self.st.set_qa_typo(&qa_typo);
            // як з апострофом: обрана пара лапок чи вид трьох крапок одразу ставиться в усіх рядках (одна дія, можна скасувати)
            for (id, what, chosen, was) in [("uk-quotes", "Лапки", &qa_typo.quotes, &qa_typo_before.quotes), ("uk-ellipsis", "Три крапки", &qa_typo.ellipsis, &qa_typo_before.ellipsis)] {
                if chosen != was {
                    let n = self.st.fix_qa_rule_forced(id);
                    self.message = if n == 0 { format!("{what} {chosen}: у рядках усе вже так") } else { format!("{what} {chosen} поставлено в рядках: {n}. Можна скасувати («Скасувати»)") };
                }
            }
        }
        if qa_custom != qa_custom_before {
            self.st.set_qa_custom(&qa_custom);
        }
        if wr_w != wr_before {
            self.st.set_wrap_settings(&wr_w);
        }
        self.custom_edit = Some(qa_custom);
        self.wrap_edit = Some((wr_w, wr_sample, wr_face));
        self.keep_edit = Some((qa_apo, qa_words));
        self.typo_edit = Some(qa_typo);
        self.nav_proj = nav;
        self.token = token;
        self.imp_terms = imp_terms;
        self.imp_tm = imp_tm;
        if import_terms {
            self.message = self.st.import_terms_table(&self.imp_terms.clone());
            self.imp_terms.clear();
        }
        if import_tm {
            self.message = self.st.import_memory(&self.imp_tm.clone());
            self.imp_tm.clear();
        }
        if reset_click {
            self.reset_clicked();
            if self.settings.is_none() {
                return;
            }
        }
        if let Some((n, k)) = branch_act {
            self.branch_action(n, k);
        }
        if new_branch {
            self.br_win = Some(String::new());
        }
        // відновлення з GitHub: також не закриває вікно
        if let Some(a) = gh_act.take() {
            match a {
                GhAct::List => {
                    self.apply_project(&v);
                    if let Err(e) = self.st.start_gh_versions(self.token.clone()) {
                        self.st.gh_restore.error = e;
                    }
                }
                GhAct::Pick(i) => {
                    if let Err(e) = self.st.pick_gh_version(i, self.token.clone()) {
                        self.st.gh_restore.error = e;
                    }
                }
                GhAct::Glossary(b) => self.st.gh_restore.with_glossary = b,
                GhAct::Arm => self.st.gh_restore.armed = true,
                GhAct::Apply => {
                    let with = self.st.gh_restore.with_glossary;
                    self.message = self.st.apply_gh_restore(with);
                    self.draft_for = None;
                }
            }
        }
        // синхронізація з GitHub не закриває вікно: зміни полів застосовуються, і синхронізація починається
        if go == Some("gh-sync") {
            go = None;
            self.apply_project(&v);
            self.message = match self.st.start_sync(self.token.clone()) {
                Ok(()) => "Синхронізація почалась…".into(),
                Err(e) => e,
            };
        }
        // кнопки сторінок, що відкривають окремі вікна: це вікно на цей час закривається (як `away` у вебі), зміни спершу застосовуються
        if let Some(g) = go {
            if dirty {
                self.apply_project(&v);
            }
            self.settings = None;
            self.settings_go(g);
            return;
        }
        if (save || apply) && v.name_from == "custom" && v.title.trim().is_empty() {
            // як у вебі: своя назва обрана, а написати забули
            self.message = "Напишіть свою назву або виберіть іншу".into();
            save = false;
            apply = false;
        }
        if save || apply {
            self.apply_project(&v);
            if apply {
                self.message = "Збережено".into();
            }
        }
        if save || cancel {
            self.settings = None;
        } else if esc && (!dirty || esc_armed) {
            self.settings = None;
            self.esc_at = None;
        } else {
            if esc {
                self.esc_at = Some(std::time::Instant::now());
            }
            self.settings = Some(v);
        }
    }

    /// «Налаштування» (Файл → Налаштування…): вікно `.st-dlg` із пошуком і групами сторінок. Лише те, що стосується застосунку й вас («Загальні», «Вигляд» вікна, «Оновлення», «Власний сервер»);
    /// усе про сам проєкт (назва, мови, перевірка, глосарій, гілки, GitHub, скидання) — у «Налаштуваннях проєкту».
    fn app_settings_window(&mut self, ctx: &egui::Context) {
        let Some(mut v) = self.app_set.clone() else { return };
        let saved = self.st.settings_view();
        let mut relay = self.relay_draft.take().unwrap_or_else(|| self.st.relay.clone());
        let relay_differs = |r: &state::RelayCfg, o: &state::RelayCfg| (&r.url, &r.passphrase, r.every_min) != (&o.url, &o.passphrase, o.every_min);
        let dirty = saved.as_ref().is_some_and(|s| s.general_differs(&v)) || relay_differs(&relay, &self.st.relay);
        let syncing = self.st.syncing();
        let relay_last = self.st.relay.last;
        let (ext_rows, ext_gloss, ext_cmds) = (self.st.host.rows(), self.st.host.glossaries(), self.st.host.commands());
        let mut ext = ExtOut::default();
        let upd_status = self.upd.status.clone();
        let (upd_ready, upd_busy, upd_downloaded) = (self.update_ready(), self.upd.rx.is_some(), self.update_downloaded());
        let version = {
            let id = transly_platform::selfupdate::build_id();
            if id == "dev" { "локальна".to_string() } else { id.chars().take(7).collect() }
        };
        let mut nav = std::mem::replace(&mut self.nav_app, stshell::StNav::new("general"));
        let (mut apply, mut save, mut cancel) = (false, false, false);
        let mut go: Option<&'static str> = None;
        let esc_armed = self.esc_at.is_some_and(|t| t.elapsed().as_secs() < 4);
        let mut sysbar = false;
        let own_chrome = self.chrome_own;
        // налаштування вигляду: ті самі прапорці, що й у меню «Вигляд» і в меню «⋮» списку рядків; змінені тут застосовуються одразу
        let mut view = (self.compact_rows, self.rows_zebra, self.st.group_same, self.show_keys, self.show_counts);
        let esc = stshell::StShell { key: "app", aria: "Налаштування", crumb: String::new(), height: 640.0, groups: Self::APP_PAGES, search: true, dirty, esc_armed }.show(
            ctx,
            &mut nav,
            |ui, page| match page {
                "general" => {
                    stshell::grid_row(ui, "Ваше ім’я в коментарях та історії", |ui| {
                        let mut t = v.who.clone();
                        let r = stshell::input(ui, &mut t, "", ui.available_width());
                        v.who = t.chars().take(40).collect();
                        r.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::TextEdit, true, "Хто перекладає"));
                    });
                    stshell::grid_row(ui, "Мова інтерфейсу", |ui| {
                        ui.label("Українська");
                    });
                    stshell::hint(ui, "Інші мови додаються як розширення (мовні пакети).");
                    stshell::sub(ui, "Проєкт", true, |ui| {
                        stshell::hint(ui, "Назва, мови, перевірка, однакові рядки, глосарій і пам’ять, гілки, папка гри, GitHub і скидання налаштовуються окремо для кожного проєкту.");
                        stshell::acts(ui, |ui| {
                            if plain_button(ui, "Налаштування проєкту…").clicked() {
                                go = Some("project");
                            }
                        });
                    });
                }
                "look" => {
                    stshell::sub(ui, "Список рядків", false, |ui| {
                        stshell::check(ui, &mut view.0, "Щільний список");
                        stshell::hint(ui, "Невибрані рядки — по два тексти в 44 px; вибраний розгортається в повну картку.");
                        stshell::check(ui, &mut view.1, "Смугасті рядки");
                        stshell::hint(ui, "Кожен другий рядок списку трохи світліший: легше вести оком.");
                    });
                    stshell::sub(ui, "Таблиця", false, |ui| {
                        stshell::check(ui, &mut view.2, "Об’єднувати однакові рядки");
                        stshell::hint(ui, "Рядки з однаковим оригіналом показуються одним рядком із позначкою «×N».");
                        stshell::check(ui, &mut view.3, "Показувати ключі");
                        stshell::hint(ui, "Службова назва рядка (наприклад, [2].name) у окремій колонці.");
                        stshell::check(ui, &mut view.4, "Показувати кількість знаків");
                        stshell::hint(ui, "Довжина перекладу й оригіналу: відхилення підсвічується.");
                    });
                    stshell::sub(ui, "Вікно", true, |ui| {
                        let mut sys = !own_chrome;
                        if stshell::check(ui, &mut sys, "Системний заголовок вікна").changed() {
                            sysbar = true;
                        }
                        stshell::hint(ui, "Запасний варіант: якщо власного заголовка не видно або його кнопки не працюють. Застосовується одразу.");
                    });
                }
                "ext" => extensions_page(ui, &ext_rows, &ext_gloss, &ext_cmds, &mut ext),
                "update" => {
                    stshell::hint(ui, &format!("Версія збірки: {version}"));
                    if upd_ready {
                        // знайдена нова збірка: вона завантажується сама, тут же її й можна встановити
                        let line = if upd_downloaded { "Нова версія завантажена. Проєкт буде збережено, а застосунок перезапуститься вже оновленим. Якщо не оновитися зараз, вона встановиться, коли ви закриєте застосунок." } else if upd_busy { "Нова версія завантажується…" } else { "Є нова версія. Проєкт буде збережено, а застосунок перезапуститься вже оновленим." };
                        stshell::note(ui, "check", OK, line);
                        stshell::acts(ui, |ui| {
                            let label = if upd_downloaded { "Перезапустити й оновити" } else if upd_busy { "Оновлюю…" } else { "Оновити застосунок" };
                            if ui.add_enabled(!upd_busy || upd_downloaded, egui::Button::new(RichText::new(label).color(Color32::WHITE)).fill(accent_solid()).min_size(vec2(0.0, 28.0))).clicked() {
                                go = Some("update-install");
                            }
                            if ui.add_enabled(!upd_busy, egui::Button::new("Перевірити ще раз").min_size(vec2(0.0, 28.0))).clicked() {
                                go = Some("update");
                            }
                        });
                    } else {
                        stshell::acts(ui, |ui| {
                            if ui.add_enabled(!upd_busy, egui::Button::new(if upd_busy { "Перевіряю…" } else { "Перевірити оновлення зараз" }).min_size(vec2(0.0, 28.0))).clicked() {
                                go = Some("update");
                            }
                        });
                        stshell::hint(ui, "Застосунок сам перевіряє оновлення при запуску й раз на півгодини, а нову збірку завантажує у фоні.");
                    }
                    if !upd_status.is_empty() && !upd_ready {
                        stshell::hint(ui, &upd_status);
                    }
                }
                _ => {
                    stshell::warn_banner(ui, false, "Для адреси в інтернеті потрібен https", "Дані шифруються паролем на пристроях: сервер лише передає їх і забуває. Адреса в домашній мережі може бути й http.");
                    stshell::grid_row(ui, "Адреса сервера", |ui| {
                        let w = ui.available_width();
                        let r = stshell::input(ui, &mut relay.url, "https://sync.example.com", w);
                        r.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::TextEdit, true, "Адреса сервера"));
                    });
                    if let Some(p) = transly_platform::relay::url_problem(&relay.url).filter(|_| !relay.url.trim().is_empty()) {
                        ui.label(RichText::new(p).size(crate::theme::snap(12.5)).color(WARN));
                    }
                    stshell::grid_row(ui, "Пароль синхронізації (однаковий на всіх пристроях)", |ui| {
                        let w = ui.available_width();
                        let r = stshell::input_ex(ui, &mut relay.passphrase, "", w, true);
                        r.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::TextEdit, true, "Пароль синхронізації"));
                    });
                    stshell::grid_row(ui, "Автоматично", |ui| {
                        let name = |m: u32| match m {
                            0 => "Лише за кліком".to_string(),
                            m if m % 60 == 0 => format!("Що {} год", m / 60),
                            m => format!("Що {m} хв"),
                        };
                        egui::ComboBox::from_id_salt("relay-every").width(ui.available_width() - 8.0).selected_text(name(relay.every_min)).show_ui(ui, |ui| {
                            for m in [0u32, 30, 180, 360] {
                                ui.selectable_value(&mut relay.every_min, m, name(m));
                            }
                        });
                    });
                    stshell::acts(ui, |ui| {
                        let b = ui.add_enabled(relay.configured() && !syncing, egui::Button::new(RichText::new("Синхронізувати зараз").color(Color32::WHITE)).fill(accent_solid()).stroke(Stroke::NONE).min_size(vec2(0.0, 28.0)));
                        if b.clicked() {
                            go = Some("relay-sync");
                        }
                    });
                    let last = if relay_last > 0 { chrono::DateTime::from_timestamp_millis(relay_last).map_or(String::new(), |d| format!("Остання синхронізація: {}", d.with_timezone(&chrono::Local).format("%d.%m.%Y %H:%M"))) } else { "Ще не синхронізовано".to_string() };
                    stshell::hint(ui, &if syncing { "Синхронізація триває…".to_string() } else { last });
                    stshell::hint(ui, "Той самий пароль на кожному пристрої дає ту саму «кімнату». Пароль не передається, лише шифрує дані (щонайменше 8 символів). Адреса й пароль лишаються на цьому пристрої, у файл проєкту не потрапляють.");
                }
            },
            |ui| {
                if stshell::bar_button(ui, "Скасувати", false, true).clicked() {
                    cancel = true;
                }
                if stshell::bar_button(ui, "Застосувати", false, dirty).clicked() {
                    apply = true;
                }
                if stshell::bar_button(ui, "Зберегти", true, true).clicked() {
                    save = true;
                }
            },
        );
        self.nav_app = nav;
        (self.compact_rows, self.rows_zebra, self.st.group_same, self.show_keys, self.show_counts) = view;
        if sysbar {
            self.toggle_chrome(ctx);
        }
        self.apply_extensions(ext);
        // синхронізація зі своїм сервером не закриває вікно: налаштування записуються, і обмін починається
        if go == Some("relay-sync") {
            go = None;
            self.apply_relay(&relay);
            self.message = match self.st.start_relay_sync() {
                Ok(()) => "Синхронізація почалась…".into(),
                Err(e) => e,
            };
        }
        // кнопки сторінок, що відкривають окремі вікна: це вікно на цей час закривається (як `away` у вебі), зміни спершу застосовуються
        if let Some(g) = go {
            if dirty {
                self.apply_general(&v);
                self.apply_relay(&relay);
            }
            self.app_set = None;
            self.relay_draft = None;
            self.settings_go(g);
            return;
        }
        if save || apply {
            self.apply_general(&v);
            self.apply_relay(&relay);
            if apply {
                self.message = "Збережено".into();
            }
        }
        if save || cancel {
            self.app_set = None;
            self.relay_draft = None;
        } else if esc && (!dirty || esc_armed) {
            self.app_set = None;
            self.relay_draft = None;
            self.esc_at = None;
        } else {
            if esc {
                self.esc_at = Some(std::time::Instant::now());
            }
            self.app_set = Some(v);
            self.relay_draft = Some(relay);
        }
    }

    /// Те, що натиснули на сторінці «Розширення»: встановити, увімкнути чи вимкнути, видалити, додати терміни, виконати команду.
    fn apply_extensions(&mut self, o: ExtOut) {
        if let Some(p) = o.install {
            self.message = match self.st.host.install(&p) {
                Ok(id) => format!("Встановлено: {id}"),
                Err(e) => e,
            };
        }
        if let Some(id) = o.toggle {
            let on = !self.st.host.rows().iter().any(|r| r.id == id && r.enabled);
            self.st.host.set_enabled(&id, on);
        }
        if let Some(id) = o.remove {
            self.message = match self.st.host.remove(&id) {
                Ok(()) => "Плагін видалено".into(),
                Err(e) => e,
            };
        }
        if let Some((pid, gid)) = o.gloss {
            self.message = self.st.import_plugin_glossary(&pid, &gid);
        }
        if let Some(steps) = o.run {
            self.message = match self.st.run_replace(&steps, true) {
                Ok(0) => "Команда нічого не змінила".into(),
                Ok(n) => format!("Команда змінила рядків: {n}"),
                Err(e) => e,
            };
        }
    }

    /// Записує налаштування власного сервера (лежать окремо від проєкту, у теці даних програми).
    fn apply_relay(&mut self, cfg: &state::RelayCfg) {
        let mut cfg = cfg.clone();
        cfg.last = self.st.relay.last;
        if cfg != self.st.relay {
            self.st.relay = cfg;
            self.st.relay.save();
        }
    }

    /// Автообмін із реле: коли налаштовано період і він минув, обмін починається сам (без вікон і повідомлень, крім помилки).
    fn relay_auto(&mut self) {
        let r = &self.st.relay;
        if r.every_min == 0 || !r.configured() || !self.st.is_open() || self.st.syncing() {
            return;
        }
        if state::now_ms() - r.last >= i64::from(r.every_min) * 60_000 {
            if let Err(e) = self.st.start_relay_sync() {
                self.message = e;
                self.st.relay.every_min = 0;
            }
        }
    }

    /// Файл, де помічник залишає підсумок заміни застосунку.
    fn update_result_file() -> Option<std::path::PathBuf> {
        state::local_file("update-result.txt")
    }

    /// Тиха перевірка оновлень: при старті й далі кожні півгодини (не для локальної збірки). Знайдену збірку завантажує сама.
    fn update_auto(&mut self) {
        if transly_platform::selfupdate::build_id() == "dev" || self.upd.rx.is_some() {
            return;
        }
        if self.upd.last_check.is_none_or(|t| t.elapsed() >= UPDATE_EVERY) {
            self.upd.last_check = Some(std::time::Instant::now());
            self.upd.silent = true;
            self.update_check();
        }
    }

    /// Після запуску: що вийшло з заміною файлу, яку почала попередня версія.
    fn update_report(&mut self) {
        if cfg!(test) {
            return;
        }
        let Some(file) = Self::update_result_file() else { return };
        match transly_platform::selfupdate::take_update_result(&file) {
            Some(Ok(())) => {
                let id = transly_platform::selfupdate::build_id();
                self.message = if id == "dev" { "Застосунок оновлено".into() } else { format!("Застосунок оновлено до версії {}", id.chars().take(7).collect::<String>()) };
            }
            Some(Err(why)) => self.message = format!("Оновлення не встановилося: {why}. Працює попередня версія; спробуйте ще раз із меню «Файл»"),
            None => {}
        }
    }

    fn update_check(&mut self) {
        if self.upd.rx.is_some() {
            return;
        }
        self.upd.status = "Перевіряю…".into();
        let repo = self.upd.repo.clone();
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(UpdMsg::Checked(transly_platform::selfupdate::check_latest(&repo, "")));
        });
        self.upd.rx = Some(rx);
    }

    /// Нова збірка вже лежить на диску й чекає на перезапуск.
    fn update_downloaded(&self) -> bool {
        match (&self.upd.ready, self.upd.latest.as_ref()) {
            (Some((p, sha)), Some(l)) => p.is_file() && *sha == l.release.sha,
            _ => false,
        }
    }

    /// Завантаження нової збірки у фоні (саме після перевірки, без участі перекладача).
    fn update_fetch(&mut self) {
        let Some(l) = self.upd.latest.as_ref() else { return };
        let Some(asset) = l.asset.clone() else { return };
        if self.upd.rx.is_some() || self.update_downloaded() {
            return;
        }
        if let Err(e) = transly_platform::selfupdate::can_replace_exe() {
            self.upd.status = e.clone();
            if !self.upd.silent {
                self.message = e;
            }
            self.upd.want_install = false;
            return;
        }
        self.upd.status = "Завантажую оновлення…".into();
        let sha = l.release.sha.clone();
        let dir = std::env::temp_dir().join("transly-native-update");
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(UpdMsg::Downloaded(transly_platform::selfupdate::download_new(&asset, "", &dir).map(|p| (p, sha))));
        });
        self.upd.rx = Some(rx);
    }

    /// «Перезапустити й оновити» (чи «Оновити застосунок»): файл уже завантажено — встановлюємо одразу; ні — завантажуємо й тоді встановлюємо.
    fn update_download(&mut self) {
        if self.update_downloaded() {
            self.update_install_now = true;
            return;
        }
        self.upd.want_install = true;
        self.message = "Завантажую оновлення: щойно воно буде готове, застосунок перезапуститься сам".into();
        self.update_fetch();
    }

    /// Зберігає проєкт, віддає заміну файлу помічникові й закриває застосунок (помічник запустить його знову).
    fn update_install(&mut self, ctx: &egui::Context) {
        let Some((path, _)) = self.upd.ready.clone() else { return };
        self.flush_draft();
        // проєкт, який не вдалося зберегти, не губимо: оновлення чекає
        if let Err(e) = if self.st.is_open() { self.st.save_project() } else { Ok(String::new()) } {
            self.message = format!("Оновлення не почато: проєкт не вдалося зберегти ({e})");
            self.upd.want_install = false;
            return;
        }
        let result = Self::update_result_file();
        // у тестах файл, що працює, ніколи не підмінюється (на Windows помічник справді запустився б)
        let spawned = if cfg!(test) { Err("Автоматичне оновлення працює лише у Windows (у тестах заміну файлу не запускаємо)".to_string()) } else { transly_platform::selfupdate::spawn_replace(&path, true, result.as_deref()) };
        match spawned {
            Ok(()) => {
                self.upd.installing = true;
                self.upd.status = "Застосунок перезапускається з новою версією…".into();
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            Err(e) => {
                self.upd.status = e.clone();
                self.message = e;
                self.upd.want_install = false;
            }
        }
    }

    /// Забирає відповіді потоків оновлення.
    fn update_poll(&mut self, ctx: &egui::Context) {
        if std::mem::take(&mut self.update_install_now) {
            self.update_install(ctx);
        }
        let Some(msg) = self.upd.rx.as_ref().and_then(|r| r.try_recv().ok()) else { return };
        self.upd.rx = None;
        match msg {
            UpdMsg::Checked(Err(e)) => {
                self.upd.status = e.clone();
                if !self.upd.silent {
                    self.message = e;
                }
            }
            UpdMsg::Checked(Ok(l)) => {
                let newer = l.newer && l.asset.is_some();
                self.upd.status = if newer { "Є нова версія.".into() } else if l.newer { "Нова версія є, але без файлу для завантаження.".into() } else { "У вас остання версія.".into() };
                if !self.upd.silent {
                    self.message = self.upd.status.clone();
                }
                self.upd.latest = Some(l);
                if newer {
                    // нова збірка завантажується сама: перекладач нічого не чекає, коли вирішить оновитися
                    self.update_fetch();
                }
            }
            UpdMsg::Downloaded(Err(e)) => {
                self.upd.status = e.clone();
                self.upd.want_install = false;
                if !self.upd.silent {
                    self.message = format!("Не вдалося завантажити оновлення: {e}");
                }
            }
            UpdMsg::Downloaded(Ok((path, sha))) => {
                self.upd.ready = Some((path, sha.clone()));
                self.upd.status = "Нова версія завантажена".into();
                if self.upd.want_install {
                    self.upd.want_install = false;
                    self.update_install(ctx);
                } else if self.upd.told.as_deref() != Some(sha.as_str()) {
                    self.upd.told = Some(sha);
                    self.message = "Нова версія завантажена. Щоб оновитися, виберіть у меню «Файл» пункт «Перезапустити й оновити» (або просто закрийте застосунок: вона встановиться сама)".into();
                }
            }
        }
        self.upd.silent = false;
    }

    /// При закритті застосунку завантажена нова версія встановлюється тихо (без перезапуску), якщо перекладач не оновився сам.
    fn update_on_exit(&mut self) {
        if cfg!(test) || self.upd.installing || !self.update_downloaded() {
            return;
        }
        if let Some((path, _)) = self.upd.ready.clone() {
            let _ = transly_platform::selfupdate::spawn_replace(&path, false, Self::update_result_file().as_deref());
        }
    }

    /// Фонова частина оновлень: відповіді перевірки й завантаження, перевірка при старті й раз на півгодини. Окремого вікна «Оновлення» немає:
    /// про нову збірку каже крапка біля меню, а перезапуск — пункт «Перезапустити й оновити» у меню «Файл» (і сторінка «Оновлення» в налаштуваннях).
    fn update_window(&mut self, ctx: &egui::Context) {
        self.update_poll(ctx);
        if !std::mem::replace(&mut self.upd.reported, true) {
            self.update_report();
        }
        self.update_auto();
        if self.upd.rx.is_some() {
            ctx.request_repaint_after(std::time::Duration::from_millis(300));
        } else if transly_platform::selfupdate::build_id() != "dev" {
            ctx.request_repaint_after(std::time::Duration::from_secs(60));
        }
    }

    /// Вікно «Прийняти підказки»: усі підказки файлу (повтори, пам'ять, переклад зі слів) з відсотком довіри; повзунок задає, від скількох відсотків приймати.
    fn hints_window(&mut self, ctx: &egui::Context) {
        if !self.hints_open {
            return;
        }
        let Some(f) = self.st.file else {
            self.hints_open = false;
            return;
        };
        // скан кількох рядків за кадр: великий файл не підвішує вікно
        let done = self.st.hint_scan_step(f, 60);
        if !done {
            ctx.request_repaint();
        }
        let rows = self.st.hint_rows(f);
        let (seen, total, _) = self.st.hint_scan_progress(f);
        let here = self.st.file_names()[f].clone();
        let mut open = true;
        let (mut accept, mut close) = (false, false);
        let mut min = self.hint_min;
        let n = rows.iter().filter(|(_, g)| g.trust() >= min).count();
        dlg("Прийняти підказки").open(&mut open).collapsible(false).resizable(false).default_width(480.0).show(ctx, |ui| {
            stshell::hint(ui, "Для порожніх рядків застосунок пропонує переклад із повторів, пам'яті й знайомих слів. Оберіть, від скількох відсотків довіри приймати; усе стане чернетками, це можна скасувати.");
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.label("Від");
                ui.spacing_mut().slider_width = 280.0;
                let r = ui.add(egui::Slider::new(&mut min, 60..=100).suffix("%").trailing_fill(true));
                r.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Slider, true, "Мінімальна довіра, відсотки"));
            });
            // смуга: скільки з підказок пройде поріг
            let (bar, _) = ui.allocate_exact_size(vec2(ui.available_width(), 8.0), Sense::hover());
            ui.painter().rect_filled(bar, CornerRadius::same(4), TRACK);
            if !rows.is_empty() {
                let w = bar.width() * n as f32 / rows.len() as f32;
                ui.painter().rect_filled(Rect::from_min_size(bar.min, vec2(w, 8.0)), CornerRadius::same(4), accent_solid());
            }
            ui.add_space(4.0);
            if rows.is_empty() {
                if done {
                    stshell::dlg_empty(ui, "pencil", "Підказок немає", "Для порожніх рядків цього файлу не знайшлося повторів, збігів у пам'яті чи знайомих слів.");
                } else {
                    stshell::hint(ui, &format!("Шукаю підказки… {seen} з {total} рядків"));
                }
            } else {
                egui::ScrollArea::vertical().max_height(260.0).auto_shrink([false, true]).show(ui, |ui| {
                    for (r, g) in rows.iter().take(200) {
                        let on = g.trust() >= min;
                        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 28.0), Sense::hover());
                        let ink = if on { TEXT } else { DIM };
                        let c = pos2(rect.left() + 9.0, rect.center().y);
                        ui.painter().rect_filled(Rect::from_center_size(c, vec2(14.0, 14.0)), CornerRadius::same(R1), if on { accent_solid() } else { Color32::TRANSPARENT });
                        ui.painter().rect_stroke(Rect::from_center_size(c, vec2(14.0, 14.0)), CornerRadius::same(R1), Stroke::new(1.0_f32, if on { accent_solid() } else { EDGE }), StrokeKind::Inside);
                        if on {
                            icons::paint(ui, Rect::from_center_size(c, vec2(10.0, 10.0)), "check", Color32::WHITE);
                        }
                        let chip = crate::layout::trust_chip(ui, pos2(rect.right() - 6.0, rect.center().y), g.trust(), on);
                        let src_g = ui.painter().layout_no_wrap(g.source_label(&here), ip(11.0), DIM);
                        let sx = chip.left() - 8.0 - src_g.size().x;
                        ui.painter().galley(pos2(sx, rect.center().y - src_g.size().y / 2.0), src_g, DIM);
                        let source = self.st.source_of(f, *r).replace('\n', " / ");
                        let line = format!("{source}  →  {}", g.text.replace('\n', " / "));
                        let clip = Rect::from_min_max(pos2(rect.left() + 24.0, rect.top()), pos2(sx - 8.0, rect.bottom()));
                        let line = fit_font(ui, &line, clip.width(), ip(12.5));
                        ui.painter().clip_in(clip).text(pos2(clip.left(), rect.center().y), Align2::LEFT_CENTER, line, ip(12.5), ink);
                    }
                });
                if rows.len() > 200 {
                    stshell::hint(ui, &format!("Показано 200 із {}: решта приймається за тим самим порогом.", rows.len()));
                }
            }
            dlg_footer(ui, |ui| {
                let label = if done { format!("Прийняти {n}") } else { format!("Прийняти {n} (скан триває)") };
                if ui.add_enabled(n > 0, egui::Button::new(RichText::new(label).color(Color32::WHITE)).fill(accent_solid()).min_size(vec2(0.0, 28.0))).clicked() {
                    accept = true;
                }
                if plain_button(ui, "Закрити").clicked() {
                    close = true;
                }
                ui.label(RichText::new(if done { format!("Буде прийнято {n} з {}", rows.len()) } else { format!("Знайдено {}, шукаю далі", rows.len()) }).size(crate::theme::snap(12.5)).color(MUTE));
            });
        });
        self.hint_min = min;
        if accept {
            let n = self.st.accept_hints(f, min);
            self.message = format!("Прийнято підказок: {n} (чернетки)");
            self.draft_for = None;
            self.hints_open = false;
        } else if close || !open {
            self.hints_open = false;
        }
    }

    fn build_window(&mut self, ctx: &egui::Context) {
        let Some(mut c) = self.build_win else { return };
        let mut open = true;
        let (mut go, mut close) = (false, false);
        let preview = self.st.build_preview_bg(&c);
        if preview.is_none() {
            // підрахунок іде у фоновому потоці: вікно не зупиняється, а за мить перемальовується з числами
            ctx.request_repaint_after(std::time::Duration::from_millis(60));
        }
        dlg("Збірка в гру").open(&mut open).collapsible(false).resizable(false).default_width(420.0).show(ctx, |ui| {
            match &preview {
                None => {
                    stshell::hint(ui, "Рахую, що потрапить у гру…");
                }
                Some(Ok((inc, skip, blocked))) => {
                    let mut tiles = vec![(inc.to_string(), "потрапить у гру", accent_text()), (skip.to_string(), "лишиться мовою оригіналу", MUTE)];
                    if *blocked > 0 {
                        tiles.push((blocked.to_string(), "з них через помилки QA", WARN));
                    }
                    stshell::stat_tiles(ui, &tiles);
                }
                Some(Err(e)) => {
                    stshell::note(ui, "warn", BAD, e);
                }
            }
            ui.add_space(4.0);
            stshell::field_label(ui, "ЩО ВКЛЮЧИТИ");
            stshell::check(ui, &mut c.only_approved, "Лише вичитані рядки");
            ui.add_enabled_ui(!c.only_approved, |ui| {
                stshell::check(ui, &mut c.include_drafts, "Додати чернетки");
                stshell::hint(ui, "Так перевіряють переклад у грі до вичитки.");
            });
            stshell::check(ui, &mut c.block_errors, "Рядки з помилкою QA лишати мовою оригіналу");
            ui.add_space(2.0);
            stshell::note(ui, "restore", INFO, "Файли гри не змінюються безповоротно: копії оригіналів лежать поруч, їх можна повернути.");
            dlg_footer(ui, |ui| {
                if primary_button(ui, "Зібрати").clicked() {
                    go = true;
                }
                if plain_button(ui, "Закрити").clicked() {
                    close = true;
                }
            });
        });
        if go {
            self.flush_draft();
            self.message = self.st.start_build(c, state::AfterBuild::Nothing).unwrap_or_else(|e| e);
            self.build_win = None;
        } else if close || !open {
            self.build_win = None;
        } else {
            self.build_win = Some(c);
        }
    }

    fn import_window(&mut self, ctx: &egui::Context) {
        let Some((mut kind, mut text)) = self.import_win.take() else { return };
        let mut open = true;
        let (mut go, mut close) = (false, false);
        dlg("Імпорт").open(&mut open).collapsible(false).default_width(520.0).show(ctx, |ui| {
            ui.horizontal(|ui| {
                stshell::chip_val(ui, &mut kind, 0, "Пам’ять перекладів");
                stshell::chip_val(ui, &mut kind, 1, "Глосарій із таблиці");
            });
            ui.add_space(2.0);
            stshell::note(ui, "info", INFO, if kind == 0 { "Рядки «оригінал, табуляція, переклад». Пари потраплять у підказки вкладки «Пам’ять»." } else { "CSV, TSV чи HTML-таблиця (підходить експорт Google Sheets): колонка «Оригінал» і «Переклад» (можна кілька), «Опис», «Розділ»." });
            ui.horizontal(|ui| {
                if plain_button(ui, "Завантажити з файлу…").clicked() {
                    if let Some(p) = rfd::FileDialog::new().add_filter("Текст і таблиці", &["txt", "tsv", "csv", "html", "htm"]).pick_file() {
                        text = std::fs::read_to_string(p).unwrap_or_default();
                    }
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let n = text.lines().filter(|l| !l.trim().is_empty()).count();
                    ui.label(RichText::new(if n == 0 { "Поки порожньо".to_string() } else { format!("Рядків у тексті: {n}") }).size(crate::theme::snap(12.5)).color(MUTE));
                });
            });
            stshell::textarea_hint(ui, &mut text, 10, if kind == 0 { "Вставте сюди пари «оригінал ⇥ переклад» або завантажте файл" } else { "Вставте сюди таблицю або завантажте файл" });
            dlg_footer(ui, |ui| {
                if ui.add_enabled(!text.trim().is_empty(), egui::Button::new(RichText::new("Імпортувати").color(Color32::WHITE)).fill(accent_solid()).min_size(vec2(0.0, 28.0))).clicked() {
                    go = true;
                }
                if plain_button(ui, "Закрити").clicked() {
                    close = true;
                }
            });
        });
        if go {
            self.message = if kind == 0 { self.st.import_memory(&text) } else { self.st.import_terms_table(&text) };
            text.clear();
        }
        if !close && open {
            self.import_win = Some((kind, text));
        }
    }

    fn groups_window(&mut self, ctx: &egui::Context) {
        let Some(mut name) = self.groups_win.take() else { return };
        let mut open = true;
        let cur = self.st.file.zip(self.st.row);
        let mut act: Option<(String, u8)> = None; // 0 рядок, 1 сцена, 2 файл, 3 показати, 4 видалити
        let mut create = false;
        let mut auto: Option<bool> = None;
        dlg("Добірки рядків").open(&mut open).collapsible(false).default_width(560.0).show(ctx, |ui| {
            ui.label(RichText::new("Група — набір рядків, який зручно перекладати разом (персонаж, квест, мапа). Додайте вибраний рядок, його сцену чи файл.").size(crate::theme::snap(11.0)).color(MUTE));
            ui.add_space(6.0);
            for g in self.st.groups_view() {
                egui::Frame::new().fill(PANEL2).corner_radius(CornerRadius::same(R2)).inner_margin(egui::Margin::symmetric(10, 7)).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        let (d, _) = ui.allocate_exact_size(vec2(12.0, 14.0), Sense::hover());
                        let col = u32::from_str_radix(g.color.trim_start_matches('#'), 16).map_or(accent(), |c| Color32::from_rgb((c >> 16) as u8, (c >> 8) as u8, c as u8));
                        ui.painter().circle_filled(d.center(), 5.0, col);
                        ui.label(RichText::new(&g.name).color(TEXT));
                        ui.label(RichText::new(format!("{} з {} перекладено", g.translated, g.rows)).size(crate::theme::snap(11.0)).color(MUTE));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if plain_button(ui, "Видалити").clicked() {
                                act = Some((g.id.clone(), 4));
                            }
                            if plain_button(ui, "Показати").clicked() {
                                act = Some((g.id.clone(), 3));
                            }
                        });
                    });
                    if cur.is_some() {
                        ui.horizontal(|ui| {
                            for (label, k) in [("+ рядок", 0u8), ("+ сцена", 1), ("+ файл", 2)] {
                                if plain_button(ui, label).clicked() {
                                    act = Some((g.id.clone(), k));
                                }
                            }
                        });
                    }
                });
                ui.add_space(4.0);
            }
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                stshell::input(ui, &mut name, "Назва нової групи", 220.0);
                if ui.add_enabled(!name.trim().is_empty(), egui::Button::new(RichText::new("Створити").color(Color32::WHITE)).fill(accent_solid()).min_size(vec2(0.0, 28.0))).clicked() {
                    create = true;
                }
            });
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if plain_button(ui, "Групи за мовцями").clicked() {
                    auto = Some(true);
                }
                if plain_button(ui, "Групи за сценами").clicked() {
                    auto = Some(false);
                }
            });
        });
        if let Some((id, k)) = act {
            match (k, cur) {
                (3, _) => self.st.group_filter = Some(id),
                (4, _) => self.st.delete_group(&id),
                (k, Some((f, r))) => {
                    let n = self.st.place_in_group(f, r, k, Some(&id));
                    self.message = format!("У групу додано рядків: {n}");
                }
                _ => {}
            }
        }
        if create {
            self.message = self.st.create_group(&name);
            name.clear();
        }
        if let Some(by_speaker) = auto {
            self.message = format!("Створено груп: {}", self.st.auto_groups(by_speaker));
        }
        if open {
            self.groups_win = Some(name);
        }
    }

    fn branches_window(&mut self, ctx: &egui::Context) {
        let Some(mut name) = self.br_win.take() else { return };
        let mut open = true;
        let mut act: Option<(String, u8)> = None; // 0 перемкнути, 1 злити, 2 видалити
        let mut create = false;
        dlg("Гілки перекладу").open(&mut open).collapsible(false).default_width(480.0).show(ctx, |ui| {
            ui.label(RichText::new("Гілка — окрема версія перекладу (наприклад, інший стиль). Злиття бере нові й змінені рядки, конфлікти лишає як є; його можна скасувати.").size(crate::theme::snap(11.0)).color(MUTE));
            ui.add_space(6.0);
            for (n, rows, cur) in self.st.branches_view() {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(if cur { format!("{n}  (поточна)") } else { n.clone() }).color(TEXT));
                    ui.label(RichText::new(format!("рядків: {rows}")).size(crate::theme::snap(11.0)).color(MUTE));
                    if !cur {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if plain_button(ui, "Видалити").clicked() {
                                act = Some((n.clone(), 2));
                            }
                            if plain_button(ui, "Злити сюди").clicked() {
                                act = Some((n.clone(), 1));
                            }
                            if plain_button(ui, "Назва").clicked() {
                                act = Some((n.clone(), 3));
                            }
                            if plain_button(ui, "Перемкнутись").clicked() {
                                act = Some((n.clone(), 0));
                            }
                        });
                    }
                });
            }
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                stshell::input(ui, &mut name, "Назва нової гілки", 220.0);
                if ui.add_enabled(!name.trim().is_empty(), egui::Button::new(RichText::new("Створити з поточної").color(Color32::WHITE)).fill(accent_solid()).min_size(vec2(0.0, 28.0))).clicked() {
                    create = true;
                }
            });
        });
        if let Some((n, k)) = act {
            self.branch_action(n, k);
        }
        if create {
            self.message = self.st.create_branch(&name).map(|_| format!("Гілка «{}»", name.trim())).unwrap_or_else(|e| e);
            name.clear();
        }
        if open {
            self.br_win = Some(name);
        }
    }

    /// Дія над гілкою зі списку: 0 — перемкнутись, 1 — злити сюди, 2 — видалити, 3 — перейменувати.
    fn branch_action(&mut self, n: String, k: u8) {
        self.message = match k {
            0 => self.st.switch_branch(&n).map(|_| format!("Гілка «{n}»")).unwrap_or_else(|e| e),
            1 => match self.st.branch_diff(&n) {
                Ok(rows) if rows.iter().any(|r| r.kind == transly_core::branches::DiffKind::Conflict && !r.locked) => {
                    self.merge_win = Some((n.clone(), rows, Default::default()));
                    String::new()
                }
                Ok(_) => self.st.merge_branch(&n).unwrap_or_else(|e| e),
                Err(e) => e,
            },
            3 => {
                self.rename_win = Some((n.clone(), n.clone()));
                String::new()
            }
            _ => self.st.delete_branch(&n).map(|_| format!("Гілку «{n}» видалено")).unwrap_or_else(|e| e),
        };
    }

    fn merge_window(&mut self, ctx: &egui::Context) {
        use transly_core::branches::{row_id, Decision, DiffKind};
        let Some((src, rows, mut dec)) = self.merge_win.take() else { return };
        let mut open = true;
        let (mut go, mut close) = (false, false);
        dlg(format!("Злиття гілки «{src}»")).open(&mut open).collapsible(false).default_width(680.0).default_height(460.0).show(ctx, |ui| {
            ui.label(RichText::new("Нові й змінені рядки беруться. У конфліктах змінили обидві гілки: оберіть, чий переклад лишити (без вибору лишається ваш).").size(crate::theme::snap(11.0)).color(MUTE));
            egui::ScrollArea::vertical().max_height(340.0).show(ui, |ui| {
                for r in rows.iter().filter(|r| r.kind == DiffKind::Conflict && !r.locked) {
                    let id = row_id(&r.file, &r.key);
                    let mine = r.mine.as_ref().map_or("", |e| e.target.as_str()).to_string();
                    egui::Frame::new().fill(PANEL2).corner_radius(CornerRadius::same(R2)).inner_margin(egui::Margin::symmetric(10, 6)).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.label(RichText::new(format!("{} · {}", r.file, r.key)).monospace().size(crate::theme::snap(11.0)).color(MUTE));
                        let cur = dec.get(&id).cloned();
                        if ui.radio(matches!(cur, None | Some(Decision::Mine)), format!("Мій: {mine}")).clicked() {
                            dec.insert(id.clone(), Decision::Mine);
                        }
                        if ui.radio(matches!(cur, Some(Decision::Theirs)), format!("Їхній: {}", r.theirs.target)).clicked() {
                            dec.insert(id.clone(), Decision::Theirs);
                        }
                    });
                    ui.add_space(3.0);
                }
            });
            dlg_footer(ui, |ui| {
                if primary_button(ui, "Злити").clicked() {
                    go = true;
                }
                if plain_button(ui, "Скасувати").clicked() {
                    close = true;
                }
            });
        });
        if go {
            let d = dec.clone();
            self.message = self.st.merge_branch_with(&src, &move |id| d.get(id).cloned()).unwrap_or_else(|e| e);
            close = true;
        }
        if !close && open {
            self.merge_win = Some((src, rows, dec));
        }
    }

    fn rename_window(&mut self, ctx: &egui::Context) {
        let Some((from, mut to)) = self.rename_win.take() else { return };
        let mut open = true;
        let (mut go, mut close) = (false, false);
        dlg("Назва гілки").open(&mut open).collapsible(false).resizable(false).show(ctx, |ui| {
            stshell::input(ui, &mut to, "", 260.0);
            dlg_footer(ui, |ui| {
                if primary_button(ui, "Перейменувати").clicked() {
                    go = true;
                }
                if plain_button(ui, "Скасувати").clicked() {
                    close = true;
                }
            });
        });
        if go {
            self.message = self.st.rename_branch(&from, &to).map(|_| format!("Гілка «{}»", to.trim())).unwrap_or_else(|e| e);
            close = true;
        }
        if !close && open {
            self.rename_win = Some((from, to));
        }
    }

    fn open_term_sync(&mut self) {
        let Some(change) = self.st.last_term_change.clone() else { return };
        let sync = self.st.term_sync(&change);
        if sync.total == 0 {
            self.message = format!("Рядків зі старою формою «{}» не знайдено", change.old.join("», «"));
            return;
        }
        self.tsync_win = Some((change, sync.proposals.into_iter().map(|p| { let (t, c) = (p.tick, vec![-1i64; p.spans.len()]); (p, t, c) }).collect()));
    }

    fn term_sync_window(&mut self, ctx: &egui::Context) {
        let Some((change, mut rows)) = self.tsync_win.take() else { return };
        let mut open = true;
        let (mut go, mut close) = (false, false);
        dlg(format!("Застосувати зміни глосарія: {} → {}", change.old.join(", "), change.next)).open(&mut open).collapsible(false).default_width(720.0).default_height(480.0).show(ctx, |ui| {
            ui.label(RichText::new("Рядки зі старою формою терміна. Позначені лише впевнені заміни, де в оригіналі є цей термін; решту перевірте самі. Статус рядків не змінюється, дію можна скасувати.").size(crate::theme::snap(11.0)).color(MUTE));
            let n = rows.iter().filter(|r| r.1).count();
            ui.horizontal(|ui| {
                ui.label(RichText::new(format!("Знайдено {}, вибрано {n}", rows.len())).size(crate::theme::snap(11.0)).color(MUTE));
                if plain_button(ui, "Позначити лише впевнені").clicked() {
                    for r in rows.iter_mut() {
                        r.1 = r.0.tick;
                    }
                }
            });
            egui::ScrollArea::vertical().max_height(340.0).show(ui, |ui| {
                for (p, on, choice) in rows.iter_mut() {
                    egui::Frame::new().fill(PANEL2).corner_radius(CornerRadius::same(R2)).inner_margin(egui::Margin::symmetric(10, 6)).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        stshell::check(ui, on, &format!("{} · {}", p.file, if p.conf.level == "high" { "впевнено" } else { "перевірте" }));
                        ui.label(RichText::new(&p.before).color(MUTE));
                        ui.label(RichText::new(transly_core::termsync::apply_spans(&p.before, &p.spans, choice)).color(TEXT));
                        for (si, sp) in p.spans.iter().enumerate() {
                            if sp.alts.is_empty() {
                                continue;
                            }
                            let cur = choice[si];
                            let shown = if cur < 0 { sp.text.clone() } else { sp.alts.get(cur as usize).map_or(sp.text.clone(), |a| a.text.clone()) };
                            egui::ComboBox::from_id_salt(format!("alt-{}-{}-{si}", p.file, p.key)).selected_text(format!("інша форма: {shown}")).show_ui(ui, |ui| {
                                if ui.selectable_label(cur < 0, &sp.text).clicked() {
                                    choice[si] = -1;
                                }
                                for (ai, a) in sp.alts.iter().enumerate() {
                                    if ui.selectable_label(cur == ai as i64, &a.text).clicked() {
                                        choice[si] = ai as i64;
                                    }
                                }
                            });
                        }
                    });
                    ui.add_space(3.0);
                }
            });
            dlg_footer(ui, |ui| {
                if ui.add_enabled(n > 0, egui::Button::new(RichText::new("Оновити вибрані").color(Color32::WHITE)).fill(accent_solid()).min_size(vec2(0.0, 28.0))).clicked() {
                    go = true;
                }
                if plain_button(ui, "Закрити").clicked() {
                    close = true;
                }
            });
        });
        if go {
            let picks: Vec<_> = rows.iter().filter(|r| r.1).map(|r| (r.0.clone(), r.2.clone())).collect();
            self.message = format!("Оновлено рядків: {}", self.st.apply_term_sync(&picks));
            close = true;
        }
        if !close && open {
            self.tsync_win = Some((change, rows));
        }
    }

    fn activity_window(&mut self, ctx: &egui::Context) {
        if !self.activity_win {
            return;
        }
        let mut open = true;
        let mut undo: Option<String> = None;
        dlg("Історія масових дій").open(&mut open).collapsible(false).default_width(640.0).default_height(460.0).show(ctx, |ui| {
            ui.label(RichText::new("Масові дії (надсилання, вичитка, автозаповнення, заміни, злиття) можна скасувати, поки рядки не змінено, і потім повторити.").size(crate::theme::snap(11.0)).color(MUTE));
            ui.add_space(6.0);
            let items = self.st.activity();
            if items.is_empty() {
                stshell::dlg_empty(ui, "history", "Масових дій ще не було", "Надсилання, вичитка, заміни й автозаповнення зʼявляться тут, і їх можна буде скасувати.");
            }
            egui::ScrollArea::vertical().show(ui, |ui| {
                for a in items {
                    egui::Frame::new().fill(PANEL2).corner_radius(CornerRadius::same(R2)).inner_margin(egui::Margin::symmetric(10, 7)).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(&a.title).color(TEXT));
                            ui.label(RichText::new(&a.when).size(crate::theme::snap(11.0)).color(MUTE));
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if plain_button(ui, a.label).clicked() {
                                    undo = Some(a.id.clone());
                                }
                            });
                        });
                        for (src, tgt) in &a.sample {
                            ui.label(RichText::new(format!("{}  →  {}", src.replace('\n', " / "), tgt.replace('\n', " / "))).size(crate::theme::snap(11.0)).color(MUTE));
                        }
                        if a.more > 0 {
                            ui.label(RichText::new(format!("…і ще {} змінено після цього", a.more)).size(crate::theme::snap(11.0)).color(MUTE));
                        }
                    });
                    ui.add_space(4.0);
                }
            });
        });
        if let Some(id) = undo {
            self.message = self.st.undo_batch(&id);
        }
        self.activity_win = open;
    }

    fn keys_window(&mut self, ctx: &egui::Context) {
        if !self.keys_win {
            return;
        }
        let mut open = true;
        dlg("Гарячі клавіші").open(&mut open).collapsible(false).resizable(false).show(ctx, |ui| {
            egui::Grid::new("keys").num_columns(2).spacing([24.0, 6.0]).show(ui, |ui| {
                for (k, what) in [("Ctrl+Enter", "надіслати рядок і перейти до наступного"), ("Ctrl+S", "зберегти проєкт"), ("F1 / F2 / F3", "режими «Таблиця» / «Редагування» / «Сцена»"), ("F4", "екран «Глосарій»"), ("↑ / ↓", "попередній / наступний рядок (поки не набираєте текст)"), ("PageUp / PageDown", "на екран рядків угору / вниз"), ("Home / End", "перший / останній рядок файлу"), ("Shift+↑ / ↓", "виділити кілька рядків підряд"), ("Ctrl+A", "виділити всі видимі рядки таблиці"), ("Esc", "зняти виділення рядків"), ("Ctrl+F", "пошук у вікні, де ви працюєте"), ("/", "пошук і фільтри таблиці")] {
                    ui.label(RichText::new(k).monospace().color(TEXT));
                    ui.label(RichText::new(what).color(MUTE));
                    ui.end_row();
                }
            });
        });
        self.keys_win = open;
    }
}

/// Єдині значки рядка: кожен стан має свою форму, колір і символ. Коло — етапи роботи (без перекладу — порожнє, чернетка — три крапки,
/// надіслано — дискета, вичитано — галочка); трикутник із «!» — помилка (гра покаже неправильно); ромб із «i» — порада.
/// Проблема перемагає статус: у рядку завжди один значок (`mark`: `Some(true)` помилка, `Some(false)` порада).
fn paint_state(ui: &egui::Ui, c: egui::Pos2, s: RowStatus, mark: Option<bool>) {
    let p = ui.painter();
    let ink = Stroke::new(1.5_f32, BG);
    if let Some(bad) = mark {
        if bad {
            let tri = vec![pos2(c.x, c.y - 6.6), pos2(c.x + 6.8, c.y + 5.2), pos2(c.x - 6.8, c.y + 5.2)];
            p.add(egui::Shape::convex_polygon(tri, BAD, Stroke::new(1.2_f32, BAD)));
            p.line_segment([pos2(c.x, c.y - 2.0), pos2(c.x, c.y + 1.4)], ink);
            p.circle_filled(pos2(c.x, c.y + 3.3), 0.9, BG);
        } else {
            let dia = vec![pos2(c.x, c.y - 7.0), pos2(c.x + 7.0, c.y), pos2(c.x, c.y + 7.0), pos2(c.x - 7.0, c.y)];
            p.add(egui::Shape::convex_polygon(dia, theme::ADVICE, Stroke::new(1.2_f32, theme::ADVICE)));
            p.circle_filled(pos2(c.x, c.y - 2.6), 0.95, BG);
            p.line_segment([pos2(c.x, c.y - 0.6), pos2(c.x, c.y + 2.8)], ink);
        }
        return;
    }
    match s {
        RowStatus::Approved => {
            p.circle_filled(c, 6.5, OK);
            p.line_segment([pos2(c.x - 3.0, c.y), pos2(c.x - 1.0, c.y + 2.5)], Stroke::new(1.7_f32, BG));
            p.line_segment([pos2(c.x - 1.0, c.y + 2.5), pos2(c.x + 3.0, c.y - 2.5)], Stroke::new(1.7_f32, BG));
        }
        RowStatus::Sent => {
            // дискета: той самий значок, що на кнопці «Надіслати»
            p.circle_filled(c, 6.5, INFO);
            let body = Rect::from_center_size(c + vec2(0.0, 0.3), vec2(6.4, 6.4));
            p.rect_stroke(body, CornerRadius::same(1), Stroke::new(1.2_f32, BG), StrokeKind::Inside);
            p.rect_filled(Rect::from_min_size(pos2(c.x - 1.8, body.top()), vec2(3.6, 2.0)), CornerRadius::ZERO, BG);
            p.circle_filled(pos2(c.x, c.y + 2.0), 0.9, BG);
        }
        RowStatus::Draft => {
            p.circle_filled(c, 6.5, WARN);
            for dx in [-2.8_f32, 0.0, 2.8] {
                p.circle_filled(pos2(c.x + dx, c.y), 0.95, BG);
            }
        }
        RowStatus::Untranslated => {
            p.circle_stroke(c, 5.2, Stroke::new(1.3_f32, DIM));
        }
    }
}

/// Значок копії: бірюзовий закруглений квадрат із двома аркушами (пов'язана) чи сірий із розірваним зв'язком (відв'язана).
fn paint_copy_icon(ui: &egui::Ui, c: egui::Pos2, linked: bool) {
    let p = ui.painter();
    let col = if linked { theme::COPY } else { DIM };
    let r = Rect::from_center_size(c, vec2(14.0, 14.0));
    p.rect_filled(r, CornerRadius::same(4), col);
    let ink = Stroke::new(1.3_f32, BG);
    if linked {
        p.rect_stroke(Rect::from_center_size(c + vec2(-1.2, 1.2), vec2(5.2, 5.2)), CornerRadius::same(1), ink, StrokeKind::Inside);
        p.line_segment([pos2(c.x - 1.0, c.y - 2.7), pos2(c.x + 1.6, c.y - 2.7)], ink);
        p.line_segment([pos2(c.x + 1.6, c.y - 2.7), pos2(c.x + 1.6, c.y + 1.2)], ink);
    } else {
        p.line_segment([pos2(c.x - 2.8, c.y + 2.8), pos2(c.x + 2.8, c.y - 2.8)], ink);
        p.line_segment([pos2(c.x - 3.6, c.y - 0.6), pos2(c.x - 1.0, c.y - 3.2)], Stroke::new(1.3_f32, BG));
        p.line_segment([pos2(c.x + 1.0, c.y + 3.2), pos2(c.x + 3.6, c.y + 0.6)], Stroke::new(1.3_f32, BG));
    }
}

/// Ключ коротко: без шляху до сторінки події (`events[3].pages[0].list[12]` → `list[12]`).
fn short_key(key: &str) -> String {
    match key.rfind("].pages[") {
        Some(i) => key[i + 2..].split_once("].").map_or(key.to_string(), |(_, rest)| rest.to_string()),
        None => key.to_string(),
    }
}

#[cfg(test)]
mod ui_tests {
    use super::*;
    use egui_kittest::kittest::Queryable;
    use egui_kittest::Harness;

    /// Подвійний клік мишею в точці (два натиски поспіль у сусідніх кадрах).
    fn double_click_at(h: &mut egui_kittest::Harness<'_, App>, p: egui::Pos2) {
        h.input_mut().events.push(egui::Event::PointerMoved(p));
        h.run_steps(2);
        for _ in 0..2 {
            h.input_mut().events.push(egui::Event::PointerButton { pos: p, button: egui::PointerButton::Primary, pressed: true, modifiers: Default::default() });
            h.input_mut().events.push(egui::Event::PointerButton { pos: p, button: egui::PointerButton::Primary, pressed: false, modifiers: Default::default() });
            h.run_steps(1);
        }
        h.run_steps(3);
    }

    fn game(tag: &str) -> std::path::PathBuf {
        let base = std::env::temp_dir().join(format!("transly-ui-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let data = base.join("MyGame").join("data");
        std::fs::create_dir_all(&data).unwrap();
        std::fs::write(data.join("Actors.json"), r#"[null,{"id":1,"name":"Hero","nickname":"","profile":"Brave","note":""},{"id":2,"name":"Mage","nickname":"","profile":"Wise","note":""}]"#).unwrap();
        data
    }

    /// Вибрати режим у списку шляху заголовка середньої секції («Таблиця  (F1)», «Редагування  (F2)», «Сцена  (F3)»).
    fn pick_mode(h: &mut Harness<'static, App>, label: &str) {
        h.get_by_label("Вигляд: Таблиця, Редагування, Сцена").click();
        h.run();
        h.get_by_label(label).click();
        h.run();
        h.run();
        assert!(h.query_by_label("Таблиця  (F1)").is_none(), "список режимів закрився після вибору");
    }

    fn press(h: &mut Harness<'static, App>, mods: egui::Modifiers, key: egui::Key) {
        h.input_mut().modifiers = mods;
        h.input_mut().events.push(egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: mods });
        h.input_mut().events.push(egui::Event::Key { key, physical_key: None, pressed: false, repeat: false, modifiers: mods });
    }

    /// Індекс слів для вживання записів і пошук конструкцій ідуть у фонових потоках, а панель глосарія, поки вони не готові, просить перемальовування
    /// (`Harness::run` тоді вичерпує кроки). Тести з глосарієм чекають на них наперед: на повільній машині CI потоки не встигають за кілька кадрів.
    fn warm_usage(app: &App) {
        if let Some(t) = app.st.glossary_terms().first() {
            for _ in 0..1000 {
                if app.st.usage_counts(t).is_some() {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
        }
        for _ in 0..1000 {
            if !app.st.mine_cards().1 && !app.st.auto_dict().1 {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    }

    fn harness(app: App) -> Harness<'static, App> {
        Harness::builder().with_size(egui::vec2(1360.0, 800.0)).build_state(|ctx, app: &mut App| {
            theme::apply(ctx);
            app.frame(ctx);
        }, app)
    }

    #[test]
    fn an_empty_window_asks_to_open_a_game() {
        let mut h = harness(App::default());
        h.run();
        h.get_by_label("Відкрити гру…");
        h.get_by_label("Відкрити проєкт…");
        h.get_by_label("Гру не відкрито");
    }

    #[test]
    fn a_game_shows_files_rows_and_the_inspector_follows_the_selected_row() {
        let data = game("rows");
        let mut app = App::default();
        app.st.open_game(&data).unwrap();
        let mut h = harness(app);
        h.run();
        h.get_by_label("Actors.json");
        h.get_by_label_contains("Hero");
        // вибраний рядок у таблиці позначений; у «Редагуванні» зʼявляється поле з кнопкою надсилання
        h.state_mut().st.row = Some(0);
        h.run();
        assert_eq!(h.state().st.row, Some(0));
        h.get_by_label_contains("Hero");
        h.state_mut().focus = true;
        h.state_mut().rail = 1;
        h.run();
        assert!(h.get_all_by_label("Надіслати на вичитку").count() >= 1, "кнопка є в редакторі");
    }

    #[test]
    fn arrow_keys_move_between_rows_and_ctrl_enter_sends() {
        let data = game("keys");
        let mut app = App::default();
        app.st.open_game(&data).unwrap();
        let mut h = harness(app);
        h.run();
        press(&mut h, egui::Modifiers::NONE, egui::Key::ArrowDown);
        h.run();
        assert_eq!(h.state().st.row, Some(0));
        press(&mut h, egui::Modifiers::NONE, egui::Key::ArrowDown);
        h.run();
        assert_eq!(h.state().st.row, Some(1));
        h.state_mut().draft = "Герой".into();
        h.state_mut().draft_for = Some((0, 1));
        press(&mut h, egui::Modifiers::COMMAND, egui::Key::Enter);
        h.run();
        assert_eq!(h.state().st.progress().sent, 1);
        assert_eq!(h.state().st.row, Some(2), "після надсилання курсор іде далі");
    }

    #[test]
    fn a_table_cell_is_edited_in_place_and_enter_saves_and_moves_on() {
        let data = game("cell");
        let mut app = App::default();
        app.st.open_game(&data).unwrap();
        app.st.row = Some(0);
        app.draft = "Герой".into();
        app.draft_for = Some((0, 0));
        app.cell_edit = Some((0, 0));
        app.cell_focus = true;
        let mut h = harness(app);
        h.run();
        press(&mut h, egui::Modifiers::NONE, egui::Key::Enter);
        h.run();
        h.run();
        assert_eq!(h.state().st.target_of(0, 0), "Герой");
        assert_eq!(h.state().st.row, Some(1), "Enter веде до наступного рядка");
        assert_eq!(h.state().cell_edit, Some((0, 1)));
        press(&mut h, egui::Modifiers::NONE, egui::Key::Escape);
        h.run();
        assert_eq!(h.state().cell_edit, None);
    }

    #[test]
    fn a_scene_line_is_typed_in_its_card_and_saved_when_the_field_loses_focus() {
        let data = game("scenecard");
        let dir = data.clone();
        let cmd = |code: i64, p: &str| format!(r#"{{"code":{code},"indent":0,"parameters":[{p}]}}"#);
        let l = [cmd(101, r#""",0,0,2,"Оповідач""#), cmd(401, r#""The hall is silent.""#), cmd(0, "")].join(",");
        std::fs::write(dir.join("Map001.json"), format!(r#"{{"displayName":"Зал","events":[null,{{"id":1,"name":"Зал","x":1,"y":1,"pages":[{{"conditions":{{}},"list":[{l}],"trigger":0}}]}}]}}"#)).unwrap();
        let mut app = App::default();
        app.st.open_game(&dir).unwrap();
        let f = app.st.file_names().iter().position(|n| n == "Map001.json").unwrap();
        app.st.file = Some(f);
        app.st.row = app.st.scene_view(f, 1).map(|v| v.lines[0].row);
        app.scene_mode = true;
        let mut h = harness(app);
        h.run();
        let row = h.state().st.row.unwrap();
        // набраний текст лежить у чернетці сцени й потрапляє в проєкт при надсиланні
        h.state_mut().scene_draft = Some((row, "У залі тихо.".into()));
        h.run();
        h.get_by_label(&format!("Надіслати репліку {}", row + 1)).click();
        h.run();
        assert_eq!(h.state().st.target_of(f, row), "У залі тихо.");
        assert!(h.state().scene_draft.is_none());
        assert_eq!(h.state().st.progress().sent, 1);
        assert_eq!(h.state().st.map_title(f).as_deref(), Some("Зал"));
        h.get_by_label("Вичитати сцену").click();
        h.run();
        assert_eq!(h.state().st.progress().approved, 1, "«Вичитати сцену» затверджує надіслані репліки");
    }

    #[test]
    fn ticked_rows_are_sent_together() {
        let data = game("ticks");
        let mut app = App::default();
        app.st.open_game(&data).unwrap();
        app.st.edit(0, 0, "Герой");
        app.st.edit(0, 1, "Хоробрий");
        let mut h = harness(app);
        h.run();
        h.get_by_label("Вибрати всі видимі рядки").click();
        h.run();
        assert_eq!(h.state().checked.1.len(), 4);
        h.get_by_label("Надіслати вибрані").click();
        h.run();
        assert_eq!(h.state().st.progress().sent, 2, "надіслано лише чернетки з вибраних");
        assert!(h.state().checked.1.is_empty());
        // після масової дії сповіщення має «Скасувати»
        h.run();
        h.get_by_label("Скасувати").click();
        h.run();
        assert_eq!(h.state().st.progress().sent, 0, "«Скасувати» у сповіщенні повертає надіслане");
    }

    #[test]
    fn jumping_to_the_next_untranslated_row_wraps_and_clears_filters() {
        let data = game("jump");
        let mut app = App::default();
        app.st.open_game(&data).unwrap();
        app.st.edit(0, 0, "Герой");
        app.st.edit(0, 1, "Хоробрий");
        app.st.row = Some(0);
        app.st.search = "Wise".into();
        let mut h = harness(app);
        h.run();
        press(&mut h, egui::Modifiers { alt: true, shift: true, ..Default::default() }, egui::Key::ArrowDown);
        h.run();
        assert_eq!(h.state().st.row, Some(2), "перший рядок без перекладу після поточного");
        assert!(h.state().st.search.is_empty(), "фільтри скинуто, щоб рядок було видно");
        assert!(h.state().message.contains("Без перекладу: 1 з 2"), "{}", h.state().message);
        h.state_mut().st.edit(0, 2, "Маг");
        h.state_mut().st.edit(0, 3, "Мудрий");
        press(&mut h, egui::Modifiers::NONE, egui::Key::F8);
        h.run();
        assert_eq!(h.state().message, "Помилок QA немає");
    }

    #[test]
    fn search_everywhere_finds_rows_and_enter_opens_the_hit() {
        let data = game("searchall");
        let mut app = App::default();
        app.st.open_game(&data).unwrap();
        app.st.edit(0, 0, "Герой");
        let q = |t: &str| state::SearchQuery { text: t.into(), ..Default::default() };
        let hits = app.st.search_unified(&q("герой"), false);
        assert_eq!(hits.rows.len(), 1, "шукає й у перекладах");
        assert_eq!(app.st.search_unified(&q("hero"), false).rows_total, 1);
        app.search_win = Some(usearch::SearchUi::new("wise"));
        let mut h = harness(app);
        h.run();
        press(&mut h, egui::Modifiers::NONE, egui::Key::Enter);
        h.run();
        assert_eq!(h.state().st.row, Some(3), "відкрито рядок із Wise");
        assert!(h.state().search_win.is_none());
        // Ctrl+K відкриває вікно, Esc закриває
        press(&mut h, egui::Modifiers::COMMAND, egui::Key::K);
        h.run();
        assert!(h.state().search_win.is_some());
        press(&mut h, egui::Modifiers::NONE, egui::Key::Escape);
        h.run();
        assert!(h.state().search_win.is_none());
    }

    #[test]
    fn contributions_are_voted_ticked_and_dropped() {
        let data = game("contrib");
        let mut app = App::default();
        app.st.open_game(&data).unwrap();
        app.st.submit(0, 0, "Герой").unwrap();
        app.st.submit(0, 0, "Воїн").unwrap();
        let list = app.st.contributions(0, 0);
        assert_eq!(list.len(), 2, "кожен надісланий текст — окремий внесок");
        let old = list.iter().find(|(v, _)| v.text == "Герой").unwrap().0.clone();
        app.st.vote_variant(0, 0, &old.id, 1);
        assert_eq!(app.st.contributions(0, 0).iter().find(|(v, _)| v.id == old.id).unwrap().1.up, 1);
        app.st.vote_variant(0, 0, &old.id, 1);
        assert_eq!(app.st.contributions(0, 0).iter().find(|(v, _)| v.id == old.id).unwrap().1.up, 0, "той самий голос ще раз знімає його");
        // галочка на старому внеску: переклад іде в рядок і рядок вичитано
        app.st.tick_variant(0, 0, &old.id).unwrap();
        assert_eq!(app.st.target_of(0, 0), "Герой");
        assert_eq!(app.st.progress().approved, 1);
        // знята картка зникає зі списку
        let other = app.st.contributions(0, 0).into_iter().find(|(v, _)| v.text == "Воїн").unwrap().0;
        app.st.drop_variant(0, 0, &other.id);
        assert!(app.st.contributions(0, 0).iter().all(|(v, _)| v.text != "Воїн"));
    }

    /// Рядки з однаковою конструкцією («Take … off» усюди передано одним словом): гра на кілька описів предметів, усі надіслано.
    fn construction_game(tag: &str) -> App {
        let base = std::env::temp_dir().join(format!("transly-ui-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let data = base.join("MyGame").join("data");
        std::fs::create_dir_all(&data).unwrap();
        let things = ["ring", "hat", "cloak", "boots", "gloves"];
        let items: Vec<String> = things.iter().enumerate().map(|(i, t)| format!(r#"{{"id":{},"name":"Thing {}","description":"Take the {t} off","note":""}}"#, i + 1, i + 1)).collect();
        std::fs::write(data.join("Items.json"), format!("[null,{}]", items.join(","))).unwrap();
        let mut app = App::default();
        app.st.open_game(&data).unwrap();
        for r in 0..app.st.row_count(0) {
            let src = app.st.source_of(0, r);
            if let Some(t) = src.strip_prefix("Take the ").and_then(|x| x.strip_suffix(" off")) {
                let uk = match t { "ring" => "каблучку", "hat" => "капелюх", "cloak" => "плащ", "boots" => "чоботи", _ => "рукавички" };
                app.st.submit(0, r, &format!("Зніми {uk}")).unwrap();
            }
        }
        app
    }

    /// Конструкції шукаються у фоні й пропонуються: у вікні «Конструкції» й у глосарії (чип «Конструкції»); «Додати» пише запис, «Не зараз» ховає картку.
    #[test]
    fn constructions_are_found_in_the_background_and_added_to_the_glossary() {
        let app = construction_game("mine");
        let list = loop {
            let (list, running) = app.st.mine_cards();
            if !running {
                break list;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        };
        assert_eq!(list.len(), 1, "{list:?}");
        assert_eq!(list[0].en, "take … off");
        assert_eq!(list[0].rows.len(), 5);
        let mut app = app;
        app.mine_win = true;
        let mut h = harness(app);
        h.run();
        h.get_by_label_contains("так уже перекладено в 5 рядках");
        h.get_by_label("Не зараз").click();
        h.run();
        assert!(h.state().st.is_dismissed("mine", "take … off"));
        h.get_by_label_contains("Нових конструкцій не знайдено");
        h.state_mut().st.clear_dismissed();
        h.run();
        h.get_by_label("Додати").click();
        h.run();
        assert_eq!(h.state().st.terms().len(), 1, "запис додано в глосарій");
    }

    #[test]
    fn the_server_page_saves_the_settings_and_refuses_a_bad_address() {
        let data = game("relay");
        let mut app = App::default();
        app.st.open_game(&data).unwrap();
        app.app_set = app.st.settings_view();
        app.nav_app.cur = "server";
        app.relay_draft = Some(state::RelayCfg { url: "not a url".into(), passphrase: "correct horse battery".into(), every_min: 30, last: 0 });
        let mut h = harness(app);
        h.run();
        h.run();
        assert!(h.get_all_by_label("Адреса сервера").count() >= 1 && h.get_all_by_label("Пароль синхронізації").count() >= 1, "поля є на сторінці");
        // нова чернетка ще не записана
        assert_ne!(h.state().st.relay.passphrase, "correct horse battery");
        h.get_all_by_label("Зберегти").last().unwrap().click();
        h.run();
        assert!(h.state().app_set.is_none() && h.state().relay_draft.is_none());
        assert_eq!(h.state().st.relay.passphrase, "correct horse battery");
        assert_eq!(h.state().st.relay.every_min, 30);
        assert!(!h.state().st.relay.configured(), "адреса не схожа на адресу");
        assert_eq!(h.state_mut().st.start_relay_sync().unwrap_err(), "Адреса сервера має починатися з https:// (для власної мережі можна http://)");
        h.state_mut().st.relay.url = "https://relay.example".into();
        assert!(h.state().st.relay.configured());
    }

    /// Сторінка «GitHub» налаштувань проєкту: поля прямо на сторінці, «Зберегти» пише їх у проєкт, токен нікуди не пишеться, а синхронізація без токена пояснює, чого бракує.
    #[test]
    fn the_github_page_keeps_its_fields_in_the_project_and_the_token_in_the_session() {
        let data = game("ghpage");
        let mut app = App::default();
        app.st.open_game(&data).unwrap();
        app.settings = app.st.settings_view();
        app.nav_proj.cur = "github";
        let mut h = harness(app);
        h.run();
        h.run();
        h.get_by_label("Репозиторій GitHub").click();
        h.get_by_label("Репозиторій GitHub").type_text("ivan/my-translation");
        h.run();
        h.get_by_label("Токен GitHub").click();
        h.get_by_label("Токен GitHub").type_text("ghp_secret");
        h.run();
        assert_eq!(h.state().token, "ghp_secret", "токен лише в пам'яті сеансу");
        // синхронізація спершу застосовує поля, а відмову пояснює (мережі в тесті немає, токена теж)
        h.state_mut().token.clear();
        h.get_by_label("Синхронізувати з GitHub зараз").click();
        h.run();
        assert_eq!(h.state().st.settings_view().unwrap().gh_repo, "ivan/my-translation", "поля застосовано перед синхронізацією");
        assert_eq!(h.state().message, "Вкажіть токен GitHub");
        assert!(h.state().settings.is_some(), "вікно лишилось відкритим");
        // токена в проєкті немає
        let p = serde_json::to_string(&h.state().st.project.as_ref().unwrap().settings).unwrap();
        assert!(!p.contains("ghp_secret"));
    }

    /// Проєкт для сповіщень: «Герой» без керівних кодів (помилка QA), «Маг» — чернетка з коментарем Олі.
    fn bell_game() -> (App, usize, usize) {
        let base = std::env::temp_dir().join(format!("transly-ui-bell-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let data = base.join("MyGame").join("data");
        std::fs::create_dir_all(&data).unwrap();
        std::fs::write(data.join("Actors.json"), r#"[null,{"id":1,"name":"\\C[2]Hero\\C[0]","nickname":"","profile":"Brave","note":""},{"id":2,"name":"Mage","nickname":"","profile":"Wise","note":""}]"#).unwrap();
        let mut app = App::default();
        app.st.open_game(&data).unwrap();
        let row = |app: &App, src: &str| app.st.views[0].units.iter().position(|u| u.source == src).unwrap_or_else(|| panic!("нема рядка {src}"));
        let (hero, mage) = (row(&app, "\\C[2]Hero\\C[0]"), row(&app, "Mage"));
        app.st.edit(0, hero, "Герой");
        app.st.edit(0, mage, "Маг");
        app.st.project.as_mut().unwrap().settings.insert("who".into(), serde_json::json!("Оля"));
        app.st.comment(0, mage, "Глянь, будь ласка");
        app.st.project.as_mut().unwrap().settings.insert("who".into(), serde_json::json!("Ви"));
        (app, hero, mage)
    }

    /// Значок QA внизу (дзвіночка більше немає): список «Потребує уваги» / «Нове від інших», клік по пункту лишає в таблиці
    /// його рядки, «Позначити нове прочитаним» прибирає новини, а коли нічого немає — «Усе гаразд».
    #[test]
    fn the_qa_chip_lists_what_needs_attention_and_shows_the_rows_of_an_item() {
        use transly_core::inbox::InboxKind;
        let (mut app, hero, _mage) = bell_game();
        for _ in 0..100 {
            if app.st.inbox_step(std::time::Duration::from_millis(50)).is_none() {
                break;
            }
        }
        let kinds: Vec<InboxKind> = app.st.inbox.items.iter().map(|i| i.kind).collect();
        assert_eq!(kinds, [InboxKind::Error, InboxKind::Replies, InboxKind::Draft], "{:?}", app.st.inbox.items);
        assert_eq!(app.st.inbox.badge(), (3, true));
        let mut h = harness(app);
        h.run();
        let bell = h.get_by_label_contains("QA:");
        bell.click();
        h.run();
        h.get_by_label_contains("Потребує уваги");
        h.get_by_label_contains("Нове від інших");
        h.get_by_label_contains("Оля: 1 новий коментар");
        // пункт з помилкою відкриває її рядок і лишає в таблиці лише рядки пункту
        h.get_by_label_contains("1 помилка QA").click();
        h.run();
        assert_eq!(h.state().st.row, Some(hero));
        assert_eq!(h.state().st.rows_filter.as_ref().map(|r| r.title.as_str()), Some("1 помилка QA"));
        assert_eq!(h.state().st.visible_len(0), 1);
        assert_eq!(h.state().message, "Показано лише: 1 помилка QA");
        // список закрився; «Ще» дає скинути набір
        h.run();
        assert!(h.query_by_label_contains("Нове від інших").is_none());
        h.state_mut().st.rows_filter = None;
        assert_eq!(h.state().st.visible_len(0), 4);
        // «Позначити нове прочитаним» прибирає новини, а стан лишається
        h.get_by_label_contains("QA:").click();
        h.run();
        h.get_by_label("Позначити нове прочитаним").click();
        h.run();
        let kinds: Vec<InboxKind> = h.state().st.inbox.items.iter().map(|i| i.kind).collect();
        assert_eq!(kinds, [InboxKind::Error, InboxKind::Draft]);
        assert_eq!(h.state().st.inbox.badge(), (2, true));
        // коли нічого немає — «Усе гаразд», а числа на кнопці немає
        let mut quiet = App::default();
        quiet.st.open_game(&game("bell-quiet")).unwrap();
        let mut h = harness(quiet);
        h.run();
        assert_eq!(h.state().st.inbox.badge(), (0, false));
        h.get_by_label_contains("QA:").click();
        h.run();
        h.get_by_label_contains("Усе гаразд");
    }

    /// Знайшли нову збірку — біля бургера й «Файл» світиться крапка, а в «Файл» є пункт «Оновити» (без токена й репозиторію).
    /// Сторінка «Оновлення» в налаштуваннях: без нової збірки лише «Перевірити», а знайдена збірка встановлюється тут же кнопкою «Оновити застосунок».
    #[test]
    fn the_update_page_installs_the_build_it_found() {
        use transly_core::update::{ReleaseAsset, ReleaseInfo};
        let data = game("updpage");
        let mut app = App::default();
        app.st.open_game(&data).unwrap();
        app.app_set = app.st.settings_view();
        app.nav_app.cur = "update";
        let mut h = harness(app);
        h.run();
        h.run();
        h.get_by_label("Перевірити оновлення зараз");
        assert!(h.query_by_label("Оновити застосунок").is_none(), "нової збірки ще нема: нічого встановлювати");
        let release = ReleaseInfo { sha: "abcdef1".into(), published: "2026-11-26T10:00:00Z".into(), assets: vec![ReleaseAsset { name: "Transly-native.exe".into(), url: "https://api.github.com/x".into(), size: 1.0, digest: None }] };
        h.state_mut().upd.latest = Some(transly_platform::selfupdate::Latest { asset: Some(("Transly-native.exe".into(), "https://api.github.com/x".into(), 1)), release, newer: true });
        h.run();
        h.run();
        assert!(h.query_by_label("Перевірити оновлення зараз").is_none(), "знайдена збірка: кнопка перевірки поступається кнопці встановлення");
        h.get_by_label("Оновити застосунок").click();
        h.run();
        // фальшива адреса завантаження відхиляється одразу, але саме так видно, що натискання запустило завантаження
        assert!(h.state().upd.rx.is_some() || !h.state().upd.status.is_empty(), "натискання почало завантаження");
    }

    #[test]
    fn a_newer_build_shows_an_update_item_in_the_file_menu() {
        use transly_core::update::{ReleaseAsset, ReleaseInfo};
        let mut app = App::default();
        let release = ReleaseInfo { sha: "abcdef1".into(), published: "2026-11-26T10:00:00Z".into(), assets: vec![ReleaseAsset { name: "Transly-native.exe".into(), url: "https://api.github.com/x".into(), size: 1.0, digest: None }] };
        app.upd.latest = Some(transly_platform::selfupdate::Latest { asset: Some(("Transly-native.exe".into(), "https://api.github.com/x".into(), 1)), release, newer: true });
        let mut h = harness(app);
        h.run();
        assert!(h.query_by_label("Оновити застосунок").is_none(), "у рядку стану кнопки нема");
        h.get_by_label("Головне меню").click();
        h.run();
        let p = center_of(&h, "Меню Файл");
        press_at(&mut h, p);
        h.run();
        h.run();
        h.get_by_label("Оновити застосунок до нової версії");
        assert!(h.query_by_label("Токен (лише для приватного)").is_none() && h.query_by_label("Репозиторій зі збірками").is_none());
        assert!(h.query_by_label("Оновлення").is_none(), "окремого вікна «Оновлення» нема");
    }

    /// Коли нова збірка вже завантажена, у меню «Файл» пункт називається «Перезапустити й оновити» і не чекає ні завантаження; якщо заміну файлу почати не вдалося
    /// (поза Windows), причина видна в повідомленні, а застосунок не закривається й не вважає, що оновлюється.
    #[test]
    fn a_downloaded_build_is_installed_with_one_restart_and_a_failure_is_visible() {
        use transly_core::update::{ReleaseAsset, ReleaseInfo};
        let file = std::env::temp_dir().join(format!("transly-upd-ready-{}.exe", std::process::id()));
        std::fs::write(&file, b"MZ").unwrap();
        let mut app = App::default();
        let release = ReleaseInfo { sha: "abcdef1".into(), published: "2026-11-26T10:00:00Z".into(), assets: vec![ReleaseAsset { name: "Transly-native.exe".into(), url: "https://api.github.com/x".into(), size: 2.0, digest: None }] };
        app.upd.latest = Some(transly_platform::selfupdate::Latest { asset: Some(("Transly-native.exe".into(), "https://api.github.com/x".into(), 2)), release, newer: true });
        app.upd.ready = Some((file.clone(), "abcdef1".into()));
        assert!(app.update_downloaded());
        let mut h = harness(app);
        h.run();
        h.get_by_label("Головне меню").click();
        h.run();
        let p = center_of(&h, "Меню Файл");
        press_at(&mut h, p);
        h.run();
        h.run();
        assert!(h.query_by_label("Оновити застосунок до нової версії").is_none(), "завантажувати вдруге нічого");
        if let Some(dir) = std::env::var_os("TRANSLY_SHOTS").map(std::path::PathBuf::from) {
            std::fs::create_dir_all(&dir).unwrap();
            h.render().unwrap().save(dir.join("31-update-menu.png")).unwrap();
        }
        h.get_by_label("Перезапустити й оновити").click();
        h.run_steps(4);
        assert!(!h.state().upd.installing, "заміну не почато");
        assert!(h.state().message.contains("лише у Windows") || h.state().message.contains("Windows"), "причину видно: {}", h.state().message);
        // збірка, що не збігається з завантаженою, не вважається готовою
        h.state_mut().upd.ready = Some((file.clone(), "other".into()));
        assert!(!h.state().update_downloaded());
        let _ = std::fs::remove_file(&file);
    }

    /// Нова збірка видна тихим текстом унизу справа (не кнопкою вгорі й без статусів): клік робить усе сам.
    #[test]
    fn a_new_build_is_a_quiet_text_link_at_the_bottom() {
        use transly_core::update::{ReleaseAsset, ReleaseInfo};
        let mut app = App::default();
        assert!(!app.update_ready());
        let release = ReleaseInfo { sha: "abcdef1".into(), published: "2026-11-26T10:00:00Z".into(), assets: vec![ReleaseAsset { name: "Transly-native.exe".into(), url: "https://api.github.com/x".into(), size: 2.0, digest: None }] };
        app.upd.latest = Some(transly_platform::selfupdate::Latest { asset: Some(("Transly-native.exe".into(), "https://api.github.com/x".into(), 2)), release, newer: true });
        let mut h = harness(app);
        h.run_steps(3);
        assert!(h.query_by_label("Завантажую оновлення").is_none() && h.query_by_label("Оновити застосунок: перезапуск").is_none(), "угорі кнопки й статусу нема");
        h.get_by_label("Оновити застосунок: завантажити нову версію й перезапустити");
        if let Some(dir) = std::env::var_os("TRANSLY_SHOTS").map(std::path::PathBuf::from) {
            std::fs::create_dir_all(&dir).unwrap();
            h.render().unwrap().save(dir.join("40-update-link.png")).unwrap();
        }
        // клік по тексту: оновлення починається саме (без другого підтвердження)
        h.get_by_label("Оновити застосунок: завантажити нову версію й перезапустити").click();
        h.run_steps(2);
        assert!(h.state().upd.want_install || h.state().upd.rx.is_some() || !h.state().message.is_empty(), "клік запускає оновлення");
    }

    #[test]
    fn the_update_check_validates_the_repository_name_without_the_network() {
        let mut app = App::default();
        app.upd.repo = "не-репозиторій".into();
        let mut h = harness(app);
        h.run();
        h.state_mut().update_check();
        for _ in 0..300 {
            std::thread::sleep(std::time::Duration::from_millis(20));
            h.run();
            if h.state().upd.rx.is_none() {
                break;
            }
        }
        assert_eq!(h.state().upd.status, "Репозиторій вкажіть як «власник/назва»");
        assert!(h.state().upd.latest.is_none());
    }

    #[test]
    fn plugin_command_texts_join_the_table_when_chosen_and_stay_after_reopening() {
        let base = std::env::temp_dir().join(format!("transly-ui-plug-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let data = base.join("MyGame").join("data");
        std::fs::create_dir_all(&data).unwrap();
        let cmd = |t: &str| format!(r#"{{"code":356,"indent":0,"parameters":["GabText {t}"]}}"#);
        let l = [cmd("Hello there, my friend"), cmd("Welcome to the old town"), cmd("Where did you come from today"), cmd("The road is long and dark"), r#"{"code":0,"indent":0,"parameters":[]}"#.to_string()].join(",");
        std::fs::write(data.join("Map001.json"), format!(r#"{{"displayName":"Зал","events":[null,{{"id":1,"name":"Зал","x":1,"y":1,"pages":[{{"conditions":{{}},"list":[{l}],"trigger":0}}]}}]}}"#)).unwrap();
        let mut app = App::default();
        app.st.open_game(&data).unwrap();
        let rows = |a: &App| a.st.file_names().iter().position(|n| n == "Map001.json").map_or(0, |f| a.st.row_count(f));
        // перше відкриття: схожі на текст команди беруться самі (як у старому застосунку), і про це сказано
        let with = rows(&app);
        assert!(app.st.last_note.contains("GabText"), "{}", app.st.last_note);
        let cands = app.st.plugin_candidates();
        assert!(cands.iter().any(|c| c.name == "GabText" && c.with_text == 4), "{:?}", cands.iter().map(|c| (&c.name, c.with_text)).collect::<Vec<_>>());
        // на сторінці «Мови» вибір можна зняти: тексти команди йдуть із таблиці
        app.act_lang();
        app.plug_win = Some(Default::default());
        let mut h = harness(app);
        h.run();
        h.get_by_label("Застосувати вибір").click();
        h.run();
        assert!(rows(h.state()) < with, "без команди її текстів у таблиці менше");
        h.state_mut().plug_win = Some(["GabText".to_string()].into_iter().collect());
        h.run();
        h.get_by_label("Застосувати вибір").click();
        h.run();
        assert_eq!(rows(h.state()), with);
        // після повторного відкриття вибір лишається (він у налаштуваннях проєкту)
        h.state_mut().st.save_project().unwrap();
        let after = rows(h.state());
        let mut again = App::default();
        again.st.open_game(&data).unwrap();
        assert_eq!(rows(&again), after);
    }

    #[test]
    fn strands_show_glossary_terms_with_their_state_and_game_names_with_their_translation() {
        use transly_core::strands::StrandState;
        let base = std::env::temp_dir().join(format!("transly-ui-strands-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let data = base.join("MyGame").join("data");
        std::fs::create_dir_all(&data).unwrap();
        std::fs::write(data.join("Actors.json"), r#"[null,{"id":1,"name":"Harold","nickname":"","profile":"","note":""}]"#).unwrap();
        std::fs::write(data.join("Items.json"), r#"[null,{"id":1,"name":"Sword","description":"Harold swings the sword of light","note":""}]"#).unwrap();
        let mut app = App::default();
        app.st.open_game(&data).unwrap();
        app.st.add_term("sword", "меч");
        let fi = app.st.file_names().iter().position(|n| n == "Items.json").unwrap();
        let ri = (0..app.st.row_count(fi)).find(|r| app.st.source_of(fi, *r).starts_with("Harold swings")).unwrap();
        let before = app.st.strands(fi, ri);
        assert_eq!(before.len(), 1);
        assert_eq!(before[0].0.state, StrandState::Pending, "ще не перекладено");
        app.st.edit(fi, ri, "Гарольд змахує мечем світла");
        assert_eq!(app.st.strands(fi, ri)[0].0.state, StrandState::Ok, "«меч» є в перекладі (у формі «мечем»)");
        app.st.edit(fi, ri, "Гарольд змахує клинком світла");
        assert_eq!(app.st.strands(fi, ri)[0].0.state, StrandState::Missing);
        let names = app.st.game_names_in(fi, ri);
        assert!(names.iter().any(|(g, _)| g.name == "Harold"), "ім'я з бази даних Actors знайдено в описі");
        app.st.row = Some(ri);
        app.rail = 3;
        let mut h = harness(app);
        h.run();
    }

    #[test]
    fn icons_and_faces_come_from_the_game_images() {
        use state::Pic;
        let base = std::env::temp_dir().join(format!("transly-ui-pics-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let root = base.join("MyGame");
        let data = root.join("data");
        std::fs::create_dir_all(&data).unwrap();
        std::fs::create_dir_all(root.join("img").join("system")).unwrap();
        std::fs::write(data.join("Items.json"), r#"[null,{"id":1,"name":"Potion","description":"Heals","iconIndex":5,"note":"<Picture: potion_big>"}]"#).unwrap();
        image::RgbaImage::from_pixel(512, 64, image::Rgba([200, 30, 30, 255])).save(root.join("img").join("system").join("IconSet.png")).unwrap();
        let mut app = App::default();
        app.st.open_game(&root).unwrap();
        let fi = app.st.file_names().iter().position(|n| n == "Items.json").unwrap();
        let ri = (0..app.st.row_count(fi)).find(|r| app.st.source_of(fi, *r) == "Potion").unwrap();
        let pics = app.st.pics_of(fi, ri);
        assert!(pics.contains(&Pic::Icon { n: 5, label: "Potion".into() }), "{pics:?}");
        assert!(pics.iter().any(|p| matches!(p, Pic::Picture { name, .. } if name == "potion_big")));
        assert!(app.st.game_image("img/system/IconSet.png").is_some());
        assert!(app.st.game_image("img/pictures/potion_big.png").is_none(), "немає файлу — немає картинки");
        app.st.row = Some(ri);
        app.focus = true;
        let mut h = harness(app);
        h.run();
        assert!(h.state().pic_tex.get("icon:5").is_some_and(|t| t.is_some()), "піктограму вирізано з IconSet.png");
        assert!(h.state().pic_tex.get("picture:potion_big").is_some_and(|t| t.is_none()));
    }

    /// Коди `\i[N]` у таблиці показуються справжньою піктограмою гри (а не текстом коду), якщо в грі є `IconSet.png`.
    #[test]
    fn icon_codes_in_table_cells_show_the_real_icon() {
        assert_eq!(pictures::icon_codes(r"\>\i[74]\}ARIN \I[5]x \i[] \i[9"), vec![(2, 8, 74), (15, 20, 5)]);
        let base = std::env::temp_dir().join(format!("transly-icon-cell-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let root = base.join("MyGame");
        let data = root.join("data");
        std::fs::create_dir_all(&data).unwrap();
        std::fs::create_dir_all(root.join("img").join("system")).unwrap();
        std::fs::write(data.join("Items.json"), r#"[null,{"id":1,"name":"\\i[73]Potion","description":"Heals","iconIndex":5}]"#).unwrap();
        image::RgbaImage::from_pixel(512, 192, image::Rgba([200, 30, 30, 255])).save(root.join("img").join("system").join("IconSet.png")).unwrap();
        let mut app = App::default();
        app.st.open_game(&root).unwrap();
        let mut h = harness(app);
        h.run();
        h.run();
        let st = h.state();
        assert!(st.pic_tex.get("ic16:73").is_some_and(|t| t.is_some()), "піктограму 73 вирізано з IconSet.png для таблиці");
        let (text, slots) = {
            let ctx = h.ctx.clone();
            let w = ctx.fonts(|f| f.glyph_width(&ip(12.5), '\u{a0}'));
            h.state_mut().with_icon_slots(&ctx, r"\i[73]Potion", w)
        };
        assert_eq!(slots.len(), 1);
        assert!(text.ends_with("Potion") && !text.contains("\\i["), "код замінено місцем під піктограму: {text:?}");
        let _ = std::fs::remove_dir_all(&base);
    }

    /// Рядок з кодами `\>\I[N]\}YELLOW MAGE\{\<`: після піктограми літери не губляться («Y» зникала), знімок для перевірки.
    #[test]
    fn letters_after_an_icon_code_are_not_lost_in_the_table() {
        let base = std::env::temp_dir().join(format!("transly-icon-letters-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let root = base.join("MyGame");
        let data = root.join("data");
        std::fs::create_dir_all(&data).unwrap();
        std::fs::create_dir_all(root.join("img").join("system")).unwrap();
        let name = "\\>\\I[74] \\}YELLOW MAGE\\{\\< \"...\"";
        std::fs::write(data.join("Actors.json"), serde_json::json!([null, {"id": 1, "name": name, "nickname": "", "profile": "", "note": ""}]).to_string()).unwrap();
        image::RgbaImage::from_pixel(512, 192, image::Rgba([200, 30, 30, 255])).save(root.join("img").join("system").join("IconSet.png")).unwrap();
        let mut app = App::default();
        app.st.open_game(&root).unwrap();
        app.st.file = Some(0);
        app.st.row = Some(0);
        let mut h = harness(app);
        h.run();
        h.run();
        let (text, slots) = {
            let ctx = h.ctx.clone();
            let w = ctx.fonts(|f| f.glyph_width(&ip(12.5), '\u{a0}'));
            h.state_mut().with_icon_slots(&ctx, r#"\>\I[74] \}YELLOW MAGE\{\< "...""#, w)
        };
        assert_eq!(slots.len(), 1);
        assert!(text.contains("YELLOW MAGE"), "літери на місці: {text:?}");
        if let Some(dir) = std::env::var_os("TRANSLY_SHOTS").map(std::path::PathBuf::from) {
            std::fs::create_dir_all(&dir).unwrap();
            h.render().unwrap().save(dir.join("37-icon-letters.png")).unwrap();
        }
        let _ = std::fs::remove_dir_all(&base);
    }

    /// Термін глосарія підкреслений і в перекладі тим самим кольором, що в оригіналі; наведення на слово оригіналу малює нитку до відповідника (знімок).
    #[test]
    fn a_glossary_term_is_linked_to_its_word_in_the_translation() {
        let base = std::env::temp_dir().join(format!("transly-ui-termlink-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let data = base.join("MyGame").join("data");
        std::fs::create_dir_all(&data).unwrap();
        std::fs::write(data.join("Enemies.json"), serde_json::json!([null, {"id": 1, "name": "Soldier [left leg]", "note": ""}]).to_string()).unwrap();
        let mut app = App::default();
        app.st.open_game(&data).unwrap();
        app.st.add_term("Soldier", "Піхотинець");
        app.st.row = Some(0);
        app.focus = true;
        app.draft = "Піхотинець [ліва нога]".into();
        app.draft_for = Some((0, 0));
        let mut h = harness(app);
        h.run_steps(3);
        h.input_mut().events.push(egui::Event::PointerMoved(egui::pos2(500.0, 155.0)));
        h.run_steps(8);
        if let Some(dir) = std::env::var_os("TRANSLY_SHOTS").map(std::path::PathBuf::from) {
            std::fs::create_dir_all(&dir).unwrap();
            h.render().unwrap().save(dir.join("38-term-link.png")).unwrap();
        }
        assert_eq!(h.state().draft, "Піхотинець [ліва нога]");
    }

    /// Опис предмета з кількома рядками (`\n`) показується в оригіналі весь, усі рядки (знімок).
    #[test]
    fn a_multiline_item_description_is_shown_in_full_in_the_editor() {
        let base = std::env::temp_dir().join(format!("transly-ui-multiline-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let data = base.join("MyGame").join("data");
        std::fs::create_dir_all(&data).unwrap();
        let desc = "A regular 8mm film reel. The label has writing: \"Slow Exposure/\nSubject 17\". Someone has written the following on top of the label:\n\"What does fast exposure look like?\"";
        std::fs::write(data.join("Items.json"), serde_json::json!([null, {"id": 1, "name": "Film reel", "description": desc, "iconIndex": 0, "note": ""}]).to_string()).unwrap();
        let mut app = App::default();
        app.st.open_game(&data).unwrap();
        let r = (0..app.st.row_count(0)).find(|r| app.st.source_of(0, *r).contains("fast exposure")).expect("рядок з третім рядком");
        assert!(app.st.source_of(0, r).ends_with("look like?\""), "{}", app.st.source_of(0, r));
        app.st.row = Some(r);
        app.focus = true;
        let mut h = harness(app);
        h.run_steps(3);
        if let Some(dir) = std::env::var_os("TRANSLY_SHOTS").map(std::path::PathBuf::from) {
            std::fs::create_dir_all(&dir).unwrap();
            h.render().unwrap().save(dir.join("39-multiline.png")).unwrap();
        }
    }

    /// У картці опису предмета під оригіналом видно продовження з примітки; кнопка веде до його рядка (знімок).
    #[test]
    fn the_description_row_shows_its_continuation_from_the_note() {
        let base = std::env::temp_dir().join(format!("transly-ui-notecont-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let data = base.join("MyGame").join("data");
        std::fs::create_dir_all(&data).unwrap();
        let tale = "A regular 8mm film reel. The label has writing: \"Slow Exposure/\nSubject 17\". Someone has written the following on top of the label:";
        let rows: Vec<serde_json::Value> = (1..=3).map(|i| serde_json::json!({"id": i, "description": tale, "name": format!("Film reel {i}"), "note": "\n\"What does fast exposure look like?\"\n\n\n<Picture: icon_film_reel>"})).collect();
        let mut all = vec![serde_json::Value::Null];
        all.extend(rows);
        std::fs::write(data.join("Items.json"), serde_json::Value::Array(all).to_string()).unwrap();
        let mut app = App::default();
        app.st.open_game(&data).unwrap();
        let r = (0..app.st.row_count(0)).find(|r| app.st.key_of(0, *r) == "[3].description").unwrap();
        let (pos, text, _) = app.st.note_continuation(0, r).expect("продовження знайдено");
        assert_eq!(text, "\"What does fast exposure look like?\"");
        app.st.row = Some(r);
        app.focus = true;
        // окремим рядком у звичайному списку продовження не показується (воно в картці опису), а в пошуку чи фільтрах лишається
        assert!(app.st.visible_pos(0, pos).is_none(), "рядок-продовження сховано зі звичайного списку");
        assert!(app.st.visible_pos(0, r).is_some());
        // у пошуку по тексту продовження в списку стоїть його опис, а не окремий рядок
        app.st.search = "fast exposure".into();
        assert!(app.st.visible_pos(0, pos).is_none(), "і в пошуку продовження окремим рядком не показується");
        assert!(app.st.visible_pos(0, r).is_some(), "натомість показано його опис");
        app.st.search.clear();
        // довідкова мова з тим самим продовженням: воно показується в довідці під пунктиром
        let ru = base.join("ru").join("data");
        std::fs::create_dir_all(&ru).unwrap();
        let rtale = "Обычная 8-мм плёнка. На этикетке написано.";
        let rrows: Vec<serde_json::Value> = (1..=3).map(|i| serde_json::json!({"id": i, "description": rtale, "name": format!("Плёнка {i}"), "note": "\n\"Как выглядит быстрая выдержка?\"\n\n<Picture: icon_film_reel>"})).collect();
        let mut rall = vec![serde_json::Value::Null];
        rall.extend(rrows);
        std::fs::write(ru.join("Items.json"), serde_json::Value::Array(rall).to_string()).unwrap();
        app.st.import_reference(&ru, "ru").unwrap();
        assert!(app.st.references_of(0, pos).iter().any(|(l, t)| l == "ru" && t.contains("быстрая выдержка")), "довідка зіставила й продовження");
        let mut h = harness(app);
        h.run_steps(3);
        h.get_by_label("Довідка RU: закріпити").click();
        h.run_steps(3);
        assert!(h.query_by_label_contains("Как выглядит быстрая выдержка").is_some(), "продовження в довідковій мові видно в картці довідки");
        // продовження в картці оригіналу — виділюване поле (клік дає йому фокус), а не намальований текст
        let cb = h.get_by_label("\"What does fast exposure look like?\"").bounding_box().unwrap();
        let cp = pos2(cb.x0 as f32 + 20.0, ((cb.y0 + cb.y1) / 2.0) as f32);
        h.input_mut().events.push(egui::Event::PointerMoved(cp));
        h.run_steps(2);
        h.input_mut().events.push(egui::Event::PointerButton { pos: cp, button: egui::PointerButton::Primary, pressed: true, modifiers: Default::default() });
        h.input_mut().events.push(egui::Event::PointerButton { pos: cp, button: egui::PointerButton::Primary, pressed: false, modifiers: Default::default() });
        h.run_steps(3);
        assert!(h.ctx.memory(|mm| mm.focused()).is_some(), "продовження можна виділяти: клік дає полю фокус");
        // довідки: чип мови закріплює чи відкріплює довідку під оригіналом, вікно керування показує список
        h.get_by_label("Довідка RU: відкріпити").click();
        h.run_steps(3);
        assert!(h.query_by_label_contains("Как выглядит быстрая выдержка").is_none(), "відкріплену мову не показано під оригіналом");
        h.get_by_label("Довідка RU: закріпити").click();
        h.run_steps(3);
        assert!(h.query_by_label_contains("Как выглядит быстрая выдержка").is_some(), "мову повернуто");
        h.get_by_label("Керувати довідковими мовами").click();
        h.run_steps(3);
        assert!(!h.query_all_by_label_contains("RU ·").collect::<Vec<_>>().is_empty(), "вікно перелічує додані мови");
        if let Some(dir) = std::env::var_os("TRANSLY_SHOTS").map(std::path::PathBuf::from) {
            std::fs::create_dir_all(&dir).unwrap();
            h.render().unwrap().save(dir.join("51-ref-manage.png")).unwrap();
        }
        h.state_mut().settings = None;
        h.run_steps(2);
        h.state_mut().st.remove_reference("ru");
        h.run_steps(2);
        assert!(h.state().st.reference_langs().is_empty(), "мову прибрано");
        if let Some(dir) = std::env::var_os("TRANSLY_SHOTS").map(std::path::PathBuf::from) {
            std::fs::create_dir_all(&dir).unwrap();
            h.render().unwrap().save(dir.join("41-note-continuation.png")).unwrap();
        }
        h.get_by_label("Переклад продовження опису").click();
        h.run_steps(2);
        h.get_by_label("Переклад продовження опису").type_text("Як виглядає швидка витримка?");
        h.run_steps(3);
        // збереження: при втраті фокуса (клік деінде) і при зміні рядка
        h.state_mut().st.row = Some(0);
        h.run_steps(3);
        assert_eq!(h.state().st.target_of(0, pos), "Як виглядає швидка витримка?", "переклад продовження збережено у рядку примітки");
        assert_eq!(h.state().st.target_of(0, r), "", "основний переклад не зачеплено");
    }

    /// Великі картинки в таблиці й плитках зменшуються (економія пам'яті: повна 1920×1080 — це ≈8 МБ двічі), а великий перегляд бере повний розмір.
    #[test]
    fn big_pictures_are_shrunk_for_tiles_and_full_size_only_in_the_viewer() {
        let base = std::env::temp_dir().join(format!("transly-ui-picthumb-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let root = base.join("MyGame");
        let data = root.join("data");
        std::fs::create_dir_all(&data).unwrap();
        std::fs::create_dir_all(root.join("img").join("pictures")).unwrap();
        std::fs::write(data.join("Items.json"), r#"[null,{"id":1,"name":"Potion","description":"Heals","iconIndex":0,"note":"<Picture: huge>"}]"#).unwrap();
        image::RgbaImage::from_pixel(1920, 1080, image::Rgba([30, 120, 200, 255])).save(root.join("img").join("pictures").join("huge.png")).unwrap();
        let mut app = App::default();
        app.st.open_game(&root).unwrap();
        let fi = app.st.file_names().iter().position(|n| n == "Items.json").unwrap();
        app.st.file = Some(fi);
        app.st.row = Some(0);
        let mut h = harness(app);
        h.run();
        h.run();
        let size = h.state().pic_tex.get("picture:huge").and_then(|t| t.as_ref()).map(|t| t.size()).expect("мініатюра є");
        assert_eq!(size, [384, 216], "мініатюра зменшена зі збереженням пропорцій");
        pick_mode(&mut h, "Редагування  (F2)");
        h.get_by_label_contains("Відкрити: Картинка · huge").click();
        h.run();
        h.run();
        let full = h.state().pic_full.as_ref().map(|(_, t)| t.size()).expect("повний розмір у перегляді");
        assert_eq!(full, [1920, 1080]);
        h.get_by_label("Закрити (Esc)").click();
        h.run();
        h.run();
        assert!(h.state().pic_full.is_none(), "повна текстура звільнена після закриття");
    }

    /// Картинки рядка: розділ «Картинки» справа вмикається сам, коли вибрано рядок із картинками; плитки-мініатюри перемикають прев'ю, у таблиці є колонка мініатюр,
    /// «⤢» відкриває повний екран, де стрілки листають, «+»/«−»/×N міняють масштаб, а Esc закриває.
    #[test]
    fn the_pictures_section_shows_the_row_pictures_and_opens_full_screen() {
        let base = std::env::temp_dir().join(format!("transly-ui-picsec-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let root = base.join("MyGame");
        let data = root.join("data");
        std::fs::create_dir_all(&data).unwrap();
        std::fs::create_dir_all(root.join("img").join("system")).unwrap();
        std::fs::create_dir_all(root.join("img").join("pictures")).unwrap();
        std::fs::write(data.join("Items.json"), r#"[null,{"id":1,"name":"Potion","description":"Heals","iconIndex":5,"note":"<Picture: big>"},{"id":2,"name":"Stick","description":"A stick","iconIndex":0,"note":""}]"#).unwrap();
        image::RgbaImage::from_pixel(512, 64, image::Rgba([200, 30, 30, 255])).save(root.join("img").join("system").join("IconSet.png")).unwrap();
        image::RgbaImage::from_pixel(96, 54, image::Rgba([30, 120, 200, 255])).save(root.join("img").join("pictures").join("big.png")).unwrap();
        let mut app = App::default();
        app.st.open_game(&root).unwrap();
        let fi = app.st.file_names().iter().position(|n| n == "Items.json").unwrap();
        let potion = (0..app.st.row_count(fi)).find(|r| app.st.source_of(fi, *r) == "Potion").unwrap();
        let stick = (0..app.st.row_count(fi)).find(|r| app.st.source_of(fi, *r) == "Stick").unwrap();
        assert!(app.st.file_has_pics(fi), "довідник предметів має мініатюри");
        app.st.file = Some(fi);
        app.st.row = Some(potion);
        let mut h = harness(app);
        h.run();
        h.run();
        // у таблиці світлина рядка сама є прапорцем вибору: клацання по ній позначає рядок (окремої колонки мініатюр нема)
        h.get_by_label(&format!("Вибрати рядок {}", potion + 1)).click();
        h.run();
        assert!(h.state().checked.1.contains(&potion), "світлина-прапорець позначила рядок");
        // правої вкладки «Картинки» більше нема: картинки рядка вбудовано в «Редагування»
        assert!(h.query_by_label("Права панель: Картинки рядка: іконка, обличчя, ворог, картинка").is_none(), "вкладки «Картинки» немає");
        pick_mode(&mut h, "Редагування  (F2)");
        h.run();
        h.run();
        // у «Редагуванні» справа від полів — одне стале місце: перша картинка (з нотатки) велика, друга — в сітці мініатюр
        h.get_by_label_contains("Відкрити: Картинка · big");
        h.get_by_label_contains("Показати: Іконка 5");
        h.get_by_label("Наступна картинка рядка").click();
        h.run();
        h.run();
        assert_eq!(h.state().pic_sel, 1, "стрілка вибрала другу картинку");
        h.get_by_label_contains("Відкрити: Іконка 5");
        h.get_by_label_contains("Показати: Картинка · big").click();
        h.run();
        h.run();
        assert_eq!(h.state().pic_sel, 0, "клік по мініатюрі вибирає картинку");
        // клік по великій плитці відкриває повний екран: стрілки листають, масштаб змінюється, Esc закриває
        h.get_by_label_contains("Відкрити: Картинка · big").click();
        h.run();
        h.run();
        assert!(h.state().pic_view.is_some(), "перегляд відкрито");
        h.get_by_label("Наступна картинка").click();
        h.run();
        assert_eq!(h.state().pic_view.map(|v| v.idx), Some(1), "стрілка перейшла до наступної");
        h.get_by_label("×4").click();
        h.run();
        assert!((h.state().pic_view.unwrap().zoom - 4.0).abs() < 0.001);
        h.get_by_label("Вмістити").click();
        h.run();
        assert!(h.state().pic_view.unwrap().zoom <= 0.0);
        press(&mut h, egui::Modifiers::NONE, egui::Key::Escape);
        h.run();
        assert!(h.state().pic_view.is_none(), "Esc закрив перегляд");
        // рядок без картинок: розділ це пояснює
        h.state_mut().st.row = Some(stick);
        h.run();
        h.run();
        assert!(h.state().st.pics_of(fi, stick).is_empty());
    }

    /// Коли картинок рядка більше трьох, у ряду під плиткою третє місце — «+N», клік по якому відкриває перегляд на всі картинки.
    #[test]
    fn more_than_three_pictures_end_the_row_with_a_plus_n_slot() {
        let base = std::env::temp_dir().join(format!("transly-ui-picmore-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let root = base.join("MyGame");
        let data = root.join("data");
        std::fs::create_dir_all(&data).unwrap();
        std::fs::create_dir_all(root.join("img").join("pictures")).unwrap();
        std::fs::create_dir_all(root.join("img").join("system")).unwrap();
        std::fs::write(data.join("Items.json"), r#"[null,{"id":1,"name":"Potion","description":"Heals","iconIndex":3,"note":"<Picture: a><Picture: b><Picture: c><Picture: d>"}]"#).unwrap();
        image::RgbaImage::from_pixel(512, 64, image::Rgba([200, 30, 30, 255])).save(root.join("img").join("system").join("IconSet.png")).unwrap();
        for n in ["a", "b", "c", "d"] {
            image::RgbaImage::from_pixel(48, 32, image::Rgba([30, 120, 200, 255])).save(root.join("img").join("pictures").join(format!("{n}.png"))).unwrap();
        }
        let mut app = App::default();
        app.st.open_game(&root).unwrap();
        let fi = app.st.file_names().iter().position(|n| n == "Items.json").unwrap();
        app.st.file = Some(fi);
        app.st.row = Some(0);
        app.focus = true;
        let mut h = harness(app);
        h.run();
        h.run();
        h.get_by_label_contains("Відкрити: Картинка · a");
        h.get_by_label_contains("Показати: Картинка · a");
        h.get_by_label_contains("Показати: Картинка · b");
        assert!(h.query_by_label_contains("Показати: Картинка · c").is_none(), "третє місце віддано «+N»");
        h.get_by_label("Ще картинок: 3").click();
        h.run();
        h.run();
        assert_eq!(h.state().pic_view.map(|v| v.idx), Some(2), "перегляд відкрито на третій картинці");
    }

    #[test]
    fn message_codes_are_shown_the_way_the_game_window_shows_them() {
        let data = game("gamecodes");
        let mut app = App::default();
        app.st.open_game(&data).unwrap();
        let ctx = egui::Context::default();
        let font = FontId::proportional(15.0);
        let (job, slots) = app.game_layout(&ctx, r"\C[2]Увага!\C[0] \N[1], йди\.\! далі \V[3] \ ", false, &font, 4.0, 300.0);
        let text: String = job.sections.iter().map(|s| &job.text[s.byte_range.clone()]).collect::<Vec<_>>().concat();
        assert_eq!(text, r"Увага! Hero, йди далі \V[3] \ ", "імена підставлено, коди часу прибрано, інші коди лишились");
        assert_eq!(job.sections[0].format.color, Color32::from_rgb(0xff, 0x78, 0x4c), r"\C[2] фарбує текст");
        assert_eq!(job.sections[1].format.color, Color32::WHITE, r"\C[0] повертає колір");
        assert!(slots.is_empty(), "без IconSet.png піктограм немає");
        // форми за родом: чоловіча й жіноча
        let (m, _) = app.game_layout(&ctx, r"Я \SEX[мав|мала] піти", false, &font, 4.0, 300.0);
        let (f, _) = app.game_layout(&ctx, r"Я \SEX[мав|мала] піти", true, &font, 4.0, 300.0);
        assert_eq!(m.text, "Я мав піти");
        assert_eq!(f.text, "Я мала піти");
        let _ = std::fs::remove_dir_all(data.parent().unwrap().parent().unwrap());
    }

    /// `\}` зменшує шрифт (28 → 16), `\{` повертає; піктограма, якої немає в грі (прозорий «відступ»), лишає порожнє місце, а не код.
    #[test]
    fn font_steps_and_blank_icons_follow_the_game_window() {
        let data = game("gamesteps");
        let mut app = App::default();
        app.st.open_game(&data).unwrap();
        let ctx = egui::Context::default();
        let font = FontId::proportional(14.0);
        let (job, slots) = app.game_layout(&ctx, r"\>\i[1005]\}ОЗОРЕЦЬ\{\< «Та ніхто»", false, &font, 4.0, 300.0);
        assert!(slots.is_empty(), "картинки немає — слот не малюється");
        assert!(!job.text.contains("\\i"), "код піктограми не показується");
        let sizes: Vec<f32> = job.sections.iter().map(|s| s.format.font_id.size).collect();
        assert!(sizes.len() >= 3, "{sizes:?}");
        assert!(sizes[0] < 14.0 || sizes[1] < 14.0, "ім'я після скорочення дрібніше: {sizes:?}");
        assert!((sizes[sizes.len() - 1] - 14.0).abs() < 0.01, "після збільшення знову звичайний розмір: {sizes:?}");
        let _ = std::fs::remove_dir_all(data.parent().unwrap().parent().unwrap());
    }

    /// Рядок-«підпис» з іменем (`\>…\<`) і текст під ним — два рядки вікна гри: перенос після підпису зберігається.
    #[test]
    fn a_line_break_after_the_name_tag_is_kept() {
        let data = game("nametag");
        let mut app = App::default();
        app.st.open_game(&data).unwrap();
        let ctx = egui::Context::default();
        let font = FontId::proportional(14.0);
        let (job, _) = app.game_layout(&ctx, "\\>\\}ОЗОРЕЦЬ\\{\\<\n«Та ніхто»\nдругий рядок", false, &font, 4.0, 300.0);
        assert_eq!(job.text, "ОЗОРЕЦЬ\n«Та ніхто»\nдругий рядок", "перенос після підпису лишається, як у грі");
        let _ = std::fs::remove_dir_all(data.parent().unwrap().parent().unwrap());
    }

    /// Поле показує «як у грі» лише тоді, коли в тексті є коди чи форми за родом.
    #[test]
    fn only_texts_with_codes_or_gender_forms_get_the_game_look() {
        let mut app = App::default();
        let ctx = egui::Context::default();
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            assert!(app.game_field_job(ctx, "Просто текст", 15.0).is_some(), "шрифт гри й обмежувачі — у кожного рядка з текстом");
            assert!(app.game_field_job(ctx, "  ", 15.0).is_none(), "порожній рядок без макета");
            assert!(app.game_field_job(ctx, r"\C[2]Колір\C[0]", 15.0).is_some());
            assert!(app.game_field_job(ctx, "пішов|пішла", 15.0).is_some());
            assert!(app.game_field_job(ctx, r"Стій\| ось", 15.0).is_some(), "будь-який керівний код");
        });
    }

    /// Шрифт гри береться з `fonts/gamefont.css` (TTF/OTF), WOFF пропускається.
    #[test]
    fn the_game_font_is_read_from_the_game_css() {
        let data = game("gamefont");
        let root = data.parent().unwrap().to_path_buf();
        let fonts = root.join("www").join("fonts");
        std::fs::create_dir_all(&fonts).unwrap();
        std::fs::write(fonts.join("gamefont.css"), "@font-face {\n  font-family: GameFont;\n  src: url(\"a.woff\"), url(\"my-font.ttf\");\n}\n").unwrap();
        std::fs::write(fonts.join("my-font.ttf"), b"FAKE-TTF").unwrap();
        let mut app = App::default();
        app.st.open_game(&root).unwrap();
        let (name, bytes) = app.st.game_font().expect("шрифт знайдено");
        assert_eq!(name, "my-font.ttf");
        assert_eq!(bytes, b"FAKE-TTF");
        let _ = std::fs::remove_dir_all(root.parent().unwrap());
    }

    /// Літер, яких немає в шрифті гри (кирилиця), гра бере зі стандартного шрифту із засічками, а не з Inter: ширина літер і переноси мають збігатися.
    #[test]
    fn the_game_look_falls_back_to_a_serif_font_for_missing_letters() {
        if super::theme::system_serif_for_tests().is_none() {
            return; // у системі немає шрифту із засічками (CI без шрифтів) — перевіряти нема чого
        }
        let ctx = egui::Context::default();
        super::theme::set_game_font(&ctx, None);
        let mut widths = (0.0, 0.0);
        for _ in 0..2 {
            // нові шрифти egui застосовує з наступного кадру
            let _ = ctx.run(Default::default(), |ctx| {
                let game = super::theme::game_font(ctx, 28.0);
                widths = ctx.fonts(|f| (f.glyph_width(&game, 'Ч'), f.glyph_width(&egui::FontId::proportional(28.0), 'Ч')));
            });
        }
        assert!(widths.0 > 0.0 && (widths.0 - widths.1).abs() > 0.5, "кирилиця «як у грі» — не Inter: {widths:?}");
    }

    /// «Як у грі» щоразу показує то чоловічу, то жіночу форму (чергуються самі).
    #[test]
    fn the_auto_mode_alternates_the_form_over_time() {
        let app = App::default();
        let ctx = egui::Context::default();
        let mut seen = std::collections::BTreeSet::new();
        for k in 0..8 {
            let input = egui::RawInput { time: Some(k as f64 * 1.3), ..Default::default() };
            let _ = ctx.run(input, |ctx| {
                seen.insert(app.preview_is_female(ctx));
            });
        }
        assert_eq!(seen.len(), 2, "за кілька секунд були обидві форми");
    }

    /// Перевірка на справжній грі (нічого не пише в теку гри й проєкт): `TRANSLY_GAME=<тека> cargo test -p transly-app --release real_game_deep -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn real_game_deep() {
        use std::time::Instant;
        let Some(dir) = std::env::var_os("TRANSLY_GAME").map(std::path::PathBuf::from) else { return };
        let t0 = Instant::now();
        let mut app = App::default();
        app.st.open_game(&dir).unwrap();
        let names = app.st.file_names();
        let total: usize = (0..names.len()).map(|f| app.st.row_count(f)).sum();
        println!("ВІДКРИТО: {} файлів, {total} рядків за {:.1} с", names.len(), t0.elapsed().as_secs_f32());
        println!("  примітка відкриття: {:?}", app.st.last_note);
        println!("  проєкт: терміни {}, прогрес {:?}", app.st.terms().len(), app.st.progress());
        // найбільший файл і мапа
        let big = (0..names.len()).max_by_key(|f| app.st.row_count(*f)).unwrap();
        let map = (0..names.len()).filter(|f| names[*f].starts_with("Map")).max_by_key(|f| app.st.row_count(*f)).unwrap();
        println!("  найбільший файл {} ({}), найбільша мапа {} ({})", names[big], app.st.row_count(big), names[map], app.st.row_count(map));
        // вікно в усіх режимах
        app.st.file = Some(map);
        app.st.row = Some(0);
        let mut h = harness(app);
        let frame = |h: &mut Harness<'static, App>, label: &str| {
            h.run();
            let t = Instant::now();
            for _ in 0..3 {
                h.run();
            }
            println!("  кадр «{label}» (усталений, середній): {:.0} мс", t.elapsed().as_secs_f32() * 1000.0 / 3.0);
        };
        frame(&mut h, "таблиця");
        h.state_mut().focus = true;
        frame(&mut h, "редагування");
        h.state_mut().focus = false;
        h.state_mut().scene_mode = true;
        frame(&mut h, "сцена");
        h.state_mut().scene_mode = false;
        let sc = h.state().st.scenes_list(map);
        println!("  сцен у мапі: {}, перша: {:?}", sc.len(), sc.first());
        // пошук, черги, QA
        let t = Instant::now();
        let hits = h.state().st.search_unified(&state::SearchQuery { text: "the".into(), ..Default::default() }, false);
        println!("  пошук «the»: {} збігів за {:.0} мс", hits.rows_total, t.elapsed().as_secs_f32() * 1000.0);
        for kind in transly_core::queue::QueueKind::ALL {
            let t = Instant::now();
            let msg = h.state_mut().st.jump_queue(kind, true);
            println!("  перехід «{}»: {msg} ({:.0} мс)", kind.label().1, t.elapsed().as_secs_f32() * 1000.0);
        }
        let t = Instant::now();
        let issues = h.state().st.file_issues(big).len();
        println!("  QA найбільшого файлу: {issues} приміток за {:.0} мс", t.elapsed().as_secs_f32() * 1000.0);
        let t = Instant::now();
        let mine = loop {
            let (list, running) = h.state().st.mine_cards();
            if !running {
                break list;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        };
        println!("  конструкції: {} пропозицій за {:.1} с", mine.len(), t.elapsed().as_secs_f32());
        let cands = h.state().st.plugin_candidates();
        println!("  команд плагінів з текстом: {:?}", cands.iter().take(6).map(|c| (c.name.clone(), c.with_text, c.likely)).collect::<Vec<_>>());
        // назви з гри й нитки на реальному рядку
        let t = Instant::now();
        let mut with_names = 0;
        for r in 0..h.state().st.row_count(map).min(400) {
            if !h.state().st.game_names_in(map, r).is_empty() {
                with_names += 1;
            }
        }
        println!("  назви з гри знайдено у {with_names} з 400 рядків мапи за {:.0} мс", t.elapsed().as_secs_f32() * 1000.0);
        // картинки: герої й предмети
        for f in ["Actors.json", "Items.json", "Enemies.json"] {
            if let Some(fi) = h.state().st.file_names().iter().position(|n| n == f) {
                let n = (0..h.state().st.row_count(fi)).filter(|r| !h.state().st.pics_of(fi, *r).is_empty()).count();
                let with_file = (0..h.state().st.row_count(fi)).filter(|r| h.state().st.pics_of(fi, *r).iter().any(|p| match p {
                    state::Pic::Icon { .. } => h.state().st.game_image("img/system/IconSet.png").is_some(),
                    state::Pic::Face { name, .. } => h.state().st.game_image(&format!("img/faces/{name}.png")).is_some(),
                    state::Pic::Enemy { name, .. } => h.state().st.game_image(&format!("img/enemies/{name}.png")).is_some() || h.state().st.game_image(&format!("img/sv_enemies/{name}.png")).is_some(),
                    state::Pic::Picture { .. } => false,
                })).count();
                println!("  {f}: рядків із картинкою {n}, з них файл знайдено {with_file}");
            }
        }
        // збірка в пам'яті (нічого не пишеться): скільки рядків піде в гру
        let choice = state::BuildChoice { only_approved: false, include_drafts: true, block_errors: false };
        match h.state().st.build_preview(&choice) {
            Ok((a, b, c)) => println!("  збірка (перегляд): у грі {a}, поза збіркою {b}, {c}"),
            Err(e) => println!("  збірка (перегляд): {e}"),
        }
        let rss = std::process::Command::new("powershell").args(["-NoProfile", "-Command", &format!("(Get-Process -Id {}).WorkingSet64", std::process::id())]).output().map(|o| String::from_utf8_lossy(&o.stdout).trim().parse::<f64>().unwrap_or(0.0) / 1048576.0).unwrap_or(0.0);
        println!("  підсумок: {:.1} с, пам'ять {rss:.0} МБ", t0.elapsed().as_secs_f32());
    }

    #[test]
    fn the_mode_switch_changes_the_layout_and_back() {
        let data = game("focus");
        let mut app = App::default();
        app.st.open_game(&data).unwrap();
        let mut h = harness(app);
        h.run();
        assert!(!h.state().focus);
        pick_mode(&mut h, "Редагування  (F2)");
        assert!(h.state().focus);
        pick_mode(&mut h, "Сцена  (F3)");
        assert!(h.state().scene_mode && !h.state().focus);
        pick_mode(&mut h, "Таблиця  (F1)");
        assert!(!h.state().focus && !h.state().scene_mode);
    }

    /// Вікна налаштувань — як у вебі: «Налаштування проєкту» зі сторінками «Назва й вигляд», «Гілки»…, «Налаштування» з пошуком і групами; «Зберегти / Застосувати / Скасувати».
    #[test]
    fn the_settings_windows_have_pages_and_save_like_the_web_ones() {
        let data = game("settings");
        let mut app = App::default();
        app.st.open_game(&data).unwrap();
        let mut h = harness(app);
        h.run();
        h.get_by_label_contains("MyGame").click();
        h.run();
        h.get_by_label("Налаштування проєкту…").click();
        h.run();
        h.get_by_label("Налаштування проєкту");
        for page in ["Назва й вигляд", "Гілки", "Папка гри", "Файл", "Мови", "Однакові рядки", "Правила QA", "Перенесення рядків", "Імпорт глосарію", "Імпорт пам’яті перекладів", "GitHub", "Небезпечна зона"] {
            h.get_by_label(page);
        }
        // загальне («Ваше ім'я», вікно, оновлення, сервер) у проєкті не лежить
        assert!(h.query_by_label("Хто перекладає").is_none() && h.query_by_label("Власний сервер").is_none() && h.query_by_label("Оновлення застосунку").is_none());
        h.get_by_label("Гілки").click();
        h.run();
        h.get_by_label("+ Нова гілка…");
        assert_eq!(h.state().nav_proj.cur, "branches");
        // «Правила QA»: найдовший рядок і прапорець правляться тут, і «Зберегти» записує їх у проєкт
        h.get_by_label("Правила QA").click();
        h.run();
        let before = h.state().st.settings_view().unwrap().block_errors;
        h.get_by_label("Не надсилати рядок із помилкою QA").click();
        h.run();
        assert!(h.state().settings.as_ref().unwrap().block_errors != h.state().st.settings_view().unwrap().block_errors, "зміна чекає на «Застосувати»");
        h.get_all_by_label("Зберегти").last().unwrap().click();
        h.run();
        assert!(h.state().settings.is_none());
        assert_eq!(h.state().st.settings_view().unwrap().block_errors, !before, "«Зберегти» записало прапорець у проєкт");
        // «Налаштування»: дерево з пошуком; лише загальне; «Застосувати» мертва, поки нема змін
        h.state_mut().app_set = h.state().st.settings_view();
        h.run();
        h.get_by_label("Налаштування");
        h.get_by_label("Пошук налаштувань");
        for page in ["Загальні", "Вигляд", "Розширення", "Оновлення застосунку", "Власний сервер"] {
            h.get_by_label(page);
        }
        for page in ["Правила QA", "Імпорт глосарію", "GitHub", "Небезпечна зона", "Гра і мови", "Папка гри"] {
            assert!(h.query_by_label(page).is_none(), "«{page}» — сторінка проєкту, у загальних її немає");
        }
        h.get_by_label("Хто перекладає").click();
        h.get_by_label("Хто перекладає").type_text("Артем");
        h.run();
        h.get_all_by_label("Зберегти").last().unwrap().click();
        h.run();
        assert!(h.state().app_set.is_none());
        assert!(h.state().st.settings_view().unwrap().who.ends_with("Артем"), "ім'я записано: {:?}", h.state().st.settings_view().map(|v| v.who));
        // пошук залишає лише збіги й переходить до першого з них
        h.state_mut().app_set = h.state().st.settings_view();
        h.run();
        h.get_by_label("Пошук налаштувань").click();
        h.get_by_label("Пошук налаштувань").type_text("сервер");
        h.run();
        h.run();
        assert_eq!(h.state().nav_app.cur, "server");
        assert!(h.query_by_label("Оновлення застосунку").is_none(), "решта сторінок сховалась");
        // Esc із незмінним станом закриває
        press(&mut h, egui::Modifiers::NONE, egui::Key::Escape);
        h.run();
        assert!(h.state().app_set.is_none());
    }

    /// Сторінка «Розширення»: вбудовані плагіни видно з назвою, станом і кнопкою «Вимкнути»; вимкнення й увімкнення працює, вбудований не видаляється.
    #[test]
    fn the_extensions_page_lists_and_toggles_plugins() {
        let data = game("ext");
        let mut app = App::default();
        app.st.open_game(&data).unwrap();
        app.app_set = app.st.settings_view();
        app.nav_app.cur = "ext";
        let rows = app.st.host.rows();
        assert!(rows.iter().any(|r| r.builtin), "є вбудовані плагіни");
        let first = rows.iter().find(|r| r.builtin && r.enabled).expect("увімкнений вбудований").id.clone();
        let mut h = harness(app);
        h.run();
        h.run();
        h.get_by_label("Встановити з теки…");
        h.get_by_label("Встановити з файлу…");
        assert!(h.query_by_label("Видалити").is_none(), "вбудований не видаляється");
        h.get_all_by_label("Вимкнути").next().expect("кнопка «Вимкнути»").click();
        h.run();
        assert!(h.state().st.host.rows().iter().any(|r| !r.enabled), "один із плагінів вимкнено");
        h.get_all_by_label("Увімкнути").next().expect("кнопка «Увімкнути»").click();
        h.run();
        assert!(h.state().st.host.rows().iter().any(|r| r.id == first && r.enabled || r.id != first));
    }

    /// Групи дерева складаються й розкриваються кліком по заголовку, в обох вікнах однаково; сторінки мають піктограми.
    #[test]
    fn the_groups_of_both_settings_trees_fold() {
        let data = game("fold");
        let mut app = App::default();
        app.st.open_game(&data).unwrap();
        app.settings = app.st.settings_view();
        let mut h = harness(app);
        h.run();
        h.run();
        h.get_by_label("Правила QA");
        h.get_by_label("Перевірка").click();
        h.run();
        assert!(h.query_by_label("Правила QA").is_none() && h.query_by_label("Перенесення рядків").is_none(), "згорнуту групу сховано");
        h.get_by_label("Назва й вигляд");
        h.get_by_label("Перевірка").click();
        h.run();
        h.get_by_label("Правила QA");
        // у загальних те саме
        h.state_mut().settings = None;
        h.state_mut().app_set = h.state().st.settings_view();
        h.run();
        h.run();
        h.get_by_label("Оновлення застосунку");
        h.get_by_label("Застосунок").click();
        h.run();
        assert!(h.query_by_label("Оновлення застосунку").is_none());
        h.get_by_label("Синхронізація");
        // кожна сторінка має піктограму
        let icons = |g: &[stshell::Group]| g.iter().all(|(_, p)| p.iter().all(|(_, _, i)| !i.is_empty()));
        assert!(icons(App::PROJECT_PAGES) && icons(App::APP_PAGES));
    }

    /// Сторінки не повторюються: кожне налаштування лежить в одному вікні (проєкт — у проєкті, застосунок — у загальних).
    #[test]
    fn project_and_general_settings_do_not_share_pages() {
        let ids = |g: &[stshell::Group]| g.iter().flat_map(|(_, p)| p.iter().map(|(i, _, _)| *i)).collect::<std::collections::HashSet<_>>();
        let (p, a) = (ids(App::PROJECT_PAGES), ids(App::APP_PAGES));
        // «look» названо однаково, але в проєкті це «Назва й вигляд», а в загальних — «Вигляд» вікна: різні сторінки; решта не збігається
        let shared: Vec<_> = p.intersection(&a).collect();
        assert_eq!(shared, vec![&"look"], "спільний лише ідентифікатор look (різний зміст): {shared:?}");
        let titles = |g: &[stshell::Group]| g.iter().flat_map(|(_, p)| p.iter().map(|(_, t, _)| *t)).collect::<std::collections::HashSet<_>>();
        assert!(titles(App::PROJECT_PAGES).is_disjoint(&titles(App::APP_PAGES)), "назви сторінок не повторюються");
    }

    /// «Скинути проєкт»: перший клік зводить кнопку («Так, видалити…»), другий (за 1,2 с…6 с) стирає переклад, назва й колір лишаються.
    #[test]
    fn resetting_the_project_asks_twice_and_keeps_the_look() {
        let data = game("reset");
        let mut app = App::default();
        app.st.open_game(&data).unwrap();
        app.st.edit(0, 0, "Герой");
        let mut v = app.st.settings_view().unwrap();
        v.title = "Моя назва".into();
        v.name_from = "custom".into();
        app.st.apply_settings(&v);
        assert_eq!(app.st.progress().draft, 1);
        app.settings = app.st.settings_view();
        app.nav_proj.cur = "danger";
        let mut h = harness(app);
        h.run();
        h.get_by_label("Скинути проєкт…").click();
        h.run();
        h.get_by_label("Так, видалити весь переклад");
        assert!(h.state().reset_arm.is_some());
        // надто швидкий другий клік (до 1,2 с) нічого не робить
        h.get_by_label("Так, видалити весь переклад").click();
        h.run();
        assert_eq!(h.state().st.progress().draft, 1, "швидкий клік не стирає");
        // після паузи — стирає
        h.state_mut().reset_arm = Some(std::time::Instant::now() - std::time::Duration::from_millis(2000));
        h.run();
        h.get_by_label("Так, видалити весь переклад").click();
        h.run();
        assert_eq!(h.state().st.progress().draft, 0, "переклад скинуто");
        assert_eq!(transly_core::projname::project_title(h.state().st.project.as_ref().unwrap()), "Моя назва", "назва лишилась");
        assert!(h.state().settings.is_none());
    }

    /// Налаштування проєкту — вигляд: звідки назва, свої літери значка, колір акценту (готові відтінки й повзунок); колір пробується одразу, «Скасувати» його повертає,
    /// «Зберегти» записує назву, літери й колір у проєкт.
    #[test]
    fn the_project_settings_set_the_name_icon_and_accent() {
        let data = game("look");
        let mut app = App::default();
        app.st.open_game(&data).unwrap();
        let title = |app: &App| transly_core::projname::project_title(app.st.project.as_ref().unwrap());
        assert_eq!(title(&app), "MyGame", "назва береться з папки гри");
        let own_hue = theme::project_hue("MyGame", None);
        let mut h = harness(app);
        h.state_mut().settings = h.state().st.settings_view();
        h.run();
        // картка-перегляд показує те, що буде в шапці
        h.get_by_label("Проєкт: MyGame");
        assert_eq!(h.state().st.settings_preview(h.state().settings.as_ref().unwrap()).2, own_hue);
        // готовий відтінок пробується одразу (тут — у перегляді, кольори застосунку йдуть за ним у `frame`)
        h.get_by_label("Відтінок 305°").click();
        h.run();
        assert_eq!(h.state().settings.as_ref().unwrap().hue, Some(305));
        assert_eq!(h.state().st.settings_preview(h.state().settings.as_ref().unwrap()).2, 305);
        // «Скасувати» нічого не записує
        h.get_by_label("Скасувати").click();
        h.run();
        assert!(h.state().settings.is_none());
        assert!(h.state().st.project.as_ref().unwrap().settings.get("hue").is_none());
        // своя назва, свої літери й відтінок: «Зберегти» записує їх
        h.state_mut().settings = h.state().st.settings_view();
        h.run();
        h.get_by_label("Відтінок 305°").click();
        h.run();
        h.get_by_label("Назва, написана вручну").click();
        h.get_by_label("Назва, написана вручну").type_text("Покинута хатина");
        h.run();
        h.get_by_label("Літери значка").click();
        h.get_by_label("Літери значка").type_text("пх");
        h.run();
        assert_eq!(h.state().settings.as_ref().unwrap().name_from, "custom", "текст у полі обирає «Своя назва»");
        h.get_by_label("Проєкт: Покинута хатина");
        h.get_by_label("Зберегти").click();
        h.run();
        let st = &h.state().st;
        assert_eq!(transly_core::projname::project_title(st.project.as_ref().unwrap()), "Покинута хатина");
        assert_eq!(transly_core::projname::icon_letters(st.project.as_ref().unwrap()), "ПХ");
        assert_eq!(st.project.as_ref().unwrap().settings.get("hue").and_then(|v| v.as_u64()), Some(305));
        // «Як за назвою» повертає колір за назвою, а джерело «З папки гри» — назву з папки
        let mut v = h.state().st.settings_view().unwrap();
        v.hue = None;
        v.name_from = "folder".into();
        v.title.clear();
        v.icon_text.clear();
        h.state_mut().st.apply_settings(&v);
        let p = h.state().st.project.as_ref().unwrap();
        assert_eq!(transly_core::projname::project_title(p), "MyGame");
        assert!(["hue", "title", "iconText", "nameFrom"].iter().all(|k| p.settings.get(*k).is_none()), "типове не пишеться: {:?}", p.settings);
    }

    #[test]
    fn typing_a_translation_and_sending_updates_progress() {
        let data = game("send");
        let mut app = App::default();
        app.st.open_game(&data).unwrap();
        app.st.row = Some(0);
        let mut h = harness(app);
        h.run();
        h.state_mut().focus = true;
        h.state_mut().rail = 1;
        h.state_mut().draft = "Герой".into();
        h.state_mut().draft_for = Some((0, 0));
        h.run();
        // кнопка «Надіслати» є і в панелі інструментів, і в редакторі
        h.get_all_by_label("Надіслати на вичитку").last().unwrap().click();
        h.run();
        assert_eq!(h.state().st.progress().sent, 1);
        assert_eq!(h.state().message, "Надіслано");
    }

    /// «Робоче вікно» (`html[data-pane]`): остання панель, куди клацнули; кнопка смужки зліва вмикає своє вікно.
    #[test]
    fn the_working_pane_follows_the_last_click() {
        let data = game("panes");
        let mut app = App { right_secs: [[true, false, false, false]; 2], ..App::default() };
        app.st.open_game(&data).unwrap();
        app.st.row = Some(0);
        let mut h = harness(app);
        h.state_mut().focus = true;
        h.state_mut().rail = 1;
        h.run();
        h.run();
        let click = |h: &mut Harness<'static, App>, x: f32, y: f32| {
            let p = pos2(x, y);
            h.input_mut().events.push(egui::Event::PointerMoved(p));
            for pressed in [true, false] {
                h.input_mut().events.push(egui::Event::PointerButton { pos: p, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE });
            }
            h.run();
            h.run();
        };
        assert_eq!(h.state().pane, Pane::Centre, "спершу працюємо в центрі");
        click(&mut h, 150.0, 600.0);
        assert_eq!(h.state().pane, Pane::Rows);
        click(&mut h, 1100.0, 600.0);
        assert_eq!(h.state().pane, Pane::Right);
        click(&mut h, 650.0, 600.0);
        assert_eq!(h.state().pane, Pane::Centre);
        // кнопка смужки «Файли гри» додає вікно файлів до рядків (як `split` у вебі), і працюємо в ньому
        h.get_by_label("Панель: Файли гри").click();
        h.run();
        assert_eq!((h.state().left_both, h.state().pane), (true, Pane::Files));
        // клік по нижній картці (рядки) вмикає її, по верхній — файли
        click(&mut h, 150.0, 700.0);
        assert_eq!(h.state().pane, Pane::Rows);
        click(&mut h, 150.0, 200.0);
        assert_eq!(h.state().pane, Pane::Files);
    }

    /// Довгий текст у таблиці переноситься, а рядок росте (було: фіксовані 36 px і обірваний текст); короткі рядки лишаються по 36, висоти запам'ятовуються.
    #[test]
    fn long_text_wraps_and_the_row_grows() {
        let base = std::env::temp_dir().join(format!("transly-app-wraprow-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let data = base.join("MyGame").join("data");
        std::fs::create_dir_all(&data).unwrap();
        let long = "The old village elder, who had lived there for more than eighty winters, slowly took his heavy woollen cloak off and carefully placed it over the back of the wooden chair beside the fire";
        std::fs::write(data.join("Items.json"), format!(r#"[null,{{"id":1,"name":"Sword","description":"{long}","note":""}},{{"id":2,"name":"Axe","description":"Short","note":""}}]"#)).unwrap();
        let mut app = App::default();
        app.st.open_game(&data).unwrap();
        app.st.file = Some(0);
        app.st.row = Some(0);
        let mut h = harness(app);
        h.run();
        h.run();
        h.run();
        let hs = h.state().grid_h.clone();
        // рядки файлу: 0 — name, 1 — description першого, 2 — name, 3 — description другого
        let ds: Vec<usize> = (0..hs.len()).filter(|i| h.state().st.source_of(0, *i) == long).collect();
        assert_eq!(ds.len(), 1, "довгий рядок знайдено");
        assert!(hs[ds[0]] >= 36.0 + 2.0 * 14.0 && hs[ds[0]] < 36.0 + 4.0 * 14.0, "довгий текст зайняв три рядки з «…», а не всі: {}", hs[ds[0]]);
        let short = (0..hs.len()).find(|i| h.state().st.source_of(0, *i) == "Short").unwrap();
        // висота рядка = 36 плюс залишок від міжрядкового інтервалу тексту 13 px (шкала тексту: основний 13)
        assert!((hs[short] - 36.0).abs() < 1.0, "короткий рядок лишився висотою ≈36: {}", hs[short]);
        // накопичені висоти сходяться з виміряними
        let pre = &h.state().grid_pre;
        let total = h.state().st.visible_len(0);
        let want: f32 = (0..total).map(|i| hs[h.state().st.visible_at(0, i).unwrap()]).sum();
        assert!((pre[total] - want).abs() < 0.5, "{} проти {}", pre[total], want);
        // знайти рядок за висотою
        assert_eq!(layout::row_at_y(pre, 0.0), 0);
        assert_eq!(layout::row_at_y(pre, pre[2] + 1.0), 2);
        assert_eq!(layout::row_at_y(pre, 1.0e9), total - 1);
        let _ = std::fs::remove_dir_all(&base);
    }

    /// Єдине поле заголовка таблиці: активні фільтри стоять у ньому мітками, «✕» знімає, «+ фільтр» відкриває вибір, текст шукає рядки.
    #[test]
    fn the_table_header_has_one_field_with_filter_tokens() {
        let data = game("tokens");
        let mut app = App { right_secs: [[true, false, false, false]; 2], ..App::default() };
        app.st.open_game(&data).unwrap();
        app.st.row = Some(0);
        let mut h = harness(app);
        h.run();
        h.run();
        assert!(h.query_by_label("Зняти фільтр: статус").is_none(), "спершу фільтрів немає");
        h.state_mut().st.filter = Filter::Untranslated;
        h.run();
        h.run();
        h.get_by_label("Зняти фільтр: статус").click();
        h.run();
        h.run();
        assert_eq!(h.state().st.filter, Filter::All, "мітку знято");
        h.state_mut().st.speaker_filter = Some("Герой".into());
        h.run();
        h.run();
        h.get_by_label("Зняти фільтр: мовець").click();
        h.run();
        h.run();
        assert_eq!(h.state().st.speaker_filter, None);
        // у вузькому вікні кілька міток стискаються в одну, ✕ знімає всі
        h.state_mut().st.filter = Filter::Draft;
        h.state_mut().st.speaker_filter = Some("Герой".into());
        h.run();
        h.run();
        h.get_by_label("Зняти фільтр: усі").click();
        h.run();
        h.run();
        assert_eq!((h.state().st.filter, h.state().st.speaker_filter.clone()), (Filter::All, None));
        // клік по полю відкриває його, текст шукає рядки
        h.state_mut().win_search[1] = true;
        h.state_mut().win_focus = Some(1);
        h.run();
        h.run();
        h.get_by_label("Пошук рядків таблиці").type_text("zzzz-no-such");
        h.run();
        h.run();
        assert_eq!(h.state().st.search, "zzzz-no-such");
        assert_eq!(h.state().st.visible_len(0), 0);
    }

    /// Ctrl+F відкриває пошук у вікні, де працюєте: у таблиці — поле заголовка, ліворуч — пошук потрібної картки (колонка відкривається, якщо її не було).
    #[test]
    fn ctrl_f_opens_the_search_of_the_working_window() {
        let data = game("ctrlf");
        let mut app = App::default();
        app.st.open_game(&data).unwrap();
        app.st.row = Some(0);
        let mut h = harness(app);
        h.run();
        h.run();
        let ctrl_f = |h: &mut Harness<'static, App>| {
            let mods = egui::Modifiers::COMMAND;
            h.input_mut().events.push(egui::Event::Key { key: egui::Key::F, physical_key: None, pressed: true, repeat: false, modifiers: mods });
            h.input_mut().events.push(egui::Event::Key { key: egui::Key::F, physical_key: None, pressed: false, repeat: false, modifiers: mods });
            h.run();
            h.run();
        };
        ctrl_f(&mut h);
        assert!(h.state().win_search[1], "у таблиці відкрито поле в заголовку");
        h.state_mut().win_search = [false; 3];
        h.state_mut().pane = Pane::Files;
        h.state_mut().left_open = false;
        ctrl_f(&mut h);
        assert!(h.state().win_search[0] && h.state().left_open, "пошук файлів, колонку відкрито");
    }

    /// Файли можна тримати разом із рядками (чи зі сценами): дві картки з однаковими заголовками; кнопки смужки вмикають і вимикають вікна по одному.
    #[test]
    fn files_share_the_left_column_with_rows_or_scenes() {
        let data = game("leftboth");
        let mut app = App::default();
        app.st.open_game(&data).unwrap();
        app.st.row = Some(0);
        let mut h = harness(app);
        h.state_mut().focus = true;
        h.state_mut().rail = 1;
        h.run();
        h.run();
        assert!(!h.state().left_both, "спершу одне вікно");
        h.get_by_label("Панель: Файли гри").click();
        h.run();
        h.run();
        assert!(h.state().left_both && h.state().left_is_both());
        // обидві картки мають заголовок із меню
        assert_eq!(h.get_all_by_label("Меню вікна «Файли гри»: пошук").count(), 1);
        assert_eq!(h.get_all_by_label("Меню вікна «Рядки»: пошук").count(), 1);
        // повторний клік по «Рядки» лишає самі файли, по «Файли» — самі рядки
        h.get_by_label("Панель: Рядки файлу").click();
        h.run();
        h.run();
        assert_eq!((h.state().left_both, h.state().rail), (false, 0));
        h.get_by_label("Панель: Рядки файлу").click();
        h.run();
        h.run();
        assert!(h.state().left_both, "знову разом");
        h.get_by_label("Панель: Файли гри").click();
        h.run();
        h.run();
        assert_eq!((h.state().left_both, h.state().rail), (false, 1));
        // таблиця не має рядків ліворуч: колонка там одна
        h.state_mut().focus = false;
        h.state_mut().left_both = true;
        h.run();
        h.run();
        assert!(!h.state().left_both && h.state().rail == 0, "у таблиці розділ рядків не потрібен");
    }

    /// Кнопка «Сцени файлу» є лише для файлу, де сцени є; з файлу без сцен колонка повертається до рядків.
    #[test]
    fn the_scenes_button_is_only_for_files_with_scenes() {
        let base = std::env::temp_dir().join(format!("transly-app-scbtn-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let data = base.join("MyGame").join("data");
        std::fs::create_dir_all(&data).unwrap();
        let cmd = |code: i64, p: &str| format!(r#"{{"code":{code},"indent":0,"parameters":[{p}]}}"#);
        let page = format!(r#"{{"conditions":{{}},"list":[{},{},{}],"trigger":0}}"#, cmd(101, r#""",0,0,2"#), cmd(401, r#""One line""#), cmd(0, ""));
        std::fs::write(data.join("Map001.json"), format!(r#"{{"displayName":"T","events":[null,{{"id":1,"name":"EV1","x":1,"y":1,"pages":[{page}]}}]}}"#)).unwrap();
        std::fs::write(data.join("Items.json"), r#"[null,{"id":1,"name":"Sword","description":"Sharp","note":""}]"#).unwrap();
        let mut app = App::default();
        app.st.open_game(&data).unwrap();
        let map = app.st.file_names().iter().position(|n| n == "Map001.json").unwrap();
        let items = app.st.file_names().iter().position(|n| n == "Items.json").unwrap();
        app.st.switch_file(map);
        app.st.row = Some(0);
        assert!(app.st.has_scenes(map), "у мапі є сцена: {:?}", app.st.scenes_list(map));
        assert_eq!(app.st.file, Some(map));
        let mut h = harness(app);
        h.state_mut().focus = true;
        h.state_mut().rail = 1;
        h.run();
        h.run();
        assert_eq!(h.get_all_by_label("Панель: Сцени файлу").count(), 1, "у мапі сцени є");
        h.state_mut().st.switch_file(items);
        h.state_mut().st.row = Some(0);
        h.run();
        h.run();
        assert_eq!(h.query_all_by_label("Панель: Сцени файлу").count(), 0, "у предметів сцен немає");
        let _ = std::fs::remove_dir_all(&base);
    }

    /// Пошук є в кожного вікна лівої колонки: у файлах — за назвою, у рядках — за текстом (те саме поле, що фільтр таблиці), у сценах — за назвою.
    #[test]
    fn every_left_window_has_a_search() {
        let data = game("leftsearch");
        let mut app = App::default();
        app.st.open_game(&data).unwrap();
        app.st.row = Some(0);
        let mut h = harness(app);
        h.state_mut().focus = true;
        h.state_mut().rail = 1;
        h.run();
        h.run();
        h.get_by_label("Меню вікна «Рядки»: пошук").click();
        h.run();
        h.get_by_label("Фільтр у списку  (Ctrl+F)").click();
        h.run();
        h.run();
        assert!(h.state().win_search[1], "поле пошуку рядків відкрито");
        h.get_by_label("Пошук рядків").type_text("zzzz-no-such-text");
        h.run();
        h.run();
        assert_eq!(h.state().st.search, "zzzz-no-such-text", "рядки шукають тим самим полем, що й таблиця");
        assert_eq!(h.state().st.visible_len(0), 0);
        h.state_mut().clear_win_search(1);
        h.run();
        assert!(h.state().st.visible_len(0) > 0 && !h.state().win_search[1]);
        // файли
        h.state_mut().rail = 0;
        h.state_mut().win_search[0] = true;
        h.state_mut().win_focus = Some(0);
        h.run();
        h.run();
        h.get_by_label("Пошук у файлах гри").type_text("zzzz-no-file");
        h.run();
        h.run();
        assert_eq!(h.state().win_q[0], "zzzz-no-file");
        assert!(h.query_by_label("Тека data").is_none(), "жодного файлу за таким пошуком");
    }

    /// Закрита колонка не лишає порожнього місця: полотно розтягується. Права — коли всі її розділи вимкнено, ліва — клік по активній кнопці смужки.
    #[test]
    fn closing_a_side_column_gives_its_room_to_the_canvas() {
        let data = game("closecols");
        let mut app = App { right_secs: [[true, false, false, false]; 2], ..App::default() };
        app.st.open_game(&data).unwrap();
        app.st.row = Some(0);
        let mut h = harness(app);
        h.run();
        h.run();
        let centre = |h: &Harness<'static, App>| h.ctx.data(|d| d.get_temp::<Rect>(egui::Id::new("pane-centre"))).unwrap().width();
        let w0 = centre(&h);
        h.state_mut().right_secs = [[false; 4]; 2];
        h.run();
        h.run();
        let w1 = centre(&h);
        assert!(w1 >= w0 + 350.0, "права колонка закрита: {w0} → {w1}");
        h.get_by_label("Панель: Файли гри").click();
        h.run();
        h.run();
        let w2 = centre(&h);
        assert!(!h.state().left_open && w2 >= w1 + 300.0, "ліва колонка закрита: {w1} → {w2}");
        // шлях із режимом лишається в заголовку полотна, що розтягнулось
        assert!(h.query_by_label("Вигляд: Таблиця, Редагування, Сцена").is_some());
        // клік по кнопці смужки знову відкриває ліву колонку
        h.get_by_label("Панель: Файли гри").click();
        h.run();
        h.run();
        assert!(h.state().left_open && centre(&h) < w2);
    }

    /// Tab вмикає клавіатурне кільце фокусу, клік вимикає; відкритий діалог гасить підсвітку вікон.
    #[test]
    fn tab_turns_the_keyboard_ring_on_and_a_dialog_puts_the_lights_out() {
        let data = game("kbring");
        let mut app = App::default();
        app.st.open_game(&data).unwrap();
        let mut h = harness(app);
        h.run();
        assert!(!h.state().kb_nav);
        press(&mut h, egui::Modifiers::NONE, egui::Key::Tab);
        h.run();
        assert!(h.state().kb_nav, "Tab вмикає кільце");
        let p = pos2(650.0, 600.0);
        h.input_mut().events.push(egui::Event::PointerMoved(p));
        h.input_mut().events.push(egui::Event::PointerButton { pos: p, button: egui::PointerButton::Primary, pressed: true, modifiers: egui::Modifiers::NONE });
        h.run();
        assert!(!h.state().kb_nav, "клік вимикає кільце");
        assert!(h.state().lit(Pane::Centre));
        h.state_mut().keys_win = true;
        assert!(!h.state().lit(Pane::Centre), "діалог гасить підсвітку");
        h.state_mut().keys_win = false;
        assert!(h.state().lit(Pane::Centre));
    }

    /// Ліва й права смужки мають першу кнопку на одному рівні з текстом заголовка картки (центр 58, 28×28); перемикач режимів — у верхній панелі,
    /// прикріплений до лівого верхнього кута полотна (x = межа полотна + 6) і не зсувається довгою назвою проєкту.
    #[test]
    fn the_side_rails_start_level_with_the_header_text() {
        let data = game("rails");
        let mut app = App::default();
        app.st.open_game(&data).unwrap();
        app.st.row = Some(0);
        let mut h = harness(app);
        h.run();
        for label in ["Панель: Файли гри", "Права панель: Історія рядка: хто, коли й що змінював"] {
            let r = h.get_by_label(label).bounding_box().unwrap();
            assert_eq!(((r.y0 + r.y1) / 2.0, r.x1 - r.x0, r.y1 - r.y0), (58.0, 28.0, 28.0), "{label}: {r:?}");
        }
        // бургер головного меню стоїть у верхній стрічці по центру її висоти (20)
        let menu = h.get_by_label("Головне меню").bounding_box().unwrap();
        assert_eq!((menu.y0 + menu.y1) / 2.0, 20.0, "{menu:?}");
        // довга назва проєкту скорочується, і шлях режиму в заголовку полотна лишається
        h.state_mut().st.project.as_mut().unwrap().name = "Дуже-дуже довга назва проєкту, що не вміщується".into();
        h.state_mut().st.project.as_mut().unwrap().settings.remove("folderName");
        h.run();
        pick_mode(&mut h, "Редагування  (F2)");
        h.run();
        assert!(h.state().focus && h.state().pane == Pane::Centre);
    }

    /// Нижня панель поля перекладу — єдина система (варіант Б): усі кнопки висотою 32, кнопка надсилання без повторів — 40×32.
    #[test]
    fn the_send_button_in_the_editor_is_40_by_32_in_the_unified_bottom_bar() {
        let data = game("sendsize");
        let mut app = App::default();
        app.st.open_game(&data).unwrap();
        app.st.row = Some(0);
        let mut h = harness(app);
        h.run();
        h.state_mut().focus = true;
        h.state_mut().rail = 1;
        h.state_mut().draft_for = Some((0, 0));
        h.run();
        let r = h.get_all_by_label("Надіслати на вичитку").last().unwrap().bounding_box().unwrap();
        assert_eq!(((r.x1 - r.x0).round(), (r.y1 - r.y0).round()), (40.0, 32.0), "{r:?}");
    }

    /// Кнопка «Коментувати» в полі обговорення — 36×36 (веб `.cm-bar .saveb`); палітра авторів — шість кольорів `colorOf` з `discuss.ts`.
    #[test]
    fn the_comment_button_is_36_by_36_and_authors_get_the_web_palette() {
        let data = game("cmsize");
        let mut app = App::default();
        app.st.open_game(&data).unwrap();
        app.st.row = Some(0);
        app.st.comment(0, 0, "Привіт");
        let mut h = harness(app);
        h.run();
        h.state_mut().focus = true;
        h.state_mut().rail = 1;
        h.state_mut().right_secs[1][2] = true;
        h.state_mut().draft_for = Some((0, 0));
        h.run();
        let r = h.get_by_label("Коментувати").bounding_box().unwrap();
        assert_eq!(((r.x1 - r.x0).round(), (r.y1 - r.y0).round()), (36.0, 36.0), "{r:?}");
        // значення з веба: colorOf('Ви') = COLORS[hash % 6]; хеш `h = h*31 + код` за модулем 2^32
        let web = |name: &str| -> usize { let mut hsh: u32 = 0; for u in name.encode_utf16() { hsh = hsh.wrapping_mul(31).wrapping_add(u32::from(u)); } hsh as usize % 6 };
        let pal = [(0x7a, 0x62, 0xd8), (0x3d, 0x8b, 0xd9), (0x2f, 0x9e, 0x7f), (0xc0, 0x80, 0x3a), (0xc2, 0x5b, 0x8a), (0x6f, 0x7f, 0x8c)];
        for n in ["Ви", "Хтось", "Artem", "Олена"] {
            let c = layout::who_color(n);
            assert_eq!((c.r(), c.g(), c.b()), pal[web(n)], "{n}");
        }
    }

    /// Екран «Глосарій»: «Усі поля…» відкриває повну форму запису у вікні (альтернативи, категорія, примітка, QA); «Скасувати» закриває.
    #[test]
    fn the_glossary_screen_opens_the_full_record_form() {
        let data = game("glpanel");
        let mut app = App::default();
        app.st.open_game(&data).unwrap();
        app.st.add_term("Hero", "Герой");
        warm_usage(&app);
        let mut h = harness(app);
        h.state_mut().lex_open = true;
        h.run();
        h.get_by_label_contains("Запис: Hero").click();
        h.run();
        h.run();
        assert!(h.state().gl_form.is_none());
        // «Усі поля…» відкриває форму цього запису
        h.get_by_label("Переклад запису");
        h.state_mut().lex_form_dlg = true;
        h.state_mut().gl_form = Some(glossary_panel::GlForm { was: Some("Hero".into()), en: "Hero".into(), uk: "Герой".into(), qa: true, ..Default::default() });
        h.run();
        h.run();
        h.get_by_label("Скасувати").click();
        h.run();
        h.run();
        assert!(h.state().gl_form.is_none() && !h.state().lex_form_dlg, "форму закрито");
    }


    /// Чипи глосарія «Рядки», «Пам’ять», «Розбіжності» відкривають свої списки (не заглушку).
    #[test]
    fn the_glossary_chips_rows_memory_and_differences_switch_the_list() {
        let data = game("glchips");
        let mut app = App::default();
        app.st.open_game(&data).unwrap();
        app.st.add_term("Hero", "Герой");
        warm_usage(&app);
        let mut h = harness(app);
        h.state_mut().lex_open = true;
        h.state_mut().lex_tab = 1;
        h.run();
        for (label, idx) in [("Рядки", 3), ("Пам’ять", 4), ("Розбіжності", 5)] {
            h.get_by_label(&format!("Вид записів: {label}")).click();
            h.run();
            h.run();
            assert_eq!(h.state().gl_show, idx, "{label}");
        }
        assert!(h.state().gl_mem_asked, "після «Пам’ять» лічильник пам’яті показується");
    }

    /// Протягування по стовпці номерів виділяє рядки від того, де натиснули, до того, що під вказівником; Ctrl додає до наявного; рух менший за поріг — лише клацання.
    #[test]
    fn dragging_over_the_number_column_selects_rows() {
        let data = game("dragsel");
        let mut app = App::default();
        app.st.open_game(&data).unwrap();
        app.st.row = Some(0);
        let mut h = harness(app);
        h.run();
        let mid = |h: &Harness<'static, App>, name: &str| {
            let b = h.get_by_label_contains(name).bounding_box().unwrap();
            (b.x0 as f32, ((b.y0 + b.y1) / 2.0) as f32)
        };
        let (x0, y_hero) = mid(&h, "Hero");
        let (_, y_mage) = mid(&h, "Mage");
        let (_, y_wise) = mid(&h, "Wise");
        let x = x0 + 17.0;
        let drag = |h: &mut Harness<'static, App>, from: f32, to: f32, mods: egui::Modifiers| {
            h.input_mut().modifiers = mods;
            h.input_mut().events.push(egui::Event::PointerMoved(pos2(x, from)));
            h.step();
            h.input_mut().events.push(egui::Event::PointerButton { pos: pos2(x, from), button: egui::PointerButton::Primary, pressed: true, modifiers: mods });
            h.step();
            // кадри тесту йдуть по чверті секунди, а клацання в egui — це натиск і відпускання за < 0,8 с: для малого руху проміжних кадрів немає
            let steps = if (to - from).abs() < 6.0 { 0 } else { 4 };
            for k in 1..=steps {
                h.input_mut().events.push(egui::Event::PointerMoved(pos2(x, from + (to - from) * k as f32 / steps as f32)));
                h.step();
            }
            h.input_mut().events.push(egui::Event::PointerButton { pos: pos2(x, to), button: egui::PointerButton::Primary, pressed: false, modifiers: mods });
            h.step();
            h.step();
            h.input_mut().modifiers = egui::Modifiers::NONE;
        };
        // від першого рядка до третього: 0, 1, 2 (4 рядки в файлі); смуга вибору лягає на шапку й таблицю не зсуває
        drag(&mut h, y_hero, y_mage, egui::Modifiers::NONE);
        let (_, y_after) = mid(&h, "Hero");
        assert_eq!(y_after, y_hero, "смуга «вибрано» не зсуває рядки");
        h.get_by_label("Скасувати вибір");
        h.get_by_label("З пам’яті вибрані");
        let mut got: Vec<usize> = h.state().checked.1.iter().copied().collect();
        got.sort();
        assert_eq!(got, [0, 1, 2], "{:?}", h.state().checked);
        // нове протягування без Ctrl замінює виділене, з Ctrl — додає
        drag(&mut h, y_wise, y_wise - 1.0, egui::Modifiers::NONE);
        let mut got: Vec<usize> = h.state().checked.1.iter().copied().collect();
        got.sort();
        assert_eq!(got, [0, 1, 2, 3], "рух менший за поріг — клацання: лише перемикає рядок, не замінює виділене: {:?}", h.state().checked);
        h.state_mut().checked.1.clear();
        drag(&mut h, y_hero, y_mage, egui::Modifiers::NONE);
        drag(&mut h, y_wise, y_wise + 20.0, egui::Modifiers::CTRL);
        let mut got: Vec<usize> = h.state().checked.1.iter().copied().collect();
        got.sort();
        assert_eq!(got, [0, 1, 2, 3], "з Ctrl додається до виділеного: {:?}", h.state().checked);
        assert!(h.state().drag_sel.is_none(), "відпустили — протягування скінчилось");
    }

    /// Біля верхнього й нижнього краю таблиці вона листається сама, тим швидше, чим ближче вказівник до краю (як у вебі: зона 48, крок 6 + до 30).
    #[test]
    fn the_table_scrolls_by_itself_near_its_edges_while_dragging() {
        let step = |y: f32| layout::drag_scroll_step(y, 100.0, 500.0);
        assert_eq!(step(300.0), None, "посередині таблиця стоїть");
        assert_eq!(step(452.0), None, "на межі зони ще стоїть");
        assert_eq!(step(476.0), Some(21.0), "половина зони — 6 + 15");
        assert_eq!(step(500.0), Some(36.0), "край — найшвидше");
        assert_eq!(step(560.0), Some(36.0), "за краєм швидкість не росте");
        assert_eq!(step(124.0), Some(-21.0));
        assert_eq!(step(100.0), Some(-36.0));
    }

    /// «З пам’яті» на вибраних рядках: порожній рядок отримує найближчий збіг (від 70 %) із пам’яті перекладів, переведений рядок не чіпається; дію можна скасувати.
    #[test]
    fn the_bulk_memory_button_fills_empty_selected_rows_from_the_memory() {
        let data = game("bulkmem");
        let mut app = App::default();
        app.st.open_game(&data).unwrap();
        app.st.import_memory("Mage\tМаг\nWise\tМудрий");
        let mage = app.st.views[0].units.iter().position(|u| u.source == "Mage").unwrap();
        let wise = app.st.views[0].units.iter().position(|u| u.source == "Wise").unwrap();
        let hero = app.st.views[0].units.iter().position(|u| u.source == "Hero").unwrap();
        app.st.edit(0, wise, "Мудрець");
        let rows: std::collections::HashSet<usize> = [mage, wise, hero].into_iter().collect();
        let msg = app.st.bulk_memory(0, &rows);
        assert_eq!(msg, "Підставлено з пам’яті: 1", "{msg}");
        assert_eq!(app.st.target_of(0, mage), "Маг");
        assert_eq!(app.st.target_of(0, wise), "Мудрець", "переклад уже був — не чіпаємо");
        assert_eq!(app.st.target_of(0, hero), "", "збігу в пам’яті немає");
        assert_eq!(app.st.bulk_memory(0, &rows), "Збігів від 70% для порожніх вибраних рядків немає");
        app.st.undo_last();
        assert_eq!(app.st.target_of(0, mage), "", "«Скасувати» повертає порожній рядок");
    }

    /// Таблиця прокручується до вибраного рядка, коли той далеко: F8, пошук, стрілки; рядок, що вже видно, не стрибає. Файл відкривається на рядку, де його покинули.
    #[test]
    fn the_table_follows_the_selected_row_and_a_file_reopens_where_it_was_left() {
        // чистий розрахунок: у вікні 360 (10 рядків по 36) зі зсувом 720 видно рядки 20–29
        let span = |p: usize| (p as f32 * 36.0, (p + 1) as f32 * 36.0);
        let to = |p: usize, off: f32, vh: f32| layout::scroll_to_span(span(p).0, span(p).1, off, vh);
        assert_eq!(to(25, 720.0, 360.0), None, "рядок у вікні");
        assert_eq!(to(30, 720.0, 360.0), Some(31.0 * 36.0 - 360.0), "поруч знизу — рівно до краю");
        assert_eq!(to(19, 720.0, 360.0), Some(19.0 * 36.0), "поруч зверху — рівно до краю");
        assert_eq!(to(500, 720.0, 360.0), Some(497.0 * 36.0), "далеко — три рядки від верху");
        assert_eq!(to(1, 7200.0, 360.0), Some(0.0));
        // у застосунку: файл на 200 рядків, F8-перехід на 150-й рядок
        let base = std::env::temp_dir().join(format!("transly-ui-follow-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let data = base.join("MyGame").join("data");
        std::fs::create_dir_all(&data).unwrap();
        let items: Vec<String> = (1..=200).map(|i| format!(r#"{{"id":{i},"name":"Item{i:03}","description":"","note":""}}"#)).collect();
        std::fs::write(data.join("Items.json"), format!("[null,{}]", items.join(","))).unwrap();
        std::fs::write(data.join("Actors.json"), r#"[null,{"id":1,"name":"Hero","nickname":"","profile":"Brave","note":""}]"#).unwrap();
        let mut app = App::default();
        app.st.open_game(&data).unwrap();
        let items_f = app.st.views.iter().position(|v| v.name.starts_with("Items")).unwrap();
        let actors_f = app.st.views.iter().position(|v| v.name.starts_with("Actors")).unwrap();
        app.st.file = Some(items_f);
        app.st.row = Some(0);
        let mut h = harness(app);
        h.run();
        assert!(h.query_by_label_contains("Item150").is_none(), "далекий рядок поза вікном");
        h.state_mut().st.row = Some(149);
        h.run();
        h.run();
        h.get_by_label_contains("Item150");
        // рядок 150 вибрано, пішли в інший файл і повернулись: рядок той самий
        h.state_mut().st.switch_file(actors_f);
        h.state_mut().st.remember_row();
        h.run();
        assert_eq!(h.state().st.row, None, "в іншого файлу своєї пам’яті ще немає");
        h.state_mut().st.switch_file(items_f);
        assert_eq!(h.state().st.row, Some(149), "файл відкрився на рядку, де його покинули");
        h.run();
        h.run();
        h.get_by_label_contains("Item150");
    }

    /// «Поширити переклад…» відкриває діалог «Зв’язані рядки»: рядки групи з галочками, «Оновити вибрані» пише еталон лише в позначені; одна дія журналу.
    #[test]
    fn the_links_dialog_spreads_the_reference_to_the_ticked_rows_only() {
        let base = std::env::temp_dir().join(format!("transly-ui-links-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let data = base.join("MyGame").join("data");
        std::fs::create_dir_all(&data).unwrap();
        let cmd = |code: i64, p: &str| format!(r#"{{"code":{code},"indent":0,"parameters":[{p}]}}"#);
        let page = |t: &str| format!(r#"{{"conditions":{{}},"list":[{},{},{}],"trigger":0}}"#, cmd(101, r#""",0,0,2"#), cmd(401, &format!("\"{t}\"")), cmd(0, ""));
        let ev = |id: i64| format!(r#"{{"id":{id},"name":"EV{id}","x":1,"y":1,"pages":[{}]}}"#, page("Welcome to the village, traveler"));
        std::fs::write(data.join("Map001.json"), format!(r#"{{"displayName":"T","events":[null,{},{},{}]}}"#, ev(1), ev(2), ev(3))).unwrap();
        let mut app = App::default();
        app.st.open_game(&data).unwrap();
        let f = app.st.file_names().iter().position(|n| n == "Map001.json").unwrap();
        let rows: Vec<usize> = (0..app.st.row_count(f)).filter(|r| app.st.source_of(f, *r) == "Welcome to the village, traveler").collect();
        let mut v = app.st.settings_view().unwrap();
        v.link_mode = "off".into();
        app.st.apply_settings(&v);
        // жоден рядок ще не надіслано — діалог каже, чому його немає
        app.open_links("Map001.json", &app.st.key_of(f, rows[0]));
        assert!(app.links_win.is_none());
        assert_eq!(app.message, "Для цих рядків немає чого поширювати: жоден не надіслано");
        app.st.submit(f, rows[0], "Ласкаво просимо, мандрівнику").unwrap();
        app.open_links("Map001.json", &app.st.key_of(f, rows[0]));
        assert_eq!(app.links_win.as_ref().map(|w| w.sync.items.len()), Some(2));
        let mut h = harness(app);
        h.run();
        let boxes = h.get_all_by_label("Оновити Map001").count();
        assert_eq!(boxes, 2, "два рядки до оновлення");
        h.get_by_label_contains("Вибрано 2 з 2");
        // знімаємо позначку з першого з двох: оновиться лише другий
        h.get_all_by_label("Оновити Map001").next().unwrap().click();
        h.run();
        h.get_by_label_contains("Вибрано 1 з 2");
        h.get_by_label("Оновити вибрані").click();
        h.run();
        assert!(h.state().links_win.is_none(), "діалог закрився");
        assert_eq!(h.state().message, "Оновлено зв’язані рядки: 1");
        let filled = rows.iter().filter(|r| h.state().st.target_of(f, **r) == "Ласкаво просимо, мандрівнику").count();
        assert_eq!(filled, 2, "еталон і один оновлений рядок; третій лишився порожнім");
        assert!(!h.state_mut().st.undo_last().is_empty());
        let filled = rows.iter().filter(|r| h.state().st.target_of(f, **r) == "Ласкаво просимо, мандрівнику").count();
        assert_eq!(filled, 1, "«Скасувати» повертає оновлений рядок");
    }

    /// Знімок діалогу «Зв’язані рядки»: `TRANSLY_SHOTS=<тека> cargo test -p transly-app links_shot -- --ignored`.
    #[test]
    #[ignore]
    fn links_shot() {
        let Some(dir) = std::env::var_os("TRANSLY_SHOTS").map(std::path::PathBuf::from) else { return };
        std::fs::create_dir_all(&dir).unwrap();
        let base = std::env::temp_dir().join(format!("transly-ui-linksshot-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let data = base.join("MyGame").join("data");
        std::fs::create_dir_all(&data).unwrap();
        let cmd = |code: i64, p: &str| format!(r#"{{"code":{code},"indent":0,"parameters":[{p}]}}"#);
        let page = |t: &str| format!(r#"{{"conditions":{{}},"list":[{},{},{}],"trigger":0}}"#, cmd(101, r#""",0,0,2"#), cmd(401, &format!("\"{t}\"")), cmd(0, ""));
        let ev = |id: i64| format!(r#"{{"id":{id},"name":"EV{id}","x":1,"y":1,"pages":[{}]}}"#, page("Welcome to the village, traveler"));
        std::fs::write(data.join("Map001.json"), format!(r#"{{"displayName":"T","events":[null,{},{},{}]}}"#, ev(1), ev(2), ev(3))).unwrap();
        let mut app = App::default();
        app.st.open_game(&data).unwrap();
        let f = app.st.file_names().iter().position(|n| n == "Map001.json").unwrap();
        let rows: Vec<usize> = (0..app.st.row_count(f)).filter(|r| app.st.source_of(f, *r) == "Welcome to the village, traveler").collect();
        let mut v = app.st.settings_view().unwrap();
        v.link_mode = "off".into();
        app.st.apply_settings(&v);
        app.st.edit(f, rows[1], "Ласкаво просимо, подорожній");
        app.st.submit(f, rows[0], "Ласкаво просимо, мандрівнику").unwrap();
        app.st.row = Some(rows[0]);
        app.open_links("Map001.json", &app.st.key_of(f, rows[0]));
        let mut h = harness(app);
        h.run();
        h.render().unwrap().save(dir.join("24-links-dialog.png")).unwrap();
    }

    /// Команди вікна, які застосунок надіслав за останній кадр.
    fn window_commands(h: &Harness<'static, App>) -> Vec<egui::ViewportCommand> {
        h.output().viewport_output.get(&egui::ViewportId::ROOT).map(|v| v.commands.clone()).unwrap_or_default()
    }

    /// Власний заголовок вікна: три кнопки на правому краю (36/36/40 × 28, проміжок 2, по центру панелі заввишки 40), решта панелі не заходить на них;
    /// кнопки шлють команди вікна, у розгорнутому вікні друга стає «Відновити розмір»; порожнє місце панелі тягне вікно, подвійний клік розгортає.
    #[test]
    fn the_window_has_its_own_minimize_maximize_and_close_buttons() {
        let mut h = harness(App::default());
        h.run();
        let rect = |h: &Harness<'static, App>, label: &str| {
            let b = h.get_by_label(label).bounding_box().unwrap();
            (b.x0 as f32, b.y0 as f32, b.x1 as f32, b.y1 as f32)
        };
        let (close, max, min) = (rect(&h, "Закрити вікно"), rect(&h, "Розгорнути вікно"), rect(&h, "Згорнути вікно"));
        assert_eq!(close, (1320.0, 6.0, 1360.0, 34.0), "закрити 40×28 до самого краю");
        assert_eq!(max, (1282.0, 6.0, 1318.0, 34.0), "розгорнути 36×28, проміжок 2");
        assert_eq!(min, (1244.0, 6.0, 1280.0, 34.0));
        // решта панелі закінчується до кнопок: найправіша кнопка (селектор запуску) не далі за 1360 − 128
        let keys = rect(&h, "Гра з початку");
        assert!(keys.2 <= 1360.0 - winchrome::WCTL_W + 0.5, "{keys:?}");
        // кнопки шлють команди вікна
        h.get_by_label("Згорнути вікно").click();
        h.step();
        assert!(window_commands(&h).contains(&egui::ViewportCommand::Minimized(true)), "{:?}", window_commands(&h));
        h.get_by_label("Розгорнути вікно").click();
        h.step();
        assert!(window_commands(&h).contains(&egui::ViewportCommand::Maximized(true)));
        h.get_by_label("Закрити вікно").click();
        h.step();
        assert!(window_commands(&h).contains(&egui::ViewportCommand::Close));
        // у розгорнутому вікні — «Відновити розмір»
        h.input_mut().viewports.entry(egui::ViewportId::ROOT).or_default().maximized = Some(true);
        h.run();
        h.get_by_label("Відновити розмір вікна").click();
        h.step();
        assert!(window_commands(&h).contains(&egui::ViewportCommand::Maximized(false)));
        h.input_mut().viewports.entry(egui::ViewportId::ROOT).or_default().maximized = Some(false);
        h.run();
        // тягнемо порожнє місце верхньої панелі: вікно починає рух; подвійний клік розгортає
        let p = pos2(1000.0, 20.0);
        h.input_mut().events.push(egui::Event::PointerMoved(p));
        h.step();
        h.input_mut().events.push(egui::Event::PointerButton { pos: p, button: egui::PointerButton::Primary, pressed: true, modifiers: egui::Modifiers::NONE });
        h.step();
        h.input_mut().events.push(egui::Event::PointerMoved(pos2(1030.0, 30.0)));
        h.step();
        assert!(window_commands(&h).contains(&egui::ViewportCommand::StartDrag), "{:?}", window_commands(&h));
        h.input_mut().events.push(egui::Event::PointerButton { pos: pos2(1030.0, 30.0), button: egui::PointerButton::Primary, pressed: false, modifiers: egui::Modifiers::NONE });
        h.step();
        // системний заголовок: кнопок і смуги немає, команда повертає системну рамку
        h.state_mut().chrome_own = true;
        let ctx = h.ctx.clone();
        h.state_mut().toggle_chrome(&ctx);
        h.step();
        assert!(window_commands(&h).contains(&egui::ViewportCommand::Decorations(true)), "{:?}", window_commands(&h));
        h.run();
        assert!(h.query_by_label("Закрити вікно").is_none());
        h.state_mut().toggle_chrome(&ctx);
        h.step();
        assert!(window_commands(&h).contains(&egui::ViewportCommand::Decorations(false)), "{:?}", window_commands(&h));
        h.run();
        h.get_by_label("Закрити вікно");
    }

    /// Краї вікна без системної рамки: на межі 5 px — сторона, у кутах 12 px — кут; всередині нічого.
    #[test]
    fn the_window_edges_pick_the_direction_to_resize() {
        use egui::ResizeDirection as D;
        let win = Rect::from_min_size(pos2(0.0, 0.0), vec2(1000.0, 600.0));
        let at = |x: f32, y: f32| winchrome::edge_at(win, pos2(x, y));
        assert_eq!(at(500.0, 300.0), None);
        assert_eq!(at(500.0, 2.0), Some(D::North));
        assert_eq!(at(500.0, 598.0), Some(D::South));
        assert_eq!(at(2.0, 300.0), Some(D::West));
        assert_eq!(at(998.0, 300.0), Some(D::East));
        assert_eq!(at(2.0, 2.0), Some(D::NorthWest));
        assert_eq!(at(998.0, 2.0), Some(D::NorthEast));
        assert_eq!(at(2.0, 598.0), Some(D::SouthWest));
        assert_eq!(at(998.0, 598.0), Some(D::SouthEast));
        assert_eq!(at(2.0, 8.0), Some(D::NorthWest), "поруч із кутом на боковому краї — теж кут");
        assert_eq!(at(8.0, 2.0), Some(D::NorthWest));
        assert_eq!(at(7.0, 300.0), None, "далі за 5 px від краю вже не край");
    }

    /// Знімок верхньої панелі з власними кнопками вікна: `TRANSLY_SHOTS=<тека> cargo test -p transly-app window_shot -- --ignored`.
    #[test]
    #[ignore]
    fn window_shot() {
        let Some(dir) = std::env::var_os("TRANSLY_SHOTS").map(std::path::PathBuf::from) else { return };
        std::fs::create_dir_all(&dir).unwrap();
        let data = game("winshot");
        let mut app = App::default();
        app.st.open_game(&data).unwrap();
        app.st.row = Some(0);
        let mut h = harness(app);
        h.run();
        h.get_by_label("Розгорнути вікно").hover();
        h.run();
        h.render().unwrap().save(dir.join("25-window-controls.png")).unwrap();
    }

    /// Примітки QA файлу після правки одного рядка перевіряються лише для нього (повна перевірка файлу на 100 тис. рядків — секунди); результат той самий,
    /// що й після повної перевірки; зміна термінів чи налаштувань скидає кеш.
    #[test]
    fn file_issues_after_a_single_edit_match_a_full_check() {
        let (mut app, hero, mage) = bell_game();
        let rows = |app: &App| -> Vec<(usize, bool)> { app.st.file_issues(0).iter().map(|i| (i.0, i.2)).collect() };
        assert_eq!(rows(&app), [(hero, true)], "«Герой» без керівних кодів — помилка");
        // правка іншого рядка: кеш лишається, помилка героя на місці
        app.st.edit(0, mage, "Чаклун");
        assert_eq!(rows(&app), [(hero, true)]);
        // виправили сам рядок з помилкою: примітка зникла
        app.st.edit(0, hero, "\\C[2]Герой\\C[0]");
        assert!(rows(&app).is_empty(), "{:?}", rows(&app));
        // знову зламали: повернулась
        app.st.edit(0, hero, "Герой");
        assert_eq!(rows(&app), [(hero, true)]);
        // порівняння з повною перевіркою з нуля (кеш скинуто зміною версії не через put)
        let incremental = app.st.file_issues(0);
        app.st.rev += 1;
        assert_eq!(app.st.file_issues(0), incremental, "інкрементальний результат дорівнює повному");
    }


    /// «Додати всі певні» додає всі впевнені пари одним рухом, «Скасувати» повертає глосарій як було.
    #[test]
    fn adding_all_sure_pairs_can_be_undone() {
        let mut app = construction_game("autosure");
        warm_usage(&app);
        let done = app.st.auto_add_sure();
        assert!(done.contains(&"take".to_string()), "{done:?}");
        let n = app.st.terms().len();
        assert_eq!(n, done.len());
        assert_eq!(app.st.auto_undo(&done), n);
        assert!(app.st.terms().is_empty(), "після «Скасувати» записів нема: {:?}", app.st.terms());
    }

    /// Вивчена пара в рядку: нитка до слова перекладу (з відмінками); у «Пов'язаному» — фішка «Вивчено: …» з «→ У глосарій»; коли перекладу слова немає, під полем
    /// з'являється сторож узгодженості, «Не питати про це слово» його вимикає.
    #[test]
    fn a_learned_pair_gets_a_thread_a_chip_and_a_consistency_guard() {
        let mut app = construction_game("threads");
        warm_usage(&app);
        let ring = (0..app.st.row_count(0)).find(|r| app.st.source_of(0, *r) == "Take the ring off").unwrap();
        app.st.row = Some(ring);
        app.focus = true;
        // «Зніми каблучку»: слово take → зніми знайдено в перекладі
        let th = app.st.learned_threads(0, ring, "Зніми каблучку");
        let t = th.iter().find(|t| t.key == "take").expect("нитка take");
        assert_eq!((t.src, t.dst, t.sure), ((0, 4), Some((0, 5)), true), "{t:?}");
        // «Бери каблучку»: слова нема
        let th = app.st.learned_threads(0, ring, "Бери каблучку");
        assert_eq!(th.iter().find(|t| t.key == "take").unwrap().dst, None);
        let mut h = harness(app);
        h.state_mut().draft = "Зніми каблучку".into();
        h.state_mut().draft_for = Some((0, ring));
        h.run();
        assert!(h.query_by_label_contains("У вас «take» зазвичай").is_none(), "слово є — сторожа нема");
        h.state_mut().draft = "Бери каблучку".into();
        h.run();
        h.get_by_label_contains("У вас «take» зазвичай «зніми» (5 з 5 рядків)");
        h.get_by_label("Лишити так").click();
        h.run();
        assert!(h.query_by_label_contains("У вас «take» зазвичай").is_none(), "«Лишити так» ховає підказку для цього рядка");
        h.state_mut().guard_off.clear();
        h.run();
        h.get_by_label("Не питати про це слово").click();
        h.run();
        assert!(h.state().st.is_dismissed("guard", "take"));
        assert!(h.query_by_label_contains("У вас «take» зазвичай").is_none());
    }

    /// Підказки-повтори замість чернеток: у порожній клітинці сірий переклад із відсотком довіри, Tab приймає й веде далі, «Прийняти підказки» відкриває вікно, де їх
    /// усі з довірою від порогу приймає один запис журналу; «Скасувати» повертає порожні рядки. У проєкт підказка не пишеться, у відсотки не рахується.
    #[test]
    fn ghost_rows_replace_drafts_and_are_accepted_with_tab_or_in_bulk() {
        let base = std::env::temp_dir().join(format!("transly-ui-ghosts-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let data = base.join("MyGame").join("data");
        std::fs::create_dir_all(&data).unwrap();
        let cmd = |code: i64, p: &str| format!(r#"{{"code":{code},"indent":0,"parameters":[{p}]}}"#);
        let page = |t: &str| format!(r#"{{"conditions":{{}},"list":[{},{},{}],"trigger":0}}"#, cmd(101, r#""",0,0,2"#), cmd(401, &format!("\"{t}\"")), cmd(0, ""));
        let ev = |id: i64| format!(r#"{{"id":{id},"name":"EV{id}","x":1,"y":1,"pages":[{}]}}"#, page("Welcome to the village, traveler"));
        std::fs::write(data.join("Map001.json"), format!(r#"{{"displayName":"T","events":[null,{},{},{},{}]}}"#, ev(1), ev(2), ev(3), ev(4))).unwrap();
        let mut app = App { right_secs: [[true, false, false, false]; 2], ..App::default() };
        app.st.open_game(&data).unwrap();
        app.st.ask_links();
        let f = app.st.file_names().iter().position(|n| n == "Map001.json").unwrap();
        let rows: Vec<usize> = (0..app.st.row_count(f)).filter(|r| app.st.source_of(f, *r) == "Welcome to the village, traveler").collect();
        assert_eq!(rows.len(), 4);
        app.st.submit(f, rows[0], "Ласкаво просимо до села, мандрівнику").unwrap();
        app.st.file = Some(f);
        app.st.row = Some(rows[1]);
        let before = app.st.progress();
        assert_eq!(app.st.twin_ghost_count(f), 3, "три порожні двійники мають примару");
        let mut h = harness(app);
        h.run();
        // у таблиці: рядок з підказкою називається «… — підказка: …»; окремої кнопки «Прийняти підказки» в шапці немає: вона в меню рядків
        assert_eq!(h.get_all_by_label_contains("— підказка: Ласкаво просимо до села, мандрівнику").count(), 3, "три рядки з підказкою");
        assert!(h.query_by_label("Прийняти підказки").is_none(), "кнопки в шапці немає");
        h.state_mut().row_menu = Some((egui::pos2(500.0, 300.0), f, vec![rows[1]]));
        h.run();
        assert!(h.query_by_label("Прийняти підказки…").is_some(), "пункт у меню рядків");
        h.state_mut().row_menu = None;
        h.run();
        assert_eq!(h.state().st.progress(), before, "примари не рахуються у відсотках");
        assert!(h.state().st.target_of(f, rows[1]).is_empty());
        // Tab на вибраному рядку приймає примару й веде до наступного рядка
        h.input_mut().events.push(egui::Event::Key { key: egui::Key::Tab, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE });
        h.step();
        h.run();
        assert_eq!(h.state().st.target_of(f, rows[1]), "Ласкаво просимо до села, мандрівнику");
        assert_eq!(h.state().st.row.map(|r| r > rows[1]), Some(true), "перейшли далі");
        // «Прийняти підказки»: вікно з повзунком; повтори мають довіру 100 %, тож проходять будь-який поріг
        h.state_mut().row_menu = Some((egui::pos2(500.0, 300.0), f, vec![rows[1]]));
        h.run();
        h.get_by_label("Прийняти підказки…").click();
        h.run_steps(6);
        h.get_by_label("Прийняти 2").click();
        h.run();
        assert_eq!(rows.iter().filter(|r| !h.state().st.target_of(f, **r).is_empty()).count(), 4);
        assert_eq!(h.state().st.twin_ghost_count(f), 0);
        // один запис журналу: «Скасувати» повертає ті два, а не лише останній
        h.state_mut().st.undo_last();
        assert_eq!(rows.iter().filter(|r| !h.state().st.target_of(f, **r).is_empty()).count(), 2);
    }

    /// Примара з пам'яті перекладів: порожній рядок, схожий на перекладені (від 80 %), показує найближчий переклад із підписом «пам'ять N %»; без збігу примари нема.
    #[test]
    fn a_close_memory_match_becomes_a_ghost() {
        use state::GhostFrom;
        let mut app = construction_game("memghost");
        let ring = (0..app.st.row_count(0)).find(|r| app.st.source_of(0, *r) == "Take the ring off").unwrap();
        app.st.edit(0, ring, "");
        assert_eq!(app.st.row_view(0, ring).2, RowStatus::Untranslated);
        app.st.begin_frame();
        // описи інших предметів («Take the hat off», 76 %) відрізняються іншим словом: їхній переклад був би очевидно хибним, тож підказки нема
        assert!(app.st.ghost_of(0, ring).is_none(), "інше слово в рядку: підказка з пам'яті не пропонується");
        // рядок, що відрізняється лише розділовим знаком, — добра підказка
        app.st.import_memory("Take the ring off.\tЗніми каблучку.");
        app.st.begin_frame();
        let g = app.st.ghost_of(0, ring).expect("примара з пам'яті");
        assert_eq!(g.text, "Зніми каблучку.");
        let GhostFrom::Memory(score) = g.from else { panic!("{g:?}") };
        assert!((80..=100).contains(&score), "{score}");
        assert_eq!(g.label("Items.json"), format!("пам’ять {score} %"));
        // назва предмета («Thing 3») на перекладені описи не схожа: примари нема
        let thing = (0..app.st.row_count(0)).find(|r| app.st.source_of(0, *r) == "Thing 3").unwrap();
        assert!(app.st.ghost_of(0, thing).is_none());
        // прийняли: чернетка, а примари більше нема
        assert!(app.st.accept_ghost(0, ring));
        assert!(app.st.ghost_of(0, ring).is_none());
        assert_eq!(app.st.row_view(0, ring).2, RowStatus::Draft);
    }

    /// Підказки пам'яті після правки одного рядка: індекс міняє одну пару (а не будується з нуля), і результат той самий, що після повної перебудови;
    /// стара пара правленого рядка підказкою не лишається.
    #[test]
    fn the_memory_index_follows_single_edits_without_a_rebuild() {
        let app = construction_game("tmfollow");
        let mut app = app;
        let desc = |app: &App, word: &str| (0..app.st.row_count(0)).find(|r| app.st.source_of(0, *r) == format!("Take the {word} off")).unwrap();
        let (ring, hat) = (desc(&app, "ring"), desc(&app, "hat"));
        let texts = |app: &App, r: usize| -> Vec<String> { app.st.tm_matches(0, r).into_iter().map(|m| m.t).collect() };
        // «hat» бачить переклад «ring» як підказку
        assert!(texts(&app, hat).contains(&"Зніми каблучку".to_string()), "{:?}", texts(&app, hat));
        // «ring» перекладено інакше: нова пара є, стара зникла — без повної перебудови (кеш пам'яті лишився вірним)
        app.st.edit(0, ring, "Зніми перстень");
        let after = texts(&app, hat);
        assert!(after.contains(&"Зніми перстень".to_string()) && !after.contains(&"Зніми каблучку".to_string()), "{after:?}");
        // повна перебудова (версія змін зросла не через put) дає те саме
        app.st.rev += 1;
        assert_eq!(texts(&app, hat), after, "інкрементальний індекс дорівнює повному");
        // порожній переклад прибирає пару
        app.st.edit(0, ring, "");
        assert!(!texts(&app, hat).contains(&"Зніми перстень".to_string()));
    }

    /// Вимір на великому проєкті (100 тис. рядків): скільки забирають сповіщення й пошук конструкцій. `cargo test -p transly-app --release big_inbox -- --ignored --nocapture`.
    /// Резидентна пам'ять процесу (КБ→МБ) зі `/proc/self/status`; поза Linux повертає 0.
    /// Лічильник живих байтів: відрізняє те, що справді тримає програма, від того, що розподільник не повернув системі.
    struct Counting;
    static LIVE: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    unsafe impl std::alloc::GlobalAlloc for Counting {
        unsafe fn alloc(&self, l: std::alloc::Layout) -> *mut u8 {
            LIVE.fetch_add(l.size(), std::sync::atomic::Ordering::Relaxed);
            unsafe { std::alloc::System.alloc(l) }
        }
        unsafe fn dealloc(&self, p: *mut u8, l: std::alloc::Layout) {
            LIVE.fetch_sub(l.size(), std::sync::atomic::Ordering::Relaxed);
            unsafe { std::alloc::System.dealloc(p, l) }
        }
    }
    #[global_allocator]
    static A: Counting = Counting;
    fn live_mb() -> f32 {
        LIVE.load(std::sync::atomic::Ordering::Relaxed) as f32 / 1_048_576.0
    }

    fn rss_mb() -> f32 {
        std::fs::read_to_string("/proc/self/status").ok().and_then(|t| t.lines().find(|l| l.starts_with("VmRSS:")).and_then(|l| l.split_whitespace().nth(1).and_then(|n| n.parse::<f32>().ok()))).map_or(0.0, |kb| kb / 1024.0)
    }

    /// Вимір на проєкті, схожому на справжній (178 файлів: карти, CommonEvents 5,6 тис., Troops 8,7 тис.): час кадрів і пам'ять. `cargo test -p transly-app --release big_project_frames -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn big_project_frames() {
        let base = std::env::temp_dir().join(format!("transly-ui-bigproj-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let data = base.join("Termina").join("data");
        std::fs::create_dir_all(&data).unwrap();
        let head = r#"{"code":101,"indent":0,"parameters":["",0,0,2,"Narrator"]}"#;
        let cmd = |t: &str| format!(r#"{{"code":401,"indent":0,"parameters":["{t}"]}}"#);
        let ev = |i: usize, lines: usize| {
            let l: Vec<String> = (0..lines).map(|k| cmd(&format!("Line {k} of event {i}: the wind howls through the broken windows and you feel watched \\C[2]by something\\C[0]."))).collect();
            format!(r#"{{"id":{i},"name":"Ev{i}","list":[{head},{},{{"code":0,"indent":0,"parameters":[]}}]}}"#, l.join(","))
        };
        let common: Vec<String> = (1..=5600).map(|i| ev(i, 1)).collect();
        std::fs::write(data.join("CommonEvents.json"), format!("[null,{}]", common.join(","))).unwrap();
        let troops: Vec<String> = (1..=2900).map(|i| format!(r#"{{"id":{i},"name":"Troop {i}","members":[],"pages":[{{"conditions":{{}},"span":0,"list":[{head},{},{},{},{{"code":0,"indent":0,"parameters":[]}}]}}]}}"#, cmd(&format!("Troop {i} says hello number one")), cmd(&format!("Troop {i} says hello number two")), cmd(&format!("Troop {i} says hello number three")))).collect();
        std::fs::write(data.join("Troops.json"), format!("[null,{}]", troops.join(","))).unwrap();
        for m in 1..=170 {
            let evs: Vec<String> = (1..=30).map(|e| {
                let l: Vec<String> = (0..4).map(|k| cmd(&format!("Map {m} event {e} line {k}: the wind howls through the broken windows."))).collect();
                format!(r#"{{"id":{e},"name":"EV{e}","x":1,"y":1,"pages":[{{"conditions":{{}},"list":[{head},{},{{"code":0,"indent":0,"parameters":[]}}]}}]}}"#, l.join(","))
            }).collect();
            std::fs::write(data.join(format!("Map{m:03}.json")), format!(r#"{{"displayName":"Map {m}","events":[null,{}]}}"#, evs.join(","))).unwrap();
        }
        let mut app = App::default();
        let t = std::time::Instant::now();
        let r = app.st.open_game(&data);
        println!("  open_game: {r:?}");
        println!("  відкрито за {:.2} с; пам'ять {:.0} МБ (куча {:.0} МБ)", t.elapsed().as_secs_f32(), rss_mb(), live_mb());
        let mut h = harness(app);
        let frame = |h: &mut Harness<'static, App>, what: &str| {
            let t = std::time::Instant::now();
            h.run();
            println!("  {what}: {:.0} мс; пам'ять {:.0} МБ (куча {:.0} МБ)", t.elapsed().as_secs_f32() * 1000.0, rss_mb(), live_mb());
        };
        frame(&mut h, "перший кадр");
        for i in 0..4 {
            frame(&mut h, &format!("кадр {}", i + 2));
        }
        let n = h.state().st.file_names().len();
        println!("  файлів {n}");
        let troops_i = h.state().st.file_names().iter().position(|n| n.starts_with("Troops")).unwrap();
        h.state_mut().st.file = Some(troops_i);
        h.state_mut().st.row = Some(0);
        frame(&mut h, "відкрито Troops");
        for i in 0..4 {
            frame(&mut h, &format!("Troops кадр {}", i + 2));
        }
        // довгий переклад із зауваженнями QA (подвійні пробіли) в полі: підкреслення й різниця не мають гальмувати кадр
        h.state_mut().st.edit(troops_i, 0, &"слово  інше, ".repeat(115));
        h.state_mut().draft = "слово  інше, ".repeat(115);
        h.state_mut().draft_for = Some((troops_i, 0));
        for i in 0..4 {
            frame(&mut h, &format!("довгий переклад із QA, кадр {}", i + 1));
        }
        // вихід: збереження змін і знищення стану не мають зависати
        h.state_mut().st.edit(troops_i, 0, "Зміна перед виходом");
        let t = std::time::Instant::now();
        eframe::App::on_exit(h.state_mut(), None);
        println!("  on_exit зі збереженням: {:.0} мс", t.elapsed().as_secs_f32() * 1000.0);
        let t = std::time::Instant::now();
        drop(h);
        println!("  знищення застосунку: {:.0} мс", t.elapsed().as_secs_f32() * 1000.0);
    }

    #[test]
    #[ignore]
    fn big_inbox_timing() {
        let base = std::env::temp_dir().join(format!("transly-ui-big-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let data = base.join("MyGame").join("data");
        std::fs::create_dir_all(&data).unwrap();
        let items: Vec<String> = (1..=50000).map(|i| format!(r#"{{"id":{i},"name":"Thing number {i}","description":"Take the thing {i} off carefully","note":""}}"#)).collect();
        std::fs::write(data.join("Items.json"), format!("[null,{}]", items.join(","))).unwrap();
        let mut app = App::default();
        let t = std::time::Instant::now();
        app.st.open_game(&data).unwrap();
        println!("  відкрито: {} рядків за {:.2} с", app.st.row_count(0), t.elapsed().as_secs_f32());
        println!("  ПАМ'ЯТЬ після відкриття: {:.0} МБ (живих у купі {:.0} МБ)", rss_mb(), live_mb());
        app.st.edit(0, 0, "x");
        let t = std::time::Instant::now();
        app.st.save_project().unwrap();
        println!("  збереження проєкту (100 тис. рядків): {:.0} мс", t.elapsed().as_secs_f32() * 1000.0);
        app.st.edit(0, 1, "y");
        let t = std::time::Instant::now();
        app.st.save_start().unwrap();
        println!("  фонове збереження: вікно чекає лише {:.0} мс (перший раз зі знімком)", t.elapsed().as_secs_f32() * 1000.0);
        app.st.save_wait();
        app.st.edit(0, 2, "z");
        let t = std::time::Instant::now();
        app.st.save_start().unwrap();
        println!("  фонове збереження, повторне: вікно чекає лише {:.0} мс", t.elapsed().as_secs_f32() * 1000.0);
        app.st.save_wait();
        let t = std::time::Instant::now();
        for r in (0..app.st.row_count(0)).step_by(3) {
            app.st.edit(0, r, "Переклад рядка");
        }
        println!("  3-й кожен рядок переведено за {:.2} с", t.elapsed().as_secs_f32());
        println!("  ПАМ'ЯТЬ після переведення: {:.0} МБ", rss_mb());
        let t = std::time::Instant::now();
        let mut steps = 0;
        while app.st.inbox_step(std::time::Duration::from_millis(6)).is_some() {
            steps += 1;
        }
        println!("  сповіщення: {steps} кадрів по 6 мс, разом {:.2} с, пунктів {}", t.elapsed().as_secs_f32(), app.st.inbox.items.len());
        println!("  ПАМ'ЯТЬ після сповіщень: {:.0} МБ", rss_mb());
        let t = std::time::Instant::now();
        let mut n = 0;
        loop {
            let (list, running) = app.st.mine_cards();
            if !running {
                println!("  конструкції: {} пропозицій", list.len());
                break;
            }
            n += 1;
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        println!("  фоновий пошук конструкцій: {:.2} с ({n} опитувань)", t.elapsed().as_secs_f32());
        println!("  ПАМ'ЯТЬ після пошуку конструкцій: {:.0} МБ", rss_mb());
        // що рахується щокадру, поки вибрано рядок: «Пов'язане» питає про двійників рядка (індекс будується раз, далі береться з кешу)
        let t = std::time::Instant::now();
        let _ = app.st.link_info(0, 10);
        let first = t.elapsed().as_secs_f32() * 1000.0;
        println!("  ПАМ'ЯТЬ після індексу однакових (link_info): {:.0} МБ", rss_mb());
        let t = std::time::Instant::now();
        for _ in 0..100 {
            let _ = app.st.link_info(0, 10);
        }
        println!("  link_info (двійники вибраного рядка): перший виклик {first:.0} мс, далі {:.3} мс", t.elapsed().as_secs_f32() * 10.0);
        // що з відомого стану коштує щокадру (вдруге й далі, коли кеші вже є)
        macro_rules! cost {
            ($name:expr, $e:expr) => {{
                let _ = $e;
                let t = std::time::Instant::now();
                for _ in 0..5 {
                    let _ = $e;
                }
                let ms = t.elapsed().as_secs_f32() * 200.0;
                println!("  ПАМ'ЯТЬ після {}: {:.0} МБ", $name, rss_mb());
                if ms > 0.5 {
                    println!("  щокадру {}: {ms:.1} мс", $name);
                }
            }};
        }
        {
            let s = &app.st;
            let f = 0;
            cost!("progress", s.progress());
            cost!("file_progress", s.file_progress());
            cost!("filter_counts", s.filter_counts(f));
            cost!("visible_len", s.visible_len(f));
            cost!("file_has_speakers", s.file_has_speakers(f));
            cost!("file_speakers", s.file_speakers(f));
            cost!("file_issues", s.file_issues(f));
            cost!("tm_matches", s.tm_matches(f, 500));
            cost!("issues", s.issues(f, 500, ""));
            cost!("strands", s.strands(f, 500));
            cost!("game_names_in", s.game_names_in(f, 500));
            cost!("link_flags", s.link_flags(f, 500));
            cost!("history", s.history(f, 500));
            cost!("threads", s.threads(f, 500));
            cost!("contributions", s.contributions(f, 500));
            cost!("references_of", s.references_of(f, 500));
            cost!("activity", s.activity());
            cost!("last_build", s.last_build());
            cost!("map_title", s.map_title(f));
            cost!("kind_label", s.kind_label(f, 500));
            cost!("source_marks", s.source_marks(f, 500));
            cost!("scenes_list", s.scenes_list(f));
            cost!("scene_view", s.scene_view(f, 500));
            cost!("glossary_terms", s.glossary_terms());
            cost!("link_group_count", s.link_group_count());
            cost!("groups_view", s.groups_view());
            cost!("qa_keep", s.qa_keep());
        }
        println!("  ПАМ'ЯТЬ після перекладу 33 тис. рядків і фонових пошуків: {:.0} МБ", rss_mb());
        // кадр інтерфейсу на цьому проєкті: таблиця, редагування, праві розділи й ліва панель глосарія
        app.st.row = Some(500);
        let mut h = harness(app);
        h.state_mut().focus = false;
        let frame = |h: &mut Harness<'static, App>, label: &str| {
            for _ in 0..3 {
                h.step();
            }
            let t = std::time::Instant::now();
            for _ in 0..10 {
                h.step();
            }
            println!("  кадр «{label}»: {:.0} мс", t.elapsed().as_secs_f32() * 100.0);
        };
        frame(&mut h, "таблиця, ліва — файли");
        // що відбувається після правки одного рядка (Enter у клітинці): версія змін зросла, кеші по всіх рядках скинуто; що саме дорого
        {
            macro_rules! after_edit {
                ($name:expr, $e:expr) => {{
                    h.state_mut().st.edit(0, 600, &format!("Правка для {}", $name));
                    let t = std::time::Instant::now();
                    let _ = $e;
                    println!("  після правки {}: {:.0} мс", $name, t.elapsed().as_secs_f32() * 1000.0);
                }};
            }
            after_edit!("progress", h.state().st.progress());
            after_edit!("visible_len", h.state().st.visible_len(0));
            after_edit!("filter_counts", h.state().st.filter_counts(0));
            after_edit!("file_issues", h.state().st.file_issues(0).len());
            after_edit!("tm_matches", h.state().st.tm_matches(0, 500).len());
            after_edit!("file_progress", h.state().st.file_progress().len());
        }
        for round in 0..3 {
            h.state_mut().st.edit(0, 500 + round, &format!("Нова правка {round}"));
            let t = std::time::Instant::now();
            h.step();
            let first = t.elapsed().as_secs_f32() * 1000.0;
            let t = std::time::Instant::now();
            h.step();
            println!("  кадр одразу після правки: {first:.0} мс, наступний {:.0} мс", t.elapsed().as_secs_f32() * 1000.0);
        }
        h.state_mut().rail = 3;
        frame(&mut h, "таблиця, ліва — глосарій");
        h.state_mut().rail = 0;
        h.state_mut().focus = true;
        frame(&mut h, "редагування");
        println!("  ПАМ'ЯТЬ після кадрів інтерфейсу: {:.0} МБ", rss_mb());
        // вікна поверх великого проєкту: що додає діалог і сторінки налаштувань до кадру
        h.state_mut().focus = false;
        h.state_mut().build_win = Some(h.state().st.build_defaults());
        frame(&mut h, "діалог «Збірка в гру»");
        h.state_mut().build_win = None;
        h.state_mut().act_qa_rules();
        frame(&mut h, "сторінка «Правила QA»");
        h.state_mut().settings = None;
        h.state_mut().open_replace();
        frame(&mut h, "діалог «Знайти й замінити» з текстом");
        h.state_mut().search_win = None;
        h.state_mut().activity_win = true;
        frame(&mut h, "діалог «Активність»");
        h.state_mut().activity_win = false;
        h.state_mut().act_wrap();
        frame(&mut h, "сторінка «Перенесення рядків»");
        h.state_mut().settings = None;
        h.state_mut().act_lang();
        frame(&mut h, "сторінка «Мови»");
        h.state_mut().settings = None;
        h.state_mut().groups_win = Some(String::new());
        frame(&mut h, "діалог «Добірки рядків»");
        h.state_mut().groups_win = None;
        h.state_mut().br_win = Some(String::new());
        frame(&mut h, "діалог «Гілки»");
        h.state_mut().br_win = None;
        h.state_mut().mine_win = true;
        frame(&mut h, "діалог «Конструкції»");
        h.state_mut().mine_win = false;
        h.state_mut().app_set = h.state().st.settings_view();
        h.state_mut().nav_app.cur = "ext";
        frame(&mut h, "сторінка «Розширення»");
        h.state_mut().app_set = None;
        h.state_mut().keys_win = true;
        frame(&mut h, "діалог «Гарячі клавіші»");
        h.state_mut().keys_win = false;
        h.state_mut().import_win = Some((0, String::new()));
        frame(&mut h, "діалог «Імпорт»");
        h.state_mut().import_win = None;
        h.state_mut().search_win = Some(usearch::SearchUi::new("Thing number"));
        frame(&mut h, "«Пошук скрізь» із запитом");
        h.state_mut().search_win = None;
        h.state_mut().hints_open = true;
        frame(&mut h, "діалог «Прийняти підказки»");
        h.state_mut().hints_open = false;
        for page in ["look", "branches", "lang", "qa", "terms", "danger"] {
            h.state_mut().settings = h.state().st.settings_view();
            h.state_mut().nav_proj.cur = page;
            frame(&mut h, &format!("налаштування проєкту: {page}"));
        }
        h.state_mut().settings = None;
        h.state_mut().app_set = h.state().st.settings_view();
        h.state_mut().nav_app.cur = "general";
        frame(&mut h, "налаштування загальні");
        h.state_mut().app_set = None;
    }

    /// Знімок чипа «Автословник»: `TRANSLY_SHOTS=<тека> cargo test -p transly-app auto_shot -- --ignored`.
    #[test]
    #[ignore]
    fn auto_shot() {
        let Some(dir) = std::env::var_os("TRANSLY_SHOTS").map(std::path::PathBuf::from) else { return };
        std::fs::create_dir_all(&dir).unwrap();
        let mut app = construction_game("autoshot");
        app.st.row = Some(0);
        warm_usage(&app);
        let mut h = harness(app);
        h.state_mut().rail = 3;
        h.state_mut().gl_show = 6;
        h.run();
        h.render().unwrap().save(dir.join("26-auto-dictionary.png")).unwrap();
    }

    /// Знімки єдиного вікна пошуку: `TRANSLY_SHOTS=<тека> cargo test -p transly-app usearch_shots -- --ignored`.
    #[test]
    #[ignore]
    fn usearch_shots() {
        let Some(dir) = std::env::var_os("TRANSLY_SHOTS").map(std::path::PathBuf::from) else { return };
        std::fs::create_dir_all(&dir).unwrap();
        let mut app = construction_game("usearchshot");
        warm_usage(&app);
        app.st.row = Some(0);
        app.search_win = Some(usearch::SearchUi::new("take"));
        let mut h = harness(app);
        h.run_steps(4);
        h.render().unwrap().save(dir.join("u1-all.png")).unwrap();
        h.state_mut().search_win.as_mut().unwrap().rep = true;
        h.state_mut().search_win.as_mut().unwrap().repl = "бери".into();
        h.run_steps(3);
        h.render().unwrap().save(dir.join("u2-replace.png")).unwrap();
    }

    /// Знімок довгого списку пошуку: вибраний рядок далеко внизу, список прокручено вгору: риски бігунка розходяться (`TRANSLY_SHOTS=<тека> cargo test -p transly-app usearch_scroll_shot -- --ignored`).
    #[test]
    #[ignore]
    fn usearch_scroll_shot() {
        let Some(dir) = std::env::var_os("TRANSLY_SHOTS").map(std::path::PathBuf::from) else { return };
        std::fs::create_dir_all(&dir).unwrap();
        let base = std::env::temp_dir().join(format!("transly-ui-uscroll-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let data = base.join("MyGame").join("data");
        std::fs::create_dir_all(&data).unwrap();
        let items: Vec<String> = (1..=120).map(|i| format!(r#"{{"id":{i},"name":"Item {i}","description":"Take thing number {i} with you","note":""}}"#)).collect();
        std::fs::write(data.join("Items.json"), format!("[null,{}]", items.join(","))).unwrap();
        let mut app = App::default();
        app.st.open_game(&data).unwrap();
        app.search_win = Some(usearch::SearchUi::with_scope("take", usearch::Scope::Rows));
        let mut h = harness(app);
        h.run_steps(3);
        for _ in 0..70 {
            press(&mut h, egui::Modifiers::NONE, egui::Key::ArrowDown);
            h.run_steps(1);
        }
        h.run_steps(3);
        h.render().unwrap().save(dir.join("us-scroll-sel.png")).unwrap();
        // прокручуємо колесом нагору: вибраний рядок далеко
        h.input_mut().events.push(egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Point, delta: vec2(0.0, 6000.0), modifiers: egui::Modifiers::NONE });
        h.input_mut().events.push(egui::Event::PointerMoved(egui::pos2(500.0, 300.0)));
        h.run_steps(6);
        h.render().unwrap().save(dir.join("us-scroll-far.png")).unwrap();
    }

    /// Знімок редагування з вивченими нитками й сторожем: `TRANSLY_SHOTS=<тека> cargo test -p transly-app threads_shot -- --ignored`.
    #[test]
    #[ignore]
    fn threads_shot() {
        let Some(dir) = std::env::var_os("TRANSLY_SHOTS").map(std::path::PathBuf::from) else { return };
        std::fs::create_dir_all(&dir).unwrap();
        let mut app = construction_game("threadsshot");
        warm_usage(&app);
        let ring = (0..app.st.row_count(0)).find(|r| app.st.source_of(0, *r) == "Take the ring off").unwrap();
        app.st.row = Some(ring);
        app.focus = true;
        let mut h = harness(app);
        h.state_mut().draft = "Зніми каблучку".into();
        h.state_mut().draft_for = Some((0, ring));
        h.run();
        h.render().unwrap().save(dir.join("27-threads-ok.png")).unwrap();
        h.state_mut().draft = "Бери каблучку".into();
        h.run();
        h.render().unwrap().save(dir.join("27-threads-guard.png")).unwrap();
        // рядок із кодом кольору й перенесенням: у виді «як у грі» нитки теж на місці
        h.state_mut().draft = "\\C[2]Зніми\\C[0]\nкаблучку".into();
        h.run_steps(3);
        h.render().unwrap().save(dir.join("27-threads-codes.png")).unwrap();
    }

    /// Знімок примарних рядків у таблиці й редагуванні: `TRANSLY_SHOTS=<тека> cargo test -p transly-app ghost_shot -- --ignored`.
    #[test]
    #[ignore]
    fn ghost_shot() {
        let Some(dir) = std::env::var_os("TRANSLY_SHOTS").map(std::path::PathBuf::from) else { return };
        std::fs::create_dir_all(&dir).unwrap();
        let base = std::env::temp_dir().join(format!("transly-ui-ghostshot-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let data = base.join("MyGame").join("data");
        std::fs::create_dir_all(&data).unwrap();
        let cmd = |code: i64, p: &str| format!(r#"{{"code":{code},"indent":0,"parameters":[{p}]}}"#);
        let page = |t: &str| format!(r#"{{"conditions":{{}},"list":[{},{},{}],"trigger":0}}"#, cmd(101, r#""",0,0,2"#), cmd(401, &format!("\"{t}\"")), cmd(0, ""));
        let ev = |id: i64, t: &str| format!(r#"{{"id":{id},"name":"EV{id}","x":1,"y":1,"pages":[{}]}}"#, page(t));
        let w = "Welcome to the village, traveler";
        std::fs::write(data.join("Map001.json"), format!(r#"{{"displayName":"Village","events":[null,{},{},{},{},{}]}}"#, ev(1, w), ev(2, "Where is the elder?"), ev(3, w), ev(4, "Take the ring off now"), ev(5, w))).unwrap();
        let mut app = App::default();
        app.st.open_game(&data).unwrap();
        app.st.ask_links();
        let f = app.st.file_names().iter().position(|n| n == "Map001.json").unwrap();
        let rows: Vec<usize> = (0..app.st.row_count(f)).filter(|r| app.st.source_of(f, *r) == w).collect();
        app.st.submit(f, rows[0], "Ласкаво просимо до села, мандрівнику").unwrap();
        app.st.import_memory("Take the ring off\tЗніми каблучку");
        app.st.file = Some(f);
        app.st.row = Some(rows[1]);
        let mut h = harness(app);
        h.run();
        h.render().unwrap().save(dir.join("28-ghost-table.png")).unwrap();
        h.state_mut().focus = true;
        h.run();
        h.render().unwrap().save(dir.join("28-ghost-edit.png")).unwrap();
        h.state_mut().focus = false;
        h.state_mut().hints_open = true;
        h.run_steps(8);
        h.render().unwrap().save(dir.join("28-hints-dialog.png")).unwrap();
    }

    /// Діалоги не пересуваються: вони стоять по центру й затемнюють решту вікна (плаваючих вікон, які можна тягати, у застосунку немає).
    #[test]
    fn dialogs_are_fixed_and_cannot_be_dragged_around() {
        let data = game("fixeddlg");
        let mut app = App::default();
        app.st.open_game(&data).unwrap();
        app.settings = app.st.settings_view();
        let mut h = harness(app);
        h.run();
        let title = |h: &Harness<'static, App>| {
            let b = h.get_by_label("Налаштування проєкту").bounding_box().unwrap();
            (b.x0 as f32, b.y0 as f32)
        };
        let (x0, y0) = title(&h);
        let from = pos2(x0 + 60.0, y0 + 8.0);
        h.input_mut().events.push(egui::Event::PointerMoved(from));
        h.step();
        h.input_mut().events.push(egui::Event::PointerButton { pos: from, button: egui::PointerButton::Primary, pressed: true, modifiers: egui::Modifiers::NONE });
        h.step();
        for k in 1..=4 {
            h.input_mut().events.push(egui::Event::PointerMoved(from + vec2(30.0 * k as f32, 20.0 * k as f32)));
            h.step();
        }
        h.input_mut().events.push(egui::Event::PointerButton { pos: from + vec2(120.0, 80.0), button: egui::PointerButton::Primary, pressed: false, modifiers: egui::Modifiers::NONE });
        h.step();
        h.run();
        assert_eq!(title(&h), (x0, y0), "діалог лишився на місці");
    }

    /// Діалог — як `.adlg` у вебі (числа знято з живого DOM у 1360×800: «Збірка» — вікно 640 по центру під верхньою панеллю 40; заголовок 15/500 у тілі з відступами 16×18,
    /// без «✕»; внизу рядок кнопок з лінією, нижній край кнопок — на 17 від краю вікна, кнопка «Закрити» ліворуч від головної).
    #[test]
    fn a_dialog_is_laid_out_like_the_web_adlg() {
        let data = game("adlg");
        let mut app = App::default();
        app.st.open_game(&data).unwrap();
        app.build_win = Some(app.st.build_defaults());
        let mut h = harness(app);
        h.run();
        h.run();
        let r = h.ctx.memory(|m| m.area_rect(egui::Id::new(("dlg", "Збірка в гру")))).expect("діалог є");
        assert!((r.width() - 640.0).abs() < 1.5, "ширина 640, а є {}", r.width());
        assert!((r.center().x - 680.0).abs() < 1.0, "по центру вікна по горизонталі");
        // по центру частини під верхньою панеллю (40…800)
        assert!((r.center().y - 420.0).abs() < 1.5, "по центру під верхньою панеллю: {}", r.center().y);
        let t = h.get_by_label("Збірка в гру").bounding_box().unwrap();
        assert!((t.x0 as f32 - (r.left() + 19.0)).abs() < 1.0, "заголовок на 19 від краю (рамка 1 + поле 18): {}", t.x0 as f32 - r.left());
        assert!(t.y0 as f32 > r.top() + 17.0 && (t.y0 as f32) < r.top() + 24.0, "заголовок біля 17 від верху: {}", t.y0 as f32 - r.top());
        assert!(h.query_by_label("Закрити").is_some() && h.query_by_label("✕").is_none(), "кнопка внизу, ✕ немає");
        let cl = h.get_by_label("Закрити").bounding_box().unwrap();
        assert!((r.bottom() - cl.y1 as f32 - 19.0).abs() < 1.5, "низ кнопок на 19 від краю (1 + 16 + 2): {}", r.bottom() - cl.y1 as f32);
        assert!((cl.y1 - cl.y0 - 28.0).abs() < 0.6, "кнопка заввишки 28");
    }

    /// Вікно налаштувань — як `.adlg.st-dlg` у вебі (числа з живого DOM у 1360×800): «Налаштування» 900×640 у (230; 100), дерево 236, рядок дерева «Загальні» 219×28 на (9; 84,5) від кута,
    /// рядок кнопок внизу заввишки 49 (кнопки 28 на 601 від верху); «Налаштування проєкту» 900×700 у (230; 70).
    #[test]
    fn the_settings_dialog_is_laid_out_like_the_web_st_dlg() {
        let data = game("stdlg");
        let mut app = App::default();
        app.st.open_game(&data).unwrap();
        app.app_set = app.st.settings_view();
        let mut h = harness(app);
        h.run();
        h.run();
        let r = h.ctx.memory(|m| m.area_rect(egui::Id::new(("st-dlg", "app")))).expect("вікно є");
        assert!((r.left() - 230.0).abs() < 1.0 && (r.top() - 100.0).abs() < 1.0, "вікно в (230; 100): {:?}", r.min);
        assert!((r.width() - 900.0).abs() < 1.0 && (r.height() - 640.0).abs() < 1.0, "900×640: {:?}", r.size());
        let ti = h.get_by_label("Загальні").bounding_box().unwrap();
        assert!((ti.x0 as f32 - (r.left() + 9.0)).abs() < 1.5 && (ti.y0 as f32 - (r.top() + 84.5)).abs() < 1.5, "рядок дерева на (9; 84,5): ({}; {})", ti.x0 as f32 - r.left(), ti.y0 as f32 - r.top());
        assert!((ti.x1 - ti.x0 - 219.0).abs() < 1.5 && (ti.y1 - ti.y0 - 28.0).abs() < 0.6, "219×28: {}×{}", ti.x1 - ti.x0, ti.y1 - ti.y0);
        let save = h.get_all_by_label("Зберегти").last().unwrap().bounding_box().unwrap();
        assert!((save.y0 as f32 - (r.top() + 601.0)).abs() < 1.5 && (save.y1 - save.y0 - 28.0).abs() < 0.6, "кнопки внизу: {}", save.y0 as f32 - r.top());
        assert!((save.x1 as f32 - (r.right() - 16.0 - 8.0 - 98.3 - 8.0 - 110.4)).abs() < 20.0, "«Зберегти» стоїть ліворуч від «Застосувати» і «Скасувати»: {}", save.x1 as f32);
        // налаштування проєкту: 900×700 і пласке дерево з підписами груп
        h.state_mut().app_set = None;
        h.state_mut().settings = h.state().st.settings_view();
        h.run();
        h.run();
        let p = h.ctx.memory(|m| m.area_rect(egui::Id::new(("st-dlg", "project")))).expect("вікно є");
        assert!((p.left() - 230.0).abs() < 1.0 && (p.top() - 70.0).abs() < 1.0 && (p.width() - 900.0).abs() < 1.0 && (p.height() - 700.0).abs() < 1.0, "900×700 у (230; 70): {:?} {:?}", p.min, p.size());
        let ti = h.get_by_label("Назва й вигляд").bounding_box().unwrap();
        assert!((ti.y0 as f32 - (p.top() + 84.5)).abs() < 1.5, "перша сторінка на 84,5 від верху (пошук і заголовок групи, як у загальних): {}", ti.y0 as f32 - p.top());
    }

    /// Високий діалог у низькому вікні: не вище «вікно − 64», тіло листається, а рядок кнопок лишається внизу вікна діалогу (`position: sticky` у вебі).
    #[test]
    fn a_tall_dialog_keeps_its_buttons_at_the_bottom() {
        let data = game("tall");
        let mut app = App::default();
        app.st.open_game(&data).unwrap();
        app.keys_win = true;
        let mut h = Harness::builder().with_size(egui::vec2(1360.0, 420.0)).build_state(|ctx, app: &mut App| {
            theme::apply(ctx);
            app.frame(ctx);
        }, app);
        for _ in 0..4 {
            h.run();
        }
        let r = h.ctx.memory(|m| m.area_rect(egui::Id::new(("dlg", "Гарячі клавіші")))).expect("діалог є");
        assert!((r.height() - (420.0 - 64.0)).abs() < 1.5, "висота вікно − 64: {}", r.height());
        let cl = h.get_by_label("Закрити").bounding_box().unwrap();
        assert!(cl.y1 as f32 <= r.bottom() && (r.bottom() - cl.y1 as f32 - 3.0).abs() < 1.5, "кнопка внизу вікна діалогу: {} від низу", r.bottom() - cl.y1 as f32);
        // клік по «Закрити» закриває діалог
        h.get_by_label("Закрити").click();
        for _ in 0..4 {
            h.run();
        }
        assert!(!h.state().keys_win);
    }

    /// Поки відкрито діалог, кнопки вікна («Згорнути», «Розгорнути», «Закрити») лишаються над підложкою й працюють (у вебі вони над `.dlg-scrim`).
    #[test]
    fn the_window_buttons_stay_above_a_dialog() {
        let data = game("above");
        let mut app = App::default();
        app.st.open_game(&data).unwrap();
        app.chrome_own = true;
        app.build_win = Some(app.st.build_defaults());
        let mut h = harness(app);
        h.run();
        h.run();
        for label in ["Згорнути вікно", "Розгорнути вікно", "Закрити вікно"] {
            let b = h.get_by_label(label).bounding_box().unwrap();
            let c = pos2((b.x0 + b.x1) as f32 / 2.0, (b.y0 + b.y1) as f32 / 2.0);
            let top = h.ctx.layer_id_at(c).expect("шар під вказівником");
            assert_eq!(top.order, egui::Order::Tooltip, "{label}: над підложкою діалогу, а шар {top:?}");
        }
    }

    /// Знімки розділу «Картинки», мініатюр у таблиці й повного екрана: `TRANSLY_SHOTS=<тека> cargo test -p transly-app pictures_shots -- --ignored`.
    #[test]
    #[ignore]
    fn pictures_shots() {
        let Some(out) = std::env::var_os("TRANSLY_SHOTS").map(std::path::PathBuf::from) else { return };
        std::fs::create_dir_all(&out).unwrap();
        let base = std::env::temp_dir().join(format!("transly-ui-picshot-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let root = base.join("MyGame");
        let data = root.join("data");
        std::fs::create_dir_all(&data).unwrap();
        std::fs::create_dir_all(root.join("img").join("system")).unwrap();
        std::fs::create_dir_all(root.join("img").join("pictures")).unwrap();
        std::fs::create_dir_all(root.join("img").join("faces")).unwrap();
        let items: Vec<String> = (1..=8).map(|i| format!(r#"{{"id":{i},"name":"Item {i}","description":"Description of item {i}","iconIndex":{},"note":"{}"}}"#, i * 3, if i == 1 { "<Picture: big>" } else { "" })).collect();
        std::fs::write(data.join("Items.json"), format!("[null,{}]", items.join(","))).unwrap();
        // піксельна «таблиця іконок» 16×16 по 32 px із візерунком, щоб масштаб було видно
        let mut icons = image::RgbaImage::from_pixel(512, 64, image::Rgba([0, 0, 0, 0]));
        for n in 0..32u32 {
            for y in 0..32 {
                for x in 0..32 {
                    let on = ((x / 4 + y / 4) % 2 == 0) && (4..28).contains(&x) && (4..28).contains(&y);
                    if on {
                        icons.put_pixel((n % 16) * 32 + x, (n / 16) * 32 + y, image::Rgba([(60 + n * 6) as u8, 180 - n as u8 * 3, 90 + n as u8 * 4, 255]));
                    }
                }
            }
        }
        icons.save(root.join("img").join("system").join("IconSet.png")).unwrap();
        // `Window.png` для знімка: потрібна лише палітра кольорів тексту
        let mut skin = image::RgbaImage::from_pixel(192, 192, image::Rgba([0, 0, 0, 0]));
        for n in 0..32u32 {
            let (cx, cy) = (96 + (n % 8) * 12, 144 + (n / 8) * 12);
            let c = super::GAME_COLORS[n as usize];
            for y in 0..12 {
                for x in 0..12 {
                    skin.put_pixel(cx + x, cy + y, image::Rgba([c.0, c.1, c.2, 255]));
                }
            }
        }
        skin.save(root.join("img").join("system").join("Window.png")).unwrap();
        let mut big = image::RgbaImage::from_pixel(96, 54, image::Rgba([40, 90, 160, 255]));
        for y in 20..54 {
            for x in 10..80 {
                if (x + y) % 9 < 4 {
                    big.put_pixel(x, y, image::Rgba([90, 170, 90, 255]));
                }
            }
        }
        big.save(root.join("img").join("pictures").join("big.png")).unwrap();
        let mut app = App::default();
        app.st.open_game(&root).unwrap();
        app.st.file = Some(0);
        app.st.row = Some(0);
        let mut h = harness(app);
        let shot = |h: &mut Harness<'static, App>, n: &str| {
            h.run();
            h.run();
            h.render().unwrap().save(out.join(format!("{n}.png"))).unwrap();
        };
        shot(&mut h, "p1-table");
        h.state_mut().focus = true;
        h.state_mut().rail = 1;
        shot(&mut h, "p2-edit");
        h.state_mut().pic_view = Some(pictures::PicView { idx: 1, zoom: 0.0, bg: 0 });
        shot(&mut h, "p4-fullscreen");
    }

    /// Картка «Копії» в редагуванні: видно, головний рядок чи ні, а «Показати ще» відкриває таблицю з оригіналом у пошуку.
    #[test]
    fn copies_card_shows_the_main_row_and_opens_the_table_with_search() {
        let base = std::env::temp_dir().join(format!("transly-copies-card-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let root = base.join("MyGame");
        let data = root.join("data");
        std::fs::create_dir_all(&data).unwrap();
        std::fs::write(data.join("Items.json"), r#"[null,{"id":1,"name":"Potion","description":"a","iconIndex":0,"note":""},{"id":2,"name":"Potion","description":"b","iconIndex":0,"note":""},{"id":3,"name":"Potion","description":"c","iconIndex":0,"note":""}]"#).unwrap();
        let mut app = App::default();
        app.st.open_game(&root).unwrap();
        let ri = (0..app.st.row_count(0)).find(|r| app.st.source_of(0, *r) == "Potion").unwrap();
        let _ = app.st.submit(0, ri, "Зілля");
        app.st.row = Some(ri);
        app.focus = true;
        let mut h = harness(app);
        h.run();
        h.run();
        assert!(h.query_by_label("Повтори: меню").is_some(), "капсула «Повтори» в нижній панелі поля");
        assert_eq!(h.state().st.link_flags(0, ri), Some((true, false)), "перший надісланий рядок став головним сам");
        h.get_by_label("Повтори: меню").click();
        h.run();
        h.run();
        h.get_by_label("Зняти головного").click();
        h.run();
        h.run();
        assert_eq!(h.state().st.link_flags(0, ri), Some((false, false)), "головного знято");
        h.get_by_label("Повтори: меню").click();
        h.run();
        h.run();
        h.get_by_label("Зробити головним").click();
        h.run();
        h.run();
        assert_eq!(h.state().st.link_flags(0, ri), Some((true, false)), "рядок знову головний");
        assert!(h.query_by_label("Показати в таблиці").is_none(), "меню закрилось після вибору");
        h.get_by_label("Повтори: меню").click();
        h.run();
        h.run();
        h.get_by_label("Показати в таблиці").click();
        h.run();
        h.run();
        let st = h.state();
        assert_eq!(st.st.search, "Potion", "оригінал уписано в пошук");
        assert!(!st.focus, "відкрито таблицю");
        let _ = std::fs::remove_dir_all(&base);
    }

    /// Головний повтор: перший надісланий рядок стає головним сам, вичитаний інший заміняє невичитаного головного, а «Надіслати» одразу
    /// поширює переклад на повтори.
    #[test]
    fn main_repeat_follows_the_first_sent_and_the_approved_row_and_send_spreads() {
        let base = std::env::temp_dir().join(format!("transly-auto-main-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let root = base.join("MyGame");
        let data = root.join("data");
        std::fs::create_dir_all(&data).unwrap();
        let items: Vec<String> = (1..=4).map(|i| format!(r#"{{"id":{i},"name":"Potion","description":"d{i}","iconIndex":0,"note":""}}"#)).collect();
        std::fs::write(data.join("Items.json"), format!("[null,{}]", items.join(","))).unwrap();
        let mut app = App::default();
        app.st.open_game(&root).unwrap();
        let rows: Vec<usize> = (0..app.st.row_count(0)).filter(|r| app.st.source_of(0, *r) == "Potion").collect();
        assert_eq!(rows.len(), 4);
        app.st.submit(0, rows[0], "Зілля").unwrap();
        assert_eq!(app.st.link_flags(0, rows[0]), Some((true, false)), "перший перекладений — головний");
        app.st.submit(0, rows[1], "Напій").unwrap();
        assert_eq!(app.st.link_flags(0, rows[1]), Some((false, false)), "другий надісланий головним не стає");
        app.st.approve_row(0, rows[1]).unwrap();
        assert_eq!(app.st.link_flags(0, rows[1]), Some((true, false)), "вичитаний рядок замінив невичитаного головного");
        app.st.submit(0, rows[2], "Ліки").unwrap();
        app.st.approve_row(0, rows[2]).unwrap();
        assert_eq!(app.st.link_flags(0, rows[2]), Some((false, false)), "головний уже вичитаний — не міняється");
        assert_eq!(app.st.link_flags(0, rows[1]), Some((true, false)));
        // «Надіслати» поширює на порожні повтори
        let mut app2 = App::default();
        app2.st.open_game(&root).unwrap();
        app2.st.row = Some(rows[3]);
        app2.focus = true;
        app2.st.edit(0, rows[3], "Еліксир");
        let mut h = harness(app2);
        h.run_steps(3);
        h.get_by_label("Надіслати на вичитку").click();
        h.run_steps(3);
        let st = &h.state().st;
        assert!(rows[..3].iter().all(|r| st.target_of(0, *r) == "Еліксир"), "повтори отримали переклад");
        let _ = std::fs::remove_dir_all(&base);
    }

    /// Знімки вікон і діалогів у двох розмірах (пошук візуальних конфліктів): `TRANSLY_SHOTS=<тека> cargo test -p transly-app visual_windows -- --ignored`.
    #[test]
    #[ignore]
    fn visual_windows() {
        let Some(out) = std::env::var_os("TRANSLY_SHOTS").map(std::path::PathBuf::from) else { return };
        std::fs::create_dir_all(&out).unwrap();
        let base = std::env::temp_dir().join(format!("transly-ui-windows-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let root = base.join("MyGame");
        let data = root.join("data");
        std::fs::create_dir_all(&data).unwrap();
        std::fs::create_dir_all(root.join("img").join("system")).unwrap();
        let long = "The old village elder, who had lived there for more than eighty winters, slowly took his heavy woollen cloak off";
        let items: Vec<String> = (1..=6).map(|i| format!(r#"{{"id":{i},"name":"Potion {i}","description":"{long} ({i})","iconIndex":{},"note":""}}"#, i * 3)).collect();
        std::fs::write(data.join("Items.json"), format!("[null,{}]", items.join(","))).unwrap();
        let list: Vec<String> = (0..6).flat_map(|i| vec![format!(r#"{{"code":101,"indent":0,"parameters":["",0,0,2,"Elder {i}"]}}"#), format!(r#"{{"code":401,"indent":0,"parameters":["\\C[2]Hello\\C[0] {i}, {long}"]}}"#)]).collect();
        let ev = |id: i64| format!(r#"{{"id":{id},"name":"EV{id}","x":1,"y":1,"pages":[{{"conditions":{{}},"list":[{},{{"code":0,"indent":0,"parameters":[]}}]}}]}}"#, list.join(","));
        std::fs::write(data.join("Map001.json"), format!(r#"{{"displayName":"Village","events":[null,{},{}]}}"#, ev(1), ev(2))).unwrap();
        for (w, hh) in [(1360.0_f32, 800.0_f32), (1000.0, 600.0)] {
            let mut app = App::default();
            app.st.open_game(&root).unwrap();
            let map_f = app.st.file_names().iter().position(|n| n == "Map001.json").unwrap();
            app.st.switch_file(map_f);
            let first = (0..app.st.row_count(map_f)).find(|r| app.st.source_of(map_f, *r).starts_with("Hello") || app.st.source_of(map_f, *r).contains("Hello")).unwrap_or(1);
            app.st.row = Some(first);
            let mut h = Harness::builder().with_size(egui::vec2(w, hh)).build_state(|ctx, app: &mut App| {
                theme::apply(ctx);
                app.frame(ctx);
            }, app);
            let tag = format!("{}x{}", w as i32, hh as i32);
            let shot = |h: &mut Harness<'static, App>, n: &str| {
                h.run();
                h.run();
                h.render().unwrap().save(out.join(format!("{tag}-{n}.png"))).unwrap();
            };
            h.state_mut().left_both = true;
            h.state_mut().rail = 2;
            h.state_mut().scene_mode = true;
            shot(&mut h, "w0-scene");
            h.state_mut().scene_mode = false;
            h.state_mut().focus = false;
            h.state_mut().rail = 0;
            h.state_mut().act_wrap();
            shot(&mut h, "w1-wrap");
            h.state_mut().settings = None;
            h.state_mut().st.set_qa_custom(&[transly_core::qarules::CustomRule { find: vec!["вельми".into(), "дуже-дуже".into()], replace: "дуже".into(), whole: true, level: transly_core::qarules::RuleSeverity::Bad }]);
            h.state_mut().custom_edit = None;
            h.state_mut().act_qa_rules();
            shot(&mut h, "w2-qa-rules");
            h.state_mut().settings = None;
            let bd = h.state().st.build_defaults();
            h.state_mut().build_win = Some(bd);
            shot(&mut h, "w3-build");
            h.state_mut().build_win = None;
            h.state_mut().open_replace();
            shot(&mut h, "w4-find");
            h.state_mut().search_win = None;
            h.state_mut().keys_win = true;
            shot(&mut h, "w5-keys");
            h.state_mut().keys_win = false;
            h.state_mut().activity_win = true;
            shot(&mut h, "w6-activity");
            h.state_mut().activity_win = false;
            h.state_mut().import_win = Some((0, String::new()));
            shot(&mut h, "w7-import");
            h.state_mut().import_win = None;
            h.state_mut().br_win = Some(String::new());
            shot(&mut h, "w8-branches");
            h.state_mut().br_win = None;
            h.state_mut().groups_win = Some(String::new());
            shot(&mut h, "w9-groups");
            h.state_mut().groups_win = None;
            if let Some(v) = h.state().st.settings_view() {
                h.state_mut().settings = Some(v);
                shot(&mut h, "wa-project-settings");
                h.state_mut().settings = None;
            }
            h.run();
            h.run();
            if let Some(b) = h.query_by_label("Головне меню") {
                b.click();
                shot(&mut h, "wc-burger");
                h.state_mut().menu_row = false;
            }
            h.run();
            if let Some(b) = h.query_by_label("+ фільтр") {
                b.click();
                shot(&mut h, "wd-filter");
            }
            h.state_mut().search_win = Some(usearch::SearchUi::new(""));
            shot(&mut h, "wb-search");
            h.state_mut().search_win = None;
            h.state_mut().act_lang();
            shot(&mut h, "we-lang");
            h.state_mut().settings = None;
            h.state_mut().hints_open = true;
            shot(&mut h, "wg-autofill");
            h.state_mut().hints_open = false;
            let rr = h.state().focus;
            let _ = rr;
            let (f0, r0) = (h.state().st.file.unwrap(), h.state().st.row.unwrap());
            h.state_mut().st.comment(f0, r0, "Це довгий коментар до рядка, який має переноситися в кілька рядків у вузькій правій колонці без обрізання.");
            h.state_mut().right_secs = [[true, true, true, false], [true, true, true, false]];
            h.state_mut().right_force = true;
            shot(&mut h, "wi-right-panels");
        }
    }

    /// Матриця знімків для пошуку візуальних конфліктів: режими × розміри вікна, з довгими текстами, кодами піктограм, копіями
    /// й помилками QA: `TRANSLY_SHOTS=<тека> cargo test -p transly-app visual_matrix -- --ignored`.
    #[test]
    #[ignore]
    fn visual_matrix() {
        let Some(out) = std::env::var_os("TRANSLY_SHOTS").map(std::path::PathBuf::from) else { return };
        std::fs::create_dir_all(&out).unwrap();
        let base = std::env::temp_dir().join(format!("transly-ui-matrix-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let root = base.join("MyGame");
        let data = root.join("data");
        std::fs::create_dir_all(&data).unwrap();
        std::fs::create_dir_all(root.join("img").join("system")).unwrap();
        let long = "The old village elder, who had lived there for more than eighty winters, slowly took his heavy woollen cloak off and carefully placed it over the back of the wooden chair beside the fire";
        let mut items: Vec<String> = (1..=10).map(|i| format!(r#"{{"id":{i},"name":"Potion","description":"{long} ({i})","iconIndex":{},"note":""}}"#, i * 3)).collect();
        items.push(r#"{"id":11,"name":"\\>\\i[73]\\}ARIN\\{\\< «I will teach you to run away! Ha-ha-ha»","description":"x","iconIndex":0,"note":""}"#.to_string());
        items.push(r#"{"id":12,"name":"SuperlongunbrokenwordwithoutanyspacesthatcannotwrapSuperlongunbrokenwordwithoutanyspaces","description":"y","iconIndex":0,"note":""}"#.to_string());
        std::fs::write(data.join("Items.json"), format!("[null,{}]", items.join(","))).unwrap();
        let mut icons = image::RgbaImage::from_pixel(512, 384, image::Rgba([0, 0, 0, 0]));
        for n in 0..96u32 {
            for y in 3..29 {
                for x in 3..29 {
                    icons.put_pixel((n % 16) * 32 + x, (n / 16) * 32 + y, image::Rgba([(60 + n * 2) as u8, 200 - n as u8, 90 + n as u8, 255]));
                }
            }
        }
        icons.save(root.join("img").join("system").join("IconSet.png")).unwrap();
        let list: Vec<String> = (0..6).flat_map(|i| vec![format!(r#"{{"code":101,"indent":0,"parameters":["",0,0,2,"Elder {i}"]}}"#), format!(r#"{{"code":401,"indent":0,"parameters":["\\C[2]Hello\\C[0] {i}, {long}"]}}"#)]).collect();
        let ev = |id: i64| format!(r#"{{"id":{id},"name":"EV{id}","x":1,"y":1,"pages":[{{"conditions":{{}},"list":[{},{{"code":0,"indent":0,"parameters":[]}}]}}]}}"#, list.join(","));
        std::fs::write(data.join("Map001.json"), format!(r#"{{"displayName":"Village of the Old Elders and Very Long Names","events":[null,{},{}]}}"#, ev(1), ev(2))).unwrap();
        let sizes: [(f32, f32); 3] = [(1360.0, 800.0), (1280.0, 720.0), (1000.0, 600.0)];
        for (w, hh) in sizes {
            let mut app = App::default();
            app.st.open_game(&root).unwrap();
            let items_f = app.st.file_names().iter().position(|n| n == "Items.json").unwrap();
            app.st.switch_file(items_f);
            let r0 = (0..app.st.row_count(items_f)).find(|r| app.st.source_of(items_f, *r) == "Potion").unwrap();
            let _ = app.st.submit(items_f, r0, "Зілля з дуже довгою назвою, що не вміщається в одну лінію клітинки й переноситься на кілька рядків угору");
            app.st.row = Some(r0);
            let mut h = Harness::builder().with_size(egui::vec2(w, hh)).build_state(|ctx, app: &mut App| {
                theme::apply(ctx);
                app.frame(ctx);
            }, app);
            let tag = format!("{}x{}", w as i32, hh as i32);
            let shot = |h: &mut Harness<'static, App>, n: &str| {
                h.run();
                h.run();
                h.render().unwrap().save(out.join(format!("{tag}-{n}.png"))).unwrap();
            };
            shot(&mut h, "1-table");
            h.state_mut().focus = true;
            h.state_mut().rail = 1;
            shot(&mut h, "2-edit");
            h.state_mut().focus = false;
            h.state_mut().left_both = true;
            h.state_mut().rail = 2;
            let map_f = h.state().st.file_names().iter().position(|n| n == "Map001.json").unwrap();
            h.state_mut().st.switch_file(map_f);
            h.state_mut().st.row = Some(0);
            h.state_mut().scene_mode = true;
            shot(&mut h, "3-scene");
            h.state_mut().scene_mode = false;
            h.state_mut().lex_open = true;
            shot(&mut h, "4-glossary");
            // клавіатурне кільце: кілька Tab у «Редагуванні»
            h.state_mut().lex_open = false;
            h.state_mut().focus = true;
            h.state_mut().left_both = false;
            h.state_mut().rail = 1;
            let items_f2 = h.state().st.file_names().iter().position(|n| n == "Items.json").unwrap();
            h.state_mut().st.switch_file(items_f2);
            h.state_mut().st.row = Some(0);
            h.run();
            for _ in 0..30 {
                press(&mut h, egui::Modifiers::NONE, egui::Key::Tab);
                h.run();
            }
            shot(&mut h, "5-tab-ring");
        }
    }

    /// У вузькому вікні права колонка згортається до смужки, коли таблиці лишилось би замало місця; клік по смужці показує її.
    #[test]
    fn the_right_column_folds_in_a_narrow_window_and_a_click_brings_it_back() {
        let base = std::env::temp_dir().join(format!("transly-squeeze-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let root = base.join("MyGame");
        std::fs::create_dir_all(root.join("data")).unwrap();
        std::fs::write(root.join("data").join("Items.json"), r#"[null,{"id":1,"name":"Potion","description":"a","iconIndex":0,"note":""}]"#).unwrap();
        let mk = |w: f32| {
            let mut app = App::default();
            app.st.open_game(&root).unwrap();
            app.st.row = Some(0);
            app.right_secs = [[true, false, false, false], [true, false, false, false]];
            Harness::builder().with_size(egui::vec2(w, 640.0)).build_state(|ctx, app: &mut App| {
                theme::apply(ctx);
                app.frame(ctx);
            }, app)
        };
        let mut wide = mk(1360.0);
        wide.run();
        assert!(!wide.state().squeeze_right, "у широкому вікні права колонка на місці");
        let mut narrow = mk(1024.0);
        narrow.run();
        assert!(narrow.state().squeeze_right, "у вузькому вікні для таблиці права колонка згортається");
        narrow.get_by_label("Права панель: Історія рядка: хто, коли й що змінював").click();
        narrow.run();
        narrow.run();
        assert!(!narrow.state().squeeze_right && narrow.state().right_force, "клік по смужці показує колонку попри брак місця");
        assert!(narrow.state().squeeze_left, "а щоб таблиця лишилась придатною, згортається ліва колонка");
        let _ = std::fs::remove_dir_all(&base);
    }

    /// Піктограми замість кодів у «Редагуванні» й «Сценах»: `TRANSLY_SHOTS=<тека> cargo test -p transly-app icons_editor_shot -- --ignored`.
    #[test]
    #[ignore]
    fn icons_editor_shot() {
        let Some(out) = std::env::var_os("TRANSLY_SHOTS").map(std::path::PathBuf::from) else { return };
        std::fs::create_dir_all(&out).unwrap();
        let base = std::env::temp_dir().join(format!("transly-ui-iconedit-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let root = base.join("MyGame");
        let data = root.join("data");
        std::fs::create_dir_all(&data).unwrap();
        std::fs::create_dir_all(root.join("img").join("system")).unwrap();
        std::fs::write(data.join("Items.json"), r#"[null,{"id":1,"name":"\\>\\i[73]\\}ARIN\\{\\< «I will teach you to run away!»","description":"x","iconIndex":0,"note":""}]"#).unwrap();
        let ev = r#"{"id":1,"name":"EV1","x":1,"y":1,"pages":[{"conditions":{},"list":[{"code":101,"indent":0,"parameters":["",0,0,2,"Elder"]},{"code":401,"indent":0,"parameters":["\\i[5]Take this \\i[6] and go"]},{"code":0,"indent":0,"parameters":[]}]}]}"#;
        std::fs::write(data.join("Map001.json"), format!(r#"{{"displayName":"V","events":[null,{ev}]}}"#)).unwrap();
        let mut icons = image::RgbaImage::from_pixel(512, 384, image::Rgba([0, 0, 0, 0]));
        for n in 0..96u32 {
            for y in 3..29 {
                for x in 3..29 {
                    icons.put_pixel((n % 16) * 32 + x, (n / 16) * 32 + y, image::Rgba([(60 + n * 2) as u8, 200 - n as u8, 90 + n as u8, 255]));
                }
            }
        }
        icons.save(root.join("img").join("system").join("IconSet.png")).unwrap();
        let mut app = App::default();
        app.st.open_game(&root).unwrap();
        let items_f = app.st.file_names().iter().position(|n| n == "Items.json").unwrap();
        app.st.switch_file(items_f);
        let r0 = (0..app.st.row_count(items_f)).find(|r| app.st.source_of(items_f, *r).contains("ARIN")).unwrap();
        app.st.edit(items_f, r0, r"\>\i[73]\}АРИН\{\< «Я навчу тебе тікати!»");
        app.st.row = Some(r0);
        app.focus = true;
        app.rail = 1;
        let mut h = harness(app);
        let shot = |h: &mut Harness<'static, App>, n: &str| {
            h.run();
            h.run();
            h.render().unwrap().save(out.join(format!("{n}.png"))).unwrap();
        };
        shot(&mut h, "ie1-edit");
        let map_f = h.state().st.file_names().iter().position(|n| n == "Map001.json").unwrap();
        h.state_mut().st.switch_file(map_f);
        let line = (0..h.state().st.row_count(map_f)).find(|r| h.state().st.source_of(map_f, *r).contains("Take this")).unwrap();
        h.state_mut().st.row = Some(line);
        h.state_mut().st.edit(map_f, line, r"\i[5]Візьми оце \i[6] і йди");
        h.state_mut().left_both = true;
        h.state_mut().rail = 2;
        h.state_mut().scene_mode = true;
        shot(&mut h, "ie2-scene");
    }

    /// Однакові рядки складаються в групу: у списку й таблиці видно один, групу можна розгорнути; вибраний прихований рядок розгортає групу.
    #[test]
    fn identical_rows_fold_into_a_group_that_opens_and_closes() {
        let base = std::env::temp_dir().join(format!("transly-groups-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let root = base.join("MyGame");
        std::fs::create_dir_all(root.join("data")).unwrap();
        let items: Vec<String> = ["Potion", "Ether", "Potion", "Elixir", "Potion", "Ether"].iter().enumerate().map(|(i, n)| format!(r#"{{"id":{},"name":"{n}","description":"d{}","iconIndex":0,"note":""}}"#, i + 1, i + 1)).collect();
        std::fs::write(root.join("data").join("Items.json"), format!("[null,{}]", items.join(","))).unwrap();
        let mut app = App::default();
        app.st.open_game(&root).unwrap();
        let all = app.st.row_count(0);
        assert_eq!(all, 12);
        // 12 рядків: імена Potion×3, Ether×2, Elixir, а опис кожного різний
        let potion = (0..all).filter(|r| app.st.source_of(0, *r) == "Potion").collect::<Vec<_>>();
        assert_eq!(potion.len(), 3);
        assert_eq!(app.st.visible_len(0), all - 2 - 1, "групи згорнуті до першого рядка: Potion −2, Ether −1");
        let g = app.st.group_info(0, potion[0]).unwrap();
        assert_eq!((g.head, g.n, g.open), (potion[0], 3, false));
        assert!(app.st.visible_pos(0, potion[1]).is_none(), "копія у згорнутій групі не в списку");
        app.st.toggle_group(0, potion[0]);
        assert_eq!(app.st.visible_len(0), all - 1, "розгорнута група Potion повертає два рядки");
        assert_eq!(app.st.visible_pos(0, potion[1]), Some(app.st.visible_pos(0, potion[0]).unwrap() + 1), "копії одразу під першим");
        app.st.toggle_group(0, potion[0]);
        assert_eq!(app.st.visible_len(0), all - 3);
        // вибір прихованої копії розгортає групу, а згортання повертає вибір на перший рядок
        app.st.row = Some(potion[2]);
        assert!(app.st.group_info(0, potion[2]).unwrap().open && app.st.visible_pos(0, potion[2]).is_some());
        app.st.toggle_group(0, potion[0]);
        assert_eq!(app.st.row, Some(potion[0]), "група згорнулась, вибір на першому рядку");
        // вимкнене групування повертає всі рядки
        app.st.group_same = false;
        assert_eq!(app.st.visible_len(0), all);
        assert!(app.st.group_info(0, potion[0]).is_none());
        assert_eq!(app.st.visible_all_len(0), all);
        let _ = std::fs::remove_dir_all(&base);
    }

    /// Знімки груп однакових рядків: `TRANSLY_SHOTS=<тека> cargo test -p transly-app groups_shot -- --ignored`.
    #[test]
    #[ignore]
    fn groups_shot() {
        let Some(out) = std::env::var_os("TRANSLY_SHOTS").map(std::path::PathBuf::from) else { return };
        std::fs::create_dir_all(&out).unwrap();
        let base = std::env::temp_dir().join(format!("transly-ui-groups-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let root = base.join("MyGame");
        std::fs::create_dir_all(root.join("data")).unwrap();
        let names = ["Potion", "Ether", "Potion", "Elixir", "Potion", "Ether", "Potion", "Antidote"];
        let items: Vec<String> = names.iter().enumerate().map(|(i, n)| format!(r#"{{"id":{},"name":"{n}","description":"d{}","iconIndex":0,"note":""}}"#, i + 1, i + 1)).collect();
        std::fs::write(root.join("data").join("Items.json"), format!("[null,{}]", items.join(","))).unwrap();
        let mut app = App::default();
        app.st.open_game(&root).unwrap();
        let first = (0..app.st.row_count(0)).find(|r| app.st.source_of(0, *r) == "Potion").unwrap();
        let _ = app.st.submit(0, first, "Зілля");
        app.st.row = Some(first);
        app.focus = true;
        app.rail = 1;
        app.left_both = true;
        let mut h = harness(app);
        h.run();
        h.run();
        h.render().unwrap().save(out.join("g1-collapsed.png")).unwrap();
        h.state_mut().st.toggle_group(0, first);
        h.state_mut().focus = false;
        h.state_mut().rail = 0;
        h.run();
        h.run();
        h.render().unwrap().save(out.join("g2-table-open.png")).unwrap();
    }

    /// Кожна зупинка Tab в основних режимах має назву для читача з екрана (виняток — 2-піксельна смужка прокручування), а кнопки
    /// вікна й роздільники фокус не беруть.
    #[test]
    fn every_tab_stop_has_an_accessible_name() {
        use egui_kittest::kittest::{by, Queryable};
        let base = std::env::temp_dir().join(format!("transly-tabnames-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let root = base.join("MyGame");
        std::fs::create_dir_all(root.join("data")).unwrap();
        let items: Vec<String> = (1..=5).map(|i| format!(r#"{{"id":{i},"name":"Potion {i}","description":"Heals {i}","iconIndex":0,"note":""}}"#)).collect();
        std::fs::write(root.join("data").join("Items.json"), format!("[null,{}]", items.join(","))).unwrap();
        for focus in [false, true] {
            let mut app = App::default();
            app.st.open_game(&root).unwrap();
            app.st.row = Some(0);
            app.focus = focus;
            app.rail = if focus { 1 } else { 0 };
            let mut h = harness(app);
            h.run();
            h.run();
            for i in 0..45 {
                press(&mut h, egui::Modifiers::NONE, egui::Key::Tab);
                h.run();
                let focused = h.query_all(by()).find(|n| n.is_focused());
                if let Some(n) = focused {
                    let label = n.label().unwrap_or_default();
                    let thin = n.bounding_box().is_some_and(|b| b.x1 - b.x0 <= 4.0);
                    assert!(!label.is_empty() || thin, "зупинка Tab №{i} без назви: {n:?}");
                    assert!(!matches!(label.as_str(), "Згорнути вікно" | "Розгорнути вікно" | "Закрити вікно"), "кнопки вікна не беруть Tab");
                }
            }
        }
    }

    /// Звіт про порядок Tab (доступність з клавіатури): `cargo test -p transly-app tab_order_report -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn tab_order_report() {
        use egui_kittest::kittest::{by, Queryable};
        let base = std::env::temp_dir().join(format!("transly-tab-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let root = base.join("MyGame");
        std::fs::create_dir_all(root.join("data")).unwrap();
        let items: Vec<String> = (1..=6).map(|i| format!(r#"{{"id":{i},"name":"Potion {i}","description":"Heals {i}","iconIndex":0,"note":""}}"#)).collect();
        std::fs::write(root.join("data").join("Items.json"), format!("[null,{}]", items.join(","))).unwrap();
        for (mode, focus) in [("Таблиця", false), ("Редагування", true)] {
            let mut app = App::default();
            app.st.open_game(&root).unwrap();
            app.st.row = Some(0);
            app.focus = focus;
            app.rail = if focus { 1 } else { 0 };
            let mut h = harness(app);
            h.run();
            h.run();
            let mut seen: Vec<String> = Vec::new();
            let mut repeats = 0;
            println!("=== {mode} ===");
            for i in 0..90 {
                press(&mut h, egui::Modifiers::NONE, egui::Key::Tab);
                h.run();
                let label = h.query_all(by()).find(|n| n.is_focused()).map(|n| { let b = n.bounding_box().map(|b| format!(" @({:.0},{:.0} {:.0}×{:.0})", b.x0, b.y0, b.x1 - b.x0, b.y1 - b.y0)).unwrap_or_default(); format!("{:?} «{}»{}", n.role(), n.label().unwrap_or_default(), if n.label().is_none() { b } else { String::new() }) }).unwrap_or_else(|| "— (нічого не в фокусі)".into());
                if seen.last() == Some(&label) {
                    repeats += 1;
                } else {
                    println!("{i:>2}: {label}");
                }
                seen.push(label);
            }
            let uniq: std::collections::BTreeSet<&String> = seen.iter().collect();
            println!("унікальних зупинок: {}, повторів поспіль: {repeats}", uniq.len());
        }
    }

    /// Відтінок із назви проєкту не потрапляє в синій діапазон (колір стану «надіслано»), а обраний вручну лишається як є.
    #[test]
    fn the_name_hue_keeps_away_from_the_sent_blue_but_a_chosen_hue_is_untouched() {
        let name = (0..400).map(|i| format!("Game {i}")).find(|n| (196..=235).contains(&transly_core::theme::theme_hue(n, None))).expect("є назва із синім відтінком");
        let core = transly_core::theme::theme_hue(&name, None);
        assert_eq!(theme::project_hue(&name, None), core + 45);
        assert_eq!(theme::project_hue(&name, Some(&serde_json::json!(core))), core, "обраний вручну не зсувається");
        for i in 0..400 {
            let h = theme::project_hue(&format!("Game {i}"), None);
            assert!(!(196..=235).contains(&h), "{i}: {h}");
        }
    }

    /// Палітра Ctrl+K знаходить команди за назвою, «>» показує лише команди, Enter/клік виконує.
    #[test]
    fn the_palette_finds_and_runs_commands() {
        let data = game("palette");
        let mut app = App::default();
        app.st.open_game(&data).unwrap();
        app.search_win = Some(usearch::SearchUi::new(">глосар"));
        let mut h = harness(app);
        h.run();
        h.run();
        assert!(h.query_by_label_contains("Глосарій").is_some(), "команда «Глосарій» у списку");
        h.get_by_label_contains("Глосарій").click();
        h.run();
        h.run();
        assert!(h.state().lex_open, "команда виконана");
        assert!(h.state().search_win.is_none(), "палітру закрито");
        // звичайний запит додає команди, коли збігається назва
        h.state_mut().lex_open = false;
        h.state_mut().search_win = Some(usearch::SearchUi::new("режим"));
        h.run();
        h.run();
        assert!(h.query_by_label_contains("Режим: Редагування").is_some());
    }

    fn usearch_game(name: &str) -> (App, usize) {
        let data = game(name);
        let mut app = App::default();
        app.st.open_game(&data).unwrap();
        let f = app.st.file_names().iter().position(|n| n == "Actors.json").unwrap();
        (app, f)
    }

    /// Область пошуку вибирається в меню «Усе N ▾» (без галочок: поточна — зелена плашка); у «Рядки гри» лишаються лише рядки.
    #[test]
    fn the_search_scope_menu_switches_the_list() {
        let (mut app, _f) = usearch_game("uscope");
        app.search_win = Some(usearch::SearchUi::new("Hero"));
        let mut h = harness(app);
        h.run_steps(3);
        h.get_by_label("Область пошуку").click();
        h.run_steps(3);
        h.get_by_label("Рядки гри").click();
        h.run_steps(3);
        assert_eq!(h.state().search_win.as_ref().map(|s| s.scope), Some(usearch::Scope::Rows));
        assert!(h.state().search_win.as_ref().is_some_and(|s| s.sel == 0));
    }

    /// Фільтр «Без перекладу» у меню фільтрів лишає тільки порожні рядки.
    #[test]
    fn the_filter_menu_keeps_only_untranslated_rows() {
        let (mut app, f) = usearch_game("ufilter");
        let r = (0..app.st.row_count(f)).find(|r| app.st.source_of(f, *r) == "Hero").unwrap();
        app.st.edit(f, r, "Герой");
        app.search_win = Some(usearch::SearchUi::new("Hero"));
        let q = |app: &App| app.search_query_of(app.search_win.as_ref().unwrap());
        let before = app.st.search_unified(&q(&app), false).rows.len();
        let mut h = harness(app);
        h.run_steps(3);
        h.get_by_label("Фільтри: де шукати, файли, стан рядка").click();
        h.run_steps(3);
        h.get_by_label("Без перекладу").click();
        h.run_steps(3);
        let s = h.state().search_win.as_ref().unwrap();
        assert_eq!(s.state, state::StateFilter::Untranslated);
        let after = h.state().st.search_unified(&h.state().search_query_of(s), false).rows.len();
        assert!(after < before, "переклад Hero зник із результатів: {before} → {after}");
    }

    /// Заміна: прапорці по рядках, «Замінити все» міняє переклади однією дією, вичитані не чіпаються, «Скасувати» повертає.
    #[test]
    fn replace_in_the_search_window_is_one_undoable_action() {
        let (mut app, f) = usearch_game("urep");
        let r = (0..app.st.row_count(f)).find(|r| app.st.source_of(f, *r) == "Hero").unwrap();
        app.st.edit(f, r, "Старий герой");
        let mut ui = usearch::SearchUi::new("герой");
        ui.rep = true;
        ui.repl = "воїн".into();
        app.search_win = Some(ui);
        let mut h = harness(app);
        h.run_steps(3);
        h.get_by_label_contains("Замінити все (1)").click();
        h.run_steps(3);
        assert_eq!(h.state().st.target_of(f, r), "Старий воїн");
        assert!(h.state().message.starts_with("Замінено в рядках: 1"), "{}", h.state().message);
        h.state_mut().st.undo_last();
        assert_eq!(h.state().st.target_of(f, r), "Старий герой");
    }

    /// Клік по затемненню закриває вікно, Alt+Enter позначає порожній рядок системним.
    #[test]
    fn the_scrim_closes_the_search_and_alt_enter_marks_a_row_as_system() {
        let (mut app, f) = usearch_game("uscrim");
        let r = (0..app.st.row_count(f)).find(|r| app.st.source_of(f, *r) == "Hero").unwrap();
        app.search_win = Some(usearch::SearchUi::new("Hero"));
        let mut h = harness(app);
        h.run_steps(3);
        press(&mut h, egui::Modifiers::ALT, egui::Key::Enter);
        h.run_steps(2);
        assert!(h.state().st.is_system_row(f, r), "{}", h.state().message);
        let p = egui::pos2(8.0, 400.0);
        press_at(&mut h, p);
        h.run_steps(3);
        assert!(h.state().search_win.is_none(), "клік по затемненню закрив вікно");
    }

    /// Знімки щільного списку «Рядки» (з зеброю й без): `TRANSLY_SHOTS=<тека> cargo test -p transly-app rows_density_shot -- --ignored`.
    #[test]
    #[ignore]
    fn rows_density_shot() {
        let Some(out) = std::env::var_os("TRANSLY_SHOTS").map(std::path::PathBuf::from) else { return };
        std::fs::create_dir_all(&out).unwrap();
        let base = std::env::temp_dir().join(format!("transly-ui-density-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let root = base.join("MyGame");
        std::fs::create_dir_all(root.join("data")).unwrap();
        let names = ["Potion", "Ether", "Elixir", "Antidote", "Hi-Potion", "Phoenix Down", "Tent", "Cottage"];
        let items: Vec<String> = names.iter().enumerate().map(|(i, n)| format!(r#"{{"id":{},"name":"{n}","description":"Restores some health to one ally, number {i}.","iconIndex":0,"note":""}}"#, i + 1)).collect();
        std::fs::write(root.join("data").join("Items.json"), format!("[null,{}]", items.join(","))).unwrap();
        let mut app = App::default();
        app.st.open_game(&root).unwrap();
        let _ = app.st.submit(0, 0, "Зілля");
        let _ = app.st.submit(0, 2, "Ефір");
        app.st.row = Some(2);
        app.focus = true;
        app.rail = 1;
        let mut h = harness(app);
        h.run();
        h.run();
        h.render().unwrap().save(out.join("d1-compact.png")).unwrap();
        h.state_mut().rows_zebra = true;
        h.run();
        h.run();
        h.render().unwrap().save(out.join("d2-zebra.png")).unwrap();
    }

    /// Рядки, що заходять за краї списку на півдорозі гортання (знімки): `TRANSLY_SHOTS=<тека> cargo test -p transly-app scroll_edge_shot -- --ignored`.
    #[test]
    #[ignore]
    fn scroll_edge_shot() {
        let Some(out) = std::env::var_os("TRANSLY_SHOTS").map(std::path::PathBuf::from) else { return };
        std::fs::create_dir_all(&out).unwrap();
        let base = std::env::temp_dir().join(format!("transly-ui-edge-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let root = base.join("MyGame");
        std::fs::create_dir_all(root.join("data")).unwrap();
        let items: Vec<String> = (1..=80).map(|i| format!(r#"{{"id":{i},"name":"Item number {i}","description":"A fairly long description that goes on and on for item {i}, so the row is wide.","iconIndex":0,"note":""}}"#)).collect();
        std::fs::write(root.join("data").join("Items.json"), format!("[null,{}]", items.join(","))).unwrap();
        let mut app = App::default();
        app.st.open_game(&root).unwrap();
        app.st.row = Some(0);
        let mut h = Harness::builder().with_size(egui::vec2(1000.0, 600.0)).build_state(|ctx, app: &mut App| {
            theme::apply(ctx);
            app.frame(ctx);
        }, app);
        h.run();
        h.run();
        let wheel = |h: &mut Harness<'static, App>, at: egui::Pos2, dy: f32| {
            h.input_mut().events.push(egui::Event::PointerMoved(at));
            h.input_mut().events.push(egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Point, delta: vec2(0.0, dy), modifiers: Default::default() });
            h.run_steps(14);
        };
        wheel(&mut h, pos2(600.0, 300.0), -333.0);
        h.render().unwrap().save(out.join("edge-table.png")).unwrap();
        h.state_mut().focus = true;
        h.state_mut().rail = 1;
        h.run();
        h.run();
        wheel(&mut h, pos2(250.0, 300.0), -333.0);
        h.render().unwrap().save(out.join("edge-rows.png")).unwrap();
    }

    /// Другий прохід пошуку конфліктів: сцена зі справжніми діалогами, розгорнуті групи, випадні списки: `TRANSLY_SHOTS=<тека> cargo test -p transly-app visual_states -- --ignored`.
    #[test]
    #[ignore]
    fn visual_states() {
        let Some(out) = std::env::var_os("TRANSLY_SHOTS").map(std::path::PathBuf::from) else { return };
        std::fs::create_dir_all(&out).unwrap();
        let base = std::env::temp_dir().join(format!("transly-ui-states-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let root = base.join("MyGame");
        let data = root.join("data");
        std::fs::create_dir_all(&data).unwrap();
        let names = ["Potion", "Ether", "Potion", "Elixir", "Potion", "Ether"];
        let items: Vec<String> = names.iter().enumerate().map(|(i, n)| format!(r#"{{"id":{},"name":"{n}","description":"Restores some health to one ally, number {i}.","iconIndex":0,"note":""}}"#, i + 1)).collect();
        std::fs::write(data.join("Items.json"), format!("[null,{}]", items.join(","))).unwrap();
        let lines = [("Elder", "The hall is silent."), ("Marina", "Hello? Is someone there?"), ("Elder", "Come closer, child, and tell me why you came all this way through the cold."), ("Marina", "I was told to find you here."), ("Elder", "Then you were told right.")];
        let list: Vec<String> = lines.iter().flat_map(|(who, t)| vec![format!(r#"{{"code":101,"indent":0,"parameters":["",0,0,2,"{who}"]}}"#), format!(r#"{{"code":401,"indent":0,"parameters":["{t}"]}}"#)]).chain(std::iter::once(r#"{"code":0,"indent":0,"parameters":[]}"#.to_string())).collect();
        std::fs::write(data.join("Map001.json"), format!(r#"{{"displayName":"Hall","events":[null,{{"id":1,"name":"EV1","x":1,"y":1,"pages":[{{"conditions":{{}},"list":[{}]}}]}}]}}"#, list.join(","))).unwrap();
        for (w, hh) in [(1280.0_f32, 720.0_f32), (1000.0, 600.0)] {
            let mut app = App::default();
            app.st.open_game(&root).unwrap();
            let tag = format!("{}x{}", w as i32, hh as i32);
            let mut h = Harness::builder().with_size(egui::vec2(w, hh)).build_state(|ctx, app: &mut App| {
                theme::apply(ctx);
                app.frame(ctx);
            }, app);
            let shot = |h: &mut Harness<'static, App>, n: &str| {
                h.run();
                h.run();
                h.render().unwrap().save(out.join(format!("{tag}-{n}.png"))).unwrap();
            };
            let items_f = h.state().st.file_names().iter().position(|n| n == "Items.json").unwrap();
            let map_f = h.state().st.file_names().iter().position(|n| n == "Map001.json").unwrap();
            // сцена
            h.state_mut().st.switch_file(map_f);
            let line = (0..h.state().st.row_count(map_f)).find(|r| h.state().st.source_of(map_f, *r).starts_with("Come closer")).unwrap();
            h.state_mut().st.row = Some(line);
            let _ = h.state_mut().st.submit(map_f, line, "Підійди ближче, дитино, і розкажи, чому ти прийшла аж сюди крізь холод.");
            h.state_mut().scene_mode = true;
            h.state_mut().left_both = true;
            h.state_mut().rail = 2;
            shot(&mut h, "s1-scene");
            h.state_mut().scene_mode = false;
            // таблиця, групи розгорнуто
            h.state_mut().st.switch_file(items_f);
            let first = (0..h.state().st.row_count(items_f)).find(|r| h.state().st.source_of(items_f, *r) == "Potion").unwrap();
            h.state_mut().st.row = Some(first);
            h.state_mut().st.toggle_group(items_f, first);
            h.state_mut().left_both = false;
            h.state_mut().rail = 0;
            shot(&mut h, "s2-table-group-open");
            // редагування з розгорнутою групою в щільному списку
            h.state_mut().focus = true;
            h.state_mut().rail = 1;
            shot(&mut h, "s3-edit-group-open");
            // випадні: фільтри, сповіщення
            h.state_mut().focus = false;
            h.state_mut().rail = 0;
            if let Some(b) = h.query_by_label("Додати фільтр") {
                b.click();
                shot(&mut h, "s4-filter-popup");
            }
            h.state_mut().search_win = Some(usearch::SearchUi::new(""));
            shot(&mut h, "s5-palette");
            h.state_mut().search_win = Some(usearch::SearchUi::new(">режим"));
            shot(&mut h, "s6-palette-commands");
            h.state_mut().search_win = None;
            h.run();
            if let Some(b) = h.query_by_label("Фільтри") {
                b.click();
                shot(&mut h, "s7-search-field");
            }
            h.state_mut().win_search[1] = false;
            h.state_mut().st.search.clear();
            h.run();
            if let Some(b) = h.query_by_label_contains("QA:") {
                b.click();
                shot(&mut h, "s8-bell");
            }
        }
    }

    /// Зіставлення літер між текстом і тим, що показано «як у грі» (перенесення, дефіс, сховані коди): за ним нитки ставляться й у таких рядках.
    #[test]
    fn term_threads_find_their_words_in_the_game_view_too() {
        let m = layout::align_chars("Він \\C[2]узяв\\C[0] меч і пішов", "Він узяв меч\nі пі-\nшов").unwrap();
        let at = |s: &str, from: usize| s.chars().skip(from).position(|c| c == 'м').map(|p| p + from).unwrap();
        let draft = "Він \\C[2]узяв\\C[0] меч і пішов";
        let shown = "Він узяв меч\nі пі-\nшов";
        assert_eq!(m[at(draft, 0)], Some(at(shown, 0)), "слово «меч» знайдено після прибраних кодів");
        // обидві форми роду показано однією: літери не збігаються, місць слів не знаємо
        assert!(layout::align_chars("пішов|пішла далі", "пішов далі").is_none());
        // однаковий текст зіставляється один до одного
        assert_eq!(layout::align_chars("а б", "а б").unwrap(), vec![Some(0), None, Some(2)]);
    }

    /// У меню правого кліка на рядках є «Системний: лишити як в оригіналі», він позначає вибрані рядки, а «Повернути системні в роботу» їх знімає.
    #[test]
    fn the_row_menu_marks_rows_as_system_and_returns_them() {
        let data = game("sysmenu");
        let mut app = App::default();
        app.st.open_game(&data).unwrap();
        app.row_menu = Some((egui::pos2(300.0, 200.0), 0, vec![0]));
        let mut h = harness(app);
        h.run_steps(3);
        h.get_by_label_contains("Системний: лишити як в оригіналі").click();
        h.run_steps(2);
        assert!(h.state().st.is_system_row(0, 0), "{}", h.state().message);
        h.state_mut().row_menu = Some((egui::pos2(300.0, 200.0), 0, vec![0]));
        h.run_steps(3);
        h.get_by_label_contains("Повернути системні в роботу").click();
        h.run_steps(2);
        assert!(!h.state().st.is_system_row(0, 0), "{}", h.state().message);
    }

    /// Вписує знак у поле «Правил QA»: клік, виділити все, текст, Enter (значення приймається, коли поле втрачає фокус).
    fn type_sign(h: &mut Harness<'static, App>, label: &str, text: &str) {
        h.get_by_label(label).focus();
        h.run_steps(2);
        press(h, egui::Modifiers::COMMAND, egui::Key::A);
        if text.is_empty() {
            press(h, egui::Modifiers::NONE, egui::Key::Delete);
        } else {
            h.get_by_label(label).type_text(text);
        }
        h.run();
        press(h, egui::Modifiers::NONE, egui::Key::Enter);
        h.run_steps(3);
    }

    /// Вибір знака апострофа в «Правилах QA» одразу змінює його в усіх рядках однією дією, яку можна скасувати.
    #[test]
    fn choosing_an_apostrophe_changes_it_in_every_row_and_can_be_undone() {
        let data = game("apochoice");
        let mut app = App::default();
        app.st.open_game(&data).unwrap();
        let f = app.st.file_names().iter().position(|n| n == "Actors.json").unwrap();
        app.st.submit(f, 0, "Хоробрий м'який герой").unwrap();
        app.act_qa_rules();
        let mut h = harness(app);
        h.run_steps(3);
        type_sign(&mut h, "Апостроф: чим замінити", "ʼ");
        assert_eq!(h.state().st.target_of(f, 0), "Хоробрий мʼякий герой");
        assert!(h.state().message.starts_with("Апостроф ʼ поставлено в рядках: 1"), "{}", h.state().message);
        h.state_mut().st.undo_last();
        assert_eq!(h.state().st.target_of(f, 0), "Хоробрий м'який герой", "скасування повертає знак");
        // порожнє поле («будь-який правильний») нічого не міняє в рядках
        type_sign(&mut h, "Апостроф: чим замінити", "");
        assert_eq!(h.state().st.target_of(f, 0), "Хоробрий м'який герой");
        assert_eq!(h.state().st.qa_keep().0, "any");
    }

    /// Вибір пари лапок чи трьох крапок одразу змінює їх в усіх рядках однією дією, правило QA при цьому не вмикається.
    #[test]
    fn choosing_quotes_or_ellipsis_changes_every_row_and_can_be_undone() {
        let data = game("quoteschoice");
        let mut app = App::default();
        app.st.open_game(&data).unwrap();
        let f = app.st.file_names().iter().position(|n| n == "Actors.json").unwrap();
        app.st.submit(f, 0, "Він сказав «так» і замовк…").unwrap();
        app.act_qa_rules();
        let mut h = harness(app);
        h.run_steps(3);
        type_sign(&mut h, "Лапки: чим замінити", "„“");
        assert_eq!(h.state().st.target_of(f, 0), "Він сказав „так“ і замовк…");
        assert!(h.state().message.starts_with("Лапки „“ поставлено в рядках: 1"), "{}", h.state().message);
        assert!(h.state().st.project.as_ref().unwrap().settings.get("qa").and_then(|q| q.get("rules")).is_none(), "правило QA не вмикається");
        let r = h.state_mut().st.undo_last();
        assert_eq!(h.state().st.target_of(f, 0), "Він сказав «так» і замовк…", "{r}");
        // три крапки: так само окремою дією
        type_sign(&mut h, "Три крапки: чим замінити", "...");
        assert_eq!(h.state().st.target_of(f, 0), "Він сказав «так» і замовк...");
        let r = h.state_mut().st.undo_last();
        assert_eq!(h.state().st.target_of(f, 0), "Він сказав «так» і замовк…", "{r}");
    }

    /// Вибір лапок і крапок у «Правилах QA» зберігається в налаштуваннях проєкту, а правило виправляє рядок під нього.
    #[test]
    fn the_qa_dialog_chooses_quotes_and_ellipsis() {
        let data = game("typochoice");
        let mut app = App::default();
        app.st.open_game(&data).unwrap();
        app.act_qa_rules();
        let mut h = harness(app);
        h.run();
        h.run();
        assert_eq!(h.state().st.qa_typo(), transly_core::qarules::Typo::default());
        type_sign(&mut h, "Лапки: чим замінити", "„“");
        type_sign(&mut h, "Три крапки: чим замінити", "...");
        let t = h.state().st.qa_typo();
        assert_eq!((t.quotes.as_str(), t.ellipsis.as_str()), ("„“", "..."));
        let q = h.state().st.project.as_ref().unwrap().settings.get("qa").cloned().unwrap();
        assert_eq!(q["quotes"], "„“");
        // повернення до типового прибирає ключ з файлу проєкту
        type_sign(&mut h, "Лапки: чим замінити", "«»");
        let q = h.state().st.project.as_ref().unwrap().settings.get("qa").cloned().unwrap();
        assert!(q.get("quotes").is_none(), "{q}");
    }

    #[test]
    fn the_window_size_from_last_time_is_read_safely() {
        assert_eq!(parse_window_geom("1500 900 1"), Some((1500.0, 900.0, true)));
        assert_eq!(parse_window_geom("1500 900 0"), Some((1500.0, 900.0, false)));
        assert_eq!(parse_window_geom("1500 900"), Some((1500.0, 900.0, false)));
        assert_eq!(parse_window_geom("300 200 0"), None, "менше за мінімальний розмір відкидається");
        assert_eq!(parse_window_geom("99999 900 0"), None);
        assert_eq!(parse_window_geom("абв"), None);
    }

    /// PageUp/PageDown/Home/End гортають рядки сторінками, а правий клік на файлі показує меню.
    #[test]
    fn page_keys_move_by_a_screen_and_a_file_has_a_context_menu() {
        let base = std::env::temp_dir().join(format!("transly-ui-pages-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let data = base.join("MyGame").join("data");
        std::fs::create_dir_all(&data).unwrap();
        let rows: Vec<String> = (1..=200).map(|i| format!(r#"{{"id":{i},"name":"Hero {i}","nickname":"","profile":"","note":""}}"#)).collect();
        std::fs::write(data.join("Actors.json"), format!("[null,{}]", rows.join(","))).unwrap();
        let mut app = App::default();
        app.st.open_game(&data).unwrap();
        app.st.row = Some(0);
        let mut h = harness(app);
        h.run();
        h.run();
        let page = h.state().page_rows;
        assert!((3..60).contains(&page), "таблиця повідомила, скільки рядків на екрані: {page}");
        press(&mut h, egui::Modifiers::NONE, egui::Key::PageDown);
        h.run();
        assert_eq!(h.state().st.row, Some(page - 1), "PageDown — на екран униз");
        press(&mut h, egui::Modifiers::NONE, egui::Key::End);
        h.run();
        assert_eq!(h.state().st.row, Some(199));
        press(&mut h, egui::Modifiers::NONE, egui::Key::PageUp);
        h.run();
        assert_eq!(h.state().st.row, Some(199 - (page - 1)));
        press(&mut h, egui::Modifiers::NONE, egui::Key::Home);
        h.run();
        assert_eq!(h.state().st.row, Some(0));
        // правий клік на файлі в дереві
        let c = center_of(&h, "Actors.json");
        h.input_mut().events.push(egui::Event::PointerMoved(c));
        h.input_mut().events.push(egui::Event::PointerButton { pos: c, button: egui::PointerButton::Secondary, pressed: true, modifiers: Default::default() });
        h.input_mut().events.push(egui::Event::PointerButton { pos: c, button: egui::PointerButton::Secondary, pressed: false, modifiers: Default::default() });
        h.run();
        h.run();
        assert!(h.query_by_label("Показати в провіднику").is_some(), "меню файлу відкрилось");
        assert!(h.query_by_label("Копіювати назву файлу").is_some());
        let _ = std::fs::remove_dir_all(&base);
    }

    /// Усі смуги гортання мають однаковий вигляд з теми: тонкі, постійно видимі, з місцем під ними.
    #[test]
    fn scroll_bars_share_one_look_from_the_theme() {
        let ctx = egui::Context::default();
        theme::apply(&ctx);
        let s = ctx.style().spacing.scroll;
        assert!(s.floating && s.floating_width > 0.0 && s.floating_width < s.bar_width && s.dormant_handle_opacity > 0.0 && s.floating_allocated_width >= s.bar_width, "смуга тонка, поки область неактивна, і розгортається біля вказівника; місце під неї лишається, вміст не накрито");
        assert_eq!(ctx.options(|o| o.line_scroll_speed), theme::SCROLL_LINE_PX);
    }

    /// «ґ» не губиться, коли система передала клавішу «\\» без тексту; коли текст прийшов, дубля нема.
    #[test]
    fn the_ukrainian_ge_is_added_when_the_system_sends_the_key_without_text() {
        let key = |modifiers| egui::Event::Key { key: egui::Key::Backslash, physical_key: Some(egui::Key::Backslash), pressed: true, repeat: false, modifiers };
        let mut ev = vec![key(Default::default())];
        add_missing_ge(&mut ev);
        assert!(matches!(ev.last(), Some(egui::Event::Text(t)) if t == "ґ"));
        let mut ev = vec![key(egui::Modifiers::SHIFT)];
        add_missing_ge(&mut ev);
        assert!(matches!(ev.last(), Some(egui::Event::Text(t)) if t == "Ґ"));
        let mut ev = vec![key(Default::default()), egui::Event::Text("ґ".into())];
        add_missing_ge(&mut ev);
        assert_eq!(ev.len(), 2, "текст уже є: нічого не додаємо");
        let mut ev = vec![key(egui::Modifiers::CTRL)];
        add_missing_ge(&mut ev);
        assert_eq!(ev.len(), 1, "швидка клавіша не вводить літер");
        // Ctrl+Alt+«г» (AltGr): без тексту від системи вставляємо «ґ», з текстом — нічого не додаємо; клавіша не лишається швидкою
        let altgr = |shift: bool| egui::Event::Key { key: egui::Key::G, physical_key: Some(egui::Key::G), pressed: true, repeat: false, modifiers: egui::Modifiers { ctrl: true, alt: true, shift, ..Default::default() } };
        let mut ev = vec![altgr(false)];
        add_missing_ge(&mut ev);
        assert!(matches!(ev.as_slice(), [egui::Event::Text(t)] if t == "ґ"), "{ev:?}");
        let mut ev = vec![altgr(true)];
        add_missing_ge(&mut ev);
        assert!(matches!(ev.as_slice(), [egui::Event::Text(t)] if t == "Ґ"), "{ev:?}");
        let mut ev = vec![altgr(false), egui::Event::Text("ґ".into())];
        add_missing_ge(&mut ev);
        assert!(matches!(ev.as_slice(), [egui::Event::Text(t)] if t == "ґ"), "текст від системи не дублюється: {ev:?}");
        // текст від системи при Ctrl+Alt (AltGr) не відкидається: виправлений egui-winit лежить у vendor/
        let winit = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../vendor/egui-winit/src/lib.rs")).unwrap();
        assert!(winit.contains("TRANSLY-PATCH") && winit.contains("(m.ctrl && !m.alt)"), "виправлення AltGr на місці");
        // звичайне Ctrl+G літери не вводить
        let mut ev = vec![egui::Event::Key { key: egui::Key::G, physical_key: Some(egui::Key::G), pressed: true, repeat: false, modifiers: egui::Modifiers::CTRL }];
        add_missing_ge(&mut ev);
        assert_eq!(ev.len(), 1);
    }

    /// «ґ» через Ctrl+Alt+г (AltGr у Windows): система дає клавішу G з Ctrl+Alt і текст «ґ». Раніше така клавіша збігалась зі швидкою
    /// клавішею Ctrl+G («термін») — egui не відрізняє зайвий Alt, — вікно терміна перехоплювало введення, і літера не з'являлась.
    #[test]
    fn ctrl_alt_ge_types_the_letter_instead_of_triggering_the_term_shortcut() {
        let data = game("altgrge");
        let mut app = App::default();
        app.st.open_game(&data).unwrap();
        app.st.row = Some(0);
        app.focus = true;
        let mut h = harness(app);
        h.run();
        h.get_by_label("Переклад").click();
        h.run();
        h.get_by_label("Переклад").type_text("ab");
        h.run();
        let before = h.get_by_label("Переклад").value().unwrap_or_default();
        // у перекладі виділено слово: тоді Ctrl+G відкривало б вікно терміна
        h.state_mut().tr_sel = Some((0, 0, "ab".into()));
        let m = egui::Modifiers { ctrl: true, alt: true, ..Default::default() };
        h.input_mut().modifiers = m;
        h.input_mut().events.push(egui::Event::Key { key: egui::Key::G, physical_key: Some(egui::Key::G), pressed: true, repeat: false, modifiers: m });
        h.run_steps(3);
        assert!(h.state().term_pop.is_none(), "Ctrl+Alt+г не відкриває вікно терміна");
        let got = h.get_by_label("Переклад").value().unwrap_or_default();
        assert_eq!(got, format!("{before}ґ"), "літера «ґ» у полі");
    }

    /// Виділення оригіналу мишею працює як у Windows: протягування можна почати з порожнього місця праворуч від рядка, а початок виділення —
    /// там, де натиснули кнопку (а не де вказівник був, коли egui визнав рух протягуванням).
    #[test]
    fn dragging_in_the_source_selects_from_the_press_point_even_from_empty_space() {
        let base = std::env::temp_dir().join(format!("transly-ui-srcdrag-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let data = base.join("MyGame").join("data");
        std::fs::create_dir_all(&data).unwrap();
        std::fs::write(data.join("Actors.json"), r#"[null,{"id":1,"name":"Brave old warrior","nickname":"","profile":"","note":""}]"#).unwrap();
        let mut app = App::default();
        app.st.open_game(&data).unwrap();
        app.st.row = Some(0);
        app.focus = true;
        let mut h = harness(app);
        h.run_steps(3);
        let b = h.get_by_label("Brave old warrior").bounding_box().unwrap();
        let y = ((b.y0 + b.y1) / 2.0) as f32;
        let btn = egui::PointerButton::Primary;
        let ev = |h: &mut egui_kittest::Harness<'_, App>, e: egui::Event| h.input_mut().events.push(e);
        // натиск у порожньому місці праворуч від тексту, протяг до початку рядка
        ev(&mut h, egui::Event::PointerMoved(pos2(b.x0 as f32 + 360.0, y)));
        h.run_steps(2);
        ev(&mut h, egui::Event::PointerButton { pos: pos2(b.x0 as f32 + 360.0, y), button: btn, pressed: true, modifiers: Default::default() });
        h.run_steps(2);
        for k in 1..=6 {
            let x = (b.x0 as f32 + 360.0) - ((b.x0 as f32 + 360.0) - b.x0 as f32 - 2.0) * k as f32 / 6.0;
            ev(&mut h, egui::Event::PointerMoved(pos2(x, y)));
            h.run_steps(2);
        }
        ev(&mut h, egui::Event::PointerButton { pos: pos2(b.x0 as f32 + 2.0, y), button: btn, pressed: false, modifiers: Default::default() });
        h.run_steps(3);
        let len = "Brave old warrior".chars().count();
        assert_eq!(h.state().src_sel, Some((0, 0, 0, len)), "виділено весь рядок: протяг почато в порожньому місці праворуч");
        let _ = std::fs::remove_dir_all(&base);
    }

    /// Наводить вказівник на перше підкреслене місце зауваження в полі перекладу й повертає точку.
    fn hover_underline(h: &mut Harness<'static, App>) -> egui::Pos2 {
        let b = h.query_all_by_label_contains("Зауваження:").next().expect("є підкреслене місце").bounding_box().unwrap();
        let p = pos2(((b.x0 + b.x1) / 2.0) as f32, ((b.y0 + b.y1) / 2.0) as f32);
        h.input_mut().events.push(egui::Event::PointerMoved(p));
        h.run_steps(3);
        p
    }

    /// Примітки QA: порада (подвійний пробіл) — фіолетовий ромб «!» і в списку, і під полем, її можна лишити («Лишити так») і вона зникає після
    /// затвердження; помилка червона, її лишити не можна. Знімок: `TRANSLY_SHOTS=<тека>`.
    #[test]
    fn qa_advice_is_one_amber_mark_everywhere_and_goes_away_when_accepted_or_approved() {
        let base = std::env::temp_dir().join(format!("transly-ui-qamark-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let data = base.join("MyGame").join("data");
        std::fs::create_dir_all(&data).unwrap();
        std::fs::write(data.join("Items.json"), r#"[null,{"id":1,"name":"Army jumpsuit","description":"","iconIndex":0,"note":""},{"id":2,"name":"Army jumpsuit two","description":"","iconIndex":0,"note":""}]"#).unwrap();
        let mut app = App::default();
        app.st.open_game(&data).unwrap();
        let r = (0..app.st.row_count(0)).find(|r| app.st.source_of(0, *r) == "Army jumpsuit").unwrap();
        let r2 = (0..app.st.row_count(0)).find(|r| app.st.source_of(0, *r) == "Army jumpsuit two").unwrap();
        app.st.submit(0, r, "Військовий  комбінезон").unwrap();
        app.st.submit(0, r2, "Військовий  комбінезон  два").unwrap();
        assert_eq!(app.st.file_bad_rows(0).get(&r).copied(), Some(false), "подвійний пробіл: порада, не помилка");
        app.st.row = Some(r);
        app.focus = true;
        let mut h = harness(app);
        h.run_steps(3);
        assert!(h.query_all_by_label_contains("Зауваження:").count() > 0, "порада підкреслена в полі");
        if let Some(dir) = std::env::var_os("TRANSLY_SHOTS").map(std::path::PathBuf::from) {
            std::fs::create_dir_all(&dir).unwrap();
            h.render().unwrap().save(dir.join("50-qa-advice.png")).unwrap();
        }
        hover_underline(&mut h);
        press(&mut h, egui::Modifiers::ALT, egui::Key::Delete);
        h.run_steps(3);
        assert!(h.state().st.file_bad_rows(0).get(&r).is_none(), "після «Лишити так» (Alt+Del) примітки немає");
        assert!(h.query_all_by_label_contains("Зауваження:").count() == 0, "підкреслення зникло");
        // друга порада зникає при затвердженні
        assert_eq!(h.state().st.file_bad_rows(0).get(&r2).copied(), Some(false));
        h.state_mut().st.approve_row(0, r2).unwrap();
        assert!(h.state().st.file_bad_rows(0).get(&r2).is_none(), "порада вичитаного рядка не показується");
        let _ = std::fs::remove_dir_all(&base);
    }

    /// Знімки бігунка з рисками, що розходяться: `TRANSLY_SHOTS=<тека> cargo test -p transly-app grip_distance_shots -- --ignored`.
    #[test]
    #[ignore]
    fn grip_distance_shots() {
        let Some(out) = std::env::var_os("TRANSLY_SHOTS").map(std::path::PathBuf::from) else { return };
        std::fs::create_dir_all(&out).unwrap();
        let base = std::env::temp_dir().join(format!("transly-ui-gripdist-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let data = base.join("MyGame").join("data");
        std::fs::create_dir_all(&data).unwrap();
        let items: Vec<String> = (1..=150).map(|i| format!(r#"{{"id":{i},"name":"Hero number {i}","nickname":"","profile":"","note":""}}"#)).collect();
        std::fs::write(data.join("Actors.json"), format!("[null,{}]", items.join(","))).unwrap();
        let mut app = App::default();
        app.st.open_game(&data).unwrap();
        app.focus = true;
        app.compact_rows = true;
        app.st.row = Some(5);
        app.rows_scroll_to = Some(true);
        let mut h = harness(app);
        h.run_steps(4);
        let mut n = 0;
        for (k, wheels) in [0, 1, 3, 5, 8, 11].into_iter().enumerate() {
            for _ in 0..wheels {
                h.input_mut().events.push(egui::Event::PointerMoved(egui::pos2(150.0, 400.0)));
                h.input_mut().events.push(egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Point, delta: egui::vec2(0.0, -600.0), modifiers: Default::default() });
                h.run_steps(2);
                n += 1;
            }
            h.input_mut().events.push(egui::Event::PointerMoved(egui::pos2(700.0, 500.0)));
            h.run_steps(14);
            let img = h.render().unwrap();
            image::imageops::crop_imm(&img, 296, 70, 52, 690).to_image().save(out.join(format!("grip-{k}.png"))).unwrap();
            // те саме, коли вказівник біля самої смуги (бігунок розгорнувся, риски видно)
            h.input_mut().events.push(egui::Event::PointerMoved(egui::pos2(334.0, 400.0)));
            h.run_steps(14);
            let img = h.render().unwrap();
            image::imageops::crop_imm(&img, 296, 70, 52, 690).to_image().save(out.join(format!("grip-hover-{k}.png"))).unwrap();
        }
        let _ = n;
        // низ списку з перемикачем сторінок
        h.input_mut().events.push(egui::Event::PointerMoved(egui::pos2(700.0, 500.0)));
        h.run_steps(6);
        let img = h.render().unwrap();
        image::imageops::crop_imm(&img, 30, 640, 320, 130).to_image().save(out.join("pager.png")).unwrap();
    }

    /// Порівняльні знімки м'якого затінення біля перемикача сторінок на справжньому списку з багатьма рядками (запуск вручну).
    #[test]
    #[ignore]
    fn pager_fade_shots() {
        let Some(out) = std::env::var_os("TRANSLY_SHOTS").map(std::path::PathBuf::from) else { return };
        std::fs::create_dir_all(&out).unwrap();
        let base = std::env::temp_dir().join(format!("transly-ui-fade-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let data = base.join("MyGame").join("data");
        std::fs::create_dir_all(&data).unwrap();
        let names = ["Use \\\\c[2]Brain flower\\\\c[0]", "You find nothing...", "Search", "Leave", "The janitor walked away to get something.", "Harvest an organ", "Saw off his head", "Beat him"];
        let items: Vec<String> = (1..=160).map(|i| format!(r#"{{"id":{i},"name":"{}","nickname":"","profile":"","note":""}}"#, if i % 3 == 0 { names[i % names.len()].to_string() } else { format!("{} {i}", names[i % names.len()]) })).collect();
        std::fs::write(data.join("Actors.json"), format!("[null,{}]", items.join(","))).unwrap();
        let mut app = App::default();
        app.st.open_game(&data).unwrap();
        for r in (0..app.st.row_count(0)).step_by(2) {
            let _ = app.st.submit(0, r, "Переклад цього рядка українською");
        }
        app.focus = true;
        app.compact_rows = true;
        app.rows_zebra = true;
        app.st.file = Some(0);
        app.st.row = Some(40);
        app.rows_scroll_to = Some(true);
        let mut h = harness(app);
        h.run_steps(4);
        for (k, (fh, fm)) in [(0u32, 0u32), (36, 85), (56, 92), (76, 96)].into_iter().enumerate() {
            layout::set_pager_fade(fh, fm);
            h.input_mut().events.push(egui::Event::PointerMoved(egui::pos2(700.0, 500.0)));
            h.run_steps(8);
            let img = h.render().unwrap();
            image::imageops::crop_imm(&img, 40, 560, 300, 215).to_image().save(out.join(format!("fade-{k}.png"))).unwrap();
            if k == 0 { img.save(out.join("full.png")).unwrap(); }
        }
        layout::set_pager_fade(56, 92);
        h.run_steps(6);
        let img = h.render().unwrap();
        image::imageops::crop_imm(&img, 36, 715, 310, 60).to_image().save(out.join("corners.png")).unwrap();
    }

    /// «Вимкнути це правило» (правий клік по підкресленню) ховає пораду в усіх рядках проєкту, а «Лишити так» (Alt+Del) — лише в цьому рядку.
    #[test]
    fn mute_advice_hides_it_in_every_row_and_keep_hides_it_in_one() {
        let base = std::env::temp_dir().join(format!("transly-ui-qamute-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let data = base.join("MyGame").join("data");
        std::fs::create_dir_all(&data).unwrap();
        std::fs::write(data.join("Items.json"), r#"[null,{"id":1,"name":"Army jumpsuit","description":"","iconIndex":0,"note":""},{"id":2,"name":"Army jumpsuit two","description":"","iconIndex":0,"note":""}]"#).unwrap();
        let mut app = App::default();
        app.st.open_game(&data).unwrap();
        let r = (0..app.st.row_count(0)).find(|r| app.st.source_of(0, *r) == "Army jumpsuit").unwrap();
        let r2 = (0..app.st.row_count(0)).find(|r| app.st.source_of(0, *r) == "Army jumpsuit two").unwrap();
        app.st.submit(0, r, "Військовий  комбінезон").unwrap();
        app.st.submit(0, r2, "Військовий  комбінезон  два").unwrap();
        assert_eq!(app.st.file_bad_rows(0).get(&r2).copied(), Some(false));
        app.st.row = Some(r);
        app.focus = true;
        let mut h = harness(app);
        h.run_steps(3);
        let p = hover_underline(&mut h);
        // правий клік по підкресленню: меню з «Вимкнути це правило»
        h.input_mut().events.push(egui::Event::PointerButton { pos: p, button: egui::PointerButton::Secondary, pressed: true, modifiers: Default::default() });
        h.input_mut().events.push(egui::Event::PointerButton { pos: p, button: egui::PointerButton::Secondary, pressed: false, modifiers: Default::default() });
        h.run_steps(3);
        assert!(h.state().ul_menu.is_some(), "правий клік по підкресленню відкрив меню");
        h.get_by_label("Вимкнути це правило").click();
        h.run_steps(3);
        assert!(h.state().st.file_bad_rows(0).get(&r).is_none() && h.state().st.file_bad_rows(0).get(&r2).is_none(), "порада зникла в усіх рядках");
        let _ = std::fs::remove_dir_all(&base);
    }

    /// Літери «ґ», «Ґ», «є», «ї» вводяться в поле перекладу (гліфи є в усіх шрифтах інтерфейсу: перевірено за таблицею символів).
    #[test]
    fn ukrainian_only_letters_can_be_typed_and_have_glyphs() {
        let data = game("ukletters");
        let mut app = App::default();
        app.st.open_game(&data).unwrap();
        app.st.row = Some(0);
        app.focus = true;
        let mut h = harness(app);
        h.run();
        h.get_by_label("Переклад").click();
        h.run();
        h.get_by_label("Переклад").type_text("abc ");
        h.run();
        let ascii = h.get_by_label("Переклад").value().unwrap_or_default();
        h.get_by_label("Переклад").type_text("ґанок Ґуґл єїі");
        h.run();
        h.run();
        let got = h.get_by_label("Переклад").value().unwrap_or_default();
        assert_eq!(got, format!("{ascii}ґанок Ґуґл єїі"), "текст із «ґ» потрапив у поле (звичайний: {ascii:?})");
    }

    /// Наведення на підкреслений термін в оригіналі швидко показує картку: переклад, скільки рядків вживають слово й дії «Змінити» та «Не термін тут».
    #[test]
    fn hovering_a_glossary_word_in_the_source_shows_a_card_with_actions() {
        let base = std::env::temp_dir().join(format!("transly-ui-termtip-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let data = base.join("MyGame").join("data");
        std::fs::create_dir_all(&data).unwrap();
        std::fs::write(data.join("Actors.json"), r#"[null,{"id":1,"name":"Death mask [torso]","nickname":"","profile":"","note":""}]"#).unwrap();
        let mut app = App::default();
        app.st.open_game(&data).unwrap();
        app.st.add_term("Death mask", "Маска смерті");
        app.st.row = Some(0);
        app.focus = true;
        let mut h = harness(app);
        h.run();
        h.run();
        let b = h.get_by_label("Death mask [torso]").bounding_box().unwrap();
        h.input_mut().events.push(egui::Event::PointerMoved(pos2(b.x0 as f32 + 20.0, ((b.y0 + b.y1) / 2.0) as f32)));
        h.run_steps(40);
        assert!(h.query_by_label("Death mask → Маска смерті").is_some(), "картка з'явилась");
        if let Some(dir) = std::env::var_os("TRANSLY_SHOTS").map(std::path::PathBuf::from) {
            std::fs::create_dir_all(&dir).unwrap();
            h.render().unwrap().save(dir.join("29-term-card.png")).unwrap();
        }
        assert!(h.query_by_label_contains("Використано у 1 рядку").is_some());
        // «Не термін тут»: слово більше не підкреслене в цьому рядку
        assert!(!h.state().st.source_marks(0, 0).is_empty());
        h.get_by_label("Не термін тут").click();
        h.run_steps(6);
        assert!(h.state().st.source_marks(0, 0).is_empty(), "виняток для цього рядка");
        assert!(h.state().message.starts_with("Готово"), "{}", h.state().message);
        let _ = std::fs::remove_dir_all(&base);
    }

    /// Режим «Сцена» з вибраним рядком поза сценами (назва мапи): застосунок переходить до першої сцени, а не показує порожній екран.
    #[test]
    fn the_scene_mode_jumps_to_the_first_scene_when_the_row_is_outside_scenes() {
        let base = std::env::temp_dir().join(format!("transly-ui-scenejump-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let data = base.join("MyGame").join("data");
        std::fs::create_dir_all(&data).unwrap();
        let cmd = |code: i64, p: &str| format!(r#"{{"code":{code},"indent":0,"parameters":[{p}]}}"#);
        let page = format!(r#"{{"conditions":{{}},"list":[{},{},{}],"trigger":0}}"#, cmd(101, r#""",0,0,2"#), cmd(401, r#""Hello there, my friend""#), cmd(0, ""));
        std::fs::write(data.join("Map001.json"), format!(r#"{{"displayName":"Village","events":[null,{{"id":1,"name":"EV1","x":1,"y":1,"pages":[{page}]}}]}}"#)).unwrap();
        let mut app = App::default();
        app.st.open_game(&data).unwrap();
        let f = app.st.file_names().iter().position(|n| n == "Map001.json").unwrap();
        app.st.file = Some(f);
        let outside = (0..app.st.row_count(f)).find(|r| app.st.scene_view(f, *r).is_none()).expect("рядок поза сценами (назва мапи)");
        app.st.row = Some(outside);
        app.scene_mode = true;
        let mut h = harness(app);
        h.run();
        h.run();
        let r = h.state().st.row.unwrap();
        assert!(h.state().st.scene_view(f, r).is_some(), "перейшли до сцени");
        assert!(h.query_by_label_contains("Цей рядок не належить сцені").is_none());
        let _ = std::fs::remove_dir_all(&base);
    }

    /// Скільки коштує один кадр інтерфейсу на великому проєкті в кожному режимі:
    /// `cargo test -p transly-app --release frame_probe -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn frame_probe() {
        use std::time::Instant;
        let data = game("frameprobe");
        let cmd = |code: i64, p: &str| format!(r#"{{"code":{code},"indent":0,"parameters":[{p}]}}"#);
        let write_map = |name: &str, events: usize, lines: usize| {
            let mut evs = Vec::new();
            for e in 1..=events {
                let mut list = Vec::new();
                for l in 0..lines {
                    list.push(cmd(101, r#""Actor1",0,0,2,"Анна""#));
                    list.push(cmd(401, &format!(r#""Line {e} {l}: some words to translate here, and a few more words to make it long enough to wrap""#)));
                    if l % 9 == 0 {
                        list.push(cmd(102, r#"["Yes","No"],1,0,2,0"#));
                        list.push(r#"{"code":402,"indent":0,"parameters":[0,"Yes"]}"#.to_string());
                        list.push(cmd(401, &format!(r#""Answer {e} {l}""#)));
                        list.push(r#"{"code":404,"indent":0,"parameters":[]}"#.to_string());
                    }
                }
                list.push(cmd(0, ""));
                evs.push(format!(r#"{{"id":{e},"name":"EV{e}","x":1,"y":1,"pages":[{{"conditions":{{}},"list":[{}],"trigger":0}}]}}"#, list.join(",")));
            }
            std::fs::write(data.join(name), format!(r#"{{"displayName":"M","events":[null,{}]}}"#, evs.join(","))).unwrap();
        };
        write_map("Map001.json", 400, 60);
        for m in 2..=40 {
            write_map(&format!("Map{m:03}.json"), 20, 60);
        }
        let t = Instant::now();
        let mut app = App::default();
        app.st.open_game(&data).unwrap();
        println!("відкрито за {:.2} с", t.elapsed().as_secs_f32());
        let f = app.st.file_names().iter().position(|n| n == "Map001.json").unwrap();
        let total: usize = (0..app.st.file_names().len()).map(|i| app.st.row_count(i)).sum();
        println!("усього рядків: {total}, у Map001: {}", app.st.row_count(f));
        app.st.file = Some(f);
        // частина рядків перекладена
        for r in (0..app.st.row_count(f)).step_by(3).take(4000) {
            if !app.st.source_of(f, r).is_empty() {
                app.st.edit(f, r, "Якийсь переклад тексту, ще кілька слів, щоб рядок був довгим і переносився у вікні гри");
            }
        }
        let mid = app.st.row_count(f) / 2;
        app.st.row = Some(mid);
        let t = Instant::now();
        let bad = app.st.file_bad_rows(f).len();
        println!("перша повна перевірка QA файлу ({bad} рядків з примітками): {:.3} с (на потоці інтерфейсу)", t.elapsed().as_secs_f32());
        let t = Instant::now();
        let n_ghost = (0..app.st.row_count(f)).filter(|r| app.st.target_of(f, *r).is_empty()).take(30).map(|r| app.st.ghost_of(f, r).is_some() as usize).sum::<usize>();
        println!("30 примар порожніх рядків (знайдено {n_ghost}): {:.3} с", t.elapsed().as_secs_f32());
        let t = Instant::now();
        let mut h = harness(app);
        h.step();
        println!("перший кадр (Таблиця): {:.3} с", t.elapsed().as_secs_f32());
        let measure = |h: &mut Harness<'static, App>, what: &str| {
            for _ in 0..3 {
                h.step();
            }
            let t = Instant::now();
            for _ in 0..30 {
                h.step();
            }
            println!("{what}: {:.1} мс на кадр", t.elapsed().as_secs_f32() * 1000.0 / 30.0);
        };
        measure(&mut h, "Таблиця (простій)");
        h.state_mut().focus = true;
        measure(&mut h, "Редагування (простій)");
        h.state_mut().focus = false;
        h.state_mut().scene_mode = true;
        measure(&mut h, "Сцена (простій)");
        // зміна вибраного рядка щокадру: так рухається курсор клавішами
        let t = Instant::now();
        for i in 0..30 {
            h.state_mut().st.row = Some(mid + i * 7);
            h.step();
        }
        println!("Сцена, рядок змінюється щокадру: {:.1} мс на кадр", t.elapsed().as_secs_f32() * 1000.0 / 30.0);
        h.state_mut().scene_mode = false;
        let t = Instant::now();
        for i in 0..30 {
            h.state_mut().st.row = Some(mid + i * 7);
            h.step();
        }
        println!("Таблиця, рядок змінюється щокадру: {:.1} мс на кадр", t.elapsed().as_secs_f32() * 1000.0 / 30.0);
        h.state_mut().focus = true;
        let t = Instant::now();
        for i in 0..30 {
            h.state_mut().st.row = Some(mid + i * 7);
            h.step();
        }
        println!("Редагування, рядок змінюється щокадру: {:.1} мс на кадр", t.elapsed().as_secs_f32() * 1000.0 / 30.0);
        let _ = std::fs::remove_dir_all(data.parent().unwrap().parent().unwrap());
    }

    /// Розкривна кнопка запуску зі сцени: за кого грати. Типово «як у грі»; вибраний герой і режим «лише він / веде групу» запам'ятовуються в проєкті.
    #[test]
    fn the_scene_can_be_launched_as_a_chosen_hero() {
        let data = game("herolaunch");
        let cmd = |code: i64, p: &str| format!(r#"{{"code":{code},"indent":0,"parameters":[{p}]}}"#);
        let page = format!(r#"{{"conditions":{{}},"list":[{},{},{}],"trigger":0}}"#, cmd(101, r#""",0,0,2"#), cmd(401, r#""Hello there, my friend""#), cmd(0, ""));
        std::fs::write(data.join("Map001.json"), format!(r#"{{"displayName":"Village","events":[null,{{"id":1,"name":"EV1","x":1,"y":1,"pages":[{page}]}}]}}"#)).unwrap();
        std::fs::write(data.join("System.json"), r#"{"gameTitle":"G","switches":["","MALE_CLASS","FEMALE_CLASS"]}"#).unwrap();
        let mut app = App::default();
        app.st.open_game(&data).unwrap();
        let f = app.st.file_names().iter().position(|n| n == "Map001.json").unwrap();
        app.st.file = Some(f);
        app.st.row = Some((0..app.st.row_count(f)).find(|r| app.st.scene_view(f, *r).is_some()).unwrap());
        app.scene_mode = true;
        let mut h = harness(app);
        h.run();
        h.run();
        assert!(h.state().st.play_hero().is_none());
        // запуск і збірка — дві кнопки угорі: стрілка розкриває список, у ньому «Персонаж» розкриває героїв бази
        h.get_by_label("Запустити гру");
        h.get_by_label("Гра з початку").click();
        h.run();
        h.run();
        h.get_by_label("Персонаж: Як у грі").click();
        h.run();
        h.get_by_label("Mage").click();
        h.run();
        h.run();
        assert_eq!(h.state().st.play_hero(), Some(transly_core::jump::Hero { actor: 2, solo: true }));
        // вибір героя закриває список; відкриваємо знову: список героїв лишається розкритим
        h.get_by_label("Гра з початку").click();
        h.run();
        h.run();
        h.get_by_label("З групою").click();
        h.run();
        assert_eq!(h.state().st.play_hero(), Some(transly_core::jump::Hero { actor: 2, solo: false }));
        // рід героя: «Жінка» ставить жіночий перемикач, не міняючи вибраного героя
        assert_eq!(h.state().st.hero_gender(2), None, "рід не обрано");
        h.get_by_label("Жіночий рід: Mage").click();
        h.run();
        assert_eq!(h.state().st.hero_gender(2), Some(true));
        assert_eq!(h.state().st.play_hero().map(|x| x.actor), Some(2), "обраного героя не змінено");
        assert!(h.query_by_label("З групою").is_some(), "вікно не закрилося від кліку по роду");
        // ще раз по вибраному роду: вибір знімається, вікно так само відкрите
        h.get_by_label("Жіночий рід: Mage").click();
        h.run();
        assert_eq!(h.state().st.hero_gender(2), None);
        h.get_by_label("Чоловічий рід: Mage").click();
        h.run();
        assert_eq!(h.state().st.hero_gender(2), Some(false));
        assert!(h.query_by_label("З групою").is_some(), "і від чоловічого теж");
        // «Без групи / З групою» теж не закриває вікно
        h.get_by_label("Без групи").click();
        h.run();
        assert!(h.query_by_label("З групою").is_some());
        // «Як у грі» знімає вибір
        h.get_by_label("Як у грі").click();
        h.run();
        assert!(h.state().st.play_hero().is_none());
        let _ = std::fs::remove_dir_all(data.parent().unwrap().parent().unwrap());
    }

    /// Знімки розкривної кнопки запуску зі сцени: `TRANSLY_SHOTS=<тека> cargo test -p transly-app hero_pick_shots -- --ignored`.
    #[test]
    #[ignore]
    fn hero_pick_shots() {
        let Some(dir) = std::env::var_os("TRANSLY_SHOTS").map(std::path::PathBuf::from) else { return };
        std::fs::create_dir_all(&dir).unwrap();
        let data = game("heroshots");
        std::fs::write(data.join("Actors.json"), r#"[null,{"id":1,"name":"Марк","nickname":"","profile":"","note":""},{"id":2,"name":"Марина","nickname":"","profile":"","note":""},{"id":3,"name":"Олівія","nickname":"","profile":"","note":""},{"id":4,"name":"Енкі","nickname":"","profile":"","note":""}]"#).unwrap();
        let cmd = |code: i64, p: &str| format!(r#"{{"code":{code},"indent":0,"parameters":[{p}]}}"#);
        let page = format!(r#"{{"conditions":{{}},"list":[{},{},{}],"trigger":0}}"#, cmd(101, r#""",0,0,2,"Марина""#), cmd(401, r#""You hear voices echoing from the beheaded wizard...""#), cmd(0, ""));
        std::fs::write(data.join("Map001.json"), format!(r#"{{"displayName":"Лабораторія","events":[null,{{"id":1,"name":"EV1","x":1,"y":1,"pages":[{page}]}}]}}"#)).unwrap();
        std::fs::write(data.join("System.json"), r#"{"gameTitle":"G","switches":["","MALE_CLASS","FEMALE_CLASS"]}"#).unwrap();
        let mut app = App::default();
        app.st.open_game(&data).unwrap();
        app.st.set_hero_gender(2, Some(true));
        app.st.set_hero_gender(3, Some(true));
        let f = app.st.file_names().iter().position(|n| n == "Map001.json").unwrap();
        app.st.file = Some(f);
        app.st.row = Some((0..app.st.row_count(f)).find(|r| app.st.scene_view(f, *r).is_some()).unwrap());
        app.scene_mode = true;
        let mut h = harness(app);
        h.run();
        h.run();
        h.get_by_label("Персонаж: як у грі").click();
        h.run();
        h.run();
        h.get_by_label("Марина").click();
        h.run();
        h.run();
        h.get_by_label("Персонаж: Марина").click();
        h.run();
        h.run();
        h.run();
        h.render().unwrap().save(dir.join("hero.png")).unwrap();
        let _ = std::fs::remove_dir_all(data.parent().unwrap().parent().unwrap());
    }

    /// Чернетка — це недіслане, що лишилось у рядку: набране в полі не губиться, коли перейшли до іншого рядка чи в іншій режим, і повертається при поверненні.
    #[test]
    fn unsent_text_stays_as_a_draft_when_the_row_is_left() {
        let data = game("drafts");
        let mut app = App::default();
        app.st.open_game(&data).unwrap();
        app.st.row = Some(0);
        app.focus = true;
        let mut h = harness(app);
        h.run();
        h.get_by_label("Переклад").click();
        h.run();
        h.get_by_label("Переклад").type_text("Недописаний переклад");
        h.run();
        assert_eq!(h.state().st.target_of(0, 0), "", "поки пишемо, у проєкті ще нічого");
        // перейшли до іншого рядка: набране стало чернеткою, а не зникло
        h.state_mut().st.row = Some(1);
        h.run();
        h.run();
        assert_eq!(h.state().st.target_of(0, 0), "Недописаний переклад");
        assert_eq!(h.state().st.row_view(0, 0).2, RowStatus::Draft, "це чернетка, а не надісланий переклад");
        assert_eq!(h.state().st.progress().sent, 0, "нічого не надіслано");
        // повернулись: поле показує те саме
        h.state_mut().st.row = Some(0);
        h.run();
        h.run();
        assert_eq!(h.get_by_label("Переклад").value().unwrap_or_default(), "Недописаний переклад");
        // те саме при виході з режиму «Редагування»
        h.get_by_label("Переклад").type_text(" ще");
        h.run();
        h.state_mut().focus = false;
        h.run();
        h.run();
        assert_eq!(h.state().st.target_of(0, 0), "Недописаний переклад ще");
    }

    /// Правий клік на виділених рядках таблиці відкриває меню копіювання й масових дій над ними; текст для буфера має потрібний вигляд.
    #[test]
    fn a_right_click_on_selected_rows_offers_copying_them() {
        let data = game("rowmenu");
        let mut app = App::default();
        app.st.open_game(&data).unwrap();
        app.st.edit(0, 0, "Герой");
        app.st.row = Some(0);
        let mut h = harness(app);
        h.run();
        h.state_mut().checked = (0, [0usize].into_iter().collect());
        h.run();
        let p = center_of(&h, "Вибрати рядок 1");
        let at = egui::pos2(p.x + 300.0, p.y);
        h.input_mut().events.push(egui::Event::PointerMoved(at));
        h.input_mut().events.push(egui::Event::PointerButton { pos: at, button: egui::PointerButton::Secondary, pressed: true, modifiers: Default::default() });
        h.run();
        h.input_mut().events.push(egui::Event::PointerButton { pos: at, button: egui::PointerButton::Secondary, pressed: false, modifiers: Default::default() });
        h.run();
        h.run();
        // одне «Копіювати…» замість п'яти пунктів
        assert!(h.query_by_label("Копіювати для перевірки штучним інтелектом").is_none(), "п'яти пунктів копіювання більше нема");
        // «Виділити всі рядки» є в меню й виділяє все видиме у файлі, навіть коли фокус у полі (де Ctrl+A виділяє текст)
        let total = h.state().st.visible_all(0).len();
        assert!(total > 1);
        h.get_by_label_contains("Виділити всі рядки").click();
        h.run();
        assert_eq!((h.state().checked.0, h.state().checked.1.len()), (0, total), "усі видимі рядки виділено");
        // знову відкриваємо меню на виділених рядках
        h.input_mut().events.push(egui::Event::PointerMoved(at));
        h.input_mut().events.push(egui::Event::PointerButton { pos: at, button: egui::PointerButton::Secondary, pressed: true, modifiers: Default::default() });
        h.run();
        h.input_mut().events.push(egui::Event::PointerButton { pos: at, button: egui::PointerButton::Secondary, pressed: false, modifiers: Default::default() });
        h.run();
        h.run();
        h.get_by_label("Копіювати…").click();
        h.run();
        h.run();
        // панель: що, як, що вийде
        for l in ["Оригінал", "Переклад", "Ключ", "№ рядка", "Рядками", "Таблицею", "Для ШІ"] {
            assert!(h.query_by_label(l).is_some(), "{l} немає в панелі копіювання");
        }
        h.get_by_label("Таблицею").click();
        h.run();
        assert_eq!(h.state().st.copy_opts.fmt, 1, "вибір вигляду запам'ятано");
        h.get_by_label("Рядками").click();
        h.run();
        let st = &h.state().st;
        let rows = [0usize, 1];
        let o = |orig: bool, tr: bool, key: bool, num: bool, fmt: u8| state::CopyOpts { orig, tr, key, num, fmt };
        assert_eq!(st.rows_copy_text(0, &rows, &o(true, false, false, false, 0)), "Hero\nBrave\n");
        assert_eq!(st.rows_copy_text(0, &rows, &o(false, true, false, false, 0)), "Герой\n\n");
        assert_eq!(st.rows_copy_text(0, &rows, &o(true, true, false, false, 0)), "Hero → Герой\nBrave → —\n");
        assert_eq!(st.rows_copy_text(0, &rows, &o(true, true, false, true, 0)), "1: Hero → Герой\n2: Brave → —\n");
        let table = st.rows_copy_text(0, &rows, &o(true, true, true, true, 1));
        assert!(table.starts_with("№\tКлюч\tОригінал\tПереклад\n1\t") && table.contains("\tHero\tГерой\n") && table.lines().count() == 3, "{table}");
        let only_tr = st.rows_copy_text(0, &rows, &o(false, true, false, false, 1));
        assert!(only_tr.starts_with("Переклад\nГерой\n"), "{only_tr}");
        let ai = st.rows_copy_text(0, &rows, &o(true, true, false, false, 2));
        assert!(ai.starts_with("Перевір пунктуацію") && ai.contains("1.\n   [EN] Hero\n   [UK] Герой") && ai.contains("2.\n   [EN] Brave\n   [UK] —"), "{ai}");
        assert_eq!(st.rows_copy_text(0, &rows, &o(false, false, false, false, 0)), "", "нічого не вибрано — нічого копіювати");
    }

    /// Виділення в оригіналі — стандартне виділення поля egui: подвійний клік виділяє слово, текст під підсвіткою лишається видимим.
    #[test]
    fn double_click_in_the_source_selects_a_word_with_the_standard_field_selection() {
        let data = game("selalpha");
        let mut app = App::default();
        app.st.open_game(&data).unwrap();
        app.st.row = Some(0);
        app.focus = true;
        let src = app.st.source_of(0, 0);
        let mut h = harness(app);
        h.run_steps(3);
        let b = h.get_by_label(&src).bounding_box().unwrap();
        let p = pos2(b.x0 as f32 + 8.0, ((b.y0 + b.y1) / 2.0) as f32);
        let btn = egui::PointerButton::Primary;
        h.input_mut().events.push(egui::Event::PointerMoved(p));
        h.run_steps(2);
        for _ in 0..2 {
            h.input_mut().events.push(egui::Event::PointerButton { pos: p, button: btn, pressed: true, modifiers: Default::default() });
            h.input_mut().events.push(egui::Event::PointerButton { pos: p, button: btn, pressed: false, modifiers: Default::default() });
            h.run_steps(1);
        }
        h.run_steps(2);
        let sel = h.state().src_sel.expect("слово виділено");
        let (a, e) = (sel.2, sel.3);
        assert!(e > a && src.chars().skip(a).take(e - a).all(|c| !c.is_whitespace()), "виділено слово: {sel:?}");
        let img = h.render().unwrap();
        if let Some(dir) = std::env::var_os("TRANSLY_SHOTS").map(std::path::PathBuf::from) {
            std::fs::create_dir_all(&dir).unwrap();
            img.save(dir.join("33-src-selection.png")).unwrap();
        }
    }

    /// Терміни в редакторі: слово під вказівником знаходиться, Ctrl+G відкриває вікно з виділенням, Enter додає запис і розповідає про наслідки.
    #[test]
    fn a_selected_word_becomes_a_glossary_term_from_the_editor() {
        use crate::terms_ui::word_around;
        assert_eq!(word_around("The Death mask shatters", 6), Some((4, 9)));
        assert_eq!(word_around("The Death mask", 3), Some((0, 3)), "вказівник на пропуску після слова бере це слово");
        assert_eq!(word_around("a  b", 2), None);
        assert_eq!(word_around("don't -x- stop", 3), Some((0, 5)));
        let data = game("termadd");
        let mut app = App::default();
        app.st.open_game(&data).unwrap();
        app.st.row = Some(0);
        app.focus = true;
        let mut h = harness(app);
        h.run();
        h.run();
        // права кнопка на слові оригіналу виділяє його й показує меню
        let at = egui::pos2(500.0, 155.0); // слово «Hero» у картці оригіналу
        h.input_mut().events.push(egui::Event::PointerMoved(at));
        h.input_mut().events.push(egui::Event::PointerButton { pos: at, button: egui::PointerButton::Secondary, pressed: true, modifiers: Default::default() });
        h.run();
        h.input_mut().events.push(egui::Event::PointerButton { pos: at, button: egui::PointerButton::Secondary, pressed: false, modifiers: Default::default() });
        h.run();
        h.run();
        assert!(h.query_by_label_contains("Додати термін «Hero»").is_some(), "меню: {:?}", h.state().term_menu);
        if let Some(dir) = std::env::var_os("TRANSLY_SHOTS").map(std::path::PathBuf::from) {
            std::fs::create_dir_all(&dir).unwrap();
            h.render().unwrap().save(dir.join("29-term-menu.png")).unwrap();
        }
        // Esc закриває меню; Ctrl+G відкриває вікно, слово береться з виділення
        press(&mut h, egui::Modifiers::NONE, egui::Key::Escape);
        h.run();
        assert!(h.state().term_menu.is_none());
        press(&mut h, egui::Modifiers::CTRL, egui::Key::G);
        h.run();
        let pop = h.state().term_pop.clone().expect("вікно терміна");
        assert_eq!(pop.en, "Hero");
        h.state_mut().term_pop.as_mut().unwrap().uk = "Лицар".into();
        h.run();
        if let Some(dir) = std::env::var_os("TRANSLY_SHOTS").map(std::path::PathBuf::from) {
            h.render().unwrap().save(dir.join("29-term-pop.png")).unwrap();
        }
        press(&mut h, egui::Modifiers::NONE, egui::Key::Enter);
        h.run_steps(6);
        assert!(h.state().term_pop.is_none());
        assert!(h.state().message.starts_with("Додано термін. «Hero → Лицар»: у проєкті 1 рядок із цим словом"), "{}", h.state().message);
        assert!(h.state().st.terms().iter().any(|t| t.en == "Hero" && t.uk == "Лицар"));
        assert!(!h.state().st.source_marks(0, 0).is_empty(), "слово одразу підкреслене");
        // тепер слово вже є в глосарії: меню пропонує змінити чи видалити, а не додати вдруге
        h.input_mut().events.push(egui::Event::PointerMoved(at));
        h.input_mut().events.push(egui::Event::PointerButton { pos: at, button: egui::PointerButton::Secondary, pressed: true, modifiers: Default::default() });
        h.run_steps(3);
        h.input_mut().events.push(egui::Event::PointerButton { pos: at, button: egui::PointerButton::Secondary, pressed: false, modifiers: Default::default() });
        h.run_steps(6);
        assert!(h.query_by_label_contains("Змінити термін «Hero»").is_some() && h.query_by_label_contains("Видалити термін «Hero»").is_some());
    }

    /// Під полем перекладу чипи термінів оригіналу, яких у перекладі ще нема: Alt+цифра вставляє переклад терміна на місце курсора.
    #[test]
    fn alt_digits_insert_the_terms_of_the_source_at_the_cursor() {
        let base = std::env::temp_dir().join(format!("transly-ui-termchips-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let data = base.join("MyGame").join("data");
        std::fs::create_dir_all(&data).unwrap();
        std::fs::write(data.join("Actors.json"), r#"[null,{"id":1,"name":"Death mask torso","nickname":"","profile":"","note":""}]"#).unwrap();
        let mut app = App::default();
        app.st.open_game(&data).unwrap();
        app.st.add_term("Death mask", "Маска смерті");
        app.st.add_term("torso", "тулуб");
        app.st.row = Some(0);
        app.focus = true;
        let mut h = harness(app);
        h.run();
        h.run();
        assert!(h.query_by_label_contains("Вставити «Маска смерті» (Alt+1)").is_some() && h.query_by_label_contains("Вставити «тулуб» (Alt+2)").is_some());
        if let Some(dir) = std::env::var_os("TRANSLY_SHOTS").map(std::path::PathBuf::from) {
            std::fs::create_dir_all(&dir).unwrap();
            h.render().unwrap().save(dir.join("29-term-chips.png")).unwrap();
        }
        h.get_by_label("Переклад").click();
        h.run();
        h.get_by_label("Переклад").type_text("Це ");
        h.run();
        press(&mut h, egui::Modifiers::ALT, egui::Key::Num1);
        h.run();
        h.run();
        assert_eq!(h.state().draft, "Це Маска смерті", "вставлено на місце курсора");
        // перший чип зник (термін уже в перекладі), другий став першим
        assert!(h.query_by_label_contains("Вставити «Маска смерті»").is_none());
        press(&mut h, egui::Modifiers::ALT, egui::Key::Num1);
        h.run();
        h.run();
        assert_eq!(h.state().draft, "Це Маска смерті тулуб");
        assert!(h.query_by_label_contains("Вставити «").is_none(), "усе вставлено: чипів нема");
        let _ = std::fs::remove_dir_all(&base);
    }

    /// Правий клік на слові оригіналу в клітинці таблиці додає до меню рядка пункти про термін; заборонений переклад потрапляє в запис і в QA.
    #[test]
    fn a_word_in_a_table_cell_offers_term_actions_and_a_translation_can_be_banned() {
        let base = std::env::temp_dir().join(format!("transly-ui-termcell-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let data = base.join("MyGame").join("data");
        std::fs::create_dir_all(&data).unwrap();
        std::fs::write(data.join("Actors.json"), r#"[null,{"id":1,"name":"Death mask","nickname":"","profile":"","note":""}]"#).unwrap();
        let mut app = App::default();
        app.st.open_game(&data).unwrap();
        app.st.row = Some(0);
        let mut h = harness(app);
        h.run();
        h.run();
        let row = h.get_by_label_contains("Death mask").bounding_box().unwrap();
        let y = ((row.y0 + row.y1) / 2.0) as f32;
        let mut found = false;
        let mut x = row.x0 as f32 + 20.0;
        while x < row.x1 as f32 {
            let at = egui::pos2(x, y);
            h.input_mut().events.push(egui::Event::PointerMoved(at));
            h.input_mut().events.push(egui::Event::PointerButton { pos: at, button: egui::PointerButton::Secondary, pressed: true, modifiers: Default::default() });
            h.run();
            h.input_mut().events.push(egui::Event::PointerButton { pos: at, button: egui::PointerButton::Secondary, pressed: false, modifiers: Default::default() });
            h.run();
            if h.state().row_menu_term.is_some() {
                found = true;
                break;
            }
            press(&mut h, egui::Modifiers::NONE, egui::Key::Escape);
            h.run();
            x += 8.0;
        }
        assert!(found, "слово під вказівником знайдено в клітинці");
        let (en, _) = h.state().row_menu_term.clone().unwrap();
        assert!(en == "Death" || en == "mask", "{en}");
        h.run();
        assert!(h.query_by_label_contains(&format!("Додати термін «{en}»")).is_some());
        press(&mut h, egui::Modifiers::NONE, egui::Key::Escape);
        h.run();
        // заборона: потрібен запис; з перекладом, що став забороненим, QA попереджає
        assert!(h.state_mut().st.ban_term_translation("Death mask", "Посмертна маска").contains("Спершу додайте"));
        h.state_mut().st.add_term("Death mask", "Маска смерті");
        assert!(h.state_mut().st.ban_term_translation("Death mask", "Посмертна маска").starts_with("Додано заборону"));
        assert!(h.state_mut().st.ban_term_translation("Death mask", "посмертна маска").contains("уже заборонено"));
        let issues = h.state().st.issues(0, 0, "Посмертна маска");
        assert!(issues.iter().any(|i| i.key == "term-ban"), "{issues:?}");
        let _ = std::fs::remove_dir_all(&base);
    }

    /// Слово, яке вже багато разів перекладене однаково, позначене крапкою-кандидатом; клік відкриває вікно терміна з готовою парою.
    #[test]
    fn a_word_translated_the_same_many_times_is_offered_as_a_term() {
        let base = std::env::temp_dir().join(format!("transly-ui-termcand-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let data = base.join("MyGame").join("data");
        std::fs::create_dir_all(&data).unwrap();
        let things = [("ring", "каблучку"), ("hat", "капелюх"), ("cloak", "плащ"), ("boots", "чоботи"), ("gloves", "рукавички"), ("belt", "пояс"), ("scarf", "шарф"), ("mask", "маску"), ("cape", "накидку"), ("shoe", "черевик")];
        let items: Vec<String> = things.iter().enumerate().map(|(i, (t, _))| format!(r#"{{"id":{},"name":"Thing {}","description":"Take the {t} off","note":""}}"#, i + 1, i + 1)).collect();
        std::fs::write(data.join("Items.json"), format!("[null,{}]", items.join(","))).unwrap();
        let mut app = App::default();
        app.st.open_game(&data).unwrap();
        for r in 0..app.st.row_count(0) {
            let src = app.st.source_of(0, r);
            if let Some(t) = src.strip_prefix("Take the ").and_then(|x| x.strip_suffix(" off")) {
                let uk = things.iter().find(|(e, _)| *e == t).unwrap().1;
                app.st.submit(0, r, &format!("Зніми {uk}")).unwrap();
            }
        }
        warm_usage(&app);
        let ring = (0..app.st.row_count(0)).find(|r| app.st.source_of(0, *r) == "Take the ring off").unwrap();
        app.st.row = Some(ring);
        app.focus = true;
        let mut h = harness(app);
        h.run();
        h.run();
        if let Some(dir) = std::env::var_os("TRANSLY_SHOTS").map(std::path::PathBuf::from) {
            std::fs::create_dir_all(&dir).unwrap();
            h.render().unwrap().save(dir.join("29-term-candidate.png")).unwrap();
        }
        h.get_by_label("Додати термін «take» → «зніми»").click();
        h.run();
        let pop = h.state().term_pop.clone().expect("вікно терміна з готовою парою");
        assert_eq!((pop.en.as_str(), pop.uk.as_str()), ("take", "зніми"));
        let _ = std::fs::remove_dir_all(&base);
    }

    /// «Зібрати» у вікні збірки не завмирає інтерфейс: одразу «Збираю переклад…» і запис у фоні, потім підсумок у повідомленні.
    #[test]
    fn the_build_dialog_starts_a_background_build_and_reports_when_done() {
        let data = game("bgdialog");
        let mut app = App::default();
        app.st.open_game(&data).unwrap();
        app.st.submit(0, 0, "Герой").unwrap();
        app.build_win = Some(app.st.build_defaults());
        let mut h = harness(app);
        h.run();
        h.get_by_label("Зібрати").click();
        h.run_steps(2);
        assert!(h.state().message.starts_with("Збираю переклад") || h.state().message.starts_with("Збірка:"), "{}", h.state().message);
        assert!(h.state().build_win.is_none(), "вікно закрилось одразу");
        for _ in 0..400 {
            if h.state().message.starts_with("Збірка: записано") {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
            h.run_steps(2);
        }
        assert!(h.state().message.starts_with("Збірка: записано 1 файлів"), "{}", h.state().message);
        assert!(!h.state().st.building());
    }

    /// Коли активний рядок прогорнуто за екран, внизу списку з'являється кнопка «Повернутися до активного рядка»; клік повертає його в поле зору, і кнопка зникає.
    #[test]
    fn double_click_on_the_list_scrollbar_brings_the_active_row_back_into_view() {
        let base = std::env::temp_dir().join(format!("transly-ui-locate-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let data = base.join("MyGame").join("data");
        std::fs::create_dir_all(&data).unwrap();
        let items: Vec<String> = (1..=40).map(|i| format!(r#"{{"id":{i},"name":"Hero {i}","nickname":"","profile":"","note":""}}"#)).collect();
        std::fs::write(data.join("Actors.json"), format!("[null,{}]", items.join(","))).unwrap();
        let mut app = App::default();
        app.st.open_game(&data).unwrap();
        app.st.row = Some(0);
        app.focus = true;
        let mut h = harness(app);
        h.run();
        h.run();
        // гортаємо список колесом, доки перший рядок не піде за екран
        let at = egui::pos2(150.0, 400.0);
        for _ in 0..6 {
            h.input_mut().events.push(egui::Event::PointerMoved(at));
            h.input_mut().events.push(egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Point, delta: egui::vec2(0.0, -600.0), modifiers: Default::default() });
            h.run_steps(3);
        }
        h.run_steps(3);
        if let Some(dir) = std::env::var_os("TRANSLY_SHOTS").map(std::path::PathBuf::from) {
            std::fs::create_dir_all(&dir).unwrap();
            h.render().unwrap().save(dir.join("30-locate.png")).unwrap();
        }
        assert!(h.query_by_label_contains("Hero 1 —").is_none(), "активний рядок поза екраном");
        if let Some(dir) = std::env::var_os("TRANSLY_SHOTS").map(std::path::PathBuf::from) {
            std::fs::create_dir_all(&dir).unwrap();
            h.render().unwrap().save(dir.join("60-scroll-thumb.png")).unwrap();
        }
        // подвійний клік по смузі прокручування списку повертає до активного рядка (кнопки «до активного» більше немає)
        double_click_at(&mut h, egui::pos2(331.0, 400.0));
        assert!(h.query_by_label_contains("Hero 1 —").is_some(), "активний рядок знову видно");
        let _ = std::fs::remove_dir_all(&base);
    }

    /// У таблиці та сама кнопка: з'являється внизу, коли активний рядок прогорнуто за екран, і повертає до нього.
    #[test]
    fn double_click_on_the_table_scrollbar_returns_to_the_active_row() {
        let base = std::env::temp_dir().join(format!("transly-ui-locate-grid-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let data = base.join("MyGame").join("data");
        std::fs::create_dir_all(&data).unwrap();
        let items: Vec<String> = (1..=60).map(|i| format!(r#"{{"id":{i},"name":"Hero {i}","nickname":"","profile":"","note":""}}"#)).collect();
        std::fs::write(data.join("Actors.json"), format!("[null,{}]", items.join(","))).unwrap();
        let mut app = App::default();
        app.st.open_game(&data).unwrap();
        app.st.row = Some(0);
        let mut h = harness(app);
        h.run();
        h.run();
        let at = egui::pos2(800.0, 400.0);
        for _ in 0..6 {
            h.input_mut().events.push(egui::Event::PointerMoved(at));
            h.input_mut().events.push(egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Point, delta: egui::vec2(0.0, -600.0), modifiers: Default::default() });
            h.run_steps(2);
        }
        h.run_steps(3);
        assert!(h.query_by_label_contains("Hero 1").is_none(), "активний рядок поза екраном");
        // подвійний клік по смузі прокручування таблиці повертає до активного рядка
        double_click_at(&mut h, egui::pos2(1311.0, 400.0));
        assert!(h.query_all_by_label_contains("Hero 1").count() > 0, "рядок знову видно");
        let _ = std::fs::remove_dir_all(&base);
    }

    /// Вибір рядків без прапорців: клік по номеру вибирає рядок, Ctrl додає, Shift бере діапазон, «№» у шапці вибирає всі; вибрані рядки мають смужку й заливку, угорі «N вибрано».
    #[test]
    fn rows_are_picked_by_clicking_their_number_without_checkboxes() {
        let base = std::env::temp_dir().join(format!("transly-ui-pickrows-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let data = base.join("MyGame").join("data");
        std::fs::create_dir_all(&data).unwrap();
        let items: Vec<String> = (1..=6).map(|i| format!(r#"{{"id":{i},"name":"Hero {i}","nickname":"","profile":"","note":""}}"#)).collect();
        std::fs::write(data.join("Actors.json"), format!("[null,{}]", items.join(","))).unwrap();
        let mut app = App::default();
        app.st.open_game(&data).unwrap();
        app.st.row = Some(0);
        let mut h = harness(app);
        h.run();
        h.run();
        // клік по номеру: поки кнопку тримають, іде протягування й кадри не вщухають, тому кроки задано
        let click_num = |h: &mut Harness<'static, App>, k: usize, mods: egui::Modifiers| {
            let p = center_of(h, &format!("Вибрати рядок {k}"));
            for pressed in [true, false] {
                h.input_mut().modifiers = mods;
                h.input_mut().events.push(egui::Event::PointerMoved(p));
                h.input_mut().events.push(egui::Event::PointerButton { pos: p, button: egui::PointerButton::Primary, pressed, modifiers: mods });
                h.run_steps(3);
            }
            h.input_mut().modifiers = Default::default();
        };
        click_num(&mut h, 2, Default::default());
        assert_eq!(h.state().checked.1.len(), 1, "клік по номеру вибрав рядок");
        // Ctrl додає ще один
        click_num(&mut h, 4, egui::Modifiers::CTRL);
        assert_eq!(h.state().checked.1.len(), 2);
        h.get_by_label_contains("Скасувати вибір");
        if let Some(dir) = std::env::var_os("TRANSLY_SHOTS").map(std::path::PathBuf::from) {
            std::fs::create_dir_all(&dir).unwrap();
            h.render().unwrap().save(dir.join("32-pick-rows.png")).unwrap();
        }
        // «№» у шапці: вибрати всі, ще раз — зняти
        h.get_by_label("Вибрати всі видимі рядки").click();
        h.run();
        assert_eq!(h.state().checked.1.len(), h.state().st.visible_all_len(0));
        h.get_by_label("Вибрати всі видимі рядки").click();
        h.run();
        assert!(h.state().checked.1.is_empty());
        let _ = std::fs::remove_dir_all(&base);
    }

    /// У «Редагуванні» рядки вибираються і в списку ліворуч: Ctrl+клік додає, Shift+клік бере діапазон, звичайний клік знімає вибір; угорі «N вибрано» з «Дії», права кнопка дає меню дій.
    #[test]
    fn rows_can_be_picked_in_the_edit_mode_list_too() {
        let base = std::env::temp_dir().join(format!("transly-ui-listpick-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let data = base.join("MyGame").join("data");
        std::fs::create_dir_all(&data).unwrap();
        let items: Vec<String> = (1..=8).map(|i| format!(r#"{{"id":{i},"name":"Hero {i}","nickname":"","profile":"","note":""}}"#)).collect();
        std::fs::write(data.join("Actors.json"), format!("[null,{}]", items.join(","))).unwrap();
        let mut app = App::default();
        app.st.open_game(&data).unwrap();
        app.st.row = Some(0);
        app.focus = true;
        let mut h = harness(app);
        h.run();
        h.run();
        let click = |h: &mut Harness<'static, App>, name: &str, mods: egui::Modifiers| {
            let b = h.get_by_label_contains(name).bounding_box().unwrap();
            let p = egui::pos2(((b.x0 + b.x1) / 2.0) as f32, ((b.y0 + b.y1) / 2.0) as f32);
            for pressed in [true, false] {
                h.input_mut().modifiers = mods;
                h.input_mut().events.push(egui::Event::PointerMoved(p));
                h.input_mut().events.push(egui::Event::PointerButton { pos: p, button: egui::PointerButton::Primary, pressed, modifiers: mods });
                h.run_steps(3);
            }
            h.input_mut().modifiers = Default::default();
        };
        click(&mut h, "Hero 3 —", egui::Modifiers::CTRL);
        click(&mut h, "Hero 5 —", egui::Modifiers::CTRL);
        assert_eq!(h.state().checked.1.len(), 2, "Ctrl+клік додав два рядки");
        assert_eq!(h.state().st.row, Some(0), "поточний рядок не змінився");
        h.get_by_label("Дії з вибраними рядками");
        if let Some(dir) = std::env::var_os("TRANSLY_SHOTS").map(std::path::PathBuf::from) {
            std::fs::create_dir_all(&dir).unwrap();
            h.render().unwrap().save(dir.join("34-list-pick.png")).unwrap();
        }
        click(&mut h, "Hero 7 —", egui::Modifiers::SHIFT);
        assert_eq!(h.state().checked.1.len(), 3, "Shift+клік: від останнього вибраного (5) до 7");
        click(&mut h, "Hero 2 —", Default::default());
        assert!(h.state().checked.1.is_empty(), "звичайний клік зняв вибір");
        assert_eq!(h.state().st.row, Some(1), "і відкрив рядок");
        let _ = std::fs::remove_dir_all(&base);
    }

    /// У палітрі пошуку (Ctrl+K) довгий текст рядка не заходить під підпис «файл · ключ» праворуч: він скорочується «…» (знімок для перевірки).
    #[test]
    fn long_rows_in_the_search_palette_do_not_run_under_their_place_label() {
        let base = std::env::temp_dir().join(format!("transly-ui-palette-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let data = base.join("MyGame").join("data");
        std::fs::create_dir_all(&data).unwrap();
        let long = "His acts can very well be described as vile and monstrous, but only future history will tell what he really did";
        std::fs::write(data.join("Actors.json"), format!(r#"[null,{{"id":1,"name":"{long}","nickname":"Vile [torso]","profile":"","note":""}}]"#)).unwrap();
        let mut app = App::default();
        app.st.open_game(&data).unwrap();
        app.search_win = Some(usearch::SearchUi::new("vile"));
        let mut h = harness(app);
        h.run_steps(3);
        if let Some(dir) = std::env::var_os("TRANSLY_SHOTS").map(std::path::PathBuf::from) {
            std::fs::create_dir_all(&dir).unwrap();
            h.render().unwrap().save(dir.join("35-palette.png")).unwrap();
        }
        assert!(h.query_all_by_label_contains("His acts can very well").count() >= 1);
    }

    /// «До активного рядка» показує саме активний рядок, навіть далекий (раніше у щільному списку зсув рахувався за висотою повних карток і промахувався).
    #[test]
    fn double_click_on_the_page_number_scrolls_to_the_active_row_even_far_away() {
        let base = std::env::temp_dir().join(format!("transly-ui-locfar-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let data = base.join("MyGame").join("data");
        std::fs::create_dir_all(&data).unwrap();
        let items: Vec<String> = (1..=120).map(|i| format!(r#"{{"id":{i},"name":"Hero {i}","nickname":"","profile":"","note":""}}"#)).collect();
        std::fs::write(data.join("Actors.json"), format!("[null,{}]", items.join(","))).unwrap();
        for compact in [true, false] {
            let mut app = App::default();
            app.st.open_game(&data).unwrap();
            app.compact_rows = compact;
            app.focus = true;
            app.st.row = Some(79);
            app.rows_scroll_to = Some(true);
            let mut h = harness(app);
            h.run_steps(3);
            // гортаємо геть від активного рядка
            for _ in 0..6 {
                h.input_mut().events.push(egui::Event::PointerMoved(egui::pos2(150.0, 400.0)));
                h.input_mut().events.push(egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Point, delta: egui::vec2(0.0, 900.0), modifiers: Default::default() });
                h.run_steps(2);
            }
            assert!(h.query_by_label_contains("Hero 80 —").is_none(), "активний рядок поза екраном (compact={compact})");
            // двічі клікнути по номеру сторінки: повернення до активного рядка
            let pg = h.get_by_label("Сторінка: двічі клікніть, щоб повернутися до активного рядка").bounding_box().unwrap();
            double_click_at(&mut h, egui::pos2(((pg.x0 + pg.x1) / 2.0) as f32, ((pg.y0 + pg.y1) / 2.0) as f32));
            let b = h.query_by_label_contains("Hero 80 —").unwrap_or_else(|| panic!("активний рядок знову на екрані (compact={compact})")).bounding_box().unwrap();
            assert!(b.y0 > 60.0 && b.y1 < 760.0, "рядок усередині списку: {b:?}");
        }
        let _ = std::fs::remove_dir_all(&base);
    }

    /// Подвійний клік по смузі прокручування (бігунку) списку повертає до активного рядка, також коли в списку кілька сторінок.
    #[test]
    fn double_click_on_the_scroll_bar_scrolls_back_to_the_active_row() {
        let base = std::env::temp_dir().join(format!("transly-ui-bardbl-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let data = base.join("MyGame").join("data");
        std::fs::create_dir_all(&data).unwrap();
        let items: Vec<String> = (1..=120).map(|i| format!(r#"{{"id":{i},"name":"Hero {i}","nickname":"","profile":"","note":""}}"#)).collect();
        std::fs::write(data.join("Actors.json"), format!("[null,{}]", items.join(","))).unwrap();
        let mut app = App::default();
        app.st.open_game(&data).unwrap();
        app.compact_rows = true;
        app.focus = true;
        app.st.row = Some(79);
        app.rows_scroll_to = Some(true);
        let mut h = harness(app);
        h.run_steps(3);
        for _ in 0..6 {
            h.input_mut().events.push(egui::Event::PointerMoved(egui::pos2(150.0, 400.0)));
            h.input_mut().events.push(egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Point, delta: egui::vec2(0.0, 900.0), modifiers: Default::default() });
            h.run_steps(2);
        }
        assert!(h.query_by_label_contains("Hero 80 —").is_none(), "активний рядок поза екраном");
        // смуга прокручування лівого списку: правий край картки (x≈334), посередині висоти
        double_click_at(&mut h, egui::pos2(334.0, 400.0));
        h.run_steps(4);
        assert!(h.query_by_label_contains("Hero 80 —").is_some(), "двічі по смузі повернуло до активного рядка");
        let _ = std::fs::remove_dir_all(&base);
    }

    /// Подвійний клік по смузі прокручування гортає список плавно: спершу рядок ще не видно й анімація йде, потім він на місці.
    #[test]
    fn double_click_on_the_scroll_bar_scrolls_smoothly() {
        let base = std::env::temp_dir().join(format!("transly-ui-barsmooth-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let data = base.join("MyGame").join("data");
        std::fs::create_dir_all(&data).unwrap();
        let items: Vec<String> = (1..=120).map(|i| format!(r#"{{"id":{i},"name":"Hero {i}","nickname":"","profile":"","note":""}}"#)).collect();
        std::fs::write(data.join("Actors.json"), format!("[null,{}]", items.join(","))).unwrap();
        let mut app = App::default();
        app.st.open_game(&data).unwrap();
        app.compact_rows = true;
        app.focus = true;
        app.st.row = Some(79);
        app.rows_scroll_to = Some(true);
        let mut h = Harness::builder().with_size(egui::vec2(1360.0, 800.0)).with_step_dt(1.0 / 60.0).build_state(|ctx, app: &mut App| {
            theme::apply(ctx);
            app.frame(ctx);
        }, app);
        h.run_steps(3);
        for _ in 0..6 {
            h.input_mut().events.push(egui::Event::PointerMoved(egui::pos2(150.0, 400.0)));
            h.input_mut().events.push(egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Point, delta: egui::vec2(0.0, 900.0), modifiers: Default::default() });
            h.run_steps(2);
        }
        let p = egui::pos2(334.0, 400.0);
        h.input_mut().events.push(egui::Event::PointerMoved(p));
        h.run_steps(2);
        for _ in 0..2 {
            h.input_mut().events.push(egui::Event::PointerButton { pos: p, button: egui::PointerButton::Primary, pressed: true, modifiers: Default::default() });
            h.input_mut().events.push(egui::Event::PointerButton { pos: p, button: egui::PointerButton::Primary, pressed: false, modifiers: Default::default() });
            h.run_steps(1);
        }
        h.run_steps(2);
        assert!(h.state().rows_anim.is_some(), "анімація прокрутки запущена");
        assert!(h.query_by_label_contains("Hero 80 —").is_none(), "рядок ще не на місці: список гортається, а не стрибає");
        h.run_steps(40);
        assert!(h.state().rows_anim.is_none(), "анімація скінчилась");
        assert!(h.query_by_label_contains("Hero 80 —").is_some(), "наприкінці активний рядок на екрані");
        let _ = std::fs::remove_dir_all(&base);
    }

    /// Перегляд переносу на справжньому тексті гри: `cargo test -p transly-app wrap_text_probe -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn wrap_text_probe() {
        let data = game("wrapprobe");
        let mut app = App::default();
        app.st.open_game(&data).unwrap();
        let mut h = harness(app);
        h.run_steps(4);
        let texts = [
            "\\>\\i[1005]\\}ОЗОРЕЦЬ\\{\\<\nА як саме — \\SEX[сам|сама] здогадайся! Якщо навіть того не спроможешся, то ти \\SEX[безнадійний і|безнадійна й] абсолютно не \\SEX[придатний у|придатна в] кожному сенсі цих слів»",
            "«Задля того я тут. Аби пояснити ситуацію, у якій ти зараз \\SEX[опинився|опинилася]. Аби розповісти про ту неабияку нагоду, котра підвертається раз у житті, і котра сама потрапила тобі до рук»",
        ];
        let g = h.state().st.glyphs().expect("ширини є");
        for text in texts {
            for (name, hy) in [("лише коли треба", transly_core::wrapconfig::HyphenMode::Needed), ("коли краще заповнює", transly_core::wrapconfig::HyphenMode::Fill)] {
                let mut w = h.state().st.wrap_settings();
                w.hyphen = hy;
                h.state_mut().st.set_wrap_settings(&w);
                let (out, n) = h.state().st.wrap_preview(text, false);
                println!("--- {name}: {n} рядків (вікно 780 px)");
                for l in out.split('\n') {
                    // ширша з двох форм, як міряє перенесення
                    let wide = g.width(&transly_core::controlcodes::visible_text(&transly_core::gender::resolve(l, false))).max(g.width(&transly_core::controlcodes::visible_text(&transly_core::gender::resolve(l, true))));
                    println!("  {:>4.0} px | {l}", wide);
                }
            }
        }
        let _ = std::fs::remove_dir_all(data.parent().unwrap().parent().unwrap());
    }

    /// Ширини рядків на справжніх шрифтах гри: `TRANSLY_FONTS=<тека зі шрифтами й gamefont.css> cargo test -p transly-app fonts_probe -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn fonts_probe() {
        let Some(src) = std::env::var_os("TRANSLY_FONTS").map(std::path::PathBuf::from) else { return };
        let data = game("fontsprobe");
        let root = data.parent().unwrap().to_path_buf();
        let fonts = root.join("www").join("fonts");
        std::fs::create_dir_all(&fonts).unwrap();
        for e in std::fs::read_dir(&src).unwrap().flatten() {
            std::fs::copy(e.path(), fonts.join(e.file_name())).unwrap();
        }
        for choice in [None, Some("CrimsonText-Regular.ttf".to_string()), Some("mplus-1m-regular.ttf".to_string())] {
            let mut app = App::default();
            app.st.open_game(&root).unwrap();
            app.st.set_fallback_font_choice(choice.clone());
            let mut h = harness(app);
            h.run_steps(5);
            let g = h.state().st.glyphs().expect("ширини є");
            println!("--- вибір: {choice:?}");
            for t in ["А як саме — сам здогадайся! Якщо навіть того не", "спроможешся, то ти безнадійний і абсолютно не придатний у"] {
                println!("  {:>4.0} px | {t}", g.width(t));
            }
        }
        let _ = std::fs::remove_dir_all(root.parent().unwrap());
    }

    /// Знімок сторінки «Перенесення рядків» із порівнянням шрифтів: `TRANSLY_FONTS=<тека шрифтів> TRANSLY_SHOTS=<тека> cargo test -p transly-app wrap_page_shot -- --ignored`.
    #[test]
    #[ignore]
    fn wrap_page_shot() {
        let (Some(src), Some(out)) = (std::env::var_os("TRANSLY_FONTS").map(std::path::PathBuf::from), std::env::var_os("TRANSLY_SHOTS").map(std::path::PathBuf::from)) else { return };
        std::fs::create_dir_all(&out).unwrap();
        let data = game("wrappage");
        let root = data.parent().unwrap().to_path_buf();
        let fonts = root.join("www").join("fonts");
        std::fs::create_dir_all(&fonts).unwrap();
        for e in std::fs::read_dir(&src).unwrap().flatten() {
            std::fs::copy(e.path(), fonts.join(e.file_name())).unwrap();
        }
        let mut app = App::default();
        app.st.open_game(&root).unwrap();
        let mut h = harness(app);
        h.run_steps(4);
        h.state_mut().act_wrap();
        h.run_steps(6);
        h.render().unwrap().save(out.join("wrap-page.png")).unwrap();
        let _ = std::fs::remove_dir_all(root.parent().unwrap());
    }

    /// Інтерфейс сам міряє літери шрифту гри для перенесення в пікселях: кирилиця зі шрифту із засічками (як у грі), не з Inter.
    #[test]
    fn the_app_measures_the_game_font_for_pixel_wrapping() {
        let data = game("glyphs");
        let mut app = App::default();
        app.st.open_game(&data).unwrap();
        let mut h = harness(app);
        h.run_steps(4);
        let g = h.state().st.glyphs().expect("знімок ширин літер є");
        assert_eq!(g.font, 28.0, "розмір шрифту вікна гри");
        assert!(g.known('ш') && g.known('і') && g.known('«'));
        assert!(g.width("ш") > g.width("і"), "літери різної ширини: {} і {}", g.width("ш"), g.width("і"));
        assert!(g.width("ш") > 5.0 && g.width("ш") < 40.0, "ширина в пікселях шрифту 28: {}", g.width("ш"));
        let _ = std::fs::remove_dir_all(data.parent().unwrap().parent().unwrap());
    }

    /// Гра зі сценою, де діалог розходиться після вибору й умови.
    fn branching_game(tag: &str) -> std::path::PathBuf {
        let data = game(tag);
        let c = |code: i64, indent: i64, p: &str| format!(r#"{{"code":{code},"indent":{indent},"parameters":[{p}]}}"#);
        let say = |indent: i64, text: &str| [c(101, indent, r#""",0,0,2,"Озорець""#), c(401, indent, &format!("\"{text}\""))].join(",");
        let list = [
            say(0, "Do you want to know the price?"),
            c(102, 0, r#"["Мовчати","Втекти"],1"#),
            c(402, 0, r#"0,"Мовчати""#),
            say(1, "Silence is wise."),
            say(1, "Remember that."),
            c(402, 0, r#"1,"Втекти""#),
            c(111, 1, "0,112,0"),
            say(2, "You will not get far!"),
            c(411, 1, ""),
            say(2, "Fine, go."),
            c(412, 1, ""),
            c(404, 0, ""),
            say(0, "Now, the next test."),
            c(0, 0, ""),
        ]
        .join(",");
        std::fs::write(data.join("Map001.json"), format!(r#"{{"displayName":"Лабораторія","events":[null,{{"id":1,"name":"EV1","x":1,"y":1,"pages":[{{"conditions":{{}},"list":[{list}],"trigger":0}}]}}]}}"#)).unwrap();
        data
    }

    /// Репліки сцени знають свої гілки: після вибору варіанти, умова всередині варіанта, а після зведення гілок шлях порожній.
    #[test]
    fn the_scene_lines_know_their_branches() {
        let data = branching_game("branches");
        let mut app = App::default();
        app.st.open_game(&data).unwrap();
        let f = app.st.file_names().iter().position(|n| n == "Map001.json").unwrap();
        let first = (0..app.st.row_count(f)).find(|r| app.st.scene_view(f, *r).is_some()).unwrap();
        let v = app.st.scene_view(f, first).unwrap();
        let by_src = |t: &str| v.lines.iter().find(|l| l.source == t).unwrap_or_else(|| panic!("нема рядка {t}: {:?}", v.lines.iter().map(|l| l.source.clone()).collect::<Vec<_>>()));
        assert!(by_src("Do you want to know the price?").path.is_empty());
        assert_eq!(by_src("Silence is wise.").path.len(), 1);
        assert_eq!(by_src("Silence is wise.").path[0].no, 1);
        assert_eq!(by_src("You will not get far!").path.len(), 2, "умова всередині варіанта 2");
        assert_eq!(by_src("Fine, go.").path[1].kind, transly_core::scenebranch::BranchKind::Else);
        assert!(by_src("Now, the next test.").path.is_empty(), "після зведення гілок нема");
        let _ = std::fs::remove_dir_all(data.parent().unwrap().parent().unwrap());
    }

    /// Сцена показує гілки: заголовки варіантів і умов, «гілки сходяться»; клік по заголовку згортає гілку й ховає її репліки.
    #[test]
    fn the_scene_shows_the_branches_and_a_header_collapses_its_lines() {
        let data = branching_game("branchui");
        let mut app = App::default();
        app.st.open_game(&data).unwrap();
        let f = app.st.file_names().iter().position(|n| n == "Map001.json").unwrap();
        app.st.file = Some(f);
        app.st.row = (0..app.st.row_count(f)).find(|r| app.st.scene_view(f, *r).is_some());
        app.scene_mode = true;
        let mut h = harness(app);
        h.run();
        h.run();
        h.get_by_label("Гілка: Варіант 1 · «Мовчати»");
        h.get_by_label("Гілка: Варіант 2 · «Втекти»");
        h.get_by_label("Гілка: Якщо перемикач № 112 увімкнено");
        h.get_by_label("Гілка: Інакше");
        let say = |h: &Harness<'static, App>, t: &str| h.query_by_label_contains(t).is_some();
        assert!(say(&h, "Silence is wise."));
        h.get_by_label("Гілка: Варіант 1 · «Мовчати»").click();
        h.run();
        assert!(!say(&h, "Silence is wise."), "згорнута гілка ховає свої репліки");
        assert!(say(&h, "You will not get far!"), "інша гілка на місці");
        h.get_by_label("Гілка: Варіант 1 · «Мовчати»").click();
        h.run();
        assert!(say(&h, "Silence is wise."), "і знову розгортається");
        let _ = std::fs::remove_dir_all(data.parent().unwrap().parent().unwrap());
    }

    /// Знімок гілок у сцені: `TRANSLY_SHOTS=<тека> cargo test -p transly-app branch_shots -- --ignored`.
    #[test]
    #[ignore]
    fn branch_shots() {
        let Some(dir) = std::env::var_os("TRANSLY_SHOTS").map(std::path::PathBuf::from) else { return };
        std::fs::create_dir_all(&dir).unwrap();
        let data = branching_game("branchshot");
        let mut app = App::default();
        app.st.open_game(&data).unwrap();
        let f = app.st.file_names().iter().position(|n| n == "Map001.json").unwrap();
        app.st.file = Some(f);
        app.st.row = (0..app.st.row_count(f)).find(|r| app.st.scene_view(f, *r).is_some());
        app.scene_mode = true;
        let mut h = harness(app);
        h.run();
        h.run();
        h.render().unwrap().save(dir.join("branches.png")).unwrap();
        for _ in 0..4 {
            h.input_mut().events.push(egui::Event::PointerMoved(egui::pos2(830.0, 450.0)));
            h.input_mut().events.push(egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Point, delta: egui::vec2(0.0, -700.0), modifiers: Default::default() });
            h.run_steps(2);
        }
        h.run_steps(10);
        h.render().unwrap().save(dir.join("branches2.png")).unwrap();
        let _ = std::fs::remove_dir_all(data.parent().unwrap().parent().unwrap());
    }

    /// Формула вирівнювання за рисками бігунка: середина елемента й середина бігунка на одній висоті для будь-яких розмірів.
    #[test]
    fn the_grip_alignment_formula_puts_the_row_level_with_the_thumb() {
        for (view, content) in [(300.0_f32, 1800.0_f32), (640.0, 5000.0), (500.0, 700.0), (320.0, 100_000.0)] {
            for mid in [view * 0.7, content * 0.3, content * 0.5, content * 0.77] {
                let off = layout::grip_aligned_offset(mid, view, content);
                let row_y = mid - off;
                let thumb_y = (off + view / 2.0) * view / content;
                if off > 0.0 && off < content - view {
                    assert!((row_y - thumb_y).abs() < 0.01, "view {view} content {content} mid {mid}: рядок {row_y}, бігунок {thumb_y}");
                }
            }
        }
        assert_eq!(layout::grip_aligned_offset(5.0, 300.0, 200.0), 0.0, "коротший за вікно вміст не гортається");
        assert_eq!(layout::grip_aligned_offset(0.0, 300.0, 1800.0), 0.0, "починається не раніше початку");
        assert_eq!(layout::grip_aligned_offset(1799.0, 300.0, 1800.0), 1500.0, "і не далі кінця");
    }

    /// Заплата egui: `scroll_to_grips` ставить середину рядка на одну висоту з серединою бігунка (там риски), а клік по самому бігунку (без перетягування)
    /// повідомляє програмі, що треба йти до активного рядка.
    #[test]
    fn scrolling_to_the_grips_levels_the_row_with_the_thumb_and_a_click_on_the_thumb_asks_for_it() {
        #[derive(Default)]
        struct S {
            go: bool,
            clicked: bool,
            row_y: f32,
            geo: (f32, f32, f32, f32, f32),
        }
        let mut h = Harness::builder().with_size(egui::vec2(400.0, 300.0)).with_step_dt(1.0 / 60.0).build_state(
            |ctx, s: &mut S| {
                theme::apply(ctx);
                egui::CentralPanel::default().show(ctx, |ui| {
                    let mut target = Rect::NOTHING;
                    let out = egui::ScrollArea::vertical().id_salt("t").auto_shrink([false; 2]).show(ui, |ui| {
                        for i in 0..100 {
                            let r = ui.label(format!("Row {i}"));
                            if i == 70 {
                                target = r.rect;
                            }
                        }
                        if s.go {
                            s.go = false;
                            layout::scroll_to_grips(ui, target);
                        }
                    });
                    s.clicked |= layout::scroll_grip(&out, ui, Some((target.top() - out.inner_rect.top() + out.state.offset.y, target.bottom() - out.inner_rect.top() + out.state.offset.y)));
                    s.row_y = target.center().y;
                    s.geo = (out.state.offset.y, out.inner_rect.height(), out.content_size.y, out.inner_rect.top(), out.inner_rect.right());
                });
            },
            S::default(),
        );
        h.run_steps(30);
        // клік по бігунку нагорі (offset 0): центр бігунка = inner.top + view/2 * view/content, x біля правого краю
        let (off, view, content, top, right) = h.state().geo;
        assert_eq!(off, 0.0);
        let thumb_cy = top + (off + view / 2.0) * view / content;
        let p = egui::pos2(right + 4.0, thumb_cy); // смуга праворуч від вмісту, коли вона вже з'явилась
        h.input_mut().events.push(egui::Event::PointerMoved(p));
        h.run_steps(3);
        h.input_mut().events.push(egui::Event::PointerButton { pos: p, button: egui::PointerButton::Primary, pressed: true, modifiers: Default::default() });
        h.run_steps(1);
        h.input_mut().events.push(egui::Event::PointerButton { pos: p, button: egui::PointerButton::Primary, pressed: false, modifiers: Default::default() });
        h.run_steps(2);
        assert!(h.state().clicked, "клік по бігунку передано програмі");
        // а тепер сам хід: до рядка 70, середина якого стає на одній висоті з бігунком
        h.state_mut().go = true;
        h.run_steps(120);
        let (off, view, content, top, _) = h.state().geo;
        let thumb_cy = top + (off + view / 2.0) * view / content;
        assert!(off > 100.0, "список прогорнуто: {off}");
        assert!((h.state().row_y - thumb_cy).abs() < 1.5, "середина рядка {} і середина бігунка {} на одній висоті", h.state().row_y, thumb_cy);
    }

    /// Біля показника сторінки кнопка «до активного рядка» є завжди (навіть коли активний рядок на екрані).
    #[test]
    fn the_page_indicator_has_no_locate_button_beside_it() {
        let base = std::env::temp_dir().join(format!("transly-ui-pager-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let data = base.join("MyGame").join("data");
        std::fs::create_dir_all(&data).unwrap();
        let items: Vec<String> = (1..=120).map(|i| format!(r#"{{"id":{i},"name":"Hero {i}","nickname":"","profile":"","note":""}}"#)).collect();
        std::fs::write(data.join("Actors.json"), format!("[null,{}]", items.join(","))).unwrap();
        let mut app = App::default();
        app.st.open_game(&data).unwrap();
        app.st.row = Some(0);
        app.focus = true;
        let mut h = harness(app);
        h.run();
        h.run();
        h.get_by_label("Сторінка: двічі клікніть, щоб повернутися до активного рядка");
        assert!(h.query_by_label("Повернутися до активного рядка").is_none(), "окремої кнопки біля показника сторінки більше немає");
        if let Some(dir) = std::env::var_os("TRANSLY_SHOTS").map(std::path::PathBuf::from) {
            std::fs::create_dir_all(&dir).unwrap();
            h.render().unwrap().save(dir.join("36-pager.png")).unwrap();
        }
        let _ = std::fs::remove_dir_all(&base);
    }

    /// Затінення біля перемикача сторінок не перекриває бігунок смуги прокручування: колір бігунка внизу той самий, що вище.
    #[test]
    fn the_pager_fade_does_not_cover_the_scroll_thumb() {
        let base = std::env::temp_dir().join(format!("transly-ui-thumbpager-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let data = base.join("MyGame").join("data");
        std::fs::create_dir_all(&data).unwrap();
        let items: Vec<String> = (1..=150).map(|i| format!(r#"{{"id":{i},"name":"Hero {i}","nickname":"","profile":"","note":""}}"#)).collect();
        std::fs::write(data.join("Actors.json"), format!("[null,{}]", items.join(","))).unwrap();
        let mut app = App::default();
        app.st.open_game(&data).unwrap();
        app.focus = true;
        app.compact_rows = true;
        app.st.row = Some(0);
        let mut h = harness(app);
        h.run_steps(3);
        for _ in 0..14 {
            h.input_mut().events.push(egui::Event::PointerMoved(egui::pos2(150.0, 400.0)));
            h.input_mut().events.push(egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Point, delta: egui::vec2(0.0, -900.0), modifiers: Default::default() });
            h.run_steps(2);
        }
        h.input_mut().events.push(egui::Event::PointerMoved(egui::pos2(700.0, 500.0)));
        h.run_steps(14);
        let img = h.render().unwrap();
        // бігунок: колонка x≈334 (тонкий бігунок у спокої), видно світліші пікселі (r > 100); беремо його нижній край
        let ys: Vec<u32> = (80..770u32).filter(|y| img.get_pixel(334, *y)[0] > 100).collect();
        assert!(!ys.is_empty(), "бігунок видно");
        let bottom = *ys.last().unwrap();
        assert!(bottom > 700, "бігунок унизу списку: {bottom}");
        // бігунок напівпрозорий і трохи просвічує тло, тож допуск у кілька відтінків; затемнення дало б різницю в десятки
        let (a, b) = (img.get_pixel(334, bottom - 4), img.get_pixel(334, bottom - 12));
        assert!((0..3).all(|c| (a[c] as i32 - b[c] as i32).abs() <= 6), "біля перемикача бігунок не затемнено: {a:?} проти {b:?}");
        let _ = std::fs::remove_dir_all(&base);
    }

    /// Кілька QA-приміток із місцем у тексті підкреслюються в полі й не складаються в картку «N зауважень».
    #[test]
    fn several_qa_notes_with_places_are_underlined_in_the_field_and_make_no_card() {
        let data = game("qacard");
        let mut app = App::default();
        app.st.open_game(&data).unwrap();
        app.st.edit(0, 0, "  Подвійні  пробіли  ");
        app.focus = true;
        app.st.row = Some(0);
        let mut h = harness(app);
        h.run_steps(4);
        assert!(h.query_by_label_contains("зауважень до рядка").is_none() && h.query_by_label_contains("зауваження до рядка").is_none(), "картки нема: місця підкреслені в полі");
        assert!(h.query_all_by_label_contains("Зауваження:").count() >= 2, "кожне місце підкреслене й має підказку");
        assert!(h.query_by_label("Лишити все так").is_none(), "кнопки «Лишити все так» нема");
    }

    /// Нижній рядок не повторює, де ви зараз (це вже в заголовку), а лічильник вичитування клікабельний і показує лише ці рядки.
    #[test]
    fn the_status_bar_does_not_repeat_the_position_and_counts_are_clickable() {
        let data = game("statusbar");
        let mut app = App::default();
        app.st.open_game(&data).unwrap();
        app.st.edit(0, 0, "Герой");
        let _ = app.st.submit(0, 0, "Герой");
        app.st.row = Some(0);
        let mut h = harness(app);
        h.run_steps(3);
        assert!(h.query_by_label_contains("рядок 1 з").is_none(), "положення рядка в нижньому рядку не повторюється");
        h.get_by_label_contains("вичитування").click();
        h.run_steps(2);
        assert_eq!(h.state().st.filter, Filter::Sent);
    }

    /// Клавіатурне виділення рядків: Shift+↓ тягне виділення, Shift+↑ повертає назад, Ctrl+A — усі, Esc знімає.
    #[test]
    fn rows_are_selected_with_the_keyboard() {
        let data = game("kbselect");
        let mut app = App::default();
        app.st.open_game(&data).unwrap();
        app.st.row = Some(0);
        let mut h = harness(app);
        h.run();
        h.run();
        let sh = egui::Modifiers::SHIFT;
        press(&mut h, sh, egui::Key::ArrowDown);
        h.run();
        press(&mut h, sh, egui::Key::ArrowDown);
        h.run();
        let mut got: Vec<usize> = h.state().checked.1.iter().copied().collect();
        got.sort();
        assert_eq!(got, [0, 1, 2], "{:?}", h.state().checked);
        press(&mut h, sh, egui::Key::ArrowUp);
        h.run();
        let mut got: Vec<usize> = h.state().checked.1.iter().copied().collect();
        got.sort();
        assert_eq!(got, [0, 1], "назад по тому ж якорі виділення стискається");
        press(&mut h, egui::Modifiers::NONE, egui::Key::Escape);
        h.run();
        assert!(h.state().checked.1.is_empty(), "Esc знімає виділення");
        press(&mut h, egui::Modifiers::COMMAND, egui::Key::A);
        h.run();
        assert_eq!(h.state().checked.1.len(), 4, "Ctrl+A — усі видимі рядки");
        // у текстовому полі Ctrl+A лишається звичайним виділенням тексту
        h.state_mut().checked.1.clear();
    }

    /// Папка гри, перетягнута на вікно, відкривається; недавні ігри стоять на порожньому екрані й у меню «Файл».
    #[test]
    fn a_dropped_folder_opens_and_recent_games_are_listed() {
        let a = game("dropa");
        let b = game("dropb");
        let mut app = App::default();
        app.st.open_game(&a).unwrap();
        let mut h = harness(app);
        h.run();
        h.input_mut().dropped_files.push(egui::DroppedFile { path: Some(b.clone()), ..Default::default() });
        h.run();
        h.run();
        assert_eq!(h.state().st.dir.as_deref(), Some(b.as_path()), "перетягнута папка відкрилась");
        assert_eq!(h.state().st.recent.first(), Some(&b));
        assert_eq!(h.state().st.recent.get(1), Some(&a));
        // файл усередині теки гри відкриває цю теку
        h.input_mut().dropped_files.push(egui::DroppedFile { path: Some(a.join("Actors.json")), ..Default::default() });
        h.run();
        h.run();
        assert_eq!(h.state().st.dir.as_deref(), Some(a.as_path()));
        // порожній екран пропонує недавні
        let mut app2 = App::default();
        app2.st.recent = vec![a.clone(), b.clone()];
        let mut h2 = harness(app2);
        h2.run();
        h2.run();
        // назви обох ігор збігаються («MyGame»): друга в списку — b
        h2.get_all_by_label(&format!("Недавня гра: {}", crate::state::game_title(&b))).nth(1).unwrap().click();
        h2.run();
        h2.run();
        assert_eq!(h2.state().st.dir.as_deref(), Some(b.as_path()));
    }

    /// Відкриті меню стрічки (Файл, Перехід, Вигляд, Інструменти) і вікно фільтрів: `TRANSLY_SHOTS=<тека> cargo test -p transly-app visual_menus -- --ignored`.
    #[test]
    #[ignore]
    fn visual_menus() {
        let Some(out) = std::env::var_os("TRANSLY_SHOTS").map(std::path::PathBuf::from) else { return };
        std::fs::create_dir_all(&out).unwrap();
        let data = game("menusshot");
        let mut app = App::default();
        app.st.open_game(&data).unwrap();
        app.st.row = Some(0);
        // мінімальний розмір вікна: найдовше меню («Інструменти») має вміщатись
        let mut h = Harness::builder().with_size(egui::vec2(1000.0, 600.0)).build_state(|ctx, app: &mut App| {
            theme::apply(ctx);
            app.frame(ctx);
        }, app);
        h.run();
        h.run();
        for (label, name) in [("Меню Файл", "m1-file"), ("Меню Перехід", "m2-goto"), ("Меню Вигляд", "m3-view"), ("Меню Інструменти", "m4-tools")] {
            if h.query_by_label("Головне меню").is_some() {
                h.get_by_label("Головне меню").click();
                h.run();
                h.run();
            }
            let p = center_of(&h, label);
            press_at(&mut h, p);
            h.run();
            h.run();
            h.render().unwrap().save(out.join(format!("{name}.png"))).unwrap();
            press(&mut h, egui::Modifiers::NONE, egui::Key::Escape);
            h.run();
            h.run();
            h.run();
        }
        h.run();
        if let Some(b) = h.query_by_label("Додати фільтр") {
            b.click();
            h.run();
            h.run();
            h.render().unwrap().save(out.join("m5-filter.png")).unwrap();
        }
    }

    /// Вікно «Правила QA»: `TRANSLY_SHOTS=<тека> cargo test -p transly-app visual_qa_rules -- --ignored`.
    #[test]
    #[ignore]
    fn visual_qa_rules() {
        let Some(out) = std::env::var_os("TRANSLY_SHOTS").map(std::path::PathBuf::from) else { return };
        std::fs::create_dir_all(&out).unwrap();
        let data = game("qashot");
        let mut app = App::default();
        app.st.open_game(&data).unwrap();
        app.act_qa_rules();
        let mut h = harness(app);
        h.run();
        h.run();
        h.render().unwrap().save(out.join("qa-rules.png")).unwrap();
    }

    /// Порожній стан (гру не відкрито) у двох розмірах: `TRANSLY_SHOTS=<тека> cargo test -p transly-app visual_empty -- --ignored`.
    #[test]
    #[ignore]
    fn visual_empty() {
        let Some(out) = std::env::var_os("TRANSLY_SHOTS").map(std::path::PathBuf::from) else { return };
        std::fs::create_dir_all(&out).unwrap();
        for (w, hh) in [(1280.0_f32, 720.0_f32), (1000.0, 600.0)] {
            let mut h = Harness::builder().with_size(egui::vec2(w, hh)).build_state(|ctx, app: &mut App| {
                theme::apply(ctx);
                app.frame(ctx);
            }, {
                let mut app = App::default();
                app.st.recent = vec![game("e1"), game("e2"), game("e3")];
                app
            });
            h.run();
            h.run();
            h.render().unwrap().save(out.join(format!("e-{}x{}.png", w as i32, hh as i32))).unwrap();
        }
    }

    /// Сповіщення-«тости» (звичайне, з довгим текстом, помилка): `TRANSLY_SHOTS=<тека> cargo test -p transly-app visual_toasts -- --ignored`.
    #[test]
    #[ignore]
    fn visual_toasts() {
        let Some(out) = std::env::var_os("TRANSLY_SHOTS").map(std::path::PathBuf::from) else { return };
        std::fs::create_dir_all(&out).unwrap();
        let data = game("toastshot");
        let mut app = App::default();
        app.st.open_game(&data).unwrap();
        app.st.row = Some(0);
        let mut h = harness(app);
        h.run();
        for (i, msg) in ["Надіслано", "Скопійовано в рядки (чернетки): 5. Скасувати можна кнопкою нижче, поки не змінилось щось інше у цьому файлі.", "Не вдалося записати файл: доступ заборонено (os error 5). Закрийте гру й спробуйте ще раз."].into_iter().enumerate() {
            h.state_mut().message = msg.to_string();
            h.run();
            h.run();
            h.render().unwrap().save(out.join(format!("t{}.png", i + 1))).unwrap();
        }
    }

    /// Знімок меню запуску (конфігурації й стан збірки): `TRANSLY_SHOTS=<тека> cargo test -p transly-app cfg_menu_shot -- --ignored`.
    #[test]
    #[ignore]
    fn cfg_menu_shot() {
        let Some(out) = std::env::var_os("TRANSLY_SHOTS").map(std::path::PathBuf::from) else { return };
        std::fs::create_dir_all(&out).unwrap();
        let base = std::env::temp_dir().join(format!("transly-ui-cfgshot-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let root = base.join("MyGame");
        std::fs::create_dir_all(root.join("data")).unwrap();
        std::fs::write(root.join("data").join("Items.json"), r#"[null,{"id":1,"name":"Potion","description":"a","iconIndex":0,"note":""}]"#).unwrap();
        let mut app = App::default();
        app.st.open_game(&root).unwrap();
        app.st.row = Some(0);
        let mut h = harness(app);
        h.run();
        h.get_by_label_contains("Стан збірки").click();
        h.run();
        h.run();
        h.render().unwrap().save(out.join("cfg1-never.png")).unwrap();
        h.state_mut().st.submit(0, 0, "Зілля").unwrap();
        h.state_mut().st.build_with(&state::BuildChoice { only_approved: false, include_drafts: true, block_errors: false }).unwrap();
        h.run();
        h.run();
        h.render().unwrap().save(out.join("cfg2-fresh.png")).unwrap();
    }

    /// Знімок картки «Копії» в редагуванні: `TRANSLY_SHOTS=<тека> cargo test -p transly-app copies_shot -- --ignored`.
    #[test]
    #[ignore]
    fn copies_shot() {
        let Some(out) = std::env::var_os("TRANSLY_SHOTS").map(std::path::PathBuf::from) else { return };
        std::fs::create_dir_all(&out).unwrap();
        let base = std::env::temp_dir().join(format!("transly-ui-copiesshot-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let root = base.join("MyGame");
        let data = root.join("data");
        std::fs::create_dir_all(&data).unwrap();
        let items: Vec<String> = (1..=6).map(|i| format!(r#"{{"id":{i},"name":"Potion","description":"d{i}","iconIndex":0,"note":""}}"#)).collect();
        std::fs::write(data.join("Items.json"), format!("[null,{}]", items.join(","))).unwrap();
        let mut app = App::default();
        app.st.open_game(&root).unwrap();
        let ri = (0..app.st.row_count(0)).find(|r| app.st.source_of(0, *r) == "Potion").unwrap();
        let _ = app.st.submit(0, ri, "Зілля");
        app.st.row = Some(ri);
        app.focus = true;
        app.rail = 1;
        let mut h = harness(app);
        h.run();
        h.run();
        h.render().unwrap().save(out.join("c1-edit.png")).unwrap();
        h.get_by_label("Повтори: меню").click();
        h.run();
        h.run();
        h.render().unwrap().save(out.join("c2-menu.png")).unwrap();
        h.get_by_label("Зняти головного").click();
        h.run();
        h.run();
        h.render().unwrap().save(out.join("c2-main.png")).unwrap();
    }

    /// Знімок таблиці з піктограмами замість кодів `\i[N]`: `TRANSLY_SHOTS=<тека> cargo test -p transly-app icons_cell_shot -- --ignored`.
    #[test]
    #[ignore]
    fn icons_cell_shot() {
        let Some(out) = std::env::var_os("TRANSLY_SHOTS").map(std::path::PathBuf::from) else { return };
        std::fs::create_dir_all(&out).unwrap();
        let base = std::env::temp_dir().join(format!("transly-ui-iconcell-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let root = base.join("MyGame");
        let data = root.join("data");
        std::fs::create_dir_all(&data).unwrap();
        std::fs::create_dir_all(root.join("img").join("system")).unwrap();
        let items = [
            r#"\\>\\i[73]\\}ARIN\\{\\< «I will teach you to run away! Ha-ha-ha»"#,
            r#"\\i[5]Potion \\i[6]\\i[7] and more text that is long enough to wrap onto the second line of the cell, \\i[8] ok"#,
            "No codes here",
        ];
        let list: Vec<String> = items.iter().enumerate().map(|(i, t)| format!(r#"{{"id":{},"name":"{}","description":"d","iconIndex":0,"note":""}}"#, i + 1, t)).collect();
        std::fs::write(data.join("Items.json"), format!("[null,{}]", list.join(","))).unwrap();
        let mut icons = image::RgbaImage::from_pixel(512, 384, image::Rgba([0, 0, 0, 0]));
        for n in 0..96u32 {
            for y in 3..29 {
                for x in 3..29 {
                    icons.put_pixel((n % 16) * 32 + x, (n / 16) * 32 + y, image::Rgba([(60 + n * 2) as u8, 200 - n as u8, 90 + n as u8, 255]));
                }
            }
        }
        icons.save(root.join("img").join("system").join("IconSet.png")).unwrap();
        let mut app = App::default();
        app.st.open_game(&root).unwrap();
        app.st.file = Some(0);
        app.st.row = Some(0);
        let mut h = harness(app);
        h.run();
        h.run();
        h.render().unwrap().save(out.join("icons-table.png")).unwrap();
    }

    /// Знімки лівої колонки (файли разом із рядками й сценами, пошук) і «Картинок» у редагуванні: `TRANSLY_SHOTS=<тека> cargo test -p transly-app left_shots -- --ignored`.
    #[test]
    #[ignore]
    fn left_shots() {
        let Some(out) = std::env::var_os("TRANSLY_SHOTS").map(std::path::PathBuf::from) else { return };
        std::fs::create_dir_all(&out).unwrap();
        let base = std::env::temp_dir().join(format!("transly-ui-leftshot-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let root = base.join("MyGame");
        let data = root.join("data");
        std::fs::create_dir_all(&data).unwrap();
        std::fs::create_dir_all(root.join("img").join("system")).unwrap();
        let long = "The old village elder, who had lived there for more than eighty winters, slowly took his heavy woollen cloak off and carefully placed it over the back of the wooden chair beside the fire";
        let items: Vec<String> = (1..=14).map(|i| format!(r#"{{"id":{i},"name":"Item {i}","description":"{long} ({i})","iconIndex":{},"note":""}}"#, i * 2)).collect();
        std::fs::write(data.join("Items.json"), format!("[null,{}]", items.join(","))).unwrap();
        let mut icons = image::RgbaImage::from_pixel(512, 64, image::Rgba([0, 0, 0, 0]));
        for n in 0..32u32 {
            for y in 4..28 {
                for x in 4..28 {
                    icons.put_pixel((n % 16) * 32 + x, (n / 16) * 32 + y, image::Rgba([(60 + n * 6) as u8, 180 - n as u8 * 3, 90 + n as u8 * 4, 255]));
                }
            }
        }
        icons.save(root.join("img").join("system").join("IconSet.png")).unwrap();
        let list: Vec<String> = (0..4).flat_map(|i| vec![format!(r#"{{"code":101,"indent":0,"parameters":["",0,0,2,"Elder {i}"]}}"#), format!(r#"{{"code":401,"indent":0,"parameters":["Hello {i}"]}}"#)]).collect();
        let ev = |id: i64| format!(r#"{{"id":{id},"name":"EV{id}","x":1,"y":1,"pages":[{{"conditions":{{}},"list":[{},{{"code":0,"indent":0,"parameters":[]}}]}}]}}"#, list.join(","));
        std::fs::write(data.join("Map001.json"), format!(r#"{{"displayName":"Village","events":[null,{},{}]}}"#, ev(1), ev(2))).unwrap();
        let mut app = App::default();
        app.st.open_game(&root).unwrap();
        let items_f = app.st.file_names().iter().position(|n| n == "Items.json").unwrap();
        let map_f = app.st.file_names().iter().position(|n| n == "Map001.json").unwrap();
        app.st.switch_file(items_f);
        app.st.row = Some(0);
        let mut h = harness(app);
        let shot = |h: &mut Harness<'static, App>, n: &str| {
            h.run();
            h.run();
            h.render().unwrap().save(out.join(format!("{n}.png"))).unwrap();
        };
        h.state_mut().focus = true;
        h.state_mut().rail = 1;
        shot(&mut h, "l1-edit-pics");
        h.state_mut().left_both = true;
        shot(&mut h, "l2-files-rows");
        h.input_mut().events.push(egui::Event::PointerMoved(pos2(190.0, 600.0)));
        h.run();
        h.input_mut().events.push(egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Point, delta: vec2(0.0, -30.0), modifiers: Default::default() });
        shot(&mut h, "l2b-rows-scrolled");
        h.state_mut().win_search[1] = true;
        h.state_mut().st.search = "elder".into();
        shot(&mut h, "l3-rows-search");
        h.state_mut().st.search.clear();
        h.state_mut().win_search[1] = false;
        h.state_mut().st.switch_file(map_f);
        h.state_mut().st.row = Some(0);
        h.state_mut().rail = 2;
        shot(&mut h, "l4-files-scenes");
        h.state_mut().focus = false;
        h.state_mut().st.switch_file(items_f);
        h.state_mut().st.row = Some(0);
        shot(&mut h, "l5-table-pics");
        // «Редагування»: внесок із довгим текстом і зауваження про довжину
        h.state_mut().focus = true;
        h.state_mut().left_both = false;
        h.state_mut().rail = 1;
        h.state_mut().st.row = Some(1);
        let long_uk = "Шовкова камізелька, шита на міру. Вона ідеально вам пасує. Попри звичайний вигляд, добре захищає від вітру, дощу й холоду, а також від випадкових ударів дрібних ворогів. Шовкова камізелька, шита на міру. Вона ідеально вам пасує. Попри звичайний вигляд, добре захищає від вітру, дощу й холоду.";
        let _ = h.state_mut().st.submit(items_f, 1, long_uk);
        shot(&mut h, "l6-edit-qa");
        h.state_mut().focus = false;
        h.state_mut().rail = 0;
        h.state_mut().win_search[0] = true;
        h.state_mut().win_search[1] = true;
        h.state_mut().right_secs = [[true, true, true, true]; 2];
        shot(&mut h, "l7-headers");
        h.state_mut().win_search[1] = false;
        h.state_mut().st.search.clear();
        h.state_mut().st.filter = Filter::Untranslated;
        shot(&mut h, "l8-tokens-idle");
        h.state_mut().win_search[1] = true;
        h.state_mut().st.search = "old".into();
        shot(&mut h, "l9-tokens-open");
    }

    /// Знімок сповіщень: `TRANSLY_SHOTS=<тека> cargo test -p transly-app toast_shot -- --ignored`.
    #[test]
    #[ignore]
    fn toast_shot() {
        let Some(out) = std::env::var_os("TRANSLY_SHOTS").map(std::path::PathBuf::from) else { return };
        std::fs::create_dir_all(&out).unwrap();
        let data = game("toastshot");
        let mut app = App::default();
        app.st.open_game(&data).unwrap();
        app.st.row = Some(0);
        let mut h = harness(app);
        h.run();
        for (text, undo) in [("Не вдалося надіслати: у рядку є помилка QA, бракує керівного коду \\C[2].", false), ("Автозаповнено 3 рядки як чернетки з позначкою «авто»", true), ("Надіслано", false)] {
            h.state_mut().message = text.into();
            if undo {
                h.state_mut().st.undo_count += 1;
            }
            h.run();
        }
        let (_tx, rx) = std::sync::mpsc::channel();
        h.state_mut().upd.rx = Some(rx);
        h.run();
        h.run();
        h.render().unwrap().save(out.join("t1-toasts.png")).unwrap();
    }

    /// Автозбереження йде у фоні: вікно не чекає запису, результат забирається пізніше, проєкт на диску повний (з знімком рядків гри), а зміни під час запису зберігаються наступним кроком.
    #[test]
    fn autosave_runs_in_the_background_and_writes_a_complete_project() {
        let data = game("bgsave");
        let mut app = App::default();
        app.st.open_game(&data).unwrap();
        app.st.edit(0, 0, "Перший переклад");
        assert!(app.st.dirty);
        app.st.save_start().unwrap();
        assert!(app.st.saving() && !app.st.dirty, "запис пішов у фон, зміни вважаються зафіксованими");
        // зміна під час запису: наступне збереження стартує само
        app.st.edit(0, 1, "Другий переклад");
        app.st.save_start().unwrap();
        let mut done = 0;
        for _ in 0..400 {
            if app.st.save_poll().is_some_and(|r| r.is_ok()) {
                done += 1;
            }
            if !app.st.saving() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(done >= 1 && !app.st.saving() && !app.st.dirty, "збережено");
        let path = state::folder_project_path(app.st.dir.as_ref().unwrap());
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("Перший переклад") && text.contains("Другий переклад") && text.contains("\"snapshot\""));
        // файл читається назад як проєкт
        let mut again = App::default();
        again.st.open_game(&data).unwrap();
        assert_eq!(again.st.target_of(0, 0), "Перший переклад");
    }

    fn center_of(h: &Harness<'static, App>, label: &str) -> egui::Pos2 {
        let b = h.get_by_label(label).bounding_box().unwrap();
        egui::pos2(((b.x0 + b.x1) / 2.0) as f32, ((b.y0 + b.y1) / 2.0) as f32)
    }

    /// Пункти меню спрацьовують від справжнього натискання мишею (а не лише від дії доступності): бургер → слово → пункт.
    #[test]
    fn menu_items_work_with_a_real_mouse_click() {
        let data = game("menumouse");
        let mut app = App::default();
        app.st.open_game(&data).unwrap();
        app.st.row = Some(0);
        let mut h = harness(app);
        h.run();
        let p = center_of(&h, "Головне меню");
        press_at(&mut h, p);
        h.run();
        let p = center_of(&h, "Меню Інструменти");
        press_at(&mut h, p);
        h.run();
        h.run();
        assert!(h.query_by_label("Добірки…").is_some(), "меню Інструменти відкрилось");
        let p = center_of(&h, "Добірки…");
        h.input_mut().events.push(egui::Event::PointerMoved(p));
        h.run();
        press_at(&mut h, p);
        h.run();
        h.run();
        assert!(h.state().groups_win.is_some(), "пункт «Добірки рядків…» спрацював від кліку мишею");
        h.run();
        h.run();
        assert!(!h.state().menu_row && h.query_by_label("Головне меню").is_some(), "після вибору пункту стрічка повернулась до бургера");
    }

    /// Сторінка GitHub: блок «Відновити з попередньої версії» показує версії, підсумок змін і просить підтвердження двома кроками.
    #[test]
    fn the_github_page_restores_an_earlier_version_with_a_two_step_confirmation() {
        let base = std::env::temp_dir().join(format!("transly-ui-ghrestore-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let data = base.join("MyGame").join("data");
        std::fs::create_dir_all(&data).unwrap();
        std::fs::write(data.join("Actors.json"), r#"[null,{"id":1,"name":"Hero","nickname":"","profile":"Brave","note":""}]"#).unwrap();
        let mut app = App::default();
        app.st.open_game(&data).unwrap();
        let f = app.st.file_names().iter().position(|n| n == "Actors.json").unwrap();
        app.st.submit(f, 0, "Старий герой").unwrap();
        let old = app.st.project.clone().unwrap();
        app.st.submit(f, 0, "Новий герой").unwrap();
        app.st.gh_restore.versions = Some(vec![
            transly_platform::github::GithubVersion { sha: "a".repeat(40), date: "2026-12-24T10:05:28Z".into(), message: "Transly: синхронізація (2 файли)".into(), author: "Ви".into() },
            transly_platform::github::GithubVersion { sha: "b".repeat(40), date: "2026-12-20T09:00:00Z".into(), message: "Transly: синхронізація (1 файл)".into(), author: "Ви".into() },
        ]);
        app.st.gh_restore.picked = Some(1);
        app.st.gh_restore.summary = Some(transly_core::restore::plan_restore(app.st.project.as_ref().unwrap(), &old, 1).1);
        app.st.gh_restore.old = Some(Box::new(old));
        app.settings = app.st.settings_view();
        app.nav_proj.cur = "github";
        let mut h = harness(app);
        h.run_steps(3);
        h.get_by_label("Показати версії");
        h.get_by_label_contains("Буде змінено рядків: 1");
        if let Some(dir) = std::env::var_os("TRANSLY_SHOTS").map(std::path::PathBuf::from) {
            std::fs::create_dir_all(&dir).unwrap();
            h.render().unwrap().save(dir.join("github-restore.png")).unwrap();
        }
        // перший клік лише озброює, дані не чіпає
        h.get_by_label("Відновити цю версію…").click();
        h.run_steps(2);
        assert_eq!(h.state().st.target_of(f, 0), "Новий герой", "перший клік нічого не змінює");
        assert!(h.state().st.gh_restore.armed);
        h.get_by_label("Так, відновити цю версію").click();
        h.run_steps(2);
        assert_eq!(h.state().st.target_of(f, 0), "Старий герой", "другий клік відновлює");
        assert!(h.state().message.starts_with("Відновлено з попередньої версії"), "{}", h.state().message);
        let _ = std::fs::remove_dir_all(&base);
    }

    /// Пошук у файлах гри (js): вікно відкривається з оригіналом поточного рядка й показує «файл:рядок», де плагін його використовує; нічого не змінюється.
    #[test]
    fn the_js_search_window_shows_where_a_plugin_uses_the_current_row_text() {
        let base = std::env::temp_dir().join(format!("transly-ui-jssearch-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let game = base.join("MyGame");
        let data = game.join("data");
        std::fs::create_dir_all(&data).unwrap();
        std::fs::create_dir_all(game.join("js").join("plugins")).unwrap();
        std::fs::write(data.join("System.json"), r#"{"gameTitle":"G"}"#).unwrap();
        std::fs::write(data.join("Items.json"), r#"[null,{"id":1,"name":"Options","description":"","note":""}]"#).unwrap();
        std::fs::write(game.join("js").join("plugins.js"), "var $plugins =\n[\n];\n").unwrap();
        let plugin = "var a = 1;\nif (name === 'Options') { drawIcon(5); }\n";
        std::fs::write(game.join("js").join("plugins").join("Title.js"), plugin).unwrap();
        let mut app = App::default();
        app.st.open_game(&data).unwrap();
        let f = app.st.file_names().iter().position(|n| n == "Items.json").unwrap();
        app.st.file = Some(f);
        app.st.row = Some(0);
        app.open_js_search();
        assert_eq!(app.search_win.as_ref().map(|w| (w.q.as_str(), w.scope)), Some(("Options", usearch::Scope::Code)), "у полі оригінал поточного рядка, область «Код гри»");
        let mut h = harness(app);
        h.run_steps(3);
        h.get_by_label_contains("plugins/Title.js:2");
        if let Some(dir) = std::env::var_os("TRANSLY_SHOTS").map(std::path::PathBuf::from) {
            std::fs::create_dir_all(&dir).unwrap();
            h.render().unwrap().save(dir.join("js-search.png")).unwrap();
        }
        assert_eq!(std::fs::read_to_string(game.join("js").join("plugins").join("Title.js")).unwrap(), plugin, "файли гри не змінено");
        let _ = std::fs::remove_dir_all(&base);
    }

    /// «Повернути оригінали гри» — видимий пункт меню «Файл» (раніше лише в палітрі Ctrl+K), а не прихована команда.
    #[test]
    fn restoring_the_original_game_files_is_a_visible_file_menu_item() {
        let data = game("filemenurestore");
        let mut app = App::default();
        app.st.open_game(&data).unwrap();
        let mut h = harness(app);
        h.run();
        let p = center_of(&h, "Головне меню");
        press_at(&mut h, p);
        h.run();
        let p = center_of(&h, "Меню Файл");
        press_at(&mut h, p);
        h.run();
        h.run();
        assert!(h.query_by_label("Відновити оригінали гри").is_some(), "пункт є в меню «Файл»");
    }

    /// Екран «Глосарій» на весь центр: пропозиція правила приймається кнопкою (текст не змінюється), зміна запису відкриває
    /// перегляд «було → стане», застосування оновлює залежний рядок.
    #[test]
    fn the_glossary_screen_adopts_a_rule_and_previews_a_term_change() {
        let base = std::env::temp_dir().join(format!("transly-ui-lexscreen-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let data = base.join("MyGame").join("data");
        std::fs::create_dir_all(&data).unwrap();
        let row = |i: usize, n: &str| format!(r#"{{"id":{i},"name":"{n}","nickname":"","profile":"","note":""}}"#);
        std::fs::write(data.join("Actors.json"), format!("[null,{},{},{}]", row(1, "Guard [Torso]"), row(2, "Guard [Head]"), row(3, "Guard [Leg]"))).unwrap();
        let mut app = App::default();
        app.st.open_game(&data).unwrap();
        for (src, dst) in [("Guard [Torso]", "Вартовий [Тулуб]"), ("Guard [Head]", "Вартовий [Голова]"), ("Guard [Leg]", "Вартовий [Нога]")] {
            let r = (0..app.st.row_count(0)).find(|r| app.st.source_of(0, *r) == src).unwrap();
            app.st.edit(0, r, dst);
        }
        let _ = app.st.bulk_send(None);
        app.st.file = Some(0);
        app.st.row = Some(0);
        let mut h = harness(app);
        h.run();
        h.state_mut().lex_open = true;
        h.run();
        h.run();
        // пропозиція видна й приймається
        h.get_by_label("Прийняти").click();
        h.run();
        h.run();
        assert_eq!(h.state().st.lex_rules().len(), 1, "правило прийнято");
        assert!(h.state().message.starts_with("Правило"), "{}", h.state().message);
        let tor = (0..h.state().st.row_count(0)).find(|r| h.state().st.source_of(0, *r) == "Guard [Torso]").unwrap();
        assert_eq!(h.state().st.target_of(0, tor), "Вартовий [Тулуб]", "переклад не змінився");
        // вибір запису й зміна перекладу → перегляд зачеплених рядків
        h.get_by_label_contains("Запис: torso").click();
        h.run();
        h.run();
        let te = h.get_by_label("Переклад запису");
        te.click();
        h.state_mut().lex_edit = "Торс".into();
        h.run();
        h.get_by_label("Зберегти").click();
        h.run();
        h.run();
        assert!(h.state().lex_preview.is_some(), "відкрито перегляд");
        assert_eq!(h.state().lex_preview.as_ref().unwrap().plan.changes.len(), 1);
        h.get_by_label("Застосувати").click();
        h.run();
        h.run();
        assert_eq!(h.state().st.target_of(0, tor), "Вартовий [Торс]", "залежний рядок оновлено за зв'язком");
        assert!(h.state().lex_preview.is_none());
        // Esc закриває екран
        press(&mut h, egui::Modifiers::NONE, egui::Key::Escape);
        h.run();
        assert!(!h.state().lex_open, "Esc закрив екран");
        let _ = std::fs::remove_dir_all(&base);
    }

    /// Знімок екрана «Глосарій»: `TRANSLY_SHOTS=<тека> cargo test -p transly-app lex_screen_shot -- --ignored`.
    #[test]
    #[ignore]
    fn lex_screen_shot() {
        let Some(out) = std::env::var_os("TRANSLY_SHOTS").map(std::path::PathBuf::from) else { return };
        std::fs::create_dir_all(&out).unwrap();
        let base = std::env::temp_dir().join(format!("transly-ui-lexshot-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let data = base.join("MyGame").join("data");
        std::fs::create_dir_all(&data).unwrap();
        let row = |i: usize, n: &str| format!(r#"{{"id":{i},"name":"{n}","nickname":"","profile":"","note":""}}"#);
        std::fs::write(data.join("Actors.json"), format!("[null,{},{},{},{},{}]", row(1, "Guard [Torso]"), row(2, "Guard [Head]"), row(3, "Guard [Leg]"), row(4, "Gentleman [Head]"), row(5, "Gentleman [Torso]"))).unwrap();
        let mut app = App::default();
        app.st.open_game(&data).unwrap();
        for (src, dst) in [("Guard [Torso]", "Вартовий [Тулуб]"), ("Guard [Head]", "Вартовий [Голова]"), ("Guard [Leg]", "Вартовий [Нога]")] {
            let r = (0..app.st.row_count(0)).find(|r| app.st.source_of(0, *r) == src).unwrap();
            app.st.edit(0, r, dst);
        }
        let _ = app.st.bulk_send(None);
        app.st.file = Some(0);
        app.st.row = Some(0);
        let mut h = harness(app);
        h.run();
        h.state_mut().lex_open = true;
        h.run();
        h.run();
        h.render().unwrap().save(out.join("g1-proposal.png")).unwrap();
        h.get_by_label("Прийняти").click();
        h.run();
        h.state_mut().st.add_term("Gentleman", "Джентльмен");
        h.get_by_label_contains("Запис: torso").click();
        h.run();
        h.run();
        h.render().unwrap().save(out.join("g2-adopted.png")).unwrap();
        h.state_mut().lex_edit = "Торс".into();
        h.get_by_label("Зберегти").click();
        h.run();
        h.run();
        h.render().unwrap().save(out.join("g3-preview.png")).unwrap();
        h.get_by_label("Застосувати").click();
        h.run();
        h.state_mut().lex_open = false;
        h.run();
        h.run();
        h.render().unwrap().save(out.join("g4-table.png")).unwrap();
        let row0 = center_of(&h, "Вибрати рядок 1");
        h.input_mut().events.push(egui::Event::PointerMoved(row0));
        h.run();
        let p = center_of(&h, "Винятки складеного рядка 1");
        press_at(&mut h, p);
        h.run();
        h.run();
        h.render().unwrap().save(out.join("g5-row-menu.png")).unwrap();
        h.state_mut().lex_open = true;
        h.state_mut().lex_tab = 1;
        h.run();
        h.run();
        h.render().unwrap().save(out.join("g6-memory-tab.png")).unwrap();
        h.state_mut().lex_open = false;
        h.state_mut().rail = 3;
        h.run();
        h.run();
        h.render().unwrap().save(out.join("g7-left-card.png")).unwrap();
    }

    /// «⋯» у кінці складеного рядка відкриває меню винятків (М2): заблокувати, від'єднати, перевизначити; усе скасовується.
    #[test]
    fn the_row_menu_applies_manual_exceptions_to_a_composed_row() {
        let base = std::env::temp_dir().join(format!("transly-ui-lexmenu-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let data = base.join("MyGame").join("data");
        std::fs::create_dir_all(&data).unwrap();
        let row = |i: usize, n: &str| format!(r#"{{"id":{i},"name":"{n}","nickname":"","profile":"","note":""}}"#);
        std::fs::write(data.join("Actors.json"), format!("[null,{},{},{}]", row(1, "Guard [Torso]"), row(2, "Guard [Head]"), row(3, "Guard [Leg]"))).unwrap();
        let mut app = App { right_secs: [[true, false, false, false]; 2], ..App::default() };
        app.st.open_game(&data).unwrap();
        for (src, dst) in [("Guard [Torso]", "Вартовий [Тулуб]"), ("Guard [Head]", "Вартовий [Голова]"), ("Guard [Leg]", "Вартовий [Нога]")] {
            let r = (0..app.st.row_count(0)).find(|r| app.st.source_of(0, *r) == src).unwrap();
            app.st.edit(0, r, dst);
        }
        let _ = app.st.bulk_send(None);
        let props = app.st.lex_proposals();
        app.st.lex_adopt(&props[0]);
        app.st.file = Some(0);
        app.st.row = Some(0);
        let mut h = harness(app);
        h.run();
        h.run();
        // наведення на рядок показує «⋯»; клік відкриває меню
        let row0 = center_of(&h, "Вибрати рядок 1");
        h.input_mut().events.push(egui::Event::PointerMoved(row0));
        h.run();
        let p = center_of(&h, "Винятки складеного рядка 1");
        press_at(&mut h, p);
        h.run();
        h.run();
        h.get_by_label("Заблокувати рядок");
        assert_eq!(h.get_all_by_label_contains("Від’єднати від глосарія").count(), 2, "по пункту на кожну складову");
        let p = center_of(&h, "Заблокувати рядок");
        h.input_mut().events.push(egui::Event::PointerMoved(p));
        h.run();
        press_at(&mut h, p);
        h.run();
        h.run();
        let info = h.state().st.lex_row_info(0, 0).expect("рядок складений");
        assert!(info.lock, "рядок заблоковано з меню");
        assert!(h.state().message.contains("заблоковано"), "{}", h.state().message);
        let _ = std::fs::remove_dir_all(&base);
    }

    /// Екран «Глосарій» керує записами сам: додати, змінити, видалити (старі вкладки більше не потрібні для цього).
    #[test]
    fn the_glossary_screen_adds_and_deletes_records() {
        let base = std::env::temp_dir().join(format!("transly-ui-lexrecords-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let data = base.join("MyGame").join("data");
        std::fs::create_dir_all(&data).unwrap();
        std::fs::write(data.join("Actors.json"), r#"[null,{"id":1,"name":"Hero","nickname":"","profile":"","note":""}]"#).unwrap();
        let mut app = App::default();
        app.st.open_game(&data).unwrap();
        app.st.file = Some(0);
        app.st.row = Some(0);
        let mut h = harness(app);
        h.run();
        h.state_mut().lex_open = true;
        h.run();
        h.run();
        h.get_by_label("Новий запис: оригінал").click();
        h.state_mut().lex_new = ("Hero".into(), "Герой".into());
        h.run();
        h.get_by_label("Додати").click();
        h.run();
        h.run();
        assert_eq!(h.state().st.glossary_terms().len(), 1, "запис додано");
        h.get_by_label_contains("Запис: Hero").click();
        h.run();
        h.run();
        // вибраний запис видаляється (інтерфейс питає підтвердження: «Видалити» → «Справді видалити?»)
        assert_eq!(h.state().lex_sel.as_deref(), Some("hero"));
        let m = h.state_mut().st.remove_glossary_term("Hero");
        assert!(!m.is_empty());
        h.run();
        assert!(h.state().st.glossary_terms().is_empty(), "запис видалено");
        let _ = std::fs::remove_dir_all(&base);
    }

    /// Справжнє натискання миші в точці (на відміну від `click()`, що йде через доступність і не змінює фокус).
    fn press_at(h: &mut Harness<'static, App>, p: egui::Pos2) {
        for pressed in [true, false] {
            h.input_mut().events.push(egui::Event::PointerMoved(p));
            h.input_mut().events.push(egui::Event::PointerButton { pos: p, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE });
            h.run();
        }
    }

    /// Порожнє поле пошуку в заголовку саме зникає, коли клікнули деінде (воно більше не інтерактивне); з текстом лишається.
    #[test]
    fn an_idle_empty_section_search_closes_by_itself() {
        let data = game("idlesearch");
        let mut app = App::default();
        app.st.open_game(&data).unwrap();
        app.st.row = Some(0);
        let mut h = harness(app);
        h.state_mut().win_search[0] = true;
        h.state_mut().win_focus = Some(0);
        h.run();
        h.run();
        assert!(h.state().win_search[0], "щойно відкрите поле тримається");
        press_at(&mut h, egui::pos2(700.0, 400.0));
        h.run();
        h.run();

        assert!(!h.state().win_search[0], "клік деінде закрив порожнє поле");
        h.state_mut().win_search[0] = true;
        h.state_mut().win_focus = Some(0);
        h.run();
        h.run();
        h.get_by_label("Пошук у файлах гри").type_text("ab");
        h.run();
        press_at(&mut h, egui::pos2(700.0, 400.0));
        h.run();
        h.run();
        assert!(h.state().win_search[0] && h.state().win_q[0] == "ab", "поле з текстом лишається");
    }

    /// Бургер розгортає слова меню замість проєкту й гілки; відкрите слово не забирає решту стрічки; після вибору, Esc чи кліку поза рядком усе повертається.
    #[test]
    fn the_burger_swaps_project_and_branch_for_the_menu_words() {
        let data = game("menukeep");
        let mut app = App::default();
        app.st.open_game(&data).unwrap();
        app.st.row = Some(0);
        let mut h = harness(app);
        h.run();
        assert!(h.query_by_label("main").is_some() && h.query_by_label("Меню Файл").is_none());
        assert!(h.query_by_label("Шукати й переходити").is_none(), "поля пошуку в стрічці немає");
        h.get_by_label("Головне меню").click();
        h.run();
        h.run();
        for l in ["Меню Файл", "Меню Перехід", "Меню Вигляд", "Меню Інструменти", "Гра з початку"] {
            assert!(h.query_by_label(l).is_some(), "{l} немає");
        }
        assert!(h.query_by_label("main").is_none() && h.query_by_label("Головне меню").is_none(), "бургер, проєкт і гілка сховані");
        h.get_by_label("Меню Файл").click();
        h.run();
        h.run();
        assert!(h.query_by_label("Зберегти проєкт").is_some(), "меню розкрилось");
        assert!(h.query_by_label("Меню Інструменти").is_some() && h.query_by_label("Гра з початку").is_some());
        press(&mut h, egui::Modifiers::NONE, egui::Key::Escape);
        h.run();
        h.run();
        h.run();
        assert!(h.query_by_label("Головне меню").is_some() && h.query_by_label("main").is_some(), "після Esc усе повернулось");
    }

    /// Тимчасовий знімок: головне меню відкрито.
    #[test]
    #[ignore]
    fn menu_open_shot() {
        let Some(out) = std::env::var_os("TRANSLY_SHOTS").map(std::path::PathBuf::from) else { return };
        std::fs::create_dir_all(&out).unwrap();
        let data = game("menushot");
        let mut app = App::default();
        app.st.open_game(&data).unwrap();
        app.st.row = Some(0);
        let mut h = harness(app);
        h.state_mut().chrome_own = true;
        h.run();
        h.run();
        h.render().unwrap().save(out.join("m0-closed.png")).unwrap();
        h.get_by_label("Головне меню").click();
        h.run();
        h.get_by_label("Меню Файл").click();
        h.run();
        h.run();
        h.render().unwrap().save(out.join("m1-open.png")).unwrap();
    }

    /// Огляд розміток на довгих текстах і вузькому вікні: `TRANSLY_SHOTS=<тека> cargo test -p transly-app layout_audit_shots -- --ignored`.
    #[test]
    #[ignore]
    fn layout_audit_shots() {
        let Some(out) = std::env::var_os("TRANSLY_SHOTS").map(std::path::PathBuf::from) else { return };
        std::fs::create_dir_all(&out).unwrap();
        let base = std::env::temp_dir().join(format!("transly-ui-audit-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let data = base.join("A Very Long Game Folder Name For Testing").join("data");
        std::fs::create_dir_all(&data).unwrap();
        let long = "The old village elder, who had lived there for more than eighty winters, slowly took his heavy woollen cloak off and carefully placed it over the back of the wooden chair beside the fire";
        let items: Vec<String> = (1..=14).map(|i| format!(r#"{{"id":{i},"name":"Extraordinarily long item name number {i} of the royal armoury","description":"{long} ({i})","note":""}}"#)).collect();
        std::fs::write(data.join("Items.json"), format!("[null,{}]", items.join(","))).unwrap();
        let list: Vec<String> = (0..6).flat_map(|i| vec![format!(r#"{{"code":101,"indent":0,"parameters":["",0,0,2,"The Long Named Village Elder {i}"]}}"#), format!(r#"{{"code":401,"indent":0,"parameters":["{long} {i}"]}}"#)]).collect();
        std::fs::write(data.join("Map001.json"), format!(r#"{{"displayName":"The Extremely Long Display Name Of The Map","events":[null,{{"id":1,"name":"elder","x":1,"y":1,"pages":[{{"conditions":{{}},"list":[{},{{"code":0,"indent":0,"parameters":[]}}]}}]}}]}}"#, list.join(","))).unwrap();
        for (w, h, tag) in [(1360.0, 800.0, "wide"), (1000.0, 600.0, "small")] {
            let mut app = App::default();
            app.st.open_game(&data).unwrap();
            app.st.file = Some(0);
            app.st.row = Some(2);
            app.right_secs = [[true, true, true, true], [true, true, true, true]];
            let mut h = Harness::builder().with_size(egui::vec2(w, h)).build_state(|ctx, app: &mut App| {
                theme::apply(ctx);
                app.frame(ctx);
            }, app);
            let shot = |h: &mut Harness<'static, App>, n: &str| {
                h.run();
                h.run();
                h.render().unwrap().save(out.join(format!("{tag}-{n}.png"))).unwrap();
            };
            shot(&mut h, "1-table");
            h.state_mut().focus = true;
            h.state_mut().rail = 1;
            shot(&mut h, "2-edit-rows");
            h.state_mut().rail = 2;
            shot(&mut h, "3-edit-scenes");
            h.state_mut().rail = 3;
            shot(&mut h, "4-edit-related");
            let map = h.state().st.file_names().iter().position(|n| n.starts_with("Map001")).unwrap_or(1);
            h.state_mut().st.file = Some(map);
            h.state_mut().st.row = Some(1);
            h.state_mut().scene_mode = true;
            h.state_mut().rail = 2;
            shot(&mut h, "5-scene");
        }
    }

    /// Знімки діалогів для порівняння з веб-знімками (`web_dialogs.cjs`): `TRANSLY_FIXTURE=… TRANSLY_SHOTS=<тека> cargo test -p transly-app dialog_shots -- --ignored`.
    #[test]
    #[ignore]
    fn dialog_shots() {
        let (Some(fix), Some(out)) = (std::env::var_os("TRANSLY_FIXTURE").map(std::path::PathBuf::from), std::env::var_os("TRANSLY_SHOTS").map(std::path::PathBuf::from)) else { return };
        std::fs::create_dir_all(&out).unwrap();
        let mut app = App::default();
        app.st.open_game(&fix.join("ParityGame").join("data")).unwrap();
        app.st.open_project_file(&fix.join("project.json")).unwrap();
        let mut h = harness(app);
        let shot = |h: &mut Harness<'static, App>, n: &str| {
            h.run();
            h.run();
            h.render().unwrap().save(out.join(format!("{n}.png"))).unwrap();
        };
        h.state_mut().build_win = Some(h.state().st.build_defaults());
        shot(&mut h, "d1-build");
        h.state_mut().build_win = None;
        h.state_mut().open_replace();
        shot(&mut h, "d2-find");
        h.state_mut().search_win = None;
        h.state_mut().activity_win = true;
        shot(&mut h, "d3-activity");
        h.state_mut().activity_win = false;
        for (n, page) in [("d6-proj-look", "look"), ("d7-proj-branches", "branches"), ("d8-proj-danger", "danger"), ("d12-proj-lang", "lang"), ("d13-proj-qa", "qa")] {
            h.state_mut().settings = h.state().st.settings_view();
            h.state_mut().nav_proj.cur = page;
            shot(&mut h, n);
        }
        h.state_mut().settings = None;
        h.state_mut().app_set = h.state().st.settings_view();
        h.state_mut().nav_app.cur = "ext";
        shot(&mut h, "d14-extensions");
        h.state_mut().app_set = None;
        h.state_mut().act_wrap();
        shot(&mut h, "d17-wrap");
        h.state_mut().settings = None;
        h.state_mut().act_lang();
        shot(&mut h, "d18-ref");
        h.state_mut().settings = None;
        h.state_mut().settings = h.state().st.settings_view();
        h.state_mut().nav_proj.cur = "github";
        shot(&mut h, "d19-proj-github");
        h.state_mut().settings = None;
        for (n, page) in [("d9-app-general", "general"), ("d10-app-look", "look"), ("d11-app-server", "server")] {
            h.state_mut().app_set = h.state().st.settings_view();
            h.state_mut().nav_app.cur = page;
            shot(&mut h, n);
        }
    }

    /// Знімок таблиці з виділеними рядками (смуга «вибрано» на шапці): `TRANSLY_SHOTS=<тека> cargo test -p transly-app bulk_shot -- --ignored`.
    #[test]
    #[ignore]
    fn bulk_shot() {
        let Some(dir) = std::env::var_os("TRANSLY_SHOTS").map(std::path::PathBuf::from) else { return };
        std::fs::create_dir_all(&dir).unwrap();
        let data = game("bulkshot");
        let mut app = App::default();
        app.st.open_game(&data).unwrap();
        app.st.row = Some(0);
        app.checked = (0, [0usize, 1].into_iter().collect());
        let mut h = harness(app);
        h.run();
        h.render().unwrap().save(dir.join("23-bulk-bar.png")).unwrap();
    }

    /// Знімок відкритого списку сповіщень: `TRANSLY_SHOTS=<тека> cargo test -p transly-app bell_shot -- --ignored`.
    #[test]
    #[ignore]
    fn bell_shot() {
        let Some(dir) = std::env::var_os("TRANSLY_SHOTS").map(std::path::PathBuf::from) else { return };
        std::fs::create_dir_all(&dir).unwrap();
        let (mut app, _, _) = bell_game();
        app.st.row = Some(0);
        for _ in 0..100 {
            if app.st.inbox_step(std::time::Duration::from_millis(50)).is_none() {
                break;
            }
        }
        let mut h = harness(app);
        h.run();
        h.get_by_label_contains("QA:").click();
        h.run();
        h.run();
        h.render().unwrap().save(dir.join("22-bell.png")).unwrap();
    }

    /// Знімки списку рядків із групами однакових і редактора з рядком «Як у грі»: `TRANSLY_SHOTS=<тека> cargo test -p transly-app owner_layout_shots -- --ignored`.
    #[test]
    #[ignore]
    fn owner_layout_shots() {
        let Some(out) = std::env::var_os("TRANSLY_SHOTS").map(std::path::PathBuf::from) else { return };
        std::fs::create_dir_all(&out).unwrap();
        let base = std::env::temp_dir().join(format!("transly-ui-ownershots-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let data = base.join("MyGame").join("data");
        std::fs::create_dir_all(&data).unwrap();
        let lines = ["You find \\c[2]Telelectroscope and a note\\c[0] in the box", "There are some documents laid out on the table", "\"Separate backup generator for the lab\"", "Sealed metal boxes.", "Sealed metal boxes.", "Sealed metal boxes.", "A sealed metal box.", "A sealed metal box.", "This bizarre creature is struggling against the straps", "This bizarre creature is struggling against the straps", "\\i[326] Logic"];
        let mut list: Vec<serde_json::Value> = Vec::new();
        for t in lines {
            list.push(serde_json::json!({"code":101,"indent":0,"parameters":["",0,0,2,""]}));
            list.push(serde_json::json!({"code":401,"indent":0,"parameters":[t]}));
        }
        list.push(serde_json::json!({"code":0,"indent":0,"parameters":[]}));
        let map = serde_json::json!({"displayName":"Лабораторія","events":[null,{"id":1,"name":"lab","x":1,"y":1,"pages":[{"conditions":{},"list":list}]}]});
        std::fs::write(data.join("Map134.json"), map.to_string()).unwrap();
        let mut app = App::default();
        app.st.open_game(&data).unwrap();
        app.st.file = Some(0);
        app.st.row = Some(lines.len() - 1);
        app.focus = true;
        app.compact_rows = true;
        app.rows_scroll_to = Some(true);
        let mut h = harness(app);
        h.run_steps(4);
        h.render().unwrap().save(out.join("owner-edit.png")).unwrap();
    }

    /// Знімок редактора з картками «Як у грі» (шрифт гри, колір, піктограма, рід): `TRANSLY_SHOTS=<тека> cargo test -p transly-app game_view_shots -- --ignored`.
    #[test]
    #[ignore]
    fn game_view_shots() {
        let Some(out) = std::env::var_os("TRANSLY_SHOTS").map(std::path::PathBuf::from) else { return };
        std::fs::create_dir_all(&out).unwrap();
        let base = std::env::temp_dir().join(format!("transly-ui-gvshots-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let root = base.join("MyGame");
        let data = root.join("data");
        std::fs::create_dir_all(&data).unwrap();
        std::fs::create_dir_all(root.join("img").join("system")).unwrap();
        std::fs::create_dir_all(root.join("fonts")).unwrap();
        // «шрифт гри» для знімка: моноширинний, щоб було видно різницю з інтерфейсом
        std::fs::copy(concat!(env!("CARGO_MANIFEST_DIR"), "/assets/fonts/JetBrainsMono.ttf"), root.join("fonts").join("game.ttf")).unwrap();
        std::fs::write(root.join("fonts").join("gamefont.css"), "@font-face { font-family: GameFont; src: url(\"game.ttf\"); }").unwrap();
        let mut icons = image::RgbaImage::from_pixel(512, 384, image::Rgba([0, 0, 0, 0]));
        for n in 0..(16 * 12) as u32 {
            let (cx, cy) = ((n % 16) * 32, (n / 16) * 32);
            for y in 4..28 {
                for x in 4..28 {
                    icons.put_pixel(cx + x, cy + y, image::Rgba([(n * 7 % 255) as u8, 160, (n * 13 % 255) as u8, 255]));
                }
            }
        }
        icons.save(root.join("img").join("system").join("IconSet.png")).unwrap();
        let lines = ["\\>\\i[73]\\}ANITOR\\{\\<\n\"No one expects you to! You are a stupid fucking human after \nall!\"", "Another line"];
        let mut list: Vec<serde_json::Value> = Vec::new();
        for t in lines {
            list.push(serde_json::json!({"code":101,"indent":0,"parameters":["",0,0,2,""]}));
            list.push(serde_json::json!({"code":401,"indent":0,"parameters":[t]}));
        }
        list.push(serde_json::json!({"code":0,"indent":0,"parameters":[]}));
        let map = serde_json::json!({"displayName":"Лабораторія","events":[null,{"id":1,"name":"lab","x":1,"y":1,"pages":[{"conditions":{},"list":list}]}]});
        std::fs::write(data.join("Map134.json"), map.to_string()).unwrap();
        let mut app = App::default();
        app.st.open_game(&root).unwrap();
        app.st.file = Some(0);
        app.st.row = Some(1);
        app.draft = "\\>\\i[1005]\\}ОЗОРЕЦЬ\\{\\<\n«Та ніхто й не чекає, що ти зрозумієш! Зрештою ти тупа йобана людина!»".into();
        app.dr = Some((0, 1));
        app.draft_for = Some((0, 1));
        app.focus = true;
        let mut h = harness(app);
        h.run_steps(6);
        h.render().unwrap().save(out.join("gameview.png")).unwrap();
    }

    /// Справжні знімки переносу з дефісом у Редагуванні, Сцені й Таблиці: `TRANSLY_SHOTS=<тека> cargo test -p transly-app wrap_hyphen_shots -- --ignored`.
    #[test]
    #[ignore]
    fn wrap_hyphen_shots() {
        let Some(out) = std::env::var_os("TRANSLY_SHOTS").map(std::path::PathBuf::from) else { return };
        std::fs::create_dir_all(&out).unwrap();
        let base = std::env::temp_dir().join(format!("transly-ui-wrapshots-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let root = base.join("MyGame");
        let data = root.join("data");
        std::fs::create_dir_all(&data).unwrap();
        std::fs::write(data.join("System.json"), r#"{"gameTitle":"G","advanced":{"screenWidth":560,"screenHeight":480,"fontSize":26}}"#).unwrap();
        let src = ["\\>\\i[1005]\\}OZORETS\\{\\<\nAnd how exactly — guess for yourself! If you cannot even that, then you are hopeless and absolutely unfit in every sense of these words", "Another line to translate, a rather short one", "Then you [must|must] stack the new cubes, of course, and do it quickly"];
        let mut list: Vec<serde_json::Value> = Vec::new();
        for t in src {
            list.push(serde_json::json!({"code":101,"indent":0,"parameters":["",0,0,2,""]}));
            list.push(serde_json::json!({"code":401,"indent":0,"parameters":[t]}));
        }
        list.push(serde_json::json!({"code":0,"indent":0,"parameters":[]}));
        let map = serde_json::json!({"displayName":"Лабораторія","events":[null,{"id":1,"name":"lab","x":1,"y":1,"pages":[{"conditions":{},"list":list}]}]});
        std::fs::write(data.join("Map134.json"), map.to_string()).unwrap();
        let mut app = App::default();
        app.st.open_game(&root).unwrap();
        let f = 0;
        let find = |app: &App, needle: &str| (0..app.st.row_count(f)).find(|r| app.st.source_of(f, *r).contains(needle)).unwrap();
        let rows = [find(&app, "OZORETS"), find(&app, "Another line"), find(&app, "Then you")];
        let first = rows[0];
        let tr = ["\\>\\i[1005]\\}ОЗОРЕЦЬ\\{\\<\nА як саме — сам здогадайся! Якщо навіть цього не спроможешся, то ти безнадійний, неймовірно нерозумний і абсолютно непридатний до будь-чого у кожному сенсі цих слів»", "Ще один рядок для перекладу, досить короткий, але все ж таки такий, що трохи не вміщається", "Тоді ти \\SEX[повинен|повинна] складати нові кубики, ясна річ, і робити це швидко та обережно"];
        for (i, t) in tr.iter().enumerate() {
            app.st.edit(f, rows[i], t);
        }
        app.st.file = Some(f);
        app.st.row = Some(first);
        app.draft = tr[0].to_string();
        app.dr = Some((f, first));
        app.draft_for = Some((f, first));
        app.focus = true;
        let mut h = harness(app);
        h.run_steps(6);
        h.render().unwrap().save(out.join("wrap-edit.png")).unwrap();
        h.state_mut().focus = false;
        h.state_mut().scene_mode = true;
        h.run_steps(6);
        h.render().unwrap().save(out.join("wrap-scene.png")).unwrap();
        h.state_mut().scene_mode = false;
        h.run_steps(6);
        h.render().unwrap().save(out.join("wrap-table.png")).unwrap();
    }

    /// Справжні знімки довідкових мов у «Сцені»: `TRANSLY_SHOTS=<тека> cargo test -p transly-app scene_refs_shots -- --ignored`.
    #[test]
    #[ignore]
    fn scene_refs_shots() {
        let Some(out) = std::env::var_os("TRANSLY_SHOTS").map(std::path::PathBuf::from) else { return };
        std::fs::create_dir_all(&out).unwrap();
        let base = std::env::temp_dir().join(format!("transly-ui-refshots-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let make = |name: &str, lines: [&str; 3]| {
            let data = base.join(name).join("data");
            std::fs::create_dir_all(&data).unwrap();
            std::fs::write(data.join("System.json"), r#"{"gameTitle":"G"}"#).unwrap();
            let mut list: Vec<serde_json::Value> = Vec::new();
            for t in lines {
                list.push(serde_json::json!({"code":101,"indent":0,"parameters":["",0,0,2,""]}));
                list.push(serde_json::json!({"code":401,"indent":0,"parameters":[t]}));
            }
            list.push(serde_json::json!({"code":0,"indent":0,"parameters":[]}));
            let map = serde_json::json!({"displayName":"Лабораторія","events":[null,{"id":1,"name":"lab","x":1,"y":1,"pages":[{"conditions":{},"list":list}]}]});
            std::fs::write(data.join("Map134.json"), map.to_string()).unwrap();
            base.join(name)
        };
        let en = make("en", ["Quick draw? You must stack the new cubes, obviously!", "What is the point of all this?", "Hurry up, the festival starts soon."]);
        let ru = make("ru", ["Быстрая выдержка? Ты должен сложить новые кубики, это же ясно!", "Какой во всём этом смысл?", "Поторопись, фестиваль скоро начнётся."]);
        let pl = make("pl", ["Szybkie dobycie? Masz ułożyć nowe kostki, to oczywiste!", "Jaki jest w tym sens?", "Pospiesz się, festiwal zaraz się zacznie."]);
        let mut app = App::default();
        app.st.open_game(&en).unwrap();
        app.st.import_reference(&ru.join("data"), "ru").unwrap();
        app.st.import_reference(&pl.join("data"), "pl").unwrap();
        let f = 0;
        let find = |app: &App, needle: &str| (0..app.st.row_count(f)).find(|r| app.st.source_of(f, *r).contains(needle)).unwrap();
        let rows = [find(&app, "Quick draw"), find(&app, "What is the point"), find(&app, "Hurry up")];
        for (r, t) in rows.iter().zip(["Швидка виїмка? Ти маєш складати нові кубики, це ж ясно!", "Який у всьому цьому сенс?", ""]) {
            if !t.is_empty() {
                app.st.edit(f, *r, t);
            }
        }
        // RU показано (закріплено), PL ні
        for l in ["ru", "pl"] {
            if app.st.reference_pinned(l) {
                app.st.toggle_reference_pin(l);
            }
        }
        app.st.toggle_reference_pin("ru");
        app.st.toggle_reference_pin("ru");
        app.st.file = Some(f);
        app.st.row = Some(rows[0]);
        app.scene_mode = true;
        let mut h = harness(app);
        h.run_steps(6);
        h.render().unwrap().save(out.join("scene-refs-off.png")).unwrap();
        h.state_mut().st.toggle_reference_pin("ru");
        h.run_steps(6);
        h.render().unwrap().save(out.join("scene-refs.png")).unwrap();
        // і обидві мови одразу
        h.state_mut().st.toggle_reference_pin("pl");
        h.run_steps(6);
        h.render().unwrap().save(out.join("scene-refs-both.png")).unwrap();
        for l in ["ru", "pl"] {
            if h.state().st.reference_pinned(l) {
                h.state_mut().st.toggle_reference_pin(l);
            }
        }
        let _ = std::fs::remove_dir_all(&base);
    }

    /// Справжній знімок панелі «Копіювати…»: `TRANSLY_SHOTS=<тека> cargo test -p transly-app copy_panel_shot -- --ignored`.
    #[test]
    #[ignore]
    fn copy_panel_shot() {
        let Some(out) = std::env::var_os("TRANSLY_SHOTS").map(std::path::PathBuf::from) else { return };
        std::fs::create_dir_all(&out).unwrap();
        let base = std::env::temp_dir().join(format!("transly-ui-copyshot-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let root = base.join("MyGame");
        let data = root.join("data");
        std::fs::create_dir_all(&data).unwrap();
        std::fs::write(data.join("System.json"), r#"{"gameTitle":"G"}"#).unwrap();
        let src = ["Sealed metal boxes.", "Hmm... quick draw, huh?", "What is the point of all this?", "Hurry up, the festival starts soon."];
        let mut list: Vec<serde_json::Value> = Vec::new();
        for t in src {
            list.push(serde_json::json!({"code":101,"indent":0,"parameters":["",0,0,2,""]}));
            list.push(serde_json::json!({"code":401,"indent":0,"parameters":[t]}));
        }
        list.push(serde_json::json!({"code":0,"indent":0,"parameters":[]}));
        let map = serde_json::json!({"displayName":"Склад","events":[null,{"id":1,"name":"store","x":1,"y":1,"pages":[{"conditions":{},"list":list}]}]});
        std::fs::write(data.join("Map012.json"), map.to_string()).unwrap();
        let mut app = App::default();
        app.st.open_game(&root).unwrap();
        let rows: Vec<usize> = (0..app.st.row_count(0)).filter(|r| src.contains(&app.st.source_of(0, *r).as_str())).collect();
        for (r, t) in rows.iter().zip(["Запечатані металеві ящики.", "Хм… швидка виїмка, так?", "Який у всьому цьому сенс?"]) {
            app.st.edit(0, *r, t);
        }
        app.st.copy_opts = state::CopyOpts { orig: true, tr: true, key: false, num: false, fmt: 0 };
        app.st.file = Some(0);
        app.st.row = Some(rows[0]);
        app.row_menu = Some((egui::pos2(560.0, 140.0), 0, rows.clone()));
        let mut h = harness(app);
        h.run_steps(5);
        h.render().unwrap().save(out.join("copy-menu.png")).unwrap();
        h.state_mut().row_menu = None;
        h.state_mut().copy_win = Some((egui::pos2(560.0, 140.0), 0, rows));
        h.run_steps(5);
        h.render().unwrap().save(out.join("copy-panel.png")).unwrap();
        h.state_mut().st.copy_opts = state::CopyOpts { orig: true, tr: true, key: false, num: true, fmt: 1 };
        h.run_steps(4);
        h.render().unwrap().save(out.join("copy-panel-table.png")).unwrap();
        h.state_mut().st.copy_opts = state::CopyOpts { orig: true, tr: true, key: false, num: false, fmt: 2 };
        h.run_steps(4);
        h.render().unwrap().save(out.join("copy-panel-ai.png")).unwrap();
    }

    /// Справжні знімки «Додати термін» (вікно, поле в меню, список відомих перекладів) і меню файлу: `TRANSLY_SHOTS=<тека> cargo test -p transly-app term_menu_shots -- --ignored`.
    #[test]
    #[ignore]
    fn term_menu_shots() {
        let Some(out) = std::env::var_os("TRANSLY_SHOTS").map(std::path::PathBuf::from) else { return };
        std::fs::create_dir_all(&out).unwrap();
        let base = std::env::temp_dir().join(format!("transly-ui-termshots-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let root = base.join("MyGame");
        let data = root.join("data");
        std::fs::create_dir_all(&data).unwrap();
        std::fs::write(data.join("System.json"), r#"{"gameTitle":"G"}"#).unwrap();
        let mut list: Vec<serde_json::Value> = Vec::new();
        let mut pairs: Vec<(String, String)> = Vec::new();
        let data_rows = [
            ("The villager greets you at the gate.", "Селянин вітає вас біля брами."),
            ("The villager sells fresh bread.", "Селянин продає свіжий хліб."),
            ("The villager looks very tired today.", "Селянин сьогодні дуже втомлений."),
            ("The villager guards the old well.", "Селянин пильнує стару криницю."),
            ("A villager lost a silver ring.", "Селянин загубив срібний перстень."),
            ("Ask the villager about the harvest.", "Спитайте селянина про врожай."),
            ("The villager speaks of the festival.", "Житель розповідає про свято."),
            ("A villager hums an old song.", "Житель наспівує стару пісню."),
            ("The villager nods and smiles.", "Житель киває й усміхається."),
            ("The blacksmith hammers the red iron.", "Коваль б'є розпечене залізо."),
            ("The blacksmith needs more coal.", "Коваль потребує більше вугілля."),
            ("Ask the blacksmith to mend your sword.", "Попросіть коваля полагодити ваш меч."),
            ("The blacksmith wipes his brow.", "Коваль витирає чоло."),
            ("A blacksmith forged this blade.", "Коваль викував цей клинок."),
            ("The innkeeper pours a drink.", "Корчмар наливає напій."),
            ("The innkeeper counts the coins.", "Корчмар рахує монети."),
            ("Ask the innkeeper for a room.", "Попросіть у корчмаря кімнату."),
            ("The innkeeper sweeps the floor.", "Корчмар підмітає підлогу."),
            ("An innkeeper never forgets a face.", "Корчмар ніколи не забуває обличчя."),
            ("Hurry up, the fair starts soon.", "Поспішайте, ярмарок скоро почнеться."),
            ("Mind the step, it is slippery.", "Обережно, сходинка слизька."),
            ("The road north is closed.", "Дорога на північ закрита."),
        ];
        for (s, t) in data_rows {
            pairs.push((s.to_string(), t.to_string()));
            list.push(serde_json::json!({"code":101,"indent":0,"parameters":["",0,0,2,""]}));
            list.push(serde_json::json!({"code":401,"indent":0,"parameters":[s]}));
        }
        list.push(serde_json::json!({"code":0,"indent":0,"parameters":[]}));
        let map = serde_json::json!({"displayName":"Склад","events":[null,{"id":1,"name":"store","x":1,"y":1,"pages":[{"conditions":{},"list":list}]}]});
        std::fs::write(data.join("Map012.json"), map.to_string()).unwrap();
        let mut app = App::default();
        app.st.open_game(&root).unwrap();
        for (i, (s, t)) in pairs.iter().enumerate() {
            let r = (0..app.st.row_count(0)).find(|r| app.st.source_of(0, *r) == *s).unwrap();
            // словник учиться з надісланих рядків; останні лишаються чернетками (для меню файлу)
            if i < pairs.len() - 3 {
                app.st.submit(0, r, t).unwrap();
            } else {
                app.st.edit(0, r, t);
            }
        }
        // чекаємо, поки фон вивчить словник пар
        for _ in 0..400 {
            let (d, running) = app.st.auto_dict();
            if !running && !d.pairs.is_empty() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(25));
        }
        let first = (0..app.st.row_count(0)).find(|r| app.st.source_of(0, *r).contains("villager")).unwrap();
        app.st.file = Some(0);
        app.st.row = Some(first);
        let mut h = harness(app);
        h.run_steps(4);
        h.render().unwrap().save(out.join("term-base.png")).unwrap();
        // тло для мокапів нових ідей: таблиця з вибраними рядками й редактор із рядком про селянина
        let sel: std::collections::HashSet<usize> = (first..first + 4).collect();
        h.state_mut().checked = (0, sel);
        h.run_steps(3);
        h.render().unwrap().save(out.join("table-sel.png")).unwrap();
        h.state_mut().checked = (0, Default::default());
        let tr = h.state().st.target_of(0, first);
        h.state_mut().draft = tr;
        h.state_mut().dr = Some((0, first));
        h.state_mut().draft_for = Some((0, first));
        h.state_mut().focus = true;
        h.run_steps(5);
        h.render().unwrap().save(out.join("edit-base.png")).unwrap();
        h.state_mut().focus = false;
        h.run_steps(3);
        // А: вікно «Додати термін» з відомими перекладами
        h.state_mut().term_pop = Some(terms_ui::TermPop { en: "villager".into(), uk: String::new(), was: None, fresh: true });
        h.run_steps(5);
        h.render().unwrap().save(out.join("term-A-window.png")).unwrap();
        h.state_mut().term_pop = None;
        // Б і В: меню слова
        for (v, name) in [(2u8, "term-B-inline.png"), (3u8, "term-V-known.png")] {
            terms_ui::set_term_ui(v);
            h.state_mut().term_menu = Some((egui::pos2(560.0, 200.0), "villager".into(), String::new()));
            h.run_steps(5);
            h.render().unwrap().save(out.join(name)).unwrap();
            h.state_mut().term_menu = None;
            h.run_steps(2);
        }
        terms_ui::set_term_ui(0);
        // меню файлу: правий клік на файлі в дереві
        let p = egui::pos2(150.0, 171.0);
        h.input_mut().events.push(egui::Event::PointerMoved(p));
        h.input_mut().events.push(egui::Event::PointerButton { pos: p, button: egui::PointerButton::Secondary, pressed: true, modifiers: Default::default() });
        h.run();
        h.input_mut().events.push(egui::Event::PointerButton { pos: p, button: egui::PointerButton::Secondary, pressed: false, modifiers: Default::default() });
        h.run_steps(4);
        h.render().unwrap().save(out.join("file-menu.png")).unwrap();
    }

    /// Терміни в тексті «Редагування»: термін є (акцент, лінія над словом перекладу), розбіжність (бурштиновий рядок), припущення (сірий пунктир):
    /// `TRANSLY_SHOTS=<тека> cargo test -p transly-app terms_in_text_shot -- --ignored`.
    #[test]
    #[ignore]
    fn terms_in_text_shot() {
        let Some(out) = std::env::var_os("TRANSLY_SHOTS").map(std::path::PathBuf::from) else { return };
        std::fs::create_dir_all(&out).unwrap();
        let base = std::env::temp_dir().join(format!("transly-ui-termstext-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let root = base.join("MyGame");
        let data = root.join("data");
        std::fs::create_dir_all(&data).unwrap();
        std::fs::write(data.join("System.json"), r#"{"gameTitle":"G"}"#).unwrap();
        let mut list: Vec<serde_json::Value> = Vec::new();
        for t in ["The villager greets you at the gate.", "The villager sells bread.", "The villager nods.", "A villager hums.", "The gate is closed.", "Open the gate!", "A gate creaks."] {
            list.push(serde_json::json!({"code":101,"indent":0,"parameters":["",0,0,2,""]}));
            list.push(serde_json::json!({"code":401,"indent":0,"parameters":[t]}));
        }
        list.push(serde_json::json!({"code":0,"indent":0,"parameters":[]}));
        let map = serde_json::json!({"displayName":"Склад","events":[null,{"id":1,"name":"store","x":1,"y":1,"pages":[{"conditions":{},"list":list}]}]});
        std::fs::write(data.join("Map012.json"), map.to_string()).unwrap();
        let mut app = App::default();
        app.st.open_game(&root).unwrap();
        app.st.add_term_from_editor("villager", "селянин");
        app.st.add_term_from_editor("gate", "ворота");
        let first = (0..app.st.row_count(0)).find(|r| app.st.source_of(0, *r).starts_with("The villager greets")).unwrap();
        let tr = "Селянин вітає вас біля брами.";
        app.st.edit(0, first, tr);
        app.st.file = Some(0);
        app.st.row = Some(first);
        app.draft = tr.to_string();
        app.dr = Some((0, first));
        app.draft_for = Some((0, first));
        app.focus = true;
        let mut h = harness(app);
        h.run_steps(8);
        h.render().unwrap().save(out.join("terms-in-text.png")).unwrap();
    }

    /// Нитка рухом: натиснути слово в одному полі й відпустити на слові в іншому (в обидва боки) відкриває «Додати термін» з готовою парою;
    /// перетягування в межах одного поля лише виділяє текст.
    #[test]
    fn dragging_a_thread_between_the_fields_opens_the_term_window() {
        let base = std::env::temp_dir().join(format!("transly-ui-threaddrag-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let root = base.join("MyGame");
        let data = root.join("data");
        std::fs::create_dir_all(&data).unwrap();
        std::fs::write(data.join("System.json"), r#"{"gameTitle":"G"}"#).unwrap();
        let list = serde_json::json!([
            {"code":101,"indent":0,"parameters":["",0,0,2,""]},
            {"code":401,"indent":0,"parameters":["The villager greets you at the gate."]},
            {"code":0,"indent":0,"parameters":[]}
        ]);
        let map = serde_json::json!({"displayName":"Склад","events":[null,{"id":1,"name":"store","x":1,"y":1,"pages":[{"conditions":{},"list":list}]}]});
        std::fs::write(data.join("Map012.json"), map.to_string()).unwrap();
        let tr = "Селянин вітає вас біля брами.";
        let mut app = App::default();
        app.st.open_game(&root).unwrap();
        let r = (0..app.st.row_count(0)).find(|r| app.st.source_of(0, *r).starts_with("The villager greets")).unwrap();
        app.st.edit(0, r, tr);
        app.st.file = Some(0);
        app.st.row = Some(r);
        app.draft = tr.to_string();
        app.dr = Some((0, r));
        app.draft_for = Some((0, r));
        app.focus = true;
        let mut h = harness(app);
        h.run_steps(8);
        let (src, dst) = (pos2(545.0, 156.0), pos2(522.0, 233.0));
        let drag = |h: &mut Harness<'static, App>, from: egui::Pos2, to: egui::Pos2, mods: egui::Modifiers| {
            h.input_mut().modifiers = mods;
            h.input_mut().events.push(egui::Event::PointerMoved(from));
            h.input_mut().events.push(egui::Event::PointerButton { pos: from, button: egui::PointerButton::Primary, pressed: true, modifiers: mods });
            h.run_steps(2);
            h.input_mut().modifiers = mods;
            h.input_mut().events.push(egui::Event::PointerMoved(to));
            h.run_steps(2);
            h.input_mut().modifiers = mods;
            h.input_mut().events.push(egui::Event::PointerButton { pos: to, button: egui::PointerButton::Primary, pressed: false, modifiers: mods });
            h.run_steps(3);
            h.input_mut().modifiers = egui::Modifiers::NONE;
        };
        let ctrl = egui::Modifiers::COMMAND;
        if let Some(out) = std::env::var_os("TRANSLY_SHOTS").map(std::path::PathBuf::from) {
            std::fs::create_dir_all(&out).unwrap();
            for (name, from, to) in [("thread-drag-fwd", src, pos2(640.0, 233.0)), ("thread-drag-back", dst, pos2(640.0, 156.0))] {
                h.input_mut().modifiers = ctrl;
                h.input_mut().events.push(egui::Event::PointerMoved(from));
                h.input_mut().events.push(egui::Event::PointerButton { pos: from, button: egui::PointerButton::Primary, pressed: true, modifiers: ctrl });
                h.run_steps(2);
                h.input_mut().modifiers = ctrl;
                h.input_mut().events.push(egui::Event::PointerMoved(to));
                h.run_steps(3);
                h.render().unwrap().save(out.join(format!("{name}.png"))).unwrap();
                h.input_mut().modifiers = ctrl;
                h.input_mut().events.push(egui::Event::PointerMoved(pos2(200.0, 700.0)));
                h.input_mut().events.push(egui::Event::PointerButton { pos: pos2(200.0, 700.0), button: egui::PointerButton::Primary, pressed: false, modifiers: ctrl });
                h.run_steps(3);
                h.input_mut().modifiers = egui::Modifiers::NONE;
                h.state_mut().term_pop = None;
            }
        }
        h.state_mut().src_sel = None;
        h.state_mut().tr_sel = None;
        h.run_steps(2);
        // без Ctrl — звичайне виділення, нитки нема
        drag(&mut h, src, dst, egui::Modifiers::NONE);
        assert!(h.state().term_pop.is_none(), "без Ctrl перетягування лише виділяє текст");
        // Ctrl, але в межах одного поля — нічого
        drag(&mut h, src, pos2(600.0, 156.0), ctrl);
        assert!(h.state().term_pop.is_none(), "перетягування в межах поля вікна терміна не відкриває");
        // звичайні перетягування вище залишили виділення тексту: для слів воно не потрібне
        h.state_mut().src_sel = None;
        h.state_mut().tr_sel = None;
        h.run_steps(2);
        // оригінал → переклад
        drag(&mut h, src, dst, ctrl);
        let pop = h.state().term_pop.as_ref().expect("оригінал → переклад відкриває вікно терміна");
        assert_eq!((pop.en.as_str(), pop.uk.as_str()), ("villager", "селянин"));
        h.state_mut().term_pop = None;
        h.run_steps(2);
        // переклад → оригінал
        h.state_mut().src_sel = None;
        h.state_mut().tr_sel = None;
        h.run_steps(2);
        drag(&mut h, dst, src, ctrl);
        let pop = h.state().term_pop.as_ref().expect("переклад → оригінал відкриває вікно терміна");
        assert_eq!((pop.en.as_str(), pop.uk.as_str()), ("villager", "селянин"));
        h.state_mut().term_pop = None;
        h.run_steps(2);
        // фрази: виділені «The villager» в оригіналі й «Селянин вітає» в перекладі зв'язуються разом; тягнемо за виділену фразу
        let (f, r) = (h.state().st.file.unwrap(), h.state().st.row.unwrap());
        h.state_mut().src_sel = Some((f, r, 4, 12));
        h.state_mut().tr_sel = Some((f, r, "Селянин вітає".into()));
        drag(&mut h, pos2(545.0, 156.0), pos2(522.0, 233.0), ctrl);
        let pop = h.state().term_pop.as_ref().expect("фраза → фраза відкриває вікно терміна");
        assert_eq!((pop.en.as_str(), pop.uk.as_str()), ("villager", "селянин вітає"), "тягнемо виділену фразу до виділеної фрази");
        h.state_mut().term_pop = None;
        h.run_steps(2);
        // Ctrl-клік по виділенню, коли в іншому полі теж є виділення, зв'язує їх без перетягування
        h.state_mut().src_sel = Some((f, r, 4, 12));
        h.state_mut().tr_sel = Some((f, r, "Селянин вітає".into()));
        drag(&mut h, pos2(545.0, 156.0), pos2(546.0, 156.0), ctrl);
        let pop = h.state().term_pop.as_ref().expect("Ctrl-клік по виділенню зв'язує два виділення");
        assert_eq!((pop.en.as_str(), pop.uk.as_str()), ("villager", "селянин вітає"));
    }

    /// Верхня кнопка запуску, як в IntelliJ IDEA: поки гра працює, ▶ стає «Перезапустити», а поруч з'являється червона ■, що закриває гру.
    #[cfg(unix)]
    #[test]
    fn while_the_game_runs_the_run_button_restarts_it_and_a_red_square_closes_it() {
        use std::os::unix::fs::PermissionsExt;
        let base = std::env::temp_dir().join(format!("transly-ui-rungame-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let game_dir = base.join("MyGame");
        let data = game_dir.join("data");
        std::fs::create_dir_all(&data).unwrap();
        std::fs::write(data.join("System.json"), r#"{"gameTitle":"G"}"#).unwrap();
        let list = serde_json::json!([{"code":101,"indent":0,"parameters":["",0,0,2,""]},{"code":401,"indent":0,"parameters":["Hello"]},{"code":0,"indent":0,"parameters":[]}]);
        let map = serde_json::json!({"displayName":"T","events":[null,{"id":1,"name":"EV1","x":1,"y":1,"pages":[{"conditions":{},"list":list}]}]});
        std::fs::write(data.join("Map001.json"), map.to_string()).unwrap();
        let exe = game_dir.join("game.sh");
        std::fs::write(&exe, "#!/bin/sh\nsleep 60\n").unwrap();
        std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o755)).unwrap();
        let mut app = App::default();
        app.st.open_game(&data).unwrap();
        app.st.set_game_exe(&exe);
        app.run_cfg = 1;
        let mut h = harness(app);
        h.run_steps(3);
        assert!(h.query_by_label("Зупинити гру").is_none(), "поки гру не запущено, ■ нема");
        h.state_mut().st.play_game().unwrap();
        for _ in 0..200 {
            h.run();
            if h.state_mut().st.game_running() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        h.run_steps(3);
        h.get_by_label("Перезапустити гру");
        if let Some(dir) = std::env::var_os("TRANSLY_SHOTS").map(std::path::PathBuf::from) {
            std::fs::create_dir_all(&dir).unwrap();
            h.render().unwrap().save(dir.join("run-game.png")).unwrap();
        }
        h.get_by_label("Зупинити гру").click();
        h.run_steps(3);
        assert!(!h.state_mut().st.game_running(), "гру закрито");
        assert!(h.query_by_label("Зупинити гру").is_none(), "після закриття ■ зникає");
        let _ = std::fs::remove_dir_all(&base);
    }

    /// Верхня панель: ▷ запуск окремо (без стрілки й роздільника), селектор «Гра з початку ▾» поруч, дзвіночка й кнопки збірки нема;
    /// стан збірки — внизу, клік по ньому відкриває стан збірки й «Налаштувати збірку…»; наведення на прогрес пояснює, що це.
    #[test]
    fn the_top_bar_has_a_plain_run_button_a_selector_and_the_build_state_lives_at_the_bottom() {
        let data = game("runbuild");
        let mut app = App::default();
        app.st.open_game(&data).unwrap();
        app.st.row = Some(0);
        let mut h = harness(app);
        h.run_steps(3);
        h.get_by_label("Запустити гру");
        h.get_by_label("Гра з початку");
        assert!(h.query_by_label_contains("Збірка (файл)").is_none() && h.query_by_label_contains("Зібрати переклад").is_none(), "кнопки збірки вгорі нема");
        assert!(h.query_by_label_contains("Сповіщення").is_none(), "дзвіночка нема");
        h.get_by_label_contains("Прогрес перекладу");
        // стан збірки внизу
        h.get_by_label_contains("Стан збірки").click();
        h.run_steps(3);
        assert!(h.query_by_label("Налаштувати збірку…").is_some());
        h.get_by_label("Налаштувати збірку…").click();
        h.run_steps(3);
        assert!(h.state().build_win.is_some(), "відкрилося вікно збірки");
        h.state_mut().build_win = None;
        h.run_steps(2);
        // селектор: що запускати
        h.get_by_label("Гра з початку").click();
        h.run_steps(3);
        assert!(h.query_all_by_label_contains("З поточної сцени").count() > 0);
        assert!(h.query_by_label("Налаштувати збірку…").is_none(), "налаштування збірки живуть у стані збірки внизу");
    }

    /// Гра з плагіном, що малює значок лише для тексту «Options»: для тестів і знімків переглядача коду.
    fn options_plugin_game(tag: &str) -> (std::path::PathBuf, std::path::PathBuf) {
        let base = std::env::temp_dir().join(format!("transly-ui-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let game = base.join("MyGame");
        let data = game.join("data");
        std::fs::create_dir_all(&data).unwrap();
        std::fs::create_dir_all(game.join("js").join("plugins")).unwrap();
        std::fs::write(data.join("System.json"), r#"{"gameTitle":"G"}"#).unwrap();
        std::fs::write(data.join("Items.json"), r#"[null,{"id":1,"name":"Options","description":"","note":""}]"#).unwrap();
        std::fs::write(game.join("js").join("plugins.js"), "var $plugins =\n[\n];\n").unwrap();
        let mut code = String::new();
        for i in 1..=127 {
            code.push_str(&format!("// line {i}\n"));
        }
        code.push_str("if (name === 'Options') this.drawIcon(5, rect.x - 36, rect.y);\n");
        for i in 129..=200 {
            code.push_str(&format!("// line {i}\n"));
        }
        code.push_str("'Options': { icon: 5, handler: 'options' },\n");
        std::fs::write(game.join("js").join("plugins").join("TitleMenu.js"), code).unwrap();
        std::fs::write(game.join("js").join("plugins").join("Core.js"), "var core = 1;\n").unwrap();
        (game, data)
    }

    /// Переглядач коду гри відкривається точно на рядку файлу гри, де лежить значення поточного рядка; далі Enter веде по збігах у js.
    /// Нічого не пишеться у файли гри; Esc закриває.
    #[test]
    fn the_code_viewer_opens_on_the_exact_line_of_the_row_then_walks_the_js_matches() {
        let (game, data) = options_plugin_game("codeview");
        let file = game.join("js").join("plugins").join("TitleMenu.js");
        let before = std::fs::read_to_string(&file).unwrap();
        let items_before = std::fs::read_to_string(data.join("Items.json")).unwrap();
        let mut app = App::default();
        app.st.open_game(&data).unwrap();
        app.st.file = Some(app.st.file_names().iter().position(|n| n == "Items.json").unwrap());
        app.st.row = Some(0);
        let items_view = app.st.game_data_view("Items.json").unwrap();
        let name_line = items_view.lines().position(|l| l.contains("\"name\": \"Options\"")).unwrap() + 1;
        app.open_code_view_for_row();
        let w = app.code_win.as_ref().expect("вікно відкрито");
        assert_eq!(w.hits_len(), 3, "місце рядка + два збіги в TitleMenu.js");
        assert_eq!(w.cur_place(), Some(("Items.json".to_string(), name_line)), "спершу — точний рядок у файлі гри");
        let mut h = harness(app);
        h.run_steps(4);
        h.get_by_label("Пошук у коді гри");
        h.get_by_label("Закрити переглядач коду");
        press(&mut h, egui::Modifiers::NONE, egui::Key::Enter);
        h.run_steps(3);
        assert_eq!(h.state().code_win.as_ref().unwrap().cur_place(), Some(("plugins/TitleMenu.js".to_string(), 128)), "Enter — перший збіг у js");
        press(&mut h, egui::Modifiers::NONE, egui::Key::Enter);
        h.run_steps(3);
        assert_eq!(h.state().code_win.as_ref().unwrap().cur_place().map(|p| p.1), Some(201));
        press(&mut h, egui::Modifiers::SHIFT, egui::Key::Enter);
        h.run_steps(3);
        press(&mut h, egui::Modifiers::SHIFT, egui::Key::Enter);
        h.run_steps(3);
        assert_eq!(h.state().code_win.as_ref().unwrap().cur_place(), Some(("Items.json".to_string(), name_line)), "Shift+Enter повертає до рядка");
        h.run_steps(30);
        if let Some(dir) = std::env::var_os("TRANSLY_SHOTS").map(std::path::PathBuf::from) {
            std::fs::create_dir_all(&dir).unwrap();
            h.render().unwrap().save(dir.join("codeview.png")).unwrap();
        }
        press(&mut h, egui::Modifiers::NONE, egui::Key::Escape);
        h.run_steps(3);
        assert!(h.state().code_win.is_none(), "Esc закрив вікно");
        assert_eq!(std::fs::read_to_string(&file).unwrap(), before, "js гри не змінено");
        assert_eq!(std::fs::read_to_string(data.join("Items.json")).unwrap(), items_before, "дані гри не змінено");
    }

    /// Вхід «</>» у редакторі, кнопка «Показати в коді гри» у пошуку й збіг у js: у перших двох — точний рядок файлу гри, у третьому — рядок js.
    #[test]
    fn the_code_viewer_opens_from_the_editor_from_search_rows_and_from_a_js_hit() {
        let (_game, data) = options_plugin_game("codeview2");
        let mut app = App::default();
        app.st.open_game(&data).unwrap();
        let f = app.st.file_names().iter().position(|n| n == "Items.json").unwrap();
        app.st.file = Some(f);
        app.st.row = Some(0);
        app.focus = true;
        let mut h = harness(app);
        h.run_steps(4);
        h.get_by_label("Показати в коді гри").click();
        h.run_steps(3);
        let place = h.state().code_win.as_ref().and_then(|w| w.cur_place());
        assert_eq!(place.as_ref().map(|p| p.0.as_str()), Some("Items.json"), "значок </> веде до файлу даних гри");
        assert_eq!(h.state().code_win.as_ref().map(|w| w.query()), Some("Options".to_string()));
        h.state_mut().code_win = None;
        h.run_steps(2);
        h.state_mut().search_win = Some(usearch::SearchUi::with_scope("Options", usearch::Scope::Rows));
        h.run_steps(4);
        // однакова назва в редакторі й у панелі пошуку (одна дія — одна назва): беремо кнопку з вікна пошуку, воно поверх
        let wide = h.get_all_by_label("Показати в коді гри").max_by(|a, b| {
            let w = |n: &egui_kittest::kittest::Node<'_>| n.bounding_box().map_or(0.0, |r| r.x1 - r.x0);
            w(a).total_cmp(&w(b))
        });
        wide.unwrap().click();
        h.run_steps(4);
        assert!(h.state().search_win.is_none(), "пошук закрився");
        assert_eq!(h.state().code_win.as_ref().and_then(|w| w.cur_place()).map(|p| p.0), Some("Items.json".to_string()));
        h.state_mut().code_win = None;
        h.run_steps(2);
        h.state_mut().search_win = Some(usearch::SearchUi::with_scope("Options", usearch::Scope::Code));
        h.run_steps(4);
        press(&mut h, egui::Modifiers::NONE, egui::Key::Enter);
        h.run_steps(4);
        let place = h.state().code_win.as_ref().and_then(|w| w.cur_place());
        assert_eq!(place, Some(("plugins/TitleMenu.js".to_string(), 128)), "збіг у js — на рядку коду");
    }

    /// Текст у редагуванні не перескакує: звичайний (редагований) вигляд поля має ті самі переноси й висоту рядків, що й вигляд «як у грі» для того самого тексту.
    #[test]
    fn the_edited_text_wraps_and_spaces_lines_exactly_like_the_game_view() {
        let data = game("nojump");
        let mut app = App::default();
        app.st.open_game(&data).unwrap();
        let mut h = harness(app);
        h.run_steps(2);
        let ctx = h.ctx.clone();
        let text = "Перший розділ старої казки, якою лякали дітей, аби ті не блукали самі. Цей примірник, схоже, зберіг первісний характер оповіді, на відміну від позбавлених гостроти сучасних версій.";
        let game_w = h.state().game_text_width(15.0);
        let field_w = 688.0;
        assert!(game_w < field_w, "вікно гри вужче за поле: саме тоді вид міг би перескакувати ({game_w})");
        let (mut game_job, _) = h.state_mut().game_field_job_for(&ctx, text, 15.0, None).expect("вигляд як у грі");
        game_job.wrap.max_width = field_w.min(game_w);
        // `edit_job` сам бере шрифти, тож будуємо його поза замком шрифтів
        let plain_job = layout::edit_job(&ctx, text.to_string(), field_w, game_w, &[]);
        let (gg, pg) = ctx.fonts(|f| (f.layout_job(game_job), f.layout_job(plain_job)));
        assert_eq!(gg.rows.len(), pg.rows.len(), "однакова кількість рядків");
        assert!((gg.size().y - pg.size().y).abs() < 0.5, "однакова висота: {} проти {}", gg.size().y, pg.size().y);
    }

    /// Знімки шрифту й переносів у режимі редагування (простій, наведення, фокус) із продовженням опису: `TRANSLY_SHOTS=<тека> cargo test -p transly-app edit_font_shots -- --ignored`.
    #[test]
    #[ignore]
    fn edit_font_shots() {
        let Some(dir) = std::env::var_os("TRANSLY_SHOTS").map(std::path::PathBuf::from) else { return };
        std::fs::create_dir_all(&dir).unwrap();
        let base = std::env::temp_dir().join(format!("transly-ui-fontshots-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let data = base.join("MyGame").join("data");
        std::fs::create_dir_all(&data).unwrap();
        let tale = "The first chapter of an old tale told to scare children so they would not wander off alone. This copy seems to keep the original character of the story,";
        let rows: Vec<serde_json::Value> = (1..=3).map(|i| serde_json::json!({"id": i, "description": tale, "name": format!("Book {i}"), "note": "\nunlike the sanitised modern versions, which lost their bite.\n<tag>"})).collect();
        let mut all = vec![serde_json::Value::Null];
        all.extend(rows);
        std::fs::write(data.join("Items.json"), serde_json::Value::Array(all).to_string()).unwrap();
        let mut app = App::default();
        app.st.open_game(&data).unwrap();
        let r = (0..app.st.row_count(0)).find(|r| app.st.key_of(0, *r) == "[3].description").unwrap();
        let (pos, _, _) = app.st.note_continuation(0, r).expect("продовження");
        app.st.edit(0, r, "Перший розділ старої казки, якою лякали дітей, аби ті не блукали самі. Цей примірник, схоже, зберіг первісний характер оповіді,");
        app.st.edit(0, pos, "на відміну від позбавлених гостроти сучасних версій.");
        app.st.row = Some(r);
        app.focus = true;
        let mut h = harness(app);
        h.run_steps(4);
        h.render().unwrap().save(dir.join("font-idle.png")).unwrap();
        // наведення на поле перекладу
        let tb = h.get_by_label("Переклад").bounding_box().unwrap();
        let p = pos2(((tb.x0 + tb.x1) / 2.0) as f32, tb.y0 as f32 + 20.0);
        h.input_mut().events.push(egui::Event::PointerMoved(p));
        h.run_steps(3);
        h.render().unwrap().save(dir.join("font-hover.png")).unwrap();
        // фокус: клік у поле
        h.input_mut().events.push(egui::Event::PointerButton { pos: p, button: egui::PointerButton::Primary, pressed: true, modifiers: Default::default() });
        h.input_mut().events.push(egui::Event::PointerButton { pos: p, button: egui::PointerButton::Primary, pressed: false, modifiers: Default::default() });
        h.run_steps(4);
        h.render().unwrap().save(dir.join("font-focus.png")).unwrap();
        // наведення на оригінал
        let sp = pos2(560.0, 150.0);
        h.input_mut().events.push(egui::Event::PointerMoved(sp));
        h.run_steps(4);
        h.render().unwrap().save(dir.join("font-src-hover.png")).unwrap();
    }

    /// Варіанти смужки прогресу, намальовані самим застосунком (шрифти й фарби справжні): `TRANSLY_SHOTS=<тека> cargo test -p transly-app progress_variants_shot -- --ignored`.
    #[test]
    #[ignore]
    fn progress_variants_shot() {
        let Some(dir) = std::env::var_os("TRANSLY_SHOTS").map(std::path::PathBuf::from) else { return };
        std::fs::create_dir_all(&dir).unwrap();
        const T: f32 = 108369.0;
        // (колір, кількість): вичитано, надіслано, чернетки, без перекладу
        let st: [(Color32, f32, &str); 4] = [(theme::ST_APPROVED, 29.0, "вичитано"), (theme::ST_SENT, 3996.0, "надіслано"), (theme::ST_DRAFT, 38235.0, "чернетки"), (Color32::from_rgb(0x58, 0x5b, 0x62), 66109.0, "без перекладу")];
        let bar_bg = Color32::from_rgb(0x25, 0x27, 0x2a);
        let names = ["1. Таблетки: короткі відрізки збільшено", "2. Еквалайзер: чотири стовпчики", "3. Метро: станції по порядку роботи", "4. Крапки: кожен стан має хоча б одну", "5. Шеврони: числа всередині", "6. Дві лінії: загальна й за станами", "7. Драбинка: три рядки з числами"];
        let mut h = Harness::builder().with_size(egui::vec2(440.0, 52.0 * names.len() as f32 + 8.0)).with_pixels_per_point(2.0).build_ui(move |ui| {
            theme::apply(ui.ctx());
            ui.painter().rect_filled(ui.max_rect(), CornerRadius::ZERO, bar_bg);
            let fmt = |n: f32| fmt_n(n as usize);
            let sq = |v: f32| v.sqrt();
            for (k, name) in names.iter().enumerate() {
                let top = 4.0 + 52.0 * k as f32;
                let row = Rect::from_min_size(pos2(8.0, top), vec2(424.0, 44.0));
                if k > 0 {
                    ui.painter().hline(row.x_range(), top - 4.0, Stroke::new(1.0_f32, LINE));
                }
                ui.painter().text(pos2(row.left(), row.top() + 3.0), Align2::LEFT_TOP, *name, ip(10.5), DIM);
                let cy = row.top() + 29.0;
                let pct = ui.painter().layout_no_wrap("38%".into(), mp(13.0), TEXT);
                match k {
                    0 => {
                        // таблетки: ширина за коренем із кількості, але не вужче 7 px; проміжок 2
                        let total_w = 150.0;
                        let weights: Vec<f32> = [sq(st[0].1), sq(st[1].1), sq(st[2].1), sq(st[3].1)].to_vec();
                        let sum: f32 = weights.iter().sum();
                        let mut ws: Vec<f32> = weights.iter().map(|w| (w / sum * total_w).max(7.0)).collect();
                        let k2 = total_w / ws.iter().sum::<f32>();
                        ws.iter_mut().for_each(|w| *w *= k2);
                        let mut x = row.left();
                        for (i, w) in ws.iter().enumerate() {
                            ui.painter().rect_filled(Rect::from_min_size(pos2(x, cy - 4.0), vec2(*w - 2.0, 8.0)), CornerRadius::same(4), st[i].0);
                            x += *w;
                        }
                        ui.painter().galley(pos2(x + 6.0, cy - pct.size().y / 2.0), pct, TEXT);
                    }
                    1 => {
                        let maxv = st[3].1;
                        let order = [3usize, 2, 1, 0];
                        let mut x = row.left();
                        for i in order {
                            let hgt = 3.0 + 17.0 * sq(st[i].1 / maxv);
                            ui.painter().rect_filled(Rect::from_min_max(pos2(x, cy + 9.0 - hgt), pos2(x + 9.0, cy + 9.0)), CornerRadius { nw: 3, ne: 3, sw: 1, se: 1 }, st[i].0);
                            x += 12.0;
                        }
                        ui.painter().galley(pos2(x + 6.0, cy - pct.size().y / 2.0), pct, TEXT);
                    }
                    2 => {
                        let maxv = st[3].1;
                        let xs = [row.left() + 30.0, row.left() + 80.0, row.left() + 130.0, row.left() + 180.0];
                        let order = [3usize, 2, 1, 0];
                        for w in 0..3 {
                            ui.painter().line_segment([pos2(xs[w], cy - 4.0), pos2(xs[w + 1], cy - 4.0)], Stroke::new(2.0_f32, if st[order[w + 1]].1 > 0.0 { st[order[w + 1]].0.gamma_multiply(0.7) } else { LINE }));
                        }
                        for (w, i) in order.iter().enumerate() {
                            let r = 3.0 + 4.0 * sq(st[*i].1 / maxv);
                            ui.painter().circle_filled(pos2(xs[w], cy - 4.0), r, st[*i].0);
                            let g = ui.painter().layout_no_wrap(fmt(st[*i].1), mp(9.5), MUTE);
                            ui.painter().galley(pos2(xs[w] - g.size().x / 2.0, cy + 6.0), g, MUTE);
                        }
                        ui.painter().galley(pos2(xs[3] + 22.0, cy - 4.0 - pct.size().y / 2.0), pct, TEXT);
                    }
                    3 => {
                        // 34 крапки: частки за коренем, але кожен непорожній стан має хоча б одну
                        let n = 34usize;
                        let weights: Vec<f32> = [sq(st[0].1), sq(st[1].1), sq(st[2].1), sq(st[3].1)].to_vec();
                        let sum: f32 = weights.iter().sum();
                        let mut cnt: Vec<usize> = weights.iter().map(|w| ((w / sum * n as f32).round() as usize).max(1)).collect();
                        while cnt.iter().sum::<usize>() > n {
                            let m = cnt.iter().enumerate().max_by_key(|(_, c)| **c).map(|(i, _)| i).unwrap();
                            cnt[m] -= 1;
                        }
                        while cnt.iter().sum::<usize>() < n {
                            let m = cnt.iter().enumerate().max_by_key(|(_, c)| **c).map(|(i, _)| i).unwrap();
                            cnt[m] += 1;
                        }
                        let mut x = row.left() + 2.0;
                        for (i, c) in cnt.iter().enumerate() {
                            for _ in 0..*c {
                                ui.painter().circle_filled(pos2(x, cy), 2.5, st[i].0);
                                x += 6.0;
                            }
                        }
                        ui.painter().galley(pos2(x + 4.0, cy - pct.size().y / 2.0), pct, TEXT);
                    }
                    4 => {
                        // шеврони за порядком роботи: без перекладу → чернетки → надіслано → вичитано
                        let order = [3usize, 2, 1, 0];
                        let short = |v: f32| if v >= 10000.0 { format!("{}к", (v / 1000.0).round() as i64) } else if v >= 1000.0 { format!("{:.1}к", v / 1000.0).replace('.', ",") } else { format!("{}", v as i64) };
                        let mut x = row.left();
                        for (n, i) in order.iter().enumerate() {
                            let (w, hgt) = (58.0, 22.0);
                            let (y0, y1) = (cy - hgt / 2.0 - 1.0, cy + hgt / 2.0 - 1.0);
                            let tip = 7.0;
                            let pts = vec![pos2(x, y0), pos2(x + w - tip, y0), pos2(x + w, (y0 + y1) / 2.0), pos2(x + w - tip, y1), pos2(x, y1), pos2(x + if n == 0 { 0.0 } else { tip }, (y0 + y1) / 2.0)];
                            ui.painter().add(egui::Shape::convex_polygon(pts, st[*i].0.gamma_multiply(0.30), Stroke::new(1.0_f32, st[*i].0.gamma_multiply(0.8))));
                            let g = ui.painter().layout_no_wrap(short(st[*i].1), mp(11.0), TEXT);
                            ui.painter().galley(pos2(x + 4.0 + (w - 8.0 - g.size().x) / 2.0 + if n == 0 { 0.0 } else { 3.0 }, (y0 + y1) / 2.0 - g.size().y / 2.0), g, TEXT);
                            x += w - 2.0;
                        }
                    }
                    5 => {
                        let w = 150.0;
                        let done = st[0].1 + st[1].1 + st[2].1;
                        // верхня лінія: перекладено до решти (за кількістю)
                        let tr = Rect::from_min_size(pos2(row.left(), cy - 9.0), vec2(w, 5.0));
                        ui.painter().rect_filled(tr, CornerRadius::same(3), Color32::from_rgb(0x1b, 0x1c, 0x1f));
                        ui.painter().rect_filled(Rect::from_min_size(tr.min, vec2(w * done / T, 5.0)), CornerRadius::same(3), theme::ST_DRAFT);
                        // нижня лінія: перекладене за станами, у коренях, щоб малі були видні
                        let parts = [(st[0].0, sq(st[0].1)), (st[1].0, sq(st[1].1)), (st[2].0, sq(st[2].1))];
                        let sum: f32 = parts.iter().map(|p| p.1).sum();
                        let mut ws: Vec<f32> = parts.iter().map(|p| (p.1 / sum * w).max(7.0)).collect();
                        let k2 = w / ws.iter().sum::<f32>();
                        ws.iter_mut().for_each(|x| *x *= k2);
                        let mut x = row.left();
                        for (i, wi) in ws.iter().enumerate() {
                            ui.painter().rect_filled(Rect::from_min_size(pos2(x, cy + 1.0), vec2(*wi - 1.5, 5.0)), CornerRadius::same(3), parts[i].0);
                            x += *wi;
                        }
                        ui.painter().galley(pos2(row.left() + w + 8.0, cy - pct.size().y / 2.0 - 1.0), pct, TEXT);
                    }
                    _ => {
                        // три мінірядки: кожен стан своєю довжиною (корінь від кількості) і числом
                        let maxv = st[2].1;
                        for (n, i) in [2usize, 1, 0].iter().enumerate() {
                            let y = row.top() + 19.0 + n as f32 * 9.5;
                            let l = 6.0 + 90.0 * sq(st[*i].1 / maxv);
                            ui.painter().rect_filled(Rect::from_min_size(pos2(row.left(), y), vec2(l, 5.0)), CornerRadius::same(3), st[*i].0);
                            ui.painter().text(pos2(row.left() + l + 6.0, y + 2.5), Align2::LEFT_CENTER, format!("{} {}", fmt(st[*i].1), st[*i].2), mp(8.5), MUTE);
                        }
                        ui.painter().galley(pos2(row.left() + 230.0, cy - pct.size().y / 2.0), pct, TEXT);
                    }
                }
            }
        });
        h.run_steps(3);
        h.render().unwrap().save(dir.join("progress-variants.png")).unwrap();
    }

    /// Смужка прогресу «дві лінії»: відрізки нижньої лінії — кнопки, клік показує в таблиці лише рядки цього стану.
    #[test]
    fn the_progress_line_segments_filter_the_rows_by_state() {
        let mut app = construction_game("progseg");
        // чернетка: переклад без надсилання
        let blank = (0..app.st.row_count(0)).find(|r| app.st.target_of(0, *r).is_empty()).unwrap();
        app.st.edit(0, blank, "Чернетка");
        app.st.row = Some(0);
        let mut h = harness(app);
        h.run_steps(3);
        h.get_by_label_contains("Прогрес перекладу");
        h.get_by_label_contains("Показати рядки: Надіслано").click();
        h.run_steps(2);
        assert_eq!(h.state().st.filter, Filter::Sent);
        h.get_by_label_contains("Показати рядки: Чернетки").click();
        h.run_steps(2);
        assert_eq!(h.state().st.filter, Filter::Draft);
    }

    /// Переглядач коду: смуга «Мова» показує файл даних значеннями довідкової мови на тих самих місцях; js лишається оригіналом
    /// (`TRANSLY_SHOTS=<тека>` — знімки).
    #[test]
    fn the_code_view_switches_a_data_file_to_a_reference_language() {
        let (game, data) = options_plugin_game("cvlang");
        let make = |name: &str, val: &str| {
            let d = game.parent().unwrap().join(format!("cvlang-{name}")).join("data");
            std::fs::create_dir_all(&d).unwrap();
            std::fs::write(d.join("System.json"), std::fs::read(data.join("System.json")).unwrap()).unwrap();
            let mut items: serde_json::Value = serde_json::from_slice(&std::fs::read(data.join("Items.json")).unwrap()).unwrap();
            items[1]["name"] = serde_json::json!(val);
            std::fs::write(d.join("Items.json"), items.to_string()).unwrap();
            d
        };
        let (pl, ru) = (make("pl", "Opcje"), make("ru", "Настройки"));
        let mut app = App::default();
        app.st.open_game(&data).unwrap();
        app.st.import_reference(&pl, "pl").unwrap();
        app.st.import_reference(&ru, "ru").unwrap();
        assert!(app.st.game_js_files().unwrap().iter().any(|f| f.ends_with("TitleMenu.js")), "теку гри не підмінено текою довідкової мови");
        app.st.file = Some(app.st.file_names().iter().position(|n| n == "Items.json").unwrap());
        app.st.row = Some(0);
        app.open_code_view_for_row();
        let mut h = harness(app);
        h.run_steps(4);
        h.get_by_label("Мова коду: Оригінал");
        h.get_by_label("Мова коду: RU");
        let dir = std::env::var_os("TRANSLY_SHOTS").map(std::path::PathBuf::from);
        if let Some(d) = &dir {
            std::fs::create_dir_all(d).unwrap();
            h.render().unwrap().save(d.join("cv-lang-0.png")).unwrap();
        }
        h.get_by_label("Мова коду: PL").click();
        h.run_steps(4);
        let w = h.state().code_win.as_ref().unwrap();
        assert!(w.text().contains("\"name\": \"Opcje\""), "польське значення на тому ж місці");
        assert!(!w.text().contains("Options"));
        if let Some(d) = &dir {
            h.render().unwrap().save(d.join("cv-lang-pl.png")).unwrap();
        }
        h.get_by_label("Мова коду: Оригінал").click();
        h.run_steps(4);
        assert!(h.state().code_win.as_ref().unwrap().text().contains("\"name\": \"Options\""), "назад до оригіналу");
    }

    /// Довгий рядок у переглядачі коду можна гортати вбік: ширина області за справжньою шириною найдовшого рядка.
    #[test]
    fn the_code_view_is_as_wide_as_its_longest_line() {
        let (game, data) = options_plugin_game("cvwide");
        let long = format!("var a=\"{}\";var tail=\"THE END\";\n", "x=1;".repeat(400));
        std::fs::write(game.join("js").join("plugins").join("Long.js"), long).unwrap();
        let mut app = App::default();
        app.st.open_game(&data).unwrap();
        app.open_code_view("THE END", None);
        let mut h = harness(app);
        h.run_steps(5);
        let w = h.state().code_win.as_ref().unwrap().max_w.expect("ширину виміряно");
        assert!(w > 1500.0, "рядок із 1,6 тис. знаків ширший за вікно (є що гортати), а не {w}");
    }

    /// Довгий рядок у переглядачі коду: початок і хвіст після прокручування вбік (`TRANSLY_SHOTS=<тека> cargo test -p transly-app codeview_scroll_shot -- --ignored`).
    #[test]
    #[ignore]
    fn codeview_scroll_shot() {
        let Some(dir) = std::env::var_os("TRANSLY_SHOTS").map(std::path::PathBuf::from) else { return };
        std::fs::create_dir_all(&dir).unwrap();
        let (game, data) = options_plugin_game("cvscroll");
        let long = format!("var a=\"{}\";if(name==='Options')drawIcon(5);var tail=\"THE END OF THE LONG LINE\";\n", "x=1;".repeat(400));
        std::fs::write(game.join("js").join("plugins").join("Long.js"), long).unwrap();
        let mut app = App::default();
        app.st.open_game(&data).unwrap();
        app.open_code_view("THE END", None);
        let mut h = harness(app);
        h.run_steps(40);
        h.render().unwrap().save(dir.join("cv-long-1.png")).unwrap();
        h.input_mut().events.push(egui::Event::PointerMoved(pos2(700.0, 300.0)));
        h.input_mut().events.push(egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Point, delta: vec2(-3000.0, 0.0), modifiers: egui::Modifiers::NONE });
        h.run_steps(6);
        h.render().unwrap().save(dir.join("cv-long-2.png")).unwrap();
    }

    /// Пропущені керівні коди: усередині поля червоний подільник «Немає в перекладі: …» з кнопкою «Додати»; картки зауважень для цього нема.
    #[test]
    fn missing_codes_get_a_divider_inside_the_field_with_one_add_button() {
        let base = std::env::temp_dir().join(format!("transly-ui-divider-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let data = base.join("MyGame").join("data");
        std::fs::create_dir_all(&data).unwrap();
        std::fs::write(data.join("System.json"), r#"{"gameTitle":"G"}"#).unwrap();
        let list = serde_json::json!([{"code":101,"indent":0,"parameters":["",0,0,2,""]},{"code":401,"indent":0,"parameters":["\\C[2]Very important\\C[0], and a whisper."]},{"code":0,"indent":0,"parameters":[]}]);
        let map = serde_json::json!({"displayName":"Hall","events":[null,{"id":1,"name":"e","x":1,"y":1,"pages":[{"conditions":{},"list":list}]}]});
        std::fs::write(data.join("Map001.json"), map.to_string()).unwrap();
        let mut app = App::default();
        app.st.open_game(&data).unwrap();
        let r = (0..app.st.row_count(0)).find(|r| app.st.source_of(0, *r).contains("Very important")).unwrap();
        app.st.edit(0, r, "Дуже важливо, і тиха думка.");
        app.st.row = Some(r);
        app.focus = true;
        let mut h = harness(app);
        h.run_steps(6);
        if let Ok(dir) = std::env::var("TRANSLY_SHOTS") {
            std::fs::create_dir_all(&dir).unwrap();
            h.render().unwrap().save(std::path::Path::new(&dir).join("divider.png")).unwrap();
        }
        h.get_by_label("Додати пропущені коди").click();
        h.run_steps(6);
        let t = h.state().draft.clone();
        assert!(t.contains("\\C[2]") && t.contains("\\C[0]"), "коди вставлено в переклад: {t}");
        assert!(h.query_by_label("Додати пропущені коди").is_none(), "подільник зник, коли кодів не бракує");
    }

    /// Копії: новий проєкт заповнює їх сам («автоматично»); у режимі «питати» порожня копія має значок збоку з діями, а не пунктирну примару.
    #[test]
    fn a_new_project_fills_copies_by_itself_and_an_asking_one_shows_a_gutter_icon() {
        let base = std::env::temp_dir().join(format!("transly-ui-copies-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let data = base.join("MyGame").join("data");
        std::fs::create_dir_all(&data).unwrap();
        std::fs::write(data.join("System.json"), r#"{"gameTitle":"G"}"#).unwrap();
        let ev = |id: i64| serde_json::json!({"id":id,"name":format!("E{id}"),"x":1,"y":1,"pages":[{"conditions":{},"list":[{"code":101,"indent":0,"parameters":["",0,0,2,""]},{"code":401,"indent":0,"parameters":["Welcome to the village, traveler"]},{"code":0,"indent":0,"parameters":[]}]}]});
        std::fs::write(data.join("Map001.json"), serde_json::json!({"displayName":"T","events":[null,ev(1),ev(2)]}).to_string()).unwrap();
        let mut app = App::default();
        app.st.open_game(&data).unwrap();
        assert_eq!(app.st.link_mode(), transly_core::links::LinkMode::Auto, "новий проєкт: копії заповнюються самі");
        app.st.ask_links();
        assert_eq!(app.st.link_mode(), transly_core::links::LinkMode::Ask);
        let rows: Vec<usize> = (0..app.st.row_count(0)).filter(|r| app.st.source_of(0, *r).contains("Welcome")).collect();
        app.st.submit(0, rows[0], "Ласкаво просимо до села, мандрівнику").unwrap();
        app.st.row = Some(rows[1]);
        app.focus = true;
        let mut h = harness(app);
        h.run_steps(6);
        h.get_by_label("Пов’язана копія: є переклад такого самого рядка");
        assert!(h.query_by_label("Прийняти підказку").is_none(), "кнопки «Прийняти» в нижній смузі більше нема");
        if let Ok(dir) = std::env::var("TRANSLY_SHOTS") {
            std::fs::create_dir_all(&dir).unwrap();
            h.render().unwrap().save(std::path::Path::new(&dir).join("copy-icon.png")).unwrap();
        }
    }

    /// Зауваження, що мають місце в тексті, підкреслюються у самому полі; наведення дає однорядкову підказку, Alt+Enter виправляє.
    #[test]
    fn a_problem_with_a_place_is_underlined_in_the_field_and_fixed_with_alt_enter() {
        let base = std::env::temp_dir().join(format!("transly-ui-underline-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let data = base.join("MyGame").join("data");
        std::fs::create_dir_all(&data).unwrap();
        std::fs::write(data.join("System.json"), r#"{"gameTitle":"G"}"#).unwrap();
        let list = serde_json::json!([{"code":101,"indent":0,"parameters":["",0,0,2,""]},{"code":401,"indent":0,"parameters":["Very important, and a whisper."]},{"code":0,"indent":0,"parameters":[]}]);
        let map = serde_json::json!({"displayName":"Hall","events":[null,{"id":1,"name":"e","x":1,"y":1,"pages":[{"conditions":{},"list":list}]}]});
        std::fs::write(data.join("Map001.json"), map.to_string()).unwrap();
        let mut app = App::default();
        app.st.open_game(&data).unwrap();
        let r = (0..app.st.row_count(0)).find(|r| app.st.source_of(0, *r).contains("Very important")).unwrap();
        app.st.edit(0, r, "Дуже  важливо, а це шепіт.");
        app.st.row = Some(r);
        app.focus = true;
        let mut h = harness(app);
        h.run_steps(6);
        let node = h.get_by_label("Зауваження: Подвійний пробіл між словами");
        let b = node.bounding_box().unwrap();
        let p = pos2(((b.x0 + b.x1) / 2.0) as f32, ((b.y0 + b.y1) / 2.0) as f32);
        h.input_mut().events.push(egui::Event::PointerMoved(p));
        h.run_steps(3);
        if let Ok(dir) = std::env::var("TRANSLY_SHOTS") {
            std::fs::create_dir_all(&dir).unwrap();
            h.render().unwrap().save(std::path::Path::new(&dir).join("underline.png")).unwrap();
        }
        press(&mut h, egui::Modifiers::ALT, egui::Key::Enter);
        h.run_steps(4);
        assert_eq!(h.state().draft, "Дуже важливо, а це шепіт.", "Alt+Enter прибрав зайвий пробіл");
    }

    /// Заміна: при наведенні старий символ закреслено, а нове зеленим над ним (`TRANSLY_SHOTS=<тека>` — знімок).
    #[test]
    fn hovering_a_replacement_previews_the_new_text_in_the_line() {
        let base = std::env::temp_dir().join(format!("transly-ui-preview-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let data = base.join("MyGame").join("data");
        std::fs::create_dir_all(&data).unwrap();
        std::fs::write(data.join("System.json"), r#"{"gameTitle":"G"}"#).unwrap();
        let list = serde_json::json!([{"code":101,"indent":0,"parameters":["",0,0,2,""]},{"code":401,"indent":0,"parameters":["My case, yes."]},{"code":0,"indent":0,"parameters":[]}]);
        let map = serde_json::json!({"displayName":"Hall","events":[null,{"id":1,"name":"e","x":1,"y":1,"pages":[{"conditions":{},"list":list}]}]});
        std::fs::write(data.join("Map001.json"), map.to_string()).unwrap();
        let mut app = App::default();
        app.st.open_game(&data).unwrap();
        let r = (0..app.st.row_count(0)).find(|r| app.st.source_of(0, *r).contains("My case")).unwrap();
        app.st.edit(0, r, "Мо`я справа, так.");
        app.st.row = Some(r);
        app.focus = true;
        let mut h = harness(app);
        h.run_steps(6);
        let node = h.query_all_by_label_contains("Зауваження:").next().expect("підкреслення є");
        let b = node.bounding_box().unwrap();
        let p = pos2(((b.x0 + b.x1) / 2.0) as f32, ((b.y0 + b.y1) / 2.0) as f32);
        h.input_mut().events.push(egui::Event::PointerMoved(p));
        h.run_steps(3);
        if let Ok(dir) = std::env::var("TRANSLY_SHOTS") {
            std::fs::create_dir_all(&dir).unwrap();
            h.render().unwrap().save(std::path::Path::new(&dir).join("preview.png")).unwrap();
        }
        press(&mut h, egui::Modifiers::ALT, egui::Key::Enter);
        h.run_steps(4);
        assert!(h.state().draft.starts_with("Мо’я"), "виправлено на правильний апостроф: {}", h.state().draft);
    }

    /// «?» у нижній смузі відкриває легенду значків; Esc закриває.
    #[test]
    fn the_question_mark_in_the_status_bar_opens_the_legend_of_icons() {
        let data = game("legend");
        let mut app = App::default();
        app.st.open_game(&data).unwrap();
        let mut h = harness(app);
        h.run_steps(3);
        assert!(!h.state().legend_open);
        h.get_by_label("Значки: що вони означають").click();
        h.run_steps(3);
        assert!(h.state().legend_open, "клік відкрив легенду");
        if let Ok(dir) = std::env::var("TRANSLY_SHOTS") {
            std::fs::create_dir_all(&dir).unwrap();
            h.render().unwrap().save(std::path::Path::new(&dir).join("legend.png")).unwrap();
        }
        press(&mut h, egui::Modifiers::NONE, egui::Key::Escape);
        h.run_steps(3);
        assert!(!h.state().legend_open, "Esc закрив легенду");
    }

    /// Наведення на відрізок смужки прогресу: один рядок ліворуч від смужки («Надіслано 4 148 · 4%»), без окремого вікна.
    #[test]
    fn hovering_a_progress_segment_shows_one_line_beside_the_bar() {
        let base = std::env::temp_dir().join(format!("transly-ui-progline-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let data = base.join("MyGame").join("data");
        std::fs::create_dir_all(&data).unwrap();
        std::fs::write(data.join("System.json"), r#"{"gameTitle":"G"}"#).unwrap();
        let items = serde_json::json!([null, {"id":1,"name":"A","description":"","note":"","price":1}, {"id":2,"name":"B","description":"","note":"","price":1}]);
        std::fs::write(data.join("Items.json"), items.to_string()).unwrap();
        let mut app = App::default();
        app.st.open_game(&data).unwrap();
        let r = (0..app.st.row_count(0)).find(|r| app.st.key_of(0, *r) == "[1].name").unwrap();
        app.st.submit(0, r, "Надіслано").unwrap();
        let mut h = harness(app);
        h.run_steps(4);
        let node = h.get_by_label_contains("Показати рядки: Надіслано");
        let b = node.bounding_box().unwrap();
        h.input_mut().events.push(egui::Event::PointerMoved(pos2(((b.x0 + b.x1) / 2.0) as f32, ((b.y0 + b.y1) / 2.0) as f32)));
        h.run_steps(3);
        if let Ok(dir) = std::env::var("TRANSLY_SHOTS") {
            std::fs::create_dir_all(&dir).unwrap();
            h.render().unwrap().save(std::path::Path::new(&dir).join("progress-hover.png")).unwrap();
        }
    }

    /// Єдині значки стану в таблиці й списку (`TRANSLY_SHOTS=<тека> cargo test -p transly-app status_icons_shot -- --ignored`).
    #[test]
    #[ignore]
    fn status_icons_shot() {
        let Some(dir) = std::env::var_os("TRANSLY_SHOTS").map(std::path::PathBuf::from) else { return };
        std::fs::create_dir_all(&dir).unwrap();
        let base = std::env::temp_dir().join(format!("transly-ui-icons-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let data = base.join("MyGame").join("data");
        std::fs::create_dir_all(&data).unwrap();
        std::fs::write(data.join("System.json"), r#"{"gameTitle":"G"}"#).unwrap();
        let line = |t: &str| vec![serde_json::json!({"code":101,"indent":0,"parameters":["",0,0,2,""]}), serde_json::json!({"code":401,"indent":0,"parameters":[t]})];
        let mut list: Vec<serde_json::Value> = Vec::new();
        for t in ["Without translation", "A draft line", "A sent line", "An approved line", "\\C[2]Error in codes\\C[0]", "Advice line here"] {
            list.extend(line(t));
        }
        list.push(serde_json::json!({"code":0,"indent":0,"parameters":[]}));
        let map = serde_json::json!({"displayName":"Hall","events":[null,{"id":1,"name":"e","x":1,"y":1,"pages":[{"conditions":{},"list":list}]}]});
        std::fs::write(data.join("Map001.json"), map.to_string()).unwrap();
        let mut app = App::default();
        app.st.open_game(&data).unwrap();
        let find = |app: &App, t: &str| (0..app.st.row_count(0)).find(|r| app.st.source_of(0, *r).contains(t)).unwrap();
        let (d, s, a, e, v) = (find(&app, "draft"), find(&app, "sent"), find(&app, "approved"), find(&app, "Error"), find(&app, "Advice"));
        app.st.edit(0, d, "Чернетка");
        app.st.submit(0, s, "Надіслано").unwrap();
        app.st.submit(0, a, "Вичитано").unwrap();
        app.st.approve_row(0, a).unwrap();
        app.st.edit(0, e, "Помилка у кодах");
        app.st.edit(0, v, "Порада  з подвійним пробілом");
        app.st.file = Some(0);
        app.st.row = Some(d);
        let mut h = harness(app);
        h.run_steps(6);
        h.render().unwrap().save(dir.join("status-table.png")).unwrap();
        h.state_mut().focus = true;
        h.run_steps(6);
        h.render().unwrap().save(dir.join("status-edit.png")).unwrap();
    }

    /// Опис для вікна підказки, що не вміщається в два рядки: значок збоку (гра обріже зайве) без окремого зауваження QA, а вміщений опис без значка.
    #[test]
    fn a_description_longer_than_the_help_window_gets_a_gutter_icon_and_a_qa_note() {
        let base = std::env::temp_dir().join(format!("transly-ui-helpwin-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let data = base.join("MyGame").join("data");
        std::fs::create_dir_all(&data).unwrap();
        std::fs::write(data.join("System.json"), r#"{"gameTitle":"G"}"#).unwrap();
        let items = serde_json::json!([null, {"id":1,"name":"Knife","description":"A small kitchen knife. Its modest size is balanced by speed and ease of handling.","note":"","price":1}]);
        std::fs::write(data.join("Items.json"), items.to_string()).unwrap();
        let mut app = App::default();
        app.st.open_game(&data).unwrap();
        let r = (0..app.st.row_count(0)).find(|r| app.st.key_of(0, *r) == "[1].description").unwrap();
        assert!(app.st.is_help_row(0, r), "опис предмета показується у вікні підказки");
        app.st.row = Some(r);
        app.focus = true;
        app.st.edit(0, r, "Невеликий ніж.");
        let mut h = harness(app);
        h.run_steps(6);
        assert!(h.query_by_label("Опис не вміщається у вікно підказки").is_none(), "короткий опис — без значка");
        let long = "Невеликий кухонний ніж. Свої скромні розміри він зрівноважує швидкістю та зручністю у використанні, а ще його легко тримати однією рукою в тісному проході, навіть у темряві довгої ночі.";
        h.state_mut().st.edit(0, r, long);
        h.state_mut().draft = long.to_string();
        h.run_steps(8);
        h.get_by_label("Опис не вміщається у вікно підказки");
        let t = h.state().st.target_of(0, r);
        assert!(h.state().st.issues(0, r, &t).iter().all(|i| i.key != "lines"), "про зайві рядки каже значок, окремого зауваження QA нема");
    }

    /// Картка «N зауважень до рядка» (`TRANSLY_SHOTS=<тека> cargo test -p transly-app qa_card_shot -- --ignored`).
    #[test]
    #[ignore]
    fn qa_card_shot() {
        let Some(dir) = std::env::var_os("TRANSLY_SHOTS").map(std::path::PathBuf::from) else { return };
        std::fs::create_dir_all(&dir).unwrap();
        let base = std::env::temp_dir().join(format!("transly-ui-qacard-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let data = base.join("MyGame").join("data");
        std::fs::create_dir_all(&data).unwrap();
        std::fs::write(data.join("System.json"), r#"{"gameTitle":"G"}"#).unwrap();
        let list = serde_json::json!([{"code":101,"indent":0,"parameters":["",0,0,2,""]},{"code":401,"indent":0,"parameters":["\\C[2]Very important\\C[0], and a quiet whisper."]},{"code":0,"indent":0,"parameters":[]}]);
        let map = serde_json::json!({"displayName":"Hall","events":[null,{"id":1,"name":"e","x":1,"y":1,"pages":[{"conditions":{},"list":list}]}]});
        std::fs::write(data.join("Map001.json"), map.to_string()).unwrap();
        let mut app = App::default();
        app.st.open_game(&data).unwrap();
        let r = (0..app.st.row_count(0)).find(|r| app.st.source_of(0, *r).contains("Very important")).unwrap();
        app.st.edit(0, r, "Дуже важливо і ще багато-багато зайвих слів, щоб це було сильно довше за оригінал.");
        app.st.row = Some(r);
        app.focus = true;
        let mut h = harness(app);
        h.run_steps(6);
        h.render().unwrap().save(dir.join("qa-card.png")).unwrap();
    }

    /// Коди-бабли, підкреслення й тихі рядки зауважень (`TRANSLY_SHOTS=<тека> cargo test -p transly-app qa_inline_shot -- --ignored`).
    #[test]
    #[ignore]
    fn qa_inline_shot() {
        let Some(dir) = std::env::var_os("TRANSLY_SHOTS").map(std::path::PathBuf::from) else { return };
        std::fs::create_dir_all(&dir).unwrap();
        let base = std::env::temp_dir().join(format!("transly-ui-qainline-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let data = base.join("MyGame").join("data");
        std::fs::create_dir_all(&data).unwrap();
        std::fs::write(data.join("System.json"), r#"{"gameTitle":"G"}"#).unwrap();
        let list = serde_json::json!([{"code":101,"indent":0,"parameters":["",0,0,2,""]},{"code":401,"indent":0,"parameters":["\\C[2]Very important\\C[0], and a quiet whisper. \\fbBold\\fr"]},{"code":0,"indent":0,"parameters":[]}]);
        let map = serde_json::json!({"displayName":"Hall","events":[null,{"id":1,"name":"e","x":1,"y":1,"pages":[{"conditions":{},"list":list}]}]});
        std::fs::write(data.join("Map001.json"), map.to_string()).unwrap();
        let mut app = App::default();
        app.st.open_game(&data).unwrap();
        let r = (0..app.st.row_count(0)).find(|r| app.st.source_of(0, *r).contains("Very important")).unwrap();
        app.st.edit(0, r, "\\C[2]Дуже важливо\\C[0], і тихий  шепіт м´яса \\fbжирний\\fr \\C[3 ");
        app.st.row = Some(r);
        app.focus = true;
        let mut h = harness(app);
        h.run_steps(6);
        h.render().unwrap().save(dir.join("qa-inline.png")).unwrap();
    }

    /// Опис предмета в редакторі (основа для мокапа «перенос описів»): `TRANSLY_SHOTS=<тека> cargo test -p transly-app desc_wrap_shot -- --ignored`.
    #[test]
    #[ignore]
    fn desc_wrap_shot() {
        let Some(dir) = std::env::var_os("TRANSLY_SHOTS").map(std::path::PathBuf::from) else { return };
        std::fs::create_dir_all(&dir).unwrap();
        let base = std::env::temp_dir().join(format!("transly-ui-descshot-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let data = base.join("MyGame").join("data");
        std::fs::create_dir_all(&data).unwrap();
        std::fs::write(data.join("System.json"), r#"{"gameTitle":"Termina"}"#).unwrap();
        let items = serde_json::json!([null,
            {"id":1,"name":"Kitchen Knife","description":"A small kitchen knife. Its modest size is balanced by speed and ease of handling.","note":"","price":10},
            {"id":2,"name":"Iron Axe","description":"A heavy woodcutter's axe. Slow, but it splits almost anything.","note":"","price":40}]);
        std::fs::write(data.join("Items.json"), items.to_string()).unwrap();
        let mut app = App::default();
        app.st.open_game(&data).unwrap();
        let r = (0..app.st.row_count(0)).find(|r| app.st.key_of(0, *r) == "[1].description").unwrap();
        app.st.edit(0, r, "Невеликий кухонний ніж. Свої скромні розміри він зрівноважує швидкістю та зручністю у використанні, а ще його легко тримати однією рукою в тісному проході, навіть у темряві довгої ночі.");
        app.st.row = Some(r);
        app.focus = true;
        let mut h = harness(app);
        h.run_steps(6);
        h.render().unwrap().save(dir.join("desc-wrap.png")).unwrap();
    }

    /// `\fb` (жирний) і `\fi` (курсив) — перемикачі, як у грі: перший код вмикає, другий вимикає, `\fr` скидає.
    #[test]
    fn the_bold_and_italic_switches_style_the_text_and_never_show_up_as_text() {
        let data = game("gamefont");
        let mut app = App::default();
        app.st.open_game(&data).unwrap();
        let ctx = egui::Context::default();
        let font = FontId::proportional(15.0);
        let (job, _) = app.game_layout(&ctx, r"\fbдуже важливо\fb, а це \fiшепіт\fi.", false, &font, 4.0, 300.0);
        let part = |needle: &str| job.sections.iter().find(|s| job.text[s.byte_range.clone()].contains(needle)).map(|s| s.format.clone()).unwrap();
        assert_eq!(job.text, "дуже важливо, а це шепіт.", "коди не лишилися в тексті");
        assert_eq!(part("дуже").extra_letter_spacing, crate::gameview::BOLD_SPACING, "жирний");
        assert!(!part("дуже").italics);
        assert!(part("шепіт").italics && part("шепіт").extra_letter_spacing == 0.0, "курсив");
        assert!(!part(", а це").italics && part(", а це").extra_letter_spacing == 0.0, "між кодами — звичайний текст");
        let (job, _) = app.game_layout(&ctx, r"\FB\FIразом\FRпотім", false, &font, 4.0, 300.0);
        let sec = |needle: &str| job.sections.iter().find(|s| job.text[s.byte_range.clone()].contains(needle)).map(|s| s.format.clone()).unwrap();
        assert!(sec("разом").italics && sec("разом").extra_letter_spacing > 0.0, "обидва разом");
        assert!(!sec("потім").italics && sec("потім").extra_letter_spacing == 0.0, r"\fr скидає жирний і курсив");
    }

    /// Знімок: жирний і курсив у перекладі (`TRANSLY_SHOTS=<тека> cargo test -p transly-app font_switch_shot -- --ignored`).
    #[test]
    #[ignore]
    fn font_switch_shot() {
        let Some(dir) = std::env::var_os("TRANSLY_SHOTS").map(std::path::PathBuf::from) else { return };
        std::fs::create_dir_all(&dir).unwrap();
        let base = std::env::temp_dir().join(format!("transly-ui-fbshot-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let data = base.join("MyGame").join("data");
        std::fs::create_dir_all(&data).unwrap();
        std::fs::write(data.join("System.json"), r#"{"gameTitle":"G"}"#).unwrap();
        let items = serde_json::json!([null, {"id":1,"name":"Note","description":"\\fbVery important\\fb, and this is a \\fiwhisper\\fi.","note":"","price":1}]);
        std::fs::write(data.join("Items.json"), items.to_string()).unwrap();
        let mut app = App::default();
        app.st.open_game(&data).unwrap();
        let r = (0..app.st.row_count(0)).find(|r| app.st.key_of(0, *r) == "[1].description").unwrap();
        app.st.edit(0, r, "\\fbДуже важливо\\fb, а це \\fiшепіт\\fi.");
        app.st.row = Some(r);
        app.focus = true;
        let mut h = harness(app);
        h.run_steps(6);
        h.render().unwrap().save(dir.join("font-switch.png")).unwrap();
    }

    /// Перелік підписів усіх кнопок на екранах і в меню (для наведення порядку в назвах): `TRANSLY_SHOTS=<тека> cargo test -p transly-app buttons_inventory -- --ignored`.
    #[test]
    #[ignore]
    fn buttons_inventory() {
        let Some(dir) = std::env::var_os("TRANSLY_SHOTS").map(std::path::PathBuf::from) else { return };
        std::fs::create_dir_all(&dir).unwrap();
        let mut app = construction_game("btninv");
        warm_usage(&app);
        app.st.row = Some(1);
        let mut h = harness(app);
        h.run_steps(4);
        let mut out = String::new();
        let dump = |h: &Harness<'static, App>, title: &str, out: &mut String| {
            out.push_str(&format!("## {title}\n"));
            let mut seen = std::collections::BTreeSet::new();
            for n in h.query_all(egui_kittest::kittest::By::new().role(egui::accesskit::Role::Button)) {
                let l = n.label().unwrap_or_default().to_string();
                let b = n.bounding_box().map(|r| format!("x{:.0} y{:.0}", r.x0, r.y0)).unwrap_or_default();
                if seen.insert(l.clone()) {
                    out.push_str(&format!("{b}\t{l}\n"));
                }
            }
            for n in h.query_all(egui_kittest::kittest::By::new().role(egui::accesskit::Role::CheckBox)) {
                let l = n.label().unwrap_or_default().to_string();
                if seen.insert(format!("[прапорець] {l}")) {
                    out.push_str(&format!("\t[прапорець] {l}\n"));
                }
            }
        };
        dump(&h, "Таблиця", &mut out);
        h.state_mut().focus = true;
        h.run_steps(3);
        dump(&h, "Редагування", &mut out);
        h.state_mut().focus = false;
        h.state_mut().scene_mode = true;
        h.run_steps(3);
        dump(&h, "Сцена", &mut out);
        h.state_mut().scene_mode = false;
        h.run_steps(3);
        for menu in ["Головне меню", "Меню Файл", "Меню Перехід", "Меню Вигляд", "Меню Інструменти"] {
            if h.query_by_label(menu).is_none() {
                continue;
            }
            h.get_by_label(menu).click();
            h.run_steps(3);
            dump(&h, menu, &mut out);
            press(&mut h, egui::Modifiers::NONE, egui::Key::Escape);
            h.run_steps(2);
        }
        std::fs::write(dir.join("buttons.txt"), out).unwrap();
    }

    /// Розміри й положення всіх елементів режиму редагування для аудиту відстаней: `TRANSLY_SHOTS=<тека> cargo test -p transly-app edit_geometry -- --ignored`.
    #[test]
    #[ignore]
    fn edit_geometry() {
        let Some(dir) = std::env::var_os("TRANSLY_SHOTS").map(std::path::PathBuf::from) else { return };
        std::fs::create_dir_all(&dir).unwrap();
        let mut app = construction_game("editgeo");
        warm_usage(&app);
        let ring = (0..app.st.row_count(0)).find(|r| app.st.source_of(0, *r) == "Take the ring off").unwrap();
        app.st.row = Some(ring);
        app.focus = true;
        let mut h = harness(app);
        h.state_mut().draft = "Зніми каблучку".into();
        h.state_mut().draft_for = Some((0, ring));
        h.run_steps(4);
        let mut out = String::new();
        for n in h.query_all(egui_kittest::kittest::By::new()) {
            let Some(b) = n.bounding_box() else { continue };
            let label = n.label().unwrap_or_default().to_string();
            let role = format!("{:?}", n.role());
            if b.x0 < 340.0 || b.x1 - b.x0 < 2.0 || b.y1 - b.y0 < 2.0 {
                continue;
            }
            out.push_str(&format!("{:>7.1} {:>7.1} {:>7.1} {:>7.1}  w{:>6.1} h{:>5.1}  {role:<18} {}\n", b.x0, b.y0, b.x1, b.y1, b.x1 - b.x0, b.y1 - b.y0, label.chars().take(60).collect::<String>()));
        }
        std::fs::write(dir.join("edit-geometry.txt"), out).unwrap();
        h.render().unwrap().save(dir.join("edit-geo.png")).unwrap();
    }

    /// Вибір кількох файлів у списку зліва: Ctrl-клік додає, Shift-клік бере діапазон, Ctrl+A вибирає всі, Esc знімає, правий клік діє на всі вибрані.
    #[test]
    fn several_files_can_be_selected_with_ctrl_shift_and_select_all() {
        let base = std::env::temp_dir().join(format!("transly-ui-filesel-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let data = base.join("MyGame").join("data");
        std::fs::create_dir_all(&data).unwrap();
        std::fs::write(data.join("System.json"), r#"{"gameTitle":"G"}"#).unwrap();
        for n in 1..=5 {
            let list = serde_json::json!([{"code":101,"indent":0,"parameters":["",0,0,2,""]},{"code":401,"indent":0,"parameters":[format!("Line {n}")]},{"code":0,"indent":0,"parameters":[]}]);
            let map = serde_json::json!({"displayName":format!("Мапа{n}"),"events":[null,{"id":1,"name":"e","x":1,"y":1,"pages":[{"conditions":{},"list":list}]}]});
            std::fs::write(data.join(format!("Map{n:03}.json")), map.to_string()).unwrap();
        }
        let mut app = App::default();
        app.st.open_game(&data).unwrap();
        let total = app.st.file_names().len();
        let mut h = harness(app);
        h.run_steps(4);
        let click = |h: &mut Harness<'static, App>, label: &str, mods: egui::Modifiers| {
            let p = center_of(h, label);
            h.input_mut().modifiers = mods;
            h.input_mut().events.push(egui::Event::PointerMoved(p));
            h.input_mut().events.push(egui::Event::PointerButton { pos: p, button: egui::PointerButton::Primary, pressed: true, modifiers: mods });
            h.input_mut().events.push(egui::Event::PointerButton { pos: p, button: egui::PointerButton::Primary, pressed: false, modifiers: mods });
            h.run_steps(2);
            h.input_mut().modifiers = egui::Modifiers::NONE;
        };
        let idx = |h: &Harness<'static, App>, name: &str| h.state().st.file_names().iter().position(|n| n == name).unwrap();
        let (m1, m2, m3, m4) = (idx(&h, "Map001.json"), idx(&h, "Map002.json"), idx(&h, "Map003.json"), idx(&h, "Map004.json"));
        click(&mut h, "Map001.json", egui::Modifiers::NONE);
        assert!(h.state().files_sel.is_empty() && h.state().st.file == Some(m1), "звичайний клік відкриває файл і не вибирає");
        click(&mut h, "Map003.json", egui::Modifiers::COMMAND);
        let got: Vec<usize> = h.state().files_sel.iter().copied().collect();
        assert_eq!(got, vec![m1, m3], "Ctrl-клік додає файл до відкритого");
        click(&mut h, "Map003.json", egui::Modifiers::COMMAND);
        assert_eq!(h.state().files_sel.iter().copied().collect::<Vec<_>>(), vec![m1], "повторний Ctrl-клік знімає");
        click(&mut h, "Map004.json", egui::Modifiers::SHIFT);
        assert_eq!(h.state().files_sel.iter().copied().collect::<Vec<_>>(), vec![m3, m4], "якір — останній файл, на якому був Ctrl-клік");
        click(&mut h, "Map001.json", egui::Modifiers::NONE);
        click(&mut h, "Map004.json", egui::Modifiers::SHIFT);
        assert_eq!(h.state().files_sel.iter().copied().collect::<Vec<_>>(), vec![m1, m2, m3, m4], "Shift-клік бере діапазон від якоря");
        // Esc знімає вибір, Ctrl+A вибирає всі файли
        press(&mut h, egui::Modifiers::NONE, egui::Key::Escape);
        h.run_steps(2);
        assert!(h.state().files_sel.is_empty(), "Esc знімає вибір файлів");
        press(&mut h, egui::Modifiers::COMMAND, egui::Key::A);
        h.run_steps(3);
        assert_eq!(h.state().files_sel.len(), total, "Ctrl+A вибирає всі файли");
        assert!(h.state().checked.1.is_empty(), "у списку файлів Ctrl+A не вибирає рядки");
        // правий клік по вибраному файлу — меню для всіх вибраних
        let p = center_of(&h, "Map002.json");
        h.input_mut().events.push(egui::Event::PointerMoved(p));
        h.input_mut().events.push(egui::Event::PointerButton { pos: p, button: egui::PointerButton::Secondary, pressed: true, modifiers: Default::default() });
        h.run();
        h.input_mut().events.push(egui::Event::PointerButton { pos: p, button: egui::PointerButton::Secondary, pressed: false, modifiers: Default::default() });
        h.run_steps(3);
        h.get_by_label(&format!("Вибрано файлів: {total}"));
        assert!(h.query_by_label("Показати в провіднику").is_none(), "для групи пунктів одного файлу нема");
        if let Some(dir) = std::env::var_os("TRANSLY_SHOTS").map(std::path::PathBuf::from) {
            std::fs::create_dir_all(&dir).unwrap();
            h.render().unwrap().save(dir.join("files-selected.png")).unwrap();
        }
        let _ = std::fs::remove_dir_all(&base);
    }

    /// Фон для мокапів вкладок і пошуку: багато файлів, рядки в різних станах; `TRANSLY_SHOTS=<тека> cargo test -p transly-app tabs_base_shot -- --ignored`.
    #[test]
    #[ignore]
    fn tabs_base_shot() {
        let Some(out) = std::env::var_os("TRANSLY_SHOTS").map(std::path::PathBuf::from) else { return };
        std::fs::create_dir_all(&out).unwrap();
        let base = std::env::temp_dir().join(format!("transly-ui-tabsbase-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let data = base.join("MyGame").join("data");
        std::fs::create_dir_all(&data).unwrap();
        std::fs::write(data.join("System.json"), r#"{"gameTitle":"G"}"#).unwrap();
        for (file, names) in [("Actors.json", ["Hero", "Marina"]), ("Items.json", ["Torch", "Potion"]), ("Skills.json", ["Slash", "Heal"])] {
            let list: Vec<String> = names.iter().enumerate().map(|(i, n)| format!(r#"{{"id":{},"name":"{n}","description":"","note":""}}"#, i + 1)).collect();
            std::fs::write(data.join(file), format!("[null,{}]", list.join(","))).unwrap();
        }
        let lines: [&str; 14] = ["The villager greets you at the gate.", "The villager sells fresh bread.", "The villager looks very tired today.", "The villager guards the old well.", "A villager lost a silver ring.", "Ask the villager about the harvest.", "The villager speaks of the festival.", "The villager hums an old song.", "The villager nods and smiles.", "The blacksmith hammers the red iron.", "The blacksmith needs more coal.", "Ask the blacksmith to mend your sword.", "The blacksmith wipes his brow.", "A blacksmith forged this blade."];
        for (n, title) in [(12, "Склад"), (13, "Ринок"), (14, "Кузня"), (15, "Корчма")] {
            let mut list: Vec<serde_json::Value> = Vec::new();
            for t in lines {
                list.push(serde_json::json!({"code":101,"indent":0,"parameters":["",0,0,2,""]}));
                list.push(serde_json::json!({"code":401,"indent":0,"parameters":[t]}));
            }
            list.push(serde_json::json!({"code":0,"indent":0,"parameters":[]}));
            let map = serde_json::json!({"displayName":title,"events":[null,{"id":1,"name":"e","x":1,"y":1,"pages":[{"conditions":{},"list":list}]}]});
            std::fs::write(data.join(format!("Map{n:03}.json")), map.to_string()).unwrap();
        }
        let mut app = App::default();
        app.st.open_game(&data).unwrap();
        let f = app.st.file_names().iter().position(|n| n == "Map012.json").unwrap();
        let tr = ["Селянин вітає вас біля брами.", "Селянин продає свіжий хліб.", "Селянин сьогодні дуже втомлений.", "Селянин пильнує стару криницю.", "Селянин загубив срібний перстень.", "Спитайте селянина про врожай.", "Житель розповідає про свято.", "Житель наспівує стару пісню.", "Житель киває й усміхається."];
        let rows: Vec<usize> = (0..app.st.row_count(f)).filter(|r| app.st.source_of(f, *r).contains(' ')).collect();
        for (i, r) in rows.iter().enumerate() {
            if i < tr.len() {
                match i % 4 {
                    0 => { let _ = app.st.submit(f, *r, tr[i]); let _ = app.st.approve_row(f, *r); }
                    1 => { let _ = app.st.submit(f, *r, tr[i]); }
                    _ => app.st.edit(f, *r, tr[i]),
                }
            }
        }
        app.st.file = Some(f);
        let mut h = harness(app);
        h.run_steps(8);
        h.render().unwrap().save(out.join("tabs-base.png")).unwrap();
        h.state_mut().st.file = None;
        h.run_steps(4);
        h.render().unwrap().save(out.join("tabs-nofile.png")).unwrap();
    }

    /// Знімок списку файлів зі багатьма файлами (тло для мокапа виділення файлів): `TRANSLY_SHOTS=<тека> cargo test -p transly-app files_many_shot -- --ignored`.
    #[test]
    #[ignore]
    fn files_many_shot() {
        let Some(out) = std::env::var_os("TRANSLY_SHOTS").map(std::path::PathBuf::from) else { return };
        std::fs::create_dir_all(&out).unwrap();
        let base = std::env::temp_dir().join(format!("transly-ui-filesmany-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let data = base.join("MyGame").join("data");
        std::fs::create_dir_all(&data).unwrap();
        std::fs::write(data.join("System.json"), r#"{"gameTitle":"G"}"#).unwrap();
        for (file, names) in [("Actors.json", ["Hero", "Marina"]), ("Items.json", ["Torch", "Potion"]), ("Skills.json", ["Slash", "Heal"]), ("Enemies.json", ["Rat", "Bat"])] {
            let list: Vec<String> = names.iter().enumerate().map(|(i, n)| format!(r#"{{"id":{},"name":"{n}","description":"","note":""}}"#, i + 1)).collect();
            std::fs::write(data.join(file), format!("[null,{}]", list.join(","))).unwrap();
        }
        for (n, title) in [(1, "Склад"), (2, "Ринок"), (3, "Кузня"), (4, "Корчма"), (5, "Брама"), (6, "Лабораторія")] {
            let list = serde_json::json!([{"code":101,"indent":0,"parameters":["",0,0,2,""]},{"code":401,"indent":0,"parameters":[format!("Line {n}")]},{"code":0,"indent":0,"parameters":[]}]);
            let map = serde_json::json!({"displayName":title,"events":[null,{"id":1,"name":"e","x":1,"y":1,"pages":[{"conditions":{},"list":list}]}]});
            std::fs::write(data.join(format!("Map{n:03}.json")), map.to_string()).unwrap();
        }
        let mut app = App::default();
        app.st.open_game(&data).unwrap();
        app.st.file = None;
        let mut h = harness(app);
        h.run_steps(8);
        h.render().unwrap().save(out.join("files-many.png")).unwrap();
    }

    /// Знімки способів позначити межу вікна гри: `TRANSLY_SHOTS=<тека> cargo test -p transly-app guide_style_shots -- --ignored`.
    #[test]
    #[ignore]
    fn guide_style_shots() {
        let Some(out) = std::env::var_os("TRANSLY_SHOTS").map(std::path::PathBuf::from) else { return };
        std::fs::create_dir_all(&out).unwrap();
        let base = std::env::temp_dir().join(format!("transly-ui-guides-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let root = base.join("MyGame");
        let data = root.join("data");
        std::fs::create_dir_all(&data).unwrap();
        let lines = ["\\>\\i[73]\\}ANITOR\\{\\<\n\"No one expects you to! You are a stupid fucking human after \nall!\"", "Another line"];
        let mut list: Vec<serde_json::Value> = Vec::new();
        for t in lines {
            list.push(serde_json::json!({"code":101,"indent":0,"parameters":["",0,0,2,""]}));
            list.push(serde_json::json!({"code":401,"indent":0,"parameters":[t]}));
        }
        list.push(serde_json::json!({"code":0,"indent":0,"parameters":[]}));
        let map = serde_json::json!({"displayName":"Лабораторія","events":[null,{"id":1,"name":"lab","x":1,"y":1,"pages":[{"conditions":{},"list":list}]}]});
        std::fs::write(data.join("Map134.json"), map.to_string()).unwrap();
        let mut app = App::default();
        app.st.open_game(&root).unwrap();
        app.st.file = Some(0);
        app.st.row = Some(1);
        app.draft = "\\>\\i[1005]\\}ОЗОРЕЦЬ\\{\\<\n«Та ніхто й не чекає, що ти зрозумієш! Зрештою ти тупа йобана людина, яка нічого не розуміє в цьому житті.»".into();
        app.dr = Some((0, 1));
        app.draft_for = Some((0, 1));
        app.focus = true;
        let mut h = harness(app);
        h.run_steps(6);
        for k in 0..5u8 {
            gameview::set_guide_style(k);
            h.run_steps(3);
            let img = h.render().unwrap();
            image::imageops::crop_imm(&img, 470, 125, 730, 310).to_image().save(out.join(format!("guide-{k}.png"))).unwrap();
        }
        gameview::set_guide_style(0);
    }

    /// Знімки таблиці й сцен для огляду: `TRANSLY_SHOTS=<тека> cargo test -p transly-app table_scene_shots -- --ignored`.
    #[test]
    #[ignore]
    fn table_scene_shots() {
        let Some(out) = std::env::var_os("TRANSLY_SHOTS").map(std::path::PathBuf::from) else { return };
        std::fs::create_dir_all(&out).unwrap();
        let base = std::env::temp_dir().join(format!("transly-ui-tsshots-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let root = base.join("MyGame");
        let data = root.join("data");
        std::fs::create_dir_all(&data).unwrap();
        let lines = ["You find \\c[2]Telelectroscope and a note\\c[0] in the box", "There are some documents laid out on the table", "\"Separate backup generator for the lab\"", "Sealed metal boxes.", "Sealed metal boxes.", "A sealed metal box.", "This bizarre creature is struggling against the straps", "This bizarre creature is struggling against the straps", "\\i[326] Logic", "Use \\c[2]Brain flower\\c[0]", "Search", "Leave"];
        let mut list: Vec<serde_json::Value> = Vec::new();
        for (i, t) in lines.iter().enumerate() {
            if i % 3 == 0 {
                list.push(serde_json::json!({"code":101,"indent":0,"parameters":["Face1",i % 8,0,2,"Janitor"]}));
            }
            list.push(serde_json::json!({"code":401,"indent":0,"parameters":[t]}));
            if i % 4 == 2 {
                list.push(serde_json::json!({"code":102,"indent":0,"parameters":[["Take it","Leave it"],1,0,2,0]}));
            }
        }
        list.push(serde_json::json!({"code":0,"indent":0,"parameters":[]}));
        let map = serde_json::json!({"displayName":"Лабораторія","events":[null,{"id":1,"name":"lab","x":1,"y":1,"pages":[{"conditions":{},"list":list}]},{"id":2,"name":"door","x":3,"y":1,"pages":[{"conditions":{},"list":[{"code":101,"indent":0,"parameters":["",0,0,2,""]},{"code":401,"indent":0,"parameters":["The door is locked."]},{"code":0,"indent":0,"parameters":[]}]}]}]});
        std::fs::write(data.join("Map134.json"), map.to_string()).unwrap();
        let mut app = App::default();
        app.st.open_game(&root).unwrap();
        for r in (0..app.st.row_count(0)).step_by(2) {
            let _ = app.st.submit(0, r, "Переклад цього рядка українською мовою");
        }
        app.st.file = Some(0);
        app.st.row = Some(3);
        app.compact_rows = true;
        let mut h = harness(app);
        h.run_steps(6);
        h.render().unwrap().save(out.join("ts-table.png")).unwrap();
        h.state_mut().scene_mode = true;
        h.run_steps(6);
        h.render().unwrap().save(out.join("ts-scene.png")).unwrap();
        h.state_mut().scene_mode = false;
        h.state_mut().focus = true;
        h.run_steps(6);
        h.render().unwrap().save(out.join("ts-edit.png")).unwrap();
    }

    /// Знімок найменшого вікна (1000×600) з довгою назвою проєкту: перемикач режимів видно й він на місці. `TRANSLY_SHOTS=<тека> cargo test -p transly-app small_window -- --ignored`.
    #[test]
    #[ignore]
    fn small_window_shot() {
        let Some(dir) = std::env::var_os("TRANSLY_SHOTS").map(std::path::PathBuf::from) else { return };
        std::fs::create_dir_all(&dir).unwrap();
        let data = game("small");
        let mut app = App::default();
        app.st.open_game(&data).unwrap();
        app.st.project.as_mut().unwrap().name = "Дуже-дуже довга назва проєкту, що не вміщується".into();
        app.st.project.as_mut().unwrap().settings.remove("folderName");
        app.st.row = Some(0);
        let mut h = Harness::builder().with_size(egui::vec2(1000.0, 600.0)).build_state(|ctx, app: &mut App| {
            theme::apply(ctx);
            app.frame(ctx);
        }, app);
        h.run();
        h.run();
        h.render().unwrap().save(dir.join("21-small-window.png")).unwrap();
    }

    /// Ширини рядків у egui для порівняння з веб-виміром (`TRANSLY_WIDTHS` — JSON `[[сімейство, розмір, текст], …]`).
    #[test]
    #[ignore]
    fn text_widths() {
        let Ok(cases) = std::env::var("TRANSLY_WIDTHS") else { return };
        let v: serde_json::Value = serde_json::from_str(&cases).unwrap();
        let mut h = harness(App::default());
        h.run();
        for c in v.as_array().unwrap() {
            let (fam, size, text) = (c[0].as_str().unwrap(), c[1].as_f64().unwrap() as f32, c[2].as_str().unwrap());
            let font = match fam { "mono" => mp(size), "w500" => ipw(size, 500), "w600" => ipw(size, 600), _ => ip(size) };
            let w = h.ctx.fonts(|f| f.layout_no_wrap(text.to_string(), font, egui::Color32::WHITE).size().x);
            println!("W {fam} {size} {text:?} {w:.2}");
        }
    }

    /// Знімок вікна в PNG для перевірки вигляду очима: `TRANSLY_SHOTS=<тека> cargo test -p transly-app shots -- --ignored`.
    #[test]
    #[ignore]
    fn shots() {
        let Some(dir_out) = std::env::var_os("TRANSLY_SHOTS").map(std::path::PathBuf::from) else { return };
        let dir = dir_out.clone();
        std::fs::create_dir_all(&dir).unwrap();
        let data = game("shots");
        let mut app = App::default();
        app.st.open_game(&data).unwrap();
        app.st.add_term("Hero", "Герой");
        app.st.edit(0, 0, "Герой");
        app.st.row = Some(0);
        let mut h = harness(app);
        h.run();
        h.render().unwrap().save(dir.join("table.png")).unwrap();
        h.state_mut().checked = (0, [0usize, 1].into_iter().collect());
        h.run();
        h.render().unwrap().save(dir.join("table-checked.png")).unwrap();
        h.state_mut().checked = (0, Default::default());
        h.state_mut().st.submit(0, 0, "Герой").unwrap();
        h.state_mut().st.submit(0, 0, "Воїн").unwrap();
        h.state_mut().focus = true;
        h.run();
        h.render().unwrap().save(dir.join("focus.png")).unwrap();
        h.state_mut().focus = false;
        {
            let cmd = |code: i64, p: &str| format!(r#"{{"code":{code},"indent":0,"parameters":[{p}]}}"#);
            let l = [cmd(101, r#""",0,0,2,"Оповідач""#), cmd(401, r#""The hall is silent. Dust drifts through a single shaft of light, and something shifts in the dark beyond the pillars.""#), cmd(101, r#""",0,0,2,"Марина""#), cmd(401, r#""Hello? Is someone there?""#), cmd(0, "")].join(",");
            let dir = h.state().st.dir.clone().unwrap();
            std::fs::write(dir.join("Map001.json"), format!(r#"{{"displayName":"Зал","events":[null,{{"id":1,"name":"Зал вартових","x":1,"y":1,"pages":[{{"conditions":{{}},"list":[{l}],"trigger":0}}]}}]}}"#)).unwrap();
            h.state_mut().st.open_game(&dir).unwrap();
            h.state_mut().st.file = h.state().st.file_names().iter().position(|n| n == "Map001.json");
            let fi = h.state().st.file.unwrap();
            h.state_mut().st.edit(fi, 0, "У залі тихо. Пил кружляє в єдиному промені світла, і щось ворухнулось у темряві за колонами.");
            h.state_mut().st.row = Some(0);
        }
        h.run();
        h.render().unwrap().save(dir_out.join("map.png")).unwrap();
        for (i, name) in [(1usize, "rail-rows"), (2, "rail-scenes"), (3, "rail-related")] {
            h.state_mut().rail = i;
            h.run();
            h.render().unwrap().save(dir_out.join(format!("{name}.png"))).unwrap();
        }
        h.state_mut().rail = 0;
        h.state_mut().st.row = Some(1);
        h.state_mut().scene_mode = true;
        h.run();
        h.render().unwrap().save(dir_out.join("scene.png")).unwrap();
        h.state_mut().scene_mode = false;
        {
            let fi = h.state().st.file.unwrap();
            h.state_mut().st.edit(fi, 2, "Привіт? Тут хтось є?");
            h.state_mut().st.row = Some(1);
            h.state_mut().focus = true;
            h.state_mut().rail = 1;
        }
        h.set_size(egui::vec2(1600.0, 900.0));
        h.run();
        h.render().unwrap().save(dir_out.join("edit.png")).unwrap();
        h.state_mut().focus = false;
        h.state_mut().groups_win = Some(String::new());
        h.run();
        h.render().unwrap().save(dir.join("windows.png")).unwrap();
    }

    /// Знімок, зроблений так, щоб його можна було накласти на справжній скріншот старого застосунку (1917×1198, «Редагування»).
    #[test]
    #[ignore]
    fn shot_like_reference() {
        let Some(dir_out) = std::env::var_os("TRANSLY_SHOTS").map(std::path::PathBuf::from) else { return };
        std::fs::create_dir_all(&dir_out).unwrap();
        let base = std::env::temp_dir().join(format!("transly-ui-ref-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let en = base.join("Fear & Hunger 2 Termina").join("data");
        let ru = base.join("ru").join("data");
        let pl = base.join("pl").join("data");
        for d in [&en, &ru, &pl] {
            std::fs::create_dir_all(d).unwrap();
        }
        let names = ["Caligura [right leg]", "Caligura [left leg]", "Caligura [penis]", "Caligura [torso]", "Platoon [torso]", "Platoon [cannon]", "Platoon [right arm]", "Platoon [left arm]", "Gull bro 1 [torso]", "Gull bro 1 [head]", "Gull bro 1 [right arm]", "Gull bro 1 [torso]", "Ratkin [right arm]", "Cocoon [right arm]", "Marcoh [right arm]", "Daan [right arm]"];
        let mk = |f: &dyn Fn(usize, &str) -> String| format!("[null,{}]", names.iter().enumerate().map(|(i, n)| format!(r#"{{"id":{},"name":"{}","note":"","actions":[],"traits":[]}}"#, i + 1, f(i, n))).collect::<Vec<_>>().join(","));
        std::fs::write(en.join("Enemies.json"), mk(&|_, n| n.to_string())).unwrap();
        std::fs::write(ru.join("Enemies.json"), mk(&|_, n| n.replace("Platoon", "Взвод").replace("right arm", "правая рука"))).unwrap();
        std::fs::write(pl.join("Enemies.json"), mk(&|_, n| n.replace("Platoon", "Pluton").replace("right arm", "prawa ręka"))).unwrap();
        let mut app = App::default();
        app.st.open_game(&en).unwrap();
        app.st.project.as_mut().unwrap().settings.insert("hue".into(), serde_json::json!(48));
        app.st.import_reference(&ru, "ru").unwrap();
        app.st.import_reference(&pl, "pl").unwrap();
        let tr = ["Калігура [права нога]", "Калігура [ліва нога]", "", "Калігура [торс]", "", "Звідня [гармата]", "", "", "", "", "", "", "Щуролюд [права рука]", "Кокон [права рука]", "Марко [права рука]", "Даан [права рука]"];
        for (i, t) in tr.iter().enumerate() {
            if !t.is_empty() {
                app.st.edit(0, i, t);
            }
        }
        app.st.row = Some(6);
        app.focus = true;
        app.rail = 1;
        let mut h = Harness::builder().with_size(egui::vec2(1533.6, 958.4)).with_pixels_per_point(1.25).build_state(|ctx, app: &mut App| {
            theme::apply(ctx);
            app.frame(ctx);
        }, app);
        h.run();
        h.render().unwrap().save(dir_out.join("ref-edit.png")).unwrap();
        // таблиця при масштабі 1,0 (1360×800, як макет у CSS-пікселях)
        h.state_mut().focus = false;
        h.state_mut().rail = 0;
        h.state_mut().st.row = Some(6);
        h.set_size(egui::vec2(1360.0, 800.0));
        h.run();
        h.render().unwrap().save(dir_out.join("ref-table.png")).unwrap();
    }

    /// Знімки для порівняння з веб-версією на спільних даних: `TRANSLY_FIXTURE=<тека з ParityGame і project.json> TRANSLY_SHOTS=<тека> cargo test -p transly-app parity_shots -- --ignored`.
    #[test]
    #[ignore]
    fn parity_shots() {
        let (Some(fix), Some(out)) = (std::env::var_os("TRANSLY_FIXTURE").map(std::path::PathBuf::from), std::env::var_os("TRANSLY_SHOTS").map(std::path::PathBuf::from)) else { return };
        std::fs::create_dir_all(&out).unwrap();
        let mut app = App::default();
        app.st.open_game(&fix.join("ParityGame").join("data")).unwrap();
        app.st.open_project_file(&fix.join("project.json")).unwrap();
        let names = app.st.file_names();
        let actors = names.iter().position(|n| n.starts_with("Actors")).unwrap_or(0);
        let enemies = names.iter().position(|n| n.starts_with("Enemies")).unwrap_or(0);
        let map = names.iter().position(|n| n.starts_with("Map001")).unwrap_or(0);
        app.st.file = Some(actors);
        let mut h = Harness::builder().with_size(egui::vec2(1360.0, 800.0)).build_state(|ctx, app: &mut App| {
            theme::apply(ctx);
            app.frame(ctx);
        }, app);
        let shot = |h: &mut Harness<'static, App>, n: &str| {
            h.run();
            h.render().unwrap().save(out.join(format!("{n}.png"))).unwrap();
        };
        shot(&mut h, "01-table-nosel");
        h.state_mut().st.row = Some(1);
        shot(&mut h, "02-table-row");
        h.state_mut().st.file = Some(enemies);
        h.state_mut().st.row = Some(0);
        shot(&mut h, "03-table-enemies");
        h.state_mut().checked = (enemies, [2usize].into_iter().collect());
        shot(&mut h, "04-table-checked");
        h.state_mut().checked = (enemies, Default::default());
        h.state_mut().focus = true;
        h.state_mut().rail = 1;
        shot(&mut h, "05-edit");
        h.state_mut().rail = 2;
        shot(&mut h, "06-edit-scenes");
        h.state_mut().rail = 3;
        shot(&mut h, "07-edit-related");
        h.state_mut().right_secs = [[true, false, false, false]; 2];
        shot(&mut h, "08-right-activity");
        h.state_mut().right_secs = [[false, false, true, false]; 2];
        shot(&mut h, "09-right-comments");
        // той самий рядок із записами історії й гілкою обговорення (щоб видно було самі стрічки, а не порожні стани)
        {
            let (f, r) = (h.state().st.file.unwrap_or(0), h.state().st.row.unwrap_or(0));
            let st = &mut h.state_mut().st;
            st.edit(f, r, "Селянин, перша версія");
            let _ = st.submit(f, r, "Селянин, друга версія тексту");
            st.comment(f, r, "Чи не краще «Селюк»? Тут говорить грубіший персонаж, тож варто перевірити тон.");
            let root = st.threads(f, r)[0].id.clone();
            st.reply(f, r, &root, "Перевірив: тон підходить, лишаю як є.");
            st.comment(f, r, "Друге питання про рід.");
        }
        h.state_mut().right_secs = [[true, false, false, false]; 2];
        shot(&mut h, "08b-right-activity-filled");
        h.state_mut().right_secs = [[false, false, true, false]; 2];
        shot(&mut h, "09b-right-comments-filled");
        // меню: головне (гамбургер), вкладене «Файл» і «Дії» — клік по координатах
        let click_at = |h: &mut Harness<'static, App>, x: f32, y: f32| {
            let p = pos2(x, y);
            for pressed in [true, false] {
                h.input_mut().events.push(egui::Event::PointerMoved(p));
                h.input_mut().events.push(egui::Event::PointerButton { pos: p, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE });
            }
            h.run();
            h.run();
        };
        h.state_mut().focus = false;
        h.run();
        click_at(&mut h, 50.0, 20.0);
        shot(&mut h, "13-menu-main");
        click_at(&mut h, 80.0, 62.0);
        shot(&mut h, "14-menu-file");
        press(&mut h, egui::Modifiers::NONE, egui::Key::Escape);
        h.run();
        press(&mut h, egui::Modifiers::NONE, egui::Key::Escape);
        h.run();
        click_at(&mut h, 1304.0, 20.0);
        shot(&mut h, "15-menu-actions");
        press(&mut h, egui::Modifiers::NONE, egui::Key::Escape);
        h.run();
        press(&mut h, egui::Modifiers::NONE, egui::Key::Escape);
        h.run();
        // обидві бічні колонки закрито: полотно займає все місце
        h.state_mut().right_secs = [[false; 4]; 2];
        h.state_mut().left_open = false;
        shot(&mut h, "22-columns-closed");
        h.state_mut().right_secs = [[true, false, false, false]; 2];
        h.state_mut().left_open = true;
        // клавіатурне кільце фокусу: кілька Tab у таблиці
        for _ in 0..4 {
            press(&mut h, egui::Modifiers::NONE, egui::Key::Tab);
            h.run();
        }
        shot(&mut h, "20-focus-ring");
        let p = pos2(650.0, 700.0);
        h.input_mut().events.push(egui::Event::PointerMoved(p));
        h.input_mut().events.push(egui::Event::PointerButton { pos: p, button: egui::PointerButton::Primary, pressed: true, modifiers: egui::Modifiers::NONE });
        h.run();
        // діалоги: налаштування проєкту, збірка, автозаповнення, гарячі клавіші
        h.state_mut().act_settings();
        shot(&mut h, "16-dlg-settings");
        h.state_mut().settings = None;
        h.state_mut().build_win = Some(h.state().st.build_defaults());
        shot(&mut h, "17-dlg-build");
        h.state_mut().build_win = None;
        h.state_mut().hints_open = true;
        shot(&mut h, "18-dlg-autofill");
        h.state_mut().hints_open = false;
        h.state_mut().keys_win = true;
        shot(&mut h, "19-dlg-keys");
        h.state_mut().keys_win = false;
        // глосарій у лівій панелі (таблиця, значок «Пов’язане») і з відкритою формою
        h.state_mut().focus = false;
        h.run();
        h.state_mut().rail = 3;
        shot(&mut h, "11-glossary");
        h.state_mut().gl_form = Some(glossary_panel::GlForm { qa: true, ..Default::default() });
        shot(&mut h, "12-glossary-form");
        h.state_mut().gl_form = None;
        // чипи: однакові рядки, пам'ять (із запитом), розбіжності; індекс слів будується у фоні — дамо йому час
        for _ in 0..20 {
            std::thread::sleep(std::time::Duration::from_millis(30));
            h.run();
        }
        shot(&mut h, "11b-glossary-usage");
        h.state_mut().gl_show = 3;
        shot(&mut h, "11c-glossary-rows");
        h.state_mut().gl_show = 4;
        h.state_mut().gl_query = "villager".into();
        shot(&mut h, "11d-glossary-memory");
        h.state_mut().gl_show = 5;
        h.state_mut().gl_query.clear();
        shot(&mut h, "11e-glossary-diff");
        h.state_mut().gl_show = 0;
        h.state_mut().focus = true;
        h.state_mut().rail = 1;
        // правка коментаря й порівняння версії з поточним
        {
            let (f, r) = (h.state().st.file.unwrap_or(0), h.state().st.row.unwrap_or(0));
            let id = transly_core::workflow::comment_id(&h.state().st.threads(f, r)[0].root);
            h.state_mut().cm_editing = Some(id);
            h.state_mut().cm_edit_text = "Чи не краще «Селюк»?".into();
        }
        h.state_mut().right_secs = [[false, false, true, false]; 2];
        shot(&mut h, "09c-comment-edit");
        h.state_mut().cm_editing = None;
        h.state_mut().right_secs = [[true, false, false, false]; 2];
        h.state_mut().hist_for = Some((h.state().st.file.unwrap_or(0), h.state().st.row.unwrap_or(0)));
        h.state_mut().hist_cmp.insert(0);
        h.state_mut().hist_cmp.insert(1);
        shot(&mut h, "08c-activity-compare");
        h.state_mut().hist_cmp.clear();
        h.state_mut().right_secs = [[true, false, false, false]; 2];
        h.state_mut().focus = false;
        h.state_mut().st.file = Some(map);
        h.state_mut().st.row = Some(1);
        h.state_mut().scene_mode = true;
        h.state_mut().rail = 2;
        shot(&mut h, "10-scene");
    }
}
