//! Картинки гри (іконка, обличчя, ворог, картинка) рядка: розділ «Картинки» у правій колонці, мініатюра в таблиці й повноекранний перегляд зі збільшенням.
//! За макетами власника (4 + 6 + 7 + 9): постійне місце справа, мініатюри з бейджем і рамкою кольору за типом (лице — фіолетова, іконка — жовта, ворог — червона,
//! картинка — синя), велике прев'ю на шахівниці, «×2» на місці й «⤢» на весь екран. Обведення одне: плитка має лише свою рамку кольору типу (активна товща),
//! прев'ю — без власної рамки (її дає картка розділу). Масштаб без згладжування (текстури `NEAREST`), для піксельної графіки — цілими кратними.

use super::*;
use state::Pic;

/// Стан повноекранного перегляду: яка картинка рядка, масштаб (0 — вмістити), фон (0 шахівниця, 1 темний, 2 світлий).
#[derive(Clone, Copy, Debug)]
pub(crate) struct PicView {
    pub idx: usize,
    pub zoom: f32,
    pub bg: u8,
}

const TEX_BG: Color32 = crate::theme::DIALOG_BG;
const TEX_BG2: Color32 = Color32::from_rgb(0x34, 0x36, 0x3c);

/// Колір рамки й бейджа за типом картинки.
fn kind_color(p: &Pic) -> Color32 {
    match p {
        Pic::Icon { .. } => WARN,
        Pic::Face { .. } => VIOLET,
        Pic::Enemy { .. } => BAD,
        Pic::Picture { .. } => INFO,
    }
}

fn kind_name(p: &Pic) -> &'static str {
    match p {
        Pic::Icon { .. } => "Іконка",
        Pic::Face { .. } => "Лице",
        Pic::Enemy { .. } => "Ворог",
        Pic::Picture { .. } => "Картинка",
    }
}

/// Підпис: «Іконка 5 · Меч», «Лице · Actor1 · 0», «Ворог · Слиз», «Картинка · titles1».
fn pic_title(p: &Pic) -> String {
    match p {
        Pic::Icon { n, label } => if label.is_empty() { format!("Іконка {n}") } else { format!("Іконка {n} · {label}") },
        Pic::Face { name, index, .. } => format!("Лице · {name} · {index}"),
        Pic::Enemy { name, label } => format!("Ворог · {}", if label.is_empty() { name } else { label }),
        Pic::Picture { name, .. } => format!("Картинка · {name}"),
    }
}

/// Шахівниця під прозорістю: клітинки 10, світліші на `TEX_BG2`.
pub(crate) fn paint_checker(painter: &egui::Painter, rect: Rect, cell: f32) {
    painter.rect_filled(rect, CornerRadius::same(crate::theme::R2), TEX_BG);
    let p = painter.clip_in(rect);
    let (nx, ny) = ((rect.width() / cell).ceil() as i32, (rect.height() / cell).ceil() as i32);
    for y in 0..ny {
        for x in 0..nx {
            if (x + y) % 2 == 1 {
                p.rect_filled(Rect::from_min_size(rect.min + vec2(x as f32 * cell, y as f32 * cell), vec2(cell, cell)), CornerRadius::ZERO, TEX_BG2);
            }
        }
    }
}

/// Масштаб, щоб картинка `size` вмістилась у `boxs`: збільшення цілими кратними (піксель лишається квадратним), зменшення дробове.
fn fit_scale(size: egui::Vec2, boxs: egui::Vec2) -> f32 {
    let k = (boxs.x / size.x.max(1.0)).min(boxs.y / size.y.max(1.0));
    if k >= 1.0 { k.floor().max(1.0) } else { k.max(0.01) }
}

