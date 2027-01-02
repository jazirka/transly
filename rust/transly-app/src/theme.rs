//! Кольори й розміри старого інтерфейсу (`app/src/ui/theme.css`, `mockup/workspace.html`), перенесені як є.

#![allow(dead_code)] // палітра повна: частину кольорів використають наступні екрани

use eframe::egui::{self, Color32, CornerRadius, FontFamily, FontId, Stroke, TextStyle};

pub const BG: Color32 = Color32::from_rgb(0x1e, 0x1f, 0x22);
pub const PANEL: Color32 = Color32::from_rgb(0x2b, 0x2d, 0x30);
pub const PANEL2: Color32 = Color32::from_rgb(0x26, 0x28, 0x2b);
pub const LINE: Color32 = Color32::from_rgb(0x39, 0x3b, 0x40);
pub const LINE_SOFT: Color32 = Color32::from_rgb(0x2a, 0x2c, 0x30);
pub const TEXT: Color32 = Color32::from_rgb(0xdf, 0xe1, 0xe5);
pub const SRC_TEXT: Color32 = Color32::from_rgb(0xc8, 0xcc, 0xd3);
pub const MUTE: Color32 = Color32::from_rgb(0xa9, 0xae, 0xb6);
pub const DIM: Color32 = Color32::from_rgb(0x9a, 0xa1, 0xaa);
pub const OK: Color32 = Color32::from_rgb(0x5f, 0xb8, 0x65);
pub const WARN: Color32 = Color32::from_rgb(0xe5, 0xa0, 0x4b);
pub const BAD: Color32 = Color32::from_rgb(0xff, 0x71, 0x86);
pub const INFO: Color32 = Color32::from_rgb(0x56, 0xa8, 0xf5);
pub const VIOLET: Color32 = Color32::from_rgb(0xbc, 0x8e, 0xdf);
/// Рамка вікон і випадних меню (`#4a4d54` у вебі).
pub const EDGE: Color32 = Color32::from_rgb(0x4a, 0x4d, 0x54);
/// Заливка нейтральних позначок («таблеток») і міток.
pub const TAG_FILL: Color32 = Color32::from_rgb(0x34, 0x36, 0x3b);
/// Тло діалогових вікон.
pub const DIALOG_BG: Color32 = Color32::from_rgb(0x2b, 0x2d, 0x33);
/// Лінія-роздільник у меню.
pub const MENU_SEP: Color32 = Color32::from_rgb(0x43, 0x45, 0x4a);
/// Затемнення за модальними вікнами й тло перегляду картинок.
pub const SCRIM: Color32 = Color32::from_rgb(0x0b, 0x0c, 0x0e);
pub const BTN: Color32 = Color32::from_rgb(0x34, 0x36, 0x3a);
pub const BTN_HOVER: Color32 = Color32::from_rgb(0x3d, 0x40, 0x46);
pub const GHOST_HOVER: Color32 = Color32::from_rgb(0x39, 0x3b, 0x40);
pub const ZEBRA: Color32 = Color32::from_rgb(0x20, 0x22, 0x25);
pub const ROW_HOVER: Color32 = Color32::from_rgb(0x26, 0x28, 0x2c);
/// Єдина палітра станів рядка (крапки статусу, смуги виконання у файлах, сценах і верхній панелі): вичитано, надіслано, чернетка; неперекладений — без кольору (порожнє коло/доріжка).
pub const ST_APPROVED: Color32 = OK;
pub const ST_SENT: Color32 = INFO;
pub const ST_DRAFT: Color32 = WARN;
/// Порада QA (фіолетовий ромб «i»): гра запуститься, але текст можна покращити.
/// Пов'язана копія (бірюзовий квадрат).
pub const COPY: Color32 = Color32::from_rgb(0x3c, 0xc2, 0xb0);
pub const ADVICE: Color32 = Color32::from_rgb(0xb3, 0x92, 0xf0);
/// Доріжка смуги виконання: ледь темніша за фон списку (світла доріжка була зайвою).
pub const TRACK: Color32 = Color32::from_rgba_premultiplied(0, 0, 0, 70);
pub const FILTERS_BG: Color32 = Color32::from_rgb(0x22, 0x24, 0x27);
pub const TREE_HOVER: Color32 = Color32::from_rgb(0x34, 0x36, 0x3a);
/// Підвал єдиного вікна пошуку: світліший за підвал налаштувань (за вибором власника).
pub const SEARCH_FOOT: Color32 = Color32::from_rgb(0x34, 0x36, 0x3c);
pub const INPUT_BG: Color32 = Color32::from_rgb(0x17, 0x18, 0x1a);

