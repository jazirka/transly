//! Переглядач коду гри: окреме вікно «Код гри» (лише читання). Зліва файли js (спершу ті, де є збіги), справа код із номерами рядків і
//! підсвіткою збігів; у полі зверху пошук із переходом між збігами. Відкривається з меню «Інструменти», палітри команд, рядка редагування
//! і з вікна пошуку. Файли гри не змінюються.

use super::*;
use eframe::egui::text::{LayoutJob, TextFormat};
use std::sync::Arc;

const ROW_H: f32 = 20.0;
const FILE_H: f32 = 28.0;
const FILES_W: f32 = 260.0;
/// Довгі (мінімізовані) рядки показуються фрагментом навколо збігу.
/// Довгі (мінімізовані) рядки показуються до стількох знаків (далі «…»): їх можна гортати вбік.
const MAX_SHOWN: usize = 6000;
/// У буфер копіювання рядок збігу потрапляє лише фрагментом навколо збігу.
const COPY_SHOWN: usize = 320;

pub(crate) struct CodeWin {
    q: String,
    case: bool,
    /// Файли: (назва, чи це js гри). Спершу файли даних гри, потім js.
    files: Vec<(String, bool)>,
    /// Місце поточного рядка гри: (файл, рядок, ключ). Завжди перший «збіг».
    pin: Option<(usize, usize, String)>,
    /// Збіги за порядком файлів: (індекс файлу, номер рядка від 1).
    hits: Vec<(usize, usize)>,
    per_file: Vec<usize>,
    cur_hit: usize,
    file: Option<usize>,
    /// Довідкові мови проєкту й обрана зараз (None — оригінал гри).
    langs: Vec<String>,
    lang: Option<String>,
    lines: Arc<Vec<String>>,
    /// Найдовший показаний рядок у знаках (для ширини прокручуваної області).
    max_cols: usize,
    /// Справжня ширина найдовшого рядка (вимірюється розкладкою при першому показі файлу).
    pub(crate) max_w: Option<f32>,
    /// Рядок, до якого треба прокрутити код (від 1).
    scroll_to: Option<usize>,
    /// Запит, для якого пораховано збіги.
    searched: (String, bool),
    /// Коли запит востаннє змінювався: пошук іде після короткої паузи, щоб не читати всі файли на кожну літеру.
    dirty_at: Option<std::time::Instant>,
    want_focus: bool,
    err: String,
    status: String,
}

impl CodeWin {
    /// Показаний зараз текст файлу.
    #[cfg(test)]
    pub(crate) fn text(&self) -> String {
        self.lines.join("\n")
    }
    #[cfg(test)]
    pub(crate) fn hits_len(&self) -> usize {
        self.hits.len()
    }
    /// Файл і рядок поточного збігу.
    #[cfg(test)]
    pub(crate) fn cur_place(&self) -> Option<(String, usize)> {
        self.hits.get(self.cur_hit).map(|(f, l)| (self.files[*f].0.clone(), *l))
    }
    #[cfg(test)]
    pub(crate) fn query(&self) -> String {
        self.q.clone()
    }
}

fn char_find_all(hay: &str, needle: &str, case: bool) -> Vec<(usize, usize)> {
    let fold = |s: &str| -> Vec<char> { if case { s.chars().collect() } else { s.chars().flat_map(|c| c.to_lowercase()).collect() } };
    let (h, n) = (fold(hay), fold(needle));
    let mut out = Vec::new();
    if n.is_empty() || h.len() < n.len() {
        return out;
    }
    let mut i = 0;
    while i + n.len() <= h.len() {
        if h[i..i + n.len()] == n[..] {
            out.push((i, i + n.len()));
            i += n.len();
        } else {
            i += 1;
        }
    }
    out
}

/// Що показати від рядка коду: (текст, зсув у символах від початку рядка). Довгий рядок обрізається навколо першого збігу.
fn shown_slice(line: &str, needle: &str, case: bool, max: usize) -> (String, usize) {
    let n = line.chars().count();
    if n <= max {
        return (line.to_string(), 0);
    }
    let first = char_find_all(line, needle, case).first().map_or(0, |m| m.0);
    let from = first.saturating_sub(max / 3);
    let to = (from + max).min(n);
    let mut s: String = line.chars().skip(from).take(to - from).collect();
    if from > 0 {
        s.insert(0, '…');
    }
    if to < n {
        s.push('…');
    }
    (s, from)
}

