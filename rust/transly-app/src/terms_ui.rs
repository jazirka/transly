//! Терміни просто в редакторі: виділити слово → права кнопка (чи Ctrl+G) → «Додати термін…».
//! Працює з виділенням в оригіналі й у полі перекладу; наслідки видно одразу (підкреслення, повідомлення з числами).

use super::*;

/// Вікно «Додати термін» / «Змінити термін».
#[derive(Clone, Debug)]
pub(crate) struct TermPop {
    pub en: String,
    pub uk: String,
    /// Первісне слово, коли змінюємо наявний термін.
    pub was: Option<String>,
    /// Перший кадр: поставити курсор у потрібне поле.
    pub fresh: bool,
}

/// Слово навколо символа `at` (номери символів): літери, цифри, апостроф і дефіс усередині слова.
pub(crate) fn word_around(text: &str, at: usize) -> Option<(usize, usize)> {
    let cs: Vec<char> = text.chars().collect();
    let is_w = |c: char| c.is_alphanumeric() || c == '\'' || c == '’' || c == '-';
    let mut i = at.min(cs.len());
    if i == cs.len() || !is_w(cs[i]) {
        if i > 0 && is_w(cs[i - 1]) {
            i -= 1;
        } else {
            return None;
        }
    }
    let (mut a, mut b) = (i, i + 1);
    while a > 0 && is_w(cs[a - 1]) {
        a -= 1;
    }
    while b < cs.len() && is_w(cs[b]) {
        b += 1;
    }
    // апостроф чи дефіс на краю — не частина слова
    while a < b && matches!(cs[a], '\'' | '’' | '-') {
        a += 1;
    }
    while b > a && matches!(cs[b - 1], '\'' | '’' | '-') {
        b -= 1;
    }
    (a < b).then_some((a, b))
}

fn slice_chars(s: &str, a: usize, b: usize) -> String {
    s.chars().skip(a).take(b.saturating_sub(a)).collect()
}

impl App {
    /// Виділене слово оригіналу поточного рядка (текст), якщо воно є.
    fn selected_source(&self) -> Option<String> {
        let (f, r, a, b) = self.src_sel?;
        (self.st.file == Some(f) && self.st.row == Some(r) && a < b).then(|| slice_chars(&self.st.source_of(f, r), a, b).trim().to_string()).filter(|s| !s.is_empty())
    }

    /// Пара «слово → переклад» для поточного виділення: слово з оригіналу, переклад — з виділення в полі, а як його нема — з уже вивчених пар.
    pub(crate) fn term_pair(&self) -> (String, String) {
        let (Some(f), Some(r)) = (self.st.file, self.st.row) else { return Default::default() };
        let en = self.selected_source().unwrap_or_default();
        let uk = self.tr_sel.as_ref().filter(|(tf, tr, _)| (*tf, *tr) == (f, r)).map(|(_, _, t)| t.trim().to_string()).filter(|t| !t.is_empty());
        let uk = uk.or_else(|| {
            let known = self.st.terms().into_iter().find(|t| t.en.trim().to_lowercase() == en.to_lowercase()).map(|t| t.uk);
            known.or_else(|| self.st.learned_threads(f, r, &self.draft).into_iter().find(|l| l.en.to_lowercase() == en.to_lowercase()).map(|l| l.uk))
        });
        (en, uk.unwrap_or_default())
    }

    /// Відкриває меню «Додати термін» там, де клацнули.
    pub(crate) fn open_term_menu(&mut self, pos: egui::Pos2) {
        let (en, uk) = self.term_pair();
        if en.is_empty() && uk.is_empty() {
            return;
        }
        self.term_menu = Some((pos, en, uk));
    }

    fn open_term_pop(&mut self, en: String, uk: String) {
        let was = self.st.terms().into_iter().find(|t| t.en.trim().to_lowercase() == en.trim().to_lowercase()).map(|t| t.en);
        self.term_pop = Some(TermPop { en, uk, was, fresh: true });
    }

