//! Гілки в сцені: вибори (`Show Choices` → `When [**]` … `When Cancel`) і умови (`Conditional Branch` → `Else`) у списку команд події.
//! Рядки сцени йдуть у порядку команд, тож без цього не видно, де діалог розходиться після вибору чи умови й де знову сходиться.
//! Для кожної команди рахується шлях: у яких гілках вона стоїть, від зовнішньої до внутрішньої.

use serde_json::Value;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BranchKind {
    /// Варіант вибору (`no` — його номер від 1).
    Choice,
    /// Гілка «Скасування» вибору.
    Cancel,
    /// Гілка умови, коли вона виконується.
    If,
    /// Гілка «Інакше».
    Else,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BranchStep {
    /// Номер команди, що відкрила блок (вибір чи умову): однаковий у всіх гілок одного блоку.
    pub block: usize,
    pub kind: BranchKind,
    /// Номер варіанта вибору (від 1); 0 для решти.
    pub no: usize,
    /// Підпис гілки: текст варіанта чи опис умови.
    pub label: String,
}

impl BranchStep {
    /// Та сама гілка того самого блоку.
    pub fn same(&self, o: &BranchStep) -> bool {
        self.block == o.block && self.kind == o.kind && self.no == o.no
    }
}

fn cut(s: &str, n: usize) -> String {
    let t = s.trim();
    if t.chars().count() > n {
        format!("{}…", t.chars().take(n - 1).collect::<String>())
    } else {
        t.to_string()
    }
}

/// Опис умови команди `Conditional Branch` (код 111) для заголовка гілки.
pub fn condition_label(p: &[Value]) -> String {
    let n = |i: usize| p.get(i).and_then(Value::as_i64).unwrap_or(0);
    match n(0) {
        0 => format!("перемикач № {} {}", n(1), if n(2) == 0 { "увімкнено" } else { "вимкнено" }),
        1 => {
            let op = ["=", "≥", "≤", ">", "<", "≠"].get(n(4) as usize).copied().unwrap_or("?");
            let rhs = if n(2) == 0 { n(3).to_string() } else { format!("змінна № {}", n(3)) };
            format!("змінна № {} {op} {rhs}", n(1))
        }
        2 => format!("локальний перемикач {}", p.get(1).and_then(Value::as_str).unwrap_or("?")),
        12 => format!("скрипт: {}", cut(p.get(1).and_then(Value::as_str).unwrap_or(""), 40)),
        _ => "умова".to_string(),
    }
}

struct Open {
    block: usize,
    choice: bool,
    cur: Option<BranchStep>,
}

/// Шлях гілок кожної команди списку (знімок перед виконанням самої команди: питання вибору й сама умова стоять у зовнішній гілці).
pub fn command_paths(list: &[Value]) -> Vec<Vec<BranchStep>> {
    let mut stack: Vec<Open> = Vec::new();
    let mut out = Vec::with_capacity(list.len());
    for (i, cmd) in list.iter().enumerate() {
        out.push(stack.iter().filter_map(|b| b.cur.clone()).collect());
        let code = cmd.get("code").and_then(Value::as_i64).unwrap_or(0);
        let params: &[Value] = cmd.get("parameters").and_then(Value::as_array).map_or(&[], Vec::as_slice);
        match code {
            102 => stack.push(Open { block: i, choice: true, cur: None }),
            402 => {
                if let Some(b) = stack.last_mut().filter(|b| b.choice) {
                    let idx = params.first().and_then(Value::as_i64).unwrap_or(0).max(0) as usize;
                    let name = params.get(1).and_then(Value::as_str).unwrap_or("");
                    b.cur = Some(BranchStep { block: b.block, kind: BranchKind::Choice, no: idx + 1, label: cut(name, 40) });
                }
            }
            403 => {
                if let Some(b) = stack.last_mut().filter(|b| b.choice) {
                    b.cur = Some(BranchStep { block: b.block, kind: BranchKind::Cancel, no: 0, label: String::new() });
                }
            }
            404 if stack.last().is_some_and(|b| b.choice) => {
                stack.pop();
            }
            111 => stack.push(Open { block: i, choice: false, cur: Some(BranchStep { block: i, kind: BranchKind::If, no: 0, label: condition_label(params) }) }),
            411 => {
                if let Some(b) = stack.last_mut().filter(|b| !b.choice) {
                    b.cur = Some(BranchStep { block: b.block, kind: BranchKind::Else, no: 0, label: String::new() });
                }
            }
            412 if stack.last().is_some_and(|b| !b.choice) => {
                stack.pop();
            }
            _ => {}
        }
    }
    out
}

/// Список команд за ключем сцени (`events[3].pages[0].list`, `[3].list`, `[3].pages[0].list`) у даних файлу.
pub fn find_list<'a>(root: &'a Value, list_key: &str) -> Option<&'a Vec<Value>> {
    let mut cur = root;
    for seg in list_key.split('.') {
        let (name, rest) = match seg.find('[') {
            Some(p) => (&seg[..p], &seg[p..]),
            None => (seg, ""),
        };
        if !name.is_empty() {
            cur = cur.get(name)?;
        }
        let mut r = rest;
        while let Some(stripped) = r.strip_prefix('[') {
            let end = stripped.find(']')?;
            let idx: usize = stripped[..end].parse().ok()?;
            cur = cur.get(idx)?;
            r = &stripped[end + 1..];
        }
    }
    cur.as_array()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn cmd(code: i64, indent: i64, params: Value) -> Value {
        json!({"code": code, "indent": indent, "parameters": params})
    }

    #[test]
    fn choices_and_conditions_give_every_command_its_branches() {
        let list = vec![
            cmd(101, 0, json!(["", 0, 0, 2])),              // 0: репліка до вибору
            cmd(401, 0, json!(["Hi"])),                     // 1
            cmd(102, 0, json!([["Мовчати", "Втекти"], 1])), // 2: питання
            cmd(402, 0, json!([0, "Мовчати"])),             // 3
            cmd(101, 1, json!(["", 0, 0, 2])),              // 4: у варіанті 1
            cmd(401, 1, json!(["Silence"])),                // 5
            cmd(402, 0, json!([1, "Втекти"])),              // 6
            cmd(111, 1, json!([0, 112, 0])),                // 7: умова всередині варіанта 2
            cmd(101, 2, json!(["", 0, 0, 2])),              // 8: якщо виконується
            cmd(411, 1, json!([])),                         // 9
            cmd(101, 2, json!(["", 0, 0, 2])),              // 10: інакше
            cmd(412, 1, json!([])),                         // 11
            cmd(404, 0, json!([])),                         // 12
            cmd(101, 0, json!(["", 0, 0, 2])),              // 13: після зведення
        ];
        let p = command_paths(&list);
        assert!(p[0].is_empty() && p[2].is_empty(), "до вибору й саме питання — без гілок");
        assert_eq!(p[4].len(), 1);
        assert_eq!((p[4][0].kind, p[4][0].no, p[4][0].label.as_str()), (BranchKind::Choice, 1, "Мовчати"));
        assert_eq!(p[8].len(), 2, "умова всередині варіанта 2");
        assert_eq!((p[8][0].no, p[8][1].kind), (2, BranchKind::If));
        assert_eq!(p[8][1].label, "перемикач № 112 увімкнено");
        assert_eq!(p[10][1].kind, BranchKind::Else);
        assert!(p[8][0].same(&p[10][0]), "один варіант вибору");
        assert!(!p[8][1].same(&p[10][1]), "гілки умови різні");
        assert!(p[13].is_empty(), "після зведення гілок нема");
    }

    #[test]
    fn the_list_is_found_by_the_scene_key() {
        let map = json!({"events": [null, {"pages": [{"list": [{"code": 0}]}]}]});
        assert_eq!(find_list(&map, "events[1].pages[0].list").map(Vec::len), Some(1));
        let common = json!([null, {"list": [{"code": 0}, {"code": 0}]}]);
        assert_eq!(find_list(&common, "[1].list").map(Vec::len), Some(2));
        assert!(find_list(&map, "events[2].pages[0].list").is_none());
    }
}
