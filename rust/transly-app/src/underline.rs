//! Підкреслення місць у тексті, про які зауваження QA: кожен рід зауваження має свій характер лінії (хвиля, крапки, штрихи, закреслення),
//! колір каже про важливість (фіолетовий — порада, червоний — помилка). Пояснення — однорядкова підказка над місцем; виправлення — Alt+Enter.

use crate::theme::{self, BAD};
use eframe::egui::{self, epaint::PathStroke, pos2, vec2, Color32, Pos2, Rect, Stroke};
use transly_core::qa::{Issue, Severity};

#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Line {
    Wavy,
    WavyThick,
    Dotted,
    Dashed,
    Double,
    Strike,
}

/// Характер лінії за правилом, що підняло зауваження.
pub(crate) fn line_of(key: &str) -> Line {
    match key {
        "ws-double" | "ws-hidden" | "ws-edges" => Line::Dotted,
        "uk-apostrophe" | "uk-quotes" | "uk-ellipsis" | "uk-punct-space" => Line::Dashed,
        "code-malformed" => Line::WavyThick,
        "term-ban" => Line::Strike,
        "term" => Line::Double,
        _ => Line::Wavy,
    }
}

pub(crate) fn ink_of(i: &Issue) -> Color32 {
    if i.severity == Severity::Bad || matches!(i.key.as_str(), "term-ban" | "code-malformed") {
        BAD
    } else {
        theme::ADVICE
    }
}

/// Прямокутники, які займає діапазон символів `(a, b)` у розкладці (по одному на кожен рядок, якщо діапазон переходить на інший).
pub(crate) fn span_rects(galley: &egui::Galley, origin: Pos2, a: usize, b: usize) -> Vec<Rect> {
    let mut out = Vec::new();
    let mut offset = 0usize;
    for row in &galley.rows {
        let n = row.char_count_including_newline();
        let (lo, hi) = (a.max(offset), b.min(offset + n));
        if lo < hi {
            // x_offset(column) лежить у координатах розкладки; за кінцем рядка — його правий край
            let x0 = row.x_offset(lo - offset);
            let x1 = if hi - offset >= row.char_count_excluding_newline() { row.rect.right() } else { row.x_offset(hi - offset) };
            let x1 = x1.max(x0 + 3.0);
            out.push(Rect::from_min_max(origin + vec2(x0, row.rect.top()), origin + vec2(x1, row.rect.bottom())));
        }
        offset += n;
        if offset >= b {
            break;
        }
    }
    out
}

/// Малює лінію характеру `line` під прямокутником `r`.
pub(crate) fn paint_line(p: &egui::Painter, r: Rect, line: Line, c: Color32) {
    let y = r.bottom() - 1.5;
    let (x0, x1) = (r.left(), r.right());
    match line {
        Line::Dotted => {
            // пробіл вузький: м'яка підкладка робить його видимим
            p.rect_filled(r.shrink2(vec2(0.0, 2.0)), egui::CornerRadius::same(2), c.gamma_multiply(0.18));
            let mut x = x0 + 1.0;
            while x < x1 {
                p.circle_filled(pos2(x, y), 0.9, c);
                x += 3.0;
            }
        }
        Line::Dashed => {
            let mut x = x0;
            while x < x1 {
                p.line_segment([pos2(x, y), pos2((x + 4.0).min(x1), y)], Stroke::new(1.3_f32, c));
                x += 7.0;
            }
        }
        Line::Double => {
            p.line_segment([pos2(x0, y - 1.5), pos2(x1, y - 1.5)], Stroke::new(1.0_f32, c));
            p.line_segment([pos2(x0, y + 1.0), pos2(x1, y + 1.0)], Stroke::new(1.0_f32, c));
        }
        Line::Strike => {
            p.line_segment([pos2(x0, r.center().y), pos2(x1, r.center().y)], Stroke::new(1.6_f32, c));
        }
        Line::Wavy | Line::WavyThick => {
            let (amp, w) = if line == Line::WavyThick { (1.6, 1.9_f32) } else { (1.2, 1.2_f32) };
            if line == Line::WavyThick {
                p.rect_filled(r, egui::CornerRadius::same(3), c.gamma_multiply(0.14));
            }
            let pts: Vec<Pos2> = {
                let mut v = Vec::new();
                let mut x = x0;
                while x <= x1 {
                    v.push(pos2(x, y + ((x - x0) * std::f32::consts::TAU / 5.0).sin() * amp));
                    x += 1.0;
                }
                v.push(pos2(x1, y));
                v
            };
            p.add(egui::Shape::line(pts, PathStroke::new(w, c)));
        }
    }
}

/// Перше речення повідомлення: назва зауваження для однорядкової підказки.
pub(crate) fn title_of(i: &Issue) -> String {
    let m = i.message.as_str();
    let head = m.split(". ").next().unwrap_or(m).trim_end_matches('.');
    head.to_string()
}

/// Правка наперед: старий фрагмент закреслюється червоним прямо в рядку, а нове слово стоїть над ним зеленим, як коректорська правка (текст не зсувається).
/// Пробіли в новому тексті показано крапками, щоб їх було видно.
pub(crate) fn paint_preview(p: &egui::Painter, r: Rect, new: &str) {
    p.rect_filled(r.shrink2(vec2(0.0, 2.0)), egui::CornerRadius::same(2), BAD.gamma_multiply(0.22));
    p.line_segment([pos2(r.left(), r.center().y + 1.0), pos2(r.right(), r.center().y + 1.0)], Stroke::new(1.6_f32, BAD));
    if new.is_empty() {
        return;
    }
    let shown: String = new.chars().map(|c| if c == ' ' { '·' } else { c }).collect();
    let g = p.layout_no_wrap(shown, egui::FontId::monospace(11.5), theme::OK);
    let pill = Rect::from_center_size(pos2(r.center().x, r.top() - 7.0), g.size() + vec2(10.0, 4.0));
    p.rect_filled(pill, egui::CornerRadius::same(4), Color32::from_rgb(0x1d, 0x2f, 0x24));
    p.rect_stroke(pill, egui::CornerRadius::same(4), Stroke::new(1.0_f32, theme::OK.gamma_multiply(0.7)), egui::StrokeKind::Inside);
    p.galley(pill.min + vec2(5.0, 2.0), g, theme::OK);
}