/// Текст для копіювання: збіг і по три рядки навколо з номерами. Довгі (мінімізовані) рядки обрізаються: рядок збігу — фрагментом навколо
/// збігу, решта — початком, щоб у буфер не потрапляли сотні кілобайтів коду бібліотек.
pub(crate) fn copy_context(file: &str, lines: &[String], line: usize, needle: &str, case: bool) -> String {
    const OTHER: usize = 220;
    let from = line.saturating_sub(4);
    let body: String = (from..(line + 3).min(lines.len()))
        .map(|i| {
            let text = if i + 1 == line {
                shown_slice(&lines[i], needle, case, COPY_SHOWN).0
            } else if lines[i].chars().count() > OTHER {
                format!("{}…", lines[i].chars().take(OTHER).collect::<String>())
            } else {
                lines[i].clone()
            };
            format!("{:>6} {} {}\n", i + 1, if i + 1 == line { "▶" } else { " " }, text)
        })
        .collect();
    format!("=== {file}:{line}\n{body}")
}

impl App {
    /// Відкриває переглядач. `q` — що шукати (перший рядок оригіналу поточного рядка чи введене), `at` — файл і рядок, до яких одразу перейти.
    pub(crate) fn open_code_view(&mut self, q: &str, at: Option<(&str, usize)>) {
        self.open_code_view_impl(q, at, None);
    }

    /// Відкриває переглядач точно на тому рядку файлу гри, де лежить значення цього рядка. Пошук js по його оригіналу показується поруч.
    pub(crate) fn open_code_view_row(&mut self, f: usize, r: usize) {
        let q = self.st.source_of(f, r).lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("").to_string();
        self.open_code_view_impl(&q, None, Some((f, r)));
    }

    fn open_code_view_impl(&mut self, q: &str, at: Option<(&str, usize)>, row: Option<(usize, usize)>) {
        let mut w = CodeWin {
            q: q.to_string(),
            case: false,
            files: self.st.game_data_names().into_iter().map(|n| (n, false)).collect(),
            pin: None,
            hits: Vec::new(),
            per_file: Vec::new(),
            cur_hit: 0,
            file: None,
            langs: self.st.reference_langs(),
            lang: None,
            lines: Arc::new(Vec::new()),
            max_cols: 0,
            max_w: None,
            scroll_to: None,
            searched: (String::new(), false),
            dirty_at: None,
            want_focus: row.is_none(),
            err: String::new(),
            status: String::new(),
        };
        match self.st.game_js_files() {
            Ok(f) => w.files.extend(f.into_iter().map(|n| (n, true))),
            Err(e) => w.err = e,
        }
        if let Some((f, r)) = row {
            match self.st.row_code_location(f, r) {
                Some((name, line, key)) => {
                    if let Some(fi) = w.files.iter().position(|x| !x.1 && x.0 == name) {
                        w.pin = Some((fi, line, key));
                    }
                }
                None => w.status = "Не вдалося знайти місце цього рядка у файлі гри".into(),
            }
        }
        self.code_run_search(&mut w);
        if let Some((file, line)) = at {
            if let Some(fi) = w.files.iter().position(|f| f.1 && f.0 == file) {
                if let Some(h) = w.hits.iter().position(|h| *h == (fi, line)) {
                    w.cur_hit = h;
                }
                self.code_open_file(&mut w, fi, Some(line));
            }
        } else if !w.hits.is_empty() {
            self.code_goto_hit(&mut w, 0);
        } else if !w.files.is_empty() {
            self.code_open_file(&mut w, 0, None);
        }
        self.code_win = Some(w);
    }

    /// Відкриває переглядач на місці поточного рядка гри (чи з порожнім полем, коли рядка не вибрано).
    pub(crate) fn open_code_view_for_row(&mut self) {
        match (self.st.file, self.st.row) {
            (Some(f), Some(r)) => self.open_code_view_row(f, r),
            _ => self.open_code_view("", None),
        }
    }

    fn code_run_search(&self, w: &mut CodeWin) {
        w.dirty_at = None;
        w.searched = (w.q.clone(), w.case);
        w.hits.clear();
        w.per_file = vec![0; w.files.len()];
        w.cur_hit = 0;
        if w.status.starts_with("Введіть") || w.status.starts_with("Збігів") {
            w.status.clear();
        }
        // місце поточного рядка гри — завжди перший «збіг»
        if let Some((fi, line, _)) = &w.pin {
            w.hits.push((*fi, *line));
        }
        let q = w.q.trim().to_string();
        if q.chars().count() < 2 {
            if !q.is_empty() {
                w.status = "Введіть хоча б два символи".into();
            }
            return;
        }
        match self.st.game_js_all_hits(&q, w.case) {
            Ok(res) => {
                for h in &res.hits {
                    if let Some(fi) = w.files.iter().position(|f| f.1 && f.0 == h.file) {
                        w.hits.push((fi, h.line));
                        w.per_file[fi] += 1;
                    }
                }
                if res.truncated {
                    w.status = "Збігів дуже багато: показано перші 5000".into();
                }
            }
            Err(e) => w.err = e,
        }
    }

