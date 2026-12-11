//! Терміни просто в редакторі: виділити слово → права кнопка (чи Ctrl+G) → «Додати термін…».
//! Працює з виділенням в оригіналі й у полі перекладу; наслідки видно одразу (підкреслення, повідомлення з числами).

use super::*;

/// Скільки рядків має бути перекладено однаково, щоб слово стало кандидатом у глосарій (крапка біля слова).
pub(crate) const CANDIDATE_MIN_ROWS: usize = 8;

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

/// Картка терміна при наведенні на підкреслене слово оригіналу.
#[derive(Clone, Debug)]
pub(crate) struct TermCard {
    pub en: String,
    pub f: usize,
    pub r: usize,
    pub anchor: Rect,
    /// Коли наведення почалось і востаннє бачили вказівник на слові (секунди годинника egui).
    pub since: f64,
    pub last: f64,
    /// Скільки рядків проєкту мають слово й скільки з них перекладено інакше (рахується раз, коли картка з'являється).
    pub effect: Option<(usize, usize)>,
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

    pub(crate) fn open_term_pop(&mut self, en: String, uk: String) {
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

    /// Пункти меню про термін (для меню слова й для меню рядка). Повертає вибрану дію: 1 вікно, 2 додати одразу, 3 лишити як є, 4 видалити, 5 заборонити.
    pub(crate) fn term_menu_items(&self, ui: &mut egui::Ui, en: &str, uk: &str) -> u8 {
        let short = |s: &str| if s.chars().count() > 26 { format!("{}…", s.chars().take(25).collect::<String>()) } else { s.to_string() };
        let low = |s: &str| s.trim().to_lowercase();
        let existing = if en.is_empty() { None } else { self.st.terms().into_iter().find(|t| low(&t.en) == low(en)) };
        let mut act = 0u8;
        if let Some(t) = &existing {
            if mi(ui, format!("Змінити термін «{}»…  (Ctrl+G)", short(en)), true).clicked() {
                act = 1;
            }
            if !uk.is_empty() && low(uk) != low(&t.uk) && mi(ui, format!("Заборонити переклад «{}» для «{}»", short(uk), short(en)), true).clicked() {
                act = 5;
            }
            if mi(ui, format!("Видалити термін «{}»", short(en)), true).clicked() {
                act = 4;
            }
        } else {
            let label = if uk.is_empty() { format!("Додати термін «{}»…  (Ctrl+G)", short(en)) } else if en.is_empty() { format!("Додати термін із «{}»…  (Ctrl+G)", short(uk)) } else { format!("Додати термін «{}» → «{}»…  (Ctrl+G)", short(en), short(uk)) };
            if mi(ui, label, true).clicked() {
                act = 1;
            }
            if mi(ui, "Додати одразу без вікна  (Ctrl+Q)", !en.is_empty() && !uk.is_empty()).clicked() {
                act = 2;
            }
            if !en.is_empty() {
                menu_sep(ui);
                if mi(ui, format!("Лишити «{}» як є (не перекладати)", short(en)), true).clicked() {
                    act = 3;
                }
            }
        }
        act
    }

    /// Виконує вибрану в меню дію над парою.
    pub(crate) fn term_act(&mut self, act: u8, en: String, uk: String) {
        match act {
            1 => self.open_term_pop(en, uk),
            2 => self.message = self.st.add_term_from_editor(&en, &uk),
            3 => self.message = self.st.add_term_from_editor(&en, &en),
            4 => self.message = self.st.remove_glossary_term(&en),
            5 => self.message = self.st.ban_term_translation(&en, &uk),
            _ => {}
        }
    }

    pub(crate) fn term_menu_ui(&mut self, ctx: &egui::Context) {
        let Some((pos, en, uk)) = self.term_menu.clone() else { return };
        let mut act = 0u8;
        let area = egui::Area::new(egui::Id::new("term-menu")).order(egui::Order::Foreground).fixed_pos(pos).constrain(true).show(ctx, |ui| {
            egui::Frame::new().fill(PANEL).stroke(Stroke::new(1.0_f32, EDGE)).corner_radius(CornerRadius::same(R3)).shadow(ctx.style().visuals.popup_shadow).inner_margin(egui::Margin::same(6)).show(ui, |ui| {
                menu_style(ui);
                ui.set_min_width(300.0);
                act = self.term_menu_items(ui, &en, &uk);
            });
        });
        let outside = ctx.input(|i| i.pointer.any_pressed()) && !area.response.contains_pointer();
        if act != 0 || outside || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.term_menu = None;
        }
        self.term_act(act, en, uk);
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
                // відмінки: термін упізнається в усіх формах без додаткових записів; тут видно, які форми розпізнає застосунок
                if let Some(forms) = transly_core::ukmorph::uk_forms(pop.uk.trim(), None) {
                    let pick: Vec<String> = [2usize, 4, 8].iter().filter_map(|&i| forms.get(i).and_then(|c| c.first()).cloned()).collect();
                    if pick.len() == 3 {
                        ui.add_space(6.0);
                        ui.label(RichText::new(format!("Форми розпізнаються самі: {}", pick.join(", "))).font(ip(12.0)).color(MUTE));
                    }
                }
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
        // зона виділення — уся ширина блоку оригіналу (з відступами) і трохи нижче тексту, а не лише межі самих літер: як у Windows,
        // протягування можна починати з порожнього місця праворуч від рядка чи в полі зліва
        let area = ui.max_rect();
        let hit = Rect::from_min_max(pos2(area.left().min(rect.left()), rect.top() - 4.0), pos2(area.right().max(rect.right()), rect.bottom() + 6.0));
        let resp = ui.interact(hit, id, Sense::CLICK | Sense::DRAG);
        let at = |p: egui::Pos2| galley.cursor_from_pos(p - rect.min).ccursor.index;
        let anchor_id = id.with("anchor");
        let Some(p) = resp.interact_pointer_pos().or_else(|| resp.hover_pos()) else {
            self.paint_source_sel(ui, rect, galley, f, r);
            return;
        };
        let i = at(p);
        let len = text.chars().count();
        // курсор-«I» над текстом: видно, що його можна виділяти
        if resp.hovered() || resp.dragged() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Text);
        }
        let shift = ui.input(|inp| inp.modifiers.shift);
        if resp.triple_clicked() {
            // три кліки — весь текст
            self.src_sel = Some((f, r, 0, len));
        } else if resp.double_clicked() {
            // два кліки — слово
            self.src_sel = word_around(text, i).map(|(a, b)| (f, r, a, b));
        } else if resp.drag_started_by(egui::PointerButton::Primary) {
            // протягування з Shift продовжує наявне виділення від його початку
            // виділення починається там, де натиснули кнопку, а не там, де вказівник був, коли egui визнав рух протягуванням (кілька пікселів пізніше)
            let press = ui.input(|inp| inp.pointer.press_origin()).map_or(i, at);
            let base = self.src_sel.filter(|s| shift && (s.0, s.1) == (f, r)).map_or(press, |s| s.2);
            ui.ctx().memory_mut(|m| m.data.insert_temp(anchor_id, base));
            self.src_sel = Some((f, r, base.min(i), base.max(i)));
        } else if resp.dragged_by(egui::PointerButton::Primary) {
            let a = ui.ctx().memory(|m| m.data.get_temp::<usize>(anchor_id)).unwrap_or(i);
            self.src_sel = Some((f, r, a.min(i), a.max(i)));
        } else if resp.clicked() {
            // Shift+клік розтягує виділення до місця кліку; звичайний клік знімає виділення
            match self.src_sel.filter(|s| shift && (s.0, s.1) == (f, r) && s.2 < s.3) {
                Some((_, _, a, b)) => {
                    let (lo, hi) = if i < a { (i, b) } else { (a, i.max(b.min(i))) };
                    self.src_sel = Some((f, r, lo, hi));
                }
                None => self.src_sel = None,
            }
        }
        // Ctrl+A над оригіналом виділяє весь текст
        if resp.hovered() && ui.input_mut(|inp| inp.consume_key(egui::Modifiers::COMMAND, egui::Key::A)) {
            self.src_sel = Some((f, r, 0, len));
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
            // напівпрозора підсвітка: малюється поверх уже намальованого тексту, тож літери крізь неї видно
            let a = accent();
            ui.painter().rect_filled(Rect::from_min_max(rect.min + vec2(x0, t), rect.min + vec2(x1, bt)), 2.0, Color32::from_rgba_unmultiplied(a.r(), a.g(), a.b(), 70));
        }
    }

    /// Слово оригіналу під вказівником: запам'ятовує, де воно, щоб показати картку.
    pub(crate) fn hover_term(&mut self, ctx: &egui::Context, en: &str, f: usize, r: usize, anchor: Rect) {
        let now = ctx.input(|i| i.time);
        match &mut self.term_card {
            Some(c) if c.en == en && (c.f, c.r) == (f, r) => {
                c.last = now;
                c.anchor = anchor;
            }
            _ => self.term_card = Some(TermCard { en: en.to_string(), f, r, anchor, since: now, last: now, effect: None }),
        }
    }

    /// Картка: «слово → переклад», скільки рядків його вживають і дії. Лишається, поки вказівник на слові чи на картці.
    pub(crate) fn term_card_ui(&mut self, ctx: &egui::Context) {
        let Some(mut card) = self.term_card.clone() else { return };
        let now = ctx.input(|i| i.time);
        let hovered_word = now - card.last < 0.06;
        let term = self.st.terms().into_iter().find(|t| t.en.trim().to_lowercase() == card.en.trim().to_lowercase());
        let Some(term) = term else {
            self.term_card = None;
            return;
        };
        if self.term_menu.is_some() || self.term_pop.is_some() || self.any_dialog() {
            self.term_card = None;
            return;
        }
        if now - card.since < 0.12 && hovered_word {
            // як швидка підказка: з'являється за мить
            ctx.request_repaint_after(std::time::Duration::from_millis(40));
            self.term_card = Some(card);
            return;
        }
        if card.effect.is_none() {
            card.effect = Some(self.st.term_effect(&term.en, &term.uk));
        }
        let (all, diff) = card.effect.unwrap_or_default();
        let mut act = 0u8;
        // картка стоїть НАД словом (її низ біля верху слова): знизу лежить поле перекладу, і відповідник терміна в ньому має лишатися видним
        let area = egui::Area::new(egui::Id::new("term-card")).order(egui::Order::Tooltip).pivot(Align2::LEFT_BOTTOM).fixed_pos(card.anchor.left_top() + vec2(-6.0, -4.0)).constrain(true).show(ctx, |ui| {
            // невидимий місток між словом і карткою, щоб картка не зникала по дорозі до неї
            egui::Frame::new().fill(PANEL).stroke(Stroke::new(1.0_f32, EDGE)).corner_radius(CornerRadius::same(R3)).shadow(ctx.style().visuals.popup_shadow).inner_margin(egui::Margin::symmetric(14, 12)).show(ui, |ui| {
                ui.set_width(300.0);
                ui.label(RichText::new(format!("{} → {}", term.en, term.uk)).font(ipw(13.0, 600)).color(TEXT));
                let mut meta = format!("Використано у {}", transly_core::plural::plural(all as i64, ["рядку", "рядках", "рядках"]));
                if diff > 0 {
                    meta += &format!(" · у {diff} перекладено інакше");
                }
                if let Some(alt) = term.alt.as_ref().filter(|a| !a.is_empty()) {
                    meta += &format!(" · також: {}", alt.join(", "));
                }
                ui.label(RichText::new(meta).font(ip(12.0)).color(MUTE));
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    if glossary_panel::button28(ui, "Змінити", false).clicked() {
                        act = 1;
                    }
                    if glossary_panel::button28(ui, "Не термін тут", false).clicked() {
                        act = 2;
                    }
                });
            });
        });
        // вказівник «у картці», поки він на ній, на слові чи на проміжку між ними
        let inside = ctx.input(|i| i.pointer.latest_pos()).is_some_and(|p| area.response.rect.union(card.anchor).expand(2.0).contains(p));
        if act != 0 || (!hovered_word && !inside && now - card.last > 0.25) {
            self.term_card = None;
        } else {
            ctx.request_repaint_after(std::time::Duration::from_millis(60));
            self.term_card = Some(card.clone());
        }
        match act {
            1 => self.open_term_pop(term.en.clone(), term.uk.clone()),
            2 => self.message = self.st.skip_term_here(card.f, card.r, &term.en),
            _ => {}
        }
    }

    /// Терміни оригіналу, яких у перекладі ще нема: чипи під полем, Alt+1…9 вставляє переклад на місце курсора.
    pub(crate) fn term_chips(&mut self, ui: &mut egui::Ui, f: usize, r: usize, field: egui::Id, focused: bool) {
        let terms = self.st.terms();
        let mut seen = std::collections::HashSet::new();
        let chips: Vec<(String, String)> = self
            .st
            .source_marks(f, r)
            .into_iter()
            .filter_map(|(_, _, ti)| terms.get(ti).filter(|_| seen.insert(ti)))
            .filter(|t| !transly_core::glossary::target_has_term(&self.draft, &t.uk, t.alt.as_deref().unwrap_or(&[])))
            .map(|t| (t.en.clone(), t.uk.clone()))
            .take(9)
            .collect();
        if chips.is_empty() {
            return;
        }
        const KEYS: [egui::Key; 9] = [egui::Key::Num1, egui::Key::Num2, egui::Key::Num3, egui::Key::Num4, egui::Key::Num5, egui::Key::Num6, egui::Key::Num7, egui::Key::Num8, egui::Key::Num9];
        let mut pick: Option<usize> = None;
        if focused {
            for (i, k) in KEYS.iter().enumerate().take(chips.len()) {
                if ui.input_mut(|inp| inp.consume_key(egui::Modifiers::ALT, *k)) {
                    pick = Some(i);
                }
            }
        }
        ui.add_space(8.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
            ui.label(RichText::new("Терміни:").font(ip(12.0)).color(MUTE));
            for (i, (en, uk)) in chips.iter().enumerate() {
                let kg = ui.painter().layout_no_wrap(format!("Alt+{}", i + 1), mp(10.5), MUTE);
                let tg = ui.painter().layout_no_wrap(uk.clone(), ip(12.5), TEXT);
                let (rect, resp) = ui.allocate_exact_size(vec2(8.0 + kg.size().x + 8.0 + tg.size().x + 10.0, 24.0), Sense::click());
                resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, format!("Вставити «{uk}» (Alt+{})", i + 1)));
                ui.painter().rect(rect, CornerRadius::same(8), if resp.hovered() { BTN_HOVER } else { Color32::TRANSPARENT }, Stroke::new(1.0_f32, EDGE), StrokeKind::Inside);
                ui.painter().galley(pos2(rect.left() + 8.0, rect.center().y - kg.size().y / 2.0), kg.clone(), MUTE);
                ui.painter().galley(pos2(rect.left() + 8.0 + kg.size().x + 8.0, rect.center().y - tg.size().y / 2.0), tg, TEXT);
                if resp.on_hover_text(format!("{en} → {uk}")).clicked() {
                    pick = Some(i);
                }
            }
        });
        if let Some(i) = pick {
            let text = chips[i].1.clone();
            self.insert_at_cursor(ui.ctx(), field, &text);
        }
    }

    /// Вставляє текст у поле перекладу на місце курсора (виділене замінюється).
    pub(crate) fn insert_at_cursor(&mut self, ctx: &egui::Context, field: egui::Id, text: &str) {
        let mut state = egui::TextEdit::load_state(ctx, field).unwrap_or_default();
        let total = self.draft.chars().count();
        let (a, b) = state.cursor.char_range().map_or((total, total), |c| (c.primary.index.min(c.secondary.index).min(total), c.primary.index.max(c.secondary.index).min(total)));
        let byte = |n: usize| self.draft.char_indices().nth(n).map_or(self.draft.len(), |(i, _)| i);
        let (ba, bb) = (byte(a), byte(b));
        // слова не злипаються: пропуск перед вставкою після літери й після неї перед літерою
        let before = self.draft[..ba].chars().next_back().is_some_and(|c| c.is_alphanumeric());
        let after = self.draft[bb..].chars().next().is_some_and(|c| c.is_alphanumeric());
        let text = format!("{}{}{}", if before { " " } else { "" }, text, if after { " " } else { "" });
        self.draft.replace_range(ba..bb, &text);
        let at = a + text.chars().count();
        state.cursor.set_char_range(Some(egui::text::CCursorRange::one(egui::text::CCursor::new(at))));
        state.store(ctx, field);
        ctx.memory_mut(|m| m.request_focus(field));
    }
}
