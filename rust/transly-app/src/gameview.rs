//! «Як у грі»: поле оригіналу й поле перекладу, поки до них не торкнулись, показують текст так, як його покаже вікно повідомлень гри, — шрифт самої гри
//! (з її `fonts/gamefont.css`), кольори `\C[n]`, піктограми `\I[n]` з `IconSet.png`, імена `\N[n]`, форми за родом героя (`\SEX[чол|жін]`, `слово|слово`).
//! Коли вказівник над полем чи воно в фокусі, поле стає звичайним текстом із кодами (стандартний шрифт): його можна виділяти й правити.

use super::*;
use transly_core::gender;

/// Відступ тексту від краю вікна повідомлень RPG Maker (стала для будь-якого розміру шрифту).
const WIN_PAD: f32 = 18.0;
/// Рядок вікна гри відноситься до шрифту як 36 до 28.
pub(crate) const LINE_RATIO: f32 = 36.0 / 28.0;
/// Скільки рядків вміщає вікно повідомлень, коли в налаштуваннях перенесення рядків число не вказано.
const DEFAULT_LINES: usize = 4;

/// Кольори тексту `\C[n]`: гра бере їх із пікселів `img/system/Window.png`. Саме вікно гри не малюється.
#[derive(Clone)]
pub(crate) struct Skin {
    colors: Vec<Color32>,
}

/// Як позначати межу вікна гри: 0 — пунктири (права й нижня), 1 — тонка суцільна лінія справа, 2 — затемнення за межею, 3 — лише засічки, 4 — нічого.
static GUIDE_STYLE: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(4);

pub(crate) fn guide_style() -> u8 {
    GUIDE_STYLE.load(std::sync::atomic::Ordering::Relaxed)
}

#[cfg(test)]
pub(crate) fn set_guide_style(v: u8) {
    GUIDE_STYLE.store(v, std::sync::atomic::Ordering::Relaxed);
}

/// Додаткова відстань між літерами жирного тексту (`\\fb`): жирні літери ширші; за цим же ознакою `finish_decor` дорисовує їм товщину.
pub(crate) const BOLD_SPACING: f32 = 0.4;

/// Через скільки секунд форма за родом змінюється на другу в режимі чергування.
const FLIP_SECS: f64 = 2.5;

