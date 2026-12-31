//! Deterministic randomized robustness test: arbitrary key sequences must never
//! panic, leave the terminal renderer stuck, or corrupt selection/document
//! invariants.

use std::path::Path;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use soe::editor::{Editor, Mode};
use soe::render::render;
use soe::screen::{Frame, Rect};

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

const PLAIN: &str = "hjklwbeWBEftFTGxXycdpPuUrR.~`<>_J();,%\"[]=|!$&Qq0123456789abcABC\t\n ->";
const CTRL: &[char] = &[
    's', 'c', 'o', 'i', 'b', 'f', 'u', 'd', 'e', 'y', 'w', 'a', 'x',
];
const ALT: &[char] = &[
    '.', ';', ':', 's', '-', '_', ',', 'c', 'd', '`', 'C', 'x', 'J', 'K', '*', 'u', 'U',
];

fn random_key(rng: &mut Rng) -> KeyEvent {
    match rng.below(10) {
        0 => {
            let c = CTRL[rng.below(CTRL.len())];
            KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL)
        }
        1 => {
            let c = ALT[rng.below(ALT.len())];
            KeyEvent::new(KeyCode::Char(c), KeyModifiers::ALT)
        }
        2 => match rng.below(12) {
            0 => KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE),
            1 => KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE),
            2 => KeyEvent::new(KeyCode::Backspace, KeyModifiers::NONE),
            3 => KeyEvent::new(KeyCode::Delete, KeyModifiers::NONE),
            4 => KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE),
            5 => KeyEvent::new(KeyCode::BackTab, KeyModifiers::NONE),
            6 => KeyEvent::new(KeyCode::Left, KeyModifiers::NONE),
            7 => KeyEvent::new(KeyCode::Right, KeyModifiers::NONE),
            8 => KeyEvent::new(KeyCode::Up, KeyModifiers::NONE),
            9 => KeyEvent::new(KeyCode::Down, KeyModifiers::NONE),
            10 => KeyEvent::new(KeyCode::PageDown, KeyModifiers::NONE),
            _ => KeyEvent::new(KeyCode::PageUp, KeyModifiers::NONE),
        },
        _ => {
            let c = PLAIN.as_bytes()[rng.below(PLAIN.len())] as char;
            let mut mods = KeyModifiers::NONE;
            if c.is_ascii_uppercase()
                || matches!(
                    c,
                    '<' | '>' | '_' | ':' | '?' | '*' | '!' | '$' | '&' | '%' | '"' | '(' | ')'
                )
            {
                mods = KeyModifiers::SHIFT;
            }
            KeyEvent::new(KeyCode::Char(c), mods)
        }
    }
}

fn validate(app: &Editor, context: &str) {
    let b = app.buf();
    let doc = &b.doc;
    assert!(!doc.lines.is_empty(), "{context}: document has no lines");
    for (i, line) in doc.lines.iter().enumerate() {
        assert!(!line.contains('\n'), "{context}: newline inside line {i}");
        assert!(!line.contains('\r'), "{context}: CR inside line {i}");
    }
    assert_eq!(
        doc.flat_len(),
        doc.flat_text().chars().count(),
        "{context}: flat_len mismatch"
    );
    assert!(!b.selections.is_empty(), "{context}: no selections");
    assert!(
        b.primary < b.selections.len(),
        "{context}: primary out of range"
    );
    for (i, sel) in b.selections.iter().enumerate() {
        for p in [sel.anchor, sel.head] {
            assert!(
                p.line < doc.line_count(),
                "{context}: selection {i} line OOB"
            );
            assert!(
                p.col <= doc.line_len(p.line),
                "{context}: selection {i} col OOB"
            );
            assert_eq!(
                doc.flat_to_pos(doc.pos_to_flat(p)),
                p,
                "{context}: flat round trip failed for selection {i}"
            );
        }
        if i > 0 {
            assert!(
                b.selections[i - 1].end() < sel.start(),
                "{context}: selections {i} overlap or are unsorted"
            );
        }
    }
    if let Some(p) = app.picker.as_ref() {
        assert!(p.selected <= p.filtered.len().max(1));
        assert!(p.cursor <= p.query.chars().count());
    }
}

fn new_app(cwd: &Path) -> Editor {
    let mut app = Editor::scratch();
    app.cwd = cwd.to_path_buf();
    let text = "fn main() {\n    let value = 41;\n\n    // a short paragraph\n    println!(\"hello\");\n}\n\nsecond paragraph here\n";
    app.buf_mut().doc = soe::document::Document::from_text(text);
    app.buf_mut().normalize();
    app.buf_mut().doc.path = None;
    app
}