/// Колір акценту береться з теми проєкту (відтінок від назви гри, `transly_core::theme`): як у старому застосунку.
#[derive(Clone, Copy)]
struct Palette {
    accent: Color32,
    solid: Color32,
    hi: Color32,
    text: Color32,
    ring: Color32,
    chip: Color32,
    sel: Color32,
    hue: u32,
}

fn hex_color(s: &str) -> Color32 {
    let v = u32::from_str_radix(s.trim_start_matches('#'), 16).unwrap_or(0x8b72e8);
    Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

pub fn over(base: Color32, top: Color32, a: f32) -> Color32 {
    let m = |b: u8, t: u8| (b as f32 * (1.0 - a) + t as f32 * a).round() as u8;
    Color32::from_rgb(m(base.r(), top.r()), m(base.g(), top.g()), m(base.b(), top.b()))
}

fn palette_of(hue: u32) -> Palette {
    let tk = transly_core::theme::theme_tokens(hue);
    let g = |k: &str| hex_color(tk.get(k).map_or("#8b72e8", |s| s.as_str()));
    let accent = g("--accent");
    Palette { accent, solid: g("--accent-solid"), hi: g("--accent-hi"), text: g("--accent-text"), ring: over(BG, accent, 0.5), chip: over(BG, accent, 0.16), sel: over(BG, accent, 0.30), hue }
}

static PAL: std::sync::RwLock<Option<Palette>> = std::sync::RwLock::new(None);

fn pal() -> Palette {
    if let Some(p) = *PAL.read().unwrap() {
        return p;
    }
    let p = palette_of(project_hue("Transly", None));
    *PAL.write().unwrap() = Some(p);
    p
}

/// Відтінок теми проєкту; повертає true, коли він змінився (тоді стиль треба застосувати знову).
pub fn set_hue(hue: u32) -> bool {
    if pal().hue == hue {
        return false;
    }
    *PAL.write().unwrap() = Some(palette_of(hue));
    true
}

pub fn accent() -> Color32 {
    pal().accent
}
/// Заповнена головна дія (кнопка «Надіслати»): така яскрава, як дозволяє білий текст на ній.
pub fn accent_solid() -> Color32 {
    pal().solid
}
pub fn accent_hover() -> Color32 {
    pal().hi
}
pub fn accent_text() -> Color32 {
    pal().text
}
pub fn accent_ring() -> Color32 {
    pal().ring
}
pub fn chip_on() -> Color32 {
    pal().chip
}
/// Вибраний рядок у вікні, де працюєш (відтінок теми).
pub fn sel_use() -> Color32 {
    pal().sel
}
/// Вибраний рядок у вікні, де зараз не працюєш: нейтральний сірий.
pub fn sel_soft() -> Color32 {
    over(BG, Color32::WHITE, 0.15)
}

/// Піврадіуси світіння вікна (`.ide` у вебі: еліпс 520×190 від верху вікна).
pub const GLOW_RADII: (f32, f32) = (520.0, 190.0);
/// Підсилення світіння проти веба (1,0 — рівно як CSS: пік .16). Власник: 1,0 «надто темне», а прозорі вершини (≈ .48) «надто яскраве й суцільне»; взято середнє.
pub const GLOW_GAIN: f32 = 1.6;

thread_local! {
    /// Центр світіння по горизонталі: у вебі `--gx` = середина аватара проєкту + 60 (запам'ятовується при малюванні аватара).
    static GLOW_X: std::cell::Cell<f32> = const { std::cell::Cell::new(105.0) };
}

pub fn set_glow_x(x: f32) {
    GLOW_X.with(|g| g.set(x));
}

/// Центр світіння: (x, верх вікна).
pub fn glow_center() -> (f32, f32) {
    (GLOW_X.with(std::cell::Cell::get), 0.0)
}

/// Прозорість світіння в точці `p`: .16 у центрі, .075 на 48 % радіуса, нуль на краю й далі (піксель за пікселем як градієнт CSS), помножена на `GLOW_GAIN`.
pub fn glow_alpha(p: egui::Pos2) -> f32 {
    let (cx, cy) = glow_center();
    let d = (((p.x - cx) / GLOW_RADII.0).powi(2) + ((p.y - cy).max(0.0) / GLOW_RADII.1).powi(2)).sqrt();
    let a = if d >= 1.0 {
        0.0
    } else if d <= 0.48 {
        0.16 + (0.075 - 0.16) * d / 0.48
    } else {
        0.075 * (1.0 - (d - 0.48) / 0.52)
    };
    a * GLOW_GAIN
}

/// Колір тла оболонки в точці `p` разом зі світінням.
pub fn ground_at(p: egui::Pos2) -> Color32 {
    over(GROUND, accent(), glow_alpha(p))
}

/// Заливка й кільце активної кнопки смужки поза картками: у робочому вікні — колір теми (`--use` 30 %, `--use-ring` 70 %), інакше біле 15 % і кільце 26 %
/// (`--on-bg`, `--on-ring`) — усе поверх тла разом зі світінням у точці `p`.
pub fn rail_colors(p: egui::Pos2, lit: bool) -> (Color32, Color32) {
    let g = ground_at(p);
    if lit {
        (over(g, accent(), 0.30), over(g, accent(), 0.70))
    } else {
        (over(g, Color32::WHITE, 0.15), over(g, Color32::WHITE, 0.26))
    }
}

/// Біле `a` поверх тла оболонки в точці `p` (стани наведення й вибору в верхній панелі: `--hv`, `--on-bg` у вебі). Непрозорий колір, пораховано з тлом у цій
/// точці, щоб над світінням воно було світліше за тло в будь-якому рендерері (прозоре біле різні бекенди змішують по-різному).
pub fn over_ground_at(p: egui::Pos2, a: f32) -> Color32 {
    over(ground_at(p), Color32::WHITE, a)
}

/// Тло оболонки між картками: трохи світліше за картки.
pub const GROUND: Color32 = Color32::from_rgb(0x25, 0x27, 0x2a);

/// Відтінок проєкту в застосунку: обраний вручну — як є; з назви — але без синього діапазону 196–235°, де акцент збігається з кольором
/// стану «надіслано» (рядок, виділений кольором теми, тоді не відрізнити від надісланого). Такі відтінки зсуваються на +45° (в 241–280°).
pub fn project_hue(name: &str, chosen: Option<&serde_json::Value>) -> u32 {
    let explicit = chosen.and_then(serde_json::Value::as_f64).is_some_and(|v| v.is_finite() && (0.0..360.0).contains(&v));
    let h = transly_core::theme::theme_hue(name, chosen);
    if !explicit && (196..=235).contains(&h) { h + 45 } else { h }
}

/// Шкала розмірів тексту: 11 підпис · 12 службовий · 13 основний · 14 поле · 16 заголовок/редактор. Усі розміри інтерфейсу
/// проходять через неї (`ip`, `ipw`, `mp`, `.size(..)`), тож змінити шкалу можна в одному місці. Більше 17 px (великі заголовки) не чіпається.
pub fn snap(size: f32) -> f32 {
    match size {
        s if s < 11.5 => 11.0,
        s if s < 12.25 => 12.0,
        s if s < 13.25 => 13.0,
        s if s < 14.5 => 14.0,
        s if s < 17.0 => 16.0,
        s => s,
    }
}

pub const R1: u8 = 4;
pub const R2: u8 = 8;
pub const R3: u8 = 12;

/// Вбудовані шрифти (SIL OFL, тексти ліцензій лежать поруч): Inter — інтерфейс, JetBrains Mono — ключі й числа.
fn install_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    fonts.font_data.insert("Inter".into(), std::sync::Arc::new(egui::FontData::from_static(include_bytes!("../assets/fonts/Inter.ttf"))));
    fonts.font_data.insert("JetBrainsMono".into(), std::sync::Arc::new(egui::FontData::from_static(include_bytes!("../assets/fonts/JetBrainsMono.ttf"))));
    fonts.font_data.insert("Inter-Medium".into(), std::sync::Arc::new(egui::FontData::from_static(include_bytes!("../assets/fonts/Inter-Medium.ttf"))));
    fonts.font_data.insert("Inter-SemiBold".into(), std::sync::Arc::new(egui::FontData::from_static(include_bytes!("../assets/fonts/Inter-SemiBold.ttf"))));
    // перші в черзі; типові лишаються запасними (символи, яких немає в Inter)
    fonts.families.entry(FontFamily::Proportional).or_default().insert(0, "Inter".into());
    fonts.families.entry(FontFamily::Monospace).or_default().insert(0, "JetBrainsMono".into());
    // ваги 500 і 600 (у вебі вони в іменах, заголовках, лічильниках); знаків, яких у підмножині немає, дошукується звичайний Inter
    let proportional = fonts.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    for (name, face) in [("InterMedium", "Inter-Medium"), ("InterSemiBold", "Inter-SemiBold")] {
        let mut chain = vec![face.to_string()];
        chain.extend(proportional.iter().cloned());
        fonts.families.insert(FontFamily::Name(name.into()), chain);
    }
    // шрифт самої гри (з її `fonts/gamefont.css`) для «Як у грі». Літери, яких у ньому нема (зазвичай кирилиця), гра (nw.js) бере з іншого шрифту:
    // з інших шрифтів своєї теки `fonts/` чи зі стандартного шрифту із засічками (Times New Roman у Windows). Порядок добору задає перекладач
    // (за замовчуванням спершу шрифти теки, потім системний). Запасним лишається Inter.
    let game = GAME_FONT.lock().ok().and_then(|g| g.clone());
    let extras = GAME_EXTRAS.lock().map(|g| g.clone()).unwrap_or_default();
    let system_first = SYSTEM_FIRST.load(std::sync::atomic::Ordering::Relaxed);
    let serif = system_serif();
    if game.is_some() || !extras.is_empty() || serif.is_some() {
        let mut chain: Vec<String> = Vec::new();
        if let Some(bytes) = game {
            fonts.font_data.insert("GameFont".into(), std::sync::Arc::new(egui::FontData::from_owned(bytes.as_ref().clone())));
            chain.push("GameFont".into());
        }
        let add_serif = |fonts: &mut egui::FontDefinitions, chain: &mut Vec<String>| {
            if let Some(bytes) = &serif {
                fonts.font_data.insert("GameSerif".into(), std::sync::Arc::new(egui::FontData::from_owned(bytes.as_ref().clone())));
                chain.push("GameSerif".into());
            }
        };
        if system_first {
            add_serif(&mut fonts, &mut chain);
        }
        for (i, (_, bytes)) in extras.iter().enumerate() {
            let id = format!("GameFont{}", i + 2);
            fonts.font_data.insert(id.clone(), std::sync::Arc::new(egui::FontData::from_owned(bytes.as_ref().clone())));
            chain.push(id);
        }
        if !system_first {
            add_serif(&mut fonts, &mut chain);
        }
        // окремі родини для порівняння на сторінці «Перенесення рядків»: кожен шрифт-кандидат сам (літери без нього лишаються Inter)
        if serif.is_some() {
            let mut one = vec!["GameSerif".to_string()];
            one.extend(proportional.iter().cloned());
            fonts.families.insert(FontFamily::Name("Compare-system".into()), one);
        }
        for i in 0..extras.len() {
            let mut one = vec![format!("GameFont{}", i + 2)];
            one.extend(proportional.iter().cloned());
            fonts.families.insert(FontFamily::Name(format!("Compare-{}", i + 2).into()), one);
        }
        chain.extend(proportional.iter().cloned());
        fonts.families.insert(FontFamily::Name("GameFont".into()), chain);
    }
    ctx.set_fonts(fonts);
}

