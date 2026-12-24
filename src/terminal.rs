use alacritty_terminal::{
    Term,
    event::{Event, EventListener},
    grid::{Dimensions, Scroll},
    index::{Column, Line, Point as CellPoint, Side},
    selection::{Selection, SelectionType},
    term::{TermMode, cell::Flags},
    vte::ansi::Processor,
};
use gpui::*;
use gpui_component::input::{Copy, Cut};
use gpui_component::menu::{ContextMenuExt, PopupMenuItem};
mod links;
mod mouse;
use links::Links;
use portable_pty::{Child, CommandBuilder, MasterPty, PtySize, native_pty_system};
use sigmadock_terminal::{ColorPalette, input::keystroke_to_bytes};
use std::{
    io::{Read, Write},
    path::Path,
    process::{Command, Stdio},
    sync::mpsc,
};

// GPUI uses X11 for the embedded browser. On Wayland, let a native owner
// serve the selection independently of the terminal window's lifetime.
fn copy_wayland(display: std::ffi::OsString, text: &str) -> std::io::Result<()> {
    let mut child = Command::new("wl-copy")
        .env("WAYLAND_DISPLAY", display)
        .args(["--type", "text/plain;charset=utf-8"])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    let written = child.stdin.take().unwrap().write_all(text.as_bytes());
    let status = child.wait()?;
    written?;
    if !status.success() {
        return Err(std::io::Error::other("wl-copy failed"));
    }
    Ok(())
}

pub fn copy_text(text: String, cx: &mut App) {
    let Some(display) = std::env::var_os("TERMINAL_ORIGINAL_WAYLAND") else {
        cx.write_to_clipboard(ClipboardItem::new_string(text));
        return;
    };
    let task = cx
        .background_executor()
        .spawn(async move { copy_wayland(display, &text).err().map(|_| text) });
    cx.spawn(async move |cx| {
        if let Some(text) = task.await {
            let _ = cx.update(|cx| cx.write_to_clipboard(ClipboardItem::new_string(text)));
        }
    })
    .detach();
}

// Text fields copy through GPUI, which offers `text/plain;charset=UTF-8` but
// refuses to serve it, so Chromium browsers paste nothing. Hand what they copied
// to `copy_text`, whose owner serves every text format.
pub fn share_copies<E: InteractiveElement>(root: E) -> E {
    fn share(cx: &mut App) {
        if std::env::var_os("TERMINAL_ORIGINAL_WAYLAND").is_none() {
            return;
        }
        let read = |cx: &App| cx.read_from_clipboard().and_then(|c| c.text());
        let before = read(cx);
        cx.defer(move |cx| {
            // Unchanged means that nothing was selected.
            if let Some(text) = read(cx).filter(|t| Some(t) != before.as_ref()) {
                copy_text(text, cx);
            }
        });
    }
    root.capture_action(|_: &Copy, _, cx| share(cx))
        .capture_action(|_: &Cut, _, cx| share(cx))
}

// Root normally uses Tab to move widget focus. Only override it inside a PTY.
actions!(terminal, [SendTab, SendBackTab]);

pub fn init(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("tab", SendTab, Some("TerminalSession")),
        KeyBinding::new("shift-tab", SendBackTab, Some("TerminalSession")),
    ]);
}

