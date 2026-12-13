//! «Як у грі»: поле оригіналу й поле перекладу, поки до них не торкнулись, показують текст так, як його покаже вікно повідомлень гри, — шрифт самої гри
//! (з її `fonts/gamefont.css`), кольори `\C[n]`, піктограми `\I[n]` з `IconSet.png`, імена `\N[n]`, форми за родом героя (`\SEX[чол|жін]`, `слово|слово`).
//! Коли вказівник над полем чи воно в фокусі, поле стає звичайним текстом із кодами (стандартний шрифт): його можна виділяти й правити.

use super::*;
use transly_core::gender;

/// Через скільки секунд форма за родом змінюється на другу в режимі чергування.
const FLIP_SECS: f64 = 2.5;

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

    /// Для якого роду зараз показувати форми: обраний рід, а в режимі чергування — то чоловічий, то жіночий (кожні 2,5 с).
    pub(crate) fn preview_is_female(&self, ctx: &egui::Context) -> bool {
        match self.preview_sex {
            1 => false,
            2 => true,
            _ => {
                let t = ctx.input(|i| i.time);
                ctx.request_repaint_after(std::time::Duration::from_millis(((FLIP_SECS - t.rem_euclid(FLIP_SECS)) * 1000.0) as u64 + 30));
                (t / FLIP_SECS) as u64 % 2 == 1
            }
        }
    }

    /// Макет «як у грі» для поля: без перенесення (його задає поле) і з розрахованими місцями під піктограми. `None`, коли в тексті немає ні кодів, ні форм.
    pub(crate) fn game_field_job(&mut self, ctx: &egui::Context, text: &str, size: f32) -> Option<(egui::text::LayoutJob, Vec<(usize, egui::TextureHandle)>)> {
        if !needs_view(text) {
            return None;
        }
        let font = theme::game_font(ctx, size);
        let space_w = ctx.fonts(|f| f.glyph_width(&font, '\u{a0}'));
        let female = self.preview_is_female(ctx);
        Some(self.game_layout(ctx, text, female, &font, space_w, f32::INFINITY))
    }
}

/// Перемикач роду героя для перегляду «як у грі» (один на весь застосунок): чергування → чоловік → жінка → чергування. Малює кнопку в `r`; повертає, чи натиснули.
pub(crate) fn sex_chip(ui: &mut egui::Ui, r: Rect, mode: u8, female: bool, id: egui::Id) -> bool {
    let label = sex_chip_label(mode, female);
    let resp = ui.interact(r, id, Sense::click());
    let state = match mode {
        1 => "чоловік",
        2 => "жінка",
        _ => "чергуються",
    };
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, format!("Рід героя для перегляду: {state}")));
    ui.painter().rect(r, CornerRadius::same(6), if resp.hovered() { BTN_HOVER } else { PANEL2 }, Stroke::new(1.0_f32, LINE), StrokeKind::Inside);
    let g = ui.painter().layout_no_wrap(label, ip(12.0), TEXT);
    ui.painter().galley(pos2(r.center().x - g.size().x / 2.0, r.center().y - g.size().y / 2.0), g, TEXT);
    resp.on_hover_text("Для якого героя показувати рядок «як у грі»: форми чергуються самі; клік — лише чоловік, ще клік — лише жінка, ще клік — знову чергуються").clicked()
}

fn sex_chip_label(mode: u8, female: bool) -> String {
    let cur = if female { "♀ Жінка" } else { "♂ Чоловік" };
    if mode == 0 { format!("{cur} · авто") } else { cur.to_string() }
}

/// Ширина кнопки роду (під найдовший напис, щоб вона не стрибала).
pub(crate) fn sex_chip_w(ui: &egui::Ui) -> f32 {
    ui.painter().layout_no_wrap(sex_chip_label(0, false), ip(12.0), TEXT).size().x + 20.0
}
