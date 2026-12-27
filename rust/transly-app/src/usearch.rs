//! Єдине вікно пошуку (Ctrl+K): рядки гри, код гри, терміни, пам'ять перекладів, файли й команди одним списком, фільтри, заміна в перекладах
//! і права панель перегляду. Замінило три окремі вікна («Пошук скрізь», «Знайти й замінити», «Пошук у файлах гри»). Вигляд — за затвердженим мокапом:
//! область пошуку праворуч у полі, значок «три смужки» для фільтрів, світліший підвал із шляхом і головною дією.

use super::*;
use crate::state::{SavedSearch, SearchQuery, StateFilter, UnifiedHits};
use eframe::egui::text::{LayoutJob, TextFormat};
use std::collections::HashSet;
use std::sync::Arc;
use transly_core::findreplace::search_pattern;

const WIN_W: f32 = 980.0;
const PANEL_W: f32 = 352.0;
const ROW_H: f32 = 34.0;
const GROUP_H: f32 = 28.0;
/// У групах вкладки «Усе» показується стільки збігів; решта — за посиланням «ще N ›».
const GROUP_CAP: usize = 5;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Scope {
    All,
    Rows,
    Code,
    Terms,
    Memory,
}

impl Scope {
    const LIST: [Scope; 5] = [Scope::All, Scope::Rows, Scope::Code, Scope::Terms, Scope::Memory];
    fn label(self) -> &'static str {
        match self {
            Scope::All => "Усе",
            Scope::Rows => "Рядки гри",
            Scope::Code => "Код гри",
            Scope::Terms => "Терміни",
            Scope::Memory => "Пам’ять перекладів",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum FilesScope {
    All,
    Current,
    Selected,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Pop {
    None,
    Scope,
    Filter,
    More,
    History,
}

/// Що можна вибрати в списку (позиції — у `Hits`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Item {
    File(usize),
    Row(usize),
    Code(usize),
    Term(usize),
    Mem(usize),
    Cmd(usize),
}

enum Line {
    Group(&'static str, usize, Option<(Scope, usize)>),
    Item(Item),
}

/// Стан вікна пошуку.
pub(crate) struct SearchUi {
    pub q: String,
    pub scope: Scope,
    pub case: bool,
    pub word: bool,
    pub forms: bool,
    pub src: bool,
    pub tr: bool,
    pub key: bool,
    pub files: FilesScope,
    pub state: StateFilter,
    pub preview: bool,
    pub rep: bool,
    pub repl: String,
    pub skip_approved: bool,
    /// Рядки (файл, рядок), зняті із заміни; за замовчуванням змінюються всі кандидати.
    pub unchecked: HashSet<(usize, usize)>,
    pub sel: usize,
    pop: Pop,
    want_focus: bool,
    scroll_to_sel: bool,
    cache: Option<(CacheKey, Arc<UnifiedHits>)>,
}

type CacheKey = (u64, String, bool, bool, bool, bool, bool, bool, Option<Vec<usize>>, StateFilter, bool);

impl SearchUi {
    pub(crate) fn new(q: &str) -> SearchUi {
        SearchUi {
            q: q.to_string(),
            scope: Scope::All,
            case: false,
            word: false,
            forms: false,
            src: true,
            tr: true,
            key: false,
            files: FilesScope::All,
            state: StateFilter::All,
            preview: true,
            rep: false,
            repl: String::new(),
            skip_approved: true,
            unchecked: HashSet::new(),
            sel: 0,
            pop: Pop::None,
            want_focus: true,
            scroll_to_sel: false,
            cache: None,
        }
    }
    pub(crate) fn with_scope(q: &str, scope: Scope) -> SearchUi {
        SearchUi { scope, ..SearchUi::new(q) }
    }
    pub(crate) fn with_replace() -> SearchUi {
        SearchUi { rep: true, ..SearchUi::new("") }
    }
}

fn group_count(h: &UnifiedHits, s: Scope) -> usize {
    match s {
        Scope::All => h.rows_total + h.code.len() + h.terms.len() + h.memory.len(),
        Scope::Rows => h.rows_total,
        Scope::Code => h.code.len(),
        Scope::Terms => h.terms.len(),
        Scope::Memory => h.memory.len(),
    }
}

pub(crate) fn hl_bg() -> Color32 {
    let a = accent();
    Color32::from_rgba_unmultiplied(a.r(), a.g(), a.b(), 84)
}

/// Тект в один рядок з підсвіченими збігами; довгий скорочується «…».
fn hl_galley(ui: &egui::Ui, text: &str, re: Option<&fancy_regex::Regex>, font: FontId, color: Color32, italic: bool, max_w: f32) -> Arc<egui::Galley> {
    let flat = text.replace('\n', " ");
    let mut job = LayoutJob::default();
    job.wrap.max_width = max_w.max(8.0);
    job.wrap.max_rows = 1;
    job.wrap.break_anywhere = true;
    let plain = TextFormat { font_id: font.clone(), color, italics: italic, ..Default::default() };
    let hit = TextFormat { background: hl_bg(), ..plain.clone() };
    let mut i = 0;
    if let Some(re) = re {
        for m in re.find_iter(&flat).flatten() {
            if m.start() == m.end() || m.start() < i {
                continue;
            }
            job.append(&flat[i..m.start()], 0.0, plain.clone());
            job.append(&flat[m.start()..m.end()], 0.0, hit.clone());
            i = m.end();
        }
    }
    job.append(&flat[i..], 0.0, plain);
    ui.painter().layout_job(job)
}

fn plain_galley(ui: &egui::Ui, text: &str, font: FontId, color: Color32, max_w: f32) -> Arc<egui::Galley> {
    let mut job = LayoutJob::simple_singleline(text.replace('\n', " "), font, color);
    job.wrap.max_width = max_w.max(8.0);
    job.wrap.max_rows = 1;
    job.wrap.break_anywhere = true;
    ui.painter().layout_job(job)
}

/// Квадратна кнопка-значок поля (28×28): увімкнена — тло й колір теми, як чип; `badge` — число змінених фільтрів.
fn field_icon(ui: &mut egui::Ui, name: &str, tip: &str, on: bool, badge: usize) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(28.0, 28.0), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, tip));
    if on {
        ui.painter().rect_filled(rect, CornerRadius::same(8), theme::over(BG, accent(), 0.22));
    } else if resp.hovered() {
        ui.painter().rect_filled(rect, CornerRadius::same(8), GHOST_HOVER);
    }
    icons::paint(ui, Rect::from_center_size(rect.center(), vec2(16.0, 16.0)), name, if on { accent_text() } else { MUTE });
    if badge > 0 {
        let c = pos2(rect.right() - 4.0, rect.top() + 5.0);
        ui.painter().circle_filled(c, 7.0, accent_solid());
        ui.painter().text(c, Align2::CENTER_CENTER, badge.to_string(), ip(10.0), Color32::WHITE);
    }
    resp.on_hover_text(tip)
}

/// «Aa» / «ab» усередині поля.
fn mode_toggle(ui: &mut egui::Ui, text: &str, tip: &str, on: bool) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(28.0, 24.0), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Checkbox, true, on, tip));
    if on {
        ui.painter().rect(rect, CornerRadius::same(6), theme::over(BG, accent(), 0.22), Stroke::new(1.0_f32, theme::over(BG, accent(), 0.70)), StrokeKind::Inside);
    } else if resp.hovered() {
        ui.painter().rect_filled(rect, CornerRadius::same(6), GHOST_HOVER);
    }
    ui.painter().text(rect.center(), Align2::CENTER_CENTER, text, mp(12.0), if on { Color32::WHITE } else { MUTE });
    resp.on_hover_text(tip)
}

fn vsep(ui: &mut egui::Ui) {
    let (r, _) = ui.allocate_exact_size(vec2(9.0, 16.0), Sense::hover());
    ui.painter().vline(r.center().x, r.y_range(), Stroke::new(1.0_f32, LINE));
}

/// Пункт спливного меню з віджетом (прапорець чи радіо) ліворуч.
fn menu_option(ui: &mut egui::Ui, label: &str, on: bool, radio: bool) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 28.0), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::selected(if radio { egui::WidgetType::RadioButton } else { egui::WidgetType::Checkbox }, true, on, label));
    if resp.hovered() {
        ui.painter().rect_filled(rect, CornerRadius::same(6), TREE_HOVER);
    }
    let c = pos2(rect.left() + 18.0, rect.center().y);
    if radio {
        if on {
            ui.painter().circle_filled(c, 8.0, accent_solid());
            ui.painter().circle_filled(c, 3.2, Color32::WHITE);
        } else {
            ui.painter().circle(c, 7.5, BG, Stroke::new(1.0_f32, DIM));
        }
    } else {
        layout::paint_check(ui, c, on, resp.hovered());
    }
    ui.painter().text(pos2(rect.left() + 34.0, rect.center().y), Align2::LEFT_CENTER, label, ip(12.5), TEXT);
    resp
}

