//! Екран «Глосарій» (динамічний реляційний глосарій): записи, правила, пропозиції й залежності на весь центр, а також вікно
//! попереднього перегляду зміни «було → стане». Логіка — `transly-core` (`lex*.rs`), тут лише інтерфейс.

use super::*;
use crate::layout::{card_top, search_field, CARD_LINE};
use crate::state::LexAction;

/// Попередній перегляд оновлення залежних рядків.
pub(crate) struct LexPreview {
    pub title: String,
    pub plan: transly_core::lexsync::RefreshPlan,
    pub include_proofread: bool,
}

fn why_text(w: transly_core::lexsync::Why) -> &'static str {
    use transly_core::lexsync::Why::*;
    match w {
        Locked => "заблоковано",
        Detached => "від’єднано",
        ManualEdit => "текст правили руками",
        SourceChanged => "оригінал змінився",
        SourceGone => "рядка вже нема",
        NoRule => "правило вимкнене чи видалене",
        Unresolvable => "оригінал більше не розбирається",
        Proofread => "вичитаний",
    }
}

fn col_head(ui: &mut egui::Ui, text: &str, n: Option<usize>) {
    let g = ui.painter().layout_no_wrap(text.to_uppercase(), ipw(11.5, 600), MUTE);
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 26.0), Sense::hover());
    ui.painter().galley(pos2(r.left() + 12.0, r.center().y - g.size().y / 2.0), g.clone(), MUTE);
    if let Some(n) = n {
        ui.painter().text(pos2(r.left() + 12.0 + g.size().x + 8.0, r.center().y), Align2::LEFT_CENTER, n.to_string(), ip(11.5), DIM);
    }
    ui.painter().hline(r.x_range(), r.bottom() - 0.5, Stroke::new(1.0_f32, LINE));
}

