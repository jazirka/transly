//! Оболонка за виміряними розмірами старого застосунку (знімки й computed style справжнього `app/` у браузері): розміри в пунктах = CSS-пікселі.
//! Верх 40, смужка значків 34, картки з заокругленням 12 і рамкою «біле 16 %», проміжки 6; дерево й список рядків 300, центр —
//! решта, права колонка 350 зі смужкою значків 34; таблиця: рядки 34, шапка 26; редагування: поле перекладу з нижньою панеллю.

use super::*;
use state::Pic;
use transly_core::scenebranch::{BranchKind, BranchStep};

const CARD_R: u8 = 12;
/// Найбільша сторона мініатюри картинки гри в таблиці й плитках (повний розмір — лише у великому перегляді).
const PIC_THUMB_MAX: u32 = 384;
/// Виділення (біле 15 % на тлі картки) і рамка картки (біле 16 %) суцільними кольорами: без прозорості, щоб рендер у тестах і у вікні збігався.
const SEL_GRAY: Color32 = Color32::from_rgb(64, 64, 67);
pub(crate) const CARD_LINE: Color32 = Color32::from_rgb(66, 67, 70);
const ROW_H: f32 = 36.0;

/// Додає в `job` слова порівняння: незмінене звичайним кольором, додане зеленим на тлі, видалене червоним закресленим.
pub(crate) fn append_diff(job: &mut egui::text::LayoutJob, segs: &[transly_core::textdiff::DiffSeg], font: FontId, line_h: f32) {
    use transly_core::textdiff::DiffKind;
    for s in segs {
        let mut fm = egui::TextFormat {
            font_id: font.clone(),
            line_height: Some(line_h),
            color: match s.t {
                DiffKind::Same => TEXT,
                DiffKind::Add => Color32::from_rgb(0xc6, 0xf0, 0xcb),
                DiffKind::Del => Color32::from_rgb(0xff, 0xb3, 0xbb),
            },
            ..Default::default()
        };
        match s.t {
            DiffKind::Add => fm.background = over_color(BG, OK, 0.22),
            DiffKind::Del => {
                fm.background = over_color(BG, BAD, 0.20);
                fm.strikethrough = Stroke::new(1.0_f32, fm.color);
            }
            DiffKind::Same => {}
        }
        job.append(&s.text, 0.0, fm);
    }
}

/// Виділення рядків таблиці протягуванням по стовпці номерів (`dragselect.ts`): опорний рядок (місце серед видимих), що було виділено до початку
/// (з Ctrl чи Shift — лишається) і чи рух уже перевищив поріг клацання.
#[derive(Clone, Debug)]
pub(crate) struct DragSel {
    anchor: usize,
    base: std::collections::HashSet<usize>,
    start_y: f32,
    moved: bool,
}

/// Менший рух — ще клацання (перемикач рядка), як у вебі (4 px) і в egui (6 px, щоб клацання не збігалось з протягуванням).
const DRAG_MIN: f32 = 6.0;
/// Біля верхнього й нижнього краю таблиці вона листається сама: чим ближче до краю, тим швидше (зона 48, крок 6 + до 30).
const DRAG_ZONE: f32 = 48.0;

/// Куди прокрутити таблицю, щоб рядок, що займає `top..bottom` (пікселі від початку вмісту), було видно в вікні висотою `vh` зі зсувом `off`: `None`, коли його вже видно.
/// Рядок поруч — мінімальний зсув до краю, далекий (більше сторінки) — три рядки (`ROW_H`) від верху.
pub(crate) fn scroll_to_span(top: f32, bottom: f32, off: f32, vh: f32) -> Option<f32> {
    if top >= off && bottom <= off + vh {
        return None;
    }
    let above = top < off;
    let far = if above { off - top > vh } else { bottom - (off + vh) > vh };
    Some(if far {
        (top - 3.0 * ROW_H).max(0.0)
    } else if above {
        top
    } else {
        bottom - vh
    })
}

/// Смуга затінення внизу списку: від прозорого до кольору тла, на всю ширину `area`; нижні кути заокруглені, як у картки (радіус усередині рамки).
fn pager_fade_shape(area: Rect, fade_h: f32, fade_max: f32) -> egui::Shape {
    let r = (CARD_R - 1) as f32;
    let bottom = area.bottom();
    let top = bottom - fade_h;
    let mut ys: Vec<f32> = (0..=16).map(|k| top + fade_h * k as f32 / 16.0).collect();
    // біля кутів — частіші рядки, щоб дуга вийшла гладенькою
    ys.extend((1..=6).map(|k| bottom - r + r * k as f32 / 6.0));
    ys.retain(|y| *y <= bottom + 0.01);
    ys.sort_by(|a, b| a.partial_cmp(b).unwrap());
    ys.dedup_by(|a, b| (*a - *b).abs() < 0.05);
    let mut mesh = egui::Mesh::default();
    for y in &ys {
        let t = ((y - top) / fade_h).clamp(0.0, 1.0);
        let a = t * t * (3.0 - 2.0 * t) * fade_max;
        let col = Color32::from_rgba_unmultiplied(BG.r(), BG.g(), BG.b(), (a * 255.0) as u8);
        let inset = if *y > bottom - r { r - (r * r - (y - (bottom - r)).powi(2)).max(0.0).sqrt() } else { 0.0 };
        mesh.colored_vertex(pos2(area.left() + inset, *y), col);
        mesh.colored_vertex(pos2(area.right() - inset, *y), col);
    }
    for k in 0..ys.len() as u32 - 1 {
        let i = k * 2;
        mesh.add_triangle(i, i + 1, i + 2);
        mesh.add_triangle(i + 1, i + 3, i + 2);
    }
    egui::Shape::mesh(mesh)
}

/// Затінення біля перемикача сторінок: (висота в px, найбільша непрозорість 0..1). Для знімків-порівнянь його можна підмінити.
static PAGER_FADE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new((56u64 << 32) | 92);

pub(crate) fn pager_fade() -> (f32, f32) {
    let v = PAGER_FADE.load(std::sync::atomic::Ordering::Relaxed);
    ((v >> 32) as u32 as f32, (v & 0xffff_ffff) as u32 as f32 / 100.0)
}

#[cfg(test)]
pub(crate) fn set_pager_fade(h: u32, max_percent: u32) {
    PAGER_FADE.store(((h as u64) << 32) | max_percent as u64, std::sync::atomic::Ordering::Relaxed);
}

/// Перший рядок (місце серед видимих), що сягає нижче за `y`, за накопиченими висотами `pre` (`pre[i]` — верх рядка `i`, останній елемент — висота всього вмісту).
pub(crate) fn row_at_y(pre: &[f32], y: f32) -> usize {
    let n = pre.len().saturating_sub(1);
    if n == 0 {
        return 0;
    }
    pre.partition_point(|p| *p <= y).saturating_sub(1).min(n - 1)
}

/// Висота рядка таблиці: мінімум `ROW_H`, а довший текст переноситься й збільшує її на кожен додатковий рядок. `lh` — висота одного рядка тексту,
/// `content` — висота найвищого з перенесених текстів, `editing` — висота поля правки (з полями), коли рядок редагується.
pub(crate) fn grid_row_height(lh: f32, content: f32, editing: Option<f32>) -> f32 {
    let capped = content.min(lh * GRID_MAX_LINES);
    (ROW_H - lh + capped).max(editing.unwrap_or(0.0)).max(ROW_H)
}

/// Найбільше рядків тексту в клітинці таблиці: далі текст обрізається (повний — у «Редагуванні»).
const GRID_MAX_LINES: f32 = 12.0;

/// Куди прокрутити таблицю, поки вказівник біля краю: `dy` — зсув від краю всередину зони (від'ємний — угору).
pub(crate) fn drag_scroll_step(pointer_y: f32, top: f32, bottom: f32) -> Option<f32> {
    let down = pointer_y - (bottom - DRAG_ZONE);
    let up = (top + DRAG_ZONE) - pointer_y;
    if down > 0.0 {
        Some(6.0 + 30.0 * (down / DRAG_ZONE).min(1.0))
    } else if up > 0.0 {
        Some(-(6.0 + 30.0 * (up / DRAG_ZONE).min(1.0)))
    } else {
        None
    }
}

/// Картка оболонки з відступами зліва й справа (проміжок між картками 6).
pub(crate) fn card_lr(left: i8, right: i8) -> egui::Frame {
    egui::Frame::new().fill(BG).stroke(Stroke::new(1.0_f32, CARD_LINE)).corner_radius(CornerRadius::same(CARD_R)).outer_margin(egui::Margin { left, right, top: 0, bottom: 6 }).inner_margin(egui::Margin::ZERO)
}

/// Заокруглення верху картки (всередині рамки: 11).
pub(crate) fn card_top() -> CornerRadius {
    CornerRadius { nw: CARD_R - 1, ne: CARD_R - 1, sw: 0, se: 0 }
}

/// Тонка кнопка-піктограма 24×24 (⋮, —, ✕): повертає відповідь.
fn mini_icon(ui: &mut egui::Ui, center: egui::Pos2, name: &str, id: &str) -> egui::Response {
    let r = Rect::from_center_size(center, vec2(24.0, 24.0));
    let resp = ui.interact(r, ui.id().with(id), Sense::click());
    if resp.hovered() {
        ui.painter().rect_filled(r, CornerRadius::same(8), GHOST_HOVER);
    }
    icons::paint(ui, Rect::from_center_size(center, vec2(14.0, 14.0)), name, if resp.hovered() { TEXT } else { MUTE });
    resp
}

/// М'який край прокручуваного списку: коли вміст зрізано зверху чи знизу, край гасне в колір тла (замість різкого обрізання рядка).
pub(crate) fn scroll_fade<R>(out: &egui::scroll_area::ScrollAreaOutput<R>, ui: &egui::Ui, _bg: Color32) -> bool {
    scroll_grip(out, ui, None)
}

/// Те саме, але зі станом активного елемента: `active` — його верх і низ у координатах вмісту (відносно початку прокручуваної області).
pub(crate) fn scroll_fade_at<R>(out: &egui::scroll_area::ScrollAreaOutput<R>, ui: &egui::Ui, active: Option<(f32, f32)>) -> bool {
    scroll_grip(out, ui, active)
}

/// Бігунок смуги гортання з трьома рисками-«ручкою» (скляний бігунок). Коли відомий активний елемент (відрізок `lo..hi` у координатах вмісту),
/// риски розходяться тим далі одна від одної, чим далі видима частина від нього (до трьох екранів), а коли він на екрані — зібрані докупи.
pub(crate) fn scroll_grip<R>(out: &egui::scroll_area::ScrollAreaOutput<R>, ui: &egui::Ui, active: Option<(f32, f32)>) -> bool {
    // сам бігунок і риски малює вбудована копія egui (однаково в усіх списках); тут повідомляємо, де «активний» відрізок, щоб риски розходились за відстанню до нього,
    // і повертаємо, чи двічі клікнули по смузі (тоді список має повернутися до активного рядка)
    let key = out.id.with("transly-grip-active");
    let (lo, hi) = active.unwrap_or((f32::NAN, f32::NAN));
    ui.ctx().data_mut(|d| {
        d.insert_temp(key, (lo, hi));
        d.remove_temp::<bool>(out.id.with("transly-bar-dbl")).unwrap_or(false)
    })
}

/// Куди прокрутити список, щоб середина активного елемента (`mid` у координатах вмісту) була на одній висоті з рисками бігунка. Риски стоять посередині
/// бігунка, а той стоїть там, де видима частина відносно всього вмісту: `(offset + view/2) * view / content`; середина елемента на екрані — `mid - offset`.
pub(crate) fn grip_aligned_offset(mid: f32, view: f32, content: f32) -> f32 {
    if content <= view {
        return 0.0;
    }
    ((mid * content - view * view / 2.0) / (content + view)).clamp(0.0, content - view)
}

/// `scroll_to_rect` із вирівнюванням за рисками бігунка (див. заплату egui «вирівняти за рисками»).
pub(crate) fn scroll_to_grips(ui: &egui::Ui, rect: Rect) {
    ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new("transly-grip-align"), true));
    ui.scroll_to_rect(rect, Some(egui::Align::Center));
}

/// Колір рейки гілки: варіанти вибору по черзі синій, бурштиновий, фіолетовий; скасування й «Інакше» приглушені; виконана умова зелена.
fn branch_color(s: &BranchStep) -> Color32 {
    match s.kind {
        BranchKind::Choice => [INFO, WARN, VIOLET][(s.no.max(1) - 1) % 3],
        BranchKind::Cancel | BranchKind::Else => MUTE,
        BranchKind::If => OK,
    }
}

fn branch_title(s: &BranchStep) -> String {
    match s.kind {
        BranchKind::Choice => format!("Варіант {} · «{}»", s.no, s.label),
        BranchKind::Cancel => "Скасування вибору".to_string(),
        BranchKind::If => format!("Якщо {}", s.label),
        BranchKind::Else => "Інакше".to_string(),
    }
}

/// Скільки реплік у кожній гілці й скільки з них вже має переклад: (блок, вид, номер) → (усього, перекладено).
fn branch_counts(lines: &[state::SceneLine]) -> std::collections::HashMap<(usize, u8, usize), (usize, usize)> {
    let mut m: std::collections::HashMap<(usize, u8, usize), (usize, usize)> = Default::default();
    for l in lines {
        for s in &l.path {
            let e = m.entry((s.block, s.kind as u8, s.no)).or_default();
            e.0 += 1;
            e.1 += usize::from(l.status != RowStatus::Untranslated);
        }
    }
    m
}

fn branch_collapse_id(f: usize, s: &BranchStep) -> egui::Id {
    egui::Id::new(("branch-collapsed", f, s.block, s.kind as u8, s.no))
}

/// Гілку згорнуто (клік по її заголовку).
fn branch_collapsed(ui: &egui::Ui, f: usize, s: &BranchStep) -> bool {
    ui.data(|d| d.get_temp::<bool>(branch_collapse_id(f, s))).unwrap_or(false)
}

/// Чи сховано елемент, що стоїть після `upto` перших кроків шляху: хоч одна з цих гілок згорнута (поточна репліка їх розгортає).
fn branches_hidden(ui: &egui::Ui, f: usize, path: &[BranchStep], upto: usize, expand: bool) -> bool {
    !expand && path.iter().take(upto).any(|s| branch_collapsed(ui, f, s))
}

/// Рейки гілок ліворуч від елемента, що займає висоту `y0..y1`: по одній на кожен рівень вкладеності.
fn branch_rails(ui: &egui::Ui, left: f32, y0: f32, y1: f32, path: &[BranchStep], levels: usize) {
    for (k, step) in path.iter().enumerate().take(levels) {
        let x = left + 4.0 + 14.0 * k as f32;
        ui.painter().rect_filled(Rect::from_min_max(pos2(x, y0), pos2(x + 3.0, y1)), CornerRadius::same(1), branch_color(step));
    }
}

/// Заголовок гілки: назва (варіант чи умова), скільки в ній реплік і скільки перекладено; клік згортає й розгортає гілку.
fn branch_header(ui: &mut egui::Ui, f: usize, left: f32, level: usize, path: &[BranchStep], counts: &std::collections::HashMap<(usize, u8, usize), (usize, usize)>) {
    let step = &path[level];
    let y0 = ui.cursor().top();
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 24.0), Sense::click());
    let col = branch_color(step);
    let collapsed = branch_collapsed(ui, f, step);
    let title = branch_title(step);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, format!("Гілка: {title}")));
    if resp.hovered() {
        ui.painter().rect_filled(rect.with_min_x(left + 14.0 * level as f32 + 8.0), CornerRadius::same(6), GHOST_HOVER);
    }
    let x0 = left + 14.0 * level as f32 + 14.0;
    icons::paint(ui, Rect::from_center_size(pos2(x0 + 6.0, rect.center().y), vec2(10.0, 10.0)), if collapsed { "right" } else { "caret" }, col);
    let g = ui.painter().layout_no_wrap(title, ipw(12.0, 500), col);
    let gw = g.size().x;
    ui.painter().galley(pos2(x0 + 18.0, rect.center().y - g.size().y / 2.0), g, col);
    if let Some((n, done)) = counts.get(&(step.block, step.kind as u8, step.no)) {
        let t = format!("{n} {}, перекладено {done}", transly_core::plural::plural_form(*n as i64, ["репліка", "репліки", "реплік"]));
        let cg = ui.painter().layout_no_wrap(t, ip(11.5), MUTE);
        if x0 + 18.0 + gw + 12.0 + cg.size().x < rect.right() {
            ui.painter().galley(pos2(x0 + 18.0 + gw + 12.0, rect.center().y - cg.size().y / 2.0), cg, MUTE);
        }
    }
    if resp.on_hover_text("Клік: згорнути чи розгорнути гілку").clicked() {
        ui.data_mut(|d| d.insert_temp(branch_collapse_id(f, step), !collapsed));
    }
    ui.add_space(4.0);
    branch_rails(ui, left, y0, ui.cursor().top(), path, level + 1);
}

/// Рядок «гілки сходяться»: кутик у кольорі гілки, що закінчилась, і пунктир до краю.
fn branch_merge(ui: &mut egui::Ui, left: f32, level: usize, prev: &[BranchStep]) {
    let y0 = ui.cursor().top();
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 22.0), Sense::hover());
    let x = left + 4.0 + 14.0 * level as f32;
    let col = branch_color(&prev[level]);
    let mid = rect.center().y;
    let p = ui.painter();
    p.rect_filled(Rect::from_min_max(pos2(x, y0), pos2(x + 3.0, mid + 1.5)), CornerRadius::same(1), col);
    p.rect_filled(Rect::from_min_max(pos2(x, mid - 1.5), pos2(x + 10.0, mid + 1.5)), CornerRadius::same(1), col);
    let g = p.layout_no_wrap("гілки сходяться".to_string(), ip(12.0), MUTE);
    let gw = g.size().x;
    p.galley(pos2(x + 16.0, mid - g.size().y / 2.0), g, MUTE);
    let lx = x + 16.0 + gw + 8.0;
    if lx < rect.right() {
        p.hline(lx..=rect.right(), mid, Stroke::new(1.0_f32, LINE));
    }
    ui.add_space(4.0);
    branch_rails(ui, left, y0, ui.cursor().top(), prev, level);
}

/// Значок рядка бічного списку (22×16, mono 12): однаковий для файлів і сцен. `None` у `label` — трикутник «▶» сцени.
pub(crate) fn list_badge(ui: &egui::Ui, left: f32, mid_y: f32, label: Option<&str>, bg: Color32, fg: Color32) {
    let badge = Rect::from_min_size(pos2(left, mid_y - 8.0), vec2(22.0, 16.0));
    ui.painter().rect_filled(badge, CornerRadius::same(R1), bg);
    match label {
        Some(t) => {
            ui.painter().text(badge.center(), Align2::CENTER_CENTER, t, mp(12.5), fg);
        }
        None => {
            let c = badge.center();
            ui.painter().add(egui::Shape::convex_polygon(vec![pos2(c.x - 3.0, c.y - 4.0), pos2(c.x - 3.0, c.y + 4.0), pos2(c.x + 4.0, c.y)], fg, Stroke::NONE));
        }
    }
}

/// Смуга виконання за станами: вичитано (зелений), надіслано (синій), чернетка (жовтий) за порядком, решта — доріжка. Одна для файлів, сцен і верхньої панелі.
pub(crate) fn status_bar(painter: &egui::Painter, bar: Rect, c: &state::Counts, track: Color32) {
    let r = CornerRadius::same(((bar.height() / 2.0).round() as u8).max(1));
    painter.rect_filled(bar, r, track);
    if c.total == 0 {
        return;
    }
    let mut x = bar.left();
    for (n, col) in [(c.approved, ST_APPROVED), (c.sent, ST_SENT), (c.draft, ST_DRAFT)] {
        let w = bar.width() * n as f32 / c.total as f32;
        if w > 0.0 {
            painter.rect_filled(Rect::from_min_size(pos2(x, bar.top()), vec2(w.max(1.0), bar.height())), CornerRadius::ZERO, col);
        }
        x += w;
    }
}

/// Частка перекладеного праворуч у рядку списку: «40%» і шкала 26×4 за станами (вичитано, надіслано, чернетка). Число — усе, що вже має переклад;
/// зеленим, коли все вичитано. Повертає, де закінчується вільне місце для назви.
pub(crate) fn list_progress(ui: &egui::Ui, rect: Rect, c: &state::Counts, on: bool) -> f32 {
    let done = c.draft + c.sent + c.approved;
    let pct = (done * 100).checked_div(c.total).unwrap_or(0);
    let bar = Rect::from_min_size(pos2(rect.right() - 8.0 - 26.0, rect.center().y - 2.0), vec2(26.0, 4.0));
    // доріжка темніша за фон (на вибраному рядку трохи темніша ще)
    let rounded = ui.painter().clone();
    status_bar(&rounded, bar, c, if on { Color32::from_black_alpha(90) } else { TRACK });
    let all_approved = c.total > 0 && c.approved == c.total;
    let g = ui.painter().layout_no_wrap(format!("{pct}%"), mp(12.5), if all_approved { ST_APPROVED } else { MUTE });
    let gw = g.size().x;
    ui.painter().galley(pos2(bar.left() - 6.0 - gw, rect.center().y - g.size().y / 2.0), g, MUTE);
    bar.left() - 6.0 - gw - 6.0
}

/// Позначка довіри до підказки («91%»): насичена від 90 (можна довіряти), м'яка від 70, бліда нижче (перевірте). `strong = false` — приглушена (нижче порога).
/// `right_mid` — права середина; повертає прямокутник позначки.
pub(crate) fn trust_chip(ui: &egui::Ui, right_mid: egui::Pos2, trust: i64, strong: bool) -> Rect {
    let (fill, ink) = if trust >= 90 {
        (accent_solid(), Color32::WHITE)
    } else if trust >= 70 {
        (theme::over(BG, accent(), 0.18), accent_text())
    } else {
        (TAG_FILL, DIM)
    };
    let g = ui.painter().layout_no_wrap(format!("{trust}%"), mp(11.0), ink);
    let r = Rect::from_min_size(pos2(right_mid.x - g.size().x - 14.0, right_mid.y - 9.0), vec2(g.size().x + 14.0, 18.0));
    let fade = if strong { 1.0 } else { 0.5 };
    ui.painter().rect_filled(r, CornerRadius::same(R1), fill.gamma_multiply(fade));
    ui.painter().galley(pos2(r.left() + 7.0, r.center().y - g.size().y / 2.0), g, ink.gamma_multiply(fade));
    r
}

/// Ширина частини «⧉ N ▾» у зʼєднаному блоці повторів нижньої панелі.
fn repeats_part_w(ui: &egui::Ui, n: usize) -> f32 {
    ui.painter().layout_no_wrap(n.to_string(), ipw(13.0, 600), TEXT).size().x + 10.0 + 14.0 + 7.0 + 7.0 + 8.0 + 10.0
}

/// Ширина зірочки у зʼєднаному блоці.
const STAR_W: f32 = 34.0;

/// Зірочка «головний рядок повторів» — ліва частина зʼєднаного блоку (заповнена кольору теми, коли рядок головний; контурна — коли ні).
/// Повертає, чи клікнули.
pub(crate) fn repeats_star(ui: &mut egui::Ui, r: Rect, is_main: bool, id: egui::Id) -> bool {
    let resp = ui.interact(r, id, Sense::click());
    let label = if is_main { "Зняти головного" } else { "Зробити головним" };
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, label));
    if resp.hovered() {
        ui.painter().rect_filled(r.shrink(1.0), CornerRadius { nw: R2 - 1, sw: R2 - 1, ne: 0, se: 0 }, BTN_HOVER);
    }
    let c = r.center();
    let pts: Vec<egui::Pos2> = (0..10).map(|i| {
        let a = -std::f32::consts::FRAC_PI_2 + i as f32 * std::f32::consts::PI / 5.0;
        let rad = if i % 2 == 0 { 7.0 } else { 3.0 };
        c + vec2(rad * a.cos(), rad * a.sin() + 0.5)
    }).collect();
    let ink = if is_main { accent_text() } else if resp.hovered() { TEXT } else { MUTE };
    ui.painter().add(egui::Shape::convex_polygon(pts, if is_main { ink } else { Color32::TRANSPARENT }, Stroke::new(1.3_f32, ink)));
    let tip = if is_main { "Головний рядок повторів: його переклад беруть за зразок. Клік: зняти" } else { "Зробити головним: його переклад беруть за зразок для повторів" };
    resp.on_hover_text(tip).clicked()
}

/// Ширина малої позначки повторів «×N ▾» (та сама, що малює `group_mini`).
pub(crate) fn group_chip_w(ui: &egui::Ui, g: &state::SameGroup) -> f32 {
    ui.painter().layout_no_wrap(format!("×{}", g.n), ipw(11.0, 600), accent_text()).size().x + 3.0 + 7.0
}

/// Мала позначка повторів «×N ▾» під номером рядка в списку: лише текст кольору теми, при наведенні — тло. Клік розгортає чи згортає групу.
pub(crate) fn group_mini(ui: &mut egui::Ui, id: egui::Id, right_mid: egui::Pos2, g: &state::SameGroup, tip: &str) -> bool {
    let tg = ui.painter().layout_no_wrap(format!("×{}", g.n), ipw(11.0, 600), accent_text());
    let w = tg.size().x + 3.0 + 7.0;
    let r = Rect::from_min_max(pos2(right_mid.x - w - 4.0, right_mid.y - 9.0), pos2(right_mid.x + 3.0, right_mid.y + 9.0));
    let resp = ui.interact(r, id, Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, format!("Повтори: {} — {}", g.n, if g.open { "згорнути" } else { "розгорнути" })));
    if resp.hovered() {
        ui.painter().rect_filled(r, CornerRadius::same(5), BTN_HOVER);
    }
    let x0 = right_mid.x - w;
    ui.painter().galley(pos2(x0, right_mid.y - tg.size().y / 2.0), tg.clone(), accent_text());
    icons::paint_rot(ui, Rect::from_center_size(pos2(x0 + tg.size().x + 3.0 + 3.5, right_mid.y), vec2(7.0, 7.0)), "chev", accent_text(), if g.open { 0.0 } else { -std::f32::consts::FRAC_PI_2 });
    resp.on_hover_text(tip).clicked()
}

/// З'єднувач групи однакових рядків: тонка лінія кольору теми під позначкою «×N» (на її боці) від неї вниз через рядки групи;
/// в останнього рядка вона завертає до тексту. Раніше лінія стояла з протилежного боку, і зв'язок між позначкою й рядками не читався.
/// `cx` — вісь позначки, `chip_bottom` — низ позначки в головному рядку (`None` для рядків-копій).
pub(crate) fn group_link(ui: &egui::Ui, cx: f32, rect: Rect, chip_bottom: Option<f32>, last: bool) {
    let st = Stroke::new(1.5_f32, accent_ring());
    let top = chip_bottom.unwrap_or(rect.top());
    if last && chip_bottom.is_none() {
        ui.painter().line_segment([pos2(cx, top), pos2(cx, rect.center().y)], st);
        ui.painter().line_segment([pos2(cx, rect.center().y), pos2(cx - 8.0, rect.center().y)], st);
    } else {
        ui.painter().line_segment([pos2(cx, top), pos2(cx, rect.bottom())], st);
    }
}

/// Текст клітинки, обмежений `max_rows` рядками (`…` у кінці, коли не вміщається).
pub(crate) fn clamp_lines(text: String, font: egui::FontId, color: Color32, width: f32, max_rows: usize, italics: bool) -> egui::text::LayoutJob {
    let mut job = egui::text::LayoutJob::default();
    job.append(&text, 0.0, egui::TextFormat { font_id: font, color, italics, ..Default::default() });
    job.wrap.max_width = width;
    job.wrap.max_rows = max_rows;
    job.wrap.overflow_character = Some('…');
    job
}

/// Те, що чіпляє клавіатурний фокус і клік, лише коли рядок хоч частково видно (зовсім невидимий рядок не буде безіменною зупинкою Tab).
/// Клік працює лише по видимій частині: егуі обрізає область відгуку по вікну списку.
pub(crate) fn sense_if_whole(ui: &egui::Ui, r: Rect) -> Sense {
    if whole_in(ui, r) { Sense::click() } else { Sense::hover() }
}

/// Чи рядок хоч частково у видимій частині списку. Частково видимий рядок малюється й обрізається краєм списку (заходить за нього, а не зникає раніше).
pub(crate) fn whole_in(ui: &egui::Ui, r: Rect) -> bool {
    let vis = ui.clip_rect();
    r.bottom() > vis.top() + 0.5 && r.top() < vis.bottom() - 0.5
}

/// `Painter::with_clip_rect` ЗАМІНЮЄ область обрізання, і текст у клітинці, що виступає за край списку, малювався б поверх шапки й перемикача сторінок.
/// `clip_in` бере перетин із поточною областю, тож усе, що малюється всередині списку, обрізається його краєм.
pub(crate) trait PainterExt {
    fn clip_in(&self, r: Rect) -> egui::Painter;
}
impl PainterExt for egui::Painter {
    fn clip_in(&self, r: Rect) -> egui::Painter {
        self.with_clip_rect(r.intersect(self.clip_rect()))
    }
}

/// «Таблетка» нитки: крапка кольору терміна, слово → переклад (або «ще не перекладено» курсивом).
/// Позиція в UTF-16 → номер символа.
fn char_of_u16(text: &str, u: usize) -> usize {
    let mut acc = 0;
    for (i, c) in text.chars().enumerate() {
        if acc >= u {
            return i;
        }
        acc += c.len_utf16();
    }
    text.chars().count()
}

/// Відрізки рядків галереї, що покривають символи `[a, b)` (номери символів): `(x0, x1, верх, низ)` відносно галереї.
pub(crate) fn galley_spans(galley: &egui::Galley, a: usize, b: usize) -> Vec<(f32, f32, f32, f32)> {
    let (mut out, mut idx) = (Vec::new(), 0usize);
    for row in &galley.rows {
        let n = row.glyphs.len();
        let (lo, hi) = (a.max(idx), b.min(idx + n));
        if lo < hi {
            let (g0, g1) = (&row.glyphs[lo - idx], &row.glyphs[hi - 1 - idx]);
            out.push((g0.pos.x, g1.pos.x + g1.advance_width, row.rect.top(), row.rect.bottom()));
        }
        idx += n + usize::from(row.ends_with_newline);
    }
    out
}

/// Розташування слів вивчених пар у тексті: відрізки в екранних координатах (`origin` — де малюється галерея).
fn word_rects(text: &str, galley: &egui::Galley, origin: egui::Pos2, range: (usize, usize)) -> Vec<Rect> {
    let (a, b) = (char_of_u16(text, range.0), char_of_u16(text, range.1));
    galley_spans(galley, a, b).into_iter().map(|(x0, x1, t, bt)| Rect::from_min_max(origin + vec2(x0, t), origin + vec2(x1, bt))).collect()
}

/// Де кожна літера `text` стоїть у показаному тексті `shown`: у виді «як у грі» додаються перенесення рядків і дефіси, зникають коди гри (`\C[2]`),
/// форми роду стають одним словом, а піктограми — місцями. Збігаються літери й цифри, решта (пробіли, розділові знаки, переноси) пропускається.
/// `None`, коли показаний текст не складається з тих самих літер (наприклад, обидві форми «пішов|пішла»): тоді місць слів не знаємо.
pub(crate) fn align_chars(text: &str, shown: &str) -> Option<Vec<Option<usize>>> {
    let t: Vec<char> = text.chars().collect();
    let s: Vec<char> = shown.chars().collect();
    let mut map: Vec<Option<usize>> = vec![None; t.len()];
    let (mut i, mut j) = (0usize, 0usize);
    while i < t.len() {
        if t[i] == '\\' {
            // код гри: `\C[2]`, `\I[5]`, `\.`: у показаному його нема
            i += 1;
            if i < t.len() && t[i].is_ascii_alphabetic() {
                while i < t.len() && t[i].is_ascii_alphabetic() {
                    i += 1;
                }
                if i < t.len() && t[i] == '[' {
                    while i < t.len() && t[i] != ']' {
                        i += 1;
                    }
                    i += 1;
                }
            } else {
                i += 1;
            }
            continue;
        }
        if t[i].is_alphanumeric() {
            while j < s.len() && !s[j].is_alphanumeric() {
                j += 1;
            }
            if j >= s.len() || s[j].to_lowercase().ne(t[i].to_lowercase()) {
                return None;
            }
            map[i] = Some(j);
            j += 1;
        }
        i += 1;
    }
    Some(map)
}

/// Те саме, що `word_rects`, але галерея може показувати інший текст, ніж `text` (вид «як у грі»): слово шукається за літерами.
fn word_rects_shown(text: &str, galley: &egui::Galley, origin: egui::Pos2, range: (usize, usize)) -> Vec<Rect> {
    if galley.text() == text {
        return word_rects(text, galley, origin, range);
    }
    let (a, b) = (char_of_u16(text, range.0), char_of_u16(text, range.1));
    let Some(map) = align_chars(text, galley.text()) else { return Vec::new() };
    let first = (a..b).find_map(|i| map.get(i).copied().flatten());
    let last = (a..b).rev().find_map(|i| map.get(i).copied().flatten());
    let (Some(x), Some(y)) = (first, last) else { return Vec::new() };
    galley_spans(galley, x, y + 1).into_iter().map(|(x0, x1, t, bt)| Rect::from_min_max(origin + vec2(x0, t), origin + vec2(x1, bt))).collect()
}

/// Крапкова тонка лінія під словом (нитка вивченої пари: варіант «тонка крапкова, світліша»).
fn dotted_under(painter: &egui::Painter, rects: &[Rect], color: Color32) {
    for r in rects {
        let y = r.bottom() - 1.0;
        painter.extend(egui::Shape::dotted_line(&[pos2(r.left(), y), pos2(r.right(), y)], color, 3.0, 0.7));
    }
}

/// Крапкова тонка лінія НАД словом перекладу: нитка закінчується на ній, а не під рядком.
fn dotted_over(painter: &egui::Painter, rects: &[Rect], color: Color32) {
    for r in rects {
        let y = r.top() + 1.5;
        painter.extend(egui::Shape::dotted_line(&[pos2(r.left(), y), pos2(r.right(), y)], color, 3.0, 0.7));
    }
}

/// Нитка між двома точками (вертикальні дотичні): працює в обидва боки — від оригіналу до перекладу й навпаки.
fn thread_between(painter: &egui::Painter, p0: egui::Pos2, p3: egui::Pos2, color: Color32, hovered: bool) {
    let sign = if p3.y >= p0.y { 1.0 } else { -1.0 };
    let dy = (p3.y - p0.y).abs().max(20.0) * 0.5 * sign;
    let (p1, p2) = (pos2(p0.x, p0.y + dy), pos2(p3.x, p3.y - dy));
    let pts: Vec<egui::Pos2> = (0..=28)
        .map(|i| {
            let t = i as f32 / 28.0;
            let u = 1.0 - t;
            pos2(u * u * u * p0.x + 3.0 * u * u * t * p1.x + 3.0 * u * t * t * p2.x + t * t * t * p3.x, u * u * u * p0.y + 3.0 * u * u * t * p1.y + 3.0 * u * t * t * p2.y + t * t * t * p3.y)
        })
        .collect();
    painter.add(egui::Shape::line(pts, Stroke::new(if hovered { 1.4_f32 } else { 1.0 }, color.gamma_multiply(if hovered { 0.9 } else { 0.38 }))));
}

/// Тиха нитка з завитушкою: тонка суцільна крива від слова оригіналу до лінії над словом перекладу. Завжди ледь помітна, при наведенні трохи виразніша.
fn quiet_thread(painter: &egui::Painter, from: Rect, to: Rect, color: Color32, hovered: bool) {
    let (p0, p3) = (pos2(from.center().x, from.bottom()), pos2(to.center().x, to.top() + 1.5));
    let dy = (p3.y - p0.y).max(20.0) * 0.5;
    let (p1, p2) = (pos2(p0.x, p0.y + dy), pos2(p3.x, p3.y - dy));
    let pts: Vec<egui::Pos2> = (0..=28)
        .map(|i| {
            let t = i as f32 / 28.0;
            let u = 1.0 - t;
            pos2(u * u * u * p0.x + 3.0 * u * u * t * p1.x + 3.0 * u * t * t * p2.x + t * t * t * p3.x, u * u * u * p0.y + 3.0 * u * u * t * p1.y + 3.0 * u * t * t * p2.y + t * t * t * p3.y)
        })
        .collect();
    painter.add(egui::Shape::line(pts, Stroke::new(if hovered { 1.4_f32 } else { 1.0 }, color.gamma_multiply(if hovered { 0.68 } else { 0.38 }))));
}

fn thread_chip(ui: &mut egui::Ui, dot: Color32, en: &str, uk: &str, pending: bool) -> egui::Response {
    let font = ip(13.0);
    let g_en = ui.painter().layout_no_wrap(en.to_string(), font.clone(), TEXT);
    let g_ar = ui.painter().layout_no_wrap("→".to_string(), font.clone(), MUTE);
    let g_uk = ui.painter().layout_no_wrap(uk.to_string(), font, if pending { MUTE } else { TEXT });
    let w = 12.0 + 8.0 + 6.0 + g_en.size().x + 7.0 + g_ar.size().x + 7.0 + g_uk.size().x + 12.0;
    let (rect, resp) = ui.allocate_exact_size(vec2(w, 24.0), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, format!("{en} → {uk}")));
    let r = CornerRadius::same(12);
    ui.painter().rect(rect, r, if resp.hovered() { BTN_HOVER } else { PANEL2 }, Stroke::new(1.0_f32, LINE), StrokeKind::Inside);
    let cy = rect.center().y;
    ui.painter().circle_filled(pos2(rect.left() + 16.0, cy), 4.0, dot);
    let mut x = rect.left() + 12.0 + 8.0 + 6.0;
    for (g, wd) in [(g_en.clone(), g_en.size().x), (g_ar.clone(), g_ar.size().x), (g_uk.clone(), g_uk.size().x)] {
        ui.painter().galley(pos2(x, cy - g.size().y / 2.0), g, TEXT);
        x += wd + 7.0;
    }
    resp
}

/// Заголовок картки: великі літери 12 і, за потреби, підпис; колір підпису й лівий відступ: у `.ph` (панелі) — 10 і підпис кольору тексту (`.lt-f`), у `.thr>.lbl` (картка «Внески») — 12 і приглушений лічильник.
/// Звичайний (редагований) вигляд тексту поля: шрифт гри, міжрядковий інтервал гри і ширина переносу вікна повідомлень гри, щоб текст не перескакував
/// між виглядом «як у грі» (спокій) і редагуванням (фокус), а також збігався з оригіналом і продовженням опису.
pub(crate) fn edit_job(ctx: &egui::Context, shown: String, wrap: f32, game_w: f32) -> egui::text::LayoutJob {
    let mut job = egui::text::LayoutJob::simple(shown, crate::theme::game_font(ctx, 15.0), TEXT, wrap.min(game_w));
    job.sections.iter_mut().for_each(|s| s.format.line_height = Some(15.0 * crate::gameview::LINE_RATIO));
    job
}

