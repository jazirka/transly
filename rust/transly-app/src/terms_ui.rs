//! Терміни просто в редакторі: виділити слово → права кнопка (чи Ctrl+G) → «Додати термін…».
//! Працює з виділенням в оригіналі й у полі перекладу; наслідки видно одразу (підкреслення, повідомлення з числами).

use super::*;

/// Скільки рядків має бути перекладено однаково, щоб слово стало кандидатом у глосарій (крапка біля слова).
pub(crate) const CANDIDATE_MIN_ROWS: usize = 8;

/// Як у меню додається термін: 0 — пункт відкриває вікно; 2 — поле прямо в меню (Enter додає); 3 — список уже відомих перекладів слова.
static TERM_UI: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

pub(crate) fn term_ui() -> u8 {
    TERM_UI.load(std::sync::atomic::Ordering::Relaxed)
}

#[cfg(test)]
pub(crate) fn set_term_ui(v: u8) {
    TERM_UI.store(v, std::sync::atomic::Ordering::Relaxed);
}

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
            let picked = egui::Id::new("term-picked");
            match term_ui() {
                // Б: поле в самому меню, Enter додає
                2 if !en.is_empty() => {
                    inbox_head(ui, &format!("«{}»", short(en).to_uppercase()));
                    let id = ui.id().with("term-inline");
                    let mut buf = ui.data_mut(|d| d.get_temp::<String>(id)).unwrap_or_else(|| uk.to_string());
                    let r = egui::Frame::new().inner_margin(egui::Margin::symmetric(8, 2)).show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(format!("{} →", short(en))).font(ip(12.5)).color(MUTE));
                            ui.add(egui::TextEdit::singleline(&mut buf).desired_width(f32::INFINITY).margin(vec2(8.0, 5.0)).font(ip(13.0)).hint_text(crate::theme::hint("переклад")))
                        })
                        .inner
                    });
                    let r = r.inner;
                    r.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::TextEdit, true, "Переклад терміна"));
                    if !r.has_focus() && !r.lost_focus() {
                        r.request_focus();
                    }
                    ui.data_mut(|d| d.insert_temp(id, buf.clone()));
                    let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    ui.label(RichText::new("⏎ додати · Esc скасувати").font(ip(11.5)).color(MUTE));
                    if enter && !buf.trim().is_empty() {
                        ui.data_mut(|d| d.insert_temp(picked, buf.trim().to_string()));
                        act = 6;
                    }
                }
                // В: уже відомі переклади слова: клік по одному додає термін
                3 if !en.is_empty() => {
                    let known = self.st.known_translations(en);
                    if !known.is_empty() {
                        inbox_head(ui, &format!("«{}» УЖЕ ПЕРЕКЛАДЕНО В ГРІ ЯК", short(en).to_uppercase()));
                        for (tr, n) in known.iter().take(5) {
                            if mi(ui, format!("{}  ({n} {})", short(tr), transly_core::plural::plural_form(*n as i64, ["рядок", "рядки", "рядків"])), true).clicked() {
                                ui.data_mut(|d| d.insert_temp(picked, tr.clone()));
                                act = 7;
                            }
                        }
                        menu_sep(ui);
                    }
                    if mi(ui, "Свій переклад…  (Ctrl+G)", true).clicked() {
                        act = 1;
                    }
                }
                _ => {
                    if mi(ui, label, true).clicked() {
                        act = 1;
                    }
                }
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
        // 6 (поле в меню) і 7 (відомий переклад): переклад узято з меню, додаємо одразу
        let (act, uk) = if act == 6 || act == 7 { (2, ctx.data_mut(|d| d.get_temp::<String>(egui::Id::new("term-picked"))).unwrap_or_default()) } else { (act, uk) };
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
                    ui.label(RichText::new(label).font(ip(12.5)).color(MUTE));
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
                // уже відомі переклади слова в грі: клік підставляє
                if pop.was.is_none() {
                    let known = self.st.known_translations(pop.en.trim());
                    if !known.is_empty() {
                        ui.add_space(6.0);
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = vec2(6.0, 4.0);
                            for (tr, n) in known.iter().take(5) {
                                let on = pop.uk.trim().to_lowercase() == tr.to_lowercase();
                                let g = ui.painter().layout_no_wrap(format!("{tr} · у {n}"), ip(12.0), if on { TEXT } else { MUTE });
                                let (chip, resp) = ui.allocate_exact_size(vec2(g.size().x + 16.0, 22.0), Sense::click());
                                resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, format!("Підставити переклад «{tr}»")));
                                let (fill, ring) = if on { (theme::over(PANEL, accent(), 0.18), accent_ring()) } else { (PANEL2, LINE) };
                                ui.painter().rect(chip, CornerRadius::same(11), if resp.hovered() { BTN_HOVER } else { fill }, Stroke::new(1.0_f32, ring), StrokeKind::Inside);
                                ui.painter().galley(pos2(chip.left() + 8.0, chip.center().y - g.size().y / 2.0), g, if on { TEXT } else { MUTE });
                                if resp.clicked() {
                                    pop.uk = tr.clone();
                                }
                            }
                        });
                    }
                }
                ui.add_space(4.0);
                // відмінки: термін упізнається в усіх формах без додаткових записів; тут видно, які форми розпізнає застосунок
                if let Some(forms) = transly_core::ukmorph::uk_forms(pop.uk.trim(), None) {
                    let pick: Vec<String> = [2usize, 4, 8].iter().filter_map(|&i| forms.get(i).and_then(|c| c.first()).cloned()).collect();
                    if pick.len() == 3 {
                        ui.add_space(6.0);
                        ui.label(RichText::new(format!("Форми розпізнаються самі: {}", pick.join(", "))).font(ip(12.5)).color(MUTE));
                    }
                }
                let hint = if pop.uk.trim().is_empty() { "Введіть переклад" } else if pop.was.is_some() { "Поточний запис буде замінено" } else { "Переклад узято з виділення чи з вивчених пар" };
                ui.label(RichText::new(hint).font(ip(12.5)).color(DIM));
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
                ui.label(RichText::new(meta).font(ip(12.5)).color(MUTE));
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
            ui.label(RichText::new("Терміни:").font(ip(12.5)).color(MUTE));
            for (i, (en, uk)) in chips.iter().enumerate() {
                let kg = ui.painter().layout_no_wrap(format!("Alt+{}", i + 1), mp(11.0), MUTE);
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