    fn code_open_file(&self, w: &mut CodeWin, fi: usize, line: Option<usize>) {
        w.file = Some(fi);
        w.err.clear();
        let text = w.files.get(fi).map(|(name, js)| if *js { self.st.game_js_read(name) } else { w.lang.as_deref().and_then(|l| self.st.game_data_view_in(name, l)).or_else(|| self.st.game_data_view(name)).ok_or_else(|| format!("Не вдалося показати {name}")) });
        match text {
            Some(Ok(t)) => {
                w.lines = Arc::new(t.lines().map(String::from).collect());
                w.max_cols = w.lines.iter().map(|l| l.chars().count().min(MAX_SHOWN + 2)).max().unwrap_or(0);
                w.max_w = None;
            }
            Some(Err(e)) => {
                w.lines = Arc::new(Vec::new());
                w.max_cols = 0;
                w.err = e;
            }
            None => {}
        }
        w.scroll_to = Some(line.unwrap_or(1));
    }

    fn code_goto_hit(&self, w: &mut CodeWin, i: usize) {
        if w.hits.is_empty() {
            return;
        }
        w.cur_hit = i % w.hits.len();
        let (fi, line) = w.hits[w.cur_hit];
        if w.file != Some(fi) {
            self.code_open_file(w, fi, Some(line));
        } else {
            w.scroll_to = Some(line);
        }
    }