/// Системний шрифт із засічками (Times New Roman або метрично рівний йому), прочитаний один раз; `None`, коли такого в системі немає.
fn system_serif() -> Option<std::sync::Arc<Vec<u8>>> {
    static SERIF: std::sync::OnceLock<Option<std::sync::Arc<Vec<u8>>>> = std::sync::OnceLock::new();
    SERIF
        .get_or_init(|| {
            let win = std::env::var("WINDIR").unwrap_or_else(|_| "C:\\Windows".into());
            let candidates = [
                format!("{win}\\Fonts\\times.ttf"),
                "/System/Library/Fonts/Supplemental/Times New Roman.ttf".to_string(),
                "/usr/share/fonts/truetype/msttcorefonts/Times_New_Roman.ttf".to_string(),
                "/usr/share/fonts/truetype/liberation/LiberationSerif-Regular.ttf".to_string(),
                "/usr/share/fonts/truetype/liberation2/LiberationSerif-Regular.ttf".to_string(),
                "/usr/share/fonts/truetype/dejavu/DejaVuSerif.ttf".to_string(),
            ];
            candidates.iter().find_map(|p| std::fs::read(p).ok()).map(std::sync::Arc::new)
        })
        .clone()
}

#[cfg(test)]
pub fn system_serif_for_tests() -> Option<std::sync::Arc<Vec<u8>>> {
    system_serif()
}

