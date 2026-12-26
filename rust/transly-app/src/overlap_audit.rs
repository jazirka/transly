//! Глобальна перевірка «елементи налазять один на одного»: проходить екрани, режими, діалоги й розміри вікна, збирає все, що застосунок
//! намалював за кадр (`ctx.graphics`), і шукає геометричні зіткнення. Запуск: `cargo test -p transly-app overlap_audit -- --ignored --nocapture`.
//!
//! Що вважається зіткненням (в одному шарі, у видимій після обрізання частині):
//! 1. **текст × текст**: два написи перетинаються;
//! 2. **заливка × заливка**: дві помітні заливки перетинаються лише частково (одна не лежить цілком усередині іншої), напр. бігунок і таблетка;
//! 3. **заливка зверху частково закриває текст** (напис напівзакритий);
//! 4. **напис обрізано** рамкою обрізання посеред літер;
//! 5. **виліт за вікно**: видимий напис або заливка виходять за межі вікна.

use super::*;
use egui::epaint::Shape;
use egui::Rect;
use egui_kittest::kittest::Queryable;
use egui_kittest::Harness;
use std::collections::BTreeSet;

static LAST: std::sync::Mutex<Vec<(String, Vec<Item>)>> = std::sync::Mutex::new(Vec::new());

#[derive(Clone, Debug)]
enum Kind {
    Text(String),
    Fill(u8),
}

#[derive(Clone, Debug)]
struct Item {
    kind: Kind,
    /// видимий (після обрізання) прямокутник
    vis: Rect,
    /// повний прямокутник до обрізання
    full: Rect,
}

fn flatten(shape: &Shape, clip: Rect, out: &mut Vec<Item>) {
    match shape {
        Shape::Vec(v) => {
            for s in v {
                flatten(s, clip, out);
            }
        }
        Shape::Text(t) => {
            let s = t.galley.text();
            if s.trim().is_empty() {
                return;
            }
            let full = t.galley.rect.translate(t.pos.to_vec2());
            let vis = full.intersect(clip);
            if vis.width() > 0.0 && vis.height() > 0.0 {
                out.push(Item { kind: Kind::Text(s.to_string()), vis, full });
            }
        }
        Shape::Rect(r) if r.fill.a() >= 30 && r.blur_width <= 0.0 => {
            let vis = r.rect.intersect(clip);
            if vis.width() > 0.0 && vis.height() > 0.0 {
                out.push(Item { kind: Kind::Fill(r.fill.a()), vis, full: r.rect });
            }
        }
        _ => {}
    }
}

/// Усе намальоване за поточний кадр, по шарах.
fn collect(ctx: &egui::Context) -> Vec<(String, Vec<Item>)> {
    let ids: Vec<egui::LayerId> = ctx.memory(|m| m.layer_ids().collect());
    let mut res = Vec::new();
    for id in ids {
        let items = ctx.graphics(|g| {
            let mut out = Vec::new();
            if let Some(list) = g.get(id) {
                for cs in list.all_entries() {
                    flatten(&cs.shape, cs.clip_rect, &mut out);
                }
            }
            out
        });
        if !items.is_empty() {
            res.push((format!("{:?}", id.order) + ":" + &id.short_debug_format(), items));
        }
    }
    res
}

/// Таблетка перемикача сторінок («‹ 1 / 3 ›», 122×31): рядки списку навмисно йдуть під неї й розчиняються затіненням, тому зіткненням це не вважається.
fn pager_pill(items: &[Item]) -> Option<Rect> {
    items.iter().find(|i| matches!(i.kind, Kind::Fill(_)) && (i.vis.width() - 122.0).abs() < 1.0 && (i.vis.height() - 31.0).abs() < 1.0).map(|i| i.vis)
}

fn area(r: Rect) -> f32 {
    r.width().max(0.0) * r.height().max(0.0)
}

fn contains(a: Rect, b: Rect, tol: f32) -> bool {
    a.min.x <= b.min.x + tol && a.min.y <= b.min.y + tol && a.max.x >= b.max.x - tol && a.max.y >= b.max.y - tol
}

fn short(s: &str) -> String {
    let t: String = s.chars().take(28).collect();
    t.replace('\n', "⏎")
}