impl App {
    /// Центр у режимі «Глосарій»: шапка з пошуком і три колонки.
    pub(crate) fn lex_screen(&mut self, ui: &mut egui::Ui) {
        // шапка
        let (h, _) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::hover());
        ui.painter().rect_filled(h, card_top(), PANEL);
        ui.painter().hline(h.x_range(), h.bottom(), Stroke::new(1.0_f32, LINE));
        let g = crate::layout::head_title(ui, "Глосарій");
        ui.painter().galley(pos2(h.left() + 14.0, h.center().y - g.size().y / 2.0), g, MUTE);
        let close_r = Rect::from_center_size(pos2(h.right() - 20.0, h.center().y), vec2(24.0, 24.0));
        let close = ui.interact(close_r, ui.id().with("lex-close"), Sense::click()).on_hover_text("Закрити глосарій (Esc)");
        close.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, "Закрити глосарій"));
        if close.hovered() {
            ui.painter().rect_filled(close_r, CornerRadius::same(8), GHOST_HOVER);
        }
        icons::paint(ui, Rect::from_center_size(close_r.center(), vec2(12.0, 12.0)), "close", if close.hovered() { TEXT } else { MUTE });
        let sr = Rect::from_min_max(pos2(h.left() + 110.0, h.top() + 5.0), pos2((close_r.left() - 8.0).min(h.left() + 110.0 + 320.0), h.bottom() - 5.0));
        let mut q = std::mem::take(&mut self.lex_q);
        search_field(ui, sr, &mut q, "Пошук запису", "Пошук у глосарії", "lex-q");
        self.lex_q = q;
        if close.clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) && !ui.memory(|m| m.focused().is_some()) {
            self.lex_open = false;
            return;
        }
        // вкладки: записи й правила | пам'ять, повтори, розбіжності (старі інструменти, перенесені сюди)
        let (tabs, _) = ui.allocate_exact_size(vec2(ui.available_width(), 32.0), Sense::hover());
        ui.painter().hline(tabs.x_range(), tabs.bottom() - 0.5, Stroke::new(1.0_f32, LINE));
        let mut tx = tabs.left() + 10.0;
        for (i, label) in ["Записи й правила", "Пам’ять, повтори, розбіжності"].iter().enumerate() {
            let g = ui.painter().layout_no_wrap((*label).to_string(), ip(12.5), if self.lex_tab == i { TEXT } else { MUTE });
            let r = Rect::from_min_size(pos2(tx, tabs.top() + 4.0), vec2(g.size().x + 20.0, 24.0));
            let resp = ui.interact(r, ui.id().with(("lex-tab", i)), Sense::click());
            resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, true, self.lex_tab == i, format!("Вкладка глосарія: {label}")));
            if self.lex_tab == i {
                ui.painter().rect_filled(r, CornerRadius::same(crate::theme::R2), over_color(BG, Color32::WHITE, 0.08));
            } else if resp.hovered() {
                ui.painter().rect_filled(r, CornerRadius::same(crate::theme::R2), GHOST_HOVER);
            }
            ui.painter().galley(pos2(r.left() + 10.0, r.center().y - g.size().y / 2.0), g, if self.lex_tab == i { TEXT } else { MUTE });
            if resp.clicked() {
                self.lex_tab = i;
            }
            tx = r.right() + 6.0;
        }
        if self.lex_tab == 1 {
            self.gl_only = Some(vec![3, 4, 5]);
            self.glossary_panel(ui);
            return;
        }
        self.gl_only = None;
        let body = ui.available_rect_before_wrap();
        let (w1, w2) = ((body.width() * 0.34).floor(), (body.width() * 0.28).floor());
        let c1 = Rect::from_min_size(body.min, vec2(w1, body.height()));
        let c2 = Rect::from_min_size(pos2(body.left() + w1, body.top()), vec2(w2, body.height()));
        let c3 = Rect::from_min_max(pos2(body.left() + w1 + w2, body.top()), body.max);
        for x in [c2.left(), c3.left()] {
            ui.painter().vline(x, body.y_range(), Stroke::new(1.0_f32, LINE));
        }
        let mut u1 = ui.new_child(egui::UiBuilder::new().max_rect(c1));
        u1.set_clip_rect(c1.intersect(ui.clip_rect()));
        self.lex_terms_col(&mut u1);
        let mut u2 = ui.new_child(egui::UiBuilder::new().max_rect(c2));
        u2.set_clip_rect(c2.intersect(ui.clip_rect()));
        self.lex_rules_col(&mut u2);
        let mut u3 = ui.new_child(egui::UiBuilder::new().max_rect(c3));
        u3.set_clip_rect(c3.intersect(ui.clip_rect()));
        self.lex_side_col(&mut u3);
        ui.allocate_rect(body, Sense::hover());
    }

    fn lex_terms_col(&mut self, ui: &mut egui::Ui) {
        let terms = self.st.glossary_terms();
        let q = self.lex_q.trim().to_lowercase();
        let shown: Vec<&transly_core::glossary::GlossaryTerm> = terms.iter().filter(|t| q.is_empty() || t.en.to_lowercase().contains(&q) || t.uk.to_lowercase().contains(&q)).collect();
        col_head(ui, "Записи", Some(terms.len()));
        let mut pick: Option<String> = None;
        let edit_h = 108.0;
        let list = Rect::from_min_max(ui.cursor().min, pos2(ui.max_rect().right(), ui.max_rect().bottom() - edit_h));
        let mut lui = ui.new_child(egui::UiBuilder::new().max_rect(list));
        if terms.is_empty() {
            crate::layout::empty_note(&mut lui, "Записів ще нема.\nДодайте перший унизу.");
        }
        let sel_pos = self.lex_sel.as_deref().and_then(|k| shown.iter().position(|t| t.en.to_lowercase() == k));
        let mut area = egui::ScrollArea::vertical().id_salt("lex-terms").auto_shrink([false; 2]);
        if let (Some(p), Some(4)) = (sel_pos, self.locate.take_if(|l| *l == 4)) {
            area = area.vertical_scroll_offset((p as f32 * 30.0 - (list.height() - 30.0) / 2.0).max(0.0));
        }
        let fade = area.show_rows(&mut lui, 30.0, shown.len(), |ui, range| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for i in range {
                let t = shown[i];
                let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::click());
                let sel = self.lex_sel.as_deref() == Some(t.en.to_lowercase().as_str());
                resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, true, sel, format!("Запис: {} → {}", t.en, t.uk)));
                if sel {
                    ui.painter().rect_filled(r.shrink2(vec2(6.0, 1.0)), CornerRadius::same(crate::theme::R2), self.chosen(Pane::Rows).0);
                } else if resp.hovered() {
                    ui.painter().rect_filled(r.shrink2(vec2(6.0, 1.0)), CornerRadius::same(crate::theme::R2), ROW_HOVER);
                }
                let en = fit_font(ui, &t.en, r.width() * 0.42, ip(12.5));
                let eg = ui.painter().layout_no_wrap(en, ip(12.5), TEXT);
                let ew = eg.size().x;
                ui.painter().galley(pos2(r.left() + 14.0, r.center().y - eg.size().y / 2.0), eg, TEXT);
                ui.painter().text(pos2(r.left() + 14.0 + ew + 6.0, r.center().y), Align2::LEFT_CENTER, "→", ip(12.5), DIM);
                let uk = fit_font(ui, &t.uk, r.width() - 14.0 - ew - 40.0, ip(12.5));
                ui.painter().text(pos2(r.left() + 14.0 + ew + 22.0, r.center().y), Align2::LEFT_CENTER, uk, ip(12.5), TEXT);
                if resp.clicked() {
                    pick = Some(t.en.to_lowercase());
                }
            }
        });
        crate::layout::scroll_fade(&fade, &lui, BG);
        if let Some(p) = sel_pos {
            if crate::layout::locate_button(&mut lui, list, 0.0, crate::layout::out_of_view(&fade, p as f32 * 30.0, (p + 1) as f32 * 30.0), false, "lex", "Повернутися до вибраного запису") {
                self.locate = Some(4);
                lui.ctx().request_repaint();
            }
        }
        if let Some(k) = pick {
            self.lex_sel = Some(k.clone());
            self.lex_edit = terms.iter().find(|t| t.en.to_lowercase() == k).map(|t| t.uk.clone()).unwrap_or_default();
        }
        if self.lex_sel.is_none() {
            // новий запис
            let r = Rect::from_min_max(pos2(ui.max_rect().left(), ui.max_rect().bottom() - edit_h), ui.max_rect().max);
            ui.painter().hline(r.x_range(), r.top(), Stroke::new(1.0_f32, LINE));
            let mut nui = ui.new_child(egui::UiBuilder::new().max_rect(r.shrink2(vec2(12.0, 8.0))));
            nui.label(RichText::new("Новий запис").size(crate::theme::snap(11.5)).color(MUTE));
            let mut add = false;
            // дві поля одне під одним: у вузькій колонці поряд вони обрізали підказки («Оригіна», «Перекл»)
            let w = nui.available_width();
            let a = stshell::input(&mut nui, &mut self.lex_new.0, "Оригінал", w);
            a.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::TextEdit, true, "Новий запис: оригінал"));
            // кнопка праворуч береться першою, поле «Переклад» займає решту: так нічого не виступає за колонку
            nui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let btn = ui.add(egui::Button::new("Додати").min_size(vec2(84.0, 26.0)));
                let bw = ui.available_width();
                let b = stshell::input(ui, &mut self.lex_new.1, "Переклад", bw);
                b.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::TextEdit, true, "Новий запис: переклад"));
                if btn.clicked() || (b.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter))) {
                    add = true;
                }
            });
            if add && !self.lex_new.0.trim().is_empty() && !self.lex_new.1.trim().is_empty() {
                self.message = self.st.add_term(self.lex_new.0.trim(), self.lex_new.1.trim());
                self.lex_new = (String::new(), String::new());
            }
        }
        // правка перекладу вибраного запису: після збереження показується перегляд зачеплених рядків
        if let Some(sel) = self.lex_sel.clone() {
            let r = Rect::from_min_max(pos2(ui.max_rect().left(), ui.max_rect().bottom() - edit_h), ui.max_rect().max);
            ui.painter().hline(r.x_range(), r.top(), Stroke::new(1.0_f32, LINE));
            let mut eui = ui.new_child(egui::UiBuilder::new().max_rect(r.shrink2(vec2(12.0, 8.0))));
            let mut del = false;
            let mut new_one = false;
            let mut full = false;
            eui.horizontal(|ui| {
                ui.label(RichText::new(format!("Переклад запису «{sel}»")).size(crate::theme::snap(11.5)).color(MUTE));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let confirm = self.lex_del;
                    if ui.add(egui::Label::new(RichText::new(if confirm { "Справді видалити?" } else { "Видалити" }).size(crate::theme::snap(11.5)).color(if confirm { BAD } else { MUTE })).sense(Sense::click())).clicked() {
                        del = true;
                    }
                    if ui.add(egui::Label::new(RichText::new("+ Новий").size(crate::theme::snap(11.5)).color(accent_text())).sense(Sense::click())).clicked() {
                        new_one = true;
                    }
                    if ui.add(egui::Label::new(RichText::new("Усі поля…").size(crate::theme::snap(11.5)).color(accent_text())).sense(Sense::click())).on_hover_text("Альтернативи, категорія, примітка, QA").clicked() {
                        full = true;
                    }
                });
            });
            if full {
                if let Some(t) = self.st.glossary_terms().into_iter().find(|t| t.en.to_lowercase() == sel) {
                    self.gl_form = Some(crate::glossary_panel::GlForm { was: Some(t.en.clone()), en: t.en.clone(), uk: t.uk.clone(), alt: transly_core::termedit::join_alts(t.alt.as_deref()), kind: t.kind.clone().unwrap_or_default(), note: t.note.clone().unwrap_or_default(), qa: t.qa != Some(false) });
                    self.lex_form_dlg = true;
                }
            }
            if new_one {
                self.lex_sel = None;
                self.lex_del = false;
            } else if del {
                if self.lex_del {
                    self.message = self.st.remove_glossary_term(&sel);
                    self.lex_sel = None;
                    self.lex_del = false;
                } else {
                    self.lex_del = true;
                }
            }
            let mut save = false;
            eui.horizontal(|ui| {
                let te = ui.add(egui::TextEdit::singleline(&mut self.lex_edit).desired_width(ui.available_width() - 96.0).font(ip(13.0)));
                te.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::TextEdit, true, "Переклад запису"));
                if ui.add(egui::Button::new("Зберегти").min_size(vec2(84.0, 26.0))).clicked() || (te.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter))) {
                    save = true;
                }
            });
            if save && !self.lex_edit.trim().is_empty() {
                let cur = self.st.glossary_terms().into_iter().find(|t| t.en.to_lowercase() == sel);
                if let Some(c) = cur {
                    if c.uk != self.lex_edit.trim() {
                        let form = transly_core::termedit::TermForm { en: c.en.clone(), uk: self.lex_edit.trim().to_string(), ..Default::default() };
                        self.message = self.st.save_term_form(&form, Some(&c.en));
                        let plan = self.st.lex_refresh_plan(false);
                        if !plan.changes.is_empty() || !plan.skipped.is_empty() {
                            self.lex_preview = Some(LexPreview { title: format!("«{}»: зміна зачепить залежні рядки", c.en), plan, include_proofread: false });
                        }
                    }
                }
            }
        }
    }

    fn lex_rules_col(&mut self, ui: &mut egui::Ui) {
        let rules = self.st.lex_rules();
        let counts = self.st.lex_rule_counts();
        col_head(ui, "Правила", Some(rules.len()));
        if rules.is_empty() {
            crate::layout::empty_note(ui, "Правил ще нема.\nПрийміть пропозицію справа.");
            return;
        }
        let mut toggle: Option<(String, bool)> = None;
        let mut refresh = false;
        let fade = egui::ScrollArea::vertical().id_salt("lex-rules").auto_shrink([false; 2]).show(ui, |ui| {
            for r in &rules {
                egui::Frame::new().fill(PANEL2).stroke(Stroke::new(1.0_f32, if r.off { LINE } else { CARD_LINE })).corner_radius(CornerRadius::same(8)).inner_margin(egui::Margin::symmetric(12, 8)).outer_margin(egui::Margin { left: 10, right: 10, top: 8, bottom: 0 }).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    let name: String = r.slots.iter().map(|s| match s {
                        transly_core::lex::Slot::Lit { dst, text } => dst.clone().unwrap_or_else(|| text.clone()),
                        transly_core::lex::Slot::Ref { kind, .. } => format!("{{{}}}", kind.rsplit('-').next().filter(|n| n.chars().all(|c| c.is_ascii_digit())).unwrap_or(kind)),
                        transly_core::lex::Slot::Rule { id } => format!("<{id}>"),
                        transly_core::lex::Slot::Many { id, .. } => format!("<{id}>…"),
                        transly_core::lex::Slot::Num => "{число}".into(),
                        transly_core::lex::Slot::Free => "{…}".into(),
                    }).collect();
                    ui.label(RichText::new(name).monospace().size(crate::theme::snap(12.0)).color(if r.off { DIM } else { TEXT }));
                    let n = counts.get(&r.id).copied().unwrap_or(0);
                    ui.label(RichText::new(format!("{} · {}{}", transly_core::plural::plural(n as i64, ["рядок", "рядки", "рядків"]), if r.scope.files.is_empty() { "усі файли".to_string() } else { r.scope.files.join(", ") }, if r.off { " · вимкнено" } else { "" })).size(crate::theme::snap(11.5)).color(MUTE));
                    ui.horizontal_wrapped(|ui| {
                        if ui.add(egui::Button::new(if r.off { "Увімкнути" } else { "Вимкнути" })).clicked() {
                            toggle = Some((r.id.clone(), !r.off));
                        }
                        if !r.off && ui.add(egui::Button::new("Оновити залежні")).on_hover_text("Перерахувати рядки, складені за цим правилом").clicked() {
                            refresh = true;
                        }
                    });
                });
            }
        });
        crate::layout::scroll_fade(&fade, ui, BG);
        if let Some((id, off)) = toggle {
            self.st.lex_set_rule_off(&id, off);
        }
        if refresh {
            let plan = self.st.lex_refresh_plan(false);
            self.lex_preview = Some(LexPreview { title: "Оновлення залежних рядків".into(), plan, include_proofread: false });
        }
    }

    fn lex_side_col(&mut self, ui: &mut egui::Ui) {
        let props: Vec<_> = self.st.lex_proposals().into_iter().filter(|p| !self.lex_hidden.contains(&p.name)).collect();
        col_head(ui, "Пропозиції", Some(props.len()));
        let mut adopt: Option<usize> = None;
        let mut hide: Option<usize> = None;
        let mut show: Option<usize> = None;
        let gen = self.st.lex_generated();
        let mut gen_all = false;
        let mut add_auto: Option<(String, String, Vec<String>)> = None;
        let mut add_cons: Option<(String, String)> = None;
        egui::ScrollArea::vertical().id_salt("lex-side").auto_shrink([false; 2]).show(ui, |ui| {
            if props.is_empty() {
                crate::layout::empty_note(ui, "Нових закономірностей не знайдено.\nВони шукаються серед надісланих і вичитаних рядків (від трьох подібних).");
            }
            for (i, p) in props.iter().enumerate() {
                egui::Frame::new().fill(PANEL2).stroke(Stroke::new(1.0_f32, CARD_LINE)).corner_radius(CornerRadius::same(8)).inner_margin(egui::Margin::symmetric(12, 8)).outer_margin(egui::Margin { left: 10, right: 10, top: 8, bottom: 0 }).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(RichText::new(&p.name).monospace().size(crate::theme::snap(12.0)).color(TEXT));
                    ui.label(RichText::new(format!("{} · нових записів: {} · збіг {}%", transly_core::plural::plural(p.support as i64, ["рядок", "рядки", "рядків"]), p.new_terms.len(), (p.confidence * 100.0).round() as i64)).size(crate::theme::snap(11.5)).color(MUTE));
                    if !p.new_terms.is_empty() {
                        let preview: Vec<String> = p.new_terms.iter().take(4).map(|t| format!("{} → {}", t.en, t.uk)).collect();
                        ui.label(RichText::new(preview.join(" · ")).size(crate::theme::snap(11.5)).color(DIM));
                    }
                    ui.horizontal_wrapped(|ui| {
                        if primary_button(ui, "Прийняти").on_hover_text("Прив’язує рядки до правила; текст перекладу не змінюється").clicked() {
                            adopt = Some(i);
                        }
                        if plain_button(ui, "Показати рядки").clicked() {
                            show = Some(i);
                        }
                        if plain_button(ui, "Приховати").clicked() {
                            hide = Some(i);
                        }
                    });
                });
            }
            if !gen.is_empty() {
                ui.add_space(8.0);
                col_head(ui, "Складені переклади", Some(gen.len()));
                for g in gen.iter().take(6) {
                    ui.label(RichText::new(format!("{} → {}", g.key, g.text)).size(crate::theme::snap(11.5)).color(MUTE));
                }
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.add_space(10.0);
                    if primary_button(ui, &format!("Записати чернетками ({})", gen.len())).clicked() {
                        gen_all = true;
                    }
                });
            }
            // слова, які ви вже перекладали однаково (автословник): окремі записи
            let (dict, idx, _running) = self.st.auto_candidates();
            if !idx.is_empty() {
                ui.add_space(10.0);
                col_head(ui, "Нові записи за вашими перекладами", Some(idx.len()));
                for &i in idx.iter().take(5) {
                    let p = &dict.pairs[i];
                    ui.horizontal(|ui| {
                        ui.add_space(10.0);
                        ui.label(RichText::new(format!("{} → {}", p.en, p.uk)).size(crate::theme::snap(12.0)).color(TEXT));
                        ui.label(RichText::new(format!("{}", p.rows)).size(crate::theme::snap(11.0)).color(DIM));
                        if ui.add(egui::Button::new("Додати")).clicked() {
                            add_auto = Some((p.en.clone(), p.uk.clone(), p.alts.iter().map(|a| a.0.clone()).collect()));
                        }
                    });
                }
            }
            // звороти з пропуском («take … off»), які рядки вже передають одним словом
            let (cons, _run) = self.st.mine_cards();
            let cons: Vec<_> = cons.iter().filter(|x| !self.st.is_dismissed("mine", &x.en)).take(4).collect();
            if !cons.is_empty() {
                ui.add_space(10.0);
                col_head(ui, "Звороти з пропуском", Some(cons.len()));
                for x in cons {
                    ui.horizontal(|ui| {
                        ui.add_space(10.0);
                        ui.label(RichText::new(format!("{} → {}", x.en, x.uk)).size(crate::theme::snap(12.0)).color(TEXT));
                        if ui.add(egui::Button::new("Додати")).clicked() {
                            add_cons = Some((x.en.clone(), x.uk.clone()));
                        }
                    });
                }
            }
            // залежності вибраного запису
            if let Some(sel) = self.lex_sel.clone() {
                let d = self.st.lex_term_deps(&sel);
                ui.add_space(10.0);
                col_head(ui, &format!("Де використовується: {sel}"), Some(d.rows.len()));
                if d.rows.is_empty() {
                    ui.label(RichText::new("Складених рядків із цим записом ще нема.").size(crate::theme::snap(11.5)).color(MUTE));
                }
                for r in d.rows.iter().take(40) {
                    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 22.0), Sense::click());
                    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, format!("Перейти до рядка {} {}", r.file, r.key)));
                    if resp.hovered() {
                        ui.painter().rect_filled(rect.shrink2(vec2(6.0, 0.0)), CornerRadius::same(crate::theme::R2), ROW_HOVER);
                    }
                    let state = match r.state {
                        transly_core::lex::LinkState::Linked => "прив’язаний",
                        transly_core::lex::LinkState::Overridden => "перевизначений",
                        transly_core::lex::LinkState::Detached => "від’єднаний",
                        transly_core::lex::LinkState::Locked => "заблокований",
                    };
                    ui.painter().text(pos2(rect.left() + 14.0, rect.center().y), Align2::LEFT_CENTER, format!("{} · {}", r.key, state), ip(11.5), MUTE);
                    if resp.clicked() {
                        let rr = vec![transly_core::groups::RowRef { file: r.file.clone(), key: r.key.clone() }];
                        self.message = self.st.show_rows(&format!("«{sel}»: де використовується"), &rr);
                        self.lex_open = false;
                    }
                }
            }
        });
        if let Some(i) = adopt {
            let p = props[i].clone();
            self.message = self.st.lex_adopt(&p);
        } else if let Some(i) = hide {
            self.lex_hidden.insert(props[i].name.clone());
        } else if let Some(i) = show {
            let rows: Vec<transly_core::groups::RowRef> = props[i].rows.iter().map(|r| transly_core::groups::RowRef { file: r.file.clone(), key: r.key.clone() }).collect();
            self.message = self.st.show_rows(&format!("Правило {}", props[i].name), &rows);
            self.lex_open = false;
        }
        if gen_all {
            self.message = self.st.lex_apply_generated(&gen);
        }
        if let Some((en, uk, alts)) = add_auto {
            self.message = self.st.auto_add(&en, &uk, &alts);
        }
        if let Some((en, uk)) = add_cons {
            self.message = self.st.add_term(&en, &uk);
        }
    }

    /// Вікно попереднього перегляду: «було → стане», конфлікти, вичитані (за вибором).
    pub(crate) fn lex_preview_window(&mut self, ctx: &egui::Context) {
        let Some(pv) = self.lex_preview.as_mut() else { return };
        let mut open = true;
        let (mut apply, mut cancel, mut toggled) = (false, false, false);
        let n = pv.plan.changes.len();
        let title = pv.title.clone();
        dlg(title).open(&mut open).collapsible(false).default_width(620.0).default_height(460.0).show(ctx, |ui| {
            let conflicts = pv.plan.conflicts();
            let proof = pv.plan.skipped.iter().filter(|s| s.why == transly_core::lexsync::Why::Proofread).count();
            ui.label(RichText::new(format!("Буде оновлено: {n} · конфліктів: {conflicts} · вичитаних: {proof}{}", if proof > 0 && !pv.include_proofread { " (пропущено)" } else { "" })).color(TEXT));
            ui.add_space(6.0);
            egui::ScrollArea::vertical().auto_shrink([false; 2]).max_height(300.0).show(ui, |ui| {
                for (file, key, before, after) in pv.plan.preview.iter().take(200) {
                    ui.label(RichText::new(format!("{file} · {key}")).size(crate::theme::snap(11.0)).color(DIM));
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new(before).color(MUTE));
                        ui.label(RichText::new("→").color(DIM));
                        ui.label(RichText::new(after).color(TEXT).strong());
                    });
                    ui.add_space(4.0);
                }
                if pv.plan.skipped.iter().any(|s| s.why != transly_core::lexsync::Why::Proofread || !pv.include_proofread) {
                    ui.add_space(6.0);
                    ui.label(RichText::new("Не оновлюється").size(crate::theme::snap(11.5)).color(MUTE));
                    for s in pv.plan.skipped.iter().take(100) {
                        ui.label(RichText::new(format!("{} · {} — {}{}", s.file, s.key, why_text(s.why), if s.would_be.is_empty() { String::new() } else { format!(" (було б: {})", s.would_be) })).size(crate::theme::snap(11.5)).color(DIM));
                    }
                }
            });
            ui.add_space(8.0);
            if proof > 0 && ui.checkbox(&mut pv.include_proofread, format!("Включити й вичитані рядки ({proof})")).changed() {
                toggled = true;
            }
            dialog::dlg_footer(ui, |ui| {
                if primary_button(ui, "Застосувати").clicked() {
                    apply = true;
                }
                if plain_button(ui, "Не оновлювати").clicked() {
                    cancel = true;
                }
            });
        });
        if toggled {
            let inc = self.lex_preview.as_ref().is_some_and(|p| p.include_proofread);
            if let Some(pv) = self.lex_preview.as_mut() {
                pv.plan = self.st.lex_refresh_plan(inc);
            }
        }
        if apply {
            if let Some(pv) = self.lex_preview.take() {
                self.message = self.st.lex_apply_refresh(&pv.plan);
            }
        } else if cancel || !open {
            self.lex_preview = None;
        }
    }
}

