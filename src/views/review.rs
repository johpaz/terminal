use super::*;
use std::ops::Range;

#[derive(Default, Clone, Copy)]
struct Line<'a> {
    number: usize,
    text: &'a str,
    mark: char,
}
enum Entry<'a> {
    Pair(Line<'a>, Line<'a>),
    Note(&'a str),
}

fn lines(diff: &str, split: bool) -> Vec<Entry<'_>> {
    let mut result = Vec::new();
    let (mut old, mut new) = (0, 0);
    let mut removed = std::collections::VecDeque::new();
    for text in diff.lines().take(500) {
        if !text.starts_with(['+', '-']) {
            result.extend(
                removed
                    .drain(..)
                    .map(|line| Entry::Pair(line, Line::default())),
            );
        }
        if text.starts_with("@@ ") {
            let mut offsets = text.split_whitespace().skip(1).map(|v| {
                v.get(1..)
                    .and_then(|s| s.split(',').next())
                    .and_then(|s| s.parse::<usize>().ok())
                    .unwrap_or(0)
            });
            old = offsets.next().unwrap_or(0);
            new = offsets.next().unwrap_or(0);
            if !result.is_empty() {
                result.push(Entry::Note("···"));
            }
            continue;
        }
        let part = |number, mark| Line {
            number,
            mark,
            text: text.get(1..).unwrap_or(""),
        };
        match text.as_bytes().first() {
            Some(b'-') => {
                let line = part(old, '-');
                old += 1;
                if split {
                    removed.push_back(line)
                } else {
                    result.push(Entry::Pair(line, Line::default()));
                }
            }
            Some(b'+') => {
                result.push(Entry::Pair(
                    removed.pop_front().unwrap_or_default(),
                    part(new, '+'),
                ));
                new += 1;
            }
            Some(b' ') => {
                result.push(Entry::Pair(part(old, ' '), part(new, ' ')));
                old += 1;
                new += 1;
            }
            _ => result.push(Entry::Note(text)),
        }
    }
    result.extend(
        removed
            .into_iter()
            .map(|line| Entry::Pair(line, Line::default())),
    );
    result
}

/// A place in the comparison: its row and the byte within the original line.
type Place = (usize, usize);

/// Text selected in one of the columns of a comparison.
pub struct Selection {
    /// Identifies the comparison, since its lines change as the file does.
    source: u64,
    right: bool,
    from: Place,
    to: Place,
    dragging: bool,
}
impl Selection {
    /// Selected bytes of a line.
    fn range(&self, row: usize, right: bool, text: &str) -> Option<Range<usize>> {
        let (start, end) = (self.from.min(self.to), self.from.max(self.to));
        if right != self.right || row < start.0 || row > end.0 {
            return None;
        }
        let from = if row == start.0 { start.1 } else { 0 };
        let to = if row == end.0 { end.1 } else { text.len() };
        let (from, to) = (from.min(text.len()), to.min(text.len()));
        text.get(from..to).map(|_| from..to)
    }
    fn text(&self, rows: &[Entry], split: bool) -> String {
        let selected: Vec<_> = rows
            .iter()
            .enumerate()
            .filter_map(|(row, entry)| {
                let line = column(entry, split, self.right)?;
                Some(&line.text[self.range(row, self.right, line.text)?])
            })
            .collect();
        selected.join("\n")
    }
}
fn column<'a>(entry: &Entry<'a>, split: bool, right: bool) -> Option<Line<'a>> {
    let Entry::Pair(a, b) = entry else {
        return None;
    };
    let line = if split {
        if right { *b } else { *a }
    } else if b.number > 0 {
        *b
    } else {
        *a
    };
    (line.number > 0).then_some(line)
}
fn identity(path: &Path, staged: bool, split: bool, diff: &str) -> u64 {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let mut hasher = DefaultHasher::new();
    (path, staged, split, diff).hash(&mut hasher);
    hasher.finish()
}
const TAB: &str = "    ";
fn shown(text: &str) -> String {
    text.replace('\t', TAB)
}
/// Tabs are drawn as spaces but copied as they are in the file.
fn to_shown(text: &str, index: usize) -> usize {
    index + text[..index].matches('\t').count() * (TAB.len() - 1)
}
fn from_shown(text: &str, index: usize) -> usize {
    let mut position = 0;
    for (i, c) in text.char_indices() {
        let width = if c == '\t' { TAB.len() } else { c.len_utf8() };
        if position + width > index {
            return i;
        }
        position += width;
    }
    text.len()
}
fn word(text: &str, index: usize) -> Range<usize> {
    let part = |c: char| c.is_alphanumeric() || c == '_';
    let start = text[..index]
        .char_indices()
        .rev()
        .take_while(|(_, c)| part(*c))
        .last()
        .map_or(index, |(i, _)| i);
    let end = text[index..]
        .find(|c| !part(c))
        .map_or(text.len(), |i| index + i);
    start..end
}