impl App {
    /// Макет тексту гри: кольори, імена, місця під піктограми. Повертає розклад і де малювати піктограми (номер символа місця).
    pub(crate) fn game_layout(&mut self, ctx: &egui::Context, text: &str, female: bool, font: &FontId, space_w: f32, wrap: f32) -> (egui::text::LayoutJob, Vec<(usize, egui::TextureHandle)>) {
        use egui::text::{LayoutJob, TextFormat};
        let resolved = gender::resolve(text, female);
        let chars: Vec<char> = resolved.chars().collect();
        let mut job = LayoutJob::default();
        let mut slots: Vec<(usize, egui::TextureHandle)> = Vec::new();
        let (mut color, mut buf, mut count) = (Color32::WHITE, String::new(), 0usize);
        let line_h = font.size * LINE_RATIO;
        let skin_colors = self.skin(ctx).map(|k| k.colors);
        // `\{` і `\}` міняють розмір шрифту кроками по 12 (у грі 28 → 16 → …): від 24 вниз, до 96 вгору; тут пропорційно розміру поля
        let base_px = self.game_window().1.round() as i32;
        let mut game_px: i32 = base_px;
        // `\fb` (жирний) і `\fi` (курсив) — перемикачі: перший код вмикає, другий вимикає; `\fr` скидає шрифт
        let style = std::cell::Cell::new((false, false));
        let flush = |job: &mut LayoutJob, buf: &mut String, count: &mut usize, c: Color32, px: i32| {
            if !buf.is_empty() {
                let fid = FontId { size: font.size * px as f32 / base_px as f32, family: font.family.clone() };
                let (bold, italic) = style.get();
                job.append(buf, 0.0, TextFormat { font_id: fid, color: c, line_height: Some(line_h), italics: italic, extra_letter_spacing: if bold { BOLD_SPACING } else { 0.0 }, ..Default::default() });
                *count += buf.chars().count();
                buf.clear();
            }
        };
        let nbsp_count = ((crate::pictures::INLINE_ICON + 3.0) / space_w.max(1.0)).ceil().max(1.0) as usize;
        let mut i = 0usize;
        while i < chars.len() {
            if chars[i] != '\\' {
                // дефіс, яким перенос розірвав слово наприкінці рядка, виділено кольором: видно, що його поставила програма
                if chars[i] == '-' && chars.get(i + 1) == Some(&'\n') && chars.get(i.wrapping_sub(1)).is_some_and(|c| c.is_alphabetic()) {
                    flush(&mut job, &mut buf, &mut count, color, game_px);
                    let fid = FontId { size: font.size * game_px as f32 / base_px as f32, family: font.family.clone() };
                    job.append("-", 0.0, TextFormat { font_id: fid, color: accent_text(), line_height: Some(line_h), ..Default::default() });
                    count += 1;
                    i += 1;
                    continue;
                }
                buf.push(chars[i]);
                i += 1;
                continue;
            }
            if chars.get(i + 1) == Some(&'\\') {
                buf.push('\\');
                i += 2;
                continue;
            }
            if let (Some('f' | 'F'), Some(k @ ('b' | 'B' | 'i' | 'I' | 'r' | 'R'))) = (chars.get(i + 1).copied(), chars.get(i + 2).copied()) {
                flush(&mut job, &mut buf, &mut count, color, game_px);
                let (bold, italic) = style.get();
                match k.to_ascii_lowercase() {
                    'b' => style.set((!bold, italic)),
                    'i' => style.set((bold, !italic)),
                    _ => {
                        style.set((false, false));
                        color = Color32::WHITE;
                        game_px = base_px;
                    }
                }
                i += 3;
                continue;
            }
            if let Some(c @ ('{' | '}')) = chars.get(i + 1).copied() {
                flush(&mut job, &mut buf, &mut count, color, game_px);
                if c == '{' && game_px <= 96 {
                    game_px += 12;
                } else if c == '}' && game_px > 24 {
                    game_px -= 12;
                }
                i += 2;
                continue;
            }
            if chars.get(i + 1).is_some_and(|c| ".|!><^$".contains(*c)) {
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
                            flush(&mut job, &mut buf, &mut count, color, game_px);
                            color = match &skin_colors {
                                Some(c) => c.get(n).copied().unwrap_or(Color32::WHITE),
                                None if n == 0 => Color32::WHITE,
                                None => GAME_COLORS.get(n).map_or(Color32::WHITE, |(r, g, b)| Color32::from_rgb(*r, *g, *b)),
                            };
                        }
                        "N" => match self.st.actor_name(n) {
                            Some(a) => buf.push_str(&a),
                            None => buf.push_str(&raw),
                        },
                        "I" => {
                            // піктограма гри; якої немає (чи вона прозора, як «відступ» 1005), лишає порожнє місце — так вона виглядає й у грі
                            flush(&mut job, &mut buf, &mut count, color, game_px);
                            if let Some(tex) = self.icon16(ctx, n) {
                                slots.push((count, tex));
                            }
                            buf.extend(std::iter::repeat_n('\u{a0}', nbsp_count));
                        }
                        _ => buf.push_str(&raw),
                    }
                    i = after + end + 1;
                    continue;
                }
            }
            buf.push('\\');
            i += 1;
        }
        flush(&mut job, &mut buf, &mut count, color, game_px);
        job.wrap.max_width = wrap;
        (job, slots)
    }

    /// Для якого роду зараз показувати форми: чоловічий і жіночий чергуються самі (кожні 2,5 с), щоб було видно обидві без кліків.
    pub(crate) fn preview_is_female(&self, ctx: &egui::Context) -> bool {
        let t = ctx.input(|i| i.time);
        ctx.request_repaint_after(std::time::Duration::from_millis(((FLIP_SECS - t.rem_euclid(FLIP_SECS)) * 1000.0) as u64 + 30));
        (t / FLIP_SECS) as u64 % 2 == 1
    }

    /// Палітра кольорів тексту з `Window.png` (читається один раз на гру); `None`, коли картинки немає.
    pub(crate) fn skin(&mut self, _ctx: &egui::Context) -> Option<Skin> {
        if self.skin_cache.is_none() {
            let loaded = self.st.game_image("img/system/Window.png").and_then(|b| image::load_from_memory_with_format(&b, image::ImageFormat::Png).ok()).map(|i| i.to_rgba8()).filter(|i| i.width() >= 192 && i.height() >= 192).map(|img| {
                // `textColor(n)` бере піксель (96 + n%8·12 + 6, 144 + n/8·12 + 6)
                let colors = (0..32u32)
                    .map(|n| {
                        let p = img.get_pixel(96 + (n % 8) * 12 + 6, 144 + (n / 8) * 12 + 6);
                        Color32::from_rgb(p[0], p[1], p[2])
                    })
                    .collect();
                Skin { colors }
            });
            self.skin_cache = Some(loaded);
        }
        self.skin_cache.clone().flatten()
    }

    /// Вікно повідомлень гри: (ширина, шрифт) у пікселях гри — з налаштувань перенесення рядків проєкту (типово 816 і 28 для RPG Maker MV).
    /// Кольори `\C[n]` для поля редагування: з `Window.png` гри, а без нього стандартні (0 — білий).
    pub(crate) fn edit_palette(&mut self, ctx: &egui::Context) -> Vec<Color32> {
        match self.skin(ctx) {
            Some(k) => k.colors,
            None => GAME_COLORS.iter().enumerate().map(|(i, (r, g, b))| if i == 0 { Color32::WHITE } else { Color32::from_rgb(*r, *g, *b) }).collect(),
        }
    }

    pub(crate) fn game_window(&self) -> (f32, f32) {
        let px = self.st.wrap_settings().px;
        (px.width as f32, px.font as f32)
    }

    /// Макет «як у грі» для поля: без перенесення (його задає поле) і з розрахованими місцями під піктограми. `None`, коли в тексті немає ні кодів, ні форм.
    pub(crate) fn game_field_job(&mut self, ctx: &egui::Context, text: &str, size: f32) -> Option<(egui::text::LayoutJob, Vec<(usize, egui::TextureHandle)>)> {
        self.game_field_job_for(ctx, text, size, None)
    }

    /// Те саме для поля рядка `row` (файл, рядок): повідомлення показується розбитим так, як його розіб'є перенос для гри, з виділеним дефісом.
    pub(crate) fn game_field_job_for(&mut self, ctx: &egui::Context, text: &str, size: f32, row: Option<(usize, usize)>) -> Option<(egui::text::LayoutJob, Vec<(usize, egui::TextureHandle)>)> {
        let planned = row.and_then(|(f, r)| self.st.wrap_view_text(f, r, text));
        // шрифт гри, кольори, обмежувачі й контур — у кожного рядка з текстом, чи є в ньому коди, форми або перенесення чи ні
        if planned.is_none() && text.trim().is_empty() {
            return None;
        }
        let text = planned.as_deref().unwrap_or(text);
        let font = theme::game_font(ctx, size);
        let space_w = ctx.fonts(|f| f.glyph_width(&font, '\u{a0}'));
        let female = self.preview_is_female(ctx);
        Some(self.game_layout(ctx, text, female, &font, space_w, f32::INFINITY))
    }
}