/// Підкреслення складових у таблиці (вибір власника, варіант З3): суцільне — взято з глосарія, хвиля — перевизначено вручну,
/// пунктир — від'єднано. Малюється лише для відрізків в одному рядку тексту.
pub(crate) fn paint_lex_underlines(painter: &egui::Painter, galley: &egui::Galley, origin: egui::Pos2, segs: &[transly_core::lexrule::Seg], state: transly_core::lex::LinkState) {
    use egui::text::CCursor;
    for s in segs {
        let (a, b) = (galley.pos_from_ccursor(CCursor::new(s.start)), galley.pos_from_ccursor(CCursor::new(s.end)));
        if (a.bottom() - b.bottom()).abs() > 1.0 || b.left() <= a.left() {
            continue;
        }
        let y = origin.y + a.bottom() + 1.5;
        let (x0, x1) = (origin.x + a.left(), origin.x + b.left());
        if s.over {
            let mut pts = Vec::new();
            let mut x = x0;
            let mut up = true;
            while x < x1 {
                pts.push(pos2(x, y + if up { -1.2 } else { 1.2 }));
                x += 2.0;
                up = !up;
            }
            pts.push(pos2(x1, y));
            painter.add(egui::Shape::line(pts, Stroke::new(1.3_f32, WARN)));
        } else if state == transly_core::lex::LinkState::Detached {
            painter.extend(egui::Shape::dashed_line(&[pos2(x0, y), pos2(x1, y)], Stroke::new(1.5_f32, MUTE), 3.0, 2.0));
        } else {
            painter.hline(x0..=x1, y, Stroke::new(2.0_f32, VIOLET));
        }
    }
}