/// Байти шрифту поточної гри (TTF/OTF); `None` — гра свого шрифту не дала.
static GAME_FONT: std::sync::Mutex<Option<std::sync::Arc<Vec<u8>>>> = std::sync::Mutex::new(None);

/// Інші шрифти теки `fonts/` гри для літер, яких нема в головному: (назва файлу, байти) у порядку добору.
static GAME_EXTRAS: std::sync::Mutex<Vec<(String, std::sync::Arc<Vec<u8>>)>> = std::sync::Mutex::new(Vec::new());
/// Системний шрифт із засічками стоїть перед шрифтами теки (за замовчуванням після них).
static SYSTEM_FIRST: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Ставить (чи знімає) шрифт гри; нові шрифти egui застосує з наступного кадру.
pub fn set_game_font(ctx: &egui::Context, bytes: Option<Vec<u8>>) {
    set_game_fonts(ctx, bytes, Vec::new(), false);
}

/// Головний шрифт гри, шрифти для літер, яких у ньому нема, і чи ставити системний шрифт із засічками перед ними.
pub fn set_game_fonts(ctx: &egui::Context, main: Option<Vec<u8>>, extras: Vec<(String, std::sync::Arc<Vec<u8>>)>, system_first: bool) {
    if let Ok(mut g) = GAME_FONT.lock() {
        *g = main.map(std::sync::Arc::new);
    }
    if let Ok(mut g) = GAME_EXTRAS.lock() {
        *g = extras;
    }
    SYSTEM_FIRST.store(system_first, std::sync::atomic::Ordering::Relaxed);
    install_fonts(ctx);
}

