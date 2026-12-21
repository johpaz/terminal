use super::*;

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

fn cell(line: Line, width: f32) -> Div {
    let (fg, bg) = match line.mark {
        '+' => (MINT, 0x14342e),
        '-' => (0xff9c9c, 0x41232d),
        _ => (TEXT, BASE),
    };
    let mut d = div()
        .w(px(width))
        .flex_shrink_0()
        .bg(rgb(bg))
        .text_color(rgb(fg))
        .px_1()
        .py(px(2.));
    if line.number != 0 {
        d = d.child(format!(
            "{:>4} {} {}",
            line.number,
            line.mark,
            line.text.replace('\t', "    ")
        ));
    }
    d
}

impl Workspace {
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
            .bg(rgb(BASE));
        for entry in lines(&git.diff, split) {
            body = match entry {
                Entry::Note(text) => {
                    body.child(div().p_2().text_color(rgb(MUTED)).child(text.to_owned()))
                }
                Entry::Pair(a, b) if split => {
                    body.child(row().items_start().child(cell(a, w)).child(cell(b, w)))
                }
                Entry::Pair(a, b) => body.child(cell(if b.number > 0 { b } else { a }, w)),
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
    use super::{Entry, lines};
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
}