impl App {
    /// Ширина тексту у вікні повідомлень гри для шрифту поля `size` (рядки ламаються саме тут).
    pub(crate) fn game_text_width(&self, size: f32) -> f32 {
        let (w, font) = self.game_window();
        (w - 2.0 * WIN_PAD) * size / font
    }

    /// Ширина тексту у вікні підказки гри (опис предмета): на відступ тексту вужча, ніж у вікні повідомлень.
    pub(crate) fn game_text_width_help(&self, size: f32) -> f32 {
        let (_, font) = self.game_window();
        self.game_text_width(size) - transly_core::wrap::HELP_PAD as f32 * size / font
    }

    /// Скільки рядків вміщає вікно повідомлень гри.
    pub(crate) fn game_lines(&self) -> usize {
        match self.st.wrap_settings().max_lines {
            n if n > 0 => n as usize,
            _ => DEFAULT_LINES,
        }
    }
}

/// Місця в черзі фігур під обмежувачі й контур літер: резервуються ДО поля, заповнюються після (щоб лежати під текстом поля).
pub(crate) struct GameDecor {
    /// Червона зона зайвих рядків опису: місце під текстом, заповнюється, коли відомо, де починається нижня смуга поля.
    zone: egui::layers::ShapeIdx,
    guides: egui::layers::ShapeIdx,
    outline: egui::layers::ShapeIdx,
}

