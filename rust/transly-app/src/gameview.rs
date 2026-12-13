//! «Як у грі»: текст рядка так, як його покаже вікно повідомлень гри, — шрифт самої гри (з її `fonts/gamefont.css`), кольори `\C[n]`,
//! піктограми `\I[n]` з `IconSet.png`, імена `\N[n]`, форми за родом героя (`\SEX[чол|жін]`, `слово|слово`). Одна картка під оригіналом
//! і одна під перекладом. Коли вказівник над карткою, показується «програмна» версія: коди розшифровано словами, звичайним шрифтом.

use super::*;
use transly_core::gender;

/// Розмір тексту гри в картці (у грі 28 px у вікні 816 px; тут пропорційно).
const GAME_TEXT_SIZE: f32 = 15.0;

/// Чи є що показувати «як у грі»: керівні коди чи форми за родом.
pub(crate) fn needs_view(text: &str) -> bool {
    text.contains('\\') || gender::has_forms(text)
}

impl App {
    /// Макет тексту гри: кольори, імена, місця під піктограми. Повертає розклад і де малювати піктограми (номер символа місця).
    pub(crate) fn game_layout(&mut self, ctx: &egui::Context, text: &str, female: bool, font: &FontId, space_w: f32, wrap: f32) -> (egui::text::LayoutJob, Vec<(usize, egui::TextureHandle)>) {
        use egui::text::{LayoutJob, TextFormat};
        let resolved = gender::resolve(text, female);
        let chars: Vec<char> = resolved.chars().collect();
        let mut job = LayoutJob::default();
        let mut slots: Vec<(usize, egui::TextureHandle)> = Vec::new();
        let (mut color, mut buf, mut count) = (Color32::WHITE, String::new(), 0usize);
        let line_h = font.size * 1.5;
        let flush = |job: &mut LayoutJob, buf: &mut String, count: &mut usize, c: Color32| {
            if !buf.is_empty() {
                job.append(buf, 0.0, TextFormat { font_id: font.clone(), color: c, line_height: Some(line_h), ..Default::default() });
                *count += buf.chars().count();
                buf.clear();
            }
        };
        let nbsp_count = ((crate::pictures::INLINE_ICON + 3.0) / space_w.max(1.0)).ceil().max(1.0) as usize;
        let mut i = 0usize;
        while i < chars.len() {
            if chars[i] != '\\' {
                buf.push(chars[i]);
                i += 1;
                continue;
            }
            if chars.get(i + 1) == Some(&'\\') {
                buf.push('\\');
                i += 2;
                continue;
            }
            if chars.get(i + 1).is_some_and(|c| "{}.|!><^$".contains(*c)) {
                i += 2;
                continue;
            }
            let name: String = chars[i + 1..].iter().take_while(|c| c.is_ascii_alphabetic()).collect();
            let after = i + 1 + name.len();
            if !name.is_empty() && chars.get(after) == Some(&'[') {
                if let Some(end) = chars[after..].iter().position(|c| *c == ']') {
                    let n: usize = chars[after + 1..after + end].iter().collect::<String>().parse().unwrap_or(0);
                    let raw: String = chars[i..=after + end].iter().collect();
                    match name.to_uppercase().as_str() {
                        "C" => {
                            flush(&mut job, &mut buf, &mut count, color);
                            color = if n == 0 { Color32::WHITE } else { GAME_COLORS.get(n).map_or(Color32::WHITE, |(r, g, b)| Color32::from_rgb(*r, *g, *b)) };
                        }
                        "N" => match self.st.actor_name(n) {
                            Some(a) => buf.push_str(&a),
                            None => buf.push_str(&raw),
                        },
                        "I" => match self.icon16(ctx, n) {
                            Some(tex) => {
                                flush(&mut job, &mut buf, &mut count, color);
                                slots.push((count, tex));
                                buf.extend(std::iter::repeat_n('\u{a0}', nbsp_count));
                            }
                            None => buf.push_str(&raw),
                        },
                        _ => buf.push_str(&raw),
                    }
                    i = after + end + 1;
                    continue;
                }
            }
            buf.push('\\');
            i += 1;
        }
        flush(&mut job, &mut buf, &mut count, color);
        job.wrap.max_width = wrap;
        (job, slots)
    }