/// Шрифти-кандидати для порівняння: (підпис, родина): системний із засічками й кожен шрифт теки `fonts/` гри. Застосовуються з наступного кадру після встановлення шрифтів.
pub fn comparison_families() -> Vec<(String, FontFamily)> {
    let mut out = Vec::new();
    if system_serif().is_some() {
        out.push(("Системний із засічками (Times New Roman у Windows)".to_string(), FontFamily::Name("Compare-system".into())));
    }
    if let Ok(extras) = GAME_EXTRAS.lock() {
        for (i, (name, _)) in extras.iter().enumerate() {
            out.push((name.clone(), FontFamily::Name(format!("Compare-{}", i + 2).into())));
        }
    }
    out
}

/// Шрифт тексту гри заданого розміру: власний шрифт гри, коли його встановлено, інакше шрифт інтерфейсу.
pub fn game_font(ctx: &egui::Context, size: f32) -> FontId {
    let has = ctx.fonts(|f| f.families().contains(&FontFamily::Name("GameFont".into())));
    if has { FontId::new(size, FontFamily::Name("GameFont".into())) } else { FontId::proportional(snap(size)) }
}

thread_local! {
    /// Чи вже прив'язані до шрифтів сімейства ваг (egui застосовує нові шрифти з наступного проходу; у застосунку вони стоять до першого кадру).
    static WEIGHTS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// На початку кадру: з'ясовує, чи можна малювати ваги 500/600 (інакше `ipw` повертає звичайний шрифт, а не панікує).
pub fn sync_weights(ctx: &egui::Context) {
    let ok = ctx.fonts(|f| f.families().contains(&FontFamily::Name("InterSemiBold".into())));
    let was = WEIGHTS.with(|w| w.replace(ok));
    if ok && !was {
        // заголовок діалогу — 15 px середньої ваги (`.dlg-h h2`)
        ctx.style_mut(|s| {
            s.text_styles.insert(TextStyle::Heading, FontId::new(15.0, FontFamily::Name("InterMedium".into())));
        });
    }
}

pub fn weights_ready() -> bool {
    WEIGHTS.with(std::cell::Cell::get)
}

pub fn apply(ctx: &egui::Context) {
    install_fonts(ctx);
    egui_extras::install_image_loaders(ctx);
    apply_style(ctx);
}

/// Кольори й розміри; викликається знову, коли тема проєкту змінила акцент.
pub fn apply_style(ctx: &egui::Context) {
    let mut v = egui::Visuals::dark();
    v.panel_fill = GROUND;
    v.window_fill = PANEL;
    v.extreme_bg_color = BG;
    v.faint_bg_color = ZEBRA;
    v.override_text_color = Some(TEXT);
    // вміст списку, що гортається, обрізається точно по краю списку (за замовчуванням egui лишає 3 px, і рядок виступає на рамку картки)
    v.clip_rect_margin = 0.0;
    v.selection.bg_fill = sel_use();
    v.selection.stroke = Stroke::new(1.0_f32, accent());
    v.hyperlink_color = Color32::from_rgb(0x8f, 0xb2, 0xf7);
    let r = CornerRadius::same(R2);
    for w in [&mut v.widgets.noninteractive, &mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active, &mut v.widgets.open] {
        w.corner_radius = r;
    }
    v.window_stroke = Stroke::new(1.0_f32, Color32::from_rgb(0x43, 0x45, 0x4a));
    v.window_corner_radius = CornerRadius::same(R3);
    v.menu_corner_radius = CornerRadius::same(R3);
    v.popup_shadow = egui::epaint::Shadow { offset: [0, 14], blur: 40, spread: 0, color: Color32::from_black_alpha(140) };
    v.window_shadow = egui::epaint::Shadow { offset: [0, 24], blur: 70, spread: 0, color: Color32::from_black_alpha(153) };
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, LINE);
    v.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, TEXT);
    v.widgets.inactive.bg_fill = BTN;
    v.widgets.inactive.weak_bg_fill = BTN;
    v.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, LINE);
    v.widgets.hovered.bg_fill = BTN_HOVER;
    v.widgets.hovered.weak_bg_fill = BTN_HOVER;
    v.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, LINE);
    v.widgets.active.bg_fill = BTN_HOVER;
    v.widgets.active.weak_bg_fill = BTN_HOVER;
    ctx.set_visuals(v);
    let mut st = (*ctx.style()).clone();
    st.spacing.item_spacing = egui::vec2(8.0, 6.0);
    st.spacing.button_padding = egui::vec2(11.0, 4.0);
    // усі кнопки (звичайні, головні, тихі) мають однакову висоту 28; у меню — 32 (там свої рядки)
    st.spacing.interact_size.y = 28.0;
    st.text_styles.insert(TextStyle::Body, FontId::new(12.5, FontFamily::Proportional));
    st.text_styles.insert(TextStyle::Button, FontId::new(12.5, FontFamily::Proportional));
    st.text_styles.insert(TextStyle::Small, FontId::new(11.0, FontFamily::Proportional));
    st.text_styles.insert(TextStyle::Heading, FontId::new(15.0, FontFamily::Proportional));
    st.text_styles.insert(TextStyle::Monospace, FontId::new(11.0, FontFamily::Monospace));
    // єдиний вигляд смуг гортання: тонка смуга, що видна, коли є що гортати, розширюється при наведенні й не накриває вміст (під неї лишається місце)
    st.spacing.scroll = scroll_style(0);
    // підказки при наведенні з'являються майже одразу (за замовчуванням 0,5 с: здається, що нічого не відбувається)
    st.interaction.tooltip_delay = 0.12;
    ctx.set_style(st);
    // колесо миші: один «клік» гортає приблизно на півтора рядки таблиці (за замовчуванням 40 px — майже непомітно)
    ctx.options_mut(|o| o.line_scroll_speed = SCROLL_LINE_PX);
}