/// Малює текстуру в `rect` по центру, вмістивши без згладжування.
fn paint_tex(painter: &egui::Painter, rect: Rect, t: &egui::TextureHandle) {
    let sz = t.size_vec2();
    let k = fit_scale(sz, rect.size());
    let r = Rect::from_center_size(rect.center(), sz * k);
    painter.image(t.id(), r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
}

/// Мініатюра в таблиці (вона ж прапорець вибору рядка): темна квадратна плитка з єдиною рамкою кольору типу.
pub(crate) fn paint_table_thumb(ui: &egui::Ui, rect: Rect, t: &egui::TextureHandle, color: Color32) {
    ui.painter().rect(rect, CornerRadius::same(crate::theme::R1), Color32::from_rgb(0x17, 0x18, 0x1a), Stroke::new(1.5_f32, color), StrokeKind::Inside);
    paint_tex(&ui.painter().clip_in(rect.shrink(2.0)), rect.shrink(3.0), t);
}

/// Номер рядка в куті мініатюри (клітинка з картинкою не має місця під окремий номер): дрібні цифри на темній підкладці внизу праворуч.
pub(crate) fn paint_row_number(ui: &egui::Ui, thumb: Rect, n: usize) {
    let g = ui.painter().layout_no_wrap(n.to_string(), mp(9.0), TEXT);
    let size = g.size() + vec2(5.0, 1.0);
    let pill = Rect::from_min_size(pos2(thumb.right() - size.x - 1.0, thumb.bottom() - size.y - 1.0), size);
    ui.painter().rect_filled(pill, CornerRadius::same(crate::theme::R1), Color32::from_rgba_unmultiplied(15, 16, 18, 215));
    ui.painter().galley(pill.min + vec2(2.5, 0.5), g, TEXT);
}

/// Розмір піктограми гри всередині рядка тексту.
pub(crate) const INLINE_ICON: f32 = 16.0;

/// Знаходить у тексті коди `\i[N]` (і `\I[N]`): `(початок, кінець, N)` у байтах.
pub(crate) fn icon_codes(text: &str) -> Vec<(usize, usize, usize)> {
    let b = text.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i + 3 < b.len() {
        if b[i] == b'\\' && (b[i + 1] == b'i' || b[i + 1] == b'I') && b[i + 2] == b'[' {
            let mut j = i + 3;
            while j < b.len() && b[j].is_ascii_digit() {
                j += 1;
            }
            if j > i + 3 && j < b.len() && b[j] == b']' {
                if let Ok(n) = text[i + 3..j].parse::<usize>() {
                    out.push((i, j + 1, n));
                }
                i = j + 1;
                continue;
            }
        }
        i += 1;
    }
    out
}

impl App {
    /// Піктограма гри 16×16 для рядка тексту (окрема від плиток: тут вона зменшена один раз, а не щокадру).
    pub(crate) fn icon16(&mut self, ctx: &egui::Context, n: usize) -> Option<egui::TextureHandle> {
        let key = format!("ic16:{n}");
        if let Some(t) = self.pic_tex.get(&key) {
            return t.clone();
        }
        let tex = self.build_pic(ctx, &Pic::Icon { n, label: String::new() }, &key, INLINE_ICON as u32);
        if self.pic_tex.len() >= 200 {
            self.pic_tex.clear();
        }
        self.pic_tex.insert(key, tex.clone());
        tex
    }

    /// Текст клітинки з місцями під піктограми замість кодів `\i[N]`, для яких у грі є картинка: код заміняється нерозривними
    /// пробілами потрібної ширини. Повертає новий текст і, де малювати кожну піктограму (номер символа початку місця).
    /// Без картинок гри (або для номера поза набором) код лишається текстом.
    pub(crate) fn with_icon_slots(&mut self, ctx: &egui::Context, text: &str, space_w: f32) -> (String, Vec<(usize, egui::TextureHandle)>) {
        let codes = icon_codes(text);
        if codes.is_empty() || space_w <= 0.0 {
            return (text.to_string(), Vec::new());
        }
        let count = ((INLINE_ICON + 3.0) / space_w).ceil().max(1.0) as usize;
        let (mut out, mut slots, mut at) = (String::new(), Vec::new(), 0usize);
        for (a, b, n) in codes {
            let Some(tex) = self.icon16(ctx, n) else { continue };
            out.push_str(&text[at..a]);
            slots.push((out.chars().count(), tex));
            out.extend(std::iter::repeat_n('\u{a0}', count));
            at = b;
        }
        out.push_str(&text[at..]);
        (out, slots)
    }

    /// Як `with_icon_slots`, але ще й відповідність позицій: підкреслення термінів (позиції UTF-16 в оригінальному тексті)
    /// переносяться на новий текст. `cuts` — (початок коду, кінець коду, довжина місця) у UTF-16 оригіналу.
    pub(crate) fn icon_view(&mut self, ctx: &egui::Context, text: &str, space_w: f32) -> IconView {
        let codes = icon_codes(text);
        let mut view = IconView { text: text.to_string(), slots: Vec::new(), cuts: Vec::new() };
        if codes.is_empty() || space_w <= 0.0 {
            return view;
        }
        let count = ((INLINE_ICON + 3.0) / space_w).ceil().max(1.0) as usize;
        let (mut out, mut at) = (String::new(), 0usize);
        for (a, b, n) in codes {
            let Some(tex) = self.icon16(ctx, n) else { continue };
            out.push_str(&text[at..a]);
            view.slots.push((out.chars().count(), tex));
            view.cuts.push((text[..a].encode_utf16().count(), text[..b].encode_utf16().count(), count));
            out.extend(std::iter::repeat_n('\u{a0}', count));
            at = b;
        }
        out.push_str(&text[at..]);
        view.text = out;
        view
    }
}

/// Малює піктограми на місцях, залишених `with_icon_slots`.
pub(crate) fn paint_icon_slots(painter: &egui::Painter, galley: &egui::Galley, origin: egui::Pos2, slots: &[(usize, egui::TextureHandle)]) {
    for (idx, tex) in slots {
        let c = galley.pos_from_ccursor(egui::text::CCursor { index: *idx, prefer_next_row: true });
        let top = origin.y + c.min.y + (c.height() - INLINE_ICON) / 2.0;
        let r = Rect::from_min_size(pos2(origin.x + c.min.x + 1.0, top), vec2(INLINE_ICON, INLINE_ICON));
        painter.image(tex.id(), r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
    }
}

impl App {
    /// Картинки вибраного рядка, що вдалося завантажити (картинка може бути відсутня в теці гри).
    pub(crate) fn current_pics(&mut self, ctx: &egui::Context) -> Vec<(Pic, egui::TextureHandle)> {
        let (Some(f), Some(r)) = (self.st.file, self.st.row) else { return Vec::new() };
        self.pics_with_textures(ctx, f, r)
    }

    pub(crate) fn pics_with_textures(&mut self, ctx: &egui::Context, f: usize, r: usize) -> Vec<(Pic, egui::TextureHandle)> {
        self.st.pics_of(f, r).into_iter().filter_map(|p| self.pic_texture(ctx, &p).map(|t| (p, t))).collect()
    }

    pub(crate) fn pic_kind_color(p: &Pic) -> Color32 {
        kind_color(p)
    }

    /// Картинки рядка в «Редагуванні»: стовпчик справа від оригіналу й поля перекладу. Одне стале місце: вибрана картинка у великій плитці (клік відкриває на весь екран), під нею лічильник «2 з 10» зі стрілками й ряд із трьох місць: мініатюри, а при більш ніж трьох картинках «+N» (клік відкриває перегляд). Повертає низ стовпчика.
    pub(crate) fn edit_pics_column(&mut self, ui: &mut egui::Ui, items: &[(Pic, egui::TextureHandle)], at: egui::Pos2, w: f32) -> f32 {
        let key = (self.st.file.unwrap_or(0), self.st.row.unwrap_or(0));
        if self.pic_sel_row != key {
            self.pic_sel = 0;
            self.pic_sel_row = key;
        }
        let n = items.len();
        if self.pic_sel >= n {
            self.pic_sel = 0;
        }
        let sel = self.pic_sel;
        let (p, t) = &items[sel];
        // велика плитка
        let main = Rect::from_min_size(at, vec2(w, 108.0));
        let resp = ui.interact(main, ui.id().with("edit-pic-main"), Sense::click());
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, format!("Відкрити: {}", pic_title(p))));
        let resp = resp.on_hover_text("Клік відкриває на весь екран").on_hover_cursor(egui::CursorIcon::PointingHand);
        ui.painter().rect_filled(main, CornerRadius::same(8), BG);
        ui.painter().rect_stroke(main, CornerRadius::same(8), Stroke::new(1.0_f32, if resp.hovered() { kind_color(p) } else { LINE }), StrokeKind::Inside);
        let inner = main.shrink(10.0);
        let sz = t.size_vec2();
        let img = Rect::from_center_size(inner.center(), sz * fit_scale(sz, inner.size()));
        paint_checker(ui.painter(), img, 6.0);
        paint_tex(&ui.painter().clip_in(main), img, t);
        let bg = ui.painter().layout_no_wrap(kind_name(p).to_uppercase(), ipw(9.0, 700), Color32::from_rgb(0x12, 0x13, 0x0f));
        let bb = Rect::from_min_size(main.min + vec2(1.0, 1.0), bg.size() + vec2(10.0, 4.0));
        ui.painter().rect_filled(bb, CornerRadius { nw: 7, ne: 0, sw: 0, se: 6 }, kind_color(p));
        ui.painter().galley(bb.min + vec2(5.0, 2.0), bg, Color32::PLACEHOLDER);
        if resp.clicked() {
            self.pic_view = Some(PicView { idx: sel, zoom: 0.0, bg: 0 });
        }
        // підпис: «2 з 10», стрілки, назва
        let mut y = main.bottom() + 6.0;
        let cap = Rect::from_min_size(pos2(at.x, y), vec2(w, 22.0));
        let g = ui.painter().layout_no_wrap(format!("{} з {n}", sel + 1), ip(12.5), MUTE);
        ui.painter().galley(pos2(cap.left() + 2.0, cap.center().y - g.size().y / 2.0), g, MUTE);
        if n > 1 {
            for (dx, ic, dir) in [(-36.0_f32, "left", -1i64), (-10.0, "right", 1)] {
                let br = Rect::from_center_size(pos2(cap.right() + dx, cap.center().y), vec2(22.0, 22.0));
                let r = ui.interact(br, ui.id().with(("edit-pic-step", dir)), Sense::click());
                r.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, if dir < 0 { "Попередня картинка рядка" } else { "Наступна картинка рядка" }));
                if r.hovered() {
                    ui.painter().rect_filled(br, CornerRadius::same(crate::theme::R2), GHOST_HOVER);
                }
                icons::paint(ui, Rect::from_center_size(br.center(), vec2(12.0, 12.0)), ic, if r.hovered() { TEXT } else { MUTE });
                if r.clicked() {
                    self.pic_sel = (sel as i64 + dir).rem_euclid(n as i64) as usize;
                }
            }
        }
        y += 22.0;
        let title = fit_font(ui, &pic_title(p), w - 4.0, ip(11.0));
        let tg = ui.painter().layout_no_wrap(title, ip(11.0), TEXT);
        ui.painter().galley(pos2(at.x + 2.0, y), tg, TEXT);
        y += 22.0;
        // ряд із трьох місць (варіант 15 власника): перші мініатюри, а коли картинок більше трьох — на третьому «+N»; клік по «+N» відкриває перегляд на всі картинки, де вони гортаються
        if n > 1 {
            let (gap, cols) = (6.0_f32, 3usize);
            let th = ((w - gap * (cols as f32 - 1.0)) / cols as f32).floor();
            let mut pick: Option<usize> = None;
            let mut open_more = false;
            for (slot, (pi, ti)) in items.iter().enumerate().take(cols) {
                let r = Rect::from_min_size(pos2(at.x + slot as f32 * (th + gap), y), vec2(th, th));
                if n > cols && slot == cols - 1 {
                    let resp = ui.interact(r, ui.id().with("edit-pic-more"), Sense::click());
                    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, format!("Ще картинок: {}", n - (cols - 1))));
                    let resp = resp.on_hover_text("Усі картинки рядка на весь екран").on_hover_cursor(egui::CursorIcon::PointingHand);
                    ui.painter().rect_filled(r, CornerRadius::same(crate::theme::R2), if resp.hovered() { over_color(BG, Color32::WHITE, 0.07) } else { BG });
                    ui.painter().rect_stroke(r, CornerRadius::same(crate::theme::R2), Stroke::new(1.0_f32, if resp.hovered() { MUTE } else { LINE }), StrokeKind::Inside);
                    ui.painter().text(r.center(), Align2::CENTER_CENTER, format!("+{}", n - (cols - 1)), ipw(13.0, 600), TEXT);
                    open_more |= resp.clicked();
                    continue;
                }
                let resp = ui.interact(r, ui.id().with(("edit-pic-thumb", slot)), Sense::click());
                resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, format!("Показати: {}", pic_title(pi))));
                let resp = resp.on_hover_text(pic_title(pi));
                ui.painter().rect_filled(r, CornerRadius::same(crate::theme::R2), BG);
                paint_tex(&ui.painter().clip_in(r), r.shrink(4.0), ti);
                let ring = if slot == sel { accent() } else if resp.hovered() { kind_color(pi) } else { LINE };
                ui.painter().rect_stroke(r, CornerRadius::same(crate::theme::R2), Stroke::new(if slot == sel { 1.5 } else { 1.0_f32 }, ring), StrokeKind::Inside);
                ui.painter().circle_filled(r.left_top() + vec2(6.0, 6.0), 2.5, kind_color(pi));
                if resp.clicked() {
                    pick = Some(slot);
                }
            }
            if let Some(i) = pick {
                self.pic_sel = i;
            }
            if open_more {
                self.pic_view = Some(PicView { idx: (cols - 1).min(n - 1), zoom: 0.0, bg: 0 });
            }
            y += th;
        }
        y
    }

    /// Велике прев'ю при наведенні на мініатюру в таблиці: усі картинки рядка поруч, кожна до 260×200.
    pub(crate) fn thumb_tooltip(ui: &mut egui::Ui, items: &[(Pic, egui::TextureHandle)]) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            for (p, t) in items.iter().take(4) {
                let sz = t.size_vec2();
                let k = (260.0 / sz.x).min(200.0 / sz.y).min(if matches!(p, Pic::Icon { .. }) { 6.0 } else { 1.5 });
                let (r, _) = ui.allocate_exact_size(sz * k, Sense::hover());
                paint_checker(ui.painter(), r, 6.0);
                paint_tex(&ui.painter().clip_in(r), r, t);
                ui.painter().rect_stroke(r, CornerRadius::same(4), Stroke::new(1.0_f32, kind_color(p)), StrokeKind::Inside);
            }
        });
    }

    /// Повноекранний перегляд: стрілки й ←/→ листають картинки рядка, «+», «−», колесо, ×1 ×2 ×4 ×8 міняють масштаб, «Вмістити», фон, Esc закриває.
    pub(crate) fn pic_viewer(&mut self, ctx: &egui::Context) {
        let Some(mut v) = self.pic_view else {
            self.pic_full = None;
            return;
        };
        let items = self.current_pics(ctx);
        if items.is_empty() {
            self.pic_view = None;
            self.pic_full = None;
            return;
        }
        v.idx = v.idx.min(items.len() - 1);
        let screen = ctx.screen_rect();
        let (mut close, mut step) = (false, 0i32);
        let mut zoom_to: Option<f32> = None;
        // колесо міняє масштаб, а не прокручує: забираємо його до області прокручування
        let wheel = ctx.input_mut(|i| std::mem::take(&mut i.smooth_scroll_delta).y);
        let stage_h = screen.height() - 46.0 - 46.0;
        let stage_w = screen.width();
        let (t_idx, tex) = (v.idx, self.pic_texture_full(ctx, &items[v.idx].0).unwrap_or_else(|| items[v.idx].1.clone()));
        let sz = tex.size_vec2();
        let fit = fit_scale(sz, vec2(stage_w - 40.0, stage_h - 40.0));
        let k = if v.zoom <= 0.0 { fit } else { v.zoom };
        let id = egui::Id::new("pic-viewer");
        let area = egui::Modal::default_area(id).anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0));
        let stage_col = if v.bg == 2 { Color32::from_rgb(0xe9, 0xec, 0xf1) } else { Color32::from_rgb(0x0f, 0x10, 0x12) };
        let resp = egui::Modal::new(id).area(area).backdrop_color(crate::theme::SCRIM).frame(egui::Frame::NONE).show(ctx, |ui| {
            dialog::dialog_style(ui);
            ui.set_min_size(screen.size());
            ui.set_max_size(screen.size());
            let full = ui.max_rect();
            let top = Rect::from_min_size(full.min, vec2(full.width(), 46.0));
            let foot = Rect::from_min_max(pos2(full.left(), full.bottom() - 46.0), full.max);
            let stage = Rect::from_min_max(pos2(full.left(), top.bottom()), pos2(full.right(), foot.top()));
            ui.painter().rect_filled(top, CornerRadius::ZERO, crate::theme::SCRIM);
            ui.painter().hline(top.x_range(), top.bottom() - 0.5, Stroke::new(1.0_f32, LINE));
            ui.painter().rect_filled(stage, CornerRadius::ZERO, stage_col);
            ui.painter().rect_filled(foot, CornerRadius::ZERO, crate::theme::SCRIM);
            ui.painter().hline(foot.x_range(), foot.top() + 0.5, Stroke::new(1.0_f32, LINE));
            // зображення (за потреби з прокручуванням, якщо більше за сцену)
            let img = sz * k;
            let mut sui = ui.new_child(egui::UiBuilder::new().max_rect(stage));
            sui.set_clip_rect(stage);
            egui::ScrollArea::both().id_salt("picstage").auto_shrink([false; 2]).show(&mut sui, |ui| {
                let content = vec2(img.x.max(stage.width()), img.y.max(stage.height()));
                let (rect, _) = ui.allocate_exact_size(content, Sense::hover());
                let ir = Rect::from_center_size(rect.center(), img);
                if v.bg == 0 {
                    paint_checker(ui.painter(), ir, 16.0);
                }
                ui.painter().image(tex.id(), ir, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
            });
            // верхня смуга: назва, розмір, фон, закрити (ліворуч від кнопок вікна)
            let right_edge = full.right() - winchrome::WCTL_W - 12.0;
            let title = pic_title(&items[t_idx].0);
            ui.painter().text(pos2(top.left() + 16.0, top.center().y), Align2::LEFT_CENTER, &title, ipw(13.0, 500), TEXT);
            let tw = ui.painter().layout_no_wrap(title, ipw(13.0, 500), TEXT).size().x;
            ui.painter().text(pos2(top.left() + 16.0 + tw + 12.0, top.center().y), Align2::LEFT_CENTER, format!("{}×{} px · ×{} · {} з {}", sz.x as u32, sz.y as u32, (k * 100.0).round() / 100.0, t_idx + 1, items.len()), mp(11.0), MUTE);
            let mut x = right_edge;
            let btn = |ui: &mut egui::Ui, x: &mut f32, label: &str, on: bool| -> egui::Response {
                let g = ui.painter().layout_no_wrap(label.to_string(), ip(12.5), TEXT);
                let w = g.size().x + 20.0;
                *x -= w;
                let r = Rect::from_min_size(pos2(*x, top.center().y - 12.0), vec2(w, 24.0));
                let resp = ui.interact(r, ui.id().with(("pvb", label)), Sense::click());
                resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Button, true, on, label));
                let fill = if on { theme::over(crate::theme::SCRIM, accent(), 0.25) } else if resp.hovered() { Color32::from_white_alpha(18) } else { Color32::TRANSPARENT };
                ui.painter().rect(r, CornerRadius::same(8), fill, Stroke::new(1.0_f32, if on { accent() } else { crate::theme::EDGE }), StrokeKind::Inside);
                ui.painter().galley(pos2(r.left() + 10.0, r.center().y - g.size().y / 2.0), g, TEXT);
                *x -= 6.0;
                resp
            };
            if btn(ui, &mut x, "Закрити (Esc)", false).clicked() {
                close = true;
            }
            x -= 12.0;
            for (b, label) in [(2u8, "Світлий"), (1, "Темний"), (0, "Шахівниця")] {
                if btn(ui, &mut x, label, v.bg == b).clicked() {
                    v.bg = b;
                }
            }
            // стрілки з боків
            if items.len() > 1 {
                for (dir, lx, lab) in [(-1, stage.left() + 14.0, "Попередня картинка"), (1, stage.right() - 54.0, "Наступна картинка")] {
                    let r = Rect::from_min_size(pos2(lx, stage.center().y - 28.0), vec2(40.0, 56.0));
                    let resp = ui.interact(r, ui.id().with(("pva", dir)), Sense::click());
                    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, lab));
                    ui.painter().rect(r, CornerRadius::same(crate::theme::R3), if resp.hovered() { Color32::from_rgba_unmultiplied(40, 42, 46, 235) } else { Color32::from_rgba_unmultiplied(20, 21, 23, 215) }, Stroke::new(1.0_f32, crate::theme::EDGE), StrokeKind::Inside);
                    icons::paint(ui, Rect::from_center_size(r.center(), vec2(18.0, 18.0)), if dir < 0 { "left" } else { "right" }, TEXT);
                    if resp.clicked() {
                        step = dir;
                    }
                }
            }
            // нижня смуга: −, %, +, ×1 ×2 ×4 ×8, Вмістити
            let mut fx = foot.center().x - 210.0;
            let fb = |ui: &mut egui::Ui, fx: &mut f32, label: &str, on: bool| -> egui::Response {
                let g = ui.painter().layout_no_wrap(label.to_string(), ip(12.5), TEXT);
                let w = (g.size().x + 20.0).max(30.0);
                let r = Rect::from_min_size(pos2(*fx, foot.center().y - 12.0), vec2(w, 24.0));
                *fx += w + 6.0;
                let resp = ui.interact(r, ui.id().with(("pvf", label)), Sense::click());
                resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Button, true, on, label));
                let fill = if on { theme::over(crate::theme::SCRIM, accent(), 0.25) } else if resp.hovered() { Color32::from_white_alpha(18) } else { Color32::TRANSPARENT };
                ui.painter().rect(r, CornerRadius::same(8), fill, Stroke::new(1.0_f32, if on { accent() } else { crate::theme::EDGE }), StrokeKind::Inside);
                ui.painter().galley(pos2(r.center().x - g.size().x / 2.0, r.center().y - g.size().y / 2.0), g, TEXT);
                resp
            };
            if fb(ui, &mut fx, "−", false).clicked() {
                zoom_to = Some((k / 1.5).max(0.1));
            }
            let pct = ui.painter().layout_no_wrap(format!("{}%", (k * 100.0).round()), mp(12.5), MUTE);
            ui.painter().galley(pos2(fx + 4.0, foot.center().y - pct.size().y / 2.0), pct, MUTE);
            fx += 64.0;
            if fb(ui, &mut fx, "+", false).clicked() {
                zoom_to = Some((k * 1.5).min(64.0));
            }
            fx += 8.0;
            for z in [1.0_f32, 2.0, 4.0, 8.0] {
                if fb(ui, &mut fx, &format!("×{z}"), (v.zoom - z).abs() < 0.001).clicked() {
                    zoom_to = Some(z);
                }
            }
            fx += 8.0;
            if fb(ui, &mut fx, "Вмістити", v.zoom <= 0.0).clicked() {
                zoom_to = Some(0.0);
            }
        });
        // клавіші й колесо
        let (esc, left, right, plus, minus, zero) = ctx.input_mut(|i| {
            (
                i.consume_key(egui::Modifiers::NONE, egui::Key::Escape),
                i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowLeft),
                i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowRight),
                i.consume_key(egui::Modifiers::NONE, egui::Key::Plus) || i.consume_key(egui::Modifiers::NONE, egui::Key::Equals),
                i.consume_key(egui::Modifiers::NONE, egui::Key::Minus),
                i.consume_key(egui::Modifiers::NONE, egui::Key::Num0),
            )
        });
        if resp.is_top_modal && esc {
            close = true;
        }
        if left {
            step = -1;
        } else if right {
            step = 1;
        }
        if plus {
            zoom_to = Some((k * 1.5).min(64.0));
        } else if minus {
            zoom_to = Some((k / 1.5).max(0.1));
        } else if zero {
            zoom_to = Some(0.0);
        }
        if wheel.abs() > 0.5 && ctx.input(|i| i.pointer.hover_pos()).is_some_and(|p| p.y > 46.0 && p.y < screen.bottom() - 46.0) {
            zoom_to = Some(if wheel > 0.0 { (k * 1.15).min(64.0) } else { (k / 1.15).max(0.1) });
        }
        if let Some(z) = zoom_to {
            v.zoom = z;
        }
        if step != 0 {
            v.idx = (v.idx as i32 + step).rem_euclid(items.len() as i32) as usize;
            v.zoom = 0.0;
            self.pic_sel = v.idx;
        }
        self.pic_view = if close { None } else { Some(v) };
    }
}