pub(crate) fn reserve_decor(painter: &egui::Painter) -> GameDecor {
    GameDecor { zone: painter.add(egui::Shape::Noop), guides: painter.add(egui::Shape::Noop), outline: painter.add(egui::Shape::Noop) }
}

/// Обмежувачі розміру вікна гри й контур літер. Права межа — де гра переломить рядок; нижня — де закінчується вікно (`lines` рядків):
/// коли текст довший, нижня межа червоніє. `size` — шрифт поля, `text_w` — ширина тексту у вікні гри в пікселях поля.
pub(crate) fn finish_decor(painter: &egui::Painter, d: &GameDecor, galley: &std::sync::Arc<egui::Galley>, pos: egui::Pos2, size: f32, text_w: f32, lines: Option<usize>) {
    finish_decor_in(painter, d, galley, pos, size, text_w, lines, None);
}

/// Колір «гра цього не покаже»: зайві рядки опису, що не вміщається у вікно підказки.
pub(crate) const OVERFLOW_INK: Color32 = Color32::from_rgb(0xff, 0x6e, 0x64);

/// Те саме, а для опису у вікні підказки (`help` — прямокутник поля): межа вікна й усе під нею (до нижньої смуги поля, по всій ширині) — червоні, коли рядків більше, ніж вміщає вікно. Повертає висоту (у координатах екрана) першого
/// зайвого рядка, щоб поставити біля нього значок.
#[allow(clippy::too_many_arguments)]
pub(crate) fn finish_decor_in(painter: &egui::Painter, d: &GameDecor, galley: &std::sync::Arc<egui::Galley>, pos: egui::Pos2, size: f32, text_w: f32, lines: Option<usize>, help: Option<Rect>) -> Option<f32> {
    // нижня межа вікна малюється лише там, де для неї є місце (поле перекладу); у полі оригіналу — лише права межа
    let lines_n = lines.unwrap_or(DEFAULT_LINES);
    let line_h = size * LINE_RATIO;
    let right = pos.x + text_w;
    let bottom = pos.y + lines_n as f32 * line_h;
    let over = lines.is_some() && galley.rows.len() > lines_n;
    let top = pos.y - 4.0;
    let ink = Color32::from_white_alpha(46);
    let mut shapes: Vec<egui::Shape> = Vec::new();
    let low = if lines.is_some() { bottom.max(pos.y + galley.size().y) + 4.0 } else { pos.y + galley.size().y + 4.0 };
    match guide_style() {
        0 => {
            // пунктир: права межа й (для перекладу) нижня межа вікна
            shapes.extend(egui::Shape::dashed_line(&[pos2(right + 2.0, top), pos2(right + 2.0, low)], Stroke::new(1.0_f32, ink), 3.0, 3.0));
            if lines.is_some() {
                let bottom_ink = if over && help.is_some() { OVERFLOW_INK.gamma_multiply(0.9) } else if over { WARN.gamma_multiply(0.8) } else { ink };
                shapes.extend(egui::Shape::dashed_line(&[pos2(pos.x - 2.0, bottom + 2.0), pos2(right + 2.0, bottom + 2.0)], Stroke::new(1.0_f32, bottom_ink), 3.0, 3.0));
            }
        }
        1 => {
            // тонка суцільна лінія справа, ледь помітна
            shapes.push(egui::Shape::line_segment([pos2(right + 2.0, top), pos2(right + 2.0, low)], Stroke::new(1.0_f32, Color32::from_white_alpha(22))));
        }
        2 => {
            // усе за правою межею трохи темніше: поле «звужується» до вікна гри
            let clip = painter.clip_rect();
            let r = Rect::from_min_max(pos2(right + 2.0, clip.top()), pos2(clip.right(), clip.bottom()));
            shapes.push(egui::Shape::rect_filled(r, CornerRadius::ZERO, Color32::from_black_alpha(34)));
        }
        3 => {
            // лише дві засічки: вгорі й унизу правої межі
            let t = Stroke::new(1.0_f32, Color32::from_white_alpha(70));
            shapes.push(egui::Shape::line_segment([pos2(right + 2.0, top), pos2(right + 2.0, top + 7.0)], t));
            shapes.push(egui::Shape::line_segment([pos2(right + 2.0, low - 7.0), pos2(right + 2.0, low)], t));
        }
        _ => {}
    }
    // опис у вікні підказки, що не вміщається: «вікно» (перші рядки) трохи світліше, а від його межі до кінця тексту — червоне
    let mut overflow_y = None;
    if help.is_some() && over {
        overflow_y = Some(bottom);
    }
    painter.set(d.guides, egui::Shape::Vec(shapes));
    // контур літер: чорний, напівпрозорий (у грі 4 px; тут пропорційно шрифту)
    let r = (size / 28.0 * 2.0).max(0.8);
    let dirs = [(-1.0_f32, 0.0_f32), (1.0, 0.0), (0.0, -1.0), (0.0, 1.0), (-0.7, -0.7), (0.7, -0.7), (-0.7, 0.7), (0.7, 0.7)];
    let outline: Vec<egui::Shape> = dirs.iter().map(|(dx, dy)| egui::Shape::galley_with_override_text_color(pos + vec2(dx * r, dy * r), galley.clone(), Color32::from_black_alpha(128))).collect();
    painter.set(d.outline, egui::Shape::Vec(outline));
    // жирний текст (`\fb`): ті самі літери ще раз, зі зсувом, — лише ті ділянки, що помічені жирними
    let job = &galley.job;
    if job.sections.iter().any(|s| s.format.extra_letter_spacing == BOLD_SPACING) {
        let mut bold_job = (**job).clone();
        for sec in bold_job.sections.iter_mut() {
            if sec.format.extra_letter_spacing != BOLD_SPACING {
                sec.format.color = Color32::TRANSPARENT;
            }
        }
        let overlay = painter.layout_job(bold_job);
        let off = (size / 28.0 * 0.9).max(0.6);
        for dx in [-off * 0.5, off * 0.5] {
            painter.add(egui::Shape::galley(pos + vec2(dx, 0.0), overlay.clone(), Color32::WHITE));
        }
    }
    overflow_y
}


/// Заливає червоним усе під межею вікна до нижньої смуги поля, по всій ширині рамки, з кутками.
pub(crate) fn fill_overflow_zone(painter: &egui::Painter, d: &GameDecor, frame_x: egui::Rangef, from_y: f32, to_y: f32) {
    painter.set(d.zone, egui::Shape::rect_filled(Rect::from_min_max(pos2(frame_x.min, from_y), pos2(frame_x.max, to_y)), CornerRadius::ZERO, OVERFLOW_INK.gamma_multiply(0.14)));
}