fn analyze(layers: &[(String, Vec<Item>)], screen: Rect, state: &str, found: &mut BTreeSet<String>) {
    for (layer, items) in layers {
        // фонові смуги й картки на пів вікна не беремо: вони накривають усе й нічого не означають
        let big = |r: Rect| area(r) > 0.35 * area(screen);
        let n = items.len().min(2500);
        let pill = pager_pill(items);
        for i in 0..n {
            let a = &items[i];
            // 5. виліт за вікно (з допуском на тінь і рамки)
            if let Kind::Text(t) = &a.kind {
                if a.vis.min.x < screen.min.x - 1.0 || a.vis.min.y < screen.min.y - 1.0 || a.vis.max.x > screen.max.x + 1.0 || a.vis.max.y > screen.max.y + 1.0 {
                    found.insert(format!("[{state}] ВИЛІТ за вікно: «{}» {:?}", short(t), a.vis));
                }
                // 4. напис обрізано посеред літер: видима ширина менша за повну
                if a.vis.width() < a.full.width() - 1.5 && a.vis.width() > 2.0 && !layer.starts_with("Background") {
                    found.insert(format!("[{state}] ОБРІЗАНО: «{}» видно {:.0} із {:.0} px", short(t), a.vis.width(), a.full.width()));
                }
            }
            for b in items.iter().take(n).skip(i + 1) {
                let inter = a.vis.intersect(b.vis);
                if inter.width() <= 0.0 || inter.height() <= 0.0 {
                    continue;
                }
                if pill.is_some_and(|p| p.intersects(a.vis) || p.intersects(b.vis)) {
                    continue;
                }
                match (&a.kind, &b.kind) {
                    (Kind::Text(x), Kind::Text(y)) => {
                        // напис, намальований двічі в тому самому місці (тінь, жирність), не рахуємо
                        // (контур літер гри — вісім копій того самого тексту зі зсувом до ≈2 px — теж не зіткнення)
                        let gap = (a.full.min - b.full.min).length();
                        let same = gap < 1.5 || (x == y && gap < 3.0);
                        // напис, цілком закритий непрозорою заливкою зверху, не видно: це не зіткнення
                        if covered_frac(items, i) >= 0.9 {
                            continue;
                        }
                        if !same && inter.width() > 3.0 && inter.height() > 4.0 {
                            found.insert(format!("[{state}] ТЕКСТ×ТЕКСТ: «{}» і «{}» ({:.0}×{:.0} px)", short(x), short(y), inter.width(), inter.height()));
                        }
                    }
                    (Kind::Fill(_), Kind::Fill(_)) => {
                        if big(a.vis) || big(b.vis) || area(inter) < 24.0 || inter.width() < 3.0 || inter.height() < 3.0 {
                            continue;
                        }
                        // значок-лічильник на піктограмі верхньої панелі (дзвінок із «2») налазить на неї навмисно
                        if a.vis.min.y < 40.0 && a.vis.width() <= 18.0 && b.vis.width() <= 18.0 {
                            continue;
                        }
                        // вузька смужка-акцент на краю широкої картки (ліва кромка повідомлення)
                        if (a.vis.min.x - b.vis.min.x).abs() < 4.0 && (a.vis.width() < 16.0 || b.vis.width() < 16.0) {
                            continue;
                        }
                        // тінь вікна: така сама заливка, зсунута вниз
                        if (a.vis.size() - b.vis.size()).length() < 1.0 {
                            continue;
                        }
                        if !contains(a.vis, b.vis, 1.5) && !contains(b.vis, a.vis, 1.5) {
                            found.insert(format!("[{state}] ЗАЛИВКА×ЗАЛИВКА: {:?} і {:?} перетин {:.0}×{:.0}", a.vis, b.vis, inter.width(), inter.height()));
                        }
                    }
                    // заливка × текст перевіряється нижче, по об'єднанню всіх заливок, що лежать зверху
                    _ => {}
                }
            }
        }
    }
}

/// Частка видимого прямокутника напису, закрита зверху непрозорими заливками (разом).
fn covered_frac(items: &[Item], i: usize) -> f32 {
    let t = &items[i];
    let covers: Vec<Rect> = items[i + 1..].iter().filter(|f| matches!(f.kind, Kind::Fill(a) if a >= 200) && f.vis.intersects(t.vis)).map(|f| f.vis).collect();
    if covers.is_empty() {
        return 0.0;
    }
    let (nx, ny) = (16usize, 4usize);
    let mut hit = 0usize;
    for ix in 0..nx {
        for iy in 0..ny {
            let p = egui::pos2(t.vis.min.x + t.vis.width() * (ix as f32 + 0.5) / nx as f32, t.vis.min.y + t.vis.height() * (iy as f32 + 0.5) / ny as f32);
            if covers.iter().any(|c| c.contains(p)) {
                hit += 1;
            }
        }
    }
    hit as f32 / (nx * ny) as f32
}