impl Workspace {
    fn review_cell(
        &self,
        line: Line,
        (row, right): (usize, bool),
        width: f32,
        source: u64,
        cx: &mut Context<Self>,
    ) -> Div {
        let (fg, bg) = match line.mark {
            '+' => (MINT, 0x14342e),
            '-' => (0xff9c9c, 0x41232d),
            _ => (TEXT, BASE),
        };
        let base = div()
            .w(px(width))
            .flex_shrink_0()
            .bg(rgb(bg))
            .text_color(rgb(fg))
            .px_1()
            .py(px(2.));
        if line.number == 0 {
            return base;
        }
        let selected = self
            .review
            .as_ref()
            .filter(|s| s.source == source)
            .and_then(|s| s.range(row, right, line.text))
            .filter(|range| !range.is_empty())
            .map(|r| to_shown(line.text, r.start)..to_shown(line.text, r.end));
        let style = HighlightStyle {
            background_color: Some(rgb(0x3d5f8f).into()),
            ..Default::default()
        };
        let content = StyledText::new(shown(line.text))
            .with_highlights(selected.into_iter().map(|range| (range, style)));
        let layout = content.layout().clone();
        let text = line.text.to_owned();
        let place = move |position| {
            let (Ok(index) | Err(index)) = layout.index_for_position(position);
            from_shown(&text, index)
        };
        let drag = place.clone();
        let text = line.text.to_owned();
        base.flex()
            .items_start()
            .cursor_text()
            .child(
                div()
                    .flex_shrink_0()
                    .whitespace_nowrap()
                    .child(format!("{:>4} {} ", line.number, line.mark)),
            )
            .child(div().flex_1().min_w_0().child(content))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |s, e: &MouseDownEvent, w, cx| {
                    let index = place(e.position);
                    let range = match e.click_count {
                        1 => index..index,
                        2 => word(&text, index),
                        _ => 0..text.len(),
                    };
                    s.review = Some(Selection {
                        source,
                        right,
                        from: (row, range.start),
                        to: (row, range.end),
                        dragging: e.click_count == 1,
                    });
                    w.focus(&s.review_focus);
                    cx.notify();
                }),
            )
            .on_mouse_move(cx.listener(move |s, e: &MouseMoveEvent, _, cx| {
                let Some(selection) = &mut s.review else {
                    return;
                };
                if !selection.dragging || selection.source != source {
                    return;
                }
                if !e.dragging() {
                    selection.dragging = false;
                    return;
                }
                // Over the other column, take the line up to the nearest side.
                let index = match (selection.right, right) {
                    (a, b) if a == b => drag(e.position),
                    (true, _) => 0,
                    (false, _) => usize::MAX,
                };
                if selection.to != (row, index) {
                    selection.to = (row, index);
                    cx.notify();
                }
            }))
    }
    /// The selection or, without one, every change as Git shows it.
    fn copy_review(&mut self, all: bool, cx: &mut Context<Self>) {
        let text = match self.selected_review() {
            Some(text) => text,
            None if all => self.git.diff.clone(),
            None => return,
        };
        self.copy(text, cx);
    }
    fn selected_review(&self) -> Option<String> {
        let selection = self.review.as_ref()?;
        let (path, staged) = self.git.selected.as_ref()?;
        let diff = &self.git.diff;
        // The columns depend on the width of the window that drew them.
        let split = [false, true]
            .into_iter()
            .find(|split| identity(path, *staged, *split, diff) == selection.source)?;
        Some(selection.text(&lines(diff, split), split)).filter(|text| !text.is_empty())
    }
    pub(super) fn git_review(
        &self,
        path: &Path,
        staged: bool,
        width: f32,
        floating: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let git = &self.git;
        let split = width >= 670.;
        let mut toolbar = row()
            .child(
                button("back", "‹ Cambios", false).on_click(cx.listener(|s, _, _, cx| {
                    s.git_revision += 1;
                    s.git.selected = None;
                    cx.notify();
                })),
            )
            .child(div().flex_1().truncate().child(path.display().to_string()));
        if !floating {
            toolbar = toolbar.child(
                button(
                    "expand-review",
                    if self.zoom == Some(Git) {
                        "Restaurar"
                    } else {
                        "Ampliar"
                    },
                    false,
                )
                .on_click(cx.listener(|s, _, _, cx| {
                    s.zoom = if s.zoom == Some(Git) { None } else { Some(Git) };
                    cx.notify();
                })),
            );
        }
        let file = path.to_owned();
        let info = row()
            .child(div().flex_1().truncate().child(if staged {
                "Preparado"
            } else {
                "Sin preparar"
            }))
            .child(
                div()
                    .text_color(rgb(MINT))
                    .child(format!("+{}", git.counts.0)),
            )
            .child(
                div()
                    .text_color(rgb(0xff9c9c))
                    .child(format!("−{}", git.counts.1)),
            )
            .child(
                button(
                    "copy-review",
                    if self.selected_review().is_some() {
                        "Copiar selección"
                    } else {
                        "Copiar todo"
                    },
                    false,
                )
                .on_click(cx.listener(|s, _, _, cx| s.copy_review(true, cx))),
            )
            .child(
                button(
                    "prepare-one",
                    if staged { "Retirar" } else { "+ Preparar" },
                    !staged,
                )
                .on_click(cx.listener(move |s, _, w, cx| {
                    s.git_action(
                        if staged {
                            git::Action::Unstage(file.clone())
                        } else {
                            git::Action::Stage(file.clone())
                        },
                        w,
                        cx,
                    );
                })),
            );
        let mut pane = div()
            .size_full()
            .flex()
            .flex_col()
            .p_2()
            .gap_2()
            .child(toolbar)
            .child(info);
        let w = (width - 24.) / if split { 2. } else { 1. };
        if split {
            pane = pane.child(
                row()
                    .text_color(rgb(MUTED))
                    .child(div().w(px(w)).child(if staged {
                        "Último commit"
                    } else {
                        "Índice de Git"
                    }))
                    .child(if staged {
                        "Preparado para commit"
                    } else {
                        "Archivo actual"
                    }),
            );
        }
        let mut body = div()
            .id(SharedString::from(format!(
                "review-{staged}-{}",
                path.display()
            )))
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .font_family(terminal::FONT_FAMILY)
            .text_size(px(12.))
            .bg(rgb(BASE))
            .track_focus(&self.review_focus)
            .on_key_down(cx.listener(|s, e: &KeyDownEvent, _, cx| {
                if e.keystroke.modifiers.control && e.keystroke.key.eq_ignore_ascii_case("c") {
                    s.copy_review(false, cx);
                    cx.stop_propagation();
                }
            }));
        let source = identity(path, staged, split, &git.diff);
        for (i, entry) in lines(&git.diff, split).into_iter().enumerate() {
            body = match entry {
                Entry::Note(text) => {
                    body.child(div().p_2().text_color(rgb(MUTED)).child(text.to_owned()))
                }
                Entry::Pair(a, b) if split => body.child(
                    row()
                        .items_start()
                        .gap_0()
                        .child(self.review_cell(a, (i, false), w, source, cx))
                        .child(self.review_cell(b, (i, true), w, source, cx)),
                ),
                Entry::Pair(a, b) => {
                    let line = if b.number > 0 { b } else { a };
                    body.child(self.review_cell(line, (i, false), w, source, cx))
                }
            };
        }
        if git.diff.lines().count() > 500 {
            body = body.child("Vista limitada a las primeras 500 líneas");
        }
        pane.child(body)
    }
}