/// Скільки пікселів гортає один «клік» колеса миші.
pub const SCROLL_LINE_PX: f32 = 64.0;

/// Виділений пункт списку (суцільний колір: біле 15 % на тлі картки).
pub const SEL_GRAY_UI: Color32 = Color32::from_rgb(64, 64, 67);

/// Підказка в порожньому полі: приглушена, щоб її не плутали з уже введеним текстом
/// (`override_text_color` робить звичайні підказки такими ж яскравими, як текст).
pub fn hint(s: &str) -> egui::RichText {
    egui::RichText::new(s).color(DIM)
}

/// Вигляд смуг гортання (бігунок «скляний з ручкою»): постійна ширина 8 px, напівпрозора біла заливка, що яскравішає при наведенні й
/// перетягуванні; три риски-«ручку» домальовує `scroll_fade` (див. `paint_thumb_grip`). Смуга не накриває вміст: під неї лишається місце.
pub fn scroll_style(_var: u8) -> egui::style::ScrollStyle {
    egui::style::ScrollStyle {
        // плаваюча смуга: поки вказівник не над областю, бігунок тонкий (3 px) і ледь помітний; над областю — яскравіший; біля самої смуги розгортається до 8 px з рисками-«ручкою» (їх малює вбудована копія egui)
        floating: true,
        bar_width: THUMB_W,
        handle_min_length: 32.0,
        bar_inner_margin: 0.0,
        bar_outer_margin: 3.0,
        floating_width: 3.0,
        // місце під смугу лишається завжди: вміст не накривається, і ширина не стрибає, коли бігунок розгортається
        floating_allocated_width: THUMB_W + 1.0,
        foreground_color: true,
        dormant_background_opacity: 0.0,
        active_background_opacity: 0.0,
        interact_background_opacity: 0.0,
        dormant_handle_opacity: 0.6,
        active_handle_opacity: 0.6,
        interact_handle_opacity: 0.6,
    }
}