struct SizeGrid(usize, usize);
impl Dimensions for SizeGrid {
    fn columns(&self) -> usize {
        self.0
    }
    fn screen_lines(&self) -> usize {
        self.1
    }
    fn total_lines(&self) -> usize {
        self.1
    }
}
impl SizeGrid {
    fn pty(&self) -> PtySize {
        PtySize {
            cols: self.0 as u16,
            rows: self.1 as u16,
            pixel_width: 0,
            pixel_height: 0,
        }
    }
}
struct Reply(mpsc::Sender<Vec<u8>>);
impl EventListener for Reply {
    fn send_event(&self, event: Event) {
        match event {
            Event::PtyWrite(s) => {
                let _ = self.0.send(s.into_bytes());
            }
            Event::ColorRequest(index, format) => {
                let value = if index == 257 {
                    (20, 23, 31)
                } else {
                    (224, 229, 239)
                };
                let _ = self.0.send(
                    format(alacritty_terminal::vte::ansi::Rgb {
                        r: value.0,
                        g: value.1,
                        b: value.2,
                    })
                    .into_bytes(),
                );
            }
            _ => {}
        }
    }
}
struct Press {
    start: CellPoint,
    link: Option<String>,
}
impl Press {
    fn drag(&mut self, p: CellPoint, selection: &mut Selection) {
        if self.start != p {
            self.link = None;
        }
        selection.update(p, Side::Right);
        selection.include_all();
    }
}
pub struct Session {
    term: Term<Reply>,
    processor: Processor,
    rx: mpsc::Receiver<Vec<u8>>,
    tx: mpsc::Sender<Vec<u8>>,
    master: Box<dyn MasterPty + Send>,
    child: Box<dyn Child + Send + Sync>,
    pub finished: bool,
    pub focus: FocusHandle,
    origin: Point<Pixels>,
    metrics: CellMetrics,
    palette: ColorPalette,
    links: Links,
    press: Option<Press>,
    hovering: bool,
    mouse: mouse::Mouse,
}
pub const FONT_FAMILY: &str = "Source Code Pro";
const FONT_SIZE: f32 = 15.;

