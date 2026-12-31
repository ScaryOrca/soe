use std::io::{self, Write};
use std::path::PathBuf;

use crossterm::cursor::SetCursorStyle;
use crossterm::event::{self, Event, KeyEventKind};
use crossterm::execute;
use crossterm::terminal::{
    disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen, SetTitle,
};
use soe::editor::Editor;
use soe::render;
use soe::screen::{Buffer, Color, Frame, Modifier, Rect};
use unicode_width::UnicodeWidthChar;

const VERSION: &str = env!("CARGO_PKG_VERSION");
const TERMINAL_TITLE: &str = "soe";

const USAGE: &str = "\
soe (ScaryOrca's Editor) - a Helix-keybinding modal terminal editor

USAGE:
    soe [OPTIONS] [FILE]...

ARGS:
    <FILE>...    Files to open. Non-existent paths are opened as new files.
                 With no files, an empty scratch buffer is shown.

OPTIONS:
    -h, --help       Show this help
    -V, --version    Show the version

The interface has no line numbers and no syntax highlighting. The current
line is highlighted, and a ruler is drawn at column 80. Press : then Tab for
command completion, or read README.md for the keybinding reference.
";

enum Cli {
    Run(Vec<PathBuf>),
    Help,
    Version,
}

fn parse_args<I: IntoIterator<Item = String>>(args: I) -> Result<Cli, String> {
    let mut files = Vec::new();
    let mut after_double_dash = false;
    for arg in args {
        if after_double_dash {
            files.push(PathBuf::from(arg));
            continue;
        }
        match arg.as_str() {
            "--" => after_double_dash = true,
            "-h" | "--help" => return Ok(Cli::Help),
            "-V" | "--version" => return Ok(Cli::Version),
            a if a.starts_with('-') && a.len() > 1 => {
                return Err(format!("unknown option '{a}' (try: soe --help)"));
            }
            _ => files.push(PathBuf::from(arg)),
        }
    }
    Ok(Cli::Run(files))
}

fn base64_encode(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = chunk.get(1).copied().unwrap_or(0) as u32;
        let b2 = chunk.get(2).copied().unwrap_or(0) as u32;
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((n >> 18) & 63) as usize] as char);
        out.push(TABLE[((n >> 12) & 63) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((n >> 6) & 63) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(n & 63) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

fn write_style(out: &mut String, fg: Color, bg: Color, modifier: Modifier) {
    out.push_str("\x1b[0");
    if modifier.contains(Modifier::BOLD) {
        out.push_str(";1");
    }
    if modifier.contains(Modifier::ITALIC) {
        out.push_str(";3");
    }
    if let Color::Rgb(r, g, b) = fg {
        out.push_str(&format!(";38;2;{r};{g};{b}"));
    }
    if let Color::Rgb(r, g, b) = bg {
        out.push_str(&format!(";48;2;{r};{g};{b}"));
    }
    out.push('m');
}

fn cell_width(cell: &str) -> usize {
    cell.chars()
        .next()
        .and_then(UnicodeWidthChar::width)
        .unwrap_or(1)
        .max(1)
}

fn draw_buffer(
    out: &mut impl Write,
    buffer: &Buffer,
    cursor: Option<(u16, u16)>,
) -> io::Result<()> {
    let area = buffer.area;
    let mut screen = String::new();
    // Hide the hardware cursor while repainting; Insert mode explicitly shows
    // it again at the beam position below.
    screen.push_str("\x1b[?25l");
    for y in 0..area.height {
        screen.push_str(&format!("\x1b[{};1H", y + 1));
        let mut current: Option<(Color, Color, Modifier)> = None;
        let mut x = 0u16;
        while x < area.width {
            let Some(cell) = buffer.cell((area.x + x, area.y + y)) else {
                break;
            };
            let style = (cell.fg, cell.bg, cell.modifier);
            if current != Some(style) {
                write_style(&mut screen, cell.fg, cell.bg, cell.modifier);
                current = Some(style);
            }
            screen.push_str(cell.symbol());
            x += cell_width(cell.symbol()) as u16;
        }
    }
    screen.push_str("\x1b[0m");
    if let Some((x, y)) = cursor {
        screen.push_str(&format!("\x1b[{};{}H\x1b[?25h", y + 1, x + 1));
    }
    out.write_all(screen.as_bytes())?;
    out.flush()
}

fn cleanup_terminal() {
    let _ = disable_raw_mode();
    let _ = execute!(
        io::stdout(),
        LeaveAlternateScreen,
        SetCursorStyle::DefaultUserShape
    );
    let _ = write!(io::stdout(), "\x1b[?25h");
    let _ = io::stdout().flush();
}

fn run_tui(mut app: Editor) -> io::Result<()> {
    enable_raw_mode()?;
    let mut stdout = io::stdout();
    if let Err(e) = execute!(stdout, EnterAlternateScreen, SetTitle(TERMINAL_TITLE)) {
        let _ = execute!(stdout, LeaveAlternateScreen);
        let _ = disable_raw_mode();
        return Err(e);
    }
    if let Err(e) = stdout.write_all(b"\x1b[2J\x1b[H").and_then(|_| stdout.flush()) {
        cleanup_terminal();
        return Err(e);
    }

    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        cleanup_terminal();
        default_hook(info);
    }));

    let result = event_loop(&mut stdout, &mut app);

    // Always restore the terminal, even if the event loop failed.
    cleanup_terminal();
    result
}

fn event_loop(out: &mut io::Stdout, app: &mut Editor) -> io::Result<()> {
    let mut beam_cursor_active = false;
    loop {
        let (width, height) = crossterm::terminal::size().unwrap_or((0, 0));
        let mut frame = Frame::new(Rect::new(0, 0, width, height));
        render::render(&mut frame, app);
        let (buffer, cursor) = frame.into_parts();
        draw_buffer(out, &buffer, cursor)?;
        if app.should_quit {
            return Ok(());
        }
        match event::read()? {
            Event::Key(key) if matches!(key.kind, KeyEventKind::Press | KeyEventKind::Repeat) => {
                app.handle_key(key);
                // Insert mode uses a thin beam cursor; every other mode draws
                // its own block cursor, so restore the user's normal shape.
                let want_beam = matches!(app.mode, soe::Mode::Insert);
                if want_beam != beam_cursor_active {
                    execute!(
                        out,
                        if want_beam {
                            SetCursorStyle::SteadyBar
                        } else {
                            SetCursorStyle::DefaultUserShape
                        }
                    )?;
                    beam_cursor_active = want_beam;
                }
                if let Some(payload) = app.pending_osc52.take() {
                    // OSC 52: ask a supporting terminal to set the clipboard.
                    // Terminals without support simply ignore the sequence.
                    let encoded = base64_encode(payload.as_bytes());
                    out.write_all(b"\x1b]52;c;")?;
                    out.write_all(encoded.as_bytes())?;
                    out.write_all(b"\x07")?;
                    out.flush()?;
                }
            }
            Event::Resize(_, _) => {}
            _ => {}
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match parse_args(args) {
        Ok(Cli::Help) => {
            print!("{USAGE}");
        }
        Ok(Cli::Version) => {
            println!("soe {VERSION}");
        }
        Ok(Cli::Run(files)) => match Editor::with_files(&files) {
            Ok(app) => {
                if let Err(e) = run_tui(app) {
                    eprintln!("soe: {e}");
                    std::process::exit(1);
                }
            }
            Err(e) => {
                eprintln!("soe: {e}");
                std::process::exit(1);
            }
        },
        Err(e) => {
            eprintln!("soe: {e}");
            std::process::exit(2);
        }
    }
}