    /// Текст без керівних кодів для підказки: коди розшифровано словами (`\C[2]` зникає, `\I[5]` → «[іконка 5]», `\N[1]` → ім'я), форми — за обраним родом.
    pub(crate) fn plain_text(&self, text: &str, female: bool) -> String {
        let resolved = gender::resolve(text, female);
        let chars: Vec<char> = resolved.chars().collect();
        let mut out = String::new();
        let mut i = 0usize;
        while i < chars.len() {
            if chars[i] != '\\' {
                out.push(chars[i]);
                i += 1;
                continue;
            }
            if chars.get(i + 1) == Some(&'\\') {
                out.push('\\');
                i += 2;
                continue;
            }
            if chars.get(i + 1).is_some_and(|c| "{}.|!><^$".contains(*c)) {
                i += 2;
                continue;
            }
            let name: String = chars[i + 1..].iter().take_while(|c| c.is_ascii_alphabetic()).collect();
            let after = i + 1 + name.len();
            if !name.is_empty() {
                if chars.get(after) == Some(&'[') {
                    if let Some(end) = chars[after..].iter().position(|c| *c == ']') {
                        let n: usize = chars[after + 1..after + end].iter().collect::<String>().parse().unwrap_or(0);
                        match name.to_uppercase().as_str() {
                            "C" => {}
                            "N" => out.push_str(&self.st.actor_name(n).unwrap_or_else(|| format!("[ім’я {n}]"))),
                            "I" => out.push_str(&format!("[іконка {n}]")),
                            "V" => out.push_str(&format!("[змінна {n}]")),
                            "P" => out.push_str(&format!("[член групи {n}]")),
                            _ => out.push_str(&chars[i..=after + end].iter().collect::<String>()),
                        }
                        i = after + end + 1;
                        continue;
                    }
                }
                if name.eq_ignore_ascii_case("g") {
                    out.push_str("[валюта]");
                    i = after;
                    continue;
                }
            }
            out.push('\\');
            i += 1;
        }
        out
    }

    /// Картка «Як у грі» для одного тексту (оригіналу чи перекладу). Нічого не малює, коли кодів і форм у тексті немає.
    pub(crate) fn game_view(&mut self, ui: &mut egui::Ui, id: egui::Id, whose: &str, text: &str) {
        if text.trim().is_empty() {
            return;
        }
        let ctx = ui.ctx().clone();
        let female = self.preview_female;
        let has_forms = gender::has_forms(text);
        let font = theme::game_font(&ctx, GAME_TEXT_SIZE);
        let space_w = ui.fonts(|f| f.glyph_width(&font, '\u{a0}'));
        let inner = (ui.available_width() - 28.0).max(60.0);
        let (job, slots) = self.game_layout(&ctx, text, female, &font, space_w, inner);
        let galley = ui.fonts(|f| f.layout_job(job));
        let plain = self.plain_text(text, female);
        let mut toggle = false;
        egui::Frame::new().fill(Color32::from_rgb(0x10, 0x10, 0x18)).stroke(Stroke::new(1.0_f32, LINE)).corner_radius(CornerRadius::same(8)).inner_margin(egui::Margin::symmetric(14, 10)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            let (head, _) = ui.allocate_exact_size(vec2(ui.available_width(), 20.0), Sense::hover());
            let lg = ui.painter().layout_no_wrap(format!("ЯК У ГРІ · {}", whose.to_uppercase()), ip(11.0), MUTE);
            ui.painter().galley(pos2(head.left(), head.center().y - lg.size().y / 2.0), lg, MUTE);
            if has_forms {
                let label = if female { "♀ Жінка" } else { "♂ Чоловік" };
                let g = ui.painter().layout_no_wrap(label.to_string(), ip(12.0), TEXT);
                let r = Rect::from_min_size(pos2(head.right() - g.size().x - 20.0, head.top()), vec2(g.size().x + 20.0, 20.0));
                let resp = ui.interact(r, id.with("sex"), Sense::click());
                resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, format!("Рід героя для перегляду: {}", if female { "жінка" } else { "чоловік" })));
                ui.painter().rect(r, CornerRadius::same(6), if resp.hovered() { BTN_HOVER } else { PANEL2 }, Stroke::new(1.0_f32, LINE), StrokeKind::Inside);
                ui.painter().galley(pos2(r.left() + 10.0, r.center().y - g.size().y / 2.0), g, TEXT);
                if resp.on_hover_text("Як рядок виглядатиме для героя чоловічого чи жіночого роду (клік — перемкнути)").clicked() {
                    toggle = true;
                }
            }
            ui.add_space(4.0);
            let (rect, resp) = ui.allocate_exact_size(galley.size().max(vec2(10.0, 4.0)), Sense::hover());
            ui.painter().galley(rect.min, galley.clone(), Color32::WHITE);
            crate::pictures::paint_icon_slots(ui.painter(), &galley, rect.min, &slots);
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, true, format!("Як у грі, {whose}: {plain}")));
            resp.on_hover_ui(|ui| {
                ui.set_max_width(380.0);
                ui.label(RichText::new("РОЗШИФРОВАНО").font(ip(11.0)).color(MUTE));
                ui.add_space(2.0);
                ui.label(RichText::new(&plain).font(ip(14.0)).color(TEXT));
            });
        });
        if toggle {
            self.preview_female = !self.preview_female;
        }
    }
}