/// Напис, який зверху частково закрито непрозорими заливками (разом): видно лише шматок літер.
fn covered_text(layers: &[(String, Vec<Item>)], screen: Rect, state: &str, found: &mut BTreeSet<String>) {
    for (_, items) in layers {
        let pill = pager_pill(items);
        for (i, t) in items.iter().enumerate() {
            let Kind::Text(txt) = &t.kind else { continue };
            if pill.is_some_and(|p| p.intersects(t.vis)) {
                continue;
            }
            let covers: Vec<Rect> = items[i + 1..].iter().filter(|f| matches!(f.kind, Kind::Fill(a) if a >= 200) && area(f.vis) < 0.35 * area(screen) && f.vis.intersects(t.vis)).map(|f| f.vis).collect();
            if covers.is_empty() {
                continue;
            }
            let (nx, ny) = (16usize, 4usize);
            let mut hit = 0usize;
            for ix in 0..nx {
                for iy in 0..ny {
                    let p = egui::pos2(t.vis.min.x + t.vis.width() * (ix as f32 + 0.5) / nx as f32, t.vis.min.y + t.vis.height() * (iy as f32 + 0.5) / ny as f32);
                    if covers.iter().any(|c| c.contains(p)) {
                        hit += 1;
                    }
                }
            }
            let frac = hit as f32 / (nx * ny) as f32;
            if frac > 0.1 && frac < 0.9 {
                found.insert(format!("[{state}] ЗАЛИВКА ЗАКРИВАЄ ТЕКСТ: «{}» закрито на {:.0} %", short(txt), frac * 100.0));
            }
        }
    }
}

