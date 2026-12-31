# soe (ScaryOrca's Editor)

A modal terminal text editor written in Rust with Helix-style keybindings. It is deliberately plain: **no line numbers, no syntax highlighting, no gutter**. What you do get is a quiet current-line highlight, a selection/cursor-first modal editing model, and a vertical **ruler at column 80**.

soe uses a **monochrome light theme**: plain text keeps the terminal's own foreground colour on its light background. The current line, selection, cursor, ruler and popups use neutral greys, while the **status line and mode label are completely black with white text only**. The mode is white bold text directly on the black status bar—there is no separate badge block. The **prompt/message row is transparent**, using the terminal's own background and foreground, with the editor's inverted block cursor only for the prompt cursor. No hue is used anywhere in the interface. The **cursor is a solid near-black block in Normal/Select mode and a thin beam in Insert mode**.

```
The quick brown fox jumps over the lazy dog.                                   █
Second line with some words.                                                   █
Third line.                                                                    █
                                                                               █
 NORMAL  notes.txt                                                1:1  1 sel  spaces:4  unix  utf-8
```

The ruler is the 80th screen column (zero-based x = 79), drawn on every editor row. It is just a neutral-grey **block** (background highlight) in that column: blank cells show the block itself, and when text reaches column 80 the character stays readable on the same highlight. No vertical bar glyph is drawn through it. It stays fixed while scrolling horizontally and is hidden only when the terminal is narrower than 80 columns. The current line (the primary cursor's line) is highlighted across the full editor width. The bottom row is reserved for prompts, messages and errors only, drawn transparently over the terminal background—there is no persistent keybinding guide. Contextual popups still appear for Goto, Space, Window and Match while those modes are waiting for a key.

## Build and run

Requires a Rust toolchain (1.74 or newer; developed with 1.100).

```sh
cargo build --release
./target/release/soe [FILE]...
```

Or install it on your `PATH`:

```sh
cargo install --path .
soe notes.txt
```

### Static musl build

soe has no C dependencies, so the Rust musl target is enough to produce a fully static Linux binary. Install the target once:

```sh
rustup target add x86_64-unknown-linux-musl
```

Then build it (the repository provides `cargo musl` as an alias for the second command):

```sh
cargo build --release --target x86_64-unknown-linux-musl
# or
cargo musl
```

The binary is written to:

```text
target/x86_64-unknown-linux-musl/release/soe
```

It is statically linked (`ldd` reports “not a dynamic executable” / “statically linked”) and can be copied to another Linux machine without glibc. To test or install the musl build:

```sh
cargo test --target x86_64-unknown-linux-musl
cargo install --path . --target x86_64-unknown-linux-musl
```

If the build stops with ``can't find crate for `core` `` and says the `x86_64-unknown-linux-musl` target may not be installed, run the `rustup target add` command above first. On a few distributions an older Rust toolchain may also ask for a musl C linker; installing `musl-tools` (Debian/Ubuntu) or `musl-devel` (Fedora) provides it, though current rustup targets are self-contained. The `cargo musl` alias also works with `--locked`.

Command line:

```
soe [OPTIONS] [FILE]...

  -h, --help       show help
  -V, --version    show version
```

- No files: an empty `[scratch]` buffer.
- Several files: each is opened in its own buffer; `Space b` or `:bnext`/`:bprev` switches between them.
- A path that does not exist yet opens as a new empty buffer and is created on the first save.
- UTF-8 files are supported; CRLF line endings are detected and preserved on save. Files containing invalid UTF-8 are rejected with an error.
- While the interface is running, soe sets the terminal title to `soe` (via OSC 0), so terminal/tmux tabs show `soe` instead of the shell name.

The palette is monochrome and intentional; there is no theme file or colour accent. It is structural rather than decorative syntax colour: selection, block cursor, current line, ruler and popups use different greys. The status line uses only `#000000` and `#ffffff`: a completely black background with white text (the mode is bold white on the same black background, with no badge block). Prompts and messages are transparent—no background fill, terminal-default foreground—with the usual inverted block cursor for prompt input; errors are bold rather than coloured. `soe` forces ANSI colour output on even when `NO_COLOR` is set, so those highlights remain visible on a light terminal.

## Modes

| Mode | Entered with | Purpose |
| --- | --- | --- |
| Normal | start / `Esc` | navigate and manipulate selections |
| Insert | `i a I A o O c` | type text; `Esc` returns to Normal |
| Select | `v` | like Normal, but motions extend the selection |
| Goto | `g` | jump and view commands; returns to Normal (or Select if entered from Select) |
| Match | `m` | brackets, surrounds and text objects |
| View | `z` (one shot) / `Z` (sticky) | scroll and align the viewport without moving the cursor |
| Window | `Ctrl-w` or `Space w` | window commands (single window in soe) |
| Space | `Space` | pickers, clipboard, comments |
| Command/Search/Prompt | `:`, `/`, `?`, `G`, etc. | line prompts at the bottom |
| Picker | `Space f`, `Space F`, `Space b`, `Space g`, `Space '` | fuzzy file, buffer and changed-file pickers |

Pending keys such as `f<char>`, `s<char>`, `"a`, or `m s (` show a `FIND`, `MATCH`, `REGISTER`, or `NORMAL` badge until the next key. `Esc` cancels. Goto, Space, Window and Match display a small contextual popup above the status line while they wait for a key. The bottom row is otherwise blank and only appears for prompts, messages and errors.

In Normal and Select modes the cursor is drawn as a solid block cell (near-black in the light theme). In Insert mode the cell is left untouched and the terminal's own cursor is shown as a steady thin **beam** at the insertion point (via the `DECSCUSR` steady-bar shape). When several cursors are active in Insert mode, the primary one is the beam and the secondary ones remain visible as block cells.

Selections are **inclusive and cursor-first** as in Helix: `w` selects a word (and its trailing whitespace), `x` selects the current line, and repeating `x` extends the line selection downward. Using `x` on the last line, or moving at the end of a line, can place the cursor on the end-of-line position; the cursor (block, or beam in Insert mode) is drawn after the last character there.

## Normal mode keymap

### Movement

| Key | Action |
| --- | --- |
| `h` `j` `k` `l`, arrows | move left / down / up / right (collapse selection) |
| `w` / `b` / `e` | next word start / previous word start / word end |
| `W` / `B` / `E` | same for WORDs (whitespace-delimited) |
| `f` `<c>` / `t` `<c>` | find next `<c>` / till just before it (across lines) |
| `F` `<c>` / `T` `<c>` | find previous `<c>` / till just after it |
| `Alt-.` | repeat the last `f`/`F`/`t`/`T` motion |
| `Home` / `End` | start / end of line |
| `Ctrl-b` / `PageUp`, `Ctrl-f` / `PageDown` | page up / page down |
| `Ctrl-u` / `Ctrl-d` | half page up / down (moves cursor) |
| `Ctrl-e` / `Ctrl-y` | scroll view down / up (leaves cursor in place) |
| `Ctrl-o` / `Ctrl-i` (or `Tab` on legacy terminals) | jump backward / forward in the jumplist |
| Shift + arrows / `Home` / `End` | extend the selection directly |

Counts are not used; Helix uses selections and multi-cursors instead of Vim counts. `G` prompts for a line number; `g` opens Goto mode.

### Changes

| Key | Action |
| --- | --- |
| `i` | insert before the selection (or cursor) |
| `a` | append after the selection (or cursor) |
| `I` / `A` | insert at line start / line end |
| `o` / `O` | open a new line below / above and enter Insert |
| `r` `<c>` | replace each selected non-newline character with `<c>` |
| `R` | replace selections with the selected register |
| `` ` `` | lowercase selection |
| `Alt-`` ` `` | uppercase selection |
| `~` | switch case of selection |
| `d` / `Alt-d` | delete selection (yank / do not yank) |
| `c` / `Alt-c` | change selection: delete and enter Insert (yank / do not yank) |
| `y` | yank selections to the active register |
| `p` / `P` | paste active register after / before the selection |
| `u` / `U` | undo / redo |
| `Alt-u` / `Alt-U` | earlier / later history (mapped to undo / redo) |
| `.` | repeat the last insert |
| `>` / `<` | indent / unindent touched lines by 4 spaces |
| `J` / `Alt-J` | join lines inside the selection (with a space / always with a space) |
| `Ctrl-a` / `Ctrl-x` | increment / decrement the selected integer (Helix-style: a plain cursor is a one-character selection) |
| `Ctrl-s` | save the current buffer |
| `Ctrl-c` | toggle line comments on touched lines |
| `"` `<reg>` | choose the register for subsequent yanks/pastes (`"` is default, `+` clipboard) |
| `\|` `Alt-\|` `!` `Alt-!` `$` | shell pipes (not implemented; reports a message) |
| `Q` / `q` | macro record / replay (not implemented) |

Insert sessions are committed as one undo step when you leave Insert. `Ctrl-s` in Insert commits a checkpoint so the next edit is a separate undo step. In Insert, `Ctrl-r` `<reg>` inserts a register's contents. `Ctrl-a`/`Ctrl-x` operate on the selected text only: with a plain cursor that is the single character under it, so select a whole number (`s`, a regex selection, `w`, etc.) to increment all of its digits. Supported literals are decimal (optionally negative), `0x` hex, `0o` octal and `0b` binary, with optional interior `_` separators; leading zeros and hex digit case are preserved and arithmetic saturates. Arbitrary selected text containing a number is not partially rewritten.

### Selection manipulation

| Key | Action |
| --- | --- |
| `v` | enter Select mode (press again to leave) |
| `;` | collapse each selection to its cursor |
| `Alt-;` | flip anchor and cursor |
| `Alt-:` | make selections forward |
| `,` / `Alt-,` | keep only primary / remove primary selection |
| `(` / `)` | rotate primary selection backward / forward |
| `%` | select the whole file |
| `x` | select current line; if already a line selection, extend to the next line |
| `X` / `Alt-x` | extend / shrink to line bounds |
| `C` / `Alt-C` | copy selection onto the next / previous line (add cursor) |
| `Alt-s` | split selections on newlines |
| `Alt--` / `Alt-_` | merge all / merge consecutive selections |
| `_` | trim whitespace from selections |
| `K` / `Alt-K` | keep / remove selections matching a regex prompt |

Multiple cursors are supported for typing, deletion, movement, yank/paste, changing, indentation, case changes, surround operations and line comments. Overlapping selections are merged after each operation.

### Search

| Key | Action |
| --- | --- |
| `/` | search forward (Rust `regex` syntax) |
| `?` | search backward |
| `n` / `N` | next / previous match, following or reversing the search direction |
| `*` / `Alt-*` | use primary selection as the pattern (with / without automatic `\b` word boundaries) |

In Select mode, `n`/`N` add the next match as a new selection instead of replacing the selection. Invalid patterns and missing matches are reported in the message line. Search history is available with `Up`/`Down` (or `Ctrl-p`/`Ctrl-n`) in the prompt.

### Minor modes

**Goto (`g`)** — execute one command, then return to Normal (or Select when entered via `v g`).

| Key | Action |
| --- | --- |
| `g` / `e` | first line (file start) / last character of the file |
| `h` / `l` / `s` | line start / line end / first non-whitespace |
| `\|` | prompt for a one-based column on the cursor line |
| `t` / `c` / `b` | cursor line to viewport top / center / bottom |
| `j` / `k` | textual line down / up |
| `.` | last modification position |
| `a` / `m` | alternate buffer |
| `n` / `p` | next / previous buffer |
| `f` | open the file named by the current selection |
| `w` | **go to word**: show two-letter labels on visible words and jump to the one you type |

`G` directly prompts for a line number; empty input goes to file start. `g |` prompts for a column; empty input is column 1. The LSP-only Helix bindings (`g d`, `g y`, `g r`, `g i`) are intentionally unbound.

**Go to word (`g w`).** Candidate words are the runs of two or more word characters (`alphanumeric` or `_`) on the lines currently visible in the viewport. The word under the cursor is skipped. Labels are assigned in Helix's order—forward word, backward word, next forward, next backward, and so on around the cursor—using the alphabet `a`–`z`: candidate 0 is `aa`, candidate 1 is `ab`, ..., candidate 26 is `ba`, up to 676 labels. Each label overlays the first two cells of its word. Type the first letter to narrow the overlay to matching labels, then the second letter (or Backspace to go back to the first-letter prompt) to select the whole word. `Esc`/`Ctrl-c` or any non-label key cancels; invalid letter combinations cancel too. The jump is added to the jumplist, and `Ctrl-o`/`Ctrl-i` restore the previous/next **selection** (not just a cursor position). Entering `g w` from Select mode (`v g w`) extends the old selection to the chosen word and returns to Select mode.

**View (`z` one shot, `Z` sticky).** `z`/`c` center, `t` top, `b` bottom, `m` center horizontally, `j`/`k` scroll one line, `Ctrl-f`/`PageDown` and `Ctrl-b`/`PageUp` page, `Ctrl-d`/`Ctrl-u` half page, `Esc` exits. Entering `z` does not move the view; `zz` centers it.

**Window (`Ctrl-w` or `Space w`).** `w` next window, `q` close current window/buffer, `o` keep only current, `h j k l` move focus, `f`/`F` open file under selection, `H J K L` swap. Only one window exists; `v`/`s` report that splits are not supported. `Esc` cancels.

**Match (`m`).**

| Key | Action |
| --- | --- |
| `m` | jump to the bracket matching the first bracket at/after the cursor |
| `s` `<c>` | surround selections with `<c>` (paired brackets, or the same character on both sides) |
| `r` `<old>` `<new>` | replace surrounding delimiters |
| `d` `<c>` | delete surrounding delimiters |
| `a` `<object>` / `i` `<object>` | select *around* / *inside* a text object |

Text objects: `w` word, `W` WORD, `p` paragraph, `( ) b`, `[ ]`, `{ } B`, `< >`, and quotes `"` `'` `` ` ``. Bracket matching is lexical/best-effort: there is no syntax tree in soe.

**Unimpaired.** `]p` / `[p` next / previous paragraph, `] ` / `[ ` add an empty line below / above. Syntax- and git-based unimpaired mappings (`]f`, `]t`, `]a`, `]c`, `]g`, etc.) report that they are unavailable; the old diagnostics mappings are unbound. `]` and `[` show a pending prompt until the next key.

**Space leader.**

| Key | Action |
| --- | --- |
| `f` / `F` | fuzzy file picker from the working directory |
| `b` | fuzzy buffer picker |
| `g` | changed files picker (working-tree changes from `git status`) |
| `'` | reopen the last picker with its previous query |
| `w` | Window mode |
| `c` | toggle line comments (`C` reports that block comments are unsupported) |
| `y` / `Y` | yank primary selection to the clipboard (OSC 52 register) |
| `p` / `P` / `R` | paste clipboard after / before, or replace selections with it |
| `k` `h` `s` `S` `d` `D` `r` `a` | intentionally unbound (no language-server client) |
| `/` | workspace search (not implemented; message) |
| `?` | command palette (not implemented; message) |

soe has no LSP client, so Helix's LSP-only bindings are simply unmapped rather than showing placeholder messages. The jumplist picker (`Space j`) and debug selector (`Space G`) are also intentionally unbound; the jumplist itself remains available through `Ctrl-o`/`Ctrl-i`.

The file picker walks the working directory recursively (up to 5000 files, skipping hidden entries and `target`, `node_modules`, `dist`, `build`, `vendor`). The buffer picker lists open buffers. All pickers use case-insensitive fuzzy subsequence matching with matched characters highlighted; a basename match scores higher. Clipboard yanks go to the `+` register and are also sent to the terminal with OSC 52, which works in terminals that support it.

The changed-files picker (`Space g`) finds the Git work-tree root containing the working directory, runs `git status --porcelain=v1 -z --untracked-files=all` there, and lists modified, staged, added, untracked, renamed/copied and conflicted files. All seven unmerged porcelain states (`DD`, `AU`, `UD`, `UA`, `DU`, `AA`, `UU`) are reported as conflicts, including those with a `D` side; only ordinary deletions are skipped, along with directories such as submodules. Filenames are parsed from the raw NUL-delimited bytes: spaces, quotes and newlines are preserved in the actual path, non-UTF-8 Unix names open through their real OS bytes, invalid bytes are displayed as `\xHH` escapes, literal backslashes are doubled, and control characters are escaped only in the display label. Distinct raw filenames therefore always have distinct display labels. Labels are paths relative to the repository root, with a short status description beside them; typing filters them like any other picker and `Enter` opens the file in a buffer. It reopens with its previous query via `Space '`. Git is invoked from `PATH` (there is no embedded Git library); outside a repository or without Git installed, the picker does not open and an error is shown on the message line.

## Insert mode keymap

| Key | Action |
| --- | --- |
| `Esc` / `Ctrl-c` / `Ctrl-[` | return to Normal |
| any character, `Tab` | insert literally |
| `Enter` / `Ctrl-j` | insert a newline |
| `Backspace` / `Ctrl-h` | delete previous character (joins lines at line start) |
| `Delete` / `Ctrl-d` | delete next character |
| `Ctrl-w` / `Alt-Backspace` | delete previous word |
| `Alt-d` / `Alt-Delete` | delete next word |
| `Ctrl-u` / `Ctrl-k` | delete to line start / line end |
| `Ctrl-r` `<reg>` | insert a register's contents |
| `Ctrl-s` | commit an undo checkpoint and keep inserting |
| arrows, `Home`, `End`, `PageUp`, `PageDown` | move the insertion point |
| `Ctrl-b` / `Ctrl-f` / `Ctrl-a` / `Ctrl-e` | char left / right, line start / end |

There is no auto-indent, auto-pairing or snippet expansion. Literal tabs are inserted; they are displayed with a tab width of 4.

## Prompt and picker keys

**Prompts** (`:`, `/`, `?`, `G`, `g |`, regex prompts):

- `Esc` / `Ctrl-c` cancel; `Enter` submits.
- `Left`/`Right`/`Ctrl-b`/`Ctrl-f`, `Home`/`End`/`Ctrl-a`/`Ctrl-e`, `Ctrl-Left`/`Ctrl-Right`/`Alt-b`/`Alt-f`.
- `Backspace`/`Ctrl-h`, `Delete`/`Ctrl-d`, `Ctrl-w`/`Alt-Backspace`, `Alt-d`/`Ctrl-Delete`, `Ctrl-u`, `Ctrl-k`.
- `Up`/`Down`/`Ctrl-p`/`Ctrl-n` browse command or search history.
- `Tab` completes command names (longest common prefix, then cycles).
- While typing a command, a popup lists matching commands and descriptions.

**Pickers:**

- Type to filter; `Backspace`, `Delete`, `Ctrl-w`, `Alt-Backspace`, `Alt-d`, `Ctrl-u`, `Ctrl-k`, `Ctrl-a`/`Ctrl-e`, `Left`/`Right`/`Ctrl-b`/`Ctrl-f`, `Alt-b`/`Alt-f`.
- `Up`/`Down`, `Tab`/`Shift-Tab`, `Ctrl-p`/`Ctrl-n`, `PageUp`/`PageDown`, `Ctrl-u`/`Ctrl-d`, `Home`/`End` to select.
- `Enter` opens the selected file/buffer; `Esc` or `Ctrl-c` closes the picker.
- `Ctrl-s`/`Ctrl-v` (split-open) report that splits are not supported.

## Command line

Press `:` to open the command prompt. `:help` prints a reminder in the message line; `:h` gives a short description. Commands and their accepted aliases:

| Command | Action |
| --- | --- |
| `w [path]`, `write [path]` | write current buffer (optionally save-as) |
| `wa`, `wall` | write all modified buffers |
| `q`, `quit` | close current buffer/window; refuses if modified |
| `q!`, `quit!` | close without saving |
| `wq [path]`, `x [path]`, `xit [path]` | write and close |
| `wq! [path]`, `x!`, `xit!` | write (if applicable) and close without checks |
| `wqa`, `wqall`, `xa`, `xall` | write all modified buffers and quit |
| `wqa!`, `wqall!` | quit without saving |
| `open <path>`, `o <path>` | open a path in a new buffer (or focus an existing buffer) |
| `edit [path]`, `e [path]` | with a path, open it; without a path, reload the unmodified current file |
| `reload` | reload the unmodified current file from disk |
| `bnext`, `bn` / `bprev`, `bp` | next / previous buffer |
| `b <n>` / `b <name>` / `b` | switch by buffer number or name; with no argument, open the buffer picker |
| `bclose`, `bd`, `bdelete` (append `!` to force) | close current buffer |
| `buffers`, `buf`, `ls` | open the buffer picker |
| `help`, `h` | short built-in help/reminder |

`:w!` is accepted as a synonym for `:w` (with or without a path). Unknown commands, save errors, and unsupported commands (`:set`, `:theme`, `:format`, `:fmt`, `:sort`) are reported in bold on the message line. Closing the last buffer quits soe.

Prompts for file names accept absolute paths, paths relative to the working directory, and quoted paths with single or double quotes.

`:w <path>` is a true save-as: on success only the current buffer is renamed to the new path (the old file is left alone), undo history and the modified marker are updated for the new saved state, and a subsequent save writes the new path. Save-as refuses a path that is already open in another buffer rather than creating two buffers for one file. Failed save-as attempts leave the buffer's path, modified state, and any existing destination file untouched.

Buffer path identity is canonical even before the destination file exists: the deepest existing ancestor directory is canonicalised (resolving symlinks in parent directories) and any missing trailing components are normalised lexically. Thus `real/new.txt` and `link-to-real/new.txt`—where `link-to-real` is a symlink to `real`—refer to the same not-yet-created file for `:open`, startup arguments, save-as conflict checks, `:wqa`, and ordinary saves.

## Not implemented (and what happens)

soe follows much of Helix's key layout, but it is a self-contained text editor without a language-server client, tree-sitter, an embedded Git library, window splits, or a config file. Bindings in the supported placeholder areas are recognised and show a clear message instead of silently doing something else:

- **Tree-sitter**: syntax-based text objects, `]f`/`[f` functions, `]t`/`[t` types, `]a`, `]c`, expand/shrink selection. The lexical text objects in Match mode do work, and `g w` word labels are lexical and fully implemented.
- **Git change navigation**: `]g`/`[g` hunk navigation. The changed-files picker (`Space g`) is implemented via the `git` command-line tool.
- **Multiple windows/splits**: Window mode commands exist, but there is only one window; `v`/`s` splits report unsupported.
- **Shell integration**: `|`, `Alt-|`, `!`, `Alt-!`, `$`, and `=`. 
- **Macros**: `Q`, `q`.
- **Global search and command palette**: `Space /`, `Space ?`.
- **Block comments**: `Space C`.
- **Config**: soe has no `config.toml`; theme, tab width, and keymaps are fixed. There is no system-clipboard library; clipboard integration is the `+` register plus OSC 52.

Other deliberate simplifications relative to Helix:

- **No language-server support**: no diagnostics, hover, document/workspace symbols, go-to-definition/references/implementation, rename, code actions, or LSP completion. The corresponding Helix-only bindings are left unbound.
- No soft wrap. Long lines scroll horizontally and keep the cursor fully visible, including a wide character or tab under it; wide glyphs that do not fit at the right edge are clipped. Vertical motions remember the desired display column across tabs and short lines for each cursor.
- No count prefix on motions; `G` uses its own line-number prompt.
- File picker ignore rules are a small built-in skip list, not `.gitignore`-aware.
- `J` on a linewise selection pulls in the following line before joining, so `xJ` joins the selected line with the one below.
- Increment/decrement understands decimal, `0b`, `0o` and `0x` integer literals (with `_` separators), not dates/times or arbitrary expressions.
- Bracket matching is lexical and angle brackets are treated as pairs, so `mm` can be fooled by comparison operators in plain text.
- Tilde/`~` filler is not drawn past end of file; rows below the file are simply blank (with the ruler).

## Design and source layout

```
src/
  main.rs      CLI parsing, raw terminal setup, title, event loop, OSC 52 emission
  lib.rs       crate exports
  document.rs  line storage, positions, flat character offsets, exact saves
  buffer.rs    selections, normalization, undo history, insert transactions
  motions.rs   pure cursor motions, visual columns, word motions, brackets, objects
  editor/
    mod.rs        Editor state, modes, core accessors, dispatch, shared helpers
    files.rs      file/buffer lifecycle, saves, jumplist, registers
    edit_ops.rs   yank/delete/change/paste, insert sessions and insert-mode editing
    transforms.rs motions/selection glue, case, indent, comments, increment, surrounds
    search.rs     regex search/selection prompts and go-to-word labels
    commands.rs   ex-command execution, prompt input/history/completion, picker glue
    keys/
      mod.rs
      normal.rs       Normal/Select key handling
      insert.rs       Insert key handling
      prompts.rs      Picker, prompt, and pending-key handling
      minor_modes.rs  Goto, Space, Window, Match, View, unimpaired handling
  picker.rs    fuzzy matching and file/buffer/changed-file pickers
  screen.rs    tiny cell-buffer/style/frame types shared by the renderer and main
  render.rs    cell-by-cell drawing: editor rows, ruler, status, prompts, popups, pickers
  theme.rs     the single fixed monochrome palette and RULER_COLUMN = 80
.cargo/
  config.toml  the `cargo musl` convenience alias for static builds
tests/
  editor.rs    56 keybinding/editing/command tests driven without a terminal
  render.rs    19 rendering tests using the built-in cell buffer (ruler, highlight, popups)
  fuzz.rs      2 deterministic randomized tests (arbitrary key sequences + render at
               random sizes; undo/redo round-trips for random edit sequences)
```

Some implementation notes:

- `Document` keeps lines without terminators, detects LF/CRLF, and converts positions/offsets as needed. Lines live in persistent, shared storage (`Arc<Vec<Arc<str>>>`): cloning a snapshot only bumps the outer `Arc` (O(1)), undo/redo restores share the table in O(1), and edits copy the pointer table once with copy-on-write while every untouched line string stays shared with older snapshots. Ordinary single-line insertion and deletion edit only the affected lines directly, and ASCII lines take a byte-length fast path. Multi-cursor/range operations still use flat character offsets where that keeps them simple and exact, and a randomized differential test checks the line-based edits against a flat-character reference. The ruler/highlight code never asks for a gutter.
- Saving is atomic on Unix: the text is written and synced to a uniquely named temporary file in the same directory, existing permissions are copied, and the file is renamed over the destination (followed by a best-effort directory sync). Temporary files replacing an existing file are created owner-only (0600) from the outset—before any bytes are written—so private file contents are never exposed through a more permissive temporary file; the original mode is applied only after the write completes. New destinations use mode 0666 so the kernel applies the normal process umask, matching the permissions the new file is meant to have. A failed write or crash leaves the previous file intact and removes the temporary file. Read-only regular files are rejected instead of bypassing their mode with a rename; devices/FIFOs are written in place.
- `Buffer` stores an inclusive, directed `Selection { anchor, head }`; `head` is the cursor. Insert mode uses the same positions as insertion points between characters and at end-of-line. Overlapping selections are merged and the primary selection follows the same logical cursor. During a run of vertical motions (`j`/`k`, arrows, paging, `g j`/`g k`, Insert arrows, View paging) each selection remembers its desired display column; any other key clears the remembered columns.
- Undo is snapshot-based per buffer, with snapshots sharing the persistent line table. Plain edits are atomic; an insert session (including `c` deletion + typing, or `o`/`O` + typing) is one undo step committed on Escape. Comparing snapshots first checks `Arc` pointer identity per line, so unchanged lines are skipped without string comparison. Saving marks history snapshots that match the saved text as unmodified, so undo/redo back to the saved state clears the `[+]` marker.
- Rendering uses a small built-in cell buffer (`screen.rs`) and a direct ANSI writer in `main.rs`; `crossterm` is only used for raw-mode setup, terminal events and a few control sequences. The editor is drawn cell-by-cell so the current-line background can span the whole row and the column-80 ruler can be layered over text, selection and cursor styles on every row. Long lines and wide characters are handled with `unicode-width`; tabs expand to 4-column stops; combining marks are appended to the previous cell.
- Normal/Select block cursors are drawn as styled cells. In Insert mode the primary cursor is instead the real terminal cursor positioned at the insertion point, with the terminal switched to its steady-bar shape by the front end; the cell under the beam is not painted, so the character stays readable. The message/bottom line is the last row (blank unless needed), the status line is above it, and pickers/panels float above the editor without disturbing the layout.

## Tests

```sh
cargo test
cargo clippy --all-targets
```

The test suite has 103 tests (26 unit, 56 editor behaviour, 2 randomized robustness, 19 rendering) covering insert/append/change undo grouping, `.` repeat, word/find/goto motions, inclusive selection deletion, linewise yank/paste, single- and multi-cursor typing/deletion/change/paste/replace/open-line positioning, vertical visual-column motion across tabs and wide glyphs, search and regex selection/splitting, register and clipboard-register use, changed-files picker status/path parsing, renderer ruler/current-line invariants, right-edge clipping, the insert-mode beam cursor position, the blank idle bottom row, picker filtering/query editing, atomic save/permission/CRLF handling, line-based edits checked against a flat-character reference, snapshot/line sharing, command completion and buffer switching. The two tests in `tests/fuzz.rs` drive arbitrary key sequences across all modes with random terminal sizes and verify that selections, documents and undo/redo snapshots stay consistent.

## License

MIT