fn menu_caption(ui: &mut egui::Ui, text: &str) {
    ui.add_space(6.0);
    ui.label(RichText::new(text.to_uppercase()).size(theme::snap(11.0)).color(DIM));
    ui.add_space(2.0);
}

#[derive(Default)]
struct Out {
    close: bool,
    open_row: Option<(usize, usize)>,
    open_file: Option<usize>,
    code_view: Option<(String, usize)>,
    code_row: Option<(usize, usize)>,
    cmd: Option<u8>,
    copy: Option<String>,
    message: Option<String>,
    select_rows: bool,
    mark_system: bool,
    save_search: bool,
    scope: Option<Scope>,
    apply_replace: Option<bool>,
    fill_row: Option<String>,
    term: Option<String>,
    hist_query: Option<SavedSearch>,
    system_one: Option<(usize, usize)>,
}

impl App {
    pub(crate) fn search_query_of(&self, s: &SearchUi) -> SearchQuery {
        let files = match s.files {
            FilesScope::All => None,
            FilesScope::Current => Some(self.st.file.into_iter().collect()),
            FilesScope::Selected => Some(self.files_sel.iter().copied().collect()),
        };
        SearchQuery { text: s.q.clone(), case: s.case, word: s.word, forms: s.forms, src: s.src, tr: s.tr, key: s.key, files, state: s.state }
    }

    /// Відкриває вікно пошуку з запитом (Ctrl+K, меню «Перехід»).
    pub(crate) fn open_search(&mut self, q: &str) {
        self.search_win = Some(SearchUi::new(q));
    }

    /// «Пошук у плагінах гри»: вікно з областю «Код гри» й оригіналом поточного рядка як запитом (беручи перше слово з коду, якщо це він).
    pub(crate) fn open_js_search(&mut self) {
        let q = self.st.file.zip(self.st.row).map(|(f, r)| self.st.source_of(f, r)).unwrap_or_default();
        let q = q.lines().next().unwrap_or("").trim().to_string();
        self.search_win = Some(SearchUi::with_scope(&q, Scope::Code));
    }

    /// «Знайти й замінити»: вікно з відкритим рядком заміни.
    pub(crate) fn open_replace(&mut self) {
        self.search_win = Some(SearchUi::with_replace());
    }

    fn remember_query(&mut self, q: &str) {
        let q = q.trim();
        if q.is_empty() || q.starts_with('>') {
            return;
        }
        self.search_history.retain(|x| x != q);
        self.search_history.insert(0, q.to_string());
        self.search_history.truncate(12);
    }

    fn compute_hits(&self, s: &mut SearchUi) -> Arc<UnifiedHits> {
        let q = self.search_query_of(s);
        let with_code = matches!(s.scope, Scope::All | Scope::Code) && q.text.trim().chars().count() >= 2 && !q.text.trim_start().starts_with('>');
        let key: CacheKey = (self.st.rev, q.text.clone(), q.case, q.word, q.forms, q.src, q.tr, q.key, q.files.clone(), q.state, with_code);
        if let Some((k, h)) = &s.cache {
            if *k == key {
                return h.clone();
            }
        }
        let only_cmds = q.text.trim_start().starts_with('>');
        let h = Arc::new(if only_cmds { UnifiedHits::default() } else { self.st.search_unified(&q, with_code) });
        s.cache = Some((key, h.clone()));
        h
    }

    /// Команди палітри, що підходять до запиту (порожній запит — найуживаніші; `>` — лише команди).
    fn palette_matches(&self, q: &str) -> Vec<usize> {
        let opened = self.st.is_open();
        let only = q.trim_start().starts_with('>');
        let cq = q.trim_start().trim_start_matches('>').trim().to_lowercase();
        if cq.is_empty() && !only {
            if !q.trim().is_empty() {
                return Vec::new();
            }
            return [0u8, 4, 5, 11, 2, 18].iter().filter_map(|id| PALETTE_COMMANDS.iter().position(|c| c.2 == *id)).filter(|i| opened || PALETTE_COMMANDS[*i].2 == 1).collect();
        }
        PALETTE_COMMANDS.iter().enumerate().filter(|(_, (t, _, id))| (opened || *id == 1) && t.to_lowercase().contains(&cq)).map(|(i, _)| i).collect()
    }