fn edit_soup_key(rng: &mut Rng) -> Vec<KeyEvent> {
    let plain = |c: char| KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE);
    let mut out = Vec::new();
    match rng.below(14) {
        0..=3 => {
            let moves = ['h', 'j', 'k', 'l', 'w', 'b', 'e', 'W', 'B', 'E', 'x'];
            out.push(plain(moves[rng.below(moves.len())]));
            if rng.below(4) == 0 {
                out.push(plain('g'));
                out.push(plain(if rng.below(2) == 0 { 'g' } else { 'e' }));
            }
        }
        4..=7 => {
            let enter = ['i', 'a', 'A', 'I', 'o', 'O', 'c'];
            out.push(plain(enter[rng.below(enter.len())]));
            let choices = ['a', 'b', 'c', ' ', '-', '\n', '\t', '\u{7f}', 'X', '1'];
            let n = 1 + rng.below(6);
            for _ in 0..n {
                let c = choices[rng.below(choices.len())];
                out.push(if c == '\n' {
                    KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE)
                } else if c == '\u{7f}' {
                    KeyEvent::new(KeyCode::Backspace, KeyModifiers::NONE)
                } else {
                    plain(c)
                });
            }
            out.push(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
        }
        8 => {
            out.push(plain('d'));
        }
        9 => {
            out.push(KeyEvent::new(KeyCode::Char('d'), KeyModifiers::ALT));
        }
        10 => {
            out.push(plain('y'));
            out.push(plain('p'));
        }
        11 => {
            out.push(KeyEvent::new(KeyCode::Char('P'), KeyModifiers::SHIFT));
        }
        12 => {
            out.push(plain('r'));
            out.push(plain('Z'));
        }
        _ => {
            let ops = ['~', '`', '>', '<', 'J', '_', 'C', ';', '%', '.'];
            out.push(plain(ops[rng.below(ops.len())]));
        }
    }
    out
}

fn new_edit_app(cwd: &Path) -> Editor {
    let mut app = new_app(cwd);
    app.buf_mut().doc = soe::document::Document::from_text(
        "alpha beta gamma\nsecond line here\n\nfourth line delta\n",
    );
    app.buf_mut().normalize();
    app
}

#[test]
fn random_edit_sequences_undo_and_redo_exactly() {
    let dir = std::env::temp_dir().join(format!("soe-fuzz-edits-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut rng = Rng(0xA076_1D64_78BD_642F);
    for seed in 0..12u64 {
        rng.0 ^= seed.wrapping_mul(0xE703_7ED1_A0B4_28DB) | 1;
        let mut app = new_edit_app(&dir);
        let mut snapshots: Vec<String> = vec![app.buf().doc.text()];
        for step in 0..250 {
            let keys = edit_soup_key(&mut rng);
            for key in &keys {
                app.handle_key(*key);
            }
            assert_eq!(
                app.mode,
                Mode::Normal,
                "seed {seed} step {step}: keys {keys:?} left mode {:?}",
                app.mode
            );
            let now = app.buf().doc.text();
            if now != *snapshots.last().unwrap() {
                snapshots.push(now);
            }
            validate(&app, &format!("edit soup seed {seed} step {step}"));
        }
        let entries = app.buf().undo_stack.len();
        assert!(app.buf().insert_tx.is_none());
        assert_eq!(
            entries,
            snapshots.len() - 1,
            "seed {seed}: every changed snapshot should be one undo entry"
        );
        for i in 0..entries {
            app.handle_key(k_char('u'));
            assert_eq!(app.mode, Mode::Normal);
            assert_eq!(
                app.buf().doc.text(),
                snapshots[entries - 1 - i],
                "seed {seed}: undo {} mismatch",
                i + 1
            );
        }
        assert_eq!(app.buf().doc.text(), snapshots[0]);
        for i in 0..entries {
            app.handle_key(k_char('U'));
            assert_eq!(app.mode, Mode::Normal);
            assert_eq!(
                app.buf().doc.text(),
                snapshots[i + 1],
                "seed {seed}: redo {} mismatch",
                i + 1
            );
        }
        assert_eq!(app.buf().undo_stack.len(), entries);
    }
    let _ = std::fs::remove_dir_all(&dir);
}

fn k_char(c: char) -> KeyEvent {
    KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE)
}

#[test]
fn random_key_sequences_never_panic_or_corrupt_invariants() {
    let dir = std::env::temp_dir().join(format!("soe-fuzz-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();

    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    for seed in 0..10u64 {
        rng.0 ^= seed.wrapping_mul(0xD1B5_4A32_D192_ED03) | 1;
        let mut app = new_app(&dir);
        for step in 0..2000 {
            let key = random_key(&mut rng);
            let before_mode = app.mode;
            app.handle_key(key);
            let context = format!(
                "seed {seed} step {step} mode {before_mode:?} -> {:?}",
                app.mode
            );
            validate(&app, &context);
            if step % 5 == 0 {
                let width = 1 + rng.below(120) as u16;
                let height = 1 + rng.below(40) as u16;
                let mut frame = Frame::new(Rect::new(0, 0, width, height));
                render(&mut frame, &mut app);
                validate(&app, &format!("{context} after render {width}x{height}"));
            }
            if app.should_quit {
                app = new_app(&dir);
            }
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}