impl App {
    /// Меню «⋯» складеного рядка (варіант М2 власника): заблокувати; для кожної складової — перевизначити, від'єднати, повернути;
    /// вимкнути правило для рядка; відкрити запис у глосарії.
    pub(crate) fn lex_row_menu(&mut self, ui: &mut egui::Ui, f: usize, r: usize) {
        let Some(info) = self.st.lex_row_info(f, r) else { return };
        let mut act: Option<LexAction> = None;
        let mut over: Option<([usize; 2], String)> = None;
        let mut open: Option<String> = None;
        if mi(ui, if info.lock { "Розблокувати рядок" } else { "Заблокувати рядок" }, true).on_hover_text("Заблокований рядок автоматичні зміни не чіпають").clicked() {
            act = Some(LexAction::Lock(!info.lock));
        }
        for (s, t) in info.parts.iter().zip(&info.texts) {
            menu_sep(ui);
            ui.label(RichText::new(format!("СКЛАДОВА «{t}»")).size(crate::theme::snap(11.0)).color(MUTE));
            if mi(ui, "Перевизначити…", true).clicked() {
                over = Some((s.src, t.clone()));
            }
            if s.over {
                if mi(ui, "Повернути з глосарія", true).clicked() {
                    act = Some(LexAction::Restore(s.src));
                }
            } else if mi(ui, "Від’єднати від глосарія", true).on_hover_text("Текст лишиться, але зміни запису його більше не чіпатимуть").clicked() {
                act = Some(LexAction::Detach(s.src));
            }
            if mi(ui, "Відкрити запис у глосарії", true).clicked() {
                open = Some(s.en.clone());
            }
        }
        menu_sep(ui);
        if mi(ui, if info.rule_off { "Увімкнути правило для рядка" } else { "Вимкнути правило для рядка" }, true).clicked() {
            act = Some(LexAction::RuleOff(!info.rule_off));
        }
        if let Some(a) = act {
            self.message = self.st.lex_row_action(f, r, a);
            ui.memory_mut(|m| m.close_popup());
        } else if let Some((src, t)) = over {
            self.lex_override = Some((f, r, src, t));
            ui.memory_mut(|m| m.close_popup());
        } else if let Some(en) = open {
            self.lex_sel = Some(en.to_lowercase());
            self.lex_edit = self.st.glossary_terms().into_iter().find(|t| t.en.to_lowercase() == en.to_lowercase()).map(|t| t.uk).unwrap_or_default();
            self.lex_open = true;
            ui.memory_mut(|m| m.close_popup());
        }
    }