    /// Рядки списку: групи й збіги за областю (`Усе` — до п'яти на групу з посиланням «ще N ›»).
    fn search_lines(&self, s: &SearchUi, h: &UnifiedHits, cmds: &[usize]) -> Vec<Line> {
        let mut lines = Vec::new();
        let all = s.scope == Scope::All;
        let cap = |n: usize| if all { n.min(GROUP_CAP) } else { n };
        let only_cmds = s.q.trim_start().starts_with('>');
        if all || only_cmds {
            let files: Vec<(usize, String)> = if s.q.trim().is_empty() { self.st.file_names().into_iter().enumerate().take(8).collect() } else { h.files.clone() };
            if !only_cmds && !files.is_empty() {
                lines.push(Line::Group("Файли", files.len(), None));
                for (i, _) in files.iter().enumerate() {
                    lines.push(Line::Item(Item::File(i)));
                }
            }
        }
        let group = |lines: &mut Vec<Line>, title: &'static str, total: usize, kind: Scope, mk: &dyn Fn(usize) -> Item| {
            if total == 0 || (!all && kind != s.scope) {
                return;
            }
            let shown = cap(total);
            lines.push(Line::Group(title, total, (all && total > shown).then_some((kind, total - shown))));
            for i in 0..shown {
                lines.push(Line::Item(mk(i)));
            }
        };
        if !only_cmds {
            group(&mut lines, "Рядки гри", h.rows_total.min(h.rows.len()), Scope::Rows, &Item::Row);
            group(&mut lines, "Код і дані гри (лише читання)", h.code.len(), Scope::Code, &Item::Code);
            group(&mut lines, "Терміни", h.terms.len(), Scope::Terms, &Item::Term);
            group(&mut lines, "Пам’ять перекладів", h.memory.len(), Scope::Memory, &Item::Mem);
        }
        if (all || only_cmds) && !cmds.is_empty() {
            lines.push(Line::Group("Команди", cmds.len(), None));
            for i in 0..cmds.len() {
                lines.push(Line::Item(Item::Cmd(i)));
            }
        }
        lines
    }

    /// Вікно єдиного пошуку.
    pub(crate) fn search_window(&mut self, ctx: &egui::Context) {
        let Some(mut s) = self.search_win.take() else { return };
        let mut out = Out::default();
        let hits = self.compute_hits(&mut s);
        let cmds = self.palette_matches(&s.q);
        let lines = self.search_lines(&s, &hits, &cmds);
        let items: Vec<Item> = lines.iter().filter_map(|l| if let Line::Item(i) = l { Some(*i) } else { None }).collect();
        // клавіші: стрілки рухають вибір до того, як поле їх з'їсть
        // Alt+Enter перевіряється раніше за Enter: звичайний Enter збігається й із ним
        let alt_enter = ctx.input_mut(|i| i.consume_key(egui::Modifiers::ALT, egui::Key::Enter));
        let (down, up, enter, esc, ctrl_h) = ctx.input_mut(|i| {
            (
                i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown),
                i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp),
                i.consume_key(egui::Modifiers::NONE, egui::Key::Enter),
                i.consume_key(egui::Modifiers::NONE, egui::Key::Escape),
                i.consume_key(egui::Modifiers::COMMAND, egui::Key::H),
            )
        });
        let n = items.len();
        if n > 0 {
            if down {
                s.sel = (s.sel + 1) % n;
                s.scroll_to_sel = true;
            }
            if up {
                s.sel = (s.sel + n - 1) % n;
                s.scroll_to_sel = true;
            }
        }
        s.sel = s.sel.min(n.saturating_sub(1));
        if ctrl_h {
            s.rep = !s.rep;
        }
        if esc {
            if s.pop != Pop::None {
                s.pop = Pop::None;
            } else {
                out.close = true;
            }
        }
        let re: Option<fancy_regex::Regex> = (!s.q.trim().is_empty() && !s.q.trim_start().starts_with('>')).then(|| search_pattern(s.q.trim(), s.word, s.case, s.forms));
        let query = self.search_query_of(&s);
        let repl_rows = if s.rep && !s.q.trim().is_empty() { self.st.replace_candidates(&query, &s.repl) } else { Vec::new() };
        let screen = ctx.screen_rect();
        let h_win = (screen.height() - 88.0).clamp(420.0, 712.0);
        let w_win = (screen.width() - 40.0).clamp(640.0, WIN_W);
        let selected = items.get(s.sel).copied();
        let files_names = self.st.file_names();
        // затемнення всього, що під вікном (як у мокапі); клік по ньому закриває меню чи вікно
        let scrim = egui::Area::new(egui::Id::new("usearch-scrim")).order(egui::Order::Foreground).fixed_pos(screen.min).interactable(true).show(ctx, |ui| {
            let (rect, resp) = ui.allocate_exact_size(screen.size(), Sense::click());
            ui.painter().rect_filled(rect, CornerRadius::ZERO, Color32::from_rgba_unmultiplied(SCRIM.r(), SCRIM.g(), SCRIM.b(), 153));
            resp
        });
        if scrim.inner.clicked() {
            if s.pop != Pop::None {
                s.pop = Pop::None;
            } else {
                out.close = true;
            }
        }
        let frame = egui::Frame::new().fill(BG).stroke(Stroke::new(1.0_f32, LINE)).corner_radius(CornerRadius::same(R3)).shadow(ctx.style().visuals.popup_shadow);
        let win = egui::Window::new("Пошук").title_bar(false).anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0)).fixed_size(vec2(w_win, h_win)).frame(frame).order(egui::Order::Tooltip).show(ctx, |ui| {
            ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
            ui.set_min_size(vec2(w_win, h_win));
            ui.set_max_size(vec2(w_win, h_win));
            ui.add_space(12.0);
            // --- поле запиту ---
            egui::Frame::new().inner_margin(egui::Margin::symmetric(16, 0)).show(ui, |ui| {
                let focused_color = if s.want_focus || ctx.memory(|m| m.focused() == Some(egui::Id::new("usearch-q"))) { accent() } else { theme::EDGE };
                egui::Frame::new().fill(BG).stroke(Stroke::new(1.0_f32, focused_color)).corner_radius(CornerRadius::same(R2)).inner_margin(egui::Margin { left: 12, right: 6, top: 0, bottom: 0 }).show(ui, |ui| {
                    ui.set_height(34.0);
                    let scope_label = format!("{}  {}", s.scope.label(), group_count(&hits, s.scope));
                    let sg = ui.painter().layout_no_wrap(scope_label.clone(), ip(12.5), TEXT);
                    let right_w = sg.size().x + 30.0 + 9.0 + 56.0 + 9.0 + 4.0 * 28.0 + 3.0 * 4.0 + 8.0;
                    ui.horizontal_centered(|ui| {
                        icons::paint(ui, Rect::from_center_size(ui.cursor().min + vec2(8.0, 17.0), vec2(16.0, 16.0)), "search", MUTE);
                        ui.add_space(24.0);
                        let w = (ui.available_width() - right_w).max(80.0);
                        let te = ui.add(egui::TextEdit::singleline(&mut s.q).id(egui::Id::new("usearch-q")).frame(false).font(ip(14.0)).hint_text(theme::hint("Що шукати (> — лише команди)")).desired_width(w).vertical_align(egui::Align::Center));
                        te.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::TextEdit, true, "Що шукати"));
                        if s.want_focus {
                            te.request_focus();
                            s.want_focus = false;
                        }
                        if te.changed() {
                            s.sel = 0;
                            s.scroll_to_sel = true;
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.spacing_mut().item_spacing.x = 4.0;
                            if field_icon(ui, "dots", "Інші дії", s.pop == Pop::More, 0).clicked() {
                                s.pop = if s.pop == Pop::More { Pop::None } else { Pop::More };
                            }
                            if field_icon(ui, "swap", "Заміна (Ctrl+H)", s.rep, 0).clicked() {
                                s.rep = !s.rep;
                            }
                            let nf = (s.files != FilesScope::All) as usize + (s.state != StateFilter::All) as usize + (!(s.src && s.tr && !s.key)) as usize + s.forms as usize;
                            if field_icon(ui, "filter-lines", "Фільтри: де шукати, файли, стан рядка", s.pop == Pop::Filter || nf > 0, nf).clicked() {
                                s.pop = if s.pop == Pop::Filter { Pop::None } else { Pop::Filter };
                            }
                            if field_icon(ui, "eye", "Перегляд оригіналу й перекладу", s.preview, 0).clicked() {
                                s.preview = !s.preview;
                            }
                            vsep(ui);
                            if mode_toggle(ui, "ab", "Лише ціле слово", s.word).clicked() {
                                s.word = !s.word;
                            }
                            if mode_toggle(ui, "Aa", "Враховувати регістр", s.case).clicked() {
                                s.case = !s.case;
                            }
                            vsep(ui);
                            let (rect, resp) = ui.allocate_exact_size(vec2(sg.size().x + 30.0, 28.0), Sense::click());
                            resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, "Область пошуку"));
                            if resp.hovered() || s.pop == Pop::Scope {
                                ui.painter().rect_filled(rect, CornerRadius::same(6), GHOST_HOVER);
                            }
                            ui.painter().galley(pos2(rect.left() + 8.0, rect.center().y - sg.size().y / 2.0), sg.clone(), TEXT);
                            icons::paint(ui, Rect::from_center_size(pos2(rect.right() - 12.0, rect.center().y), vec2(12.0, 12.0)), "caret", MUTE);
                            if resp.clicked() {
                                s.pop = if s.pop == Pop::Scope { Pop::None } else { Pop::Scope };
                            }
                            // розташування кнопок для спливних меню
                            ui.memory_mut(|m| m.data.insert_temp(egui::Id::new("usearch-scope-rect"), rect));
                        });
                    });
                });
            });
            // --- рядок заміни ---
            if s.rep {
                ui.add_space(8.0);
                egui::Frame::new().inner_margin(egui::Margin::symmetric(16, 0)).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 12.0;
                        let cands: Vec<&state::ReplaceRow> = repl_rows.iter().filter(|r| !(s.skip_approved && r.approved)).collect();
                        let chosen = cands.iter().filter(|r| !s.unchecked.contains(&(r.file, r.row))).count();
                        let right = 8.0 + 150.0 + 12.0 + 140.0 + 12.0 + 150.0;
                        let w = (ui.available_width() - right).max(160.0);
                        stshell::input(ui, &mut s.repl, "Чим замінити (можна нічого)", w);
                        stshell::check(ui, &mut s.skip_approved, "Без вичитаних");
                        if ui.add_enabled(chosen > 0, egui::Button::new(format!("Замінити вибрані ({chosen})")).min_size(vec2(0.0, 28.0))).clicked() {
                            out.apply_replace = Some(false);
                        }
                        if ui.add_enabled(!cands.is_empty(), egui::Button::new(RichText::new(format!("Замінити все ({})", cands.len())).color(Color32::WHITE)).fill(accent_solid()).min_size(vec2(0.0, 28.0))).clicked() {
                            out.apply_replace = Some(true);
                        }
                    });
                });
            }
            ui.add_space(8.0);
            // --- список і права панель ---
            let body_h = ui.available_height() - 40.0;
            let (full, _) = ui.allocate_exact_size(vec2(w_win, body_h), Sense::hover());
            let panel_w = if s.preview { PANEL_W.min(w_win * 0.4) } else { 0.0 };
            let list_rect = Rect::from_min_max(full.min, pos2(full.right() - panel_w, full.bottom()));
            let mut lui = ui.new_child(egui::UiBuilder::new().max_rect(list_rect).layout(egui::Layout::top_down(egui::Align::Min)));
            self.search_list(&mut lui, &mut s, &mut out, &lines, &items, &hits, &cmds, &repl_rows, re.as_ref(), &files_names);
            if panel_w > 0.0 {
                let prect = Rect::from_min_max(pos2(full.right() - panel_w, full.top()), full.max);
                ui.painter().vline(prect.left(), prect.y_range(), Stroke::new(1.0_f32, LINE));
                let mut pui = ui.new_child(egui::UiBuilder::new().max_rect(prect.shrink2(vec2(0.0, 0.0))).layout(egui::Layout::top_down(egui::Align::Min)));
                self.search_panel(&mut pui, &mut s, &mut out, selected, &hits, &cmds, re.as_ref(), &files_names);
            }
            // --- підвал ---
            let (frect, _) = ui.allocate_exact_size(vec2(w_win, 40.0), Sense::hover());
            ui.painter().rect_filled(frect, CornerRadius { nw: 0, ne: 0, sw: R3, se: R3 }, SEARCH_FOOT);
            ui.painter().hline(frect.x_range(), frect.top(), Stroke::new(1.0_f32, LINE));
            let (info, action, act_item) = self.search_footer(selected, &hits, &cmds, &files_names);
            let ag = ui.painter().layout_no_wrap(action.to_string(), ip(12.5), accent_text());
            let kg = ui.painter().layout_no_wrap("Enter".to_string(), mp(11.0), MUTE);
            let right_w = ag.size().x + 8.0 + kg.size().x + 12.0;
            let ig = plain_galley(ui, &info, ip(12.5), MUTE, frect.width() - right_w - 48.0);
            ui.painter().galley(pos2(frect.left() + 16.0, frect.center().y - ig.size().y / 2.0), ig, MUTE);
            let ax = frect.right() - 16.0 - right_w;
            let ar = Rect::from_min_size(pos2(ax - 4.0, frect.top() + 6.0), vec2(right_w + 8.0, 28.0));
            let aresp = ui.interact(ar, egui::Id::new("usearch-action"), if act_item.is_some() { Sense::click() } else { Sense::hover() });
            aresp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, act_item.is_some(), action));
            if act_item.is_some() {
                ui.painter().galley(pos2(ax, frect.center().y - ag.size().y / 2.0), ag.clone(), accent_text());
                let kr = Rect::from_min_size(pos2(ax + ag.size().x + 8.0, frect.center().y - 9.0), vec2(kg.size().x + 10.0, 18.0));
                ui.painter().rect(kr, CornerRadius::same(4), DIALOG_BG, Stroke::new(1.0_f32, theme::EDGE), StrokeKind::Inside);
                ui.painter().galley(pos2(kr.left() + 5.0, kr.center().y - kg.size().y / 2.0), kg, MUTE);
            }
            if aresp.clicked() {
                if let Some(it) = act_item {
                    self.search_pick(&mut s, &mut out, it, &hits, &cmds);
                }
            }
        });
        let win_rect = win.as_ref().map(|w| w.response.rect);
        // --- спливні меню ---
        let scope_rect: Option<Rect> = ctx.memory(|m| m.data.get_temp(egui::Id::new("usearch-scope-rect")));
        let mut pop_rect: Option<Rect> = None;
        if let (Some(sr), Some(wr)) = (scope_rect, win_rect) {
            match s.pop {
                Pop::Scope => {
                    let r = egui::Area::new(egui::Id::new("usearch-pop-scope")).order(egui::Order::Tooltip).fixed_pos(pos2(sr.right() - 240.0, sr.bottom() + 6.0)).show(ctx, |ui| {
                        egui::Frame::new().fill(DIALOG_BG).stroke(Stroke::new(1.0_f32, theme::EDGE)).corner_radius(CornerRadius::same(10)).shadow(ctx.style().visuals.popup_shadow).inner_margin(egui::Margin::same(6)).show(ui, |ui| {
                            ui.set_width(240.0);
                            ui.spacing_mut().item_spacing = vec2(0.0, 2.0);
                            for sc in Scope::LIST {
                                let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::click());
                                resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, true, s.scope == sc, sc.label()));
                                let on = s.scope == sc;
                                if on {
                                    ui.painter().rect(rect, CornerRadius::same(R2), theme::sel_use(), Stroke::new(1.0_f32, accent_ring()), StrokeKind::Inside);
                                } else if resp.hovered() {
                                    ui.painter().rect_filled(rect, CornerRadius::same(R2), TREE_HOVER);
                                }
                                ui.painter().text(pos2(rect.left() + 12.0, rect.center().y), Align2::LEFT_CENTER, sc.label(), ip(12.5), if on { Color32::WHITE } else { TEXT });
                                ui.painter().text(pos2(rect.right() - 12.0, rect.center().y), Align2::RIGHT_CENTER, group_count(&hits, sc).to_string(), ip(12.5), if on { Color32::WHITE } else { DIM });
                                if resp.clicked() {
                                    s.scope = sc;
                                    s.sel = 0;
                                    s.pop = Pop::None;
                                    s.scroll_to_sel = true;
                                }
                            }
                        });
                    });
                    pop_rect = Some(r.response.rect);
                }
                Pop::Filter => {
                    let r = egui::Area::new(egui::Id::new("usearch-pop-filter")).order(egui::Order::Tooltip).fixed_pos(pos2(wr.right() - 296.0, sr.bottom() + 6.0)).show(ctx, |ui| {
                        egui::Frame::new().fill(DIALOG_BG).stroke(Stroke::new(1.0_f32, theme::EDGE)).corner_radius(CornerRadius::same(R2)).shadow(ctx.style().visuals.popup_shadow).inner_margin(egui::Margin::same(4)).show(ui, |ui| {
                            ui.set_width(280.0);
                            ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
                            egui::ScrollArea::vertical().max_height((h_win - 100.0).max(200.0)).show(ui, |ui| {
                                menu_caption(ui, "Де шукати");
                                for (label, which) in [("Оригінал", 0), ("Переклад", 1), ("Ключі й шляхи", 2)] {
                                    let on = [s.src, s.tr, s.key][which];
                                    if menu_option(ui, label, on, false).clicked() {
                                        match which {
                                            0 => s.src = !s.src,
                                            1 => s.tr = !s.tr,
                                            _ => s.key = !s.key,
                                        }
                                        if !(s.src || s.tr || s.key) {
                                            s.src = true;
                                        }
                                        s.sel = 0;
                                    }
                                }
                                menu_caption(ui, "Файли");
                                let cur = self.st.file.and_then(|f| files_names.get(f)).cloned().unwrap_or_else(|| "—".into());
                                let mut opts = vec![("Усі файли".to_string(), FilesScope::All), (format!("Поточний: {cur}"), FilesScope::Current)];
                                if !self.files_sel.is_empty() {
                                    opts.push((format!("Вибрані ({})", self.files_sel.len()), FilesScope::Selected));
                                }
                                for (label, fs) in opts {
                                    if menu_option(ui, &label, s.files == fs, true).clicked() {
                                        s.files = fs;
                                        s.sel = 0;
                                    }
                                }
                                menu_caption(ui, "Стан рядка");
                                for st in StateFilter::ALL {
                                    if menu_option(ui, st.label(), s.state == st, true).clicked() {
                                        s.state = st;
                                        s.sel = 0;
                                    }
                                }
                                menu_sep(ui);
                                if menu_option(ui, "Усі форми слова", s.forms, false).clicked() {
                                    s.forms = !s.forms;
                                    s.sel = 0;
                                }
                            });
                        });
                    });
                    pop_rect = Some(r.response.rect);
                }
                Pop::More | Pop::History => {
                    let r = egui::Area::new(egui::Id::new("usearch-pop-more")).order(egui::Order::Tooltip).fixed_pos(pos2(wr.right() - 300.0, sr.bottom() + 6.0)).show(ctx, |ui| {
                        egui::Frame::new().fill(DIALOG_BG).stroke(Stroke::new(1.0_f32, theme::EDGE)).corner_radius(CornerRadius::same(R2)).shadow(ctx.style().visuals.popup_shadow).inner_margin(egui::Margin::same(4)).show(ui, |ui| {
                            ui.set_width(280.0);
                            menu_style(ui);
                            ui.set_min_width(280.0);
                            if s.pop == Pop::More {
                                let rows_found = hits.rows_total > 0;
                                if mi(ui, "Виділити знайдені рядки", rows_found).on_hover_text("Виділяє знайдені рядки у списку рядків (в межах одного файлу), щоб працювати з ними разом").clicked() {
                                    out.select_rows = true;
                                }
                                if mi(ui, "Позначити порожні рядки системними", rows_found).clicked() {
                                    out.mark_system = true;
                                }
                                if mi(ui, "Копіювати все з контекстом", !hits.rows.is_empty() || !hits.code.is_empty()).clicked() {
                                    out.copy = Some(copy_all_text(&hits));
                                    out.message = Some(format!("Скопійовано збігів: {}", hits.rows.len() + hits.code.len()));
                                    s.pop = Pop::None;
                                }
                                menu_sep(ui);
                                if mi(ui, "Зберегти пошук", !s.q.trim().is_empty()).clicked() {
                                    out.save_search = true;
                                    s.pop = Pop::None;
                                }
                                if mi(ui, "Історія й збережені…", true).clicked() {
                                    s.pop = Pop::History;
                                }
                            } else {
                                let saved = self.st.saved_searches();
                                ui.label(RichText::new("ОСТАННІ").size(theme::snap(11.0)).color(DIM));
                                if self.search_history.is_empty() {
                                    ui.label(RichText::new("Поки порожньо").color(MUTE));
                                }
                                for q in self.search_history.clone() {
                                    if mi(ui, &q, true).clicked() {
                                        out.hist_query = Some(SavedSearch { text: q, case: false, word: false, forms: false });
                                    }
                                }
                                menu_sep(ui);
                                ui.label(RichText::new("ЗБЕРЕЖЕНІ").size(theme::snap(11.0)).color(DIM));
                                if saved.is_empty() {
                                    ui.label(RichText::new("Нема збережених").color(MUTE));
                                }
                                for sv in saved {
                                    if mi(ui, &sv.text, true).clicked() {
                                        out.hist_query = Some(sv);
                                    }
                                }
                            }
                        });
                    });
                    pop_rect = Some(r.response.rect);
                }
                Pop::None => {}
            }
        }
        // клік поза меню закриває його
        if s.pop != Pop::None {
            let pressed = ctx.input(|i| i.pointer.any_pressed());
            if pressed {
                let p = ctx.input(|i| i.pointer.interact_pos()).unwrap_or(egui::Pos2::ZERO);
                let on_btn = win_rect.is_some_and(|wr| Rect::from_min_size(wr.min + vec2(wr.width() - 260.0, 8.0), vec2(250.0, 56.0)).contains(p));
                if !pop_rect.is_some_and(|r| r.contains(p)) && !on_btn {
                    s.pop = Pop::None;
                }
            }
        }
        // вибір клавіатурою
        if enter && n > 0 && s.pop == Pop::None {
            if let Some(it) = selected {
                self.search_pick(&mut s, &mut out, it, &hits, &cmds);
            }
        }
        if alt_enter {
            if let Some(Item::Row(i)) = selected {
                if let Some(r) = hits.rows.get(i) {
                    out.system_one = Some((r.file, r.row));
                }
            }
        }
        self.search_finish(ctx, s, out, &hits, &repl_rows);
    }

    fn search_footer(&self, selected: Option<Item>, h: &UnifiedHits, cmds: &[usize], names: &[String]) -> (String, &'static str, Option<Item>) {
        match selected {
            Some(Item::Row(i)) => {
                let r = &h.rows[i];
                let st = if r.system { "системний" } else { status_label(r.status) };
                (format!("{} › {} · {}", r.file_name, r.key, st), "Відкрити в редагуванні", selected)
            }
            Some(Item::Code(i)) => (format!("{} · лише читання", code_place(&h.code[i])), if h.code[i].line > 0 { "Відкрити в переглядачі" } else { "Копіювати з контекстом" }, selected),
            Some(Item::Term(_)) => ("Запис глосарія".into(), "Відкрити в глосарії", selected),
            Some(Item::Mem(i)) => (format!("Пам’ять перекладів · збіг {}%", h.memory[i].score), "Підставити в рядок", selected),
            Some(Item::File(i)) => (names.get(self.file_index_of(h, i)).cloned().unwrap_or_default(), "Відкрити файл", selected),
            Some(Item::Cmd(i)) => (PALETTE_COMMANDS[cmds[i]].0.to_string(), "Виконати", selected),
            None => ("Enter — відкрити · ↑ ↓ — перейти · Esc — закрити".into(), "", None),
        }
    }

    /// Номер файлу проєкту для `i`-го пункту групи «Файли».
    fn file_index_of(&self, h: &UnifiedHits, i: usize) -> usize {
        h.files.get(i).map(|f| f.0).unwrap_or(i)
    }

    /// Дія над вибраним пунктом (Enter, клік по кнопці підвалу чи подвійний клік).
    fn search_pick(&self, s: &mut SearchUi, out: &mut Out, it: Item, h: &UnifiedHits, cmds: &[usize]) {
        match it {
            Item::File(i) => {
                out.open_file = Some(if s.q.trim().is_empty() { i } else { self.file_index_of(h, i) });
                out.close = true;
            }
            Item::Row(i) => {
                if let Some(r) = h.rows.get(i) {
                    out.open_row = Some((r.file, r.row));
                    out.close = true;
                }
            }
            Item::Code(i) => {
                if let Some(c) = h.code.get(i) {
                    if c.line > 0 {
                        // збіг у js: відкриваємо переглядач коду на цьому рядку
                        out.code_view = Some((c.file.clone(), c.line));
                        out.close = true;
                    } else {
                        out.copy = Some(format!("=== {}\n{}\n", code_place(c), c.context));
                        out.message = Some(format!("Скопійовано: {}", code_place(c)));
                    }
                }
            }
            Item::Term(i) => {
                if let Some((en, _)) = h.terms.get(i) {
                    out.term = Some(en.clone());
                    out.close = true;
                }
            }
            Item::Mem(i) => {
                if let Some(m) = h.memory.get(i) {
                    out.fill_row = Some(m.target.clone());
                }
            }
            Item::Cmd(i) => {
                if let Some(c) = cmds.get(i) {
                    out.cmd = Some(PALETTE_COMMANDS[*c].2);
                    out.close = true;
                }
            }
        }
        let _ = s;
    }

    #[allow(clippy::too_many_arguments)]
    fn search_list(&self, ui: &mut egui::Ui, s: &mut SearchUi, out: &mut Out, lines: &[Line], items: &[Item], h: &UnifiedHits, cmds: &[usize], repl: &[state::ReplaceRow], re: Option<&fancy_regex::Regex>, names: &[String]) {
        let heights: Vec<f32> = lines.iter().map(|l| if matches!(l, Line::Group(..)) { GROUP_H } else { ROW_H }).collect();
        let total: f32 = heights.iter().sum::<f32>() + 8.0;
        let mut ys = Vec::with_capacity(lines.len());
        let mut y = 4.0;
        for hgt in &heights {
            ys.push(y);
            y += hgt;
        }
        let sel_item = items.get(s.sel).copied();
        let mut scroll_rect: Option<(f32, f32)> = None;
        if s.scroll_to_sel {
            if let Some(si) = sel_item {
                if let Some(li) = lines.iter().position(|l| matches!(l, Line::Item(i) if *i == si)) {
                    scroll_rect = Some((ys[li], ys[li] + ROW_H));
                }
            }
        }
        if lines.is_empty() {
            let q = s.q.trim();
            let msg = if q.is_empty() { "Введіть запит" } else { "Нічого не знайдено. Спробуйте «Усі форми слова» у фільтрах або іншу область." };
            ui.add_space(48.0);
            ui.vertical_centered(|ui| ui.label(RichText::new(msg).color(MUTE)));
            return;
        }
        // вибраний рядок у координатах вмісту: від нього риски бігунка розходяться, а подвійний клік по смузі повертає до нього
        let sel_range = sel_item.and_then(|si| lines.iter().position(|l| matches!(l, Line::Item(i) if *i == si))).map(|li| (ys[li], ys[li] + ROW_H));
        let area = egui::ScrollArea::vertical().id_salt("usearch-list").auto_shrink([false, false]).show_viewport(ui, |ui, vp| {
            ui.set_height(total);
            let left = ui.min_rect().left();
            let width = ui.available_width();
            if let Some((y0, y1)) = scroll_rect {
                ui.scroll_to_rect(Rect::from_min_max(pos2(left, ui.min_rect().top() + y0), pos2(left + width, ui.min_rect().top() + y1)), None);
                s.scroll_to_sel = false;
            }
            let top = ui.min_rect().top();
            let mut zebra = 0usize;
            for (li, line) in lines.iter().enumerate() {
                let (y0, hgt) = (ys[li], heights[li]);
                match line {
                    Line::Group(..) => zebra = 0,
                    Line::Item(_) => zebra += 1,
                }
                if y0 + hgt < vp.top() - 40.0 || y0 > vp.bottom() + 40.0 {
                    continue;
                }
                let rect = Rect::from_min_size(pos2(left + 8.0, top + y0), vec2(width - 16.0, hgt));
                match line {
                    Line::Group(title, count, more) => {
                        ui.painter().text(pos2(rect.left() + 8.0, rect.center().y + 4.0), Align2::LEFT_CENTER, title.to_uppercase(), ipw(11.0, 600), DIM);
                        let tg = ui.painter().layout_no_wrap(title.to_uppercase(), ipw(11.0, 600), DIM);
                        ui.painter().text(pos2(rect.left() + 8.0 + tg.size().x + 10.0, rect.center().y + 4.0), Align2::LEFT_CENTER, count.to_string(), ip(11.0), DIM);
                        if let Some((kind, hidden)) = more {
                            let label = format!("ще {hidden} ›");
                            let g = ui.painter().layout_no_wrap(label.clone(), ip(12.0), accent_text());
                            let r = Rect::from_min_size(pos2(rect.right() - 8.0 - g.size().x, rect.center().y - 6.0), vec2(g.size().x, 20.0));
                            let resp = ui.interact(r, egui::Id::new(("usearch-more", li)), Sense::click());
                            resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, label.clone()));
                            ui.painter().galley(r.min, g, accent_text());
                            if resp.clicked() {
                                out.scope = Some(*kind);
                            }
                        }
                    }
                    Line::Item(it) => {
                        let is_sel = Some(*it) == sel_item;
                        let resp = ui.interact(rect, egui::Id::new(("usearch-item", li)), Sense::click());
                        let label = self.search_item_label(*it, h, cmds, names);
                        resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, label.clone()));
                        if is_sel {
                            ui.painter().rect(rect, CornerRadius::same(R2), theme::sel_use(), Stroke::new(1.0_f32, accent_ring()), StrokeKind::Inside);
                        } else if resp.hovered() {
                            ui.painter().rect_filled(rect, CornerRadius::same(R2), ROW_HOVER);
                        } else if zebra.is_multiple_of(2) {
                            ui.painter().rect_filled(rect, CornerRadius::same(R2), ZEBRA);
                        }
                        self.paint_item(ui, rect, *it, h, cmds, repl, re, s, names, is_sel);
                        if resp.clicked() {
                            if let Some(pos) = items.iter().position(|x| x == it) {
                                s.sel = pos;
                            }
                        }
                        // команди й файли виконуються одним кліком, як у палітрі; збіги вибираються (перегляд), відкриваються Enter чи подвійним кліком
                        if resp.double_clicked() || (resp.clicked() && matches!(it, Item::Cmd(_) | Item::File(_))) {
                            self.search_pick(s, out, *it, h, cmds);
                        }
                    }
                }
            }
        });
        if crate::layout::scroll_fade_at(&area, ui, sel_range) {
            s.scroll_to_sel = true;
            ui.ctx().request_repaint();
        }
    }

    fn search_item_label(&self, it: Item, h: &UnifiedHits, cmds: &[usize], names: &[String]) -> String {
        match it {
            Item::File(i) => names.get(self.file_index_of(h, i)).cloned().unwrap_or_default(),
            Item::Row(i) => format!("{} {}", h.rows[i].source, h.rows[i].file_name),
            Item::Code(i) => code_place(&h.code[i]),
            Item::Term(i) => format!("{} {}", h.terms[i].0, h.terms[i].1),
            Item::Mem(i) => h.memory[i].source.clone(),
            Item::Cmd(i) => PALETTE_COMMANDS[cmds[i]].0.to_string(),
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn paint_item(&self, ui: &mut egui::Ui, rect: Rect, it: Item, h: &UnifiedHits, cmds: &[usize], repl: &[state::ReplaceRow], re: Option<&fancy_regex::Regex>, s: &mut SearchUi, names: &[String], sel: bool) {
        let cy = rect.center().y;
        let x0 = rect.left() + 10.0;
        let body_x = x0 + 26.0;
        let right = rect.right() - 10.0;
        let dim = if sel { Color32::from_rgb(0x9f, 0xc7, 0xb6) } else { DIM };
        match it {
            Item::Row(i) => {
                let r = &h.rows[i];
                let cand = s.rep.then(|| repl.iter().find(|c| c.file == r.file && c.row == r.row)).flatten();
                let mut bx = body_x;
                if s.rep {
                    // прапорець заміни
                    let can = cand.is_some_and(|c| !(s.skip_approved && c.approved));
                    let on = can && !s.unchecked.contains(&(r.file, r.row));
                    if can {
                        let cr = Rect::from_center_size(pos2(x0 + 8.0, cy), vec2(20.0, 20.0));
                        let resp = ui.interact(cr, egui::Id::new(("usearch-chk", r.file, r.row)), Sense::click());
                        resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Checkbox, true, on, "Замінити в цьому рядку"));
                        layout::paint_check(ui, cr.center(), on, resp.hovered());
                        if resp.clicked() {
                            let k = (r.file, r.row);
                            if !s.unchecked.remove(&k) {
                                s.unchecked.insert(k);
                            }
                        }
                    }
                    bx += 24.0;
                }
                paint_state(ui, pos2(x0 + if s.rep { 32.0 } else { 8.0 }, cy), r.status, None);
                let avail = right - bx;
                let tr_w = if r.target.is_empty() { 96.0 } else { (avail * 0.34).max(80.0) };
                let left_w = avail - tr_w - 12.0;
                let src_g = hl_galley(ui, &r.source, re, ip(12.5), TEXT, false, left_w * 0.62);
                ui.painter().galley(pos2(bx, cy - src_g.size().y / 2.0), src_g.clone(), TEXT);
                let mut px = bx + src_g.size().x + 10.0;
                if r.system || (s.rep && s.skip_approved && r.status == RowStatus::Approved) {
                    let tag = if r.system { "системний" } else { "вичитано" };
                    let tg = ui.painter().layout_no_wrap(tag.to_string(), ip(11.0), if r.system { MUTE } else { WARN });
                    let tr = Rect::from_min_size(pos2(px, cy - 8.0), vec2(tg.size().x + 12.0, 16.0));
                    ui.painter().rect_stroke(tr, CornerRadius::same(8), Stroke::new(1.0_f32, if r.system { theme::EDGE } else { Color32::from_rgb(0x6b, 0x54, 0x26) }), StrokeKind::Inside);
                    ui.painter().galley(pos2(tr.left() + 6.0, cy - tg.size().y / 2.0), tg, Color32::PLACEHOLDER);
                    px += tr.width() + 8.0;
                }
                let place = format!("{} › {}", r.file_name, short_key(&r.key));
                let pg = plain_galley(ui, &place, ip(12.0), dim, (bx + left_w - px).max(0.0));
                if bx + left_w - px > 40.0 {
                    ui.painter().galley(pos2(px, cy - pg.size().y / 2.0), pg, dim);
                }
                // правий бік: переклад (чи «було → стане» під час заміни)
                let tr_x = right - tr_w;
                if let (Some(c), true) = (cand, s.rep) {
                    let old = hl_galley(ui, &c.before, re, ip(11.5), MUTE, true, tr_w);
                    ui.painter().galley(pos2(right - old.size().x.min(tr_w), cy - 9.0 - old.size().y / 2.0), old, MUTE);
                    let new = plain_galley(ui, &c.after, ip(11.5), Color32::from_rgb(0xb7, 0xef, 0xbb), tr_w);
                    ui.painter().galley(pos2(right - new.size().x.min(tr_w), cy + 9.0 - new.size().y / 2.0), new, Color32::PLACEHOLDER);
                } else if r.target.is_empty() {
                    let g = plain_galley(ui, "без перекладу", ip(12.0), DIM, tr_w);
                    ui.painter().galley(pos2(right - g.size().x, cy - g.size().y / 2.0), g, DIM);
                } else {
                    let g = hl_galley(ui, &r.target, re, ip(12.5), MUTE, true, tr_w);
                    ui.painter().galley(pos2(right - g.size().x.min(tr_w), cy - g.size().y / 2.0), g, MUTE);
                }
                let _ = tr_x;
            }
            Item::Code(i) => {
                let c = &h.code[i];
                badge(ui, pos2(x0 + 2.0, cy), "JS", VIOLET);
                let avail = right - body_x;
                let line = c.text.trim().to_string();
                let g = hl_galley(ui, &line, re, mp(12.0), TEXT, false, avail * 0.66);
                ui.painter().galley(pos2(body_x, cy - g.size().y / 2.0), g.clone(), TEXT);
                let place = code_place(c);
                let pg = plain_galley(ui, &place, ip(12.0), dim, avail - g.size().x - 16.0);
                ui.painter().galley(pos2(body_x + g.size().x + 10.0, cy - pg.size().y / 2.0), pg, dim);
            }
            Item::Term(i) => {
                let (en, uk) = &h.terms[i];
                badge(ui, pos2(x0 + 2.0, cy), "ТЕРМ", INFO);
                let g = hl_galley(ui, &format!("{en} → {uk}"), re, ip(12.5), TEXT, false, right - body_x - 90.0);
                ui.painter().galley(pos2(body_x + 8.0, cy - g.size().y / 2.0), g.clone(), TEXT);
                let pg = plain_galley(ui, "глосарій", ip(12.0), dim, 80.0);
                ui.painter().galley(pos2(body_x + 8.0 + g.size().x + 10.0, cy - pg.size().y / 2.0), pg, dim);
            }
            Item::Mem(i) => {
                let m = &h.memory[i];
                badge(ui, pos2(x0 + 2.0, cy), "ПП", WARN);
                let avail = right - body_x - 60.0;
                let g = hl_galley(ui, &m.source, re, ip(12.5), TEXT, false, avail * 0.5);
                ui.painter().galley(pos2(body_x + 8.0, cy - g.size().y / 2.0), g, TEXT);
                let t = plain_galley(ui, &m.target, ip(12.5), MUTE, avail * 0.42);
                ui.painter().galley(pos2(right - 52.0 - t.size().x, cy - t.size().y / 2.0), t, MUTE);
                ui.painter().text(pos2(right, cy), Align2::RIGHT_CENTER, format!("{}%", m.score), ip(12.0), dim);
            }
            Item::File(i) => {
                let fi = if s.q.trim().is_empty() { i } else { self.file_index_of(h, i) };
                let name = names.get(fi).cloned().unwrap_or_default();
                icons::paint(ui, Rect::from_center_size(pos2(x0 + 8.0, cy), vec2(15.0, 15.0)), "file", MUTE);
                let g = hl_galley(ui, name.trim_end_matches(".json"), re, ip(12.5), TEXT, false, right - body_x);
                ui.painter().galley(pos2(body_x, cy - g.size().y / 2.0), g, TEXT);
            }
            Item::Cmd(i) => {
                let (title, key, _) = PALETTE_COMMANDS[cmds[i]];
                ui.painter().text(pos2(body_x, cy), Align2::LEFT_CENTER, title, ip(12.5), TEXT);
                if !key.is_empty() {
                    ui.painter().text(pos2(right, cy), Align2::RIGHT_CENTER, key, mp(11.0), DIM);
                }
            }
        }
    }

    /// Права панель перегляду вибраного збігу.
    #[allow(clippy::too_many_arguments)]
    fn search_panel(&self, ui: &mut egui::Ui, s: &mut SearchUi, out: &mut Out, selected: Option<Item>, h: &UnifiedHits, cmds: &[usize], re: Option<&fancy_regex::Regex>, names: &[String]) {
        let rect = ui.max_rect();
        let strip = Rect::from_min_size(rect.min, vec2(rect.width(), 36.0));
        ui.painter().hline(strip.x_range(), strip.bottom(), Stroke::new(1.0_f32, LINE));
        ui.painter().text(pos2(strip.left() + 16.0, strip.center().y), Align2::LEFT_CENTER, "ПЕРЕГЛЯД", ipw(11.5, 600), MUTE);
        // права частина смуги: стан (рядок) чи «лише читання» (код)
        let mut pill = String::new();
        let mut pill_status: Option<RowStatus> = None;
        if let Some(Item::Row(i)) = selected {
            let r = &h.rows[i];
            pill = if r.system { "системний".into() } else { status_label(r.status).into() };
            pill_status = Some(r.status);
        } else if matches!(selected, Some(Item::Code(_))) {
            pill = "лише читання".into();
        }
        if !pill.is_empty() {
            let g = ui.painter().layout_no_wrap(pill, ip(12.0), TEXT);
            let pw = g.size().x + if pill_status.is_some() { 38.0 } else { 24.0 };
            let pr = Rect::from_min_size(pos2(strip.right() - 16.0 - pw, strip.center().y - 11.0), vec2(pw, 22.0));
            ui.painter().rect(pr, CornerRadius::same(11), BG, Stroke::new(1.0_f32, theme::EDGE), StrokeKind::Inside);
            let mut tx = pr.left() + 10.0;
            if let Some(st) = pill_status {
                paint_state(ui, pos2(pr.left() + 14.0, pr.center().y), st, None);
                tx += 16.0;
            }
            ui.painter().galley(pos2(tx, pr.center().y - g.size().y / 2.0), g, TEXT);
        }
        let mut inner = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_max(pos2(rect.left() + 16.0, strip.bottom() + 12.0), pos2(rect.right() - 16.0, rect.bottom() - 8.0))).layout(egui::Layout::top_down(egui::Align::Min)));
        let ui = &mut inner;
        ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
        let w = ui.available_width();
        let ctx = ui.ctx().clone();
        let game = theme::game_font(&ctx, 15.0);
        let label = |ui: &mut egui::Ui, text: &str, right: Option<&str>| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(text.to_uppercase()).size(theme::snap(11.0)).color(DIM));
                let (r, _) = ui.allocate_exact_size(vec2((ui.available_width() - if right.is_some() { 34.0 } else { 0.0 }).max(10.0), 12.0), Sense::hover());
                ui.painter().hline(r.x_range(), r.center().y, Stroke::new(1.0_f32, theme::EDGE));
                if let Some(t) = right {
                    ui.label(RichText::new(t).size(theme::snap(12.0)).color(accent_text()).strong());
                }
            });
            ui.add_space(4.0);
        };
        let field = |ui: &mut egui::Ui, text: &str, re: Option<&fancy_regex::Regex>, placeholder: &str| {
            egui::Frame::new().fill(BG).stroke(Stroke::new(1.0_f32, LINE)).corner_radius(CornerRadius::same(R2)).inner_margin(egui::Margin::symmetric(12, 8)).show(ui, |ui| {
                ui.set_width(w - 26.0);
                let mut job = LayoutJob::default();
                job.wrap.max_width = w - 26.0;
                if text.is_empty() {
                    job.append(placeholder, 0.0, TextFormat { font_id: ip(12.5), color: DIM, ..Default::default() });
                } else {
                    let plain = TextFormat { font_id: game.clone(), color: TEXT, line_height: Some(22.0), ..Default::default() };
                    let hit = TextFormat { background: hl_bg(), ..plain.clone() };
                    let mut i = 0;
                    if let Some(re) = re {
                        for m in re.find_iter(text).flatten() {
                            if m.start() == m.end() || m.start() < i {
                                continue;
                            }
                            job.append(&text[i..m.start()], 0.0, plain.clone());
                            job.append(&text[m.start()..m.end()], 0.0, hit.clone());
                            i = m.end();
                        }
                    }
                    job.append(&text[i..], 0.0, plain);
                }
                ui.label(job);
            });
            ui.add_space(12.0);
        };
        let crumb = |ui: &mut egui::Ui, badge_text: &str, color: Color32, name: &str, tail: &str| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                let g = ui.painter().layout_no_wrap(badge_text.to_string(), mp(10.5), color);
                let (r, _) = ui.allocate_exact_size(vec2(g.size().x + 8.0, 16.0), Sense::hover());
                ui.painter().rect_filled(r, CornerRadius::same(4), theme::over(BG, color, 0.16));
                ui.painter().galley(pos2(r.left() + 4.0, r.center().y - g.size().y / 2.0), g, color);
                ui.label(RichText::new(name).color(MUTE));
                if !tail.is_empty() {
                    ui.label(RichText::new("›").color(DIM));
                    ui.label(RichText::new(short_key(tail)).font(mp(12.0)).color(DIM));
                }
            });
            ui.add_space(12.0);
        };
        let wide_button = |ui: &mut egui::Ui, text: &str, primary: bool| -> egui::Response {
            let b = if primary { egui::Button::new(RichText::new(text).color(Color32::WHITE)).fill(accent_solid()).stroke(Stroke::new(1.0_f32, accent_hover())) } else { egui::Button::new(text) };
            ui.add_sized(vec2(ui.available_width(), 28.0), b)
        };
        match selected {
            Some(Item::Row(i)) => {
                let r = &h.rows[i];
                let (badge_text, color) = if r.file_name.starts_with("Map") { ("MAP", OK) } else { ("{}", Color32::from_rgb(0xe3, 0xb3, 0x41)) };
                crumb(ui, badge_text, color, &r.file_name, &r.key);
                label(ui, "Оригінал · EN", None);
                field(ui, &r.source, re, "");
                let copies = self.st.copies_info(r.file, r.row).map(|c| format!("×{} ›", c.others + 1));
                label(ui, "Переклад · UK", copies.as_deref());
                field(ui, &r.target, re, "Без перекладу");
                if wide_button(ui, "Відкрити в редагуванні", true).clicked() {
                    out.open_row = Some((r.file, r.row));
                    out.close = true;
                }
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    let half = (ui.available_width() - 8.0) / 2.0;
                    if ui.add_sized(vec2(half, 28.0), egui::Button::new("Копіювати")).clicked() {
                        out.copy = Some(format!("{}\n{}", r.source, r.target));
                        out.message = Some("Скопійовано пару: оригінал і переклад".into());
                    }
                    let can_sys = r.target.is_empty() && !r.system;
                    if ui.add_enabled(can_sys, egui::Button::new("Системний").min_size(vec2(half, 28.0))).on_hover_text("Рядок затверджується без перекладу: гра бере оригінал").clicked() {
                        out.system_one = Some((r.file, r.row));
                    }
                });
                ui.add_space(8.0);
                if ui.add_sized(vec2(ui.available_width(), 28.0), egui::Button::new("Показати в коді гри")).on_hover_text("Відкрити файл гри точно на цьому рядку (лише читання)").clicked() {
                    out.code_row = Some((r.file, r.row));
                    out.close = true;
                }
                if !h.code.is_empty() {
                    ui.add_space(12.0);
                    let link = ui.add(egui::Label::new(RichText::new(format!("Є й у коді гри ×{} ›", h.code.len())).color(accent_text())).sense(Sense::click()));
                    if link.clicked() {
                        out.scope = Some(Scope::Code);
                    }
                }
            }
            Some(Item::Code(i)) => {
                let c = &h.code[i];
                crumb(ui, "JS", VIOLET, &c.file, "");
                ui.label(RichText::new(if c.line == 0 { c.path.clone() } else { format!("рядок {}", c.line) }).font(mp(12.0)).color(DIM));
                ui.add_space(8.0);
                egui::Frame::new().fill(BG).stroke(Stroke::new(1.0_f32, LINE)).corner_radius(CornerRadius::same(R2)).inner_margin(egui::Margin::symmetric(10, 6)).show(ui, |ui| {
                    ui.set_width(w - 22.0);
                    for l in c.context.lines() {
                        let mut job = LayoutJob::default();
                        job.wrap.max_width = w - 24.0;
                        job.wrap.max_rows = 1;
                        let hot = re.is_some_and(|re| re.is_match(l).unwrap_or(false));
                        let plain = TextFormat { font_id: mp(11.5), color: if hot { TEXT } else { MUTE }, ..Default::default() };
                        let hit = TextFormat { background: hl_bg(), ..plain.clone() };
                        let mut k = 0;
                        if let Some(re) = re {
                            for m in re.find_iter(l).flatten() {
                                if m.start() == m.end() || m.start() < k {
                                    continue;
                                }
                                job.append(&l[k..m.start()], 0.0, plain.clone());
                                job.append(&l[m.start()..m.end()], 0.0, hit.clone());
                                k = m.end();
                            }
                        }
                        job.append(&l[k..], 0.0, plain);
                        ui.label(job);
                    }
                });
                ui.add_space(12.0);
                if c.line > 0 {
                    if wide_button(ui, "Відкрити в переглядачі коду", true).clicked() {
                        out.code_view = Some((c.file.clone(), c.line));
                        out.close = true;
                    }
                    ui.add_space(8.0);
                }
                if wide_button(ui, "Копіювати з контекстом", c.line == 0).clicked() {
                    out.copy = Some(format!("=== {}\n{}\n", code_place(c), c.context));
                    out.message = Some(format!("Скопійовано: {}", code_place(c)));
                }
                ui.add_space(8.0);
                if wide_button(ui, &format!("Рядки гри з цим словом ({})", h.rows_total), false).clicked() {
                    out.scope = Some(Scope::Rows);
                }
                ui.add_space(12.0);
                ui.label(RichText::new("Файл гри не змінюється").color(MUTE));
            }
            Some(Item::Term(i)) => {
                let (en, uk) = &h.terms[i];
                crumb(ui, "ТЕРМ", INFO, "Глосарій", "");
                label(ui, "Оригінал · EN", None);
                field(ui, en, re, "");
                label(ui, "Переклад · UK", None);
                field(ui, uk, re, "");
                if wide_button(ui, "Відкрити в глосарії", true).clicked() {
                    out.term = Some(en.clone());
                    out.close = true;
                }
            }
            Some(Item::Mem(i)) => {
                let m = &h.memory[i];
                crumb(ui, "ПП", WARN, "Пам’ять перекладів", &format!("збіг {}%", m.score));
                label(ui, "Оригінал · EN", None);
                field(ui, &m.source, re, "");
                label(ui, "Переклад · UK", None);
                field(ui, &m.target, re, "");
                if wide_button(ui, "Підставити в поточний рядок", true).clicked() {
                    out.fill_row = Some(m.target.clone());
                }
            }
            Some(Item::File(i)) => {
                let name = names.get(self.file_index_of(h, i)).cloned().unwrap_or_default();
                let p = ui.cursor().min;
                ui.painter().text(p, Align2::LEFT_TOP, name, ip(12.5), TEXT);
            }
            Some(Item::Cmd(i)) => {
                let p = ui.cursor().min;
                ui.painter().text(p, Align2::LEFT_TOP, PALETTE_COMMANDS[cmds[i]].0, ip(12.5), TEXT);
            }
            None => {
                ui.add_space(16.0);
                ui.label(RichText::new("Виберіть збіг у списку").color(MUTE));
            }
        }
        let _ = s;
    }

    /// Виконує дії, що їх замовило вікно, і повертає стан у `search_win` (чи закриває вікно).
    fn search_finish(&mut self, ctx: &egui::Context, mut s: SearchUi, mut out: Out, hits: &UnifiedHits, repl_rows: &[state::ReplaceRow]) {
        if let Some(sc) = out.scope {
            s.scope = sc;
            s.sel = 0;
            s.scroll_to_sel = true;
        }
        if let Some(q) = out.hist_query {
            s.q = q.text;
            s.case = q.case;
            s.word = q.word;
            s.forms = q.forms;
            s.pop = Pop::None;
            s.sel = 0;
            s.want_focus = true;
        }
        if let Some(all) = out.apply_replace {
            let query = self.search_query_of(&s);
            let only: HashSet<(usize, usize)> = repl_rows.iter().filter(|r| !(s.skip_approved && r.approved) && !s.unchecked.contains(&(r.file, r.row))).map(|r| (r.file, r.row)).collect();
            let res = self.st.apply_replace(&query, &s.repl, if all { None } else { Some(&only) }, s.skip_approved);
            self.message = match res {
                Ok(n) => format!("Замінено в рядках: {n}. Можна скасувати («Скасувати»)"),
                Err(e) => e,
            };
            self.draft_for = None;
            s.unchecked.clear();
        }
        if let Some((f, r)) = out.system_one {
            let set: HashSet<usize> = [r].into_iter().collect();
            self.message = self.st.set_system(f, &set, true);
            self.draft_for = None;
        }
        if let Some(t) = out.copy {
            ctx.copy_text(t);
        }
        if let Some(m) = out.message {
            self.message = m;
        }
        if out.save_search {
            self.st.save_search(&SavedSearch { text: s.q.trim().to_string(), case: s.case, word: s.word, forms: s.forms });
            self.message = "Пошук збережено разом із режимами".into();
        }
        let mut close = out.close;
        if out.select_rows {
            let cur = self.st.file;
            let mut by_file: std::collections::BTreeMap<usize, HashSet<usize>> = Default::default();
            for r in &hits.rows {
                by_file.entry(r.file).or_default().insert(r.row);
            }
            let pick = cur.filter(|f| by_file.contains_key(f)).or_else(|| by_file.iter().max_by_key(|(_, v)| v.len()).map(|(f, _)| *f));
            if let Some(f) = pick {
                let set = by_file.remove(&f).unwrap_or_default();
                let n = set.len();
                self.st.switch_file(f);
                self.checked = (f, set);
                let name = self.st.file_names().get(f).cloned().unwrap_or_default();
                self.message = format!("Виділено рядків: {n} у файлі {name}{}", if by_file.is_empty() { String::new() } else { " (виділення працює в межах одного файлу; решта файлів лишилась поза ним)".into() });
                close = true;
            }
        }
        if out.mark_system {
            self.message = self.st.mark_found_system(&hits.rows);
            s.pop = Pop::None;
        }
        if let Some((f, r)) = out.code_row.take() {
            self.open_code_view_row(f, r);
        }
        if let Some((file, line)) = out.code_view.take() {
            let q = s.q.trim().to_string();
            self.open_code_view(&q, Some((file.as_str(), line)));
        }
        if let Some(f) = out.open_file {
            self.st.switch_file(f);
            self.draft_for = None;
            self.cell_edit = None;
        }
        if let Some((f, r)) = out.open_row {
            self.st.filter = Filter::All;
            self.st.search.clear();
            self.st.file = Some(f);
            self.st.row = Some(r);
            self.draft_for = None;
            self.cell_edit = None;
        }
        if let Some(en) = out.term {
            self.gl_query = en;
            self.lex_open = true;
        }
        if let Some(text) = out.fill_row {
            match self.st.file.zip(self.st.row) {
                Some((f, r)) if self.st.target_of(f, r).is_empty() => {
                    self.st.edit(f, r, &text);
                    self.draft_for = None;
                    self.message = "Переклад із пам’яті підставлено в поточний рядок (чернетка)".into();
                }
                _ => {
                    ctx.copy_text(text);
                    self.message = "Переклад скопійовано: у поточному рядку вже є переклад або рядок не відкрито".into();
                }
            }
        }
        if let Some(id) = out.cmd {
            self.run_command(id);
        }
        if close {
            let q = s.q.clone();
            self.remember_query(&q);
            return;
        }
        self.search_win = Some(s);
    }
}