    /// Гарячі клавіші: Ctrl+G — вікно терміна, Ctrl+Q — додати одразу, коли пару відомо.
    pub(crate) fn term_keys(&mut self, ctx: &egui::Context) {
        if self.any_dialog() || self.term_pop.is_some() || self.st.file.is_none() {
            return;
        }
        let (en, uk) = self.term_pair();
        if en.is_empty() && uk.is_empty() {
            return;
        }
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::CTRL, egui::Key::G)) {
            self.term_menu = None;
            self.open_term_pop(en, uk);
        } else if !en.is_empty() && !uk.is_empty() && ctx.input_mut(|i| i.consume_key(egui::Modifiers::CTRL, egui::Key::Q)) {
            self.term_menu = None;
            self.message = self.st.add_term_from_editor(&en, &uk);
        }
    }

    pub(crate) fn term_menu_ui(&mut self, ctx: &egui::Context) {
        let Some((pos, en, uk)) = self.term_menu.clone() else { return };
        let short = |s: &str| if s.chars().count() > 26 { format!("{}…", s.chars().take(25).collect::<String>()) } else { s.to_string() };
        let exists = !en.is_empty() && self.st.terms().iter().any(|t| t.en.trim().to_lowercase() == en.to_lowercase());
        let mut act = 0u8;
        let area = egui::Area::new(egui::Id::new("term-menu")).order(egui::Order::Foreground).fixed_pos(pos).constrain(true).show(ctx, |ui| {
            egui::Frame::new().fill(PANEL).stroke(Stroke::new(1.0_f32, EDGE)).corner_radius(CornerRadius::same(R3)).shadow(ctx.style().visuals.popup_shadow).inner_margin(egui::Margin::same(6)).show(ui, |ui| {
                menu_style(ui);
                ui.set_min_width(300.0);
                if exists {
                    if mi(ui, format!("Змінити термін «{}»…  (Ctrl+G)", short(&en)), true).clicked() {
                        act = 1;
                    }
                    if mi(ui, format!("Видалити термін «{}»", short(&en)), true).clicked() {
                        act = 4;
                    }
                } else {
                    let label = if uk.is_empty() { format!("Додати термін «{}»…  (Ctrl+G)", short(&en)) } else if en.is_empty() { format!("Додати термін із «{}»…  (Ctrl+G)", short(&uk)) } else { format!("Додати термін «{}» → «{}»…  (Ctrl+G)", short(&en), short(&uk)) };
                    if mi(ui, label, true).clicked() {
                        act = 1;
                    }
                    if mi(ui, "Додати одразу без вікна  (Ctrl+Q)", !en.is_empty() && !uk.is_empty()).clicked() {
                        act = 2;
                    }
                    if !en.is_empty() {
                        menu_sep(ui);
                        if mi(ui, format!("Лишити «{}» як є (не перекладати)", short(&en)), true).clicked() {
                            act = 3;
                        }
                    }
                }
            });
        });
        let outside = ctx.input(|i| i.pointer.any_pressed()) && !area.response.contains_pointer();
        if act != 0 || outside || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.term_menu = None;
        }
        match act {
            1 => self.open_term_pop(en, uk),
            2 => self.message = self.st.add_term_from_editor(&en, &uk),
            3 => self.message = self.st.add_term_from_editor(&en, &en),
            4 => self.message = self.st.remove_glossary_term(&en),
            _ => {}
        }
    }

    pub(crate) fn term_pop_ui(&mut self, ctx: &egui::Context) {
        let Some(mut pop) = self.term_pop.clone() else { return };
        let (mut save, mut cancel) = (false, false);
        let screen = ctx.screen_rect();
        egui::Area::new(egui::Id::new("term-pop")).order(egui::Order::Foreground).fixed_pos(pos2(screen.center().x - 190.0, screen.top() + 140.0)).show(ctx, |ui| {
            egui::Frame::new().fill(theme::DIALOG_BG).stroke(Stroke::new(1.0_f32, EDGE)).corner_radius(CornerRadius::same(R3)).shadow(ctx.style().visuals.popup_shadow).inner_margin(egui::Margin::symmetric(16, 14)).show(ui, |ui| {
                ui.set_width(348.0);
                ui.label(RichText::new(if pop.was.is_some() { "Змінити термін" } else { "Додати термін" }).font(ipw(15.0, 500)).color(TEXT));
                ui.add_space(6.0);
                let field = |ui: &mut egui::Ui, label: &str, text: &mut String, focus: bool| {
                    ui.add_space(6.0);
                    ui.label(RichText::new(label).font(ip(12.0)).color(MUTE));
                    ui.add_space(3.0);
                    let r = ui.add(egui::TextEdit::singleline(text).desired_width(f32::INFINITY).margin(vec2(8.0, 6.0)).font(ip(13.0)));
                    r.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::TextEdit, true, label));
                    if focus {
                        r.request_focus();
                    }
                };
                let en_first = pop.en.trim().is_empty();
                let fresh = pop.fresh;
                field(ui, "Оригінал", &mut pop.en, fresh && en_first);
                field(ui, "Переклад", &mut pop.uk, fresh && !en_first);
                ui.add_space(4.0);
                let hint = if pop.uk.trim().is_empty() { "Введіть переклад" } else if pop.was.is_some() { "Поточний запис буде замінено" } else { "Переклад узято з виділення чи з вивчених пар" };
                ui.label(RichText::new(hint).font(ip(12.0)).color(DIM));
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    if glossary_panel::button28(ui, if pop.was.is_some() { "Зберегти" } else { "Додати" }, true).clicked() {
                        save = true;
                    }
                    if glossary_panel::button28(ui, "Скасувати", false).clicked() {
                        cancel = true;
                    }
                });
            });
        });
        pop.fresh = false;
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            cancel = true;
        }
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Enter)) {
            save = true;
        }
        if save && !pop.en.trim().is_empty() && !pop.uk.trim().is_empty() {
            self.message = self.st.add_term_from_editor(&pop.en, &pop.uk);
            self.term_pop = None;
        } else {
            self.term_pop = if cancel { None } else { Some(pop) };
        }
    }

    /// Виділення слів в оригіналі: перетягнути — діапазон, подвійний клік — слово, правий клік — слово під вказівником
    /// й меню «Додати термін». Ctrl+C копіює виділене.
    pub(crate) fn source_select(&mut self, ui: &mut egui::Ui, rect: Rect, galley: &std::sync::Arc<egui::Galley>, text: &str, f: usize, r: usize) {
        let id = ui.id().with(("src-sel", f, r));
        let resp = ui.interact(rect, id, Sense::CLICK | Sense::DRAG);
        let at = |p: egui::Pos2| galley.cursor_from_pos(p - rect.min).ccursor.index;
        let anchor_id = id.with("anchor");
        let Some(p) = resp.interact_pointer_pos().or_else(|| resp.hover_pos()) else {
            self.paint_source_sel(ui, rect, galley, f, r);
            return;
        };
        let i = at(p);
        if resp.drag_started_by(egui::PointerButton::Primary) {
            ui.ctx().memory_mut(|m| m.data.insert_temp(anchor_id, i));
            self.src_sel = Some((f, r, i, i));
        } else if resp.dragged_by(egui::PointerButton::Primary) {
            let a = ui.ctx().memory(|m| m.data.get_temp::<usize>(anchor_id)).unwrap_or(i);
            self.src_sel = Some((f, r, a.min(i), a.max(i)));
        } else if resp.double_clicked() {
            self.src_sel = word_around(text, i).map(|(a, b)| (f, r, a, b));
        } else if resp.clicked() {
            self.src_sel = None;
        }
        if resp.secondary_clicked() {
            let inside = self.src_sel.is_some_and(|(sf, sr, a, b)| (sf, sr) == (f, r) && a < b && (a..b).contains(&i));
            if !inside {
                self.src_sel = word_around(text, i).map(|(a, b)| (f, r, a, b));
            }
            if self.src_sel.is_some() {
                self.open_term_menu(p);
            }
        }
        if let Some((sf, sr, a, b)) = self.src_sel {
            if (sf, sr) == (f, r) && a < b && ui.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Copy))) {
                ui.ctx().copy_text(slice_chars(text, a, b));
            }
        }
        self.paint_source_sel(ui, rect, galley, f, r);
    }

    fn paint_source_sel(&self, ui: &egui::Ui, rect: Rect, galley: &egui::Galley, f: usize, r: usize) {
        let Some((sf, sr, a, b)) = self.src_sel else { return };
        if (sf, sr) != (f, r) || a >= b {
            return;
        }
        for (x0, x1, t, bt) in layout::galley_spans(galley, a, b) {
            ui.painter().rect_filled(Rect::from_min_max(rect.min + vec2(x0, t), rect.min + vec2(x1, bt)), 0.0, theme::over(BG, accent(), 0.35));
        }
    }
}