#[cfg(test)]
mod tests {
    use super::{Entry, Selection, from_shown, lines, to_shown, word};
    #[test]
    fn aligns_replacements_and_resets_numbers() {
        let diff = "@@ -2,3 +2,2 @@\n-old\n-extra\n+new\n same\n@@ -32 +31 @@\n+tail";
        let rows = lines(diff, true);
        assert!(matches!(rows[0],Entry::Pair(a,b) if a.text=="old" && b.text=="new"));
        assert!(matches!(rows[1],Entry::Pair(a,b) if a.number==3 && b.number==0));
        assert!(matches!(rows[2],Entry::Pair(a,b) if a.number==4 && b.number==3));
        assert!(matches!(rows[4],Entry::Pair(_,b) if b.number==31));
        assert_eq!(lines(diff, false).len(), 6);
    }
    #[test]
    fn copies_the_selected_code_without_numbers_or_marks() {
        let diff = "@@ -1,3 +1,3 @@\n fn á() {\n-\told();\n+\tnew();\n }";
        let select = |right, from, to| Selection {
            source: 0,
            right,
            from,
            to,
            dragging: false,
        };
        let split = lines(diff, true);
        assert_eq!(
            select(true, (0, 3), (2, 1)).text(&split, true),
            "á() {\n\tnew();\n}"
        );
        // Dragging upwards selects the same text.
        assert_eq!(
            select(false, (1, 4), (0, 0)).text(&split, true),
            "fn á() {\n\told"
        );
        // Over the other column it takes the whole line.
        let whole = select(false, (1, 1), (1, usize::MAX));
        assert_eq!(whole.text(&split, true), "old();");
        let single = lines(diff, false);
        let all = select(false, (0, 0), (3, 1)).text(&single, false);
        assert_eq!(all, "fn á() {\n\told();\n\tnew();\n}");
        assert_eq!(select(false, (2, 1), (2, 1)).text(&single, false), "");
    }
    #[test]
    fn tabs_and_words_keep_their_place() {
        let text = "\tá_b\tc";
        for (i, _) in text.char_indices() {
            assert_eq!(from_shown(text, to_shown(text, i)), i);
        }
        assert_eq!((from_shown(text, 2), from_shown(text, 99)), (0, text.len()));
        assert_eq!(&text[word(text, 3)], "á_b");
        assert_eq!(word("a + b", 2), 2..2);
    }
}