/// Де саме знайдено збіг у файлі гри: `файл:рядок` для js або `файл › шлях у JSON` для службових даних.
fn code_place(c: &transly_platform::JsHit) -> String {
    if c.line == 0 {
        format!("{} › {}", c.file, c.path)
    } else {
        format!("{}:{}", c.file, c.line)
    }
}

fn status_label(s: RowStatus) -> &'static str {
    match s {
        RowStatus::Untranslated => "без перекладу",
        RowStatus::Draft => "чернетка",
        RowStatus::Sent => "надіслано",
        RowStatus::Approved => "вичитано",
    }
}

fn badge(ui: &egui::Ui, c: egui::Pos2, text: &str, color: Color32) {
    let g = ui.painter().layout_no_wrap(text.to_string(), mp(10.5), color);
    let r = Rect::from_center_size(pos2(c.x + 8.0, c.y), vec2(g.size().x + 8.0, 16.0));
    ui.painter().rect_filled(r, CornerRadius::same(4), theme::over(BG, color, 0.16));
    ui.painter().galley(pos2(r.left() + 4.0, r.center().y - g.size().y / 2.0), g, color);
}

fn copy_all_text(h: &UnifiedHits) -> String {
    let mut out = String::new();
    for r in &h.rows {
        out.push_str(&format!("=== {} › {}\n{}\n{}\n\n", r.file_name, r.key, r.source, r.target));
    }
    for c in &h.code {
        out.push_str(&format!("=== {}\n{}\n\n", code_place(c), c.context));
    }
    out
}