/// Відступ вмісту від краю рамки в режимі редагування: текст оригіналу й перекладу, початок значків і правий край кнопок (внутрішній, без рамки в 1 px).
pub(crate) const EDIT_PAD: f32 = 14.0;
/// Кнопки в куті рамки поля перекладу (кошик, «Надіслати») стоять з однаковим відступом від обох країв кута, а їхній радіус — радіус рамки мінус цей відступ
/// (вкладені кути мають бути концентричними: 12 − 8 = 4, `R1`), тож криві стикаються по всій довжині й зазор однаковий.
pub(crate) const CORNER_GAP: f32 = 8.0;
pub(crate) const CORNER_R: u8 = CARD_R - 8;

fn card_head_x(ui: &mut egui::Ui, title: &str, sub: Option<&str>, sub_col: Color32, pad: f32, gap: f32) {
    let (h, _) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::hover());
    ui.painter().rect_filled(h, card_top(), PANEL);
    ui.painter().hline(h.x_range(), h.bottom(), Stroke::new(1.0_f32, LINE));
    let g = head_title(ui, title);
    let tw = g.size().x;
    ui.painter().galley(pos2(h.left() + pad, h.center().y - g.size().y / 2.0), g, MUTE);
    if let Some(s) = sub {
        ui.painter().text(pos2(h.left() + pad + tw + gap, h.center().y), Align2::LEFT_CENTER, s, ipw(12.5, if sub_col == TEXT { 500 } else { 400 }), sub_col);
    }
}

/// Зауваження QA смугами-попередженнями (як `.st-warn` у налаштуваннях): кольорова смуга зліва, круглий значок «!», перше речення жирним, далі текст.
/// Червона — помилка, жовта — порада.
pub(crate) fn qa_banners(ui: &mut egui::Ui, issues: &[transly_core::qa::Issue]) -> Vec<(String, bool)> {
    let mut out: Vec<(String, bool)> = Vec::new();
    let split = |m: &str| -> (String, String) {
        match m.find(". ") {
            Some(p) => (m[..=p].to_string(), m[p + 2..].trim().to_string()),
            None => (m.to_string(), String::new()),
        }
    };
    // одна примітка: звичайна смуга; кілька — одна картка зі списком (а не стопка однакових смуг із повторами кнопок)
    if issues.len() == 1 {
        let i = &issues[0];
        let (head, rest) = split(&i.message);
        let bad = i.severity == transly_core::qa::Severity::Bad;
        // порада (жовта) має «Лишити так»; помилку лишити не можна: її виправляють
        match crate::stshell::warn_banner_act(ui, bad, &head, &rest, (!bad).then_some("Лишити так")) {
            1 => out.push((i.key.clone(), false)),
            2 => out.push((i.key.clone(), true)),
            _ => {}
        }
        return out;
    }
    if issues.is_empty() {
        return out;
    }
    let any_bad = issues.iter().any(|i| i.severity == transly_core::qa::Severity::Bad);
    let tint = if any_bad { BAD } else { WARN };
    let (bg, ring) = (theme::over(BG, tint, 0.14), theme::over(BG, tint, 0.60));
    let n = issues.len();
    let title = format!("{n} {} до рядка", transly_core::plural::plural_form(n as i64, ["зауваження", "зауваження", "зауважень"]));
    egui::Frame::new().fill(bg).stroke(Stroke::new(1.0_f32, ring)).corner_radius(CornerRadius::same(crate::theme::R3)).inner_margin(egui::Margin::symmetric(12, 10)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
        let warns = issues.iter().filter(|i| i.severity != transly_core::qa::Severity::Bad).count();
        let stacked = ui.available_width() < 330.0;
        let head = |ui: &mut egui::Ui, out: &mut Vec<(String, bool)>| {
            let (c, _) = ui.allocate_exact_size(vec2(22.0, 22.0), Sense::hover());
            ui.painter().circle_filled(c.center(), 11.0, tint);
            ui.painter().text(c.center(), Align2::CENTER_CENTER, "!", ipw(14.0, 800), Color32::from_rgb(0x1b, 0x1c, 0x1f));
            ui.label(RichText::new(&title).font(ipw(12.5, 700)).color(Color32::WHITE));
            if warns > 0 {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.add(egui::Button::new(RichText::new("Лишити все так").font(ip(12.5)).color(TEXT)).min_size(vec2(0.0, 28.0))).on_hover_text("Бачили й згодні: примітки зникнуть, поки ви не зміните рядок знову").clicked() {
                        for i in issues.iter().filter(|i| i.severity != transly_core::qa::Severity::Bad) {
                            out.push((i.key.clone(), false));
                        }
                    }
                });
            }
        };
        if stacked {
            ui.horizontal(|ui| {
                let (c, _) = ui.allocate_exact_size(vec2(22.0, 22.0), Sense::hover());
                ui.painter().circle_filled(c.center(), 11.0, tint);
                ui.painter().text(c.center(), Align2::CENTER_CENTER, "!", ipw(14.0, 800), Color32::from_rgb(0x1b, 0x1c, 0x1f));
                ui.label(RichText::new(&title).font(ipw(12.5, 700)).color(Color32::WHITE));
            });
            if warns > 0 && ui.add(egui::Button::new(RichText::new("Лишити все так").font(ip(12.5)).color(TEXT)).min_size(vec2(0.0, 28.0))).on_hover_text("Бачили й згодні: примітки зникнуть, поки ви не зміните рядок знову").clicked() {
                for i in issues.iter().filter(|i| i.severity != transly_core::qa::Severity::Bad) {
                    out.push((i.key.clone(), false));
                }
            }
        } else {
            ui.horizontal(|ui| head(ui, &mut out));
        }
        for (k, i) in issues.iter().enumerate() {
            let (h, rest) = split(&i.message);
            let bad = i.severity == transly_core::qa::Severity::Bad;
            let (line, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
            ui.painter().hline(line.x_range(), line.center().y, Stroke::new(1.0_f32, ring));
            ui.horizontal(|ui| {
                let dot = ui.allocate_exact_size(vec2(8.0, 18.0), Sense::hover()).0;
                ui.painter().circle_filled(dot.center(), 3.0, if bad { BAD } else { WARN });
                let menu_w = if bad { 0.0 } else { 30.0 };
                ui.scope(|ui| {
                    ui.set_max_width((ui.available_width() - menu_w).max(80.0));
                    let mut job = egui::text::LayoutJob::default();
                    job.append(&h, 0.0, egui::TextFormat { font_id: ipw(12.5, 700), color: Color32::WHITE, ..Default::default() });
                    if !rest.is_empty() {
                        job.append(&format!(" {rest}"), 0.0, egui::TextFormat { font_id: ip(12.5), color: TEXT, ..Default::default() });
                    }
                    ui.add(egui::Label::new(job).wrap());
                });
                if !bad {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let (r, resp) = ui.allocate_exact_size(vec2(24.0, 24.0), Sense::click());
                        if resp.hovered() {
                            ui.painter().rect_filled(r, CornerRadius::same(8), GHOST_HOVER);
                        }
                        icons::paint(ui, Rect::from_center_size(r.center(), vec2(16.0, 16.0)), "dots", if resp.hovered() { Color32::WHITE } else { TEXT });
                        resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, format!("Дії з приміткою: {h}")));
                        let resp = resp.on_hover_text("Лишити так або більше не питати про цей тип");
                        crate::pop(ui, &resp, &format!("qa-note-{k}"), |ui| {
                            ui.set_min_width(260.0);
                            if crate::mi(ui, "Лишити так", true).clicked() {
                                out.push((i.key.clone(), false));
                            }
                            if crate::mi(ui, "Не питати про цей тип у проєкті", true).clicked() {
                                out.push((i.key.clone(), true));
                            }
                        });
                    });
                }
            });
        }
    });
    out
}

/// Пунктирний розділювач продовження опису (колір `EDGE`): починається й закінчується повним штрихом, проміжки однакові;
/// `inset` — відступ від країв області (у картці оригіналу 0, у полі перекладу 14, щоб лінії збігалися).
pub(crate) fn dashed_divider(ui: &mut egui::Ui, inset: f32) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
    let (x0, x1) = ((r.left() + inset).round(), (r.right() - inset).round());
    let (dash, gap) = (10.0_f32, 7.0_f32);
    let len = (x1 - x0).max(dash);
    let n = (((len + gap) / (dash + gap)).round() as usize).max(1);
    let gap = if n > 1 { (len - n as f32 * dash) / (n - 1) as f32 } else { 0.0 };
    let y = r.center().y.round();
    let stroke = Stroke::new(1.0_f32, crate::theme::EDGE);
    for i in 0..n {
        let s = x0 + i as f32 * (dash + gap);
        ui.painter().hline(s..=(s + dash), y, stroke);
    }
}

/// Пунктирна рамка зі скругленими кутами (для примар): контур розбито на точки й пущено штрихами.
pub(crate) fn dashed_round_rect(painter: &egui::Painter, rect: Rect, radius: f32, stroke: Stroke) {
    let r = radius.min(rect.width() / 2.0).min(rect.height() / 2.0);
    let mut pts: Vec<egui::Pos2> = Vec::new();
    let arc = |pts: &mut Vec<egui::Pos2>, c: egui::Pos2, a0: f32| {
        for i in 0..=6 {
            let a = a0 + i as f32 / 6.0 * std::f32::consts::FRAC_PI_2;
            pts.push(c + vec2(r * a.cos(), r * a.sin()));
        }
    };
    arc(&mut pts, pos2(rect.left() + r, rect.top() + r), std::f32::consts::PI);
    arc(&mut pts, pos2(rect.right() - r, rect.top() + r), std::f32::consts::PI * 1.5);
    arc(&mut pts, pos2(rect.right() - r, rect.bottom() - r), 0.0);
    arc(&mut pts, pos2(rect.left() + r, rect.bottom() - r), std::f32::consts::FRAC_PI_2);
    pts.push(pts[0]);
    painter.extend(egui::Shape::dashed_line(&pts, stroke, 5.0, 4.0));
}

/// Назва в заголовку будь-якої картки (ліві, праві, «Внески»): великі літери 12, вага 600, інтервал .06 — одна для всіх.
pub(crate) fn head_title(ui: &egui::Ui, title: &str) -> std::sync::Arc<egui::Galley> {
    spaced_w(ui, title, 12.0, 600, MUTE, 0.06)
}

/// Поле пошуку, одне на весь застосунок (заголовки карток і фільтр таблиці): висота 24, радіус 8, лупа 12 зліва, текст 12,5, «✕» справа, коли щось набрано.
/// `hint` — те, що видно в порожньому полі, `label` — назва для доступності.
pub(crate) fn search_field(ui: &mut egui::Ui, rect: Rect, text: &mut String, hint: &str, label: &str, id: &str) -> egui::Response {
    ui.painter().rect_filled(rect, CornerRadius::same(8), BG);
    ui.painter().rect_stroke(rect, CornerRadius::same(8), Stroke::new(1.0_f32, LINE), StrokeKind::Inside);
    icons::paint(ui, Rect::from_center_size(pos2(rect.left() + 15.0, rect.center().y), vec2(12.0, 12.0)), "search", MUTE);
    let clear_w = if text.is_empty() { 0.0 } else { 22.0 };
    let inner_rect = Rect::from_min_max(pos2(rect.left() + 27.0, rect.top() + 2.0), pos2((rect.right() - 6.0 - clear_w).max(rect.left() + 40.0), rect.bottom() - 2.0));
    let mut inner = ui.new_child(egui::UiBuilder::new().max_rect(inner_rect));
    let resp = inner.add(egui::TextEdit::singleline(text).hint_text(crate::theme::hint(hint)).frame(false).desired_width(inner_rect.width()).font(ip(12.5)));
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::TextEdit, true, label));
    if !text.is_empty() && mini_icon(ui, pos2(rect.right() - 13.0, rect.center().y), "close", id).on_hover_text("Очистити пошук").clicked() {
        text.clear();
    }
    resp
}

/// Щойно натиснули кнопку миші поза `rect` (клік «деінде»: поле пошуку втрачає фокус і, якщо порожнє, зникає).
fn click_outside(ui: &egui::Ui, rect: Rect) -> bool {
    ui.input(|i| i.pointer.any_pressed() && i.pointer.interact_pos().is_some_and(|p| !rect.contains(p)))
}

/// Підпис великими літерами з міжлітерним інтервалом `em` (як `text-transform:uppercase; letter-spacing` у вебі).
pub(crate) fn spaced(ui: &egui::Ui, text: &str, size: f32, color: Color32, em: f32) -> std::sync::Arc<egui::Galley> {
    spaced_w(ui, text, size, 400, color, em)
}

/// Те саме з вагою шрифту (`.pn-h`: 600).
pub(crate) fn spaced_w(ui: &egui::Ui, text: &str, size: f32, weight: u16, color: Color32, em: f32) -> std::sync::Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::single_section(text.to_uppercase(), egui::TextFormat { font_id: ipw(size, weight), color, extra_letter_spacing: size * em, ..Default::default() });
    job.wrap.max_width = f32::INFINITY;
    ui.painter().layout_job(job)
}

/// Колір аватара автора, як у вебі (`colorOf` у `discuss.ts`): шість кольорів за хешем імені (код першого UTF-16-знака кожного символу).
pub(crate) fn who_color(name: &str) -> Color32 {
    const C: [(u8, u8, u8); 6] = [(0x7a, 0x62, 0xd8), (0x3d, 0x8b, 0xd9), (0x2f, 0x9e, 0x7f), (0xc0, 0x80, 0x3a), (0xc2, 0x5b, 0x8a), (0x6f, 0x7f, 0x8c)];
    let mut h: u32 = 0;
    for ch in name.chars() {
        let unit = ch.encode_utf16(&mut [0u16; 2])[0];
        h = h.wrapping_mul(31).wrapping_add(u32::from(unit));
    }
    let (r, g, b) = C[h as usize % C.len()];
    Color32::from_rgb(r, g, b)
}

/// Порожній стан розділу (`.pn-mid`): текст 14 приглушений по центру тіла картки (відступи тіла 6 зверху, 12 знизу).
pub(crate) fn empty_note(ui: &mut egui::Ui, text: &str) {
    let area = ui.available_rect_before_wrap();
    ui.allocate_rect(area, Sense::hover());
    // текст переноситься в ширину колонки (у вузькій колонці він не обрізається з боків)
    let job = egui::text::LayoutJob::simple(text.to_string(), ip(14.0), MUTE, (area.width() - 24.0).max(40.0));
    let g = ui.fonts(|f| f.layout_job(job));
    let c = pos2(area.center().x, (area.top() + 6.0 + area.bottom() - 12.0) / 2.0);
    ui.painter().galley(pos2(c.x - g.size().x / 2.0, c.y - g.size().y / 2.0), g, MUTE);
}

/// Ширини бічних колонок (ліва — картка з проміжком, права — картки зі смужкою) за шириною вікна. У повному вікні 306 і 396; у малому вони стискаються
/// (спершу права до 260, потім ліва до 250), щоб на основному полотні лишалося місце для таблиці. Ширину бере і верхня панель, щоб перемикач режимів
/// стояв у лівому верхньому куті полотна.
pub(crate) fn panel_widths(window_w: f32, left_open: bool, right_open: bool) -> (f32, f32) {
    // закрита колонка не займає місця: ліва зникає зовсім (лишається смужка значків), права — лише смужка зі значками (40)
    let (mut left, mut right) = (if left_open { 306.0_f32 } else { 0.0 }, if right_open { 396.0_f32 } else { 40.0 });
    let canvas = window_w - 34.0 - left - right - 6.0;
    let need = (560.0 - canvas).max(0.0);
    let from_right = if right_open { need.min(right - 260.0) } else { 0.0 };
    right -= from_right;
    if left_open {
        left -= (need - from_right).min(left - 250.0);
    }
    (left, right)
}

/// Верх першої кнопки смужки від верху вікна: центр кнопки (28) на рівні тексту заголовка картки (центр 58): 40 + 4 + 14.
const RAIL_TOP: f32 = 4.0;

/// Кнопка смужки (`.strip button`, `#stabs button`, режими): 28×28, радіус 8, значок 17; активна — заливка й кільце 1 px (`theme::rail_colors`), білий значок;
/// наведення — біле 7 %. Однакова для лівої, правої смужки й смужки режимів.
pub(crate) fn rail_button(ui: &mut egui::Ui, r: Rect, id: egui::Id, ic: &str, on: bool, lit: bool, enabled: bool) -> egui::Response {
    let resp = ui.interact(r, id, if enabled { Sense::click() } else { Sense::hover() });
    if on {
        let (fill, ring) = theme::rail_colors(r.center(), lit);
        ui.painter().rect_filled(r, CornerRadius::same(8), fill);
        ui.painter().rect_stroke(r, CornerRadius::same(8), Stroke::new(1.0_f32, ring), StrokeKind::Inside);
    } else if enabled && resp.hovered() {
        ui.painter().rect_filled(r, CornerRadius::same(8), theme::over_ground_at(r.center(), 0.07));
    }
    icons::paint(ui, Rect::from_center_size(r.center(), vec2(17.0, 17.0)), ic, if on { Color32::WHITE } else if enabled { MUTE } else { DIM });
    resp
}

/// Прапорець 14×14 (як у старому): рамка, при відміченні заливка кольору теми й пташка.
pub(crate) fn paint_check(ui: &egui::Ui, c: egui::Pos2, on: bool, hover: bool) {
    let r = Rect::from_center_size(c, vec2(14.0, 14.0));
    ui.painter().rect_filled(r, CornerRadius::same(4), if on { accent_solid() } else { BG });
    ui.painter().rect_stroke(r, CornerRadius::same(4), Stroke::new(1.0_f32, if on { accent_solid() } else if hover { TEXT } else { MUTE }), StrokeKind::Inside);
    if on {
        let p = Stroke::new(1.6_f32, Color32::WHITE);
        ui.painter().line_segment([pos2(c.x - 3.5, c.y), pos2(c.x - 1.0, c.y + 2.8)], p);
        ui.painter().line_segment([pos2(c.x - 1.0, c.y + 2.8), pos2(c.x + 3.8, c.y - 3.0)], p);
    }
}

/// Картка лівої колонки в заданому прямокутнику: рамку малюємо самі, бо рамка панелі egui додає до ширини поля й рамку й обрізає її праворуч.
fn card_in(ui: &mut egui::Ui, rect: Rect, add: impl FnOnce(&mut egui::Ui)) {
    let mut cui = ui.new_child(egui::UiBuilder::new().max_rect(rect));
    card_lr(0, 0).outer_margin(egui::Margin::ZERO).show(&mut cui, |ui| {
        ui.set_min_height(rect.height() - 2.0);
        ui.set_max_height(rect.height() - 2.0);
        ui.spacing_mut().item_spacing.y = 0.0;
        add(ui);
    });
}

/// Сіре «вибране» у вікні, де ви зараз не працюєте: біле 15 % із кільцем біле 26 % (`--sel`, `--on-ring`).
const SEL_RING_GRAY: Color32 = Color32::from_rgb(89, 89, 92);

impl App {
    /// Заливка й кільце вибраного елемента: у робочому вікні — колір теми (`--use`, `--use-ring`), в інших — сірі (`states.css`).
    pub(crate) fn chosen(&self, pane: Pane) -> (Color32, Color32) {
        if self.lit(pane) {
            (sel_use(), accent_ring())
        } else {
            (SEL_GRAY, SEL_RING_GRAY)
        }
    }

    // ------------------------------------------------------------------ смужка значків
    /// Ліва колонка показує одне вікно (файли, рядки, сцени чи «Пов’язане») або два: файли зверху, а під ними рядки чи сцени (як `split` у вебі).
    pub(crate) fn left_is_both(&self) -> bool {
        self.left_open && self.left_both && self.rail != 3 && (self.focus || self.scene_mode)
    }

    /// Друге вікно, коли їх два: сцени (у режимі «Сцена» чи коли вибрано їх) або рядки.
    pub(crate) fn left_second(&self) -> usize {
        if self.scene_mode || self.rail == 2 {
            2
        } else {
            1
        }
    }

    /// Що з вікон є в цьому режимі: таблиця — це вже рядки, тож лише файли й «Пов’язане»; «Редагування» має ще рядки, а сцени — лише для файлу, де вони є.
    fn fit_left(&mut self) {
        let table = !self.focus && !self.scene_mode;
        if table {
            self.left_both = false;
            if self.rail == 1 || self.rail == 2 {
                self.rail = 0;
            }
        } else if self.scene_mode {
            if self.rail == 1 {
                self.rail = 2;
            }
        } else if self.rail == 2 && !self.st.file.is_some_and(|f| self.st.has_scenes(f)) {
            self.rail = 1;
        }
    }

    /// Клік по кнопці смужки перемикає своє вікно (правила веба): файли ділять колонку з рядками чи сценами, «Пов’язане» займає її всю.
    pub(crate) fn strip_click(&mut self, want: usize) {
        let cur = self.rail;
        let both = self.left_is_both();
        let second = self.left_second();
        let only = |s: &mut Self, x: usize| {
            s.left_open = true;
            s.left_both = false;
            s.rail = x;
        };
        if want == 3 || cur == 3 {
            if self.left_open && cur == want {
                self.left_open = false;
            } else {
                only(self, want);
            }
            self.left_both = false;
        } else if !self.left_open {
            only(self, want);
        } else if both {
            if want == 0 {
                only(self, second);
            } else if want == second {
                only(self, 0);
            } else {
                self.rail = want;
            }
        } else if cur == want {
            self.left_open = false;
        } else if cur == 0 {
            self.left_both = true;
            self.rail = if want == 2 { 2 } else { 0 };
        } else if want == 0 {
            self.left_both = true;
        } else {
            only(self, want);
        }
        self.pane = if self.left_open { pane_of_rail(self.rail) } else { Pane::Centre };
        if self.left_open && self.left_is_both() && want == 0 {
            self.pane = Pane::Files;
        }
    }