fn mk_game(tag: &str) -> std::path::PathBuf {
    let base = std::env::temp_dir().join(format!("transly-audit-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let data = base.join("A Very Long Game Folder Name For Testing").join("data");
    std::fs::create_dir_all(&data).unwrap();
    let long = "The old village elder, who had lived there for more than eighty winters, slowly took his heavy woollen cloak off and carefully placed it over the back of the wooden chair beside the fire";
    let items: Vec<String> = (1..=120).map(|i| format!(r#"{{"id":{i},"name":"Extraordinarily long item name number {i} of the royal armoury","description":"{long} ({i})","note":""}}"#)).collect();
    std::fs::write(data.join("Items.json"), format!("[null,{}]", items.join(","))).unwrap();
    let acts: Vec<String> = (1..=150).map(|i| format!(r#"{{"id":{i},"name":"Hero number {i}","nickname":"","profile":"Brave {i}","note":""}}"#)).collect();
    std::fs::write(data.join("Actors.json"), format!("[null,{}]", acts.join(","))).unwrap();
    let list: Vec<String> = (0..6).flat_map(|i| vec![format!(r#"{{"code":101,"indent":0,"parameters":["",0,0,2,"The Long Named Village Elder {i}"]}}"#), format!(r#"{{"code":401,"indent":0,"parameters":["{long} {i}"]}}"#)]).collect();
    std::fs::write(data.join("Map001.json"), format!(r#"{{"displayName":"The Extremely Long Display Name Of The Map","events":[null,{{"id":1,"name":"elder","x":1,"y":1,"pages":[{{"conditions":{{}},"list":[{},{{"code":0,"indent":0,"parameters":[]}}]}}]}}]}}"#, list.join(","))).unwrap();
    data
}

fn wheel(h: &mut Harness<'static, App>, at: egui::Pos2, dy: f32, times: usize) {
    for _ in 0..times {
        h.input_mut().events.push(egui::Event::PointerMoved(at));
        h.input_mut().events.push(egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Point, delta: egui::vec2(0.0, dy), modifiers: Default::default() });
        h.run_steps(2);
    }
    h.input_mut().events.push(egui::Event::PointerMoved(egui::pos2(5.0, 5.0)));
    h.run_steps(8);
}

/// Повний огляд: три розміри вікна, усі екрани й діалоги (кілька хвилин у debug): `cargo test -p transly-app overlap_audit_full -- --ignored --nocapture`.
#[test]
#[ignore]
fn overlap_audit_full() {
    let (found, states) = audit(&[(1360.0, 800.0, "1360×800"), (1000.0, 600.0, "1000×600"), (1920.0, 1080.0, "1920×1080")], true);
    report(&found, states);
    assert!(found.is_empty(), "є зіткнення елементів, див. вище");
}

/// Швидка перевірка на найменшому вікні (1000×600): головні екрани, панелі й діалоги без зіткнень.
#[test]
fn nothing_overlaps_in_the_smallest_window() {
    let (found, states) = audit(&[(1000.0, 600.0, "1000×600")], false);
    report(&found, states);
    assert!(found.is_empty(), "елементи налазять один на одного: {found:#?}");
}

fn audit(sizes: &[(f32, f32, &str)], extended: bool) -> (BTreeSet<String>, usize) {
    let data = mk_game("g");
    let mut found: BTreeSet<String> = BTreeSet::new();
    let mut states = 0usize;
    for &(w, hh, tag) in sizes {
        let mut app = App::default();
        app.st.open_game(&data).unwrap();
        let names = app.st.file_names();
        let items = names.iter().position(|n| n.starts_with("Items")).unwrap_or(0);
        let actors = names.iter().position(|n| n.starts_with("Actors")).unwrap_or(0);
        let map = names.iter().position(|n| n.starts_with("Map001")).unwrap_or(1);
        // переклади різної довжини й стану, коментарі, терміни, помилки QA: щоб панелі були не порожні
        let uk_long = "Старий сільський староста, що прожив там понад вісімдесят зим, повільно зняв свій важкий вовняний плащ і дбайливо перекинув його через спинку дерев'яного стільця біля вогнища";
        for r in 0..30 {
            let text = match r % 5 {
                0 => uk_long.to_string(),
                1 => format!("Короткий {r}"),
                2 => format!("  Подвійні  пробіли {r}  "),
                3 => format!("Надзвичайно_довге_слово_без_пробілів_{}", "абвгд".repeat(14)),
                _ => String::new(),
            };
            app.st.edit(items, r, &text);
            if r % 3 == 0 {
                let _ = app.st.submit(items, r, &text);
            }
        }
        for r in 0..4 {
            app.st.comment(items, r, "Чи не краще «Селюк»? Тут говорить грубіший персонаж, тож варто перевірити тон і довжину цього досить довгого коментаря.");
        }
        app.st.add_term("elder", "староста");
        app.st.add_term("cloak", "плащ");
        app.st.file = Some(items);
        app.st.row = Some(2);
        let mut h = Harness::builder().with_size(egui::vec2(w, hh)).build_state(|ctx, app: &mut App| {
            theme::apply(ctx);
            app.frame(ctx);
            // кадр ще не віддано на малювання: шари з фігурами доступні тут
            *LAST.lock().unwrap() = collect(ctx);
        }, app);
        let screen = Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(w, hh));
        let snap = |h: &mut Harness<'static, App>, name: &str, found: &mut BTreeSet<String>, states: &mut usize| {
            h.run_steps(8);
            let layers = LAST.lock().unwrap().clone();
            let before = found.len();
            analyze(&layers, screen, &format!("{tag} {name}"), found);
            covered_text(&layers, screen, &format!("{tag} {name}"), found);
            *states += 1;
            // знімок кожного стану, де знайшлося щось нове (для огляду очима)
            if found.len() > before || std::env::var_os("TRANSLY_ALL").is_some() {
                if let Some(dir) = std::env::var_os("TRANSLY_SHOTS").map(std::path::PathBuf::from) {
                    std::fs::create_dir_all(&dir).unwrap();
                    let file: String = format!("{tag}-{name}").chars().map(|c| if c.is_alphanumeric() || c == '-' { c } else { '_' }).collect();
                    h.render().unwrap().save(dir.join(format!("{file}.png"))).unwrap();
                }
            }
        };
        // таблиця
        snap(&mut h, "таблиця", &mut found, &mut states);
        wheel(&mut h, egui::pos2(w / 2.0, hh / 2.0), -900.0, 5);
        snap(&mut h, "таблиця, прокручено", &mut found, &mut states);
        h.state_mut().st.file = Some(actors);
        h.state_mut().st.row = Some(1);
        snap(&mut h, "таблиця Actors", &mut found, &mut states);
        // редагування й панелі
        h.state_mut().st.file = Some(items);
        h.state_mut().st.row = Some(2);
        h.state_mut().right_secs = [[true, true, true, true]; 2];
        h.state_mut().focus = true;
        for (rail, rn) in [(1, "рядки"), (2, "сцени"), (3, "пов'язане")] {
            h.state_mut().rail = rail;
            snap(&mut h, &format!("редагування/{rn}"), &mut found, &mut states);
        }
        h.state_mut().rail = 1;
        wheel(&mut h, egui::pos2(150.0, hh / 2.0), -900.0, 4);
        snap(&mut h, "редагування, список прокручено", &mut found, &mut states);
        wheel(&mut h, egui::pos2(150.0, hh / 2.0), -9000.0, 8);
        snap(&mut h, "редагування, список унизу", &mut found, &mut states);
        h.state_mut().st.file = Some(actors);
        h.state_mut().st.row = Some(0);
        h.state_mut().compact_rows = true;
        wheel(&mut h, egui::pos2(150.0, hh / 2.0), -9000.0, 10);
        snap(&mut h, "Actors, щільний список унизу", &mut found, &mut states);
        h.state_mut().compact_rows = false;
        snap(&mut h, "Actors, повні картки", &mut found, &mut states);
        for secs in [[true, false, false, false], [false, true, false, false], [false, false, true, false], [false, false, false, true], [false; 4]] {
            h.state_mut().right_secs = [secs; 2];
            snap(&mut h, &format!("права панель {secs:?}"), &mut found, &mut states);
        }
        h.state_mut().right_secs = [[true, true, true, true]; 2];
        h.state_mut().left_open = false;
        snap(&mut h, "ліва панель закрита", &mut found, &mut states);
        h.state_mut().left_open = true;
        // сцена
        h.state_mut().st.file = Some(map);
        h.state_mut().st.row = Some(1);
        h.state_mut().scene_mode = true;
        h.state_mut().rail = 2;
        snap(&mut h, "сцена", &mut found, &mut states);
        h.state_mut().scene_mode = false;
        h.state_mut().focus = false;
        h.state_mut().st.file = Some(items);
        h.state_mut().st.row = Some(2);
        // правка клітинки в таблиці й меню рядка
        h.state_mut().draft = uk_long.into();
        h.state_mut().cell_edit = Some((items, 4));
        h.state_mut().cell_focus = true;
        snap(&mut h, "правка клітинки", &mut found, &mut states);
        h.state_mut().cell_edit = None;
        h.state_mut().row_menu = Some((egui::pos2(w / 2.0, hh / 2.0), items, vec![4]));
        snap(&mut h, "меню рядка", &mut found, &mut states);
        h.state_mut().row_menu = None;
        // виділені рядки
        h.state_mut().checked = (items, [0usize, 1, 2].into_iter().collect());
        snap(&mut h, "виділено рядки", &mut found, &mut states);
        h.state_mut().checked = (items, Default::default());
        if extended {
            // права панель з даними: історія й коментарі
            h.state_mut().focus = true;
            h.state_mut().rail = 1;
            for secs in [[true, false, false, false], [false, false, true, false]] {
                h.state_mut().right_secs = [secs; 2];
                snap(&mut h, &format!("дані праворуч {secs:?}"), &mut found, &mut states);
            }
            // глосарій у лівій панелі, усі вигляди
            h.state_mut().rail = 3;
            for show in 0..6 {
                h.state_mut().gl_show = show;
                snap(&mut h, &format!("глосарій вид {show}"), &mut found, &mut states);
            }
            h.state_mut().gl_show = 0;
            h.state_mut().rail = 1;
            h.state_mut().focus = false;
            // екран «Глосарій»
            h.state_mut().lex_open = true;
            for tab in 0..4 {
                h.state_mut().lex_tab = tab;
                snap(&mut h, &format!("екран Глосарій вкладка {tab}"), &mut found, &mut states);
            }
            h.state_mut().lex_open = false;
            // розділювач панелей і вузькі панелі
            for (lw, rw) in [(240.0_f32, 300.0_f32), (460.0, 520.0)] {
                h.state_mut().panel_w = (lw, rw);
                h.state_mut().focus = true;
                snap(&mut h, &format!("панелі {lw}/{rw}"), &mut found, &mut states);
                h.state_mut().focus = false;
                snap(&mut h, &format!("таблиця, панелі {lw}/{rw}"), &mut found, &mut states);
            }
            h.state_mut().panel_w = (306.0, 396.0);
            // вікна
            h.state_mut().search_win = Some(crate::usearch::SearchUi::new(""));
            snap(&mut h, "палітра Ctrl+K", &mut found, &mut states);
            h.state_mut().search_win = Some(crate::usearch::SearchUi::new("elder"));
            snap(&mut h, "палітра з запитом", &mut found, &mut states);
            h.state_mut().search_win = None;
            h.state_mut().br_win = Some(String::new());
            snap(&mut h, "гілки", &mut found, &mut states);
            h.state_mut().br_win = None;
            h.state_mut().groups_win = Some(String::new());
            snap(&mut h, "однакові рядки", &mut found, &mut states);
            h.state_mut().groups_win = None;
            h.state_mut().import_win = Some((0, String::new()));
            snap(&mut h, "імпорт 0", &mut found, &mut states);
            h.state_mut().import_win = Some((1, String::new()));
            snap(&mut h, "імпорт 1", &mut found, &mut states);
            h.state_mut().import_win = None;
            h.state_mut().mine_win = true;
            snap(&mut h, "добування термінів", &mut found, &mut states);
            h.state_mut().mine_win = false;
            // дзвінок сповіщень і меню
            if h.query_by_label("Сповіщення: що потребує уваги й що змінили інші").is_some() {
                h.get_by_label("Сповіщення: що потребує уваги й що змінили інші").click();
                snap(&mut h, "сповіщення", &mut found, &mut states);
                h.input_mut().events.push(egui::Event::Key { key: egui::Key::Escape, physical_key: None, pressed: true, repeat: false, modifiers: Default::default() });
                h.run_steps(3);
            }
            if h.query_by_label("Головне меню").is_some() {
                h.get_by_label("Головне меню").click();
                h.run_steps(3);
                for m in ["Меню Файл", "Меню Вигляд", "Меню Інструменти"] {
                    if h.query_by_label(m).is_some() {
                        h.get_by_label(m).click();
                        snap(&mut h, m, &mut found, &mut states);
                    }
                }
                h.input_mut().events.push(egui::Event::Key { key: egui::Key::Escape, physical_key: None, pressed: true, repeat: false, modifiers: Default::default() });
                h.run_steps(3);
                h.input_mut().events.push(egui::Event::Key { key: egui::Key::Escape, physical_key: None, pressed: true, repeat: false, modifiers: Default::default() });
                h.run_steps(3);
            }
        }
        // діалоги
        h.state_mut().build_win = Some(h.state().st.build_defaults());
        snap(&mut h, "діалог збірки", &mut found, &mut states);
        h.state_mut().build_win = None;
        h.state_mut().open_replace();
        snap(&mut h, "діалог пошуку", &mut found, &mut states);
        h.state_mut().search_win = None;
        h.state_mut().activity_win = true;
        snap(&mut h, "діалог активності", &mut found, &mut states);
        h.state_mut().activity_win = false;
        for page in ["look", "branches", "danger", "lang", "qa", "wrap", "github"] {
            h.state_mut().settings = h.state().st.settings_view();
            h.state_mut().nav_proj.cur = page;
            snap(&mut h, &format!("налаштування проєкту/{page}"), &mut found, &mut states);
        }
        h.state_mut().settings = None;
        for page in ["general", "look", "server", "ext"] {
            h.state_mut().app_set = h.state().st.settings_view();
            h.state_mut().nav_app.cur = page;
            snap(&mut h, &format!("налаштування застосунку/{page}"), &mut found, &mut states);
        }
        h.state_mut().app_set = None;
        h.state_mut().hints_open = true;
        snap(&mut h, "підказки", &mut found, &mut states);
        h.state_mut().hints_open = false;
        h.state_mut().keys_win = true;
        snap(&mut h, "гарячі клавіші", &mut found, &mut states);
        h.state_mut().keys_win = false;
        // меню
        if h.query_by_label("Головне меню").is_some() {
            h.get_by_label("Головне меню").click();
            snap(&mut h, "головне меню", &mut found, &mut states);
            h.input_mut().events.push(egui::Event::Key { key: egui::Key::Escape, physical_key: None, pressed: true, repeat: false, modifiers: Default::default() });
            h.run_steps(3);
        }
    }
    (found, states)
}

fn report(found: &BTreeSet<String>, states: usize) {
    // однакові зіткнення в багатьох станах показуємо одним рядком: перший стан і скільки їх усього
    let mut groups: std::collections::BTreeMap<String, Vec<String>> = Default::default();
    for f in found {
        let (st, msg) = f.split_once("] ").unwrap_or(("", f));
        groups.entry(msg.to_string()).or_default().push(st.trim_start_matches('[').to_string());
    }
    println!("\n===== ПЕРЕВІРЕНО СТАНІВ: {states}; різних зіткнень: {} =====", groups.len());
    for (msg, sts) in &groups {
        println!("{msg}\n      ↳ у {} станах, напр. {}", sts.len(), sts[0]);
    }
}