/// Текст з місцями під піктограми (див. `App::icon_view`).
pub(crate) struct IconView {
    pub text: String,
    pub slots: Vec<(usize, egui::TextureHandle)>,
    cuts: Vec<(usize, usize, usize)>,
}

impl IconView {
    /// Без піктограм: текст як є.
    pub(crate) fn none(text: &str) -> IconView {
        IconView { text: text.to_string(), slots: Vec::new(), cuts: Vec::new() }
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.slots.is_empty()
    }

    /// Позиція UTF-16 в оригінальному тексті → позиція в тексті з місцями під піктограми.
    pub(crate) fn remap(&self, p: usize) -> usize {
        let mut delta: isize = 0;
        for &(a, b, len) in &self.cuts {
            if p >= b {
                delta += len as isize - (b - a) as isize;
            } else if p > a {
                return (a as isize + delta) as usize;
            } else {
                break;
            }
        }
        (p as isize + delta) as usize
    }

    /// Позначення термінів (початок, кінець, колір) для нового тексту.
    pub(crate) fn remap_marks(&self, marks: &[(usize, usize, usize)]) -> Vec<(usize, usize, usize)> {
        marks.iter().map(|&(a, b, c)| (self.remap(a), self.remap(b), c)).collect()
    }
}

impl App {
    /// Прочитаний текст (оригінал у «Редагуванні» й «Сценах»): коди `\i[N]` показуються піктограмами гри; коли вказівник
    /// над текстом, видно сам код (щоб його можна було виділити й скопіювати). Повертає відповідь підпису, його розкладку й чи показано піктограми.
    pub(crate) fn icon_label(&mut self, ui: &mut egui::Ui, id: egui::Id, text: &str, marks: &[(usize, usize, usize)], (size, line_height): (f32, Option<f32>), selectable: bool) -> (egui::Response, std::sync::Arc<egui::Galley>, bool) {
        let raw = ui.ctx().memory(|m| m.data.get_temp::<bool>(id)).unwrap_or(false);
        let font = FontId::proportional(size);
        let space_w = ui.fonts(|f| f.glyph_width(&font, '\u{a0}'));
        let view = if raw { IconView::none(text) } else { self.icon_view(ui.ctx(), text, space_w) };
        let shown_marks = if view.is_empty() { marks.to_vec() } else { view.remap_marks(marks) };
        // підпис не активний: текст «як у грі» (шрифт гри, кольори, піктограми); щойно вказівник — звичайний текст із кодами
        let game = if raw { None } else { self.game_field_job(&ui.ctx().clone(), text, size) };
        let mut job = match &game {
            Some((j, _)) => j.clone(),
            None => {
                let mut j = source_job_sized(&view.text, &shown_marks, size, line_height);
                let gf = crate::theme::game_font(ui.ctx(), size);
                j.sections.iter_mut().for_each(|s| {
                    s.format.font_id = gf.clone();
                    s.format.line_height = Some(size * crate::gameview::LINE_RATIO);
                });
                j
            }
        };
        job.wrap.max_width = ui.available_width().min(self.game_text_width(size));
        let galley = ui.fonts(|f| f.layout_job(job.clone()));
        let lr = ui.add(egui::Label::new(job).selectable(selectable));
        paint_icon_slots(ui.painter(), &galley, lr.rect.min, game.as_ref().map_or(&view.slots[..], |(_, s)| &s[..]));
        let hover = ui.rect_contains_pointer(lr.rect.expand(2.0));
        ui.ctx().memory_mut(|m| m.data.insert_temp(id, hover));
        (lr, galley, !view.is_empty())
    }