struct CellMetrics {
    face: Font,
    emoji: Option<Font>,
    width: f32,
    height: f32,
}
impl CellMetrics {
    fn measure(text: &TextSystem) -> Self {
        let names = text.all_font_names();
        let family = [
            FONT_FAMILY,
            "Noto Sans Mono",
            "Liberation Mono",
            "DejaVu Sans Mono",
            "Adwaita Mono",
        ]
        .into_iter()
        .find(|name| names.iter().any(|installed| installed == name))
        .unwrap_or("monospace");
        let face = font(family);
        let emoji = names
            .iter()
            .any(|name| name == "Adwaita Mono")
            .then(|| font("Adwaita Mono"));
        let id = text.resolve_font(&face);
        let size = px(FONT_SIZE);
        let width = text.em_advance(id, size).unwrap_or(size * 0.6);
        let height = text.ascent(id, size) + text.descent(id, size).abs();
        Self {
            face,
            emoji,
            width: f32::from(width).max(1.),
            height: f32::from(height).ceil().max(FONT_SIZE * 1.3).ceil(),
        }
    }
    fn offset(&self, col: usize, row: i32) -> Point<Pixels> {
        point(px(col as f32 * self.width), px(row as f32 * self.height))
    }
    fn coordinates(&self, offset: Point<Pixels>) -> (usize, usize) {
        (
            (f32::from(offset.x) / self.width) as usize,
            (f32::from(offset.y) / self.height) as usize,
        )
    }
}
impl Drop for Session {
    fn drop(&mut self) {
        if !self.finished {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}
impl Session {
    pub fn open(
        root: &Path,
        argv: &[String],
        env: &[(String, String)],
        cx: &mut App,
    ) -> anyhow::Result<Self> {
        let initial = SizeGrid(90, 30);
        let pair = native_pty_system().openpty(initial.pty())?;
        let mut command = CommandBuilder::new(&argv[0]);
        command.args(&argv[1..]);
        command.cwd(root);
        // A GNOME launcher may not inherit directories added by the interactive shell.
        if let (Some(home), Some(path)) = (std::env::var_os("HOME"), std::env::var_os("PATH")) {
            let mut dirs: Vec<_> = std::env::split_paths(&path).collect();
            for suffix in [".local/bin", ".opencode/bin", ".kimi-code/bin"] {
                let dir = Path::new(&home).join(suffix);
                if dir.is_dir() && !dirs.contains(&dir) {
                    dirs.push(dir);
                }
            }
            command.env("PATH", std::env::join_paths(dirs)?);
        }
        command.env("TERM", "xterm-256color");
        command.env("COLORTERM", "truecolor");
        if let Ok(display) = std::env::var("TERMINAL_ORIGINAL_WAYLAND") {
            command.env("WAYLAND_DISPLAY", display);
        }
        command.env_remove("GDK_BACKEND");
        for (name, value) in env {
            command.env(name, value);
        }
        let mut reader = pair.master.try_clone_reader()?;
        let mut writer = pair.master.take_writer()?;
        let child = pair.slave.spawn_command(command)?;
        let (output, rx) = mpsc::sync_channel(64);
        let (tx, input) = mpsc::channel::<Vec<u8>>();
        std::thread::spawn(move || {
            let mut data = [0; 16384];
            while let Ok(n) = reader.read(&mut data) {
                if n == 0 || output.send(data[..n].to_vec()).is_err() {
                    break;
                }
            }
        });
        std::thread::spawn(move || {
            for bytes in input {
                if writer.write_all(&bytes).is_err() {
                    break;
                }
            }
        });
        Ok(Self {
            term: Term::new(Default::default(), &initial, Reply(tx.clone())),
            processor: Processor::new(),
            rx,
            tx,
            master: pair.master,
            child,
            finished: false,
            focus: cx.focus_handle(),
            origin: Point::default(),
            metrics: CellMetrics::measure(cx.text_system()),
            palette: ColorPalette::default(),
            links: Links::new(),
            press: None,
            hovering: false,
            mouse: Default::default(),
        })
    }
    pub fn pid(&self) -> Option<u32> {
        self.child.process_id().filter(|_| !self.finished)
    }
    pub fn poll(&mut self) -> bool {
        let mut changed = false;
        for bytes in self.rx.try_iter().take(24) {
            self.processor.advance(&mut self.term, &bytes);
            changed = true;
        }
        if !self.finished && matches!(self.child.try_wait(), Ok(Some(_))) {
            self.finished = true;
            changed = true
        }
        self.links.dirty |= changed;
        changed
    }
    fn send_input(&mut self, data: Vec<u8>, cx: &mut Context<Self>) {
        self.term.scroll_display(Scroll::Bottom);
        self.links.dirty = true;
        self.term.selection = None;
        let _ = self.tx.send(data);
        cx.stop_propagation();
        cx.notify();
    }
    pub fn paste(&mut self, value: &str) {
        let safe = value.replace('\x1b', "");
        let data = if self.term.mode().contains(TermMode::BRACKETED_PASTE) {
            format!("\x1b[200~{safe}\x1b[201~")
        } else {
            safe
        };
        let _ = self.tx.send(data.into_bytes());
    }
    fn selected(&self) -> Option<String> {
        self.term
            .selection_to_string()
            .filter(|text| !text.is_empty())
    }
    fn paste_clipboard(&mut self, cx: &mut App) {
        if let Some(text) = cx.read_from_clipboard().and_then(|c| c.text()) {
            self.paste(&text);
        } else if self.runs_program() {
            // Not text: agents read images from the clipboard on a plain Ctrl+V.
            let _ = self.tx.send(vec![0x16]);
        }
    }
    /// Whether something other than a shell prompt has the keyboard. A prompt
    /// would take a plain Ctrl+V as "insert the next key literally".
    fn runs_program(&self) -> bool {
        self.master
            .process_group_leader()
            .and_then(|pid| std::fs::read_to_string(format!("/proc/{pid}/comm")).ok())
            .is_some_and(|name| !matches!(name.trim(), "bash" | "zsh" | "fish" | "sh" | "dash"))
    }
    fn cell(&self, pos: Point<Pixels>) -> CellPoint {
        let (col, row) = self.metrics.coordinates(pos - self.origin);
        CellPoint::new(
            Line(
                row.min(self.term.screen_lines() - 1) as i32
                    - self.term.grid().display_offset() as i32,
            ),
            Column(col.min(self.term.columns() - 1)),
        )
    }
    fn paint(&mut self, b: Bounds<Pixels>, w: &mut Window, cx: &mut App) {
        self.origin = b.origin;
        let metrics = &self.metrics;
        let (cols, rows) = metrics.coordinates(point(b.size.width, b.size.height));
        let size = SizeGrid(cols.max(2), rows.max(1));
        if (size.0, size.1) != (self.term.columns(), self.term.screen_lines()) {
            let _ = self.master.resize(size.pty());
            self.term.resize(size);
            self.links.dirty = true;
        }
        self.links.refresh(&self.term);
        let content = self.term.renderable_content();
        // Paint backgrounds before glyphs so a double-width glyph survives its spacer.
        let mut glyphs = Vec::new();
        for cell in content.display_iter {
            let row = cell.point.line.0 + content.display_offset as i32;
            let pos = b.origin + metrics.offset(cell.point.column.0, row);
            let mut fg = self.palette.resolve(cell.fg, content.colors);
            let mut bg = self.palette.resolve(cell.bg, content.colors);
            let inverse = cell.flags.contains(Flags::INVERSE);
            if inverse {
                std::mem::swap(&mut fg, &mut bg)
            }
            if content
                .selection
                .as_ref()
                .is_some_and(|s| s.contains(cell.point))
            {
                bg = rgb(0x35587d).into();
            }
            w.paint_quad(fill(
                Bounds::new(pos, size_px(metrics.width, metrics.height)),
                bg,
            ));
            if cell.c == ' '
                || cell
                    .flags
                    .intersects(Flags::WIDE_CHAR_SPACER | Flags::HIDDEN)
            {
                continue;
            }
            let mut glyph = cell.c.to_string();
            if let Some(extra) = cell.zerowidth() {
                glyph.extend(extra)
            }
            // The Linux renderer may leave color emoji blank with COLRv1 fonts.
            let emoji = matches!(cell.c, '\u{1f000}'..='\u{1faff}') || glyph.contains('\u{fe0f}');
            let mut face = if emoji {
                metrics.emoji.as_ref().unwrap_or(&metrics.face)
            } else {
                &metrics.face
            }
            .clone();
            if !emoji && cell.flags.contains(Flags::BOLD) {
                face.weight = FontWeight::BOLD
            }
            let linked = self.links.at(&self.term, cell.point).is_some();
            if linked {
                fg = rgb(0x74cdff).into();
            }
            let run = TextRun {
                len: glyph.len(),
                font: face,
                color: fg,
                background_color: None,
                underline: linked.then(|| UnderlineStyle {
                    thickness: px(1.),
                    color: Some(fg),
                    wavy: false,
                }),
                strikethrough: None,
            };
            let line = w
                .text_system()
                .shape_line(glyph.into(), px(FONT_SIZE), &[run], None);
            let span = if cell.flags.contains(Flags::WIDE_CHAR) {
                2.
            } else {
                1.
            };
            let inset = (metrics.width * span - f32::from(line.width)).max(0.) / 2.;
            glyphs.push((pos + point(px(inset), px(0.)), line));
        }
        for (pos, line) in glyphs {
            let _ = line.paint(pos, px(metrics.height), w, cx);
        }
        let cursor = content.cursor.point;
        let row = cursor.line.0 + content.display_offset as i32;
        if content.mode.contains(TermMode::SHOW_CURSOR)
            && (0..self.term.screen_lines() as i32).contains(&row)
        {
            let pos = b.origin + metrics.offset(cursor.column.0, row);
            w.paint_quad(fill(
                Bounds::new(pos, size_px(2., metrics.height)),
                rgb(0x61daba),
            ));
        }
    }
}
fn size_px(x: f32, y: f32) -> Size<Pixels> {
    size(px(x), px(y))
}
impl Render for Session {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let entity = cx.entity();
        let session = cx.entity();
        div()
            .size_full()
            .overflow_hidden()
            .track_focus(&self.focus)
            .key_context("TerminalSession")
            .on_action(cx.listener(|s, _: &SendTab, _, cx| s.send_input(vec![b'\t'], cx)))
            .on_action(
                cx.listener(|s, _: &SendBackTab, _, cx| s.send_input(b"\x1b[Z".to_vec(), cx)),
            )
            .cursor(if self.hovering {
                CursorStyle::PointingHand
            } else {
                CursorStyle::IBeam
            })
            .on_key_down(cx.listener(|s, e: &KeyDownEvent, _, cx| {
                let k = &e.keystroke;
                let ctrl = k.modifiers.control && !k.modifiers.alt && !k.modifiers.platform;
                let copy = ctrl && k.key.eq_ignore_ascii_case("c");
                if copy && let Some(text) = s.selected() {
                    copy_text(text, cx);
                    s.term.selection = None;
                    cx.stop_propagation();
                } else if copy && k.modifiers.shift {
                    cx.stop_propagation();
                } else if ctrl && k.key.eq_ignore_ascii_case("v") {
                    s.paste_clipboard(cx);
                    cx.stop_propagation();
                } else if let Some(data) =
                    modified_key(k).or_else(|| keystroke_to_bytes(k, *s.term.mode()))
                {
                    s.send_input(data, cx);
                    return;
                }
                cx.notify();
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|s, e: &MouseDownEvent, w, cx| {
                    w.focus(&s.focus);
                    let p = s.cell(e.position);
                    if !e.modifiers.shift && s.mouse_mode() && s.links.at(&s.term, p).is_none() {
                        s.press = None;
                        s.term.selection = None;
                        s.mouse.down = true;
                        s.report(0, e.position, false);
                        cx.notify();
                        return;
                    }
                    let kind = match e.click_count {
                        1 => SelectionType::Simple,
                        2 => SelectionType::Semantic,
                        _ => SelectionType::Lines,
                    };
                    let link = if e.click_count == 1 {
                        s.links.at(&s.term, p).map(|v| v.into_owned())
                    } else {
                        None
                    };
                    s.press = Some(Press { start: p, link });
                    s.term.selection = Some(Selection::new(kind, p, Side::Left));
                    cx.notify();
                }),
            )
            .on_mouse_move(cx.listener(|s, e: &MouseMoveEvent, _, cx| {
                let p = s.cell(e.position);
                if !e.modifiers.shift
                    && s.press.is_none()
                    && s.mouse_mode()
                    && (s.term.mode().contains(TermMode::MOUSE_MOTION)
                        || (s.mouse.down && s.term.mode().contains(TermMode::MOUSE_DRAG)))
                    && s.mouse.last != Some(p)
                {
                    s.report(if s.mouse.down { 32 } else { 35 }, e.position, false);
                }
                let hovering = !e.dragging() && s.links.at(&s.term, p).is_some();
                if hovering != s.hovering {
                    s.hovering = hovering;
                    cx.notify();
                }
                if e.dragging()
                    && let (Some(press), Some(sel)) = (&mut s.press, &mut s.term.selection)
                    && (press.start != p || !sel.is_empty())
                {
                    press.drag(p, sel);
                    cx.notify();
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|s, e: &MouseUpEvent, _, cx| {
                    if s.mouse.down {
                        s.mouse.down = false;
                        s.report(0, e.position, true);
                        return;
                    }
                    if let Some(Press {
                        start,
                        link: Some(url),
                    }) = s.press.take()
                        && start == s.cell(e.position)
                        && s.links.at(&s.term, start).as_deref() == Some(url.as_str())
                    {
                        cx.open_url(&url);
                    }
                }),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|s, e: &MouseUpEvent, _, _| {
                    s.press = None;
                    if s.mouse.down {
                        s.mouse.down = false;
                        s.report(0, e.position, true);
                    }
                }),
            )
            .on_scroll_wheel(cx.listener(|s, e: &ScrollWheelEvent, _, cx| {
                s.wheel(e);
                cx.stop_propagation();
                cx.notify();
            }))
            .child(
                canvas(
                    |_, _, _| (),
                    move |b, _, w, cx| entity.update(cx, |s, cx| s.paint(b, w, cx)),
                )
                .size_full(),
            )
            .context_menu(move |menu, w, cx| {
                let s = session.read(cx);
                let selected = s.selected();
                let link = s
                    .links
                    .at(&s.term, s.cell(w.mouse_position()))
                    .map(|v| v.into_owned());
                let target = session.clone();
                let menu = menu
                    .item(
                        PopupMenuItem::new("Copiar")
                            .disabled(selected.is_none())
                            .on_click(move |_, _, cx| {
                                if let Some(text) = &selected {
                                    copy_text(text.clone(), cx);
                                }
                            }),
                    )
                    .item(PopupMenuItem::new("Pegar").on_click(move |_, w, cx| {
                        target.update(cx, |s, cx| {
                            w.focus(&s.focus);
                            s.paste_clipboard(cx);
                        });
                    }));
                if let Some(url) = link {
                    menu.separator().link("Abrir enlace", url.clone()).item(
                        PopupMenuItem::new("Copiar enlace").on_click(move |_, _, cx| {
                            copy_text(url.clone(), cx);
                        }),
                    )
                } else {
                    menu
                }
            })
    }
}

#[cfg(test)]
mod tests {
    use super::{CellMetrics, FONT_FAMILY, font, point, px};

    #[test]
    fn dragging_back_to_start_cannot_open_a_link() {
        use super::{CellPoint, Column, Line, Press, Selection, SelectionType, Side};
        let start = CellPoint::new(Line(0), Column(2));
        let mut press = Press {
            start,
            link: Some("https://github.com".into()),
        };
        let mut sel = Selection::new(SelectionType::Simple, start, Side::Left);
        press.drag(CellPoint::new(Line(0), Column(4)), &mut sel);
        press.drag(start, &mut sel);
        assert!(press.link.is_none());
    }

    #[test]
    fn selection_uses_the_same_fractional_grid_as_the_cursor() {
        let metrics = CellMetrics {
            face: font(FONT_FAMILY),
            emoji: None,
            width: 8.4,
            height: 20.,
        };
        for col in [0, 1, 45, 120, 255] {
            let center = metrics.offset(col, 12) + point(px(4.2), px(10.));
            assert_eq!(metrics.coordinates(center), (col, 12));
        }
    }
}

/// Flechas y teclas de navegación con Ctrl/Shift/Alt en la codificación de xterm
/// (`ESC [1;<m><letra>` o `ESC [<n>;<m>~`, con m = 1 + shift + 2·alt + 4·ctrl).
/// `keystroke_to_bytes` descarta esos modificadores: Ctrl+← llegaba como una flecha simple.
fn modified_key(k: &Keystroke) -> Option<Vec<u8>> {
    let m = &k.modifiers;
    let code = 1 + m.shift as u8 + 2 * m.alt as u8 + 4 * m.control as u8;
    if code == 1 || m.platform {
        return None;
    }
    let seq = match k.key.as_str() {
        "up" => format!("\x1b[1;{code}A"),
        "down" => format!("\x1b[1;{code}B"),
        "right" => format!("\x1b[1;{code}C"),
        "left" => format!("\x1b[1;{code}D"),
        "home" => format!("\x1b[1;{code}H"),
        "end" => format!("\x1b[1;{code}F"),
        "insert" => format!("\x1b[2;{code}~"),
        "delete" => format!("\x1b[3;{code}~"),
        "pageup" => format!("\x1b[5;{code}~"),
        "pagedown" => format!("\x1b[6;{code}~"),
        _ => return None,
    };
    Some(seq.into_bytes())
}

#[cfg(test)]
mod modified_key_tests {
    use super::{Keystroke, modified_key};

    fn key(spec: &str) -> Keystroke {
        Keystroke::parse(spec).unwrap()
    }

    #[test]
    fn arrows_keep_their_modifiers() {
        assert_eq!(modified_key(&key("ctrl-left")).unwrap(), b"\x1b[1;5D");
        assert_eq!(modified_key(&key("shift-right")).unwrap(), b"\x1b[1;2C");
        assert_eq!(modified_key(&key("ctrl-shift-up")).unwrap(), b"\x1b[1;6A");
        assert_eq!(modified_key(&key("alt-delete")).unwrap(), b"\x1b[3;3~");
    }

    #[test]
    fn plain_keys_and_letters_go_to_the_library() {
        assert!(modified_key(&key("left")).is_none());
        assert!(modified_key(&key("ctrl-s")).is_none());
        assert!(modified_key(&key("shift-tab")).is_none());
    }
}