    pub(crate) fn code_window(&mut self, ctx: &egui::Context) {
        let Some(mut w) = self.code_win.take() else { return };
        let mut close = false;
        // клавіші: Enter / ↓ — наступний збіг, Shift+Enter / ↑ — попередній, Esc — закрити
        let (next, prev, esc) = ctx.input_mut(|i| {
            let prev = i.consume_key(egui::Modifiers::SHIFT, egui::Key::Enter) | i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp);
            let next = i.consume_key(egui::Modifiers::NONE, egui::Key::Enter) | i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown);
            (next, prev, i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
        });
        if esc {
            close = true;
        }
        // запит змінився: пошук після паузи (Enter не чекає)
        if (w.q.clone(), w.case) != w.searched {
            if w.dirty_at.is_none() {
                w.dirty_at = Some(std::time::Instant::now());
            }
            let ready = w.dirty_at.is_some_and(|t| t.elapsed() >= std::time::Duration::from_millis(280)) || next || prev;
            if ready {
                self.code_run_search(&mut w);
                if !w.hits.is_empty() {
                    self.code_goto_hit(&mut w, 0);
                }
            } else {
                ctx.request_repaint_after(std::time::Duration::from_millis(300));
            }
        } else if next && !w.hits.is_empty() {
            let n = w.cur_hit + 1;
            self.code_goto_hit(&mut w, n);
        } else if prev && !w.hits.is_empty() {
            let n = w.cur_hit + w.hits.len() - 1;
            self.code_goto_hit(&mut w, n);
        }
        let screen = ctx.screen_rect();
        let (w_win, h_win) = ((screen.width() - 60.0).clamp(640.0, 1060.0), (screen.height() - 80.0).clamp(420.0, 680.0));
        let scrim = egui::Area::new(egui::Id::new("codeview-scrim")).order(egui::Order::Foreground).fixed_pos(screen.min).interactable(true).show(ctx, |ui| {
            let (rect, resp) = ui.allocate_exact_size(screen.size(), Sense::click());
            ui.painter().rect_filled(rect, CornerRadius::ZERO, Color32::from_rgba_unmultiplied(SCRIM.r(), SCRIM.g(), SCRIM.b(), 153));
            resp
        });
        if scrim.inner.clicked() {
            close = true;
        }
        let frame = egui::Frame::new().fill(BG).stroke(Stroke::new(1.0_f32, LINE)).corner_radius(CornerRadius::same(R3)).shadow(ctx.style().visuals.popup_shadow);
        let mut copy: Option<String> = None;
        let mut open_file: Option<usize> = None;
        let mut set_lang: Option<Option<String>> = None;
        let mut step: i32 = 0;
        egui::Window::new("Код гри").title_bar(false).anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0)).fixed_size(vec2(w_win, h_win)).frame(frame).order(egui::Order::Tooltip).show(ctx, |ui| {
            ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
            ui.set_min_size(vec2(w_win, h_win));
            ui.set_max_size(vec2(w_win, h_win));
            ui.add_space(12.0);
            egui::Frame::new().inner_margin(egui::Margin::symmetric(16, 0)).show(ui, |ui| {
                let focused = w.want_focus || ctx.memory(|m| m.focused() == Some(egui::Id::new("codeview-q")));
                egui::Frame::new().fill(BG).stroke(Stroke::new(1.0_f32, if focused { accent() } else { theme::EDGE })).corner_radius(CornerRadius::same(R2)).inner_margin(egui::Margin { left: 12, right: 6, top: 0, bottom: 0 }).show(ui, |ui| {
                    ui.set_height(34.0);
                    ui.horizontal_centered(|ui| {
                        icons::paint(ui, Rect::from_center_size(ui.cursor().min + vec2(8.0, 17.0), vec2(16.0, 16.0)), "search", MUTE);
                        ui.add_space(26.0);
                        let pins = usize::from(w.pin.is_some());
                        let counter = if w.pin.is_some() && w.cur_hit == 0 { if w.hits.len() > 1 { format!("цей рядок · +{}", w.hits.len() - 1) } else { "цей рядок".to_string() } } else if w.hits.len() <= pins { if w.q.trim().is_empty() { String::new() } else { "0 збігів".to_string() } } else { format!("{} з {}", w.cur_hit + 1 - pins, w.hits.len() - pins) };
                        let right_w = 190.0;
                        let te = egui::TextEdit::singleline(&mut w.q).id(egui::Id::new("codeview-q")).frame(false).hint_text("Що шукати в коді гри").desired_width(ui.available_width() - right_w).font(ip(13.5)).vertical_align(egui::Align::Center);
                        let resp = ui.add(te);
                        resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::TextEdit, true, "Пошук у коді гри"));
                        if w.want_focus {
                            resp.request_focus();
                            w.want_focus = false;
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.spacing_mut().item_spacing.x = 4.0;
                            let d = icons::button(ui, "caret", "Наступний збіг (Enter)", false, MUTE);
                            if d.clicked() {
                                step = 1;
                            }
                            let u = icons::button(ui, "caret-up", "Попередній збіг (Shift+Enter)", false, MUTE);
                            if u.clicked() {
                                step = -1;
                            }
                            ui.add_space(6.0);
                            ui.label(RichText::new(counter).font(mp(12.0)).color(MUTE));
                            ui.add_space(6.0);
                            let (rect, cr) = ui.allocate_exact_size(vec2(28.0, 24.0), Sense::click());
                            cr.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Checkbox, true, w.case, "Враховувати регістр"));
                            if w.case {
                                ui.painter().rect(rect, CornerRadius::same(6), theme::over(BG, accent(), 0.22), Stroke::new(1.0_f32, theme::over(BG, accent(), 0.70)), StrokeKind::Inside);
                            } else if cr.hovered() {
                                ui.painter().rect_filled(rect, CornerRadius::same(6), GHOST_HOVER);
                            }
                            ui.painter().text(rect.center(), Align2::CENTER_CENTER, "Aa", mp(12.0), if w.case { Color32::WHITE } else { MUTE });
                            if cr.on_hover_text("Враховувати регістр").clicked() {
                                w.case = !w.case;
                            }
                        });
                    });
                });
            });
            ui.add_space(12.0);
            ui.painter().hline(ui.min_rect().x_range(), ui.cursor().top(), Stroke::new(1.0_f32, LINE));
            let body_h = h_win - 12.0 - 34.0 - 12.0 - 44.0;
            let (body, _) = ui.allocate_exact_size(vec2(w_win, body_h), Sense::hover());
            let files_r = Rect::from_min_size(body.min, vec2(FILES_W, body_h));
            let code_r = Rect::from_min_max(pos2(files_r.right(), body.top()), body.max);
            // смуга «Мова»: той самий файл даних значеннями з довідкової мови (для js довідкових текстів нема)
            let code_r = if !w.langs.is_empty() && w.file.is_some_and(|f| !w.files[f].1) {
                let strip = Rect::from_min_size(code_r.min, vec2(code_r.width(), 32.0));
                ui.painter().hline(strip.x_range(), strip.bottom() - 0.5, Stroke::new(1.0_f32, LINE));
                let lab = ui.painter().layout_no_wrap("Мова".into(), ip(12.5), MUTE);
                ui.painter().galley(pos2(strip.left() + 14.0, strip.center().y - lab.size().y / 2.0), lab.clone(), MUTE);
                let opts: Vec<(Option<String>, String)> = std::iter::once((None, "Оригінал".to_string())).chain(w.langs.iter().map(|l| (Some(l.clone()), l.to_uppercase()))).collect();
                let mut x = strip.left() + 14.0 + lab.size().x + 10.0;
                let widths: Vec<f32> = opts.iter().map(|(_, n)| ui.painter().layout_no_wrap(n.clone(), ip(12.5), TEXT).size().x + 20.0).collect();
                let track = Rect::from_min_size(pos2(x, strip.center().y - 14.0), vec2(widths.iter().sum::<f32>() + 4.0 + 2.0 * (opts.len() as f32 - 1.0), 28.0));
                ui.painter().rect(track, CornerRadius::same(R2), over_color(BG, Color32::WHITE, 0.04), Stroke::new(1.0_f32, LINE), StrokeKind::Inside);
                x += 2.0;
                for (i, (val, name)) in opts.iter().enumerate() {
                    let r = Rect::from_min_size(pos2(x + 1.0, track.top() + 2.0), vec2(widths[i], 24.0));
                    let on = w.lang == *val;
                    let resp = ui.interact(r, ui.id().with(("cvlang", i)), Sense::click());
                    resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, true, on, format!("Мова коду: {name}")));
                    if on {
                        ui.painter().rect_filled(r, CornerRadius::same(6), over_color(BG, Color32::WHITE, 0.15));
                    } else if resp.hovered() {
                        ui.painter().rect_filled(r, CornerRadius::same(6), GHOST_HOVER);
                    }
                    ui.painter().text(r.center(), Align2::CENTER_CENTER, name, ip(12.5), if on { TEXT } else { MUTE });
                    if resp.clicked() && !on {
                        set_lang = Some(val.clone());
                    }
                    x += widths[i] + 2.0;
                }
                let hint = match &w.lang {
                    None => "Показано файл гри".to_string(),
                    Some(l) => format!("Значення з мови «{}» на тих самих місцях", l.to_uppercase()),
                };
                ui.painter().text(pos2(strip.right() - 14.0, strip.center().y), Align2::RIGHT_CENTER, hint, ip(12.0), DIM);
                Rect::from_min_max(pos2(code_r.left(), strip.bottom()), code_r.max)
            } else {
                code_r
            };
            ui.painter().vline(files_r.right(), body.y_range(), Stroke::new(1.0_f32, LINE));
            // --- файли ---
            let mut fui = ui.new_child(egui::UiBuilder::new().max_rect(files_r.shrink2(vec2(8.0, 6.0))).layout(egui::Layout::top_down(egui::Align::Min)));
            fui.set_clip_rect(files_r);
            egui::ScrollArea::vertical().id_salt("codeview-files").auto_shrink([false, false]).show(&mut fui, |ui| {
                ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
                // групи: «Цей рядок» (файл даних із закріпленим місцем), «Збіги» (js із збігами), «Дані гри», «js»
                const HEAD: usize = usize::MAX;
                let pin_file = w.pin.as_ref().map(|p| p.0);
                let cnt = |i: usize| w.per_file.get(i).copied().unwrap_or(0);
                let mut order: Vec<(usize, &str)> = Vec::new();
                if let Some(pf) = pin_file {
                    order.push((HEAD, "ЦЕЙ РЯДОК"));
                    order.push((pf, ""));
                }
                let with: Vec<usize> = (0..w.files.len()).filter(|i| w.files[*i].1 && cnt(*i) > 0).collect();
                if !with.is_empty() {
                    order.push((HEAD, "ЗБІГИ В КОДІ"));
                    order.extend(with.iter().map(|i| (*i, "")));
                }
                let data_rest: Vec<usize> = (0..w.files.len()).filter(|i| !w.files[*i].1 && Some(*i) != pin_file).collect();
                if !data_rest.is_empty() {
                    order.push((HEAD, "ДАНІ ГРИ"));
                    order.extend(data_rest.iter().map(|i| (*i, "")));
                }
                let js_rest: Vec<usize> = (0..w.files.len()).filter(|i| w.files[*i].1 && cnt(*i) == 0).collect();
                if !js_rest.is_empty() {
                    order.push((HEAD, if with.is_empty() { "УСІ ФАЙЛИ JS" } else { "ІНШІ ФАЙЛИ JS" }));
                    order.extend(js_rest.iter().map(|i| (*i, "")));
                }
                for (fi, head) in order {
                    if fi == HEAD {
                        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 26.0), Sense::hover());
                        ui.painter().text(pos2(r.left() + 8.0, r.center().y + 4.0), Align2::LEFT_CENTER, head, ipw(11.0, 600), DIM);
                        continue;
                    }
                    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), FILE_H), Sense::click());
                    let on = w.file == Some(fi);
                    resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, true, on, format!("Файл {}", w.files[fi].0)));
                    if on {
                        ui.painter().rect(r, CornerRadius::same(R2), theme::sel_use(), Stroke::new(1.0_f32, accent_ring()), StrokeKind::Inside);
                    } else if resp.hovered() {
                        ui.painter().rect_filled(r, CornerRadius::same(R2), GHOST_HOVER);
                    }
                    let n_hits = cnt(fi);
                    let right = if n_hits > 0 {
                        let g = ui.painter().layout_no_wrap(n_hits.to_string(), ip(12.0), if on { Color32::from_rgb(0xcf, 0xee, 0xe2) } else { DIM });
                        ui.painter().galley(pos2(r.right() - 10.0 - g.size().x, r.center().y - g.size().y / 2.0), g.clone(), DIM);
                        g.size().x + 10.0
                    } else {
                        0.0
                    };
                    let clip = Rect::from_min_max(pos2(r.left() + 10.0, r.top()), pos2(r.right() - right - 14.0, r.bottom()));
                    ui.painter().with_clip_rect(clip).text(pos2(clip.left(), r.center().y), Align2::LEFT_CENTER, &w.files[fi].0, ip(12.5), if on { Color32::WHITE } else { TEXT });
                    if resp.clicked() {
                        open_file = Some(fi);
                    }
                }
            });
            // --- код ---
            let mut cui = ui.new_child(egui::UiBuilder::new().max_rect(code_r).layout(egui::Layout::top_down(egui::Align::Min)));
            cui.set_clip_rect(code_r);
            let cur_line = w.hits.get(w.cur_hit).filter(|h| Some(h.0) == w.file).map(|h| h.1);
            let pin_line = w.pin.as_ref().filter(|p| Some(p.0) == w.file).map(|p| p.1);
            let hit_lines: std::collections::HashSet<usize> = w.hits.iter().filter(|h| Some(h.0) == w.file).map(|h| h.1).collect();
            if w.lines.is_empty() {
                let msg = if !w.err.is_empty() { w.err.clone() } else if w.files.is_empty() { "У грі не знайдено файлів js".to_string() } else if w.file.is_none() { "Виберіть файл зліва".to_string() } else { "Файл порожній".to_string() };
                cui.add_space(48.0);
                cui.vertical_centered(|ui| ui.label(RichText::new(msg).color(MUTE)));
            } else {
                let total = w.lines.len() as f32 * ROW_H + 16.0;
                let want_scroll = w.scroll_to.take();
                let needle = w.q.trim().to_string();
                let max_cols = w.max_cols;
                let max_w = w.max_w;
                let area = egui::ScrollArea::both().id_salt("codeview-code").auto_shrink([false, false]).show_viewport(&mut cui, |ui, vp| {
                    // ширина вмісту — за найдовшим рядком, щоб довгі рядки гортались убік
                    let cw = ui.fonts(|f| f.glyph_width(&mp(12.5), '0'));
                    let text_w = match max_w {
                        Some(x) => x,
                        None => {
                            let longest = w.lines.iter().max_by_key(|l| l.chars().count()).map(|l| shown_slice(l, "", false, MAX_SHOWN).0).unwrap_or_default();
                            let x = ui.painter().layout_no_wrap(longest, mp(12.5), TEXT).size().x;
                            w.max_w = Some(x);
                            x
                        }
                    };
                    let content_w = (66.0 + text_w.max(max_cols as f32 * cw) + 24.0).max(code_r.width() - 14.0);
                    ui.allocate_exact_size(vec2(content_w, total), Sense::hover());
                    let top = ui.min_rect().top();
                    let left = ui.min_rect().left();
                    if let Some(l) = want_scroll {
                        let y0 = 8.0 + (l.saturating_sub(1)) as f32 * ROW_H;
                        // по горизонталі — до самого збігу (у довгому рядку він може бути далеко праворуч)
                        let col = w.lines.get(l.saturating_sub(1)).map_or(0, |ln| {
                            let (s, _) = shown_slice(ln, &needle, w.case, MAX_SHOWN);
                            if needle.chars().count() >= 2 { char_find_all(&s, &needle, w.case).first().map_or(0, |m| m.0) } else { 0 }
                        });
                        let x0 = left + 66.0 + col as f32 * cw;
                        ui.scroll_to_rect(Rect::from_min_max(pos2((x0 - 60.0).max(left), top + y0 - 3.0 * ROW_H), pos2(x0 + 260.0, top + y0 + 4.0 * ROW_H)), Some(egui::Align::Center));
                    }
                    let first = ((vp.top() - 8.0) / ROW_H).floor().max(0.0) as usize;
                    let last = (((vp.bottom() - 8.0) / ROW_H).ceil() as usize + 1).min(w.lines.len());
                    for i in first..last {
                        let line_no = i + 1;
                        let y = top + 8.0 + i as f32 * ROW_H;
                        let row = Rect::from_min_size(pos2(left, y), vec2(content_w, ROW_H));
                        let is_hit = hit_lines.contains(&line_no);
                        if Some(line_no) == cur_line || Some(line_no) == pin_line {
                            ui.painter().rect_filled(row, CornerRadius::ZERO, theme::over(BG, accent(), 0.30));
                        } else if is_hit {
                            ui.painter().rect_filled(row, CornerRadius::ZERO, theme::over(BG, accent(), 0.14));
                        }
                        ui.painter().text(pos2(left + 52.0, row.center().y), Align2::RIGHT_CENTER, line_no.to_string(), mp(12.0), DIM);
                        let (shown, _from) = shown_slice(&w.lines[i], &needle, w.case, MAX_SHOWN);
                        let mut job = LayoutJob::default();
                        job.wrap.max_width = f32::INFINITY;
                        let plain = TextFormat { font_id: mp(12.5), color: TEXT, ..Default::default() };
                        let hit = TextFormat { background: crate::usearch::hl_bg(), color: Color32::WHITE, ..plain.clone() };
                        let ms = if needle.chars().count() >= 2 { char_find_all(&shown, &needle, w.case) } else { Vec::new() };
                        let chars: Vec<char> = shown.chars().collect();
                        let mut at = 0;
                        for (a, b) in ms {
                            if a > at {
                                job.append(&chars[at..a].iter().collect::<String>(), 0.0, plain.clone());
                            }
                            job.append(&chars[a..b].iter().collect::<String>(), 0.0, hit.clone());
                            at = b;
                        }
                        if at < chars.len() {
                            job.append(&chars[at..].iter().collect::<String>(), 0.0, plain.clone());
                        }
                        let g = ui.painter().layout_job(job);
                        ui.painter().galley(pos2(left + 66.0, row.center().y - g.size().y / 2.0), g, TEXT);
                    }
                });
                let active = cur_line.map(|l| (8.0 + (l - 1) as f32 * ROW_H, 8.0 + l as f32 * ROW_H));
                if layout::scroll_fade_at(&area, &cui, active) {
                    w.scroll_to = cur_line;
                }
            }
            // --- підвал ---
            let (foot, _) = ui.allocate_exact_size(vec2(w_win, 44.0), Sense::hover());
            ui.painter().rect_filled(foot, CornerRadius { nw: 0, ne: 0, sw: R3, se: R3 }, theme::SEARCH_FOOT);
            icons::paint(ui, Rect::from_center_size(pos2(foot.left() + 24.0, foot.center().y), vec2(16.0, 16.0)), "info", MUTE);
            ui.painter().text(pos2(foot.left() + 40.0, foot.center().y), Align2::LEFT_CENTER, "Лише читання: файли гри не змінюються", ip(12.5), MUTE);
            let at_pin = w.pin.as_ref().is_some_and(|p| Some(p.0) == w.file && Some(p.1) == cur_line);
            let place = match (w.file, cur_line) {
                (Some(f), Some(l)) if at_pin => format!("{} · рядок {l} · {}", w.files[f].0, w.pin.as_ref().map_or("", |p| p.2.as_str())),
                (Some(f), Some(l)) => format!("{} · рядок {l}", w.files[f].0),
                (Some(f), None) => w.files[f].0.clone(),
                _ => String::new(),
            };
            let mut x = foot.right() - 16.0;
            // «Закрити Esc»
            let cg = ui.painter().layout_no_wrap("Закрити".to_string(), ip(12.5), TEXT);
            let br = Rect::from_min_size(pos2(x - (cg.size().x + 64.0), foot.center().y - 14.0), vec2(cg.size().x + 64.0, 28.0));
            let bresp = ui.interact(br, ui.id().with("cv-close"), Sense::click());
            bresp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, "Закрити переглядач коду"));
            ui.painter().rect(br, CornerRadius::same(8), if bresp.hovered() { BTN_HOVER } else { BTN }, Stroke::new(1.0_f32, LINE), StrokeKind::Inside);
            ui.painter().galley(pos2(br.left() + 12.0, br.center().y - cg.size().y / 2.0), cg, TEXT);
            ui.painter().text(pos2(br.right() - 20.0, br.center().y), Align2::CENTER_CENTER, "Esc", mp(10.5), MUTE);
            if bresp.clicked() {
                close = true;
            }
            x = br.left() - 12.0;
            // «Копіювати» — поточний збіг з трьома рядками навколо
            let kg = ui.painter().layout_no_wrap("Копіювати".to_string(), ip(12.5), TEXT);
            let kr = Rect::from_min_size(pos2(x - (kg.size().x + 24.0), foot.center().y - 14.0), vec2(kg.size().x + 24.0, 28.0));
            let kresp = ui.interact(kr, ui.id().with("cv-copy"), Sense::click());
            kresp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, "Копіювати збіг з контекстом"));
            ui.painter().rect(kr, CornerRadius::same(8), if kresp.hovered() { BTN_HOVER } else { BTN }, Stroke::new(1.0_f32, LINE), StrokeKind::Inside);
            ui.painter().galley(pos2(kr.left() + 12.0, kr.center().y - kg.size().y / 2.0), kg, TEXT);
            if kresp.clicked() {
                if let Some(l) = cur_line {
                    copy = Some(copy_context(&w.files[w.file.unwrap_or(0)].0, &w.lines, l, w.q.trim(), w.case));
                }
            }
            let pg = ui.painter().layout_no_wrap(if w.status.is_empty() { place } else { w.status.clone() }, mp(12.0), MUTE);
            let px = kr.left() - 16.0 - pg.size().x;
            if px > foot.left() + 300.0 {
                ui.painter().galley(pos2(px, foot.center().y - pg.size().y / 2.0), pg, MUTE);
            }
        });
        if step != 0 && !w.hits.is_empty() {
            let n = if step > 0 { w.cur_hit + 1 } else { w.cur_hit + w.hits.len() - 1 };
            self.code_goto_hit(&mut w, n);
        }
        if let Some(l) = set_lang {
            w.lang = l;
            if let Some(fi) = w.file {
                let keep = w.scroll_to.take();
                self.code_open_file(&mut w, fi, None);
                w.scroll_to = keep;
            }
        }
        if let Some(fi) = open_file {
            let first = w.hits.iter().position(|h| h.0 == fi);
            match first {
                Some(h) => self.code_goto_hit(&mut w, h),
                None => self.code_open_file(&mut w, fi, None),
            }
        }
        if let Some(t) = copy {
            ctx.copy_text(t);
            self.message = "Скопійовано збіг з рядками навколо".into();
        }
        if !close {
            self.code_win = Some(w);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_line_is_shown_in_full_for_scrolling_but_a_huge_one_is_cut_around_the_match() {
        let long: String = "a;".repeat(1400) + "NEEDLE" + &"b;".repeat(1400);
        let (s, from) = shown_slice(&long, "NEEDLE", false, MAX_SHOWN);
        assert_eq!((s.chars().count(), from), (long.chars().count(), 0), "рядок до 6000 знаків показується цілком, його можна гортати вбік");
        let huge: String = "x".repeat(20_000) + "NEEDLE" + &"y".repeat(20_000);
        let (s, from) = shown_slice(&huge, "NEEDLE", false, MAX_SHOWN);
        assert!(s.contains("NEEDLE") && s.chars().count() <= MAX_SHOWN + 2 && from > 0, "завеликий рядок — фрагмент навколо збігу");
    }

    #[test]
    fn copying_a_match_in_a_minified_file_keeps_lines_short() {
        let long = |tag: &str| format!("{}{}{}", "a;".repeat(500), tag, "b;".repeat(500));
        let lines: Vec<String> = vec!["var x = 1;".into(), long("one"), long("two"), long("Options"), long("four"), "end".into()];
        let t = copy_context("libs/fpsmeter.js", &lines, 4, "Options", false);
        assert!(t.starts_with("=== libs/fpsmeter.js:4\n"));
        assert!(t.contains("     4 ▶ ") && t.contains("Options"), "рядок збігу лишається з самим збігом: {t}");
        assert!(t.lines().all(|l| l.chars().count() < 360), "жоден рядок не завдовжки в кілобайти");
        assert!(t.contains("     1   var x = 1;") && t.contains("     6   end"), "короткі рядки цілі");
    }
}