    /// Вікно «Перевизначити складову»: свій текст замість успадкованого з глосарія.
    pub(crate) fn lex_override_window(&mut self, ctx: &egui::Context) {
        let Some((f, r, src, mut text)) = self.lex_override.clone() else { return };
        let mut open = true;
        let (mut ok, mut cancel) = (false, false);
        dlg("Перевизначити складову").open(&mut open).collapsible(false).default_width(420.0).show(ctx, |ui| {
            ui.label(RichText::new("Свій текст замість того, що дає запис глосарія. Решта рядка й далі оновлюється за глосарієм.").size(crate::theme::snap(12.0)).color(MUTE));
            ui.add_space(8.0);
            let te = ui.add(egui::TextEdit::singleline(&mut text).desired_width(f32::INFINITY).font(ip(14.0)));
            te.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::TextEdit, true, "Текст складової"));
            te.request_focus();
            if te.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                ok = true;
            }
            dialog::dlg_footer(ui, |ui| {
                if primary_button(ui, "Перевизначити").clicked() {
                    ok = true;
                }
                if plain_button(ui, "Скасувати").clicked() {
                    cancel = true;
                }
            });
        });
        self.lex_override = Some((f, r, src, text.clone()));
        if ok && !text.trim().is_empty() {
            self.message = self.st.lex_row_action(f, r, LexAction::Override(src, text.trim().to_string()));
            self.lex_override = None;
        } else if cancel || !open {
            self.lex_override = None;
        }
    }
}

impl App {
    /// Повна форма запису (альтернативи, категорія, примітка, QA, рід) у вікні: та сама форма, що була в старій панелі.
    pub(crate) fn lex_form_window(&mut self, ctx: &egui::Context) {
        if !self.lex_form_dlg {
            return;
        }
        if self.gl_form.is_none() {
            self.lex_form_dlg = false;
            return;
        }
        let mut open = true;
        dlg("Запис глосарія").open(&mut open).collapsible(false).default_width(520.0).show(ctx, |ui| {
            let w = ui.available_width();
            self.glossary_form(ui, w);
        });
        if !open {
            self.gl_form = None;
            self.lex_form_dlg = false;
        }
    }
}