    /// Оригінал як стандартне текстове поле лише для читання (те саме поле egui, що й поле перекладу): виділення мишею й клавіатурою
    /// («двічі клік» — слово, «тричі» — рядок, Shift+клік, Ctrl+A, Ctrl+C, прокручування при протягуванні) працює так, як у решті поля,
    /// без власного коду. Коди `\i[N]` показуються піктограмами, доки немає вказівника чи фокуса (тоді видно коди, щоб їх можна було
    /// виділити). Повертає: відповідь поля, макет тексту, його положення, чи показані піктограми й виділення (символи в тексті з кодами).
    pub(crate) fn icon_source(&mut self, ui: &mut egui::Ui, id: egui::Id, text: &str, marks: &[(usize, usize, usize)], (size, line_height): (f32, Option<f32>)) -> (egui::Response, std::sync::Arc<egui::Galley>, egui::Pos2, bool, Option<(usize, usize)>) {
        let raw = ui.ctx().memory(|m| m.data.get_temp::<bool>(id)).unwrap_or(false);
        let space_w = ui.fonts(|f| f.glyph_width(&FontId::proportional(size), '\u{a0}'));
        let view = if raw { IconView::none(text) } else { self.icon_view(ui.ctx(), text, space_w) };
        let shown_marks = if view.is_empty() { marks.to_vec() } else { view.remap_marks(marks) };
        let shown = view.text.clone();
        // поле не активне: оригінал «як у грі» (шрифт гри, кольори, піктограми); щойно вказівник над ним чи фокус — звичайний текст із кодами
        let game = if raw { None } else { self.game_field_job(&ui.ctx().clone(), text, size) };
        let mut buf: &str = &shown;
        let game_w = if self.orig_help { self.game_text_width_help(size) } else { self.game_text_width(size) };
        let mut layouter = |ui: &egui::Ui, _t: &str, wrap: f32| {
            let mut job = match &game {
                Some((j, _)) => j.clone(),
                None => {
                    // при наведенні (текст можна виділяти) шрифт, міжрядковий інтервал і ширина переносу ті самі, що й «як у грі»: текст не перескакує
                    let mut j = source_job_sized(&shown, &shown_marks, size, line_height);
                    let gf = crate::theme::game_font(ui.ctx(), size);
                    j.sections.iter_mut().for_each(|s| {
                        s.format.font_id = gf.clone();
                        s.format.line_height = Some(size * crate::gameview::LINE_RATIO);
                    });
                    j
                }
            };
            // у грі рядки ламаються по ширині вікна повідомлень, а не поля
            job.wrap.max_width = wrap.min(game_w);
            ui.fonts(|f| f.layout_job(job))
        };
        let decor = game.as_ref().map(|_| crate::gameview::reserve_decor(ui.painter()));
        let out = egui::TextEdit::multiline(&mut buf).id(id.with("edit")).frame(false).margin(egui::Margin::ZERO).desired_width(f32::INFINITY).desired_rows(1).font(FontId::proportional(size)).layouter(&mut layouter).show(ui);
        if let Some(d) = &decor {
            crate::gameview::finish_decor(ui.painter(), d, &out.galley, out.galley_pos, size, game_w, None);
        }
        paint_icon_slots(ui.painter(), &out.galley, out.galley_pos, game.as_ref().map_or(&view.slots[..], |(_, s)| &s[..]));
        // доступна назва поля — сам текст оригіналу (так його знаходять читачі екрана й тести)
        out.response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::TextEdit, true, text));
        let focused = out.response.has_focus();
        let hover = ui.rect_contains_pointer(out.response.rect.expand(2.0)) || focused;
        ui.ctx().memory_mut(|m| m.data.insert_temp(id, hover));
        let sel = out.cursor_range.map(|c| (c.primary.ccursor.index.min(c.secondary.ccursor.index), c.primary.ccursor.index.max(c.secondary.ccursor.index))).filter(|(a, b)| a < b);
        (out.response, out.galley, out.galley_pos, !view.is_empty(), sel)
    }

}