/// Ширина бігунка смуги гортання й відступ від вмісту.
pub const THUMB_W: f32 = 8.0;
pub const THUMB_GAP: f32 = 2.0;

/// Закруглений прямокутник із горизонтальним градієнтом від `left` до `right` (шапки підказок: колір стану зліва згасає вправо).
pub fn paint_gradient_pill(p: &eframe::egui::Painter, r: eframe::egui::Rect, radius: eframe::egui::CornerRadius, left: Color32, right: Color32) {
    use eframe::egui::epaint::{Mesh, Vertex, WHITE_UV};
    use eframe::egui::{pos2, Pos2, Shape};
    let rad = radius.nw as f32;
    // контур із дугами в кутах
    let mut pts: Vec<Pos2> = Vec::new();
    let corners = [(r.right() - rad, r.top() + rad, -std::f32::consts::FRAC_PI_2), (r.right() - rad, r.bottom() - rad, 0.0), (r.left() + rad, r.bottom() - rad, std::f32::consts::FRAC_PI_2), (r.left() + rad, r.top() + rad, std::f32::consts::PI)];
    for (cx, cy, a0) in corners {
        for k in 0..=6 {
            let a = a0 + std::f32::consts::FRAC_PI_2 * k as f32 / 6.0;
            pts.push(pos2(cx + rad * a.cos(), cy + rad * a.sin()));
        }
    }
    let mix = |t: f32| {
        let f = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * t).round() as u8;
        Color32::from_rgba_premultiplied(f(left.r(), right.r()), f(left.g(), right.g()), f(left.b(), right.b()), 255)
    };
    let mut mesh = Mesh::default();
    let center = r.center();
    mesh.vertices.push(Vertex { pos: center, uv: WHITE_UV, color: mix(0.5) });
    for q in &pts {
        mesh.vertices.push(Vertex { pos: *q, uv: WHITE_UV, color: mix(((q.x - r.left()) / r.width()).clamp(0.0, 1.0)) });
    }
    let n = pts.len() as u32;
    for i in 0..n {
        mesh.indices.extend([0, 1 + i, 1 + (i + 1) % n]);
    }
    p.add(Shape::mesh(mesh));
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Світіння, як градієнт у вебі (`merge.css`): .16 у центрі, .075 на 48 % радіуса, нуль на краю й поза еліпсом.
    #[test]
    fn the_glow_follows_the_css_gradient_stops() {
        let (cx, cy) = glow_center();
        let (rx, ry) = GLOW_RADII;
        assert!((glow_alpha(egui::pos2(cx, cy)) - 0.16 * GLOW_GAIN).abs() < 1e-6);
        assert!((glow_alpha(egui::pos2(cx + rx * 0.48, cy)) - 0.075 * GLOW_GAIN).abs() < 1e-5);
        assert!((glow_alpha(egui::pos2(cx, cy + ry * 0.48)) - 0.075 * GLOW_GAIN).abs() < 1e-5);
        // центр рухається разом з аватаром проєкту
        set_glow_x(149.0);
        assert_eq!(glow_center(), (149.0, 0.0));
        set_glow_x(105.0);
        assert_eq!(glow_alpha(egui::pos2(cx + rx, cy)), 0.0);
        assert_eq!(glow_alpha(egui::pos2(cx, cy + ry + 5.0)), 0.0);
        assert_eq!(ground_at(egui::pos2(900.0, 300.0)), GROUND);
        // біле поверх світіння світліше за саме світіння
        let p = egui::pos2(cx, 10.0);
        assert!(over_ground_at(p, 0.07).g() > ground_at(p).g());
    }
}