    pub(crate) fn strip(&mut self, ctx: &egui::Context) {
        self.fit_left();
        let edit = self.focus && !self.scene_mode;
        let has_sc = self.st.file.is_some_and(|f| self.st.has_scenes(f));
        let both = self.left_is_both();
        let second = self.left_second();
        egui::SidePanel::left("strip").exact_width(34.0).resizable(false).show_separator_line(false).frame(egui::Frame::new().fill(Color32::TRANSPARENT)).show(ctx, |ui| {
            let sc = (2, "scene", "Сцени файлу");
            let groups: Vec<Vec<(usize, &str, &str)>> = if self.scene_mode {
                vec![vec![(0, "files", "Файли гри")], vec![sc], vec![(3, "book", "Пов’язане: слова, конструкції, однакові рядки")]]
            } else if edit {
                let mut mid = vec![(1, "rows", "Рядки файлу")];
                if has_sc {
                    mid.push(sc);
                }
                vec![vec![(0, "files", "Файли гри")], mid, vec![(3, "book", "Пов’язане: слова, конструкції, однакові рядки")]]
            } else {
                vec![vec![(0, "files", "Файли гри")], vec![(3, "book", "Пов’язане: слова, конструкції, однакові рядки")]]
            };
            let mut y = ui.max_rect().top() + RAIL_TOP;
            let x = ui.max_rect().left() + 6.0;
            for (gi, g) in groups.iter().enumerate() {
                if gi > 0 {
                    ui.painter().hline((x + 5.0)..=(x + 23.0), y + 3.0, Stroke::new(1.0_f32, LINE));
                    y += 7.0;
                }
                for (idx, ic, tip) in g {
                    let r = Rect::from_min_size(pos2(x, y), vec2(28.0, 28.0));
                    let on = self.left_open && if both { *idx == 0 || *idx == second } else { *idx == self.rail };
                    let resp = rail_button(ui, r, ui.id().with(("strip", *idx)), ic, on, self.lit(pane_of_rail(*idx)), true);
                    resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, true, on, format!("Панель: {tip}")));
                    if resp.on_hover_text(*tip).clicked() {
                        // клік по активній кнопці ховає ліву колонку, і полотно розтягується (як у вебі)
                        self.strip_click(*idx);
                    }
                    y += 34.0;
                }
            }
        });
    }

    // ------------------------------------------------------------------ ліва панель
    /// Яке вікно колонки під вказівником: у режимі «разом» верхня картка — файли, нижня — рядки чи сцени.
    pub(crate) fn left_pane_at(&self, ctx: &egui::Context, p: egui::Pos2) -> Pane {
        if self.left_is_both() {
            if ctx.data(|d| d.get_temp::<Rect>(egui::Id::new("pane-left-top"))).is_some_and(|r| r.contains(p)) {
                return Pane::Files;
            }
            return pane_of_rail(self.left_second());
        }
        pane_of_rail(self.rail)
    }

    /// Ліва колонка: одна картка (файли, рядки, сцени, «Пов’язане») або дві («Файли й рядки», «Файли й сцени»), у кожної той самий заголовок
    /// із пошуком, меню ⋮ і «—».
    pub(crate) fn left_panel(&mut self, ctx: &egui::Context) {
        let both = self.left_is_both();
        let w = ctx.data(|d| d.get_temp::<(f32, f32)>(egui::Id::new("panel-w"))).unwrap_or((306.0, 396.0)).0;
        egui::SidePanel::left("lcol").exact_width(w).resizable(false).show_separator_line(false).frame(egui::Frame::new()).show(ctx, |ui| {
            let full = ui.max_rect();
            let rect = Rect::from_min_max(pos2(full.left() + 6.0, full.top()), pos2(full.right(), full.bottom() - 6.0));
            ctx.data_mut(|d| d.insert_temp(egui::Id::new("pane-left"), rect));
            if both {
                let gap = 6.0_f32;
                let h = rect.height();
                let top_h = (h * self.left_split).clamp(110.0, (h - gap - 110.0).max(110.0));
                let top = Rect::from_min_size(rect.min, vec2(rect.width(), top_h));
                let bot = Rect::from_min_max(pos2(rect.left(), top.bottom() + gap), rect.max);
                ctx.data_mut(|d| d.insert_temp(egui::Id::new("pane-left-top"), top));
                // роздільник між картками тягнеться вертикально (`#rz-y`)
                let sp = Rect::from_min_max(pos2(rect.left(), top.bottom() - 2.0), pos2(rect.right(), bot.top() + 2.0));
                let resp = ui.interact(sp, ui.id().with("lsplit"), Sense::DRAG);
                if resp.hovered() || resp.dragged() {
                    ctx.set_cursor_icon(egui::CursorIcon::ResizeVertical);
                }
                if resp.dragged() {
                    self.left_split = ((top_h + resp.drag_delta().y) / h).clamp(0.1, 0.9);
                }
                card_in(ui, top, |ui| self.card_files(ui));
                let second = self.left_second();
                card_in(ui, bot, |ui| if second == 2 { self.card_scenes(ui) } else { self.card_rows(ui) });
            } else {
                ctx.data_mut(|d| d.remove::<Rect>(egui::Id::new("pane-left-top")));
                let rail = self.rail;
                card_in(ui, rect, |ui| match rail {
                    3 => self.card_gloss(ui),
                    2 => self.card_scenes(ui),
                    1 => self.card_rows(ui),
                    _ => self.card_files(ui),
                });
            }
        });
    }

    fn card_files(&mut self, ui: &mut egui::Ui) {
        self.win_head(ui, 0, "Файли гри", None);
        self.tree_body(ui);
    }

    fn file_stem(&self) -> String {
        self.st.file.and_then(|f| self.st.file_names().get(f).cloned()).map(|n| n.trim_end_matches(".json").to_string()).unwrap_or_default()
    }

    fn card_rows(&mut self, ui: &mut egui::Ui) {
        let name = self.file_stem();
        self.win_head(ui, 1, "Рядки", Some(&name));
        if let Some(f) = self.st.file {
            self.rows_cards(ui, f);
        }
    }

    fn card_scenes(&mut self, ui: &mut egui::Ui) {
        let name = self.file_stem();
        self.win_head(ui, 2, "Сцени", Some(&name));
        if let Some(f) = self.st.file {
            self.scenes_body(ui, f);
        }
    }

    fn card_gloss(&mut self, ui: &mut egui::Ui) {
        self.win_head(ui, 3, "Глосарій", None);
        // терміни проєкту прямо в панелі (раніше — абзац пояснення й велика кнопка); усе решта — на окремому екрані (F4)
        let terms = self.st.glossary_terms();
        let rules = self.st.lex_rules().len();
        let area = ui.available_rect_before_wrap();
        let mut cui = ui.new_child(egui::UiBuilder::new().max_rect(area.shrink2(vec2(0.0, 0.0))));
        cui.spacing_mut().item_spacing = vec2(0.0, 0.0);
        let summary = format!("{} · {}", transly_core::plural::plural(terms.len() as i64, ["запис", "записи", "записів"]), transly_core::plural::plural(rules as i64, ["правило", "правила", "правил"]));
        egui::Frame::new().inner_margin(egui::Margin { left: 14, right: 14, top: 8, bottom: 6 }).show(&mut cui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 6.0;
            ui.label(RichText::new(summary).font(ip(12.5)).color(MUTE));
            if crate::plain_button(ui, "Відкрити глосарій  (F4)").on_hover_text("Окремий екран глосарія: записи, правила, пропозиції, пам’ять перекладів, однакові рядки й розбіжності").clicked() {
                self.lex_open = true;
            }
        });
        if terms.is_empty() {
            crate::stshell::hint(&mut cui, "Глосарій порожній: додайте термін у панелі «Пов’язане» або на екрані глосарія.");
        } else {
            egui::ScrollArea::vertical().id_salt("gloss-left").auto_shrink([false; 2]).show(&mut cui, |ui| {
                ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
                for (i, t) in terms.iter().enumerate() {
                    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 28.0), Sense::click());
                    if resp.hovered() {
                        ui.painter().rect_filled(rect.shrink2(vec2(6.0, 0.0)), CornerRadius::same(8), GHOST_HOVER);
                    }
                    ui.painter().circle_filled(pos2(rect.left() + 18.0, rect.center().y), 3.5, crate::term_color(i));
                    let uses = self.st.usage_counts(t).map(|u| u.rows);
                    let right = uses.map_or(String::new(), |n| format!("{n}"));
                    let rg = ui.painter().layout_no_wrap(right, ip(11.0), DIM);
                    ui.painter().galley(pos2(rect.right() - 14.0 - rg.size().x, rect.center().y - rg.size().y / 2.0), rg.clone(), DIM);
                    let room = (rect.width() - 30.0 - 14.0 - rg.size().x - 8.0).max(40.0);
                    let line = crate::fit_font(ui, &format!("{} → {}", t.en, t.uk), room, ip(12.5));
                    ui.painter().text(pos2(rect.left() + 30.0, rect.center().y), Align2::LEFT_CENTER, line, ip(12.5), TEXT);
                    if resp.on_hover_text(format!("{} → {}", t.en, t.uk)).clicked() {
                        self.lex_open = true;
                    }
                }
            });
        }
        ui.allocate_rect(area, Sense::hover());
    }

    /// Заголовок картки лівої колонки (`.ph.card-ph`): назва (і файл), поле пошуку (коли відкрито чи щось набрано), меню ⋮ і «—» (сховати колонку).
    fn win_head(&mut self, ui: &mut egui::Ui, win: usize, title: &str, sub: Option<&str>) {
        let (h, _) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::hover());
        ui.painter().rect_filled(h, card_top(), PANEL);
        ui.painter().hline(h.x_range(), h.bottom(), Stroke::new(1.0_f32, LINE));
        let g = head_title(ui, title);
        let tw = g.size().x;
        // кнопки праворуч: «—» і ⋮ (пошук є в усіх, крім «Пов’язаного», де лише «—»)
        let searchable = win < 3 && match win {
            0 => self.st.is_open(),
            _ => self.st.file.is_some(),
        };
        // значки «⋮» і «—» видно, коли вказівник над карткою (як `.ph .ico` у вебі), а ще поки відкрито пошук чи меню чи є що сказати (крапка на ⋮)
        let q_empty = match win {
            0 => self.win_q[0].is_empty(),
            1 => self.st.search.is_empty(),
            2 => self.win_q[1].is_empty(),
            _ => true,
        };
        let searching = searchable && (self.win_search[win] || !q_empty);
        let pop_id = ui.make_persistent_id(format!("lh-pop{win}"));
        let show = ui.rect_contains_pointer(ui.max_rect()) || searching || ui.memory(|m| m.is_popup_open(pop_id));
        let hide_r = Rect::from_center_size(pos2(h.right() - 20.0, h.center().y), vec2(24.0, 24.0));
        let hide = ui.interact(hide_r, ui.id().with(format!("lh-hide{win}")), Sense::click()).on_hover_text("Сховати панель");
        hide.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, "Сховати панель"));
        // значки «⋮» і «—» видно, лише коли вказівник над карткою (чи відкрито пошук або меню); у спокої заголовок чистий. Місце за ними лишається (клацати можна й наосліп)
        if hide.hovered() {
            ui.painter().rect_filled(hide_r, CornerRadius::same(8), GHOST_HOVER);
        }
        if show {
            icons::paint(ui, Rect::from_center_size(hide_r.center(), vec2(14.0, 14.0)), "minus", if hide.hovered() { TEXT } else { MUTE });
        }
        let hide_clicked = hide.clicked();
        let mut left_edge = h.right() - 32.0;
        if searchable {
            let c = pos2(h.right() - 20.0 - 26.0, h.center().y);
            let r = Rect::from_center_size(c, vec2(24.0, 24.0));
            let resp = ui.interact(r, ui.id().with(("lh-menu", win)), Sense::click());
            {
                if resp.hovered() {
                    ui.painter().rect_filled(r, CornerRadius::same(8), GHOST_HOVER);
                }
                // «⋮» і «—» малюються одним способом (значки зі штрихів) і тим самим кольором, тож виглядають однаково
                if show {
                    icons::paint(ui, Rect::from_center_size(c, vec2(14.0, 14.0)), "dots", if resp.hovered() { TEXT } else { MUTE });
                }
                if !q_empty {
                    ui.painter().circle_filled(pos2(r.right() - 3.0, r.top() + 5.0), 3.0, accent());
                }
            }
            let resp = resp.on_hover_text("Пошук у цьому вікні");
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, format!("Меню вікна «{title}»: пошук")));
            let has_q = !q_empty;
            let mut act = 0u8;
            pop(ui, &resp, &format!("lh-pop{win}"), |ui| {
                if mi(ui, "Фільтр у списку  (Ctrl+F)", true).clicked() {
                    act = 1;
                }
                if mi(ui, "Скинути пошук", has_q || self.win_search[win]).clicked() {
                    act = 2;
                }
                // налаштування вигляду списку «Рядки» тут, де меню вікна («⋮»), а не в окремих налаштуваннях
                if win == 1 {
                    menu_sep(ui);
                    if mi(ui, format!("Зебра  ({})", if self.rows_zebra { "увімкнена" } else { "вимкнена" }), true).on_hover_text("Кожен другий рядок списку й таблиці трохи темніший").clicked() {
                        act = 4;
                    }
                    if mi(ui, format!("Щільний список  ({})", if self.compact_rows { "увімкнено" } else { "вимкнено" }), true).on_hover_text("Щільно: вибраний рядок — повна картка, решта по два тексти (більше рядків на екрані)").clicked() {
                        act = 5;
                    }
                }
                menu_sep(ui);
                if mi(ui, "Сховати панель", true).clicked() {
                    act = 3;
                }
            });
            match act {
                1 => {
                    self.win_search[win] = true;
                    self.win_focus = Some(win);
                }
                2 => self.clear_win_search(win),
                4 => self.rows_zebra = !self.rows_zebra,
                5 => self.compact_rows = !self.compact_rows,
                3 => {
                    self.left_open = false;
                    self.pane = Pane::Centre;
                }
                _ => {}
            }
            left_edge = c.x - 18.0;
        }
        if searching {
            // поле пошуку накриває назву картки й бере все місце до кнопок; те саме поле, що й фільтр таблиці
            let x0 = h.left() + 8.0;
            let fin = Rect::from_min_max(pos2(x0, h.top() + 5.0), pos2((left_edge).max(x0 + 60.0), h.bottom() - 5.0));
            let (hint, label) = [("Пошук", "Пошук у файлах гри"), ("Пошук", "Пошук рядків"), ("Пошук", "Пошук сцен")][win];
            let q: &mut String = match win {
                0 => &mut self.win_q[0],
                1 => &mut self.st.search,
                _ => &mut self.win_q[1],
            };
            let resp = search_field(ui, fin, q, hint, label, &format!("lh-x{win}"));
            let esc = resp.has_focus() && ui.input(|i| i.key_pressed(egui::Key::Escape));
            let just_opened = self.win_focus == Some(win);
            if just_opened {
                resp.request_focus();
                self.win_focus = None;
            }
            // порожнє поле, у яке вже не пишуть, саме зникає — лишається назва картки
            let idle = !just_opened && !resp.has_focus() && q.is_empty();
            if click_outside(ui, fin) && resp.has_focus() {
                resp.surrender_focus();
            }
            if esc || idle {
                self.clear_win_search(win);
            }
        } else {
            ui.painter().galley(pos2(h.left() + 10.0, h.center().y - g.size().y / 2.0), g, MUTE);
            if let Some(s) = sub {
                let clip = Rect::from_min_max(pos2(h.left() + 10.0 + tw + 7.3, h.top()), pos2(left_edge, h.bottom()));
                let fitted = fit_font(ui, s, clip.width(), ipw(12.5, 500));
                ui.painter().clip_in(clip).text(pos2(clip.left(), h.center().y), Align2::LEFT_CENTER, fitted, ipw(12.5, 500), TEXT);
            }
        }
        if hide_clicked {
            self.left_open = false;
            self.pane = Pane::Centre;
        }
    }

    pub(crate) fn clear_win_search(&mut self, win: usize) {
        match win {
            0 => self.win_q[0].clear(),
            1 => self.st.search.clear(),
            _ => self.win_q[1].clear(),
        }
        self.win_search[win] = false;
    }

    fn tree_body(&mut self, ui: &mut egui::Ui) {
        let prog = self.st.file_status_counts();
        let names = self.st.file_names();
        let kind = |n: &str| -> usize {
            let b = n.rsplit('/').next().unwrap_or(n);
            if !b.to_lowercase().ends_with(".json") {
                2
            } else if b.starts_with("Map") && b.len() > 8 && b[3..b.len() - 5].chars().all(|c| c.is_ascii_digit()) {
                1
            } else {
                0
            }
        };
        let folders = [("data", 0usize), ("maps", 1), ("Тексти", 2)];
        let has_data = (0..names.len()).any(|i| kind(&names[i]) == 0);
        // пошук у файлах: за назвою файлу й назвою мапи; під час пошуку теки розгорнуті
        let fq = self.win_q[0].trim().to_lowercase();
        let hit: Vec<bool> = (0..names.len()).map(|i| fq.is_empty() || names[i].to_lowercase().contains(&fq) || self.st.map_title(i).is_some_and(|t| t.to_lowercase().contains(&fq))).collect();
        if !fq.is_empty() && !hit.iter().any(|h| *h) {
            empty_note(ui, "Нічого не знайдено");
            return;
        }
        // порядок файлів, як їх видно зверху вниз (для діапазону Shift-кліком і «вибрати всі»)
        let order: Vec<usize> = folders
            .iter()
            .filter(|(_, k)| !self.tree_closed.contains(k) || !fq.is_empty())
            .flat_map(|(_, k)| (0..names.len()).filter(|i| kind(&names[*i]) == *k && hit[*i]).collect::<Vec<_>>())
            .collect();
        if self.files_all {
            self.files_all = false;
            self.files_sel = order.iter().copied().collect();
            self.files_anchor = order.first().copied();
        }
        self.files_sel.retain(|i| *i < names.len());
        let mut active_seen: Option<bool> = None;
        let mut active_y: Option<(f32, f32)> = None;
        let want_locate = self.locate == Some(2);
        let fade_out = egui::ScrollArea::vertical().id_salt("treescroll").auto_shrink([false; 2]).show(ui, |ui| {
            let origin = ui.min_rect().top();
            ui.spacing_mut().item_spacing.y = 0.0;
            ui.add_space(12.0);
            for (title, k) in folders {
                // як у старому: мапи лежать усередині data
                let inset = if k == 1 && has_data { 20.0 } else { 6.0 };
                let members: Vec<usize> = (0..names.len()).filter(|i| kind(&names[*i]) == k && hit[*i]).collect();
                if members.is_empty() {
                    continue;
                }
                let open = !self.tree_closed.contains(&k) || !fq.is_empty();
                let w = ui.available_width() - 2.0 * inset;
                let (hr, hresp) = ui.allocate_exact_size(vec2(w + 2.0 * inset, 24.0), Sense::click());
                let hdr_whole = whole_in(ui, hr);
                let hr = hr.shrink2(vec2(inset, 0.0));
                hresp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, format!("Тека {title}")));
                if hdr_whole && hresp.hovered() {
                    ui.painter().rect_filled(hr, CornerRadius::same(8), GHOST_HOVER);
                }
                // шеврон 8×8 (`.node .chev`): колір приглушений, при наведенні — текст; згорнута тека — повернутий на −90°
                let chev_c = if hresp.hovered() { TEXT } else { MUTE };
                if hdr_whole {
                    icons::paint_rot(ui, Rect::from_center_size(pos2(hr.left() + 10.0, hr.center().y), vec2(8.0, 8.0)), "chev", chev_c, if open { 0.0 } else { -std::f32::consts::FRAC_PI_2 });
                    // назва папки — в одній колонці з бейджами файлів (x = лівий край бейджа)
                    ui.painter().text(pos2(hr.left() + 20.0, hr.center().y), Align2::LEFT_CENTER, title, ip(12.5), TEXT);
                }
                if hdr_whole && hresp.clicked() {
                    if open {
                        self.tree_closed.insert(k);
                    } else {
                        self.tree_closed.remove(&k);
                    }
                }
                if !open {
                    continue;
                }
                for i in members {
                    let name = &names[i];
                    let stem = name.trim_end_matches(".json").to_string();
                    let probe = Rect::from_min_size(ui.cursor().min, vec2(w + 2.0 * inset, 24.0));
                    let (rect, resp) = ui.allocate_exact_size(vec2(w + 2.0 * inset, 24.0), sense_if_whole(ui, probe));
                    if self.st.file == Some(i) {
                        active_seen = Some(ui.clip_rect().contains_rect(rect));
                        active_y = Some((rect.top() - origin, rect.bottom() - origin));
                        if want_locate {
                            scroll_to_grips(ui, rect);
                        }
                    }
                    if !whole_in(ui, rect) {
                        continue;
                    }
                    let rect = rect.shrink2(vec2(inset, 0.0));
                    let cur = self.st.file == Some(i);
                    let picked = self.files_sel.contains(&i);
                    resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, true, cur || picked, name.clone()));
                    if cur || picked {
                        let (fill, ring) = self.chosen(Pane::Files);
                        ui.painter().rect_filled(rect, CornerRadius::same(8), fill);
                        ui.painter().rect_stroke(rect, CornerRadius::same(8), Stroke::new(1.0_f32, ring), StrokeKind::Inside);
                    } else if resp.hovered() {
                        ui.painter().rect_filled(rect, CornerRadius::same(8), GHOST_HOVER);
                    }
                    let (label, bg, fg, bw) = match k {
                        1 => ("MAP", Color32::from_rgb(0x23, 0x3a, 0x2e), Color32::from_rgb(0x7f, 0xd0, 0x8a), 22.0),
                        2 => ("Aa", Color32::from_rgb(0x35, 0x29, 0x4a), VIOLET, 22.0),
                        _ => ("{}", Color32::from_rgb(0x3b, 0x35, 0x24), Color32::from_rgb(0xe5, 0xc0, 0x6a), 22.0),
                    };
                    list_badge(ui, rect.left() + 20.0, rect.center().y, Some(label), bg, fg);
                    let _ = bw;
                    let counts = prog.get(i).cloned().unwrap_or_default();
                    let name_right = if counts.total > 0 || cur { list_progress(ui, rect, &counts, cur) } else { rect.right() - 8.0 };
                    let clip = Rect::from_min_max(pos2(rect.left() + 20.0 + 22.0 + 6.0, rect.top()), pos2(name_right, rect.bottom()));
                    let painter = ui.painter().clip_in(clip);
                    // довга назва закінчується «…» (раніше її просто різало посеред літери), повна — у підказці
                    let room = clip.width();
                    let shown_full;
                    let mut full_name = stem.clone();
                    match self.st.map_title(i) {
                        Some(t) => {
                            full_name = format!("{t} · {stem}");
                            let shown = crate::fit_font(ui, &t, room, ip(12.5));
                            let tw = ui.painter().layout_no_wrap(shown.clone(), ip(12.5), TEXT).size().x;
                            shown_full = shown == t;
                            painter.text(pos2(clip.left(), rect.center().y), Align2::LEFT_CENTER, shown, ip(12.5), TEXT);
                            if shown_full && tw + 8.0 + 24.0 < room {
                                painter.text(pos2(clip.left() + tw + 8.0, rect.center().y), Align2::LEFT_CENTER, &stem, ip(12.5), MUTE);
                            }
                        }
                        None => {
                            let shown = crate::fit_font(ui, &stem, room, ip(12.5));
                            shown_full = shown == stem;
                            painter.text(pos2(clip.left(), rect.center().y), Align2::LEFT_CENTER, shown, ip(12.5), TEXT);
                        }
                    }
                    let resp = if shown_full { resp } else { resp.on_hover_text(full_name) };
                    if resp.clicked() {
                        let mods = ui.input(|i| i.modifiers);
                        if mods.command {
                            // Ctrl-клік додає чи знімає файл; відкритий зараз файл теж стає частиною вибору
                            if self.files_sel.is_empty() {
                                if let Some(c) = self.st.file {
                                    self.files_sel.insert(c);
                                }
                            }
                            if !self.files_sel.remove(&i) {
                                self.files_sel.insert(i);
                            }
                            self.files_anchor = Some(i);
                        } else if mods.shift {
                            let a = self.files_anchor.or(self.st.file).unwrap_or(i);
                            if let (Some(pa), Some(pb)) = (order.iter().position(|x| *x == a), order.iter().position(|x| *x == i)) {
                                self.files_sel = order[pa.min(pb)..=pa.max(pb)].iter().copied().collect();
                            }
                            self.files_anchor = Some(a);
                        } else {
                            self.files_sel.clear();
                            self.files_anchor = Some(i);
                            self.st.switch_file(i);
                            self.draft_for = None;
                            self.cell_edit = None;
                        }
                        self.pane = Pane::Files;
                    }
                    // правий клік по невибраному файлу скидає вибір: меню стосується лише його
                    if resp.secondary_clicked() && !self.files_sel.contains(&i) {
                        self.files_sel.clear();
                    }
                    // правий клік: відкрити, показати в провіднику, скопіювати назву чи шлях
                    let mut open_it = false;
                    let mut hints_for: Option<usize> = None;
                    let group: Vec<usize> = if self.files_sel.len() > 1 && self.files_sel.contains(&i) { self.files_sel.iter().copied().collect() } else { Vec::new() };
                    resp.context_menu(|ui| {
                        crate::menu_style(ui);
                        if !group.is_empty() {
                            // кілька вибраних файлів: ті самі дії, що й для одного, разом для всіх
                            let n_terms: usize = group.iter().map(|f| self.st.file_term_pairs(*f).len()).sum();
                            let rows_of = |st: &state::AppState, f: usize, want: RowStatus| -> std::collections::HashSet<usize> { (0..st.row_count(f)).filter(|r| st.status_of(f, *r) == want).collect() };
                            let drafts: usize = group.iter().map(|f| rows_of(&self.st, *f, RowStatus::Draft).len()).sum();
                            let sent: usize = group.iter().map(|f| rows_of(&self.st, *f, RowStatus::Sent).len()).sum();
                            ui.label(RichText::new(format!("Вибрано файлів: {}", group.len())).size(crate::theme::snap(12.0)).color(MUTE));
                            crate::menu_sep(ui);
                            if crate::mi(ui, format!("Слова з файлів → у глосарій (вивчені)  ({n_terms})"), n_terms > 0).clicked() {
                                let n: usize = group.iter().map(|f| self.st.approve_file_terms(*f)).sum();
                                self.message = format!("Додано термінів у глосарій: {n} (файлів: {})", group.len());
                                ui.close_menu();
                            }
                            let n_new = self.st.glossary_new_count(&group);
                            if crate::mi(ui, format!("Усі переклади файлів → у глосарій  ({n_new} нових)"), n_new > 0).on_hover_text("Короткі перекладені рядки стають парами «оригінал → переклад» у глосарії; наявні терміни не змінюються. Скасувати можна").clicked() {
                                self.message = self.st.files_to_glossary(&group);
                                ui.close_menu();
                            }
                            if crate::mi(ui, format!("Надіслати чернетки вибраних файлів  ({drafts})"), drafts > 0).clicked() {
                                for f in &group {
                                    let d = rows_of(&self.st, *f, RowStatus::Draft);
                                    if !d.is_empty() {
                                        self.st.bulk_rows(*f, &d, false);
                                    }
                                }
                                self.message = format!("Надіслано чернеток: {drafts} (файлів: {})", group.len());
                                ui.close_menu();
                            }
                            if crate::mi(ui, format!("Вичитати надіслані вибраних файлів  ({sent})"), sent > 0).clicked() {
                                for f in &group {
                                    let d = rows_of(&self.st, *f, RowStatus::Sent);
                                    if !d.is_empty() {
                                        self.st.bulk_rows(*f, &d, true);
                                    }
                                }
                                self.message = format!("Вичитано: {sent} (файлів: {})", group.len());
                                ui.close_menu();
                            }
                            crate::menu_sep(ui);
                            if crate::mi(ui, "Виділити всі файли   Ctrl+A", true).clicked() {
                                self.files_all = true;
                                ui.close_menu();
                            }
                            if crate::mi(ui, "Зняти виділення", true).clicked() {
                                self.files_sel.clear();
                                ui.close_menu();
                            }
                            return;
                        }
                        if crate::mi(ui, "Відкрити", true).clicked() {
                            open_it = true;
                            ui.close_menu();
                        }
                        let loc = self.st.file_location(i);
                        if crate::mi(ui, "Показати в провіднику", loc.is_some()).clicked() {
                            if let Some(p) = &loc {
                                crate::state::reveal_in_explorer(p);
                            }
                            ui.close_menu();
                        }
                        if crate::mi(ui, "Копіювати назву файлу", true).clicked() {
                            ui.ctx().copy_text(name.clone());
                            ui.close_menu();
                        }
                        if crate::mi(ui, "Копіювати шлях", loc.is_some()).clicked() {
                            if let Some(p) = &loc {
                                ui.ctx().copy_text(p.to_string_lossy().to_string());
                            }
                            ui.close_menu();
                        }
                        // дії над усім файлом: терміни, чернетки, вичитка, підказки
                        crate::menu_sep(ui);
                        let n_terms = self.st.file_term_pairs(i).len();
                        if crate::mi(ui, if n_terms > 0 { format!("Слова з файлу → у глосарій (вивчені)  ({n_terms})") } else { "Слова з файлу → у глосарій (вивчені)".to_string() }, n_terms > 0).on_hover_text("Додає в глосарій усі певні пари слів цього файлу одним кліком; спірні лишаються для окремого перегляду").clicked() {
                            let n = self.st.approve_file_terms(i);
                            self.message = format!("Додано термінів у глосарій: {n}");
                            ui.close_menu();
                        }
                        let n_new = self.st.glossary_new_count(&[i]);
                        if crate::mi(ui, if n_new > 0 { format!("Усі переклади файлу → у глосарій  ({n_new} нових)") } else { "Усі переклади файлу → у глосарій".to_string() }, n_new > 0).on_hover_text("Короткі перекладені рядки файлу стають парами «оригінал → переклад» у глосарії; наявні терміни не змінюються. Скасувати можна").clicked() {
                            self.message = self.st.files_to_glossary(&[i]);
                            ui.close_menu();
                        }
                        crate::menu_sep(ui);
                        let rows_of = |st: &state::AppState, want: RowStatus| -> std::collections::HashSet<usize> { (0..st.row_count(i)).filter(|r| st.status_of(i, *r) == want).collect() };
                        let (drafts, sent) = (rows_of(&self.st, RowStatus::Draft), rows_of(&self.st, RowStatus::Sent));
                        if crate::mi(ui, if drafts.is_empty() { "Надіслати чернетки файлу".to_string() } else { format!("Надіслати чернетки файлу  ({})", drafts.len()) }, !drafts.is_empty()).clicked() {
                            self.message = self.st.bulk_rows(i, &drafts, false);
                            ui.close_menu();
                        }
                        if crate::mi(ui, if sent.is_empty() { "Вичитати надіслані файлу".to_string() } else { format!("Вичитати надіслані файлу  ({})", sent.len()) }, !sent.is_empty()).clicked() {
                            self.message = self.st.bulk_rows(i, &sent, true);
                            ui.close_menu();
                        }
                        if crate::mi(ui, "Прийняти підказки…", true).clicked() {
                            hints_for = Some(i);
                            ui.close_menu();
                        }
                        crate::menu_sep(ui);
                        if crate::mi(ui, "Виділити всі файли   Ctrl+A", true).clicked() {
                            self.files_all = true;
                            ui.close_menu();
                        }
                    });
                    if open_it {
                        self.st.switch_file(i);
                        self.draft_for = None;
                        self.cell_edit = None;
                    }
                    if let Some(fi) = hints_for {
                        self.st.switch_file(fi);
                        self.draft_for = None;
                        self.cell_edit = None;
                        self.hints_open = true;
                    }
                }
            }
        });
        let bar_dbl = scroll_fade_at(&fade_out, ui, active_y);
        self.locate_list(ui, bar_dbl, active_seen, 2, "Повернутися до активного файлу");
    }

    /// Кнопка «до активного» для списків, чий активний елемент знаходять під час малювання: `seen` — чи його видно (`None`, коли активного нема).
    fn locate_list(&mut self, ui: &mut egui::Ui, bar_dbl: bool, seen: Option<bool>, id: u8, label: &str) {
        if self.locate == Some(id) {
            self.locate = None;
        }
        let _ = (seen, label);
        if bar_dbl {
            self.locate = Some(id);
            ui.ctx().request_repaint();
        }
    }

    // ------------------------------------------------------------------ права колонка
    /// Права колонка: розділи «Активність», «Пов’язане», «Обговорення» на рівних частинах і смужка значків, що їх вмикають.
    pub(crate) fn right_panel(&mut self, ctx: &egui::Context) {
        let edit = self.focus && !self.scene_mode;
        let mi = usize::from(edit);
        // три розділи: Активність, Пов’язане, Обговорення; картинки рядка вбудовано в «Редагування» (справа від полів) і в таблицю (мініатюра з великим прев’ю при наведенні)
        let nsec = 3;
        egui::SidePanel::right("rightcol").exact_width(ctx.data(|d| d.get_temp::<(f32, f32)>(egui::Id::new("panel-w"))).unwrap_or((306.0, 396.0)).1).resizable(false).show_separator_line(false).frame(egui::Frame::new()).show(ctx, |ui| {
            let full = ui.max_rect();
            // смужка значків
            let rx = full.right() - 34.0;
            let hint_related = match (self.st.file, self.st.row) {
                (Some(f), Some(r)) => !self.st.tm_matches(f, r).is_empty() || self.st.group_info(f, r).is_some() || (!edit && !self.st.issues(f, r, &self.draft).is_empty()),
                _ => false,
            };
            let tips = [("history", "Історія рядка: хто, коли й що змінював"), ("link", "Пов’язане: терміни, пам’ять, однакові рядки"), ("cmt", "Обговорення"), ("image", "Картинки рядка: іконка, обличчя, ворог, картинка")];
            for (i, (ic, tip)) in tips.iter().enumerate().take(nsec) {
                let r = Rect::from_min_size(pos2(rx, full.top() + RAIL_TOP + i as f32 * 34.0), vec2(28.0, 28.0));
                let on = self.right_secs[mi][i] && !self.squeeze_right;
                let resp = rail_button(ui, r, ui.id().with(("rrail", i)), ic, on, self.lit(Pane::Right), true);
                // «Пов'язане» закрите, а для рядка є що показати (збіг пам'яті, примітка QA, повтори): крапка кольору теми на значку
                if i == 1 && !on && hint_related {
                    let c = pos2(r.right() - 4.0, r.top() + 4.0);
                    ui.painter().circle_filled(c, 5.0, BG);
                    ui.painter().circle_filled(c, 3.5, accent_solid());
                }
                resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, true, on, format!("Права панель: {tip}")));
                if resp.on_hover_text(*tip).clicked() {
                    if self.squeeze_right {
                        // колонку згорнуто через брак місця: клік показує її попри це
                        self.right_force = true;
                        self.right_secs[mi][i] = true;
                    } else {
                        self.right_secs[mi][i] = !self.right_secs[mi][i];
                    }
                }
            }
            let on: Vec<usize> = (0..nsec).filter(|i| self.right_secs[mi][*i] && !self.squeeze_right).collect();
            if on.is_empty() {
                return;
            }
            let area = Rect::from_min_max(pos2(full.left() + 6.0, full.top()), pos2(rx - 6.0, full.bottom() - 6.0));
            ctx.data_mut(|d| d.insert_temp(egui::Id::new("pane-right"), area));
            let gap = 6.0;
            // висоти розділів: кожен має свій мінімум (в «Обговоренні» знизу поле на 114, над ним лишається місце для гілок), решта ділиться порівну;
            // коли всі три не вміщаються, мінімуми стискаються разом (раніше всі отримували порівну й «Обговорення» стискалось до заголовка й поля)
            let mins = [150.0_f32, 150.0, 260.0];
            let avail = area.height() - gap * (on.len() as f32 - 1.0);
            // порожні розділи («Брак активності», «Брак коментарів») не займають своєї частини: лишається заголовок і рядок, а місце віддається тим, де є що читати
            let (act_empty, com_empty) = match (self.st.file, self.st.row) {
                (Some(f), Some(r)) => (self.st.history(f, r).is_empty(), self.st.threads(f, r).is_empty()),
                _ => (true, true),
            };
            let small = [64.0_f32, 150.0, 190.0];
            let collapsed = |s: usize| (s == 0 && act_empty) || (s == 2 && com_empty);
            let all_collapsed = on.iter().all(|s| collapsed(*s));
            let fixed: f32 = if all_collapsed { 0.0 } else { on.iter().filter(|s| collapsed(**s)).map(|s| small[*s]).sum() };
            let flex: Vec<usize> = on.iter().copied().filter(|s| all_collapsed || !collapsed(*s)).collect();
            let rest = (avail - fixed).max(0.0);
            let need: f32 = flex.iter().map(|s| mins[*s]).sum();
            let heights: Vec<f32> = on.iter().map(|s| {
                if !all_collapsed && collapsed(*s) {
                    small[*s]
                } else if need <= rest {
                    mins[*s] + (rest - need) / flex.len().max(1) as f32
                } else {
                    mins[*s] * rest / need.max(1.0)
                }
            }).collect();
            let mut top_y = area.top();
            for (n, sec) in on.iter().enumerate() {
                let each = heights[n];
                let rect = Rect::from_min_size(pos2(area.left(), top_y), vec2(area.width(), each));
                top_y += each + gap;
                let mut cui = ui.new_child(egui::UiBuilder::new().max_rect(rect));
                card_lr(0, 0).outer_margin(egui::Margin::ZERO).show(&mut cui, |ui| {
                    ui.set_min_height(each - 2.0);
                    ui.set_max_height(each - 2.0);
                    let title = ["Активність", "Пов’язане", "Обговорення"][*sec];
                    ui.spacing_mut().item_spacing.y = 0.0; // після заголовка одразу тіло (у вебі проміжків між ними немає)
                    let (h, _) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::hover());
                    ui.painter().rect_filled(h, card_top(), PANEL);
                    ui.painter().hline(h.x_range(), h.bottom(), Stroke::new(1.0_f32, LINE));
                    let g = head_title(ui, title);
                    ui.painter().galley(pos2(h.left() + 14.0, h.center().y - g.size().y / 2.0), g, MUTE);
                    if ui.rect_contains_pointer(h) && mini_icon(ui, pos2(h.right() - 20.0, h.center().y), "minus", &format!("sec-x{sec}")).on_hover_text("Сховати розділ").clicked() {
                        self.right_secs[mi][*sec] = false;
                    }
                    match *sec {
                        0 => self.activity_body(ui),
                        1 => self.related_body(ui),
                        _ => self.comments_body(ui),
                    }
                });
            }
        });
    }

    /// Стрічка активності рядка, як у вебі (`.ac-*`): записи під заголовком дня, у кожного кругла піктограма 28, «хто що» й час праворуч, під ними текст
    /// (прибране закреслене, додане підсвічене); при наведенні замість часу — кнопки «відновити» й «було до цього».
    fn activity_body(&mut self, ui: &mut egui::Ui) {
        let (Some(f), Some(r)) = (self.st.file, self.st.row) else {
            empty_note(ui, "Оберіть рядок");
            return;
        };
        let hist = self.st.history(f, r);
        if hist.is_empty() {
            empty_note(ui, "Брак активності");
            return;
        }
        let now = state::now_ms();
        let off = |t: i64| chrono::TimeZone::timestamp_millis_opt(&chrono::Local, t).single().map_or(0, |d| i64::from(chrono::Offset::fix(d.offset()).local_minus_utc()) / 60);
        let mut restore: Option<String> = None;
        let mut cmp_toggle: Option<usize> = None;
        if self.hist_for != Some((f, r)) {
            self.hist_cmp.clear();
            self.hist_for = Some((f, r));
        }
        let cmp_on = self.hist_cmp.clone();
        let current = self.st.target_of(f, r);
        let fade_out = egui::ScrollArea::vertical().id_salt("actscroll").auto_shrink([false; 2]).show(ui, |ui| {
            egui::Frame::new().inner_margin(egui::Margin { left: 14, right: 14, top: 6, bottom: 12 }).show(ui, |ui| {
                ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
                let w = ui.available_width();
                let mut day = String::new();
                for (i, h) in hist.iter().enumerate() {
                    let label = transly_core::historyview::day_label(h.rec.at, now, &off);
                    if label != day {
                        // розділювач дня: підпис 12 по центру, по боках лінії (поле зверху 16, перший — 2; знизу 8)
                        ui.add_space(if i == 0 { 2.0 } else { 16.0 });
                        let (sr, _) = ui.allocate_exact_size(vec2(w, 17.0), Sense::hover());
                        let g = ui.painter().layout_no_wrap(label.clone(), ip(12.5), DIM);
                        let (tw, cx, cy) = (g.size().x, sr.center().x, sr.center().y);
                        ui.painter().hline(sr.left()..=(cx - tw / 2.0 - 10.0), cy, Stroke::new(1.0_f32, LINE));
                        ui.painter().hline((cx + tw / 2.0 + 10.0)..=sr.right(), cy, Stroke::new(1.0_f32, LINE));
                        ui.painter().galley(pos2(cx - tw / 2.0, cy - g.size().y / 2.0), g, DIM);
                        ui.add_space(8.0);
                        day = label;
                    }
                    // текст запису: зміни від версії до дії (або сам текст), 15 з висотою рядка 21
                    let text_w = w - 38.0;
                    let mut job = egui::text::LayoutJob::default();
                    job.wrap.max_width = text_w;
                    let plain = |color: Color32| egui::TextFormat { font_id: ip(15.0), color, line_height: Some(21.0), ..Default::default() };
                    if h.rec.text.is_empty() {
                        job.append("текст не змінювався", 0.0, egui::TextFormat { color: DIM, font_id: ip(12.5), line_height: Some(21.0), ..Default::default() });
                    } else if h.before.is_empty() && !cmp_on.contains(&h.index) {
                        job.append(&h.rec.text, 0.0, plain(TEXT));
                    } else {
                        // «Порівняти з поточним»: що зникне й що повернеться, якщо відновити цю версію; інакше — зміни від версії до дії
                        let cmp_diff = if cmp_on.contains(&h.index) { Some(transly_core::textdiff::diff_words(&current, &h.rec.text)) } else { None };
                        append_diff(&mut job, cmp_diff.as_ref().unwrap_or(&h.diff), ip(15.0), 21.0);
                    }
                    let tg = ui.fonts(|f| f.layout_job(job));
                    let hint_g = cmp_on.contains(&h.index).then(|| ui.painter().layout("Закреслене зникне, підкреслене повернеться, якщо відновити цю версію.".to_string(), ip(12.5), DIM, text_w));
                    let hint_h = hint_g.as_ref().map_or(0.0, |g| 3.0 + g.size().y);
                    let head_h = 17.5;
                    let body_h = (head_h + 3.0 + tg.size().y + hint_h).max(28.0);
                    let (row, resp) = ui.allocate_exact_size(vec2(w, 8.0 + body_h + 8.0), Sense::hover());
                    let top = row.top() + 8.0;
                    // піктограма-коло 28 (біле 8 %), колір за видом дії
                    let kind = transly_core::historyview::activity_kind(&h.rec.what);
                    use transly_core::historyview::ActivityKind as K;
                    // колір кола — колір стану, до якого привела дія (як крапки станів у таблиці): правка — чернетка, надіслано, вичитано; повернення — нейтральне
                    let (name, tint) = match kind {
                        K::Send => ("send", INFO),
                        K::Approve => ("check", OK),
                        K::Restore | K::Back => ("restore", MUTE),
                        K::Edit => ("pencil", WARN),
                    };
                    let c = pos2(row.left() + 14.0, top + 14.0);
                    ui.painter().circle_filled(c, 14.0, if matches!(kind, K::Restore | K::Back) { Color32::from_white_alpha(20) } else { over_color(BG, tint, 0.16) });
                    icons::paint(ui, Rect::from_center_size(c, vec2(14.0, 14.0)), name, tint);
                    // «хто» (насичений) і «що» (приглушений), тег поточної версії
                    let x0 = row.left() + 38.0;
                    let who = if h.rec.who.is_empty() { "Хтось" } else { h.rec.who.as_str() };
                    // праворуч стоїть час (чи кнопки при наведенні): заголовок не заходить на їхнє місце, а довгий скорочується «…» (повний текст у підказці)
                    let when_text = (h.rec.at != 0).then(|| chrono::DateTime::from_timestamp_millis(h.rec.at).map(|d| d.with_timezone(&chrono::Local).format("%H:%M").to_string()).unwrap_or_default());
                    let time_w = when_text.as_ref().map_or(0.0, |t| ui.painter().layout_no_wrap(t.clone(), ip(13.0), DIM).size().x);
                    let tools_n = usize::from(h.can_restore) + usize::from(h.can_restore_before) + usize::from(!h.rec.text.is_empty() && !h.is_current);
                    let reserve = if resp.hovered() { tools_n as f32 * 24.0 } else { time_w } + 8.0;
                    let mut hj = egui::text::LayoutJob::default();
                    hj.wrap.max_width = (row.right() - x0 - reserve).max(40.0);
                    hj.wrap.max_rows = 1;
                    hj.wrap.break_anywhere = true;
                    hj.wrap.overflow_character = Some('…');
                    let hf = |color: Color32| egui::TextFormat { font_id: ip(13.0), color, line_height: Some(17.5), ..Default::default() };
                    hj.append(who, 0.0, egui::TextFormat { font_id: ipw(13.0, 600), ..hf(TEXT) });
                    let full_head = format!("{who} {}{}", h.rec.what, if h.is_current { " зараз у полі" } else { "" });
                    hj.append(&format!(" {}{}", h.rec.what, if h.is_current { " зараз у полі" } else { "" }), 0.0, hf(MUTE));
                    let hg = ui.fonts(|f| f.layout_job(hj));
                    let truncated = hg.rows.len() > 1 || hg.elided;
                    let head_rect = Rect::from_min_size(pos2(x0, top), hg.size());
                    ui.painter().galley(pos2(x0, top), hg, MUTE);
                    if truncated {
                        ui.interact(head_rect, ui.id().with(("hist-head", i)), Sense::hover()).on_hover_text(full_head);
                    }
                    if resp.hovered() {
                        // кнопки 22×22 (r6) на місці часу: відновити цю версію, повернути те, що було до неї
                        let mut rx = row.right();
                        let mut tools: Vec<(&str, &str, String)> = Vec::new();
                        if h.can_restore {
                            tools.push(("restore", "Відновити цю версію: замінити переклад цим текстом", h.rec.text.clone()));
                        }
                        if h.can_restore_before {
                            tools.push(("before", "Було до цього: повернути текст, що був перед цією дією", h.before.clone()));
                        }
                        if !h.rec.text.is_empty() && !h.is_current {
                            tools.push(("cmp", if cmp_on.contains(&h.index) { "Показати зміну" } else { "Порівняти з поточним" }, String::new()));
                        }
                        for (n, tip, text) in tools.into_iter().rev() {
                            let b = Rect::from_min_size(pos2(rx - 22.0, top - 2.0), vec2(22.0, 22.0));
                            rx -= 24.0;
                            let br = ui.interact(b, ui.id().with(("hist-tool", i, n)), Sense::click());
                            if br.hovered() {
                                ui.painter().rect_filled(b, CornerRadius::same(crate::theme::R2), GHOST_HOVER);
                            }
                            icons::paint(ui, Rect::from_center_size(b.center(), vec2(14.0, 14.0)), n, if br.hovered() { TEXT } else { MUTE });
                            if br.on_hover_text(tip).clicked() {
                                if n == "cmp" {
                                    cmp_toggle = Some(h.index);
                                } else {
                                    restore = Some(text);
                                }
                            }
                        }
                    } else if h.rec.at != 0 {
                        let when = chrono::DateTime::from_timestamp_millis(h.rec.at).map(|d| d.with_timezone(&chrono::Local).format("%H:%M").to_string()).unwrap_or_default();
                        let g = ui.painter().layout_no_wrap(when, ip(13.0), DIM);
                        let gw = g.size().x;
                        ui.painter().galley(pos2(row.right() - gw, top), g, DIM);
                    }
                    let th = tg.size().y;
                    ui.painter().galley(pos2(x0, top + head_h + 3.0), tg, TEXT);
                    if let Some(g) = hint_g {
                        ui.painter().galley(pos2(x0, top + head_h + 3.0 + th + 3.0), g, DIM);
                    }
                }
            });
        });
        scroll_fade(&fade_out, ui, BG);
        if let Some(i) = cmp_toggle {
            if !self.hist_cmp.remove(&i) {
                self.hist_cmp.insert(i);
            }
        }
        if let Some(t) = restore {
            self.draft = t;
        }
    }

    /// Обговорення (`.cm-*`): гілки списком із аватаром, відповідями й діями; знизу, поза прокруткою, поле нового коментаря (текст 64 + панель 49).
    fn comments_body(&mut self, ui: &mut egui::Ui) {
        let (Some(f), Some(r)) = (self.st.file, self.st.row) else {
            empty_note(ui, "Оберіть рядок");
            return;
        };
        let full = ui.available_rect_before_wrap();
        ui.allocate_rect(full, Sense::hover());
        let dock_h = 114.0_f32.min(full.height());
        let list = Rect::from_min_max(full.min, pos2(full.right(), full.bottom() - dock_h));
        let dock = Rect::from_min_max(pos2(full.left(), full.bottom() - dock_h), full.max);
        let mut lui = ui.new_child(egui::UiBuilder::new().max_rect(list));
        lui.set_clip_rect(list);
        self.comment_threads(&mut lui, f, r);
        self.comment_dock(ui, dock, f, r);
    }

    /// Одне повідомлення: аватар 28, «ім'я дата», текст 13,5 (рядок 19,6). `nested` — відповідь (зсув 14, ліва лінія 2).
    fn comment_line(&self, ui: &mut egui::Ui, c: &transly_core::model::Comment, nested: bool, hover_acts: Option<&mut (Option<String>, Option<String>)>) {
        let id = transly_core::workflow::comment_id(c);
        let w = ui.available_width();
        let inset = if nested { 14.0 + 2.0 + 12.0 } else { 0.0 };
        let text_w = w - inset - 38.0;
        let who = if c.who.is_empty() { "Хтось" } else { c.who.as_str() };
        let fmt = |t: i64| chrono::DateTime::from_timestamp_millis(t).map(|d| d.with_timezone(&chrono::Local).format("%d.%m, %H:%M").to_string()).unwrap_or_default();
        let mut when = fmt(c.at);
        if c.ed.is_some_and(|e| e > c.at) {
            when.push_str(&format!(" · змінено {}", fmt(c.ed.unwrap_or(0))));
        }
        let mut job = egui::text::LayoutJob::default();
        job.wrap.max_width = text_w;
        job.append(&c.text, 0.0, egui::TextFormat { font_id: ip(13.0), color: TEXT, line_height: Some(19.6), ..Default::default() });
        let tg = ui.fonts(|f| f.layout_job(job));
        let mine = c.who == self.st.who();
        let acts_h = if mine && hover_acts.is_some() { 2.0 + 18.0 } else { 0.0 };
        let h = (17.5 + 3.0 + tg.size().y + acts_h).max(28.0);
        let (row, resp) = ui.allocate_exact_size(vec2(w, h), Sense::hover());
        if nested {
            ui.painter().rect_filled(Rect::from_min_size(pos2(row.left() + 14.0, row.top()), vec2(2.0, row.height())), CornerRadius::ZERO, LINE);
        }
        let x = row.left() + inset;
        let ac = pos2(x + 14.0, row.top() + 14.0);
        ui.painter().circle_filled(ac, 14.0, who_color(who));
        ui.painter().text(ac, Align2::CENTER_CENTER, who.chars().next().map(|ch| ch.to_uppercase().to_string()).unwrap_or_else(|| "?".into()), ipw(12.5, 600), Color32::from_rgb(0x11, 0x11, 0x11));
        let g = ui.painter().layout_no_wrap(who.to_string(), ipw(13.0, 500), TEXT);
        let gw = g.size().x;
        ui.painter().galley(pos2(x + 38.0, row.top()), g, TEXT);
        ui.painter().text(pos2(x + 38.0 + gw + 8.0, row.top() + 1.5), Align2::LEFT_TOP, when, ip(11.0), MUTE);
        ui.painter().galley(pos2(x + 38.0, row.top() + 17.5 + 3.0), tg.clone(), TEXT);
        if let Some(out) = hover_acts {
            if mine && resp.hovered() {
                // «Редагувати» · «Видалити» (у два кліки), 12, проміжок 12; з'являються при наведенні (`.cm-acts`)
                let confirm = self.del_confirm.as_deref() == Some(id.as_str());
                let y = row.top() + 17.5 + 3.0 + tg.size().y + 2.0;
                let mut lx = x + 38.0;
                for (kind, label) in [(0u8, "Редагувати"), (1, if confirm { "Справді видалити?" } else { "Видалити" })] {
                    let danger = kind == 1 && confirm;
                    let g = ui.painter().layout_no_wrap(label.to_string(), ip(12.5), if danger { BAD } else { MUTE });
                    let r = Rect::from_min_size(pos2(lx, y), vec2(g.size().x, 18.0));
                    let br = ui.interact(r, ui.id().with(("cm-act", &id, kind)), Sense::click());
                    ui.painter().galley(pos2(r.left(), r.center().y - g.size().y / 2.0), g, if danger { BAD } else if br.hovered() { TEXT } else { MUTE });
                    if br.clicked() {
                        if kind == 0 {
                            out.1 = Some(id.clone());
                        } else {
                            out.0 = Some(id.clone());
                        }
                    }
                    lx += r.width() + 12.0;
                }
            }
        }
    }

    /// Коментар, що правиться: те саме місце, поле (3 рядки) замість тексту, «Зберегти» й «Скасувати» (Ctrl+Enter зберігає). `Some(true)` — зберегти, `Some(false)` — скасувати.
    fn comment_edit_ui(&mut self, ui: &mut egui::Ui, c: &transly_core::model::Comment, nested: bool) -> Option<bool> {
        let inset = if nested { 14.0 + 2.0 + 12.0 } else { 0.0 };
        let who = if c.who.is_empty() { "Хтось" } else { c.who.as_str() };
        let mut done = None;
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
            ui.add_space(inset);
            let (ar, _) = ui.allocate_exact_size(vec2(28.0, 28.0), Sense::hover());
            ui.painter().circle_filled(ar.center(), 14.0, who_color(who));
            ui.painter().text(ar.center(), Align2::CENTER_CENTER, who.chars().next().map(|ch| ch.to_uppercase().to_string()).unwrap_or_else(|| "?".into()), ipw(12.5, 600), Color32::from_rgb(0x11, 0x11, 0x11));
            ui.add_space(10.0);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
                let w = ui.available_width();
                ui.add(egui::TextEdit::multiline(&mut self.cm_edit_text).desired_rows(3).desired_width(w).font(ip(13.0)));
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    let ctrl_enter = ui.input(|i| i.modifiers.command && i.key_pressed(egui::Key::Enter));
                    if crate::glossary_panel::button28(ui, "Зберегти", true).clicked() || ctrl_enter {
                        done = Some(true);
                    }
                    if crate::glossary_panel::button28(ui, "Скасувати", false).clicked() {
                        done = Some(false);
                    }
                });
            });
        });
        done
    }

    fn comment_threads(&mut self, ui: &mut egui::Ui, f: usize, r: usize) {
        let threads = self.st.threads(f, r);
        if threads.is_empty() {
            empty_note(ui, "Брак коментарів");
            return;
        }
        enum Act {
            Reply(String),
            Resolve(String, bool),
            Delete(String),
            Send(String),
            Cancel,
            EditSave(String),
            EditCancel,
        }
        let mut act: Option<Act> = None;
        let (open, closed): (Vec<_>, Vec<_>) = threads.iter().partition(|t| !t.resolved);
        let fade_out = egui::ScrollArea::vertical().id_salt("cmtscroll").auto_shrink([false; 2]).show(ui, |ui| {
            ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
            let total = threads.len();
            let mut n = 0;
            let mut shown = |ui: &mut egui::Ui, t: &transly_core::comments::Thread, this: &mut Self, act: &mut Option<Act>, dim: bool| {
                n += 1;
                let last = n == total;
                let fr = egui::Frame::new().inner_margin(egui::Margin { left: 14, right: 14, top: 12, bottom: 12 }).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.spacing_mut().item_spacing = vec2(0.0, 10.0);
                    if dim {
                        ui.multiply_opacity(0.7);
                    }
                    let mut del: (Option<String>, Option<String>) = (None, None);
                    for (i, c) in std::iter::once(&t.root).chain(t.replies.iter()).enumerate() {
                        let cid = transly_core::workflow::comment_id(c);
                        if this.cm_editing.as_deref() == Some(cid.as_str()) {
                            match this.comment_edit_ui(ui, c, i > 0) {
                                Some(true) => *act = Some(Act::EditSave(cid)),
                                Some(false) => *act = Some(Act::EditCancel),
                                None => {}
                            }
                        } else {
                            this.comment_line(ui, c, i > 0, Some(&mut del));
                        }
                    }
                    if let Some(id) = del.1 {
                        if let Some(c) = std::iter::once(&t.root).chain(t.replies.iter()).find(|c| transly_core::workflow::comment_id(c) == id) {
                            this.cm_edit_text = c.text.clone();
                        }
                        this.cm_editing = Some(id);
                        this.del_confirm = None;
                    }
                    if let Some(id) = del.0 {
                        if this.del_confirm.as_deref() == Some(id.as_str()) {
                            *act = Some(Act::Delete(id));
                        } else {
                            this.del_confirm = Some(id);
                        }
                    }
                    // нижній рядок: «Відповісти» і «✓ Розв'язати» (таблетки), у закритої — позначка й «Відкрити знову»
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing = vec2(8.0, 0.0);
                        ui.add_space(38.0);
                        let pill = |ui: &mut egui::Ui, label: &str, color: Color32| -> egui::Response {
                            let g = ui.painter().layout_no_wrap(label.to_string(), ip(12.5), color);
                            let (rect, resp) = ui.allocate_exact_size(vec2(g.size().x + 16.0, 22.0), Sense::click());
                            ui.painter().rect_stroke(rect, CornerRadius::same(11), Stroke::new(1.0_f32, if resp.hovered() { accent() } else { LINE }), StrokeKind::Inside);
                            ui.painter().galley(pos2(rect.left() + 8.0, rect.center().y - g.size().y / 2.0), g, color);
                            resp
                        };
                        if t.resolved {
                            let by = t.by.as_ref().map(|b| b.who.clone()).unwrap_or_default();
                            ui.label(RichText::new(format!("розв’язано · {by}")).size(crate::theme::snap(12.5)).color(OK));
                            if pill(ui, "Відкрити знову", MUTE).clicked() {
                                *act = Some(Act::Resolve(t.id.clone(), false));
                            }
                        } else {
                            if this.reply_to.as_deref() != Some(t.id.as_str()) && pill(ui, "Відповісти", MUTE).clicked() {
                                *act = Some(Act::Reply(t.id.clone()));
                            }
                            if pill(ui, "✓ Розв’язати", OK).on_hover_text("Закрити обговорення: воно сховається в «Розв’язані»").clicked() {
                                *act = Some(Act::Resolve(t.id.clone(), true));
                            }
                        }
                    });
                    if this.reply_to.as_deref() == Some(t.id.as_str()) {
                        ui.add(egui::TextEdit::multiline(&mut this.reply_text).hint_text(crate::theme::hint("Відповісти…")).desired_rows(2).desired_width(f32::INFINITY).font(ip(12.5)));
                        ui.horizontal(|ui| {
                            if ui.button("Надіслати").clicked() || ui.input(|i| i.modifiers.command && i.key_pressed(egui::Key::Enter)) {
                                *act = Some(Act::Send(t.id.clone()));
                            }
                            if ui.button("Скасувати").clicked() {
                                *act = Some(Act::Cancel);
                            }
                            ui.label(RichText::new("Ctrl+Enter").size(crate::theme::snap(12.5)).color(MUTE));
                        });
                    }
                });
                if !last {
                    ui.painter().hline(fr.response.rect.x_range(), fr.response.rect.bottom() - 0.5, Stroke::new(1.0_f32, LINE));
                }
            };
            for t in &open {
                shown(ui, t, self, &mut act, false);
            }
            if !closed.is_empty() {
                let (hr, hresp) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::click());
                let caret = if self.closed_open { "▾" } else { "▸" };
                ui.painter().text(pos2(hr.left() + 14.0, hr.center().y), Align2::LEFT_CENTER, format!("{caret} Розв’язані · {}", closed.len()), ip(12.5), if hresp.hovered() { TEXT } else { MUTE });
                if hresp.clicked() {
                    self.closed_open = !self.closed_open;
                }
                if self.closed_open {
                    for t in &closed {
                        shown(ui, t, self, &mut act, true);
                    }
                }
            }
        });
        scroll_fade(&fade_out, ui, BG);
        match act {
            Some(Act::Reply(id)) => {
                self.reply_to = Some(id);
                self.reply_text.clear();
            }
            Some(Act::Cancel) => self.reply_to = None,
            Some(Act::EditSave(id)) => {
                let text = self.cm_edit_text.trim().to_string();
                if !text.is_empty() {
                    self.st.edit_comment_text(f, r, &id, &text);
                }
                self.cm_editing = None;
            }
            Some(Act::EditCancel) => self.cm_editing = None,
            Some(Act::Send(id)) => {
                let text = self.reply_text.trim().to_string();
                if !text.is_empty() {
                    self.st.reply(f, r, &id, &text);
                }
                self.reply_to = None;
                self.reply_text.clear();
            }
            Some(Act::Resolve(id, on)) => self.st.resolve(f, r, &id, on),
            Some(Act::Delete(id)) => {
                self.st.remove_comment(f, r, &id);
                self.del_confirm = None;
            }
            None => {}
        }
    }

    /// Поле нового коментаря, прибите до низу картки: рамка зверху, текст 64, панель 49 з підказкою й кнопкою 36×36.
    fn comment_dock(&mut self, ui: &mut egui::Ui, dock: Rect, f: usize, r: usize) {
        ui.painter().hline(dock.x_range(), dock.top(), Stroke::new(1.0_f32, LINE));
        let ta = Rect::from_min_size(pos2(dock.left(), dock.top() + 1.0), vec2(dock.width(), (dock.height() - 1.0 - 49.0).max(0.0)));
        let bar = Rect::from_min_max(pos2(dock.left(), ta.bottom()), dock.max);
        ui.painter().rect_filled(bar, CornerRadius { nw: 0, ne: 0, sw: CARD_R - 1, se: CARD_R - 1 }, PANEL);
        ui.painter().hline(bar.x_range(), bar.top(), Stroke::new(1.0_f32, LINE));
        let mut tui = ui.new_child(egui::UiBuilder::new().max_rect(ta));
        tui.set_clip_rect(ta);
        let te = egui::ScrollArea::vertical().id_salt("cmin").max_height(ta.height()).show(&mut tui, |ui| {
            ui.add(egui::TextEdit::multiline(&mut self.comment).hint_text(crate::theme::hint("Написати про цей рядок…")).desired_rows(2).desired_width(ta.width()).font(ip(12.5)).frame(false).margin(vec2(14.0, 12.0)).min_size(vec2(ta.width(), ta.height())))
        });
        let focused = te.inner.has_focus();
        ui.painter().text(pos2(bar.left() + 14.0, bar.center().y + 0.5), Align2::LEFT_CENTER, "Ctrl+Enter", ip(12.5), MUTE);
        let sr = Rect::from_center_size(pos2(bar.right() - 26.0, bar.center().y + 0.5), vec2(36.0, 36.0));
        let sresp = ui.interact(sr, ui.id().with("cm-add"), Sense::click());
        let lit = self.lit(Pane::Right);
        let fill = if lit { if sresp.hovered() { accent_hover() } else { accent_solid() } } else if sresp.hovered() { over_color(PANEL, Color32::WHITE, 0.22) } else { over_color(PANEL, Color32::WHITE, 0.15) };
        ui.painter().rect_filled(sr, CornerRadius::same(8), fill);
        if !lit {
            ui.painter().rect_stroke(sr, CornerRadius::same(8), Stroke::new(1.0_f32, SEL_RING_GRAY), StrokeKind::Inside);
        }
        icons::paint(ui, Rect::from_center_size(sr.center(), vec2(17.0, 17.0)), "send", if lit { Color32::WHITE } else { TEXT });
        sresp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, "Коментувати"));
        let send = sresp.on_hover_text("Коментувати (Ctrl+Enter)").clicked() || (focused && ui.input(|i| i.modifiers.command && i.key_pressed(egui::Key::Enter)));
        if send && !self.comment.trim().is_empty() {
            let text = self.comment.trim().to_string();
            self.st.comment(f, r, &text);
            self.comment.clear();
        }
    }

    /// «Пов’язане»: збіги пам’яті, слова глосарія, примітки QA, однакові рядки, довідкові мови.
    fn related_body(&mut self, ui: &mut egui::Ui) {
        let (Some(f), Some(r)) = (self.st.file, self.st.row) else {
            empty_note(ui, "Оберіть рядок");
            return;
        };
        let fade_out = egui::ScrollArea::vertical().id_salt("relscroll").auto_shrink([false; 2]).show(ui, |ui| {
            egui::Frame::new().inner_margin(egui::Margin { left: 14, right: 14, top: 6, bottom: 12 }).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 8.0;
                let iss = if self.scene_mode || self.focus { Vec::new() } else { self.st.issues(f, r, &self.draft) };
                for (key, all) in qa_banners(ui, &iss) {
                    if all {
                        self.st.mute_issue_kind(&key);
                    } else {
                        self.st.ignore_issue(f, r, &key);
                    }
                }
                for m in self.st.tm_matches(f, r) {
                    // `.thc.mem`: сітка «стовпчик 12 + 1fr», проміжки 12/6, поля 7×10, рамка 1, радіус 8; крапка 9 кольору `#7d828b` по центру першого блока,
                    // підказка й кнопка вирівняні по тексту (відступ 24)
                    egui::Frame::new().fill(PANEL2).stroke(Stroke::new(1.0_f32, LINE)).corner_radius(CornerRadius::same(8)).inner_margin(egui::Margin::symmetric(10, 7)).show(ui, |ui| {
                        ui.set_width(ui.available_width() - 6.0); // у вебі `.thc{margin-right:6px}`
                        ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
                        // текст, позначка й підказка переносяться в ширину картки (`.thc-t{flex-wrap:wrap}`): довгий переклад не виходить за край
                        let avail = ui.available_width();
                        let wcol = (avail - 24.0).max(60.0);
                        let short = |s: &str, n: usize| -> String {
                            let flat = s.replace('\n', " ");
                            if flat.chars().count() > n { format!("{}…", flat.chars().take(n).collect::<String>()) } else { flat }
                        };
                        let gt = ui.painter().layout(short(&m.t, 140), mp(13.0), TEXT, wcol);
                        let gp = ui.painter().layout_no_wrap(format!("пам’ять {}%", m.score), mp(12.5), accent_text());
                        let pill_w = gp.size().x + 16.0;
                        let inline = gt.rows.len() == 1 && gt.size().x + 8.0 + pill_w <= wcol;
                        let gh = ui.painter().layout(format!("«{}» · {}", short(&m.s, 70), m.src.trim_end_matches(".json")), mp(11.0), MUTE, wcol);
                        let line_h = 22.0_f32;
                        let text_h = if inline { line_h.max(gt.size().y) } else { gt.size().y + 2.0 + line_h };
                        let (blk, _) = ui.allocate_exact_size(vec2(avail, text_h + 2.0 + gh.size().y), Sense::hover());
                        let tx = blk.left() + 24.0;
                        let t_top = if inline { blk.top() + (text_h - gt.size().y) / 2.0 } else { blk.top() };
                        let t_w = gt.size().x;
                        ui.painter().galley(pos2(tx, t_top), gt, TEXT);
                        let pill = if inline { Rect::from_min_size(pos2(tx + t_w + 8.0, blk.top() + (text_h - line_h) / 2.0), vec2(pill_w, line_h)) } else { Rect::from_min_size(pos2(tx, blk.top() + text_h - line_h), vec2(pill_w, line_h)) };
                        ui.painter().rect(pill, CornerRadius::same(crate::theme::R1), crate::theme::TAG_FILL, Stroke::new(1.0_f32, accent_ring()), StrokeKind::Inside);
                        ui.painter().galley(pos2(pill.left() + 8.0, pill.center().y - gp.size().y / 2.0), gp, accent_text());
                        ui.painter().galley(pos2(tx, blk.top() + text_h + 2.0), gh, MUTE);
                        ui.painter().circle_filled(pos2(blk.left() + 4.5, blk.center().y), 4.5, Color32::from_rgb(0x7d, 0x82, 0x8b));
                        ui.add_space(12.0);
                        ui.horizontal(|ui| {
                            ui.add_space(24.0);
                            if ui.add(egui::Button::new(RichText::new("Підставити").font(mp(11.0)).color(TEXT)).fill(Color32::TRANSPARENT).stroke(Stroke::new(1.0_f32, crate::theme::EDGE)).corner_radius(CornerRadius::same(8)).min_size(vec2(89.0, 28.0))).clicked() {
                                self.draft = m.t.clone();
                                self.draft_for = Some((f, r));
                                if self.cell_edit.is_none() {
                                    self.st.edit(f, r, &m.t);
                                }
                            }
                        });
                    });
                }
                self.strands_ui(ui, f, r);
                if !self.focus {
                    self.repeats_row(ui, f, r);
                }
            });
        });
        scroll_fade(&fade_out, ui, BG);
    }

    /// Порожній стан: гру ще не відкрито. Замість тексту про кнопку, якої на екрані нема, — справжні кнопки.
    fn welcome(&mut self, ui: &mut egui::Ui) {
        let area = ui.max_rect();
        let w = 460.0_f32.min(area.width() - 48.0);
        let n_recent = self.st.recent.len().min(5);
        let h = 190.0 + if n_recent > 0 { 46.0 + 34.0 * n_recent as f32 } else { 0.0 };
        let mut cui = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_center_size(area.center() - vec2(0.0, 20.0), vec2(w, h))));
        cui.vertical_centered(|ui| {
            ui.spacing_mut().item_spacing.y = 10.0;
            ui.label(RichText::new("Відкрийте гру").size(crate::theme::snap(16.0)).strong().color(TEXT));
            ui.label(RichText::new("Оберіть папку гри (для RPG Maker — папка «data»). Файли гри не змінюються безповоротно: копії оригіналів лежать поруч, їх можна повернути.").size(crate::theme::snap(13.0)).color(MUTE));
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                let total = 190.0 + 8.0 + 200.0;
                ui.add_space(((ui.available_width() - total) / 2.0).max(0.0));
                if crate::glossary_panel::button28(ui, "Відкрити гру…", true).clicked() {
                    self.open_dialog();
                }
                ui.add_space(8.0);
                if crate::glossary_panel::button28(ui, "Відкрити проєкт…", false).clicked() {
                    if let Some(p) = rfd::FileDialog::new().add_filter("Проєкт Transly", &["json"]).pick_file() {
                        self.message = self.st.open_project_file(&p).unwrap_or_else(|e| e);
                        self.draft_for = None;
                    }
                }
            });
            ui.label(RichText::new("Можна й перетягнути папку гри на це вікно. Ctrl+K — пошук, F1–F3 — режими").size(crate::theme::snap(11.0)).color(DIM));
            let recent: Vec<std::path::PathBuf> = self.st.recent.iter().take(5).cloned().collect();
            if !recent.is_empty() {
                ui.add_space(14.0);
                let (cap, _) = ui.allocate_exact_size(vec2(w, 14.0), Sense::hover());
                ui.painter().text(pos2(cap.left() + 12.0, cap.center().y), Align2::LEFT_CENTER, "НЕДАВНІ ІГРИ", ip(11.0), MUTE);
                let mut open: Option<std::path::PathBuf> = None;
                for p in &recent {
                    let (r, resp) = ui.allocate_exact_size(vec2(w, 34.0), Sense::click());
                    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, format!("Недавня гра: {}", crate::state::game_title(p))));
                    if resp.hovered() {
                        ui.painter().rect_filled(r, CornerRadius::same(R2), over_color(BG, Color32::WHITE, 0.06));
                    }
                    ui.painter().text(pos2(r.left() + 12.0, r.top() + 11.0), Align2::LEFT_CENTER, crate::state::game_title(p), ip(13.0), TEXT);
                    let g = ui.painter().layout_no_wrap(p.to_string_lossy().to_string(), ip(11.0), DIM);
                    let clip = ui.painter().clip_in(r.shrink2(vec2(12.0, 0.0)));
                    clip.galley(pos2(r.left() + 12.0, r.bottom() - 9.0 - g.size().y / 2.0), g, DIM);
                    if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                        open = Some(p.clone());
                    }
                }
                if let Some(p) = open {
                    self.open_dir(&p);
                }
            }
        });
    }

    /// Капсула «Повтори» (значок, число, ★ для головного, шеврон) у точці `at` (середина лівого краю) з меню дій; тепла, коли є що поширити.
    /// Повертає вибране в меню: (поширити, зміна головного, показати в таблиці).
    pub(crate) fn repeats_group(&mut self, ui: &mut egui::Ui, info: &state::CopiesInfo, at: egui::Pos2, tag: &str) -> (Option<bool>, Option<u8>, bool) {
        let (mut fill, mut act, mut show) = (None::<bool>, None::<u8>, false);
                    let n = info.others + 1;
                    let todo = info.fills + info.updates;
                    // зʼєднаний блок «★ │ ⧉ 6 ▾»: одна рамка, висота 32, як решта кнопок нижньої панелі
                    let cap_w = repeats_part_w(ui, n);
                    let sr = Rect::from_min_size(pos2(at.x, at.y - 16.0), vec2(STAR_W, 32.0));
                    let cr = Rect::from_min_size(pos2(sr.right(), at.y - 16.0), vec2(cap_w, 32.0));
                    if repeats_star(ui, sr, info.is_main, ui.id().with((tag, "rep-star"))) {
                        act = Some(if info.is_main { 1 } else { 0 });
                    }
                    let cresp = ui.interact(cr, ui.id().with((tag, "rep-chip")), Sense::click());
                    cresp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, "Повтори: меню"));
                    if cresp.hovered() {
                        ui.painter().rect_filled(cr.shrink(1.0), CornerRadius { nw: 0, sw: 0, ne: R2 - 1, se: R2 - 1 }, BTN_HOVER);
                    }
                    let tg = ui.painter().layout_no_wrap(n.to_string(), ipw(13.0, 600), TEXT);
                    icons::paint(ui, Rect::from_center_size(pos2(cr.left() + 10.0 + 7.0, cr.center().y), vec2(14.0, 14.0)), "copies", accent_text());
                    ui.painter().galley(pos2(cr.left() + 10.0 + 14.0 + 7.0, cr.center().y - tg.size().y / 2.0), tg.clone(), TEXT);
                    icons::paint_rot(ui, Rect::from_center_size(pos2(cr.right() - 10.0 - 4.0, cr.center().y), vec2(8.0, 8.0)), "chev", if cresp.hovered() { TEXT } else { MUTE }, std::f32::consts::PI);
                    ui.painter().rect_stroke(Rect::from_min_max(sr.left_top(), cr.right_bottom()), CornerRadius::same(R2), Stroke::new(1.0_f32, LINE), StrokeKind::Inside);
                    ui.painter().vline(sr.right(), sr.y_range(), Stroke::new(1.0_f32, LINE));
                    let cresp = cresp.on_hover_text("Повтори: рядки з таким самим оригіналом. Клік: дії");
                    pop_left_up(ui, &cresp, &format!("{tag}-rep-menu"), 300.0, |ui| {
                        ui.label(RichText::new(format!("Повтори · {} з цим оригіналом", transly_core::plural::plural(n as i64, ["рядок", "рядки", "рядків"]))).size(crate::theme::snap(12.5)).strong().color(TEXT));
                        let who = if info.is_main {
                            "★ Цей рядок головний: його переклад беруть за зразок".to_string()
                        } else if info.unlinked {
                            "Цей рядок окремий: повтори його не змінюють".to_string()
                        } else if let Some(m) = &info.main_ref {
                            format!("Головний: {m}")
                        } else {
                            "Головного ще не обрано: зразок — рядок, перекладений останнім".to_string()
                        };
                        ui.label(RichText::new(who).size(crate::theme::snap(12.5)).color(MUTE));
                        let mut st = Vec::new();
                        if info.fills > 0 {
                            st.push(format!("порожніх {}", info.fills));
                        }
                        if info.updates > 0 {
                            st.push(format!("старіших {}", info.updates));
                        }
                        if info.edited > 0 {
                            st.push(format!("змінених вручну {}", info.edited));
                        }
                        ui.label(RichText::new(if st.is_empty() { "Усі збігаються".to_string() } else { st.join(", ") }).size(crate::theme::snap(12.5)).color(MUTE));
                        menu_sep(ui);
                        if mi(ui, "Показати в таблиці", true).clicked() {
                            show = true;
                        }
                        if mi(ui, format!("Поширити на {todo}"), todo > 0).clicked() {
                            fill = Some(false);
                        }
                        if mi(ui, format!("Перезаписати й змінені ({})", info.edited), info.edited > 0).clicked() {
                            fill = Some(true);
                        }
                        menu_sep(ui);
                        if mi(ui, if info.unlinked { "Знову йти за повторами" } else { "Не йти за повторами" }, true).clicked() {
                            act = Some(if info.unlinked { 3 } else { 2 });
                        }
                    });
                
        if fill.is_some() || act.is_some() || show {
            ui.memory_mut(|m| m.close_popup());
        }
        (fill, act, show)
    }

    /// Рядок «Повтори» у «Пов’язаному» (режим таблиці): та сама капсула з меню, стан словами й кнопка «Поширити».
    fn repeats_row(&mut self, ui: &mut egui::Ui, f: usize, r: usize) {
        let Some(info) = self.st.copies_info(f, r) else { return };
        let todo = info.fills + info.updates;
        let (mut fill, mut act, mut show) = (None::<bool>, None::<u8>, false);
        egui::Frame::new().fill(BG).stroke(Stroke::new(1.0_f32, CARD_LINE)).corner_radius(CornerRadius::same(CARD_R)).inner_margin(egui::Margin::symmetric(12, 8)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let (rect, _) = ui.allocate_exact_size(vec2(STAR_W + repeats_part_w(ui, info.others + 1), 32.0), Sense::hover());
                let (a, b, c) = self.repeats_group(ui, &info, rect.left_center(), "rel");
                fill = a;
                act = act.or(b);
                show = c;
                let mut st = Vec::new();
                if info.fills > 0 {
                    st.push(format!("порожніх {}", info.fills));
                }
                if info.updates > 0 {
                    st.push(format!("старіших {}", info.updates));
                }
                if info.edited > 0 {
                    st.push(format!("змінених вручну {}", info.edited));
                }
                ui.label(RichText::new(if st.is_empty() { "усі збігаються".to_string() } else { st.join(", ") }).size(crate::theme::snap(12.5)).color(if todo > 0 { WARN } else { MUTE }));
                if todo > 0 && plain_button(ui, &format!("Поширити на {todo}")).on_hover_text("Скопіювати переклад цього рядка в порожні й старіші повтори (чернетки, можна скасувати)").clicked() {
                    fill = Some(false);
                }
            });
        });
        self.repeats_apply(f, r, fill, act, show);
    }

    /// Виконує вибране в капсулі «Повтори» (нижня панель поля перекладу): поширити, змінити головного, відкрити таблицю.
    pub(crate) fn repeats_apply(&mut self, f: usize, r: usize, fill: Option<bool>, act: Option<u8>, show: bool) {
        if let Some(with_edited) = fill {
            let n = self.st.apply_links(f, r, with_edited);
            self.message = format!("Скопійовано в повтори (чернетки): {n}");
        }
        if let Some(a) = act {
            self.st.link_action(f, r, a);
        }
        if show {
            let q = self.st.show_copies(f, r);
            self.focus = false;
            self.scene_mode = false;
            self.win_search[1] = false;
            self.message = format!("Таблиця: у пошуку «{q}»");
        }
    }

    /// Нитки рядка в «Пов’язаному»: картка на кожен запис глосарія, що є в оригіналі (слово, фраза, конструкція з пропуском),
    /// зі станом у перекладі; і картки назв, які гра визначає сама (предмети, персонажі…) з їхнім перекладом у базі даних.
    fn strands_ui(&mut self, ui: &mut egui::Ui, f: usize, r: usize) {
        use transly_core::strands::{StrandKind, StrandState};
        let strands = self.st.strands(f, r);
        let names = self.st.game_names_in(f, r);
        if strands.is_empty() && names.is_empty() && self.st.learned_threads(f, r, &self.st.target_of(f, r)).is_empty() {
            return;
        }
        let mut open: Option<(String, String)> = None;
        let mut add: Option<(String, String, Vec<String>)> = None;
        let mut no: Option<String> = None;
        let shown = if self.draft_for == Some((f, r)) { self.draft.clone() } else { self.st.target_of(f, r) };
        let learned = self.st.learned_threads(f, r, &shown);
        // як у старому: «таблетки» з кольоровою крапкою — слово → переклад; підказка каже, що це й який стан
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
            for (s, t) in &strands {
                let (state, _) = match s.state {
                    StrandState::Ok => ("є в перекладі", OK),
                    StrandState::Alt => ("передано варіантом", INFO),
                    StrandState::Missing => ("немає в перекладі", BAD),
                    StrandState::Pending => ("ще не перекладено", MUTE),
                };
                let kind = match s.kind {
                    StrandKind::Word => "слово",
                    StrandKind::Phrase => "фраза",
                    StrandKind::Construction => "конструкція",
                };
                let resp = thread_chip(ui, crate::term_color(s.ci), &t.en, &t.uk, false);
                resp.on_hover_text(format!("{kind} · {state}"));
            }
            for (g, tr) in &names {
                let resp = thread_chip(ui, MUTE, &g.name, if tr.is_empty() { "ще не перекладено" } else { tr }, tr.is_empty());
                if resp.on_hover_text(format!("Назва з гри · {} · клік: показати", g.file.trim_end_matches(".json"))).clicked() {
                    open = Some((g.file.clone(), g.key.clone()));
                }
            }
            // вивчені пари (автословник): світла крапка; клік — «→ У глосарій» чи «Не так»
            let mut seen = std::collections::HashSet::new();
            for l in learned.iter().filter(|l| seen.insert(l.key.clone())) {
                let resp = thread_chip(ui, accent_text(), &l.en, &l.uk, l.dst.is_none());
                resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, format!("Вивчено: {} → {}", l.en, l.uk)));
                let tip = format!("Вивчено з ваших перекладів: {} з {} рядків ({} %). Клік: додати в глосарій", l.rows, l.of, (l.share * 100.0).round() as i64);
                let resp = resp.on_hover_text(tip);
                pop(ui, &resp, &format!("lchip-{}", l.key), |ui| {
                    if mi(ui, "→ У глосарій", true).clicked() {
                        add = Some((l.en.clone(), l.uk.clone(), l.alts.clone()));
                    }
                    if mi(ui, "Не так (не показувати)", true).clicked() {
                        no = Some(l.key.clone());
                    }
                });
            }
        });
        if let Some((en, uk, alts)) = add {
            self.message = self.st.auto_add(&en, &uk, &alts);
        }
        if let Some(k) = no {
            self.st.dismiss("auto", &k);
        }
        if let Some((file, key)) = open {
            self.st.open_ref(&file, &key);
            self.draft_for = None;
            self.cell_edit = None;
        }
    }

    // ------------------------------------------------------------------ центр
    pub(crate) fn editor(&mut self, ctx: &egui::Context) {
        egui::CentralPanel::default().frame(card_lr(6, 0)).show(ctx, |ui| {
            ctx.data_mut(|d| d.insert_temp(egui::Id::new("pane-centre"), ui.max_rect()));
            ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
            if self.lex_open {
                self.lex_screen(ui);
                return;
            }
            let Some(f) = self.st.file else {
                if self.st.is_open() {
                    ui.centered_and_justified(|ui| ui.label(RichText::new("Виберіть файл зі списку ліворуч").color(MUTE)));
                } else {
                    self.welcome(ui);
                }
                return;
            };
            self.file_header(ui, f);
            if self.focus && !self.scene_mode {
                self.edit_center(ui, f);
                return;
            }
            if self.scene_mode {
                self.scene_center(ui, f);
                return;
            }
            self.grid(ui, f);
        });
    }

    /// Центр режиму «Сцена»: заголовок сцени з переходами, дії над сценою, картки реплік із полем перекладу.
    pub(crate) fn scene_center(&mut self, ui: &mut egui::Ui, f: usize) {
        let Some(r) = self.st.row else {
            ui.centered_and_justified(|ui| ui.label(RichText::new("Виберіть сцену ліворуч або рядок у таблиці").color(MUTE)));
            return;
        };
        let Some(v) = self.st.scene_view(f, r) else {
            // у файлі є сцени, а вибраний рядок поза ними (назва мапи тощо): переходимо до першої сцени, а не лишаємо порожній екран
            if let Some((_, first, _)) = self.st.scenes_list(f).first().cloned() {
                self.st.row = Some(first);
                ui.ctx().request_repaint();
                return;
            }
            ui.centered_and_justified(|ui| ui.label(RichText::new("Цей рядок не належить сцені (база даних чи текстовий формат)").color(MUTE)));
            return;
        };
        let file = self.st.file_names().get(f).cloned().unwrap_or_default().trim_end_matches(".json").to_string();
        let side = ((ui.available_width() - 716.0) / 2.0).max(22.0).floor() as i8;
        let n = v.lines.len();
        let done = v.lines.iter().filter(|x| x.status != RowStatus::Untranslated).count();
        let approved = v.lines.iter().filter(|x| x.status == RowStatus::Approved).count();
        // подвійний клік по смузі прокручування сцени ставить поточну репліку точно посередині
        let want_locate = self.locate == Some(5);
        let mut active_y: Option<(f32, f32)> = None;
        let fade_out = egui::ScrollArea::vertical().id_salt("scenescroll").auto_shrink([false; 2]).show(ui, |ui| {
            let origin = ui.min_rect().top();
            egui::Frame::new().inner_margin(egui::Margin { left: side, right: side, top: 16, bottom: 28 }).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                let (hd, _) = ui.allocate_exact_size(vec2(ui.available_width(), 44.0), Sense::hover());
                ui.painter().text(pos2(hd.left() + 38.0, hd.top() + 10.0), Align2::LEFT_CENTER, &v.title, ip(15.0), TEXT);
                ui.painter().text(pos2(hd.left() + 38.0, hd.top() + 31.0), Align2::LEFT_CENTER, format!("{file} · перекладено {done} із {n} · вичитано {approved}"), ip(12.5), MUTE);
                for (dx, ic, to, id) in [(hd.left() + 12.0, "left", v.prev, "sc-prev"), (hd.right() - 12.0, "right", v.next, "sc-next")] {
                    let br = Rect::from_center_size(pos2(dx, hd.center().y), vec2(24.0, 24.0));
                    let resp = ui.interact(br, ui.id().with(id), if to.is_some() { Sense::click() } else { Sense::hover() });
                    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, to.is_some(), if ic == "left" { "Попередня сцена" } else { "Наступна сцена" }));
                    if resp.hovered() && to.is_some() {
                        ui.painter().rect_filled(br, CornerRadius::same(8), GHOST_HOVER);
                    }
                    icons::paint(ui, Rect::from_center_size(br.center(), vec2(13.0, 13.0)), ic, if to.is_none() { DIM } else if resp.hovered() { TEXT } else { MUTE });
                    if let (true, Some(t)) = (resp.clicked(), to) {
                        self.st.row = Some(t);
                    }
                }
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    if plain_button(ui, "Надіслати сцену").clicked() {
                        let (mut ok, mut bad) = (0, 0);
                        for line in &v.lines {
                            let text = match &self.scene_draft {
                                Some((dr, t)) if *dr == line.row => t.clone(),
                                _ => line.target.clone(),
                            };
                            if text.is_empty() || line.status == RowStatus::Approved {
                                continue;
                            }
                            match self.st.submit(f, line.row, &text) {
                                Ok(()) => ok += 1,
                                Err(_) => bad += 1,
                            }
                        }
                        self.scene_draft = None;
                        self.message = format!("Сцену надіслано: {ok} реплік{}", if bad > 0 { format!(", {bad} не пройшли перевірку") } else { String::new() });
                    }
                    if plain_button(ui, "Вичитати сцену").clicked() {
                        let (mut ok, mut bad) = (0, 0);
                        for line in v.lines.iter().filter(|x| x.status == RowStatus::Sent) {
                            match self.st.approve_row(f, line.row) {
                                Ok(()) => ok += 1,
                                Err(_) => bad += 1,
                            }
                        }
                        self.message = format!("Сцену вичитано: {ok} реплік{}", if bad > 0 { format!(", {bad} не пройшли перевірку") } else { String::new() });
                    }
                    // довідкові мови: чип закріплює мову під оригіналом кожної репліки сцени (так само, як у Редагуванні)
                    let ref_langs: Vec<String> = self.st.reference_langs().into_iter().filter(|l| !self.st.reference_hidden(l)).collect();
                    if !ref_langs.is_empty() {
                        ui.add_space(10.0);
                        ui.label(RichText::new("Довідки").size(crate::theme::snap(12.0)).color(MUTE));
                        for code in &ref_langs {
                            let pinned = self.st.reference_pinned(code);
                            let g = ui.painter().layout_no_wrap(code.to_uppercase(), ipw(11.5, 600), if pinned { TEXT } else { MUTE });
                            let (chip, resp) = ui.allocate_exact_size(vec2(g.size().x + 16.0, 22.0), Sense::click());
                            resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, format!("Довідка {} у сцені: {}", code.to_uppercase(), if pinned { "сховати" } else { "показати" })));
                            let (fill, ring) = if pinned { (theme::over(PANEL, accent(), 0.18), accent_ring()) } else { (PANEL2, LINE) };
                            ui.painter().rect(chip, CornerRadius::same(11), if resp.hovered() { BTN_HOVER } else { fill }, Stroke::new(1.0_f32, ring), StrokeKind::Inside);
                            ui.painter().galley(pos2(chip.left() + 8.0, chip.center().y - g.size().y / 2.0), g, if pinned { TEXT } else { MUTE });
                            if resp.on_hover_text("Показати цю довідкову мову під оригіналом кожної репліки сцени").clicked() {
                                self.st.toggle_reference_pin(code);
                            }
                        }
                    }
                });
                ui.add_space(10.0);
                ui.painter().hline(ui.available_rect_before_wrap().x_range(), ui.cursor().top(), Stroke::new(1.0_f32, LINE));
                ui.add_space(12.0);
                let many = v.lines.len() > 1;
                let counts = branch_counts(&v.lines);
                let left = ui.available_rect_before_wrap().left();
                let mut prev: Vec<BranchStep> = Vec::new();
                for line in &v.lines {
                    let path = &line.path;
                    // де діалог розходиться (нові гілки), де гілки закінчились і діалог сходиться знову
                    let c = prev.iter().zip(path.iter()).take_while(|(a, b)| a.same(b)).count();
                    let switched = prev.len() > c && path.len() > c && prev[c].block == path[c].block;
                    for level in ((if switched { c + 1 } else { c })..prev.len()).rev() {
                        if !branches_hidden(ui, f, &prev, level, false) {
                            branch_merge(ui, left, level, &prev);
                        }
                    }
                    for level in c..path.len() {
                        if !branches_hidden(ui, f, path, level, line.current) {
                            branch_header(ui, f, left, level, path, &counts);
                        }
                    }
                    prev = path.clone();
                    // згорнута гілка ховає свої репліки (поточна репліка розгортає її)
                    if branches_hidden(ui, f, path, path.len(), line.current) {
                        continue;
                    }
                    let y0 = ui.cursor().top();
                    let depth = path.len();
                    let indent = if depth == 0 { 0.0 } else { 14.0 * depth as f32 + 6.0 };
                    let full = ui.available_rect_before_wrap();
                    let inner = Rect::from_min_max(pos2(full.left() + indent, full.top()), full.right_bottom());
                    let card = ui.scope_builder(egui::UiBuilder::new().max_rect(inner), |ui| self.scene_card(ui, f, line, many)).inner;
                    if line.current {
                        active_y = Some((card.top() - origin, card.bottom() - origin));
                    }
                    if line.current && want_locate {
                        scroll_to_grips(ui, card);
                    }
                    ui.add_space(10.0);
                    branch_rails(ui, left, y0, ui.cursor().top(), path, depth);
                }
            });
        });
        let bar_dbl = scroll_fade_at(&fade_out, ui, active_y);
        self.locate_list(ui, bar_dbl, None, 5, "Повернутися до поточної репліки");
    }

    /// Картка репліки: стан, мовець, вид, номер, надсилання; оригінал; поле перекладу (зберігається при виході з поля).
    fn scene_card(&mut self, ui: &mut egui::Ui, f: usize, line: &state::SceneLine, many: bool) -> Rect {
        // кільце показує, яка з кількох реплік поточна; єдина репліка не «світиться» без потреби
        let cur = line.current;
        let frame = egui::Frame::new().fill(if cur { PANEL2 } else { BG }).stroke(Stroke::new(1.0_f32, if cur && many { accent_ring() } else { LINE })).corner_radius(CornerRadius::same(crate::theme::R3)).inner_margin(egui::Margin::same(12));
        let out = frame.show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 8.0;
            let (hd, _) = ui.allocate_exact_size(vec2(ui.available_width(), 24.0), Sense::hover());
            // позначка QA (червоний трикутник чи жовте коло) замість крапки стану, як у списку
            let qa_mark = self.st.file_bad_rows(f).get(&line.row).copied();
            paint_state(ui, pos2(hd.left() + 6.0, hd.center().y), line.status, qa_mark);
            let mut x = hd.left() + 20.0;
            if !line.speaker.is_empty() {
                let g = ui.painter().layout_no_wrap(line.speaker.clone(), ip(12.5), accent_text());
                let w = g.size().x;
                ui.painter().galley(pos2(x, hd.center().y - g.size().y / 2.0), g, accent_text());
                x += w + 8.0;
            }
            let kind = self.st.kind_label(f, line.row);
            let g = ui.painter().layout_no_wrap(format!("{kind}  {}", line.row + 1), ip(11.0), MUTE);
            ui.painter().galley(pos2(x, hd.center().y - g.size().y / 2.0), g, MUTE);
            // повтори: скільки в файлі рядків із таким самим оригіналом (як «×N» у списку й таблиці)
            if let Some(g) = self.st.group_info(f, line.row).filter(|g| g.n > 1) {
                let tg = ui.painter().layout_no_wrap(format!("×{}", g.n), ipw(11.0, 600), accent_text());
                let gp = pos2(hd.right() - 34.0 - tg.size().x, hd.center().y - tg.size().y / 2.0);
                let gr = Rect::from_min_size(gp, tg.size()).expand(3.0);
                ui.painter().galley(gp, tg, accent_text());
                ui.interact(gr, ui.id().with(("scene-copies", line.row)), Sense::hover()).on_hover_text(format!("Повтори: ще {} рядків із таким самим оригіналом", g.n - 1));
            }
            let sr = Rect::from_center_size(pos2(hd.right() - 14.0, hd.center().y), vec2(26.0, 24.0));
            let sresp = ui.interact(sr, ui.id().with(("scene-send", line.row)), Sense::click());
            sresp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, format!("Надіслати репліку {}", line.row + 1)));
            if sresp.hovered() {
                ui.painter().rect_filled(sr, CornerRadius::same(8), GHOST_HOVER);
            }
            icons::paint(ui, Rect::from_center_size(sr.center(), vec2(15.0, 15.0)), "send", if sresp.hovered() { TEXT } else { MUTE });
            let mut send = sresp.on_hover_text("Надіслати на вичитку").clicked();
            egui::Frame::new().fill(BG).stroke(Stroke::new(1.0_f32, LINE)).corner_radius(CornerRadius::same(8)).inner_margin(egui::Margin::symmetric(12, 10)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                let marks = self.st.source_marks(f, line.row);
                let src = line.source.clone();
                self.icon_label(ui, ui.id().with(("scene-src", line.row)), &src, &marks, (14.0, None), true);
            });
            // довідки закріплених мов: тихий рядок під оригіналом
            for (lang, text) in self.st.references_of(f, line.row).into_iter().filter(|(l, _)| self.st.reference_pinned(l) && !self.st.reference_hidden(l)) {
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing = vec2(0.0, 2.0);
                    let (lr, _) = ui.allocate_exact_size(vec2(28.0, 18.0), Sense::hover());
                    ui.painter().text(pos2(lr.left() + 2.0, lr.center().y), Align2::LEFT_CENTER, lang.to_uppercase(), ipw(11.0, 500), DIM);
                    ui.add(egui::Label::new(RichText::new(text.replace('\n', " / ")).font(ip(13.0)).color(MUTE)).wrap());
                });
            }
            let mut buf = match &self.scene_draft {
                Some((dr, t)) if *dr == line.row => t.clone(),
                _ => line.target.clone(),
            };
            // піктограми замість кодів, поки поле не в фокусі й без вказівника (тоді видно код)
            let sc_id = ui.id().with(("scene-tr", line.row));
            let sc_raw = ui.ctx().memory(|m| m.data.get_temp::<bool>(sc_id)).unwrap_or(false);
            let nbsp14 = ui.fonts(|f| f.glyph_width(&ip(14.0), '\u{a0}'));
            let buf_snap = buf.clone();
            let sc_view = if sc_raw { crate::pictures::IconView::none(&buf_snap) } else { self.icon_view(ui.ctx(), &buf_snap, nbsp14) };
            // поле не активне: переклад «як у грі» (шрифт, кольори, піктограми); активне — звичайний текст із кодами
            let sc_game = if sc_raw { None } else { self.game_field_job_for(&ui.ctx().clone(), &buf_snap, 14.0, Some((f, line.row))) };
            let sc_game_w = self.game_text_width(14.0);
            let mut lay = |ui: &egui::Ui, text: &str, wrap: f32| {
                if let (Some((job, _)), true) = (&sc_game, text == buf_snap) {
                    let mut job = job.clone();
                    job.wrap.max_width = wrap.min(sc_game_w);
                    return ui.fonts(|f| f.layout_job(job));
                }
                let shown = if !sc_view.is_empty() && text == buf_snap { sc_view.text.clone() } else { text.to_owned() };
                // поле не активне: переклад курсивом і м'якшим кольором (як у списку); активне — звичайний текст
                let mut job = egui::text::LayoutJob::simple(shown, crate::theme::game_font(ui.ctx(), 14.0), TEXT, wrap);
                if !sc_raw && text == buf_snap {
                    job.sections.iter_mut().for_each(|sec| {
                        sec.format.italics = true;
                        sec.format.color = MUTE;
                    });
                }
                ui.fonts(|f| f.layout_job(job))
            };
            let teo = egui::TextEdit::multiline(&mut buf).hint_text(crate::theme::hint("Переклад")).desired_rows(2).desired_width(f32::INFINITY).font(ip(14.0)).layouter(&mut lay).margin(vec2(12.0, 10.0)).show(ui);
            if let Some((_, slots)) = &sc_game {
                crate::pictures::paint_icon_slots(ui.painter(), &teo.galley, teo.galley_pos, slots);
            } else if !sc_view.is_empty() {
                crate::pictures::paint_icon_slots(ui.painter(), &teo.galley, teo.galley_pos, &sc_view.slots);
            }
            let te = teo.response;
            te.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::TextEdit, true, format!("Переклад репліки {}", line.row + 1)));
            let sc_keep_raw = te.hovered() || te.has_focus();
            ui.ctx().memory_mut(|m| m.data.insert_temp(sc_id, sc_keep_raw));
            if te.changed() {
                self.scene_draft = Some((line.row, buf.clone()));
            }
            if te.gained_focus() {
                self.st.row = Some(line.row);
            }
            if te.has_focus() && ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::Enter)) {
                send = true;
            }
            if send {
                self.message = match self.st.submit(f, line.row, &buf) {
                    Ok(()) => "Надіслано".into(),
                    Err(e) => e,
                };
                self.scene_draft = None;
            } else if te.lost_focus() {
                if let Some((dr, t)) = self.scene_draft.take() {
                    if dr == line.row {
                        self.st.edit(f, dr, &t);
                    } else {
                        self.scene_draft = Some((dr, t));
                    }
                }
            }
        });
        if out.response.interact(Sense::click()).clicked() {
            self.st.row = Some(line.row);
        }
        // правий клік по картці репліки: те саме меню дій, що в списку й таблиці
        if ui.input(|i| i.pointer.button_clicked(egui::PointerButton::Secondary)) && ui.rect_contains_pointer(out.response.rect) && !self.any_dialog() {
            self.row_menu_term = None;
            self.row_menu = Some((ui.input(|i| i.pointer.latest_pos()).unwrap_or(out.response.rect.center()), f, vec![line.row]));
        }
        out.response.rect
    }

    /// Заголовок полотна: висота 34, як заголовки бічних карток («ФАЙЛИ ГРИ», «ПОВ'ЯЗАНЕ»): значок типу файлу, назва поточного файлу й кількість рядків. Вкладок немає
    /// (за рішенням власника: файли відкриваються лише зі списку ліворуч).
    pub(crate) fn file_header(&mut self, ui: &mut egui::Ui, f: usize) {
        let (hd, _) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::hover());
        ui.painter().rect_filled(hd, card_top(), PANEL);
        ui.painter().hline(hd.x_range(), hd.bottom() - 0.5, Stroke::new(1.0_f32, LINE));
        let names = self.st.file_names();
        let Some(tn) = names.get(f) else { return };
        let map = self.st.map_title(f);
        let stem = map.clone().unwrap_or_else(|| tn.trim_end_matches(".json").to_string());
        // у таблиці в заголовку є пошук рядків (те саме поле, що в картці «Рядки»): відкривається з ⋮ і накриває назву
        let table = !self.focus && !self.scene_mode;
        let q_empty = self.st.search.is_empty();
        // «/» відкриває пошук і фільтри (коли не набирають текст деінде)
        if table && !ui.ctx().wants_keyboard_input() && ui.input(|i| i.key_pressed(egui::Key::Slash)) {
            self.win_search[1] = true;
            self.win_focus = Some(1);
        }
        let searching = table && (self.win_search[1] || !q_empty);
        let right_edge = hd.right() - 8.0;
        // єдине поле пошуку й фільтрів (мітки в самому полі); відкрите накриває назву
        let mut title_limit = right_edge;
        if table {
            title_limit = self.table_field(ui, f, hd, right_edge - 6.0, searching);
            if searching {
                return;
            }
        }
        // шлях «файл › режим ▾ › рядок» замість назви секції (ідея 15 власника): режим — випадний список із F1–F3, третя частина залежить від режиму
        let clip = Rect::from_min_max(hd.min, pos2(title_limit.max(hd.left() + 40.0), hd.bottom()));
        let pc = ui.painter().clip_in(clip);
        let chip = Rect::from_min_size(pos2(hd.left() + 10.0, hd.center().y - 8.0), vec2(if map.is_some() { 28.0 } else { 20.0 }, 16.0));
        let (badge, bg, fg, bf) = if map.is_some() { ("MAP", Color32::from_rgb(0x23, 0x3a, 0x2e), Color32::from_rgb(0x7f, 0xd0, 0x8a), 9.0) } else { ("{}", Color32::from_rgb(0x3a, 0x33, 0x23), Color32::from_rgb(0xe5, 0xa0, 0x4b), 11.0) };
        pc.rect_filled(chip, CornerRadius::same(R1), bg);
        pc.text(chip.center(), Align2::CENTER_CENTER, badge, mp(bf), fg);
        let g = ui.painter().layout_no_wrap(stem, ipw(13.0, 500), TEXT);
        let mut x = chip.right() + 8.0;
        pc.galley(pos2(x, hd.center().y - g.size().y / 2.0), g.clone(), TEXT);
        x += g.size().x + 6.0;
        let sep = |pc: &egui::Painter, x: f32| pc.text(pos2(x, hd.center().y), Align2::LEFT_CENTER, "›", ip(13.0), DIM);
        sep(&pc, x);
        x += 14.0;
        // плашка режиму: значок, назва, стрілка
        let mode = if self.scene_mode { 2 } else { usize::from(self.focus) };
        let (mic, mname) = [("table", "Таблиця"), ("edit", "Редагування"), ("scene", "Сцена")][mode];
        let mg = ui.painter().layout_no_wrap(mname.to_string(), ipw(12.5, 500), Color32::WHITE);
        let pill = Rect::from_min_size(pos2(x, hd.center().y - 12.0), vec2(8.0 + 14.0 + 6.0 + mg.size().x + 6.0 + 10.0 + 8.0, 24.0));
        let presp = ui.interact(pill, ui.id().with("mode-pill"), Sense::click());
        presp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, "Вигляд: Таблиця, Редагування, Сцена"));
        if presp.hovered() {
            pc.rect_filled(pill, CornerRadius::same(crate::theme::R2), over_color(PANEL, Color32::WHITE, 0.10));
        }
        if pc.clip_rect().intersects(pill) {
            icons::paint(ui, Rect::from_center_size(pos2(pill.left() + 8.0 + 7.0, pill.center().y), vec2(14.0, 14.0)), mic, Color32::WHITE);
            pc.galley(pos2(pill.left() + 8.0 + 14.0 + 6.0, pill.center().y - mg.size().y / 2.0), mg.clone(), Color32::WHITE);
            icons::paint(ui, Rect::from_center_size(pos2(pill.right() - 8.0 - 5.0, pill.center().y), vec2(10.0, 10.0)), "caret", MUTE);
        }
        let can_pick = self.st.is_open();
        pop(ui, &presp, "mode-pop", |ui| {
            for (i, (ic, label)) in [("table", "Таблиця  (F1)"), ("edit", "Редагування  (F2)"), ("scene", "Сцена  (F3)")].into_iter().enumerate() {
                let _ = ic;
                if mi(ui, label, can_pick).clicked() {
                    self.focus = i == 1;
                    self.scene_mode = i == 2;
                    self.pane = Pane::Centre;
                    ui.memory_mut(|m| m.close_popup());
                }
            }
        });
        x = pill.right() + 6.0;
        sep(&pc, x);
        x += 14.0;
        let rows = self.st.row_count(f);
        let third = match mode {
            1 => match self.st.row {
                Some(r) => format!("рядок {} з {}", r + 1, fmt_n(rows)),
                None => format!("{} {}", fmt_n(rows), transly_core::plural::plural_form(rows as i64, ["рядок", "рядки", "рядків"])),
            },
            2 => {
                let list = self.st.scenes_list(f);
                let cur = self.st.row.and_then(|r| self.st.scene_view(f, r)).map(|v| v.title);
                match cur.and_then(|t| list.iter().position(|s| s.0 == t)) {
                    Some(i) => format!("сцена {} з {}", i + 1, list.len()),
                    None => format!("{} {}", list.len(), transly_core::plural::plural_form(list.len() as i64, ["сцена", "сцени", "сцен"])),
                }
            }
            _ => format!("{} {}", fmt_n(rows), transly_core::plural::plural_form(rows as i64, ["рядок", "рядки", "рядків"])),
        };
        let rg = ui.painter().layout_no_wrap(third, ip(12.5), MUTE);
        pc.galley(pos2(x, hd.center().y - rg.size().y / 2.0), rg, MUTE);
    }

    /// Єдине поле заголовка таблиці: пошук рядків і фільтри разом. Активні фільтри стоять у ньому мітками («мовець: Ліна ✕»), «+ фільтр» відкриває вибір
    /// (статус, мовець, довжина). Коли поле відкрито, воно накриває назву й займає все місце. `right` — правий край (ліворуч від ⋮); повертає лівий край поля.
    fn table_field(&mut self, ui: &mut egui::Ui, f: usize, hd: Rect, right: f32, open: bool) -> f32 {
        let top = hd.top() + 5.0;
        // «Прийняти підказки» — масова дія: живе в меню рядків (правий клік), в «Інструменти» й у Ctrl+K, а не окремою кнопкою в шапці
        let field_right = right;
        // мітки активних фільтрів: (назва, значення, колір, що скинути)
        let len_names = ["", "далеко від оригіналу", "довші за оригінал", "коротші за оригінал"];
        let mut tks: Vec<(&str, String, Color32, u8)> = Vec::new();
        if self.st.filter != Filter::All {
            tks.push(("статус", self.st.filter.label().to_lowercase(), accent_text(), 0));
        }
        if let Some(s) = &self.st.speaker_filter {
            tks.push(("мовець", s.clone(), VIOLET, 1));
        }
        if self.st.len_filter > 0 {
            tks.push(("довжина", len_names[self.st.len_filter as usize].to_string(), WARN, 2));
        }
        if let Some(t) = self.st.rows_filter.as_ref().map(|r| r.title.clone()) {
            tks.push(("рядки", t, INFO, 3));
        }
        if let Some(id) = self.st.group_filter.clone() {
            let name = self.st.groups_view().into_iter().find(|g| g.id == id).map_or(String::new(), |g| g.name);
            tks.push(("добірка", name, INFO, 4));
        }
        let focused_now = open;
        let x1 = field_right.max(hd.left() + 120.0);
        // ширина закритого поля росте разом із мітками, але не заходить на назву (їй лишається ≈230)
        let need: f32 = 27.0 + tks.iter().map(|(k, v, _, _)| {
            let shown = if v.chars().count() > 22 { 22 } else { v.chars().count() };
            ui.painter().layout_no_wrap(format!("{k} "), ip(12.5), TEXT).size().x + shown as f32 * 6.4 + 33.0
        }).sum::<f32>() + 90.0 + 70.0;
        // у вузькому вікні закрите поле стискає мітки в одну «N фільтрів» (✕ знімає всі); відкрите накриває назву, і мітки видно повністю
        if !open && tks.len() > 1 && need > x1 - (hd.left() + 300.0) {
            let n = tks.len();
            tks = vec![("", format!("{n} {}", transly_core::plural::plural_form(n as i64, ["фільтр", "фільтри", "фільтрів"])), accent_text(), 99)];
        }
        let x0 = if open { hd.left() + 8.0 } else { (x1 - need.max(360.0)).max(hd.left() + 300.0).min(x1 - 120.0) };
        let fin = Rect::from_min_max(pos2(x0, top), pos2(x1, hd.bottom() - 5.0));
        ui.painter().rect_filled(fin, CornerRadius::same(8), BG);
        ui.painter().rect_stroke(fin, CornerRadius::same(8), Stroke::new(1.0_f32, if focused_now { accent_ring() } else { LINE }), StrokeKind::Inside);
        icons::paint(ui, Rect::from_center_size(pos2(fin.left() + 15.0, fin.center().y), vec2(12.0, 12.0)), "search", MUTE);
        // фільтри — значок воронки праворуч від пошуку; число на ньому — скільки фільтрів увімкнено (підпису «+ фільтр» більше немає: поле й так «Пошук»)
        let add_r = Rect::from_min_size(pos2(fin.right() - 6.0 - 26.0, fin.top() + 1.0), vec2(26.0, fin.height() - 2.0));
        let add_resp = ui.interact(add_r, ui.id().with("tf-add"), Sense::click());
        add_resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, "Додати фільтр"));
        if add_resp.hovered() {
            ui.painter().rect_filled(add_r.shrink2(vec2(0.0, 1.0)), CornerRadius::same(crate::theme::R2), GHOST_HOVER);
        }
        icons::paint(ui, Rect::from_center_size(add_r.center(), vec2(14.0, 14.0)), "sliders", if tks.is_empty() { MUTE } else { accent_text() });
        if !tks.is_empty() {
            let bc = pos2(add_r.right() - 3.0, add_r.top() + 5.0);
            ui.painter().circle_filled(bc, 6.5, accent_solid());
            ui.painter().text(bc, Align2::CENTER_CENTER, tks.len().to_string(), ipw(11.0, 600), Color32::WHITE);
        }
        let add_resp = add_resp.on_hover_text("Фільтри: за статусом, мовцем чи довжиною");
        let mut clear: Option<u8> = None;
        let clip = Rect::from_min_max(fin.min, pos2(add_r.left() - 4.0, fin.max.y));
        let pt = ui.painter().clip_in(clip);
        let mut cx = fin.left() + 27.0;
        for (i, (key, val, col, which)) in tks.iter().enumerate() {
            let shown: String = if val.chars().count() > 22 { format!("{}…", val.chars().take(21).collect::<String>()) } else { val.clone() };
            let kg = ui.painter().layout_no_wrap(format!("{key} "), ip(12.5), *col);
            let vg = ui.painter().layout_no_wrap(shown, ip(12.5), TEXT);
            let w = 7.0 + kg.size().x + vg.size().x + 4.0 + 16.0 + 2.0;
            let r = Rect::from_min_size(pos2(cx, fin.center().y - 10.0), vec2(w, 20.0));
            pt.rect(r, CornerRadius::same(crate::theme::R2), theme::over(BG, *col, 0.16), Stroke::new(1.0_f32, theme::over(BG, *col, 0.45)), StrokeKind::Inside);
            pt.galley(pos2(r.left() + 7.0, r.center().y - kg.size().y / 2.0), kg.clone(), *col);
            pt.galley(pos2(r.left() + 7.0 + kg.size().x, r.center().y - vg.size().y / 2.0), vg, TEXT);
            let xr = Rect::from_center_size(pos2(r.right() - 10.0, r.center().y), vec2(16.0, 16.0));
            let xresp = ui.interact(xr, ui.id().with(("tf-x", i)), Sense::click());
            xresp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, format!("Зняти фільтр: {}", if key.is_empty() { "усі" } else { key })));
            if xresp.hovered() {
                pt.rect_filled(xr, CornerRadius::same(4), GHOST_HOVER);
            }
            icons::paint(ui, Rect::from_center_size(xr.center(), vec2(9.0, 9.0)), "close", if xresp.hovered() { TEXT } else { MUTE });
            if xresp.clicked() {
                clear = Some(*which);
            }
            cx += w + 4.0;
        }
        // текст пошуку: поле вводу, коли поле відкрито; інакше підказка, клік відкриває
        let text_rect = Rect::from_min_max(pos2(cx + 2.0, fin.top() + 2.0), pos2((add_r.left() - 4.0).max(cx + 40.0), fin.bottom() - 2.0));
        // підказка не обрізається посеред слова: повна, коли вміщається, інакше коротка «Пошук»
        let avail = add_r.left() - 8.0 - (cx + 2.0);
        let long_w = ui.painter().layout_no_wrap("Пошук у файлі".to_string(), ip(12.5), DIM).size().x;
        let hint_text = if tks.is_empty() && long_w <= avail { "Пошук у файлі" } else { "Пошук" };
        if open {
            let mut inner = ui.new_child(egui::UiBuilder::new().max_rect(text_rect));
            let hint = if tks.is_empty() { hint_text } else { "" };
            let resp = inner.add(egui::TextEdit::singleline(&mut self.st.search).hint_text(crate::theme::hint(hint)).frame(false).desired_width(text_rect.width()).font(ip(12.5)));
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::TextEdit, true, "Фільтри"));
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::TextEdit, true, "Пошук рядків таблиці"));
            let esc = resp.has_focus() && ui.input(|i| i.key_pressed(egui::Key::Escape));
            let just_opened = self.win_focus == Some(1);
            if just_opened {
                resp.request_focus();
                self.win_focus = None;
            }
            // порожнє поле без фокуса саме повертається до підказки
            let idle = !just_opened && !resp.has_focus() && self.st.search.is_empty();
            if click_outside(ui, fin) && resp.has_focus() {
                resp.surrender_focus();
            }
            if esc || idle {
                self.clear_win_search(1);
            }
            if !self.st.search.is_empty() {
                let xr = Rect::from_center_size(pos2(add_r.left() - 14.0, fin.center().y), vec2(18.0, 18.0));
                let xresp = ui.interact(xr, ui.id().with("tf-clear"), Sense::click());
                xresp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, "Очистити текст"));
                icons::paint(ui, Rect::from_center_size(xr.center(), vec2(10.0, 10.0)), "close", if xresp.hovered() { TEXT } else { MUTE });
                if xresp.on_hover_text("Очистити текст").clicked() {
                    self.st.search.clear();
                }
            }
        } else {
            let hint = ui.painter().layout_no_wrap(hint_text.to_string(), ip(12.5), DIM);
            let hr = Rect::from_min_max(pos2(cx, fin.top()), pos2(add_r.left() - 4.0, fin.bottom()));
            let resp = ui.interact(hr, ui.id().with("tf-open"), Sense::click());
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, "Фільтри"));
            pt.galley(pos2(cx + 2.0, fin.center().y - hint.size().y / 2.0), hint, DIM);
            if resp.clicked() {
                self.win_search[1] = true;
                self.win_focus = Some(1);
            }
        }
        match clear {
            Some(0) => self.st.filter = Filter::All,
            Some(1) => self.st.speaker_filter = None,
            Some(2) => self.st.len_filter = 0,
            Some(3) => self.st.rows_filter = None,
            Some(4) => self.st.group_filter = None,
            Some(99) => {
                self.st.filter = Filter::All;
                self.st.speaker_filter = None;
                self.st.len_filter = 0;
                self.st.rows_filter = None;
                self.st.group_filter = None;
            }
            _ => {}
        }
        // вибір фільтра
        let counts = self.st.filter_counts(f);
        let any_filter = self.st.filter != Filter::All || self.st.speaker_filter.is_some() || self.st.len_filter != 0 || self.st.rows_filter.is_some() || self.st.group_filter.is_some();
        let mut reset_all = false;
        pop(ui, &add_resp, "tf-pop", |ui| {
            ui.label(RichText::new("Статус").color(MUTE).size(crate::theme::snap(11.0)));
            for (i, flt) in Filter::ALL.iter().enumerate() {
                if ui.selectable_label(self.st.filter == *flt, format!("{}  {}", flt.label(), counts[i])).clicked() {
                    self.st.filter = *flt;
                }
            }
            ui.separator();
            ui.label(RichText::new("Мовець").color(MUTE).size(crate::theme::snap(11.0)));
            let speakers = self.st.file_speakers(f);
            if ui.selectable_label(self.st.speaker_filter.is_none(), "Усі мовці").clicked() {
                self.st.speaker_filter = None;
            }
            if speakers.is_empty() {
                ui.label(RichText::new("У цьому файлі мовців нема").color(MUTE));
            }
            for (name, n) in speakers.iter().take(40) {
                if ui.selectable_label(self.st.speaker_filter.as_deref() == Some(name.as_str()), format!("{name}  {n}")).clicked() {
                    self.st.speaker_filter = Some(name.clone());
                }
            }
            ui.separator();
            ui.label(RichText::new("Довжина відносно оригіналу").color(MUTE).size(crate::theme::snap(11.0)));
            for (i, l) in ["Усі довжини", "Далеко від оригіналу", "Довші за оригінал", "Коротші за оригінал"].iter().enumerate() {
                if ui.selectable_label(self.st.len_filter as usize == i, *l).clicked() {
                    self.st.len_filter = i as u8;
                }
            }
            menu_sep(ui);
            if mi(ui, "Скинути всі фільтри", any_filter).clicked() {
                reset_all = true;
            }
        });
        if reset_all {
            self.st.filter = Filter::All;
            self.st.speaker_filter = None;
            self.st.len_filter = 0;
            self.st.rows_filter = None;
            self.st.group_filter = None;
            ui.memory_mut(|m| m.close_popup());
        }
        fin.left() - 8.0
    }

    /// Ширина колонки «Мовець»: найдовше ім'я з файлу (100…220), щоб імена на кшталт «BREMEN LIEUTENANT» не обрізались; рахується раз на файл.
    fn who_width(&mut self, ui: &egui::Ui, f: usize) -> f32 {
        let n = self.st.row_count(f);
        if self.who_w_cache.0 == f && self.who_w_cache.1 == n {
            return self.who_w_cache.2;
        }
        let names: std::collections::HashSet<String> = (0..n).map(|r| self.st.speaker_of_row(f, r)).filter(|s| !s.is_empty()).collect();
        let widest = names.iter().take(500).map(|s| ui.painter().layout_no_wrap(s.clone(), ip(12.5), VIOLET).size().x).fold(0.0_f32, f32::max);
        let w = (widest + 18.0).clamp(100.0, 220.0);
        self.who_w_cache = (f, n, w);
        w
    }

    /// Таблиця: шапка 26, рядки 34 із зеброю, колонки №, стан, ключ, [мовець], оригінал, переклад, кількість знаків. Переклад правиться в клітинці.
    fn grid(&mut self, ui: &mut egui::Ui, f: usize) {
        egui::Frame::new().inner_margin(egui::Margin { left: 0, right: 0, top: 0, bottom: 6 }).show(ui, |ui| {
            let w = ui.available_width();
            let who = self.st.file_has_speakers(f);
            // таблиця зсунута до лівого краю полотна; 12 px звільнених полів (було по 6 з боків) — в останню колонку «К-сть зн.»: ширини клітинок з інтерактивною частиною не змінились
            let pics_col = self.st.file_has_pics(f);
            // ключі й кількість знаків за замовчуванням сховано (Вигляд → «Показувати ключі» / «Показувати кількість знаків»): текст оригіналу й перекладу отримує всю ширину
            let (num_w, st_w, key_w, who_w, len_w) = (34.0_f32, 22.0_f32, if self.show_keys { 112.0_f32 } else { 0.0 }, if who { self.who_width(ui, f) } else { 0.0 }, if self.show_counts { 74.0_f32 + 12.0 } else { 0.0 });
            let flex = w - num_w - st_w - key_w - who_w - len_w;
            let (src_w, tr_w) = (flex * 0.474, flex * 0.526);
            let xs = {
                let mut v = [0.0_f32; 7];
                let ws = [num_w, st_w, key_w, who_w, src_w, tr_w, len_w];
                let mut acc = 0.0;
                for (i, wd) in ws.iter().enumerate() {
                    v[i] = acc;
                    acc += wd;
                }
                v
            };
            let (hdr, _) = ui.allocate_exact_size(vec2(w, 26.0), Sense::hover());
            ui.painter().rect_filled(hdr, CornerRadius::ZERO, PANEL);
            let (sl, tl) = self.st.project.as_ref().map_or(("EN".to_string(), "UK".to_string()), |p| (p.source_lang.to_uppercase(), p.target_lang.to_uppercase()));
            for (i, title) in [(2usize, "Ключ".to_string()), (3, if who { "Мовець".into() } else { String::new() }), (4, format!("Оригінал · {sl}")), (5, format!("Переклад · {tl}")), (6, "К-сть зн.".to_string())] {
                if !title.is_empty() && !(i == 2 && key_w == 0.0) && !(i == 6 && len_w == 0.0) {
                    ui.painter().text(pos2(hdr.left() + xs[i] + 8.0, hdr.center().y), Align2::LEFT_CENTER, title, ip(12.5), MUTE);
                }
            }
            let sep = Color32::from_rgb(0x33, 0x35, 0x3a);
            let sep_cols: Vec<usize> = [1usize, 2, 4, 5, 6].into_iter().filter(|k| match k { 2 => key_w > 0.0 || who_w > 0.0, 6 => len_w > 0.0, _ => true }).collect();
            for k in sep_cols.iter().copied() {
                ui.painter().vline(hdr.left() + xs[k], (hdr.top() + 6.0)..=(hdr.bottom() - 6.0), Stroke::new(1.0_f32, sep));
            }
            if self.checked.0 != f {
                self.checked = (f, Default::default());
                self.drag_sel = None;
                self.sel_last = None;
            }
            let total = self.st.visible_len(f);
            {
                let all_n = self.st.visible_all_len(f);
                let all_on = all_n > 0 && self.checked.1.len() >= all_n && self.st.visible_all(f).iter().all(|r| self.checked.1.contains(r));
                let c = pos2(hdr.left() + xs[0] + num_w / 2.0, hdr.center().y);
                let resp = ui.interact(Rect::from_center_size(c, vec2(22.0, 22.0)), ui.id().with("selall"), Sense::click());
                resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Checkbox, true, all_on, "Вибрати всі видимі рядки"));
                // варіант 3 власника: прапорців нема, «№» у шапці вибирає чи знімає всі видимі рядки (як Ctrl+A), у кожному рядку вибір — кліком по номеру
                if resp.hovered() {
                    ui.painter().rect_filled(Rect::from_center_size(c, vec2(26.0, 20.0)), CornerRadius::same(crate::theme::R2), GHOST_HOVER);
                }
                ui.painter().text(c, Align2::CENTER_CENTER, "№", ip(12.5), if all_on { accent_text() } else if resp.hovered() { TEXT } else { MUTE });
                resp.clone().on_hover_text(if all_on { "Зняти вибір з усіх рядків" } else { "Вибрати всі видимі рядки (Ctrl+A)" });
                if resp.clicked() {
                    if all_on {
                        self.checked.1.clear();
                    } else {
                        self.checked.1 = self.st.visible_all(f).into_iter().collect();
                    }
                }
            }
            if !self.checked.1.is_empty() {
                // як `.bulk-in`: накладка на шапку праворуч від номерів (місце таблиці не змінюється, тож протягування по номерах не «пливе»), висота 26,
                // м'який акцент, лінія знизу, текст кольору акценту; кнопки 24, проміжок 8, «✕» праворуч
                let bar = Rect::from_min_max(pos2(hdr.left() + num_w, hdr.top()), hdr.right_bottom());
                let bar_ui = ui.painter().clip_in(bar);
                bar_ui.rect_filled(bar, CornerRadius::ZERO, over_color(PANEL, accent(), 0.16));
                bar_ui.hline(bar.x_range(), bar.bottom() - 0.5, Stroke::new(1.0_f32, accent_ring()));
                let shown = self.checked.1.len();
                let n = bar_ui.layout_no_wrap(shown.to_string(), ipw(12.5, 600), accent_text());
                let t = bar_ui.layout_no_wrap(" вибрано".to_string(), ip(12.5), accent_text());
                let mut bx = bar.left() + 10.0;
                bar_ui.galley(pos2(bx, bar.center().y - n.size().y / 2.0), n.clone(), accent_text());
                bx += n.size().x;
                bar_ui.galley(pos2(bx, bar.center().y - t.size().y / 2.0), t.clone(), accent_text());
                bx += t.size().x + 8.0;
                let mut act: Option<u8> = None;
                for (i, label) in ["Надіслати", "Вичитати", "З пам’яті"].iter().enumerate() {
                    let g = ui.painter().layout_no_wrap(label.to_string(), ip(12.5), TEXT);
                    let r = Rect::from_min_size(pos2(bx, bar.center().y - 12.0), vec2(g.size().x + 20.0, 24.0));
                    let resp = ui.interact(r, ui.id().with(("bulk", i)), Sense::click());
                    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, format!("{label} вибрані")));
                    resp.clone().on_hover_text(["Надіслати вибрані переклади", "Вичитати вибрані переклади (рядки, що ще не надіслано, надсилаються й вичитуються разом)", "Підставити збіг із пам’яті перекладів (від 70%) у порожні вибрані рядки"][i]);
                    ui.painter().rect_filled(r, CornerRadius::same(8), if resp.hovered() { BTN_HOVER } else { BTN });
                    ui.painter().galley(pos2(r.left() + 10.0, r.center().y - g.size().y / 2.0), g.clone(), TEXT);
                    if resp.clicked() {
                        act = Some(i as u8);
                    }
                    bx += r.width() + 8.0;
                }
                let x = Rect::from_min_size(pos2(bar.right() - 10.0 - 24.0, bar.center().y - 12.0), vec2(24.0, 24.0));
                let xr = ui.interact(x, ui.id().with("bulk-clear"), Sense::click());
                xr.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, "Скасувати вибір"));
                if xr.hovered() {
                    ui.painter().rect_filled(x, CornerRadius::same(8), over_color(PANEL, Color32::WHITE, 0.07));
                }
                icons::paint(ui, Rect::from_center_size(x.center(), vec2(12.0, 12.0)), "close", accent_text());
                if xr.on_hover_text("Скасувати вибір").clicked() {
                    act = Some(3);
                }
                match act {
                    Some(0) | Some(1) => {
                        let rows = self.checked.1.clone();
                        self.message = self.st.bulk_rows(f, &rows, act == Some(1));
                        self.checked.1.clear();
                    }
                    Some(2) => {
                        let rows = self.checked.1.clone();
                        self.message = self.st.bulk_memory(f, &rows);
                        self.checked.1.clear();
                    }
                    Some(_) => self.checked.1.clear(),
                    None => {}
                }
            }
            let bad_rows = self.st.file_bad_rows(f);
            let editing = self.cell_edit;
            let mut commit: Option<bool> = None; // Some(true) — зберегти й далі, Some(false) — скасувати
            let mut begin: Option<usize> = None;
            let list_h = ui.available_height();
            // висоти рядків: текст переноситься, тож рядок росте. Висоту виміряно для рядків, що вже малювали (кеш за номером рядка файлу), решта — `ROW_H`;
            // накопичені висоти за видимими рядками дають зсув кожного з них і висоту всього вмісту
            let nrows = self.st.row_count(f);
            let hkey = (f, w.to_bits(), who);
            if self.grid_h_key != hkey || self.grid_h.len() != nrows {
                self.grid_h.clear();
                self.grid_h.resize(nrows, 0.0);
                self.grid_h_key = hkey;
            }
            let mut pre = std::mem::take(&mut self.grid_pre);
            pre.clear();
            pre.reserve(total + 1);
            let mut acc = 0.0_f32;
            pre.push(0.0);
            let heights = &self.grid_h;
            self.st.with_visible(f, |rows| {
                for r in rows {
                    acc += heights.get(*r).copied().filter(|h| *h > 0.0).unwrap_or(ROW_H);
                    pre.push(acc);
                }
            });
            // рядок, вибраний не мишею (F8, пошук, сповіщення, стрілки, перехід між файлами), мусить бути видно: таблиця прокручується до нього
            if self.grid_seen != (f, self.st.row) {
                self.grid_seen = (f, self.st.row);
                if let (None, Some(p)) = (&self.drag_sel, self.st.row.and_then(|r| self.st.visible_pos(f, r))) {
                    let off = egui::scroll_area::State::load(ui.ctx(), ui.id().with(egui::Id::new(("gridscroll", f)))).map_or(0.0, |s| s.offset.y);
                    self.grid_scroll = scroll_to_span(pre[p], pre[p + 1], off, list_h).or(self.grid_scroll);
                }
            }
            let mut area = egui::ScrollArea::vertical().id_salt(("gridscroll", f)).auto_shrink([false; 2]).max_height(list_h);
            if let Some(off) = self.grid_scroll.take() {
                area = area.vertical_scroll_offset(off.max(0.0));
            }
            let mut remeasured = false;
            let mut group_toggle: Option<usize> = None;
            let area_out = area.show_viewport(ui, |ui, vp| {
                ui.spacing_mut().item_spacing.y = 0.0;
                let origin = ui.cursor().min;
                ui.set_min_height(pre[total]);
                let font = ip(12.5);
                let lh = ui.fonts(|fo| fo.row_height(&font));
                let first = row_at_y(&pre, vp.min.y);
                self.page_rows = row_at_y(&pre, vp.max.y).saturating_sub(first).max(3);
                let mut y = pre[first.min(total)];
                for i in first..total {
                    if y >= vp.max.y {
                        break;
                    }
                    let Some(r) = self.st.visible_at(f, i) else { continue };
                    let sel = self.st.row == Some(r);
                    let (src, tgt, st) = self.st.row_view(f, r);
                    let ghost = if tgt.is_empty() && editing != Some((f, r)) { self.st.ghost_of(f, r) } else { None };
                    // тексти клітинок переносяться за шириною колонки (8 px полів з боків); висота рядка — за найвищим із них
                    let nbsp_w = ui.fonts(|fo| fo.glyph_width(&font, '\u{a0}'));
                    let (src_flat, src_icons) = self.with_icon_slots(ui.ctx(), &src.replace('\n', " "), nbsp_w);
                    // група однакових рядків: позначка «×N» у правому верхньому куті клітинки оригіналу, текст її обходить
                    let chip_pad = if self.st.group_info(f, r).is_some_and(|g| g.head == r) { 62.0 } else { 0.0 };
                    // невибрані рядки показують не більше трьох рядків тексту з «…»; вибраний розгортається цілком
                    let is_edit = editing == Some((f, r));
                    let max_rows = if sel || is_edit { usize::MAX } else { 3 };
                    let gsrc = ui.fonts(|fo| fo.layout_job(clamp_lines(src_flat.clone(), font.clone(), SRC_TEXT, src_w - 16.0 - chip_pad, max_rows, false)));
                    let mut tgt_icons: Vec<(usize, egui::TextureHandle)> = Vec::new();
                    let (gtgt, edit_h) = if is_edit {
                        let gd = ui.fonts(|fo| fo.layout(self.draft.clone(), font.clone(), TEXT, tr_w - 16.0));
                        let eh = gd.size().y + 12.0;
                        (None, Some(eh))
                    } else if let Some(g) = &ghost {
                        let mut job = egui::text::LayoutJob::default();
                        job.append(&g.text.replace('\n', " "), 0.0, egui::TextFormat { font_id: font.clone(), color: GHOST_INK, italics: true, ..Default::default() });
                        // у правому верхньому куті клітинки стоїть позначка довіри («98%»): текст підказки її обходить
                        job.wrap.max_width = (tr_w - 16.0 - 54.0).max(40.0);
                        job.wrap.max_rows = max_rows;
                        job.wrap.overflow_character = Some('…');
                        (Some(ui.fonts(|fo| fo.layout_job(job))), None)
                    } else {
                        // порожній переклад — порожня клітинка (без «—»), як і в списку
                        let (t, c) = if tgt.is_empty() {
                            (String::new(), DIM)
                        } else {
                            // вибраний рядок показує переклад так, як його розіб'є перенос для гри (з дефісом); решта лишаються стислими, одним потоком
                            let flat = if sel { self.st.wrap_view_text(f, r, &tgt) } else { None }.unwrap_or_else(|| tgt.replace('\n', " "));
                            let (t, icons) = self.with_icon_slots(ui.ctx(), &flat, nbsp_w);
                            tgt_icons = icons;
                            (t, MUTE)
                        };
                        // переклад — курсивом і м'якшим кольором, ніж оригінал (як у списку)
                        (Some(ui.fonts(|fo| fo.layout_job(clamp_lines(t, font.clone(), c, tr_w - 16.0, max_rows, true)))), None)
                    };
                    let content = gsrc.size().y.max(gtgt.as_ref().map_or(0.0, |g| g.size().y));
                    let h = grid_row_height(lh, content, edit_h);
                    if (self.grid_h[r] - h).abs() > 0.01 {
                        self.grid_h[r] = h;
                        remeasured = true;
                    }
                    let rect = Rect::from_min_size(pos2(origin.x, origin.y + y), vec2(w, h));
                    y += h;
                    let resp = ui.interact(rect, ui.id().with(("grow", r)), Sense::click());
                    // правий клік: меню дій над виділеними рядками (чи над цим одним, якщо він не виділений)
                    if ui.input(|i| i.pointer.button_clicked(egui::PointerButton::Secondary)) && ui.rect_contains_pointer(rect) && !self.any_dialog() {
                        let rows: Vec<usize> = if self.checked.1.contains(&r) && self.checked.0 == f { self.checked.1.iter().copied().collect() } else { vec![r] };
                        let p = ui.input(|i| i.pointer.latest_pos()).unwrap_or(rect.center());
                        // слово під вказівником в оригіналі чи перекладі дає пункти про термін
                        self.row_menu_term = None;
                        if rows.len() == 1 {
                            let ty = rect.top() + 15.0 - lh / 2.0;
                            let word_in = |g: &egui::Galley, at: egui::Pos2| {
                                let i = g.cursor_from_pos(p - at).ccursor.index;
                                crate::terms_ui::word_around(g.text(), i).map(|(a, b)| g.text().chars().skip(a).take(b - a).collect::<String>())
                            };
                            let (sx, tx) = (rect.left() + xs[4], rect.left() + xs[5]);
                            if src_icons.is_empty() && p.x >= sx && p.x < sx + src_w {
                                if let Some(w) = word_in(&gsrc, pos2(sx + 8.0, ty)) {
                                    self.row_menu_term = Some(self.st.pair_for_word(f, r, Some(&w), None));
                                }
                            } else if let (true, Some(g)) = (tgt_icons.is_empty() && !is_edit && ghost.is_none() && !tgt.is_empty() && p.x >= tx && p.x < tx + tr_w, gtgt.as_ref()) {
                                if let Some(w) = word_in(g, pos2(tx + 8.0, ty)) {
                                    self.row_menu_term = Some(self.st.pair_for_word(f, r, None, Some(&w)));
                                }
                            }
                        }
                        self.row_menu = Some((p, f, rows));
                    }
                    // рядок «під вказівником», навіть коли вказівник над клітинкою номера (вона окремий елемент поверх рядка)
                    let row_hot = resp.hovered() || (ui.rect_contains_pointer(rect) && !self.any_dialog());
                    resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, true, sel, match &ghost { Some(g) => format!("{src} — підказка: {}", g.text), None => format!("{src} — {tgt}") }));
                    let body = Rect::from_min_max(rect.min, pos2(rect.right(), rect.bottom() - 1.0));
                    if sel {
                        ui.painter().rect_filled(body, CornerRadius::ZERO, self.chosen(Pane::Centre).0);
                    } else if row_hot {
                        ui.painter().rect_filled(body, CornerRadius::ZERO, ROW_HOVER);
                    } else if self.rows_zebra && i % 2 == 0 {
                        ui.painter().rect_filled(body, CornerRadius::ZERO, ZEBRA);
                    }
                    // вибрані рядки: заливка кольору теми й смужка зліва
                    if self.checked.1.contains(&r) {
                        ui.painter().rect_filled(body, CornerRadius::ZERO, over_color(BG, accent(), 0.14));
                        ui.painter().rect_filled(Rect::from_min_size(body.left_top(), vec2(3.0, body.height())), CornerRadius::ZERO, accent());
                    }
                    ui.painter().hline(rect.x_range(), rect.bottom() - 1.0, Stroke::new(1.0_f32, LINE_SOFT));
                    for k in sep_cols.iter().copied() {
                        ui.painter().vline(rect.left() + xs[k], rect.top()..=(rect.bottom() - 1.0), Stroke::new(1.0_f32, LINE_SOFT));
                    }
                    let col = |k: usize, wd: f32| Rect::from_min_size(pos2(rect.left() + xs[k], rect.top()), vec2(wd, h - 1.0));
                    let mid = rect.top() + 15.0;
                    let text_top = mid - lh / 2.0;
                    // номер і стан
                    let ck_c = pos2(rect.left() + xs[0] + num_w / 2.0, rect.top() + 13.0);
                    let is_checked = self.checked.1.contains(&r);
                    // вся клітинка номера — і прапорець, і початок протягування (клацання без руху перемикає рядок)
                    let ck_resp = Some(ui.interact(col(0, num_w), ui.id().with(("rowck", r)), Sense::click()));
                    // у файлах із картинками світлина рядка сама є прапорцем (як аватар у поштових клієнтах): квадратна мініатюра в кольоровій рамці, при наведенні чи виборі в її куті стоїть
                    // квадратний прапорець, а клітинка ловить клацання й протягування так само, як клітинка з номером (рядок без картинки лишає номер)
                    let ctx2 = ui.ctx().clone();
                    let pic = if pics_col { self.pics_with_textures(&ctx2, f, r).into_iter().next() } else { None };
                    match (&ck_resp, &pic) {
                        (Some(cr), Some((p, t))) => {
                            cr.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Checkbox, true, is_checked, format!("Вибрати рядок {}", r + 1)));
                            // велике прев'ю при наведенні (замість окремої вкладки «Картинки»)
                            if cr.hovered() && self.drag_sel.is_none() {
                                let all = self.pics_with_textures(&ctx2, f, r);
                                cr.clone().on_hover_ui(|ui| App::thumb_tooltip(ui, &all));
                            }
                            let tr = Rect::from_center_size(pos2(rect.left() + xs[0] + num_w / 2.0, rect.top() + 17.5), vec2(26.0, 26.0));
                            pictures::paint_table_thumb(ui, tr, t, App::pic_kind_color(p));
                            pictures::paint_row_number(ui, tr, r + 1);
                            if is_checked || cr.hovered() {
                                ui.painter().rect_stroke(tr.expand(2.0), CornerRadius::same(crate::theme::R1 + 2), Stroke::new(2.0_f32, if is_checked { accent() } else { accent().gamma_multiply(0.5) }), StrokeKind::Outside);
                            }
                        }
                        (None, Some((p, t))) => {
                            let tr = Rect::from_center_size(pos2(rect.left() + xs[0] + num_w / 2.0, rect.top() + 17.5), vec2(26.0, 26.0));
                            pictures::paint_table_thumb(ui, tr, t, App::pic_kind_color(p));
                            pictures::paint_row_number(ui, tr, r + 1);
                        }
                        (Some(cr), None) => {
                            cr.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Checkbox, true, is_checked, format!("Вибрати рядок {}", r + 1)));
                            // номер, що є кнопкою вибору: при наведенні — плашка, вибраний — колір теми й жирніший
                            if cr.hovered() && !is_checked {
                                ui.painter().rect_filled(Rect::from_center_size(ck_c + vec2(0.0, 3.5), vec2(30.0, 22.0)), CornerRadius::same(crate::theme::R2), GHOST_HOVER);
                            }
                            let (font, color) = if is_checked { (ipw(12.5, 700), accent_text()) } else if cr.hovered() { (mp(12.5), TEXT) } else { (mp(12.5), DIM) };
                            ui.painter().text(ck_c + vec2(0.0, 3.5), Align2::CENTER_CENTER, format!("{}", r + 1), font, color);
                        }
                        (None, None) => {
                            ui.painter().text(ck_c, Align2::CENTER_CENTER, format!("{}", r + 1), mp(12.5), DIM);
                        }
                    }
                    let ck_clicked = ck_resp.as_ref().is_some_and(|c| c.clicked());
                    if ck_resp.as_ref().is_some_and(|c| c.hovered()) && self.drag_sel.is_none() {
                        let (pressed, mods, pos) = ui.input(|i| (i.pointer.primary_pressed(), i.modifiers, i.pointer.latest_pos()));
                        if pressed {
                            let keep = mods.ctrl || mods.command || mods.shift;
                            let anchor = if mods.shift { self.sel_last.unwrap_or(i) } else { i };
                            self.drag_sel = Some(DragSel { anchor, base: if keep { self.checked.1.clone() } else { Default::default() }, start_y: pos.map_or(0.0, |p| p.y), moved: false });
                        }
                    }
                    if ck_clicked {
                        if !self.checked.1.remove(&r) {
                            self.checked.1.insert(r);
                        }
                        self.sel_last = Some(i);
                    }
                    if ghost.is_some() {
                        // примара: порожній пунктирний круг замість суцільного
                        let c = pos2(rect.left() + xs[1] + 11.0, rect.top() + 17.0);
                        let ring: Vec<egui::Pos2> = (0..=24).map(|i| { let a = i as f32 / 24.0 * std::f32::consts::TAU; c + vec2(4.5 * a.cos(), 4.5 * a.sin()) }).collect();
                        ui.painter().extend(egui::Shape::dotted_line(&ring, accent_text(), 3.0, 0.7));
                    } else {
                        paint_state(ui, pos2(rect.left() + xs[1] + 11.0, rect.top() + 17.0), st, bad_rows.get(&r).copied());
                    }
                    // однакові рядки: у першого «×N ▾» (клік розгортає), а від позначки вниз через решту йде лінія кольору теми (на тому ж боці)
                    let gi = self.st.group_info(f, r);
                    if let Some(g) = gi.filter(|g| g.open && g.n > 1) {
                        let cx = rect.left() + xs[4] + src_w - 8.0 - group_chip_w(ui, &g) / 2.0;
                        if g.head != r {
                            group_link(ui, cx, rect, None, self.group_last(f, r, &g));
                        } else {
                            group_link(ui, cx, rect, Some(rect.top() + 17.0 + 11.0), false);
                        }
                    }
                    if key_w > 0.0 {
                        ui.painter().clip_in(col(2, key_w)).text(pos2(rect.left() + xs[2] + 8.0, rect.top() + 20.0), Align2::LEFT_CENTER, short_key(&self.st.key_of(f, r)), mp(12.5), MUTE);
                    }
                    if let Some(g) = gi.filter(|g| g.head == r) {
                        if group_mini(ui, ui.id().with(("grp-chip", r)), pos2(rect.left() + xs[4] + src_w - 8.0, rect.top() + 17.0), &g, "Повтори: рядки з таким самим оригіналом. Клік: розгорнути чи згорнути") {
                            group_toggle = Some(r);
                        }
                    }
                    if who {
                        let name = self.st.speaker_of_row(f, r);
                        // ім'я, що все одно не влізло (довше за 220), скорочується «…»; повне — в підказці
                        let shown = fit_font(ui, &name, who_w - 16.0, ip(12.5));
                        if shown != name {
                            ui.interact(col(3, who_w), ui.id().with(("who-tip", r)), Sense::hover()).on_hover_text(name.clone());
                        }
                        ui.painter().clip_in(col(3, who_w)).text(pos2(rect.left() + xs[3] + 8.0, mid), Align2::LEFT_CENTER, shown, ip(12.5), VIOLET);
                    }
                    {
                        let sp = ui.painter().clip_in(col(4, src_w));
                        let at = pos2(rect.left() + xs[4] + 8.0, text_top);
                        sp.galley(at, gsrc.clone(), SRC_TEXT);
                        crate::pictures::paint_icon_slots(&sp, &gsrc, at, &src_icons);
                    }
                    let tcell = col(5, tr_w);
                    if is_edit {
                        ui.painter().rect_filled(tcell, CornerRadius::ZERO, BG);
                        ui.painter().rect_stroke(tcell, CornerRadius::ZERO, Stroke::new(1.0_f32, accent()), StrokeKind::Inside);
                        let mut cui = ui.new_child(egui::UiBuilder::new().max_rect(tcell.shrink2(vec2(6.0, 2.0))));
                        // Enter і Tab зберігають і ведуть далі, Shift+Enter — перенесення рядка, Esc — скасувати
                        let (enter, tab, esc) = cui.input_mut(|i| (i.consume_key(egui::Modifiers::NONE, egui::Key::Enter), i.consume_key(egui::Modifiers::NONE, egui::Key::Tab), i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)));
                        let te = egui::TextEdit::multiline(&mut self.draft).desired_rows(1).desired_width(f32::INFINITY).frame(false).font(ip(12.5)).margin(vec2(2.0, 4.0));
                        let r2 = cui.add(te);
                        if self.cell_focus {
                            r2.request_focus();
                            self.cell_focus = false;
                        }
                        if enter || tab {
                            commit = Some(true);
                        } else if esc {
                            commit = Some(false);
                        }
                    } else {
                        if let Some(gg) = gtgt {
                            let ink = if ghost.is_some() { GHOST_INK } else if tgt.is_empty() { DIM } else { TEXT };
                            // складові, взяті з глосарія, підкреслені (стан зв'язку; не плутається зі станом перекладу — круглою крапкою)
                            let lex = if tgt.is_empty() { None } else { self.st.lex_segments(f, r) };
                            let origin = pos2(tcell.left() + 8.0, text_top);
                            let clipped = ui.painter().clip_in(tcell);
                            if let Some((segs, state)) = &lex {
                                crate::lexscreen::paint_lex_underlines(&clipped, &gg, origin, segs, *state);
                            }
                            clipped.galley(origin, gg.clone(), ink);
                            crate::pictures::paint_icon_slots(&clipped, &gg, origin, &tgt_icons);
                        }
                        if let Some(g) = &ghost {
                            // примара: пунктирна смуга зліва клітинки, звідки вона — у підказці
                            let ring = theme::over(BG, accent(), 0.75);
                            ui.painter().extend(egui::Shape::dashed_line(&[pos2(tcell.left() + 1.5, tcell.top() + 2.0), pos2(tcell.left() + 1.5, tcell.bottom() - 2.0)], Stroke::new(2.0_f32, ring), 4.0, 3.0));
                            // позначка довіри в кутку клітинки; джерело й підказка про Tab: у підказці при наведенні
                            trust_chip(ui, pos2(tcell.right() - 8.0, tcell.top() + 17.0), g.trust(), true);
                            let hint = format!("Підказка · {} · довіра {}% (Tab у полі, щоб прийняти)", g.source_label(&self.st.file_names()[f]), g.trust());
                            ui.interact(tcell, ui.id().with(("ghost-tip", r)), Sense::hover()).on_hover_text(hint);
                        }
                        if sel {
                            ui.painter().rect_stroke(tcell, CornerRadius::ZERO, Stroke::new(1.0_f32, accent()), StrokeKind::Inside);
                        }
                    }
                    // кількість знаків: переклад / оригінал, відхилення підсвічується
                    if len_w > 0.0 {
                        let ltxt = if tgt.is_empty() { String::new() } else { format!("{}/{}", tgt.chars().count(), src.chars().count()) };
                        let dev = if tgt.is_empty() { 0 } else { transly_core::qa::length_deviation(&src, &tgt).abs() };
                        ui.painter().text(pos2(rect.left() + xs[6] + len_w - 10.0, rect.top() + 14.0), Align2::RIGHT_CENTER, ltxt, mp(12.5), if dev > 40 { BAD } else if dev > 15 { WARN } else { MUTE });
                    }
                    // «⋯» у кінці складеного рядка (при наведенні): ручні винятки — заблокувати, від'єднати, перевизначити, повернути
                    if (row_hot || sel) && self.st.lex_row_composed(f, r) {
                        let c = pos2(if len_w > 0.0 { rect.left() + xs[6] + 16.0 } else { rect.right() - 16.0 }, rect.top() + 14.0);
                        let br = Rect::from_center_size(c, vec2(22.0, 22.0));
                        let mb = ui.interact(br, ui.id().with(("lexmenu", r)), Sense::click());
                        mb.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, format!("Винятки складеного рядка {}", r + 1)));
                        if mb.hovered() {
                            ui.painter().rect_filled(br, CornerRadius::same(crate::theme::R2), GHOST_HOVER);
                        }
                        for dx in [-4.5_f32, 0.0, 4.5] {
                            ui.painter().circle_filled(c + vec2(dx, 0.0), 1.4, if mb.hovered() { TEXT } else { MUTE });
                        }
                        let mb = mb.on_hover_text("Винятки: заблокувати, від’єднати, перевизначити");
                        pop(ui, &mb, &format!("lexpop{r}"), |ui| self.lex_row_menu(ui, f, r));
                    }
                    if resp.clicked() && !ck_clicked && editing.is_none_or(|e| e != (f, r)) {
                        self.st.row = Some(r);
                        self.cell_edit = None;
                    }
                    if resp.double_clicked() || (resp.clicked() && sel && tcell.contains(resp.interact_pointer_pos().unwrap_or_default())) {
                        begin = Some(r);
                    }
                }
            });
            let active = self.st.row.and_then(|r| self.st.visible_pos(f, r)).filter(|p| *p < total).map(|p| (pre[p], pre[p + 1]));
            let bar_dbl = scroll_grip(&area_out, ui, active);
            if let Some(h) = group_toggle {
                self.st.toggle_group(f, h);
            }
            if remeasured {
                ui.ctx().request_repaint();
            }
            // «до активного рядка»: подвійний клік по смузі прокручування таблиці
            if let Some(p) = self.st.row.and_then(|r| self.st.visible_pos(f, r)).filter(|p| *p < total) {
                if bar_dbl {
                    self.grid_scroll = Some(grip_aligned_offset((pre[p] + pre[p + 1]) / 2.0, area_out.inner_rect.height(), area_out.content_size.y));
                }
            }
            // (накопичені висоти потрібні ще протягуванню нижче)
            // протягування по номерах: рядки від опорного до того, що під вказівником, виділено (разом із тим, що було, коли тримали Ctrl чи Shift); біля краю таблиця листається сама
            if let Some(mut d) = self.drag_sel.take() {
                let (down, pos) = ui.input(|i| (i.pointer.primary_down(), i.pointer.latest_pos()));
                if let (true, Some(p)) = (down, pos) {
                    d.moved |= (p.y - d.start_y).abs() >= DRAG_MIN;
                    if d.moved && total > 0 {
                        let inner = area_out.inner_rect;
                        let at = row_at_y(&pre, p.y - inner.top() + area_out.state.offset.y).min(total - 1);
                        let mut rows = d.base.clone();
                        rows.extend((d.anchor.min(at)..=d.anchor.max(at)).filter_map(|k| self.st.visible_at(f, k)));
                        self.checked.1 = rows;
                        self.sel_last = Some(at);
                        if let Some(step) = drag_scroll_step(p.y, inner.top(), inner.bottom()) {
                            self.grid_scroll = Some(area_out.state.offset.y + step);
                        }
                    }
                    self.drag_sel = Some(d);
                    ui.ctx().request_repaint();
                }
            }
            self.grid_pre = pre;
            if let Some(r) = begin {
                self.st.row = Some(r);
                self.draft = self.st.target_of(f, r);
                self.draft_for = Some((f, r));
                self.dr_edit = false;
                self.cell_edit = Some((f, r));
                self.cell_focus = true;
            }
            match commit {
                Some(true) => {
                    if let Some((cf, cr)) = self.cell_edit {
                        // порожнє поле, а в рядка є примара: Tab/Enter приймає її
                        if self.draft.trim().is_empty() && self.st.ghost_of(cf, cr).is_some() {
                            self.st.accept_ghost(cf, cr);
                        } else {
                            self.st.edit(cf, cr, &self.draft.clone());
                        }
                        self.st.step_row(1);
                        if let Some(nr) = self.st.row {
                            self.draft = self.st.target_of(cf, nr);
                            self.draft_for = Some((cf, nr));
                            self.dr_edit = false;
                            self.cell_edit = Some((cf, nr));
                            self.cell_focus = true;
                        }
                    }
                }
                Some(false) => {
                    self.cell_edit = None;
                    self.draft_for = None;
                }
                None => {}
            }
        });
    }
    fn scenes_body(&mut self, ui: &mut egui::Ui, f: usize) {
        let all = self.st.scenes_list(f);
        if all.is_empty() {
            empty_note(ui, "У цьому файлі немає сцен");
            return;
        }
        let sq = self.win_q[1].trim().to_lowercase();
        let list: Vec<(String, usize, usize)> = all.iter().filter(|x| sq.is_empty() || x.0.to_lowercase().contains(&sq)).cloned().collect();
        if list.is_empty() {
            empty_note(ui, "Нічого не знайдено");
            return;
        }
        let cur = self.st.row.and_then(|r| self.st.scene_view(f, r)).map(|v| v.title);
        // підсумок над списком (`.fh`: поля 8, висота 33,8 з лінією): «2 сцени · ще 1 рядок поза сценами»
        let plural_of = |n: usize, forms: [&str; 3]| transly_core::plural::plural(n as i64, forms);
        let in_scenes: usize = all.iter().map(|x| x.2).sum();
        let loose = self.st.row_count(f).saturating_sub(in_scenes);
        let mut sum = plural_of(list.len(), ["сцена", "сцени", "сцен"]);
        if loose > 0 {
            sum.push_str(&format!(" · ще {} поза сценами", plural_of(loose, ["рядок", "рядки", "рядків"])));
        }
        let (hr, _) = ui.allocate_exact_size(vec2(ui.available_width(), 33.8), Sense::hover());
        ui.painter().text(pos2(hr.left() + 8.0, hr.top() + 8.0 + 8.4), Align2::LEFT_CENTER, sum, ip(12.5), MUTE);
        ui.painter().hline(hr.x_range(), hr.bottom() - 0.5, Stroke::new(1.0_f32, LINE));
        let mut active_seen: Option<bool> = None;
        let mut active_y: Option<(f32, f32)> = None;
        let want_locate = self.locate == Some(3);
        let fade_out = egui::ScrollArea::vertical().id_salt("scenelist").auto_shrink([false; 2]).show(ui, |ui| {
            let origin = ui.min_rect().top();
            ui.spacing_mut().item_spacing.y = 0.0;
            ui.add_space(6.0);
            for (title, first, n) in list {
                let probe = Rect::from_min_size(ui.cursor().min, vec2(ui.available_width(), 24.0));
                let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 24.0), sense_if_whole(ui, probe));
                if cur.as_deref() == Some(title.as_str()) {
                    active_seen = Some(ui.clip_rect().contains_rect(rect));
                    active_y = Some((rect.top() - origin, rect.bottom() - origin));
                    if want_locate {
                        scroll_to_grips(ui, rect);
                    }
                }
                if !whole_in(ui, rect) {
                    continue;
                }
                // поля 6 з боків, як у рядках дерева файлів
                let rect = rect.shrink2(vec2(6.0, 0.0));
                let inside = true;
                let on = cur.as_deref() == Some(title.as_str());
                resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, true, on, format!("Сцена {title}")));
                if on {
                    let (fill, ring) = self.chosen(Pane::Scenes);
                    ui.painter().rect_filled(rect, CornerRadius::same(8), fill);
                    ui.painter().rect_stroke(rect, CornerRadius::same(8), Stroke::new(1.0_f32, ring), StrokeKind::Inside);
                } else if resp.hovered() {
                    ui.painter().rect_filled(rect, CornerRadius::same(8), GHOST_HOVER);
                }
                if inside {
                    // значок ▶ (той самий, що в дереві файлів), назва, кількість рядків, частка й шкала (спільна з файлами)
                    list_badge(ui, rect.left() + 8.0, rect.center().y, None, over_color(BG, INFO, 0.18), INFO);
                    // частка перекладеного: лише для рядків, що видно
                    let mut sc = state::Counts::default();
                    if ui.is_rect_visible(rect) {
                        if let Some(v) = self.st.scene_view(f, first) {
                            sc.total = v.lines.len();
                            for x in &v.lines {
                                match x.status {
                                    RowStatus::Draft => sc.draft += 1,
                                    RowStatus::Sent => sc.sent += 1,
                                    RowStatus::Approved => sc.approved += 1,
                                    RowStatus::Untranslated => {}
                                }
                            }
                        }
                    }
                    let bar_left = list_progress(ui, rect, &sc, on);
                    let count_right = bar_left - 8.0;
                    ui.painter().text(pos2(count_right, rect.center().y), Align2::RIGHT_CENTER, n.to_string(), mp(12.5), MUTE);
                    let clip = Rect::from_min_max(pos2(rect.left() + 36.0, rect.top()), pos2(count_right - 28.0, rect.bottom()));
                    ui.painter().clip_in(clip).text(pos2(clip.left(), rect.center().y), Align2::LEFT_CENTER, &title, ip(12.5), TEXT);
                }
                if resp.clicked() {
                    self.st.row = Some(first);
                }
            }
        });
        let bar_dbl = scroll_fade_at(&fade_out, ui, active_y);
        self.locate_list(ui, bar_dbl, active_seen, 3, "Повернутися до активної сцени");
    }

    /// Смужка над списком «Рядки», коли вибрано кілька рядків: кількість, «Дії» (те саме меню, що й правою кнопкою) і «✕» (зняти вибір).
    fn list_bulk_bar(&mut self, ui: &mut egui::Ui, bar: Rect, f: usize) {
        ui.painter().rect_filled(bar, CornerRadius::ZERO, over_color(PANEL, accent(), 0.16));
        ui.painter().hline(bar.x_range(), bar.bottom() - 0.5, Stroke::new(1.0_f32, accent_ring()));
        let n = self.checked.1.len();
        let t = ui.painter().layout_no_wrap(format!("{n} вибрано"), ipw(12.5, 600), accent_text());
        ui.painter().galley(pos2(bar.left() + 12.0, bar.center().y - t.size().y / 2.0), t.clone(), accent_text());
        let g = ui.painter().layout_no_wrap("Дії".to_string(), ip(12.5), TEXT);
        let acts = Rect::from_min_size(pos2(bar.left() + 12.0 + t.size().x + 10.0, bar.center().y - 12.0), vec2(g.size().x + 20.0, 24.0));
        let ar = ui.interact(acts, ui.id().with("list-bulk-acts"), Sense::click());
        ar.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, "Дії з вибраними рядками"));
        ui.painter().rect_filled(acts, CornerRadius::same(8), if ar.hovered() { BTN_HOVER } else { BTN });
        ui.painter().galley(pos2(acts.left() + 10.0, acts.center().y - g.size().y / 2.0), g, TEXT);
        if ar.on_hover_text("Копіювати, надіслати, вичитати вибрані рядки (те саме меню відкриває права кнопка)").clicked() {
            self.row_menu_term = None;
            self.row_menu = Some((acts.left_bottom() + vec2(0.0, 4.0), f, self.checked.1.iter().copied().collect()));
        }
        let x = Rect::from_min_size(pos2(bar.right() - 10.0 - 24.0, bar.center().y - 12.0), vec2(24.0, 24.0));
        let xr = ui.interact(x, ui.id().with("list-bulk-clear"), Sense::click());
        xr.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, "Скасувати вибір рядків"));
        if xr.hovered() {
            ui.painter().rect_filled(x, CornerRadius::same(8), over_color(PANEL, Color32::WHITE, 0.07));
        }
        icons::paint(ui, Rect::from_center_size(x.center(), vec2(12.0, 12.0)), "close", accent_text());
        if xr.on_hover_text("Скасувати вибір").clicked() {
            self.checked.1.clear();
        }
    }

    /// Клік по картці рядка в списку «Рядки»: звичайний — відкриває рядок (і знімає вибір), Ctrl додає чи знімає рядок із вибору, Shift бере діапазон від попереднього
    /// вибраного (чи поточного) рядка; права кнопка відкриває меню дій над вибраними рядками (чи над цим одним).
    fn list_row_click(&mut self, ui: &egui::Ui, f: usize, r: usize, resp: &egui::Response) {
        if self.checked.0 != f {
            self.checked = (f, Default::default());
            self.sel_last = None;
        }
        let pos = self.st.visible_pos(f, r);
        if resp.secondary_clicked() && !self.any_dialog() {
            let rows: Vec<usize> = if self.checked.1.contains(&r) { self.checked.1.iter().copied().collect() } else { vec![r] };
            self.row_menu_term = None;
            self.row_menu = Some((ui.input(|i| i.pointer.latest_pos()).unwrap_or(resp.rect.center()), f, rows));
        }
        if !resp.clicked() {
            return;
        }
        let m = ui.input(|i| i.modifiers);
        if m.ctrl || m.command {
            if !self.checked.1.remove(&r) {
                self.checked.1.insert(r);
            }
            self.sel_last = pos;
        } else if m.shift {
            let anchor = self.sel_last.or_else(|| self.st.row.and_then(|c| self.st.visible_pos(f, c))).or(pos);
            if let (Some(a), Some(b)) = (anchor, pos) {
                self.checked.1 = (a.min(b)..=a.max(b)).filter_map(|k| self.st.visible_at(f, k)).collect();
                self.sel_last = Some(a);
            }
        } else {
            self.checked.1.clear();
            self.sel_last = pos;
            self.st.row = Some(r);
        }
    }

    /// Вибраний у списку рядок: заливка кольору теми й смужка зліва (як у таблиці).
    fn paint_list_checked(&self, ui: &egui::Ui, f: usize, r: usize, card: Rect) {
        if self.checked.0 == f && self.checked.1.contains(&r) {
            ui.painter().rect_filled(card, CornerRadius::same(8), over_color(BG, accent(), 0.16));
            ui.painter().rect_filled(Rect::from_min_size(card.left_top() + vec2(0.0, 5.0), vec2(3.0, card.height() - 10.0)), CornerRadius::same(2), accent());
        }
    }

    /// Повна картка рядка «Рядки»: крапка стану, номер, вид, ключ, оригінал, переклад, позначка групи.
    #[allow(clippy::too_many_arguments)]
    fn paint_row_card(&mut self, ui: &mut egui::Ui, f: usize, r: usize, rect: Rect, card: Rect, resp: &egui::Response, gi: Option<state::SameGroup>, bad_rows: &std::collections::HashMap<usize, bool>, group_toggle: &mut Option<usize>) {
        let sel = self.st.row == Some(r);
        let (src, tgt, st) = self.st.row_view(f, r);
        resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, true, sel, format!("{src} — {tgt}")));
        // ліва колонка: номер, під ним «×N» (повтори); крапка стану — праворуч угорі
        let nr = card.right() - 9.0; // правий край номера: стільки ж від краю, скільки крапка зліва
        let nw = ui.painter().layout_no_wrap("9".repeat(self.st.row_count(f).max(1).to_string().len()), ip(11.5), MUTE).size().x.max(26.0);
        self.paint_group_band(ui, f, r, rect, card, gi);
        if sel {
            let (fill, ring) = self.chosen(Pane::Rows);
            ui.painter().rect_filled(card, CornerRadius::same(8), fill);
            ui.painter().rect_stroke(card, CornerRadius::same(8), Stroke::new(1.0_f32, ring), StrokeKind::Inside);
        } else if resp.hovered() {
            ui.painter().rect_filled(card, CornerRadius::same(8), ROW_HOVER);
        }
        self.paint_list_checked(ui, f, r, card);
        let tx = card.left() + 30.0;
        let top = card.top() + 7.0 + 8.4;
        paint_state(ui, pos2(card.left() + 14.0, top), st, bad_rows.get(&r).copied());
        let ng = ui.painter().layout_no_wrap(format!("{}", r + 1), ip(12.0), MUTE);
        ui.painter().galley(pos2(nr - ng.size().x, top - ng.size().y / 2.0), ng, MUTE);
        let kind = ui.painter().layout_no_wrap(self.st.kind_label(f, r).to_string(), ipw(12.5, 500), accent_text());
        let kind_end = tx + kind.size().x;
        ui.painter().galley(pos2(tx, top - kind.size().y / 2.0), kind, accent_text());
        // ключ праворуч скорочується «…» або зникає, коли в вузькій панелі не лишається місця поруч із назвою
        let room = nr - nw - 10.0 - (kind_end + 12.0);
        if room >= 28.0 {
            let key = crate::fit_font(ui, &short_key(&self.st.key_of(f, r)), room, mp(12.5));
            ui.painter().text(pos2(nr - nw - 10.0, top), Align2::RIGHT_CENTER, key, mp(12.5), MUTE);
        }
        let clip = Rect::from_min_max(pos2(tx, card.top()), pos2(nr - nw - 10.0, card.bottom()));
        let p = ui.painter().clip_in(clip);
        // довгий текст закінчується «…», а не обривається посеред слова
        let sline = fit_font(ui, &src.replace('\n', " / "), clip.width(), ip(12.5));
        p.text(pos2(tx, top + 18.15), Align2::LEFT_CENTER, sline, ip(12.5), SRC_TEXT);
        // порожній переклад не позначається тире: другий рядок просто відсутній
        if !tgt.is_empty() {
            self.paint_target_line(ui, &p, pos2(tx, top + 35.65), &tgt, clip.width());
        }
        if let Some(g) = gi.filter(|g| g.head == r) {
            if group_mini(ui, ui.id().with(("grp-chip", r)), pos2(nr, top + 20.0), &g, "Повтори: рядки з таким самим оригіналом. Клік: розгорнути чи згорнути") {
                *group_toggle = Some(r);
            }
        }
        self.list_row_click(ui, f, r, resp);
    }

    /// Рядок перекладу в списку: курсивом і м'якшим кольором, ніж оригінал; довгий закінчується «…».
    fn paint_target_line(&self, ui: &egui::Ui, p: &egui::Painter, left_mid: egui::Pos2, tgt: &str, width: f32) {
        let text = fit_font(ui, &tgt.replace('\n', " / "), width, ip(12.5));
        let mut job = egui::text::LayoutJob::default();
        job.append(&text, 0.0, egui::TextFormat { font_id: ip(12.5), color: MUTE, italics: true, ..Default::default() });
        let g = ui.painter().layout_job(job);
        p.galley(pos2(left_mid.x, left_mid.y - g.size().y / 2.0), g, MUTE);
    }

    /// Розкрита група однакових рядків: усі її рядки лежать на одному спокійному тлі кольору теми (без відступів, ліній і підписів).
    fn paint_group_band(&self, ui: &egui::Ui, f: usize, r: usize, rect: Rect, card: Rect, gi: Option<state::SameGroup>) {
        let Some(g) = gi.filter(|g| g.open && g.n > 1) else { return };
        let first = g.head == r;
        let last = self.group_last(f, r, &g);
        let top = if first { card.top() } else { rect.top() };
        let bottom = if last { card.bottom().min(rect.bottom() + 8.0) } else { rect.bottom() };
        let radius = CornerRadius { nw: if first { 8 } else { 0 }, ne: if first { 8 } else { 0 }, sw: if last { 8 } else { 0 }, se: if last { 8 } else { 0 } };
        ui.painter().rect_filled(Rect::from_min_max(pos2(card.left(), top), pos2(card.right(), bottom)), radius, over_color(BG, accent(), 0.13));
    }

    /// Чи рядок `r` — останній у розгорнутій групі (за місцем серед видимих).
    fn group_last(&self, f: usize, r: usize, g: &state::SameGroup) -> bool {
        match (self.st.visible_pos(f, r), self.st.visible_pos(f, g.head)) {
            (Some(p), Some(h)) => p + 1 >= h + g.n,
            _ => false,
        }
    }

    /// Щільний рядок списку (вибраний рисується повною карткою): ліворуч номер і під ним «×N», далі оригінал і курсивом переклад, праворуч крапка стану.
    #[allow(clippy::too_many_arguments)]
    fn paint_row_compact(&mut self, ui: &mut egui::Ui, f: usize, r: usize, rect: Rect, card: Rect, resp: &egui::Response, gi: Option<state::SameGroup>, bad_rows: &std::collections::HashMap<usize, bool>, group_toggle: &mut Option<usize>) {
        let (src, tgt, st) = self.st.row_view(f, r);
        resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, true, false, format!("{src} — {tgt}")));
        let nr = card.right() - 9.0; // правий край номера: стільки ж від краю, скільки крапка зліва
        let nw = ui.painter().layout_no_wrap("9".repeat(self.st.row_count(f).max(1).to_string().len()), ip(11.5), MUTE).size().x.max(26.0);
        let head = gi.is_some_and(|g| g.head == r && g.n > 1);
        self.paint_group_band(ui, f, r, rect, card, gi);
        if resp.hovered() {
            ui.painter().rect_filled(card, CornerRadius::same(8), ROW_HOVER);
        }
        self.paint_list_checked(ui, f, r, card);
        let two = !tgt.is_empty();
        // без перекладу — один рядок тексту посередині; номер стоїть на рівні першого рядка (чи посередині, якщо під ним немає «×N»)
        let y1 = if two { card.top() + 14.0 } else { card.center().y };
        let ny = if head || two { card.top() + 13.0 } else { card.center().y };
        paint_state(ui, pos2(card.left() + 14.0, card.center().y), st, bad_rows.get(&r).copied());
        let tx = card.left() + 30.0;
        let ng = ui.painter().layout_no_wrap(format!("{}", r + 1), ip(11.5), MUTE);
        ui.painter().galley(pos2(nr - ng.size().x, ny - ng.size().y / 2.0), ng, MUTE);
        let clip = Rect::from_min_max(pos2(tx, card.top()), pos2(nr - nw - 10.0, card.bottom()));
        let p = ui.painter().clip_in(clip);
        let sline = fit_font(ui, &src.replace('\n', " / "), clip.width(), ip(12.5));
        p.text(pos2(tx, y1), Align2::LEFT_CENTER, sline, ip(12.5), SRC_TEXT);
        if two {
            self.paint_target_line(ui, &p, pos2(tx, card.top() + 31.0), &tgt, clip.width());
        }
        if let Some(g) = gi.filter(|g| g.head == r && g.n > 1) {
            if group_mini(ui, ui.id().with(("grp-chip", r)), pos2(nr, card.top() + 29.0), &g, "Повтори: рядки з таким самим оригіналом. Клік: розгорнути чи згорнути") {
                *group_toggle = Some(r);
            }
        }
        self.list_row_click(ui, f, r, resp);
    }

    /// Рядки-картки: висота 66,8 + проміжок 2; крапка стану, номер, вид (жирно, колір теми), ключ праворуч, оригінал, переклад.
    pub(crate) fn rows_cards(&mut self, ui: &mut egui::Ui, f: usize) {
        let total = self.st.visible_len(f);
        let row_h = 68.8;
        let bad_rows = self.st.file_bad_rows(f);
        let full = ui.available_rect_before_wrap();
        // є вибрані рядки: угорі списку смужка «N вибрано · Дії · ✕», список починається під нею
        let has_sel = self.checked.0 == f && !self.checked.1.is_empty();
        let area = if has_sel { Rect::from_min_max(pos2(full.left(), full.top() + 32.0), full.max) } else { full };
        if has_sel {
            self.list_bulk_bar(ui, Rect::from_min_size(full.min, vec2(full.width(), 32.0)), f);
        }
        let cur_pos = self.st.row.and_then(|r| (0..total).find(|i| self.st.visible_at(f, *i) == Some(r)));
        // перемикач сторінок не накриває список: під ним окрема смужка
        let pages = total.div_ceil(50).max(1);
        // перемикач сторінок плаває над списком: рядки йдуть під нього й м'яко згасають у колір картки (градієнт), а не обрізаються смужкою
        let pager_h = if pages > 1 { 40.0 } else { 0.0 };
        // список закінчується над смужкою перемикача: бігунок смуги прокручування не заходить під таблетку й градієнт
        // рядки йдуть до самого низу картки й м'яко розчиняються під перемикачем (затінення), а не обриваються над окремою смужкою
        let list_rect = area;
        let mut lui = ui.new_child(egui::UiBuilder::new().max_rect(list_rect));
        // м'яке затінення біля перемикача: (висота, найтемніше — частка кольору тла); 0 — нічого. Малюється під бігунком (патч egui кладе його перед смугою),
        // на всю ширину картки й по її заокруглених нижніх кутах, не заходячи на сіру рамку
        let (fade_h, fade_max) = pager_fade();
        let fade_id = lui.make_persistent_id(egui::Id::new(("rowcards", self.focus))).with("transly-under-bar");
        let fade_shape = if pages > 1 && fade_h > 0.0 { pager_fade_shape(area, fade_h, fade_max) } else { egui::Shape::Noop };
        ui.ctx().data_mut(|d| d.insert_temp(fade_id, fade_shape));
        let mut scroll = egui::ScrollArea::vertical().id_salt(("rowcards", self.focus)).auto_shrink([false; 2]).drag_to_scroll(false);
        // запит «показати активний рядок» знімається один раз; зсув рахується за тим, як влаштований список (щільний чи повні картки)
        let want_scroll = self.rows_scroll_to.take().unwrap_or(false);
        let grip = std::mem::take(&mut self.rows_grip);
        let mut group_toggle: Option<usize> = None;
        let compact = self.compact_rows;
        const C_H: f32 = 44.0;
        const SEL_H: f32 = 68.8;
        let extra = SEL_H - C_H;
        // щільний список: вибраний рядок — повна картка (68,8), решта — по 44 (два тексти, крапка, номер)
        let y_of = |i: usize| i as f32 * C_H + if cur_pos.is_some_and(|c| i > c) { extra } else { 0.0 };
        // коли є смуга прокручування, картки не заходять під неї: від краю картки до бігунка стільки ж (3), скільки від бігунка до межі, — тож справа 3 + 8 + 3
        let content_h = if compact { total as f32 * C_H + if cur_pos.is_some() { extra } else { 0.0 } + 6.0 + pager_h } else { total as f32 * row_h };
        let right_gap = if content_h > list_rect.height() { 14.0_f32 } else { 6.0 };
        // куди треба прокрутити, щоб активний рядок опинився приблизно посередині
        // активний рядок — точно посередині видимої частини списку (його середина на середині вікна списку)
        let half = list_rect.height() / 2.0;
        let target = cur_pos.map(|p| {
            let mid = if compact { y_of(p) + SEL_H / 2.0 } else { p as f32 * row_h + row_h / 2.0 };
            // жест по бігунку: середина рядка на одній висоті з рисками; решта (сторінки, стрілки): посередині списку
            if grip { grip_aligned_offset(mid, list_rect.height(), content_h) } else { (mid - half).max(0.0) }
        });
        // «до активного рядка» з жесту (подвійний клік по бігунку чи номеру сторінки, кроки сторінок) гортається плавно; решта (стрілки, пошук) стрибає одразу
        let now = ui.input(|i| i.time);
        let animate = std::mem::take(&mut self.rows_anim_req);
        if let (true, true, Some(t)) = (want_scroll, animate, target) {
            self.rows_anim = Some((self.rows_off, t, now));
        }
        let mut offset: Option<f32> = if want_scroll && !animate { target } else { None };
        if let Some((from, to, t0)) = self.rows_anim {
            let k = ((now - t0) / 0.38).clamp(0.0, 1.0) as f32;
            // колесо миші чи перетягування бігунка зупиняють анімацію
            let user = ui.input(|i| i.raw_scroll_delta.y != 0.0) || (now - t0 > 0.12 && ui.input(|i| i.pointer.any_down()));
            if k >= 1.0 || user {
                self.rows_anim = None;
                if k >= 1.0 && !user {
                    offset = Some(to);
                }
            } else {
                let e = 1.0 - (1.0 - k).powi(3);
                offset = Some(from + (to - from) * e);
                ui.ctx().request_repaint();
            }
        }
        if let Some(o) = offset {
            scroll = scroll.vertical_scroll_offset(o);
        }
        let fade_out = if compact {
            scroll.show_viewport(&mut lui, |ui, vp| {
                let origin = ui.cursor().min;
                let w = ui.available_width();
                self.page_rows = ((vp.height() / C_H) as usize).max(3);
                ui.set_min_height(total as f32 * C_H + if cur_pos.is_some() { extra } else { 0.0 } + 6.0 + pager_h);
                let mut first = (vp.min.y / SEL_H) as usize;
                while first < total && y_of(first) + if Some(first) == cur_pos { SEL_H } else { C_H } < vp.min.y {
                    first += 1;
                }
                for i in first..total {
                    let y = y_of(i);
                    if y >= vp.max.y {
                        break;
                    }
                    let Some(r) = self.st.visible_at(f, i) else { continue };
                    let is_sel = Some(i) == cur_pos;
                    let h = if is_sel { SEL_H } else { C_H };
                    let rect = Rect::from_min_size(pos2(origin.x, origin.y + y), vec2(w, h));
                    let gi = self.st.group_info(f, r);
                    let card = if is_sel { Rect::from_min_size(pos2(rect.left() + 6.0, rect.top() + 2.0), vec2(list_rect.right() - right_gap - (rect.left() + 6.0), SEL_H - 4.0)) } else { Rect::from_min_size(pos2(rect.left() + 6.0, rect.top() + 2.0), vec2(list_rect.right() - right_gap - (rect.left() + 6.0), 40.0)) };
                    let resp = ui.interact(rect, ui.id().with(("rowcard", r)), sense_if_whole(ui, card));
                    if !whole_in(ui, card) {
                        continue;
                    }
                    if self.rows_zebra && !is_sel && i % 2 == 1 && !gi.is_some_and(|g| g.open && g.n > 1) {
                        ui.painter().rect_filled(card, CornerRadius::same(8), ZEBRA);
                    }
                    if is_sel {
                        let (src, tgt, _) = self.st.row_view(f, r);
                        resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, true, true, format!("{src} — {tgt}")));
                        self.paint_row_card(ui, f, r, rect, card, &resp, gi, &bad_rows, &mut group_toggle);
                    } else {
                        self.paint_row_compact(ui, f, r, rect, card, &resp, gi, &bad_rows, &mut group_toggle);
                    }
                }
            })
        } else {
        scroll.show_rows(&mut lui, row_h, total, |ui, range| {
            ui.spacing_mut().item_spacing.y = 0.0;
            ui.add_space(0.0);
            for i in range {
                let Some(r) = self.st.visible_at(f, i) else { continue };
                let probe = Rect::from_min_size(pos2(ui.cursor().min.x + 6.0, ui.cursor().min.y + 6.0), vec2(ui.available_width() - 12.0, 66.8));
                let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), row_h), sense_if_whole(ui, probe));
                // однакові рядки: перший у групі має позначку «×N ▾», решта (коли групу розгорнуто) зсунуті праворуч зі смужкою зліва
                let gi = self.st.group_info(f, r);
                let card = Rect::from_min_size(pos2(rect.left() + 6.0, rect.top() + 6.0), vec2(list_rect.right() - right_gap - (rect.left() + 6.0), 66.8));
                // картка, що не вміщається у видиму частину списку цілком, не малюється (ні фон, ні текст, ні значки)
                if !whole_in(ui, card) {
                    continue;
                }
                if self.rows_zebra && i % 2 == 1 && self.st.row != Some(r) && !gi.is_some_and(|g| g.open && g.n > 1) {
                    ui.painter().rect_filled(card, CornerRadius::same(8), ZEBRA);
                }
                let (src, tgt, _) = self.st.row_view(f, r);
                let _ = (&src, &tgt);
                self.paint_row_card(ui, f, r, rect, card, &resp, gi, &bad_rows, &mut group_toggle);
            }
        })
        };
        self.rows_off = fade_out.state.offset.y;
        let active = cur_pos.map(|p| if compact { (y_of(p), y_of(p) + SEL_H) } else { (p as f32 * row_h, (p + 1) as f32 * row_h) });
        let bar_dbl = scroll_grip(&fade_out, &lui, active);
        ui.allocate_rect(area, Sense::hover());
        if let Some(h) = group_toggle {
            self.st.toggle_group(f, h);
        }
        // «до активного рядка»: подвійний клік по показнику сторінки (а без нього — по смузі прокручування)
        // (і при кількох сторінках: двічі по смузі — до активного рядка, як і двічі по номеру сторінки)
        if cur_pos.is_some() && bar_dbl {
            self.rows_scroll_to = Some(true);
            self.rows_anim_req = true;
            self.rows_grip = true;
        }
        // сторінки по 50 рядків: «‹ 13 / 14 ›»
        if pages <= 1 {
            return; // як у старому: одну сторінку без перемикача
        }
        let page = cur_pos.map_or(0, |p| p / 50) + 1;
        let (page, pages) = (page as i64, pages as i64);
        let cy = area.bottom() - pager_h / 2.0;
        // таблетка «‹ 13 / 14 ›» посередині знизу
        let pill_r = Rect::from_center_size(pos2(area.center().x, cy), vec2(122.0, 31.0));
        ui.painter().rect_filled(pill_r, CornerRadius::same(16), BG);
        ui.painter().rect_stroke(pill_r, CornerRadius::same(16), Stroke::new(1.0_f32, LINE), StrokeKind::Inside);
        ui.painter().text(pill_r.center(), Align2::CENTER_CENTER, format!("{page} / {pages}"), ip(12.5), TEXT);
        let mut step: Option<i64> = None;
        for (dx, ic, dir) in [(-42.0_f32, "left", -1i64), (42.0, "right", 1)] {
            let br = Rect::from_center_size(pill_r.center() + vec2(dx, 0.0), vec2(24.0, 24.0));
            let resp = ui.interact(br, ui.id().with(("pager", dir)), Sense::click());
            icons::paint(ui, Rect::from_center_size(br.center(), vec2(13.0, 13.0)), ic, if resp.hovered() { TEXT } else { MUTE });
            if resp.clicked() {
                step = Some(dir);
            }
        }
        let locate_zone = Rect::from_center_size(pill_r.center(), vec2(56.0, 31.0));
        // подвійний клік по номеру сторінки повертає до активного рядка
        let mid = ui.interact(locate_zone, ui.id().with("pager-locate"), Sense::CLICK);
        mid.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, "Сторінка: двічі клікніть, щоб повернутися до активного рядка"));
        if mid.on_hover_text("Двічі клікніть: повернутися до активного рядка").double_clicked() && cur_pos.is_some() {
            self.rows_scroll_to = Some(true);
            self.rows_anim_req = true;
        }
        if let Some(dir) = step {
            if total > 0 {
                let pos = (((page + dir - 1) * 50).clamp(0, total as i64 - 1)) as usize;
                self.st.row = self.st.visible_at(f, pos);
                self.rows_scroll_to = Some(true);
                self.rows_anim_req = true;
            }
        }
    }

    /// Обличчя героя бази як текстура (`None`, коли в героя нема обличчя чи його файлу).
    fn actor_face(&mut self, ctx: &egui::Context, id: u64) -> Option<egui::TextureHandle> {
        let (fi, ri) = self.st.actor_row(id)?;
        let pic = self.st.pics_of(fi, ri).into_iter().find(|p| matches!(p, Pic::Face { .. }))?;
        self.pic_texture(ctx, &pic)
    }

    /// Кругла мітка героя: його обличчя, а коли обличчя нема, перша літера на тлі за номером героя.
    fn paint_hero_avatar(&mut self, ui: &egui::Ui, rect: Rect, id: u64, name: &str) {
        let r = CornerRadius::same((rect.width() / 2.0) as u8);
        if let Some(t) = self.actor_face(ui.ctx(), id) {
            ui.painter().rect_filled(rect, r, BG);
            ui.painter().add(egui::epaint::RectShape::filled(rect, r, Color32::WHITE).with_texture(t.id(), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0))));
        } else {
            let hsva = egui::ecolor::Hsva::new((id as f32 * 0.137).fract(), 0.45, 0.8, 1.0);
            ui.painter().rect_filled(rect, r, Color32::from(hsva));
            let initial = name.chars().next().map(|c| c.to_uppercase().to_string()).unwrap_or_else(|| "·".into());
            let g = ui.painter().layout_no_wrap(initial, ipw(rect.width() * 0.55, 700), BG);
            ui.painter().galley(rect.center() - g.size() / 2.0, g, BG);
        }
    }

    /// Список «Персонаж»: «Як у грі», герої бази з обличчями (і мітки роду «Ч»/«Ж»), перемикач «Без групи / З групою».
    pub(crate) fn hero_menu(&mut self, ui: &mut egui::Ui, actors: &[(u64, String)]) {
        let hero = self.st.play_hero();
        inbox_head(ui, "Персонаж");
        if self.hero_row(ui, None, "Як у грі", "", hero.is_none()) {
            self.st.set_play_hero(None);
            ui.memory_mut(|m| m.close_popup());
        }
        menu_sep(ui);
        egui::ScrollArea::vertical().id_salt("hero-scroll").max_height(300.0).auto_shrink([false, true]).show(ui, |ui| {
            for (id, name) in actors {
                if name.trim().is_empty() {
                    continue;
                }
                if self.hero_row(ui, Some(*id), name, "", hero.is_some_and(|h| h.actor == *id)) {
                    let solo = self.st.play_solo();
                    self.st.set_play_hero(Some(transly_core::jump::Hero { actor: *id, solo }));
                    ui.memory_mut(|m| m.close_popup());
                }
            }
        });
        menu_sep(ui);
        let solo = self.st.play_solo();
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::hover());
        let seg = Rect::from_min_max(pos2(rect.left() + 6.0, rect.top() + 4.0), pos2(rect.right() - 6.0, rect.bottom() - 4.0));
        let half = seg.width() / 2.0;
        ui.painter().rect_stroke(seg, CornerRadius::same(8), Stroke::new(1.0_f32, LINE), StrokeKind::Inside);
        for (i, (text, want_solo)) in [("Без групи", true), ("З групою", false)].into_iter().enumerate() {
            let r = Rect::from_min_size(pos2(seg.left() + i as f32 * half, seg.top()), vec2(half, seg.height()));
            let resp = ui.interact(r, ui.id().with(("hero-seg", i)), Sense::click());
            resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::RadioButton, true, solo == want_solo, text));
            let on = solo == want_solo;
            if on {
                ui.painter().rect_filled(r.shrink(1.0), CornerRadius::same(7), over_color(PANEL, Color32::WHITE, 0.12));
            } else if resp.hovered() {
                ui.painter().rect_filled(r.shrink(1.0), CornerRadius::same(7), over_color(PANEL, Color32::WHITE, 0.06));
            }
            let g = ui.painter().layout_no_wrap(text.to_string(), ip(12.5), if on { TEXT } else { MUTE });
            ui.painter().galley(r.center() - g.size() / 2.0, g, if on { TEXT } else { MUTE });
            if resp.clicked() && !on {
                self.st.set_play_solo(want_solo);
            }
        }
    }

    /// Рядок героя в списку: мітка, ім'я, праворуч позначка вибраного. Повертає, чи клікнули.
    fn hero_row(&mut self, ui: &mut egui::Ui, id: Option<u64>, name: &str, sub: &str, on: bool) -> bool {
        let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 32.0), Sense::click());
        resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::RadioButton, true, on, name));
        if on {
            ui.painter().rect_filled(rect, CornerRadius::same(8), over_color(PANEL, Color32::WHITE, 0.10));
        } else if resp.hovered() {
            ui.painter().rect_filled(rect, CornerRadius::same(8), over_color(PANEL, Color32::WHITE, 0.07));
        }
        let av = Rect::from_center_size(pos2(rect.left() + 10.0 + 11.0, rect.center().y), vec2(22.0, 22.0));
        match id {
            Some(id) => self.paint_hero_avatar(ui, av, id, name),
            None => icons::paint(ui, Rect::from_center_size(av.center(), vec2(15.0, 15.0)), "flag", MUTE),
        }
        let g = ui.painter().layout_no_wrap(name.to_string(), ip(13.0), TEXT);
        ui.painter().galley(pos2(av.right() + 9.0, rect.center().y - g.size().y / 2.0), g, TEXT);
        if !sub.is_empty() {
            let gs = ui.painter().layout_no_wrap(sub.to_string(), ip(12.0), MUTE);
            ui.painter().galley(pos2(rect.right() - 12.0 - gs.size().x, rect.center().y - gs.size().y / 2.0), gs, MUTE);
        } else if on {
            icons::paint(ui, Rect::from_center_size(pos2(rect.right() - 13.0, rect.center().y), vec2(12.0, 12.0)), "check", accent());
        }
        let mut clicked = resp.clicked();
        // рід героя (для перемикачів роду гри): «Ч» і «Ж»; клік по вибраному знімає вибір. Показуються лише коли гра має перемикачі роду
        if let (Some(id), true) = (id, self.st.gender_switches().is_some()) {
            let gender = self.st.hero_gender(id);
            let mut x = rect.right() - 44.0;
            for (text, is_f, tip) in [("Ж", true, "Жіночий рід: у запуску ввімкнеться FEMALE_CLASS. Ще раз: зняти"), ("Ч", false, "Чоловічий рід: у запуску ввімкнеться MALE_CLASS. Ще раз: зняти")] {
                let chip = Rect::from_min_size(pos2(x, rect.center().y - 9.0), vec2(20.0, 18.0));
                x -= 24.0;
                let cr = ui.interact(chip, ui.id().with(("hero-gender", id, is_f)), Sense::click());
                let active = gender == Some(is_f);
                cr.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Button, true, active, format!("{}: {name}", if is_f { "Жіночий рід" } else { "Чоловічий рід" })));
                let fill = if active { theme::over(PANEL, accent(), 0.30) } else if cr.hovered() { BTN_HOVER } else { Color32::TRANSPARENT };
                ui.painter().rect(chip, CornerRadius::same(6), fill, Stroke::new(1.0_f32, if active { accent_ring() } else { LINE }), StrokeKind::Inside);
                let g = ui.painter().layout_no_wrap(text.to_string(), ipw(11.5, 600), if active { TEXT } else { MUTE });
                ui.painter().galley(chip.center() - g.size() / 2.0, g, if active { TEXT } else { MUTE });
                let cr = cr.on_hover_text(tip);
                if cr.clicked() {
                    self.st.set_hero_gender(id, if active { None } else { Some(is_f) });
                    clicked = false;
                }
            }
        }
        clicked
    }

    /// Картинка гри як текстура (з кешу). `None`, коли в теці гри такого файлу немає.
    pub(crate) fn pic_texture(&mut self, ctx: &egui::Context, pic: &Pic) -> Option<egui::TextureHandle> {
        let key = match pic {
            Pic::Icon { n, .. } => format!("icon:{n}"),
            Pic::Face { name, index, .. } => format!("face:{name}:{index}"),
            Pic::Enemy { name, .. } => format!("enemy:{name}"),
            Pic::Picture { name, .. } => format!("picture:{name}"),
        };
        if let Some(t) = self.pic_tex.get(&key) {
            return t.clone();
        }
        let tex = self.build_pic(ctx, pic, &key, PIC_THUMB_MAX);
        // кеш не росте безмежно: коли картинок забагато, він скидається й набирається знову з того, що на екрані
        if self.pic_tex.len() >= 200 {
            self.pic_tex.clear();
        }
        self.pic_tex.insert(key, tex.clone());
        tex
    }

    /// Повнорозмірна текстура для великого перегляду: одна на раз, звільняється, коли перегляд закрито чи картинка змінилась.
    pub(crate) fn pic_texture_full(&mut self, ctx: &egui::Context, pic: &Pic) -> Option<egui::TextureHandle> {
        let key = format!("full:{pic:?}");
        if let Some((k, t)) = &self.pic_full {
            if *k == key {
                return Some(t.clone());
            }
        }
        let tex = self.build_pic(ctx, pic, &key, u32::MAX)?;
        self.pic_full = Some((key, tex.clone()));
        Some(tex)
    }

    pub(crate) fn build_pic(&self, ctx: &egui::Context, pic: &Pic, key: &str, cap: u32) -> Option<egui::TextureHandle> {
        let load = |rel: &str| self.st.game_image(rel).and_then(|b| image::load_from_memory_with_format(&b, image::ImageFormat::Png).ok()).map(|i| i.to_rgba8());
        let crop = |img: &image::RgbaImage, x: u32, y: u32, w: u32, h: u32| -> Option<egui::ColorImage> {
            if w == 0 || h == 0 || x + w > img.width() || y + h > img.height() {
                return None;
            }
            let sub = image::imageops::crop_imm(img, x, y, w, h).to_image();
            // у таблиці й плитках повні 1920×1080 ні до чого: зменшуємо (кожна повна картинка — це ≈8 МБ у пам'яті двічі)
            if w.max(h) > cap {
                let k = cap as f32 / w.max(h) as f32;
                let (nw, nh) = (((w as f32 * k).round() as u32).max(1), ((h as f32 * k).round() as u32).max(1));
                let small = image::imageops::resize(&sub, nw, nh, image::imageops::FilterType::Triangle);
                return Some(egui::ColorImage::from_rgba_unmultiplied([nw as usize, nh as usize], small.as_raw()));
            }
            Some(egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], sub.as_raw()))
        };
        let color = match pic {
            Pic::Icon { n, .. } => {
                let img = load("img/system/IconSet.png")?;
                crop(&img, (*n as u32 % 16) * 32, (*n as u32 / 16) * 32, 32, 32)?
            }
            Pic::Face { name, index, .. } => {
                let img = load(&format!("img/faces/{name}.png"))?;
                let (cw, ch) = (img.width() / 4, img.height() / 2);
                crop(&img, (*index as u32 % 4) * cw, (*index as u32 / 4) * ch, cw, ch)?
            }
            Pic::Enemy { name, .. } => {
                let img = load(&format!("img/enemies/{name}.png")).or_else(|| load(&format!("img/sv_enemies/{name}.png")))?;
                crop(&img, 0, 0, img.width(), img.height())?
            }
            Pic::Picture { name, .. } => {
                let img = load(&format!("img/pictures/{name}.png"))?;
                crop(&img, 0, 0, img.width(), img.height())?
            }
        };
        Some(ctx.load_texture(key, color, egui::TextureOptions::NEAREST))
    }

    /// «Внески» під полем: по картці на кожен надісланий переклад рядка (найновіші першими): автор, текст, голоси «+» і «−»,
    /// галочка (переклад іде в рядок і рядок вичитано) і кошик (зняти внесок з картки).
    fn contributions_ui(&mut self, ui: &mut egui::Ui, f: usize, r: usize) {
        let list = self.st.contributions(f, r);
        if list.is_empty() {
            return;
        }
        ui.add_space(16.0);
        let mut act: Option<(u8, String)> = None;
        // картка, як у старому: заголовок «ВНЕСКИ N» і рядки з аватаром, іменем, датою, позначкою й кнопками
        egui::Frame::new().fill(BG).stroke(Stroke::new(1.0_f32, CARD_LINE)).corner_radius(CornerRadius::same(CARD_R)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 0.0;
            card_head_x(ui, "Внески", Some(&list.len().to_string()), MUTE, 14.0, 10.0);
            let n = list.len();
            for (i, (v, t)) in list.iter().enumerate() {
                // текст внеску переноситься в ширину картки, рядок росте за ним (раніше він обривався за краєм картки)
                let tg = ui.painter().layout(v.text.clone(), ip(13.0), TEXT, (ui.available_width() - 46.0 - 14.0).max(60.0));
                // у вузькій картці кнопки не вміщаються праворуч від імені, дати й позначки: тоді вони йдуть окремим рядком під текстом
                let meta_w = {
                    let who = if v.who.is_empty() { "Хтось".to_string() } else { v.who.clone() };
                    let when = chrono::DateTime::from_timestamp_millis(v.at).map(|d| d.with_timezone(&chrono::Local).format("%d.%m, %H:%M").to_string()).unwrap_or_default();
                    let wn = ui.painter().layout_no_wrap(who, ipw(12.5, 500), TEXT).size().x;
                    let wd = ui.painter().layout_no_wrap(when, ip(12.5), MUTE).size().x;
                    46.0 + wn + 8.0 + wd + 8.0 + 78.0
                };
                let buttons_w = 28.0 + 28.0 + 46.0 + 46.0 + 3.0 * 6.0 + 14.0;
                let stacked = ui.available_width() - meta_w < buttons_w;
                let row_h = if stacked { 40.0 + tg.size().y + 8.0 + 28.0 + 12.0 } else { (40.0 + tg.size().y + 14.0).max(66.0) };
                let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), row_h), Sense::hover());
                if i + 1 < n {
                    ui.painter().hline(row.x_range(), row.bottom(), Stroke::new(1.0_f32, LINE));
                }
                // аватар: колір від імені
                let who = if v.who.is_empty() { "Хтось".to_string() } else { v.who.clone() };
                let col = who_color(&who);
                let c = pos2(row.left() + 26.0, row.top() + 24.0);
                ui.painter().circle_filled(c, 12.0, col);
                ui.painter().text(c, Align2::CENTER_CENTER, who.chars().next().map(|ch| ch.to_uppercase().to_string()).unwrap_or_default(), ipw(12.5, 600), BG);
                // ім'я, дата, позначка
                let mut x = row.left() + 46.0;
                let g = ui.painter().layout_no_wrap(who.clone(), ipw(12.5, 500), TEXT);
                let w = g.size().x;
                ui.painter().galley(pos2(x, row.top() + 24.0 - g.size().y / 2.0), g, TEXT);
                x += w + 8.0;
                let when = chrono::DateTime::from_timestamp_millis(v.at).map(|d| d.with_timezone(&chrono::Local).format("%d.%m, %H:%M").to_string()).unwrap_or_default();
                let g = ui.painter().layout_no_wrap(when, ip(12.5), MUTE);
                let w = g.size().x;
                ui.painter().galley(pos2(x, row.top() + 24.0 - g.size().y / 2.0), g, MUTE);
                x += w + 8.0;
                let tag = if v.current && v.approved { Some(("вичитано", OK)) } else if v.current { Some(("у рядку", accent_text())) } else if v.approved { Some(("вичитано", OK)) } else { None };
                if let Some((label, color)) = tag {
                    // як `.tg.k` у вебі: нейтральна таблетка, кільце й текст кольору теми (у «вичитано» — зелені)
                    let ink = if color == OK { OK } else { accent_text() };
                    let g = ui.painter().layout_no_wrap(label.to_string(), ip(12.5), ink);
                    let pill = Rect::from_min_size(pos2(x, row.top() + 24.0 - 11.0), vec2(g.size().x + 16.0, 22.0));
                    ui.painter().rect(pill, CornerRadius::same(crate::theme::R1), crate::theme::TAG_FILL, Stroke::new(1.0_f32, if color == OK { over_color(BG, OK, 0.55) } else { accent_ring() }), egui::StrokeKind::Inside);
                    ui.painter().galley(pos2(pill.left() + 8.0, pill.center().y - g.size().y / 2.0), g, ink);
                }
                ui.painter().galley(pos2(row.left() + 46.0, row.top() + 40.0), tg, TEXT);
                // кнопки справа: кошик, галочка, «−», «+» (28 px, рамка)
                let mut rx = row.right() - 14.0;
                let id = v.id.clone();
                let mut btn = |ui: &mut egui::Ui, w: f32, label: &str, tip: &str, on: bool, color: Color32, kind: u8| {
                    let rect = Rect::from_min_size(pos2(rx - w, if stacked { row.bottom() - 12.0 - 28.0 } else { row.top() + 10.0 }), vec2(w, 28.0));
                    rx -= w + 6.0;
                    let resp = ui.interact(rect, ui.id().with(("var", &id, kind)), Sense::click());
                    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, format!("{tip}: {}", v.text)));
                    let fill = if on { over_color(BG, color, 0.30) } else if resp.hovered() { BTN_HOVER } else { BTN };
                    ui.painter().rect(rect, CornerRadius::same(8), fill, Stroke::new(1.0_f32, if on { over_color(BG, color, 0.7) } else { LINE }), egui::StrokeKind::Inside);
                    let ink = if on { color } else { TEXT };
                    match label {
                        "✓" => icons::paint(ui, Rect::from_center_size(rect.center(), vec2(14.0, 14.0)), "check", ink),
                        "x" => icons::paint(ui, Rect::from_center_size(rect.center(), vec2(14.0, 14.0)), "trash", if v.current { MUTE } else { ink }),
                        _ => {
                            ui.painter().text(rect.center(), Align2::CENTER_CENTER, label, ip(12.5), ink);
                        }
                    }
                    if resp.on_hover_text(tip).clicked() {
                        act = Some((kind, id.clone()));
                    }
                };
                btn(ui, 28.0, "x", "Прибрати внесок", false, MUTE, 3);
                btn(ui, 28.0, "✓", if v.approved { "Вичитано: повернути на доопрацювання" } else { "Прийняти внесок: переклад іде в рядок, рядок вичитано" }, v.approved, OK, 2);
                btn(ui, 46.0, &format!("\u{2212} {}", t.down), "Проти", t.mine == -1, BAD, 1);
                btn(ui, 46.0, &format!("+ {}", t.up), "За", t.mine == 1, OK, 0);
            }
        });
        match act {
            Some((0, id)) => self.st.vote_variant(f, r, &id, 1),
            Some((1, id)) => self.st.vote_variant(f, r, &id, -1),
            Some((2, id)) => {
                self.message = match self.st.tick_variant(f, r, &id) {
                    Ok(()) => "Готово".into(),
                    Err(e) => e,
                };
                self.draft_for = None;
            }
            Some((_, id)) => self.st.drop_variant(f, r, &id),
            None => {}
        }
    }

    /// Центр «Редагування»: шлях і стан, оригінал, довідки, «Оригінал ──▶ Переклад», поле з нижньою панеллю. Усе в ширині 716 (поля 38).
    pub(crate) fn edit_center(&mut self, ui: &mut egui::Ui, f: usize) {
        let Some(r) = self.st.row else {
            ui.centered_and_justified(|ui| ui.label(RichText::new("Виберіть рядок ліворуч").color(MUTE)));
            return;
        };
        if self.draft_for != Some((f, r)) {
            self.draft = self.st.target_of(f, r);
            self.draft_for = Some((f, r));
        }
        // поле належить цьому рядку: недіслане набране стане його чернеткою (див. `App::flush_draft`)
        if !self.dr_edit || self.dr != Some((f, r)) {
            self.dr = Some((f, r));
            self.dr_edit = true;
            self.dr_loaded = self.draft.clone();
            self.dr_prev = self.draft.clone();
            self.dr_touch = None;
        }
        let name = self.st.file_names().get(f).cloned().unwrap_or_default().trim_end_matches(".json").to_string();
        let (src, _tgt, st) = self.st.row_view(f, r);
        let (sl, tl) = self.st.project.as_ref().map_or(("EN".to_string(), "UK".to_string()), |p| (p.source_lang.to_uppercase(), p.target_lang.to_uppercase()));
        let fade_out = egui::ScrollArea::vertical().id_salt("editc").auto_shrink([false; 2]).show(ui, |ui| {
            // як у старому: колонка не ширша за 716, центрована, поля не менші за 22
            let side = ((ui.available_width() - 716.0) / 2.0).max(22.0).floor() as i8;
            egui::Frame::new().inner_margin(egui::Margin { left: side, right: side, top: 16, bottom: 28 }).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                // шлях і стан (висота 24)
                let (cr, _) = ui.allocate_exact_size(vec2(ui.available_width(), 24.0), Sense::hover());
                let label = match st {
                    RowStatus::Untranslated => "Без перекладу",
                    RowStatus::Draft => "Чернетка",
                    RowStatus::Sent => "Чекає вичитування",
                    RowStatus::Approved => "Вичитано",
                };
                let lg = ui.painter().layout_no_wrap(label.to_string(), ip(12.5), MUTE);
                // примітка QA рядка: той самий знак «!», що в списку й під полем (червоний — помилка, жовтий — порада)
                let qa_mark = self.st.file_bad_rows(f).get(&r).copied();
                let pr = Rect::from_min_max(pos2(cr.right() - (lg.size().x + 36.0 + if qa_mark.is_some() { 22.0 } else { 0.0 }), cr.top()), cr.right_bottom());
                // шлях і тип рядка стискаються, щоб не налізти на позначку стану праворуч (раніше довгий оригінал заходив під неї)
                let kind = self.st.kind_label(f, r);
                let kind_w = if kind.is_empty() { 0.0 } else { ui.painter().layout_no_wrap(kind.to_string(), ip(12.5), MUTE).size().x + 24.0 };
                let room = (pr.left() - cr.left() - 24.0 - kind_w).max(40.0);
                // оригінал у заголовку не повторюємо: він одразу під ним у великому полі
                let crumb = format!("{name} › {}", short_key(&self.st.key_of(f, r)));
                let g = ui.painter().layout_no_wrap(fit_font(ui, &crumb, room, mp(12.5)), mp(12.5), MUTE);
                let gw = g.size().x;
                ui.painter().galley(pos2(cr.left(), cr.center().y - g.size().y / 2.0), g, MUTE);
                if !kind.is_empty() {
                    ui.painter().vline(cr.left() + gw + 12.0, (cr.center().y - 7.0)..=(cr.center().y + 7.0), Stroke::new(1.0_f32, Color32::from_rgb(0x52, 0x56, 0x5e)));
                    ui.painter().text(pos2(cr.left() + gw + 24.0, cr.center().y), Align2::LEFT_CENTER, kind, ip(12.5), MUTE);
                }
                ui.painter().rect_stroke(pr, CornerRadius::same(12), Stroke::new(1.0_f32, LINE), StrokeKind::Inside);
                paint_state(ui, pos2(pr.left() + 15.0, pr.center().y), st, None);
                let lw = lg.size().x;
                ui.painter().galley(pos2(pr.left() + 27.0, pr.center().y - lg.size().y / 2.0), lg, MUTE);
                if let Some(bad) = qa_mark {
                    paint_qa_mark(ui, pos2(pr.left() + 27.0 + lw + 12.0, pr.center().y), bad);
                }
                ui.add_space(16.0);
                // картинки рядка: стовпчик справа від оригіналу й поля перекладу; поля вужчають на його ширину
                let pics = self.current_pics(&ui.ctx().clone());
                let outer = ui;
                let mut pic_rect = Rect::NOTHING;
                let pw = if pics.is_empty() { 0.0 } else { 132.0_f32 };
                if !pics.is_empty() {
                    let right = outer.max_rect().right();
                    let top = outer.cursor().top();
                    let bottom = self.edit_pics_column(outer, &pics, pos2(right - pw, top), pw);
                    pic_rect = Rect::from_min_max(pos2(right - pw, top), pos2(right, bottom));
                }
                let narrow = Rect::from_min_max(outer.cursor().min, pos2(outer.max_rect().right() - if pics.is_empty() { 0.0 } else { pw + 14.0 }, f32::INFINITY));
                let mut inner = outer.new_child(egui::UiBuilder::new().max_rect(narrow).layout(*outer.layout()));
                let ui = &mut inner;
                ui.spacing_mut().item_spacing.y = 0.0;
                // оригінал
                // виділення, запам'ятоване до цього кадру: натиск у полі згортає виділення ще до нитки (Ctrl + тягти бере фразу саме звідси)
                let (src_before, tr_before) = (self.src_sel, self.tr_sel.clone());
                let learned = self.st.learned_threads(f, r, &self.draft);
                let mut src_at: Option<(egui::Pos2, std::sync::Arc<egui::Galley>)> = None;
                // для малювання ниток: галерея оригіналу в будь-якому вигляді (з піктограмами теж); для перетягування лишається `src_at`
                let mut src_show: Option<(egui::Pos2, std::sync::Arc<egui::Galley>)> = None;
                egui::Frame::new().fill(BG).stroke(Stroke::new(1.0_f32, LINE)).corner_radius(CornerRadius::same(8)).inner_margin(egui::Margin::symmetric(14, 12)).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    let src_text = self.st.source_of(f, r);
                    let marks = self.st.source_marks(f, r);
                    // оригінал — стандартне текстове поле лише для читання: виділення працює, як у решті інтерфейсу; виділене слово
                    // запам'ятовується для швидкого додавання терміна (Ctrl+G, меню)
                    let src_label_id = ui.id().with(("src-label", r));
                    let (resp, galley, gpos, icons, sel) = self.icon_source(ui, src_label_id, &src_text, &marks, (15.0, Some(15.0 * crate::gameview::LINE_RATIO)));
                    if !icons {
                        // виділення поля переписує запам'ятоване лише тоді, коли воно змінилось (інакше стерло б слово, вибране правим кліком)
                        let last_id = ui.id().with(("src-last-sel", f, r));
                        let last = ui.ctx().memory(|m| m.data.get_temp::<(bool, usize, usize)>(last_id));
                        let now = sel.map_or((false, 0, 0), |(a, b)| (true, a, b));
                        if resp.has_focus() && last != Some(now) {
                            self.src_sel = sel.map(|(a, b)| (f, r, a, b));
                            ui.ctx().memory_mut(|m| m.data.insert_temp(last_id, now));
                        }
                        // правий клік: меню терміна для виділеного чи, без виділення, для слова під вказівником
                        if resp.secondary_clicked() {
                            if let Some(p) = resp.interact_pointer_pos() {
                                let i = galley.cursor_from_pos(p - gpos).ccursor.index;
                                let inside = self.src_sel.is_some_and(|(sf, sr, a, b)| (sf, sr) == (f, r) && a < b && (a..b).contains(&i));
                                if !inside {
                                    self.src_sel = crate::terms_ui::word_around(&src_text, i).map(|(a, b)| (f, r, a, b));
                                }
                                if self.src_sel.is_some() {
                                    self.open_term_menu(p);
                                }
                            }
                        }
                        src_at = Some((gpos, galley.clone()));
                    }
                    src_show = Some((gpos, galley));
                    // продовження опису з примітки: гра дописує його до опису, тому воно в тій самій рамці під чітким пунктиром;
                    // переклад продовження правиться в полі перекладу, так само під пунктиром
                    if let Some((_, cont, _)) = self.st.note_continuation(f, r) {
                        ui.add_space(8.0);
                        dashed_divider(ui, 0.0);
                        ui.add_space(8.0);
                        // продовження — теж стандартне поле лише для читання, тож його виділяють так само, як оригінал
                        self.icon_source(ui, ui.id().with(("cont-label", r)), &cont, &[], (15.0, Some(15.0 * crate::gameview::LINE_RATIO)));
                    }
                });
                let cont_row = self.st.note_continuation(f, r).map(|(p, _, _)| p);
                let all_refs = self.st.references_of(f, r);
                // довідки: чипи мов у шапці оригіналу (наведення показує довідку, клік закріплює її тихим текстом під оригіналом)
                let ref_langs: Vec<String> = self.st.reference_langs().into_iter().filter(|l| !self.st.reference_hidden(l)).collect();
                for (lang, text) in all_refs.iter().filter(|(l, _)| self.st.reference_pinned(l) && !self.st.reference_hidden(l)) {
                    ui.add_space(6.0);
                    let cont = cont_row.and_then(|p| self.st.references_of(f, p).into_iter().find(|(l, _)| l == lang).map(|(_, t)| t)).filter(|t| !t.trim().is_empty());
                    ui.horizontal_top(|ui| {
                        ui.spacing_mut().item_spacing = vec2(0.0, 2.0);
                        let (lr, _) = ui.allocate_exact_size(vec2(28.0, 18.0), Sense::hover());
                        ui.painter().text(pos2(lr.left() + 2.0, lr.center().y), Align2::LEFT_CENTER, lang.to_uppercase(), ipw(11.0, 500), DIM);
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 2.0;
                            ui.add(egui::Label::new(RichText::new(text.replace('\n', " / ")).font(ip(13.0)).color(MUTE)).wrap());
                            // продовження опису з примітки в цій мові (якщо воно є) — тихим рядком нижче
                            if let Some(c) = &cont {
                                ui.add(egui::Label::new(RichText::new(c.replace('\n', " / ")).font(ip(13.0)).color(MUTE)).wrap());
                            }
                        });
                    });
                }
                ui.add_space(6.0);
                // Оригінал · EN [RU] [PL] ───▶ Переклад · UK
                let (hr, _) = ui.allocate_exact_size(vec2(ui.available_width(), 17.0), Sense::hover());
                let lg = spaced(ui, &format!("Оригінал · {sl}"), 12.0, MUTE, 0.04);
                let rg = spaced(ui, &format!("Переклад · {tl}"), 12.0, MUTE, 0.04);
                let (lw, rw) = (lg.size().x, rg.size().x);
                ui.painter().galley(pos2(hr.left(), hr.center().y - lg.size().y / 2.0), lg, MUTE);
                ui.painter().galley(pos2(hr.right() - rw, hr.center().y - rg.size().y / 2.0), rg, MUTE);
                // чипи довідкових мов праворуч від «Оригінал · EN»
                let mut cx = hr.left() + lw + 10.0;
                for code in &ref_langs {
                    let have = all_refs.iter().find(|(l, _)| l == code).map(|(_, t)| t.clone());
                    let pinned = self.st.reference_pinned(code);
                    let g = ui.painter().layout_no_wrap(code.to_uppercase(), ipw(11.5, 600), if pinned { TEXT } else if have.is_some() { MUTE } else { DIM });
                    let chip = Rect::from_min_size(pos2(cx, hr.center().y - 9.0), vec2(g.size().x + 16.0, 18.0));
                    let resp = ui.interact(chip, ui.id().with(("ref-chip", code.as_str())), Sense::click());
                    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, format!("Довідка {}: {}", code.to_uppercase(), if pinned { "відкріпити" } else { "закріпити" })));
                    let (fill, ring) = if pinned { (theme::over(PANEL, accent(), 0.18), accent_ring()) } else { (PANEL2, LINE) };
                    ui.painter().rect(chip, CornerRadius::same(9), if resp.hovered() { BTN_HOVER } else { fill }, Stroke::new(1.0_f32, ring), StrokeKind::Inside);
                    ui.painter().galley(pos2(chip.left() + 8.0, chip.center().y - g.size().y / 2.0), g, if pinned { TEXT } else { MUTE });
                    let cont_ref = cont_row.and_then(|p| self.st.references_of(f, p).into_iter().find(|(l, _)| l == code).map(|(_, t)| t)).filter(|t| !t.trim().is_empty());
                    let resp = resp.on_hover_ui(|ui| {
                        ui.set_max_width(420.0);
                        match &have {
                            Some(t) => {
                                ui.label(RichText::new(t).italics().font(ip(13.5)).color(SRC_TEXT));
                                if let Some(c) = &cont_ref {
                                    ui.add_space(4.0);
                                    ui.label(RichText::new(c).italics().font(ip(13.5)).color(SRC_TEXT));
                                }
                                ui.add_space(4.0);
                                ui.label(RichText::new(format!("{} зн. · клік закріплює під оригіналом", t.chars().count())).font(ip(11.0)).color(MUTE));
                            }
                            None => {
                                ui.label(RichText::new("Для цього рядка немає довідки цієї мови").font(ip(12.5)).color(MUTE));
                            }
                        }
                    });
                    if resp.clicked() {
                        self.st.toggle_reference_pin(code);
                    }
                    cx += chip.width() + 6.0;
                }
                if !self.st.reference_langs().is_empty() {
                    let sr = Rect::from_center_size(pos2(cx + 10.0, hr.center().y), vec2(20.0, 20.0));
                    let sresp = ui.interact(sr, ui.id().with("ref-manage"), Sense::click());
                    if sresp.hovered() {
                        ui.painter().rect_filled(sr, CornerRadius::same(R2), GHOST_HOVER);
                    }
                    icons::paint(ui, Rect::from_center_size(sr.center(), vec2(12.0, 12.0)), "sliders", if sresp.hovered() { TEXT } else { MUTE });
                    sresp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, "Керувати довідковими мовами"));
                    if sresp.on_hover_text("Керувати довідковими мовами: додати, оновити, прибрати").clicked() {
                        self.act_lang();
                    }
                    cx += 26.0;
                }
                // «</>»: де цей текст у коді гри (відкриває переглядач коду)
                {
                    let cr = Rect::from_center_size(pos2(cx + 10.0, hr.center().y), vec2(20.0, 20.0));
                    let cresp = ui.interact(cr, ui.id().with("code-view-btn"), Sense::click());
                    if cresp.hovered() {
                        ui.painter().rect_filled(cr, CornerRadius::same(R2), GHOST_HOVER);
                    }
                    icons::paint(ui, Rect::from_center_size(cr.center(), vec2(12.0, 12.0)), "code", if cresp.hovered() { TEXT } else { MUTE });
                    cresp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, "Показати в коді гри"));
                    if cresp.on_hover_text("Код гри: де цей текст зустрічається у файлах js (лише читання)").clicked() {
                        self.open_code_view_row(f, r);
                    }
                    cx += 26.0;
                }
                let (x0, x1) = (cx + 4.0, hr.right() - rw - 18.0);
                ui.painter().hline(x0..=x1.max(x0), hr.center().y, Stroke::new(1.0_f32, crate::theme::EDGE));
                ui.painter().add(egui::Shape::convex_polygon(vec![pos2(x1, hr.center().y - 3.5), pos2(x1 + 7.0, hr.center().y), pos2(x1, hr.center().y + 3.5)], crate::theme::EDGE, Stroke::NONE));
                ui.add_space(6.0);
                // примара порожнього рядка: підказка в полі (сірим), Tab вставляє
                let ghost = if self.draft.trim().is_empty() { self.st.ghost_of(f, r) } else { None };
                // поле перекладу: рамка 12, нижня панель 49
                let mut dst_at: Option<(egui::Pos2, std::sync::Arc<egui::Galley>)> = None;
                let mut dst_show: Option<(egui::Pos2, std::sync::Arc<egui::Galley>)> = None;
                let mut tr_te_id: Option<egui::Id> = None;
                // примара: поле стає пунктирною «пропозицією» (рамку малюємо штрихами після поля)
                // головний рядок копій: поле з рамкою кольору теми й куточком «★ ГОЛОВНИЙ» (видно, що це зразок для копій)
                let rep = self.st.copies_info(f, r);
                let (mut rep_fill, mut rep_act, mut rep_show) = (None::<bool>, None::<u8>, false);
                let field_stroke = if ghost.is_some() { Stroke::NONE } else { Stroke::new(1.0_f32, CARD_LINE) };
                let frame = egui::Frame::new().fill(BG).stroke(field_stroke).corner_radius(CornerRadius::same(CARD_R));
                // коди `\i[N]` у перекладі показуються піктограмами, поки поле не в фокусі й над ним немає вказівника (тоді видно код)
                let tr_id = ui.id().with(("tr-field", r));
                if self.thread_drag.is_some() || ui.input(|i| i.modifiers.command) {
                    // поки тягнеться нитка (чи затиснуто Ctrl, яким її починають), поле перекладу має позиції слів (у виді «як у грі» їх нема)
                    ui.ctx().memory_mut(|m| m.data.insert_temp(tr_id, true));
                }
                let tr_raw = ui.ctx().memory(|m| m.data.get_temp::<bool>(tr_id)).unwrap_or(false);
                let nbsp15 = ui.fonts(|f| f.glyph_width(&ip(15.0), '\u{a0}'));
                let draft_snap = self.draft.clone();
                let tr_view = if tr_raw || ghost.is_some() { crate::pictures::IconView::none(&draft_snap) } else { self.icon_view(ui.ctx(), &draft_snap, nbsp15) };
                let game_tr = if tr_raw || ghost.is_some() { None } else { self.game_field_job_for(&ui.ctx().clone(), &draft_snap, 15.0, Some((f, r))) };
                let (game_w15, game_lines) = (self.game_text_width(15.0), self.game_lines());
                let out = frame.show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    let game = game_tr.clone();
                    let mut lay = |ui: &egui::Ui, text: &str, wrap: f32| {
                        // поле не активне: рядок «як у грі» (шрифт, кольори, піктограми гри); активне — звичайний текст із кодами
                        if let (Some((job, _)), true) = (&game, text == draft_snap) {
                            let mut job = job.clone();
                            // у грі рядки ламаються по ширині вікна повідомлень, а не поля
                            job.wrap.max_width = wrap.min(game_w15);
                            return ui.fonts(|f| f.layout_job(job));
                        }
                        let shown = if !tr_view.is_empty() && text == draft_snap { tr_view.text.clone() } else { text.to_owned() };
                        // під час редагування рядки ламаються по тій самій ширині, що й «як у грі» (і в оригіналі), тож текст не перескакує при наведенні й фокусі
                        {
                            // `edit_job` сам бере шрифти, тож будуємо його поза замком `ui.fonts` (інакше взаємне блокування)
                            let job = edit_job(ui.ctx(), shown, wrap, game_w15);
                            ui.fonts(|f| f.layout_job(job))
                        }
                    };
                    let mut edit = egui::TextEdit::multiline(&mut self.draft).desired_rows(4).desired_width(f32::INFINITY).font(ip(15.0)).layouter(&mut lay).frame(false).margin(vec2(14.0, 12.0)).min_size(vec2(0.0, 120.0));
                    if let Some(g) = &ghost {
                        edit = edit.hint_text(RichText::new(&g.text).italics().font(ip(15.0)).color(GHOST_INK));
                    }
                    let decor = game_tr.as_ref().map(|_| crate::gameview::reserve_decor(ui.painter()));
                    let teo = edit.show(ui);
                    if let Some(d) = &decor {
                        crate::gameview::finish_decor(ui.painter(), d, &teo.galley, teo.galley_pos, 15.0, game_w15, Some(game_lines));
                    }
                    dst_show = Some((teo.galley_pos, teo.galley.clone()));
                    if let Some((_, slots)) = &game_tr {
                        crate::pictures::paint_icon_slots(ui.painter(), &teo.galley, teo.galley_pos, slots);
                    } else if !tr_view.is_empty() {
                        crate::pictures::paint_icon_slots(ui.painter(), &teo.galley, teo.galley_pos, &tr_view.slots);
                    } else {
                        dst_at = Some((teo.galley_pos, teo.galley.clone()));
                    }
                    // виділене в перекладі запам’ятовується: з ним працюють Ctrl+G і меню «Додати термін»
                    let sel = teo.cursor_range.filter(|c| c.primary.ccursor.index != c.secondary.ccursor.index).map(|c| {
                        let (a, b) = (c.primary.ccursor.index.min(c.secondary.ccursor.index), c.primary.ccursor.index.max(c.secondary.ccursor.index));
                        self.draft.chars().skip(a).take(b - a).collect::<String>()
                    });
                    if teo.response.has_focus() || sel.is_some() {
                        self.tr_sel = sel.filter(|s| !s.trim().is_empty()).map(|s| (f, r, s));
                    }
                    let te = teo.response;
                    tr_te_id = Some(te.id);
                    if te.secondary_clicked() {
                        if self.tr_sel.as_ref().is_none_or(|(tf, tr, _)| (*tf, *tr) != (f, r)) {
                            // без виділення — слово під вказівником
                            if let (Some(p), Some((gp, g))) = (te.interact_pointer_pos(), dst_at.as_ref()) {
                                let i = g.cursor_from_pos(p - *gp).ccursor.index;
                                if let Some((a, b)) = crate::terms_ui::word_around(&self.draft, i) {
                                    self.tr_sel = Some((f, r, self.draft.chars().skip(a).take(b - a).collect()));
                                }
                            }
                        }
                        if let Some(p) = te.interact_pointer_pos() {
                            self.open_term_menu(p);
                        }
                    }
                    te.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::TextEdit, true, "Переклад"));
                    let focused = te.has_focus();
                    ui.ctx().memory_mut(|m| m.data.insert_temp(tr_id, te.hovered() || focused));
                    // Tab у порожньому полі з примарою вставляє її (ще не збережено: надіслати чи правити далі)
                    if focused {
                        if let Some(g) = &ghost {
                            if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Tab)) {
                                self.draft = g.text.clone();
                            }
                        }
                    }
                    // переклад продовження опису з примітки (рядок `[N].note`): друге поле під пунктиром у тій самій картці
                    let mut cont_focus = false;
                    if let Some((pos, _, tgt)) = self.st.note_continuation(f, r) {
                        if self.cont_buf.as_ref().is_none_or(|b| (b.0, b.1) != (f, pos)) {
                            self.flush_cont();
                            self.cont_buf = Some((f, pos, tgt.clone(), tgt.clone()));
                        }
                        if let Some(b) = self.cont_buf.as_mut().filter(|b| b.2 == b.3 && b.2 != tgt) {
                            b.2 = tgt.clone();
                            b.3 = tgt;
                        }
                        ui.add_space(0.0);
                        dashed_divider(ui, 14.0);
                        let mut cur = self.cont_buf.as_mut().map(|b| std::mem::take(&mut b.3)).unwrap_or_default();
                        // той самий шрифт, розмір, міжрядковий інтервал і ширина переносу, що й у полі перекладу та в оригіналі
                        let ce = egui::TextEdit::multiline(&mut cur)
                            .id(ui.id().with(("cont-tr", f, pos)))
                            .desired_rows(2)
                            .desired_width(f32::INFINITY)
                            .font(ip(15.0))
                            .layouter(&mut lay)
                            .frame(false)
                            .margin(vec2(14.0, 10.0))
                            .hint_text(RichText::new("Переклад продовження опису").italics().font(crate::theme::game_font(ui.ctx(), 15.0)).color(GHOST_INK))
                            .show(ui);
                        ce.response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::TextEdit, true, "Переклад продовження опису"));
                        cont_focus = ce.response.has_focus();
                        if let Some(b) = self.cont_buf.as_mut() {
                            b.3 = cur;
                        }
                        if ce.response.lost_focus() {
                            self.flush_cont();
                        }
                    }
                    let (bar, _) = ui.allocate_exact_size(vec2(ui.available_width(), 49.0), Sense::hover());
                    let ring = theme::over(BG, accent(), 0.60);
                    let bar_fill = if ghost.is_some() { theme::over(BG, accent(), 0.12) } else { PANEL };
                    ui.painter().rect_filled(bar, CornerRadius { nw: 0, ne: 0, sw: CARD_R - 1, se: CARD_R - 1 }, bar_fill);
                    if ghost.is_some() {
                        ui.painter().extend(egui::Shape::dashed_line(&[bar.left_top(), bar.right_top()], Stroke::new(1.0_f32, ring), 5.0, 4.0));
                    } else {
                        ui.painter().hline(bar.x_range(), bar.top(), Stroke::new(1.0_f32, LINE));
                    }
                    let tr = Rect::from_center_size(pos2(bar.left() + CORNER_GAP + 16.0, bar.center().y), vec2(32.0, 32.0));
                    let mut take = false;
                    if let Some(g) = &ghost {
                        // нижня панель примари: пунктирна крапка, «Примара · як рядок 2» і кнопка «Прийняти» з клавішею Tab
                        let c = pos2(bar.left() + EDIT_PAD + 4.5, bar.center().y);
                        let cr: Vec<egui::Pos2> = (0..=24).map(|i| { let a = i as f32 / 24.0 * std::f32::consts::TAU; c + vec2(4.5 * a.cos(), 4.5 * a.sin()) }).collect();
                        ui.painter().extend(egui::Shape::dotted_line(&cr, accent_text(), 3.0, 0.7));
                        let tag = ui.painter().layout_no_wrap(format!("Підказка · {} · {}%", g.source_label(&self.st.file_names()[f]), g.trust()), ipw(12.5, 500), accent_text());
                        ui.painter().galley(pos2(bar.left() + EDIT_PAD + 9.0 + 8.0, bar.center().y - tag.size().y / 2.0), tag, accent_text());
                        let bt = ui.painter().layout_no_wrap("Прийняти".to_string(), ipw(12.5, 600), Color32::WHITE);
                        let kb = ui.painter().layout_no_wrap("Tab".to_string(), mp(11.0), Color32::from_rgb(0xd6, 0xf3, 0xef));
                        let bw = bt.size().x + kb.size().x + 12.0 + 12.0 + 12.0 + 8.0;
                        let right_edge = bar.right() - 90.0 - 8.0;
                        let br = Rect::from_min_size(pos2(right_edge - bw, bar.center().y - 14.0), vec2(bw, 28.0));
                        let bresp = ui.interact(br, ui.id().with("ghost-take"), Sense::click());
                        bresp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, "Прийняти підказку"));
                        ui.painter().rect_filled(br, CornerRadius::same(8), if bresp.hovered() { accent_hover() } else { accent_solid() });
                        ui.painter().galley(pos2(br.left() + 12.0, br.center().y - bt.size().y / 2.0), bt.clone(), Color32::WHITE);
                        let kr = Rect::from_min_size(pos2(br.left() + 12.0 + bt.size().x + 8.0, br.center().y - 9.0), vec2(kb.size().x + 12.0, 18.0));
                        ui.painter().rect_filled(kr, CornerRadius::same(crate::theme::R1), over_color(accent_solid(), Color32::BLACK, 0.35));
                        ui.painter().galley(pos2(kr.left() + 6.0, kr.center().y - kb.size().y / 2.0), kb, Color32::WHITE);
                        if bresp.on_hover_text("Вставити підказку в поле (те саме робить Tab у полі)").clicked() {
                            take = true;
                        }
                    } else {
                        let tresp = ui.interact(tr, ui.id().with("clear"), Sense::click());
                        if tresp.hovered() {
                            ui.painter().rect_filled(tr, CornerRadius::same(CORNER_R), GHOST_HOVER);
                        }
                        icons::paint(ui, Rect::from_center_size(tr.center(), vec2(15.0, 15.0)), "trash", if tresp.hovered() { TEXT } else { MUTE });
                        tresp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, "Очистити переклад"));
                        if tresp.on_hover_text("Очистити переклад").clicked() {
                            self.draft.clear();
                        }
                        if let Some(info) = &rep {
                            let (a, b, c) = self.repeats_group(ui, info, pos2(tr.right() + 6.0, bar.center().y), "rep");
                            rep_fill = rep_fill.or(a);
                            rep_act = rep_act.or(b);
                            rep_show |= c;
                        }
                    }
                    if take {
                        if let Some(g) = &ghost {
                            self.draft = g.text.clone();
                        }
                    }
                    // лічильник стовпчиком у рамці 40×35 (`#cnt2`): довжина перекладу (13, колір стану), риска 20×1, оригінал (12)
                    let (n, o) = (self.draft.chars().count(), src.chars().count());
                    let warn = o > 0 && n as f32 > o as f32 * 1.25;
                    let (ink, _) = if warn { (WARN, true) } else if n > 0 { (OK, false) } else { (DIM, false) };
                    let cy = bar.center().y + 0.5; // верхня межа панелі займає 1 px
                    // кнопка надсилання 32 заввишки; коли повторам є що отримати, на ній «➤ +5» (її кольором)
                    let spread = rep.as_ref().map(|i| i.fills + i.updates).filter(|n| *n > 0 && ghost.is_none() && self.st.link_mode() != transly_core::links::LinkMode::Off);
                    let sg = spread.map(|n| ui.painter().layout_no_wrap(format!("+{n}"), ipw(13.0, 700), Color32::WHITE));
                    let sw = match &sg { Some(g) => 12.0 + 16.0 + 8.0 + g.size().x + 12.0, None => 40.0 };
                    let sr = Rect::from_min_size(pos2(bar.right() - CORNER_GAP - sw, cy - 16.0), vec2(sw, 32.0));
                    // лічильник звичайним текстом «5 / 6» (без рамки): довжина перекладу кольору стану, довжина оригіналу сірим
                    let g1 = ui.painter().layout_no_wrap(n.to_string(), mp(13.0), ink);
                    let g2 = ui.painter().layout_no_wrap(format!(" / {o}"), mp(13.0), MUTE);
                    let cx = sr.left() - 10.0 - g1.size().x - g2.size().x;
                    ui.painter().galley(pos2(cx, cy - g1.size().y / 2.0), g1.clone(), ink);
                    ui.painter().galley(pos2(cx + g1.size().x, cy - g2.size().y / 2.0), g2, MUTE);
                    let sresp = ui.interact(sr, ui.id().with("send"), Sense::click());
                    let lit = self.lit(Pane::Centre);
                    ui.painter().rect_filled(sr, CornerRadius::same(CORNER_R), if lit { if sresp.hovered() { accent_hover() } else { accent_solid() } } else if sresp.hovered() { over_color(PANEL, Color32::WHITE, 0.22) } else { over_color(PANEL, Color32::WHITE, 0.15) });
                    if !lit {
                        ui.painter().rect_stroke(sr, CornerRadius::same(CORNER_R), Stroke::new(1.0_f32, SEL_RING_GRAY), StrokeKind::Inside);
                    }
                    let icon_c = if sg.is_some() { pos2(sr.left() + 12.0 + 8.0, sr.center().y) } else { sr.center() };
                    icons::paint(ui, Rect::from_center_size(icon_c, vec2(16.0, 16.0)), "send", if lit { Color32::WHITE } else { TEXT });
                    if let Some(g) = &sg {
                        ui.painter().galley(pos2(sr.left() + 12.0 + 16.0 + 8.0, sr.center().y - g.size().y / 2.0), g.clone(), if lit { Color32::WHITE } else { TEXT });
                    }
                    sresp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, "Надіслати на вичитку"));
                    if sresp.on_hover_text(if rep.as_ref().is_some_and(|i| i.fills + i.updates > 0) && self.st.link_mode() != transly_core::links::LinkMode::Off { "Надіслати на вичитку й поширити переклад на повтори (Ctrl+Enter)" } else { "Надіслати на вичитку (Ctrl+Enter)" }).clicked() {
                        self.message = match self.st.submit_and_spread(f, r, &self.draft) {
                            Ok(0) => "Надіслано".into(),
                            Ok(n) => format!("Надіслано · повтори оновлено: {n}"),
                            Err(e) => e,
                        };
                    }
                    focused || cont_focus
                });
                if ghost.is_some() {
                    dashed_round_rect(ui.painter(), out.response.rect.shrink(0.75), CARD_R as f32, Stroke::new(1.5_f32, theme::over(BG, accent(), 0.75)));
                }
                if out.inner {
                    ui.painter().rect_stroke(out.response.rect, CornerRadius::same(CARD_R), Stroke::new(1.0_f32, accent()), StrokeKind::Inside);
                }
                if let Some(id) = tr_te_id {
                    self.term_chips(ui, f, r, id, out.inner);
                }
                self.repeats_apply(f, r, rep_fill, rep_act, rep_show);
                // терміни глосарія в оригіналі (зелене підкреслення): наведення показує переклад із глосарія
                let mut hot_term: Option<String> = None;
                if let Some((sp, sg)) = &src_show {
                    let src_text = self.st.source_of(f, r);
                    let terms = self.st.terms();
                    let mut hovered_term: Option<(String, Rect)> = None;
                    for (k, (a, b, ti)) in self.st.source_marks(f, r).into_iter().enumerate() {
                        let Some(t) = terms.get(ti) else { continue };
                        for (j, rc) in word_rects_shown(&src_text, sg, *sp, (a, b)).iter().enumerate() {
                            if ui.interact(*rc, ui.id().with(("termtip", k, j)), Sense::hover()).hovered() {
                                hovered_term = Some((t.en.clone(), *rc));
                            }
                        }
                    }
                    if let Some((en, rc)) = hovered_term {
                        hot_term = Some(en.clone());
                        self.hover_term(ui.ctx(), &en, f, r, rc);
                    }
                }
                // термін у перекладі: лінія НАД словом того самого кольору, що й в оригіналі (колір акценту), нитка йде до неї; наведення на слово будь-де малює нитку.
                // Термін є в оригіналі, а в перекладі його нема: бурштинова розбіжність (рядок дій під полем)
                let mut term_conflicts: Vec<(String, String)> = Vec::new();
                if let (Some((sp, sg)), Some((dp, dg))) = (&src_show, &dst_show) {
                    let src_text = self.st.source_of(f, r);
                    let terms = self.st.terms();
                    for (k, (a, b, ti)) in self.st.source_marks(f, r).into_iter().enumerate() {
                        let Some(t) = terms.get(ti) else { continue };
                        let alt = t.alt.clone().unwrap_or_default();
                        let color = crate::term_color(ti);
                        let src_rects = word_rects_shown(&src_text, sg, *sp, (a, b));
                        let dst_rects: Vec<Rect> = transly_core::termmatch::term_ranges_in_target(&self.draft, &t.uk, &alt).into_iter().flat_map(|rg| word_rects_shown(&self.draft, dg, *dp, rg)).collect();
                        if dst_rects.is_empty() && !self.draft.trim().is_empty() {
                            // розбіжність: підкреслення слова в оригіналі стає бурштиновим
                            for rc in &src_rects {
                                ui.painter().hline(rc.x_range(), rc.bottom() - 1.0, Stroke::new(2.0_f32, WARN));
                            }
                            if !term_conflicts.iter().any(|(en, _)| en.eq_ignore_ascii_case(&t.en)) {
                                term_conflicts.push((t.en.clone(), t.uk.clone()));
                            }
                            continue;
                        }
                        for rc in &dst_rects {
                            ui.painter().hline(rc.x_range(), rc.top() + 1.5, Stroke::new(1.5_f32, color));
                        }
                        let mut hot_dst = false;
                        for (j, rc) in dst_rects.iter().enumerate() {
                            let resp = ui.interact(*rc, ui.id().with(("term-dst", k, j)), Sense::hover());
                            hot_dst |= resp.hovered();
                            resp.on_hover_text(format!("Глосарій: {} → {}", t.en, t.uk));
                        }
                        // нитка є лише для терміна, що вже є (і для розбіжності, коли слово є, але інакше): тиха, з завитушкою, трохи виразніша при наведенні
                        if let (Some(sa), Some(da)) = (src_rects.first(), dst_rects.first()) {
                            quiet_thread(ui.painter(), *sa, *da, color, hot_dst || hot_term.as_deref() == Some(t.en.as_str()));
                        }
                    }
                }
                // нова нитка рухом: Ctrl + натиснути слово чи виділену фразу в одному полі (оригінал чи переклад), потягти до слова чи виділеної фрази в іншому й відпустити —
                // відкривається «Додати термін» з парою. Ctrl + клік по виділенню, коли в іншому полі теж є виділення, зв'язує їх без перетягування.
                // Без Ctrl перетягування лишається звичайним виділенням тексту.
                if let (Some((sp, sg)), Some((dp, dg))) = (&src_at, &dst_at) {
                    let src_text = self.st.source_of(f, r);
                    let (down, pressed, pos, ctrl) = ui.input(|i| (i.pointer.primary_down(), i.pointer.primary_pressed(), i.pointer.interact_pos(), i.modifiers.command));
                    let src_box = Rect::from_min_size(*sp, sg.size()).expand2(vec2(4.0, 6.0));
                    let dst_box = Rect::from_min_size(*dp, dg.size()).expand2(vec2(4.0, 6.0));
                    let draft = self.draft.clone();
                    let src_range: Option<(usize, usize)> = src_before.filter(|(sf, sr, a, b)| (*sf, *sr) == (f, r) && a < b).map(|(_, _, a, b)| (a, b));
                    let tr_range: Option<(usize, usize)> = tr_before.as_ref().filter(|(tf, tr, _)| (*tf, *tr) == (f, r)).and_then(|(_, _, t)| {
                        let t = t.trim();
                        (!t.is_empty()).then(|| draft.find(t).map(|bi| (draft[..bi].chars().count(), draft[..bi].chars().count() + t.chars().count()))).flatten()
                    });
                    let galley_of = |side: u8| if side == 0 { (sg, *sp) } else { (dg, *dp) };
                    let text_of = |side: u8| if side == 0 { src_text.clone() } else { draft.clone() };
                    let range_of = |side: u8| if side == 0 { src_range } else { tr_range };
                    // фраза під точкою: виділення, якщо точка в ньому, інакше слово
                    let phrase_at = |side: u8, p: egui::Pos2| -> Option<(usize, usize)> {
                        let (g, o) = galley_of(side);
                        let i = g.cursor_from_pos(p - o).ccursor.index;
                        if let Some((a, b)) = range_of(side) {
                            if i >= a && i <= b {
                                return Some((a, b));
                            }
                        }
                        crate::terms_ui::word_around(&text_of(side), i)
                    };
                    let rects_of = |side: u8, (a, b): (usize, usize)| -> Vec<Rect> {
                        let (g, o) = galley_of(side);
                        galley_spans(g, a, b).into_iter().map(|(x0, x1, t, bt)| Rect::from_min_max(o + vec2(x0, t), o + vec2(x1, bt))).collect()
                    };
                    let anchor_of = |side: u8, rs: &[Rect]| rs.first().map(|rc| if side == 0 { pos2(rc.center().x, rc.bottom()) } else { pos2(rc.center().x, rc.top()) });
                    let boxes = [src_box, dst_box];
                    let slice = |side: u8, (a, b): (usize, usize)| text_of(side).chars().skip(a).take(b - a).collect::<String>().trim().to_string();
                    let origin_id = egui::Id::new("thread-origin");
                    if let (true, true, Some(p)) = (pressed, ctrl, pos) {
                        ui.ctx().memory_mut(|m| m.data.insert_temp(origin_id, p));
                        self.thread_drag = [0u8, 1].into_iter().find(|s| boxes[*s as usize].contains(p)).and_then(|s| phrase_at(s, p).map(|(a, b)| (f, r, s, a, b)));
                    }
                    let mut linked: Option<(String, String)> = None;
                    if let Some((df, dr, side, a, b)) = self.thread_drag {
                        let other = 1 - side;
                        if (df, dr) != (f, r) {
                            self.thread_drag = None;
                        } else if down {
                            // нитка з'являється, коли вказівник вийшов за межі свого поля (до того це Ctrl + клік)
                            if let Some(p) = pos.filter(|p| !boxes[side as usize].contains(*p)) {
                                let from = rects_of(side, (a, b));
                                if let Some(start) = anchor_of(side, &from) {
                                    thread_between(ui.painter(), start, p, crate::term_color(0), true);
                                }
                                for rc in &from {
                                    ui.painter().rect_filled(rc.expand(1.0), CornerRadius::same(3), accent().gamma_multiply(0.22));
                                }
                                // слово чи фраза під вказівником у протилежному полі підсвічується: тут нитка зав'яжеться
                                if boxes[other as usize].contains(p) {
                                    if let Some(tp) = phrase_at(other, p) {
                                        for rc in rects_of(other, tp) {
                                            ui.painter().rect_filled(rc.expand(1.0), CornerRadius::same(3), accent().gamma_multiply(0.35));
                                        }
                                    }
                                }
                                ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
                            }
                            ui.ctx().request_repaint();
                        } else {
                            self.thread_drag = None;
                            // «клік» — вказівник майже не зрушив: перетягування в межах свого поля зв'язку не робить
                            let origin = ui.ctx().memory(|m| m.data.get_temp::<egui::Pos2>(origin_id));
                            let is_click = pos.zip(origin).is_some_and(|(p, o)| (p - o).length() < 6.0);
                            let target = pos.and_then(|p| if boxes[other as usize].contains(p) { phrase_at(other, p) } else if is_click && boxes[side as usize].contains(p) { range_of(other) } else { None });
                            if let Some(t) = target {
                                let (mine, theirs) = (slice(side, (a, b)), slice(other, t));
                                linked = Some(if side == 0 { (mine, theirs) } else { (theirs, mine) });
                            }
                        }
                    } else if ctrl && !down {
                        // Ctrl натиснуто, у обох полях є виділення: показуємо, що вони зв'яжуться (Ctrl + клік по будь-якому з них)
                        if let (Some(sr), Some(tr)) = (src_range, tr_range) {
                            let (fs, ts) = (rects_of(0, sr), rects_of(1, tr));
                            if let (Some(sa), Some(ta)) = (anchor_of(0, &fs), anchor_of(1, &ts)) {
                                thread_between(ui.painter(), sa, ta, crate::term_color(0), false);
                                for rc in fs.iter().chain(&ts) {
                                    ui.painter().rect_filled(rc.expand(1.0), CornerRadius::same(3), accent().gamma_multiply(0.18));
                                }
                            }
                        }
                    }
                    if let Some((en, uk)) = linked.filter(|(en, uk)| !en.is_empty() && !uk.is_empty()) {
                        self.open_term_pop(en.to_lowercase(), uk.to_lowercase());
                    }
                } else if !ui.input(|i| i.pointer.primary_down()) {
                    self.thread_drag = None;
                }
                // вивчені пари (з автословника): тонка крапкова лінія під словом в оригіналі й під його відповідником у перекладі; наведення показує нитку між ними
                if let (Some((sp, sg)), Some((dp, dg))) = (&src_show, &dst_show) {
                    let thin = accent_text().gamma_multiply(0.85);
                    let src_text = self.st.source_of(f, r);
                    for (i, l) in learned.iter().enumerate() {
                        let srects = word_rects_shown(&src_text, sg, *sp, l.src);
                        let drects = l.dst.map(|d| word_rects_shown(&self.draft, dg, *dp, d)).unwrap_or_default();
                        dotted_under(ui.painter(), &srects, if l.dst.is_some() { thin } else { MUTE.gamma_multiply(0.7) });
                        dotted_over(ui.painter(), &drects, thin);
                        let tip = format!("{} → {} · вивчено з {} з {} рядків ({} %){}", l.en, l.uk, l.rows, l.of, (l.share * 100.0).round() as i64, if l.dst.is_none() { " · у перекладі цього слова нема" } else { "" });
                        let hot = srects.iter().chain(&drects).enumerate().any(|(k, rc)| {
                            let resp = ui.interact(*rc, ui.id().with(("lthread", i, k)), Sense::hover());
                            let h = resp.hovered();
                            resp.on_hover_text(tip.clone());
                            h
                        });
                        // припущення (сіре) без нитки: лише пунктирні лінії; наведення показує підказку
                        let _ = hot;
                        // кандидат у глосарій: слово, що вже багато разів перекладене однаково (і яке ще не термін), позначене крапкою; клік додає
                        if l.sure && l.rows >= crate::terms_ui::CANDIDATE_MIN_ROWS {
                            if let Some(w) = srects.last() {
                                let dot = Rect::from_center_size(pos2(w.right() + 1.0, w.top() + 3.0), vec2(12.0, 12.0));
                                let resp = ui.interact(dot, ui.id().with(("cand", i)), Sense::click());
                                ui.painter().circle_filled(dot.center(), if resp.hovered() { 4.0 } else { 3.0 }, accent());
                                resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, format!("Додати термін «{}» → «{}»", l.en, l.uk)));
                                if resp.on_hover_text(format!("«{}» у вас уже {} разів перекладено як «{}». Клік: додати до глосарія", l.en, l.rows, l.uk)).clicked() {
                                    self.open_term_pop(l.en.clone(), l.uk.clone());
                                }
                            }
                        }
                    }
                }

                // розбіжність із глосарієм: один рядок під полем, бурштиновий, без модальних вікон
                if !self.draft.trim().is_empty() && (!out.inner || st != RowStatus::Untranslated) {
                    let shown: Vec<(String, String)> = term_conflicts.iter().filter(|(en, _)| !self.guard_off.contains(&(f, r, format!("term:{en}"))) && !self.st.is_dismissed("guard", &format!("term:{en}"))).cloned().collect();
                    for (en, uk) in &shown {
                        let key = format!("term:{en}");
                        let (mut keep, mut never) = (false, false);
                        ui.add_space(8.0);
                        egui::Frame::new().fill(over_color(BG, WARN, 0.07)).stroke(Stroke::new(1.0_f32, WARN.gamma_multiply(0.5))).corner_radius(CornerRadius::same(8)).inner_margin(egui::Margin::symmetric(12, 9)).show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            let msg = format!("Розбіжність із глосарієм: «{en}» → «{uk}», а в перекладі такого слова нема.");
                            let r1 = ui.label(RichText::new(&msg).size(crate::theme::snap(12.5)).color(TEXT));
                            r1.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, true, msg.clone()));
                            ui.add_space(6.0);
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 6.0;
                                if plain_button(ui, "Лишити так").clicked() {
                                    keep = true;
                                }
                                if plain_button(ui, "Не питати про це слово").clicked() {
                                    never = true;
                                }
                            });
                        });
                        if keep {
                            self.guard_off.insert((f, r, key.clone()));
                        }
                        if never {
                            self.st.dismiss("guard", &key);
                        }
                    }
                }
                // сторож узгодженості: слово зазвичай перекладено певним словом, а тут його немає (під полем, не блокує нічого)
                if !self.draft.trim().is_empty() && (!out.inner || st != RowStatus::Untranslated) {
                    let mut seen = std::collections::HashSet::new();
                    let guard: Vec<&crate::state::LearnedView> = learned.iter().filter(|l| l.sure && l.dst.is_none() && !self.guard_off.contains(&(f, r, l.key.clone())) && !self.st.is_dismissed("guard", &l.key) && seen.insert(l.key.clone())).collect();
                    for l in guard {
                        let (mut keep, mut never) = (false, false);
                        ui.add_space(8.0);
                        egui::Frame::new().fill(over_color(BG, WARN, 0.07)).stroke(Stroke::new(1.0_f32, WARN.gamma_multiply(0.5))).corner_radius(CornerRadius::same(8)).inner_margin(egui::Margin::symmetric(12, 9)).show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            let msg = format!("У вас «{}» зазвичай «{}» ({} з {} рядків). У цьому перекладі такого слова немає.", l.en, l.uk, l.rows, l.of);
                            let r1 = ui.label(RichText::new(&msg).size(crate::theme::snap(12.5)).color(TEXT));
                            r1.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, true, msg.clone()));
                            ui.add_space(6.0);
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 6.0;
                                if plain_button(ui, "Лишити так").clicked() {
                                    keep = true;
                                }
                                if plain_button(ui, "Не питати про це слово").clicked() {
                                    never = true;
                                }
                            });
                        });
                        if keep {
                            self.guard_off.insert((f, r, l.key.clone()));
                        }
                        if never {
                            self.st.dismiss("guard", &l.key);
                        }
                    }
                }
                // примітки QA одразу під полем (помилку виправляють у полі, тож вона має бути поруч), далі повтори й внески
                let iss = self.st.issues(f, r, &self.draft);
                if !iss.is_empty() {
                    ui.add_space(12.0);
                    for (key, all) in qa_banners(ui, &iss) {
                        if all {
                            self.st.mute_issue_kind(&key);
                        } else {
                            self.st.ignore_issue(f, r, &key);
                        }
                    }
                }
                self.contributions_ui(ui, f, r);
                // область займає поля разом із стовпчиком картинок (він може бути довшим)
                let used = ui.min_rect().union(pic_rect);
                outer.allocate_rect(used, Sense::hover());
            });
        });
        scroll_fade(&fade_out, ui, BG);
    }
}
