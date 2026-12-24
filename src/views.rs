use super::*;
mod agent;
mod review;
pub use agent::Access;
use gpui_component::{Icon, IconName, input::Input};
use panels::Region;
pub use review::Selection;
use std::sync::{Arc, LazyLock};

static LOGO: LazyLock<Arc<Image>> = LazyLock::new(|| {
    Arc::new(Image::from_bytes(
        ImageFormat::Png,
        include_bytes!("../assets/terminal-gpui.png").to_vec(),
    ))
});
pub const BASE: u32 = 0x10131a;
const SURFACE: u32 = 0x191e28;
const STRIP: u32 = 0x202633;
/// Height of the row that asks about a site.
const QUESTION: f32 = 36.;
pub const MINT: u32 = 0x72e6bf;
pub const TEXT: u32 = 0xdbe3ef;
pub const MUTED: u32 = 0x98a8bf;

fn file_kind(path: &Path) -> (&'static str, u32) {
    let name = path
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .to_ascii_lowercase();
    match name.as_str() {
        ".gitignore" | ".gitattributes" | ".gitmodules" => return ("Git", 0xf99778),
        "dockerfile" | "containerfile" => return ("Docker", 0x7fc4ff),
        "makefile" | "justfile" => return ("Build", 0xe3b784),
        "readme" | "license" => return ("Doc", 0xa5b9df),
        ".env" => return ("Env", 0xeac474),
        _ if name.starts_with(".env.") => return ("Env", 0xeac474),
        _ => {}
    }
    match name
        .rsplit_once('.')
        .map(|(_, ext)| ext)
        .unwrap_or_default()
    {
        "rs" => ("RS", 0xffa47e),
        "js" | "mjs" | "cjs" => ("JS", 0xfade72),
        "jsx" => ("JSX", 0x74d7ff),
        "ts" | "mts" | "cts" => ("TS", 0x72b8ff),
        "tsx" => ("TSX", 0x74d7ff),
        "vue" => ("Vue", MINT),
        "svelte" => ("SV", 0xffa47e),
        "html" | "htm" => ("HTML", 0xffa47e),
        "css" | "scss" | "sass" | "less" => ("CSS", 0xc3a1ff),
        "py" | "pyi" => ("Py", 0x83caff),
        "go" => ("Go", 0x7fdef0),
        "java" => ("Java", 0xffab80),
        "c" | "h" => ("C", 0x94baff),
        "cpp" | "hpp" | "cc" | "cxx" => ("C++", 0x94baff),
        "cs" => ("C#", 0xc3a1ff),
        "sh" | "bash" | "zsh" | "fish" => ("SH", MINT),
        "json" | "jsonc" | "json5" => ("JSON", 0xfade72),
        "toml" => ("TOML", 0xffa47e),
        "yaml" | "yml" => ("YML", 0xd2abff),
        "ini" | "conf" | "cfg" | "xml" => ("Cfg", 0xd2abff),
        "lock" | "lockb" => ("Lock", MUTED),
        "md" | "mdx" | "markdown" => ("MD", 0x8fc5ff),
        "txt" | "log" => ("TXT", MUTED),
        "sql" | "db" | "sqlite" | "sqlite3" => ("DB", 0x86c8ff),
        "svg" => ("SVG", 0xe5abdb),
        "png" | "jpg" | "jpeg" | "gif" | "ico" | "webp" | "avif" => ("Img", 0xe5abdb),
        "pdf" => ("PDF", 0xff8f96),
        "zip" | "gz" | "tar" | "xz" | "7z" => ("Zip", 0xeac474),
        _ => ("", MUTED),
    }
}

fn git_label(state: &str) -> &str {
    match state {
        "??" => "Nuevo",
        other => other.trim(),
    }
}

pub fn row() -> Div {
    div().flex().items_center().gap_1().flex_shrink_0()
}
fn area(r: Rect) -> Div {
    div()
        .absolute()
        .left(px(r.x))
        .top(px(r.y))
        .w(px(r.w.max(0.)))
        .h(px(r.h.max(0.)))
        .overflow_hidden()
}
pub fn button(
    id: impl Into<SharedString>,
    label: impl Into<SharedString>,
    active: bool,
) -> Stateful<Div> {
    div()
        .id(id.into())
        .flex_shrink_0()
        .px_2()
        .h(px(26.))
        .flex()
        .items_center()
        .rounded_md()
        .cursor_pointer()
        .bg(rgb(if active { 0x25483f } else { STRIP }))
        .text_color(rgb(if active { MINT } else { TEXT }))
        .hover(|s| s.bg(rgb(0x344155)).text_color(rgb(0xffffff)))
        .child(label.into())
}
struct DragLabel(String);
impl Render for DragLabel {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .p_2()
            .bg(rgb(STRIP))
            .text_color(rgb(MINT))
            .child(self.0.clone())
    }
}
struct Float {
    workspace: Entity<Workspace>,
    panel: Panel,
}
impl Render for Float {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let size = w.viewport_size();
        let pane = self.workspace.update(cx, |s, cx| {
            let r = Rect {
                x: 0.,
                y: 0.,
                w: size.width.into(),
                h: size.height.into(),
            };
            s.pane(r, vec![self.panel], self.panel, true, w, cx)
        });
        terminal::share_copies(div().size_full()).child(pane)
    }
}
impl Workspace {
    fn label(&self, p: Panel) -> String {
        match p {
            Files => "Archivos".into(),
            Editor => "Editor".into(),
            Git => "Git".into(),
            Browser => "Navegador".into(),
            Term(id) => self.layout.session_name(id),
        }
    }
    /// Includes the folder: the browser finds its window by this title.
    fn float_title(&self, p: Panel) -> String {
        format!("{} · {}", self.label(p), self.root.display())
    }
    fn detach(&mut self, p: Panel, cx: &mut Context<Self>) {
        let workspace = cx.entity();
        let title = self.float_title(p);
        self.detached.insert(p);
        self.zoom = None;
        if p == Browser {
            self.web.take();
            self.web_visible = false;
        }
        cx.notify();
        cx.defer(move |cx| {
            let owner = workspace.clone();
            let result = cx.open_window(window_options(), move |w, cx| {
                w.set_window_title(&title);
                let weak = owner.downgrade();
                w.on_window_should_close(cx, move |_, cx| {
                    let _ = weak.update(cx, |s, cx| {
                        s.detached.remove(&p);
                        if p == Browser {
                            s.web.take();
                            s.web_visible = false;
                        }
                        cx.notify();
                    });
                    true
                });
                let view = cx.new(|cx| {
                    cx.observe(&owner, |_, _, cx| cx.notify()).detach();
                    Float {
                        workspace: owner,
                        panel: p,
                    }
                });
                cx.new(|cx| Root::new(view, w, cx))
            });
            if let Err(e) = result {
                workspace.update(cx, |s, cx| {
                    s.detached.remove(&p);
                    s.status = e.to_string();
                    cx.notify()
                })
            }
        });
    }
    fn pane(
        &mut self,
        r: Rect,
        tabs: Vec<Panel>,
        p: Panel,
        floating: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let mut header = row().h(px(36.)).px_1().bg(rgb(STRIP));
        let mut strip = row()
            .id(SharedString::from(format!("strip-{p:?}")))
            .flex_1()
            .min_w_0()
            .overflow_x_scroll();
        for tab in tabs {
            let label = self.label(tab);
            strip = strip.child(
                button(format!("tab-{tab:?}"), label.clone(), p == tab)
                    .on_click(cx.listener(move |s, _, w, cx| {
                        if !floating {
                            s.activate(tab, w, cx)
                        }
                    }))
                    .on_drag(tab, move |_, _, _, cx| cx.new(|_| DragLabel(label.clone()))),
            );
        }
        header = header.child(strip);
        if let Term(id) = p
            && r.w > 410.
            && let Some(session) = self.terms.get(&id)
        {
            for (up, label) in [(true, "PgUp"), (false, "PgDn")] {
                let session = session.clone();
                header = header.child(
                    button(format!("page-{id}-{label}"), label, false)
                        .px_1()
                        .on_click(cx.listener(move |_, _, w, cx| {
                            session.update(cx, |s, cx| {
                                w.focus(&s.focus);
                                s.page(up);
                                cx.notify();
                            });
                        })),
                );
            }
        }
        if !floating {
            for (key, label) in [
                ("side", "◫"),
                ("below", "⊟"),
                ("detach", "↗"),
                ("min", "−"),
                ("max", if self.zoom.is_some() { "❐" } else { "□" }),
            ] {
                let tooltip = match key {
                    "side" => "Dividir lado a lado",
                    "below" => "Dividir arriba y abajo",
                    "min" => "Minimizar grupo",
                    "max" => "Maximizar o restaurar",
                    _ => "Separar en otra ventana",
                };
                header = header.child(
                    button(format!("{key}-{p:?}"), label, false)
                        .tooltip(move |w, cx| {
                            gpui_component::tooltip::Tooltip::new(tooltip).build(w, cx)
                        })
                        .px_1()
                        .on_click(cx.listener(move |s, _, w, cx| {
                            s.active = p;
                            match key {
                                "side" | "below" => {
                                    let axis = Some(key == "below");
                                    if let Some(Node::Tabs { items, .. }) = s.layout.tree.group(p)
                                        && let Some(target) = items.iter().copied().find(|t| {
                                            *t != p
                                                && !s.layout.hidden.contains(t)
                                                && !s.detached.contains(t)
                                        })
                                    {
                                        s.layout.tree.remove(p);
                                        s.layout.tree.add(p, target, axis);
                                        s.zoom = None;
                                        s.save_layout();
                                    } else {
                                        s.launch("Shell".into(), axis, w, cx)
                                    }
                                }
                                "detach" => s.detach(p, cx),
                                "min" => s.minimize(p, cx),
                                _ => s.zoom = if s.zoom.is_some() { None } else { Some(p) },
                            }
                            cx.notify();
                        })),
                );
            }
            if let Term(id) = p {
                header = header.child(button(format!("close-{id}"), "×", false).px_1().on_click(
                    cx.listener(move |s, _, _, cx| {
                        s.terms.remove(&id);
                        if id == 0 {
                            s.layout.hidden.insert(p);
                            s.zoom = None;
                            s.save_layout();
                            cx.notify();
                        } else {
                            s.layout.tree.remove(p);
                            s.layout.hidden.remove(&p);
                            s.layout.close_profile(id);
                            s.zoom = None;
                            s.last_term = 0;
                            s.active = Term(0);
                            s.save_layout();
                            cx.notify()
                        }
                    }),
                ));
            }
        }
        let body = match p {
            Files => self.files(cx).into_any_element(),
            Git => self.git_view(r.w, floating, cx).into_any_element(),
            Browser => self.browser_view(r, w, cx).into_any_element(),
            Editor => self.edit_view(cx).into_any_element(),
            Term(id) => {
                if let Some(session) = self.terms.get(&id).filter(|t| !t.read(cx).finished) {
                    div()
                        .size_full()
                        .p_1()
                        .child(session.clone())
                        .into_any_element()
                } else {
                    div()
                        .p_3()
                        .child(
                            button(
                                format!("start-{id}"),
                                format!("Iniciar {}", self.label(p)),
                                true,
                            )
                            .on_click(cx.listener(
                                move |s, _, w, cx| {
                                    s.start(id, cx);
                                    if let Some(t) = s.terms.get(&id) {
                                        w.focus(&t.read(cx).focus)
                                    }
                                    cx.notify()
                                },
                            )),
                        )
                        .into_any_element()
                }
            }
        };
        area(r)
            .bg(rgb(SURFACE))
            .text_color(rgb(TEXT))
            .text_size(px(13.))
            .flex()
            .flex_col()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |s, _, _, _| {
                    if !floating {
                        s.active = p;
                        if let Term(id) = p {
                            s.last_term = id
                        }
                    }
                }),
            )
            .child(
                header
                    .drag_over::<Panel>(|style, _, _, _| style.bg(rgb(0x346857)))
                    .on_drop(cx.listener(move |s, from: &Panel, w, cx| {
                        if !floating && *from != p && !s.detached.contains(from) {
                            s.layout.tree.remove(*from);
                            s.layout.tree.add(*from, p, None);
                            s.activate(*from, w, cx);
                        }
                    })),
            )
            .child(div().flex_1().min_h_0().overflow_hidden().child(body))
    }
    fn browser_view(&mut self, r: Rect, w: &mut Window, cx: &mut Context<Self>) -> Div {
        if self.web.is_none() && self.web_error.is_empty() && !self.layout.url.is_empty() {
            let title = if self.detached.contains(&Browser) {
                self.float_title(Browser)
            } else {
                projects::window_title(&self.root)
            };
            match browser::open(&title, &self.layout.url) {
                Ok(web) => self.web = Some(web),
                Err(e) => self.web_error = e.to_string(),
            }
        }
        let question = self.agent_question(cx);
        // The page is a window of its own, so it makes room for the question.
        let shift = if question.is_some() { QUESTION } else { 0. };
        let r = Rect {
            y: r.y + shift,
            h: r.h - shift,
            ..r
        };
        if let Some(web) = &self.web
            && r.h > 76.
        {
            browser::position(web, r, w.scale_factor());
            if !self.web_visible {
                let _ = web.set_visible(true);
                self.web_visible = true;
                self.web_hidden = None;
            }
        }
        let mut bar = row().h(px(40.)).px_1();
        for (id, label) in [("back", "←"), ("next", "→"), ("reload", "↻")] {
            bar = bar.child(button(id, label, false).px_1().on_click(cx.listener(
                move |s, _, _, _| {
                    if let Some(web) = &s.web {
                        let _ = match id {
                            "back" => web.evaluate_script("history.back()"),
                            "next" => web.evaluate_script("history.forward()"),
                            _ => web.reload(),
                        };
                    }
                },
            )));
        }
        bar = bar
            .child(div().flex_1().min_w_0().child(Input::new(&self.address)))
            .child(button("go", "Ir", true).on_click(cx.listener(|s, _, _, cx| s.navigate(cx))))
            .child(self.agent_button(cx))
            .child(
                button("external", "↗", false).on_click(cx.listener(|s, _, _, cx| {
                    if let Ok(url) = browser::address(&s.address.read(cx).value()) {
                        cx.open_url(&url)
                    }
                })),
            );
        let mut page = div()
            .size_full()
            .flex()
            .flex_col()
            .child(bar)
            .children(question);
        if self.layout.url.is_empty() {
            let mut links = row();
            for port in [5173, 3000, 8080] {
                links = links.child(
                    button(format!("port-{port}"), format!(":{port}"), false).on_click(
                        cx.listener(move |s, _, w, cx| {
                            s.address.update(cx, |e, cx| {
                                e.set_value(format!("http://localhost:{port}"), w, cx)
                            });
                            s.navigate(cx)
                        }),
                    ),
                );
            }
            page = page.child(
                div()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap_3()
                    .child(
                        div()
                            .text_color(rgb(MINT))
                            .text_size(px(22.))
                            .child("Vista previa"),
                    )
                    .child(div().text_color(rgb(MUTED)).child("Abre tu servidor local"))
                    .child(links),
            );
        } else if !self.web_error.is_empty() {
            page = page.child(div().p_3().child(self.web_error.clone()).child(
                button("retry", "Reintentar", true).on_click(cx.listener(|s, _, _, cx| {
                    s.web_error.clear();
                    cx.notify()
                })),
            ));
        }
        page
    }
    fn edit_view(&self, cx: &mut Context<Self>) -> Div {
        let Some(file) = &self.file else {
            return div().p_4().child("Abre un archivo del proyecto");
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(
                row()
                    .p_1()
                    .child(
                        button("save", "Guardar", true)
                            .on_click(cx.listener(|s, _, w, cx| s.save_file(w, cx))),
                    )
                    .child(button("discard", "Descartar", false).on_click(cx.listener(
                        |s, _, w, cx| {
                            if let Some(path) = s.file.clone() {
                                s.editor
                                    .update(cx, |e, cx| e.set_value(s.original.clone(), w, cx));
                                s.open_file(path, w, cx)
                            }
                        },
                    )))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .child(file.file_name().unwrap().to_string_lossy().into_owned()),
                    )
                    .child(
                        div()
                            .flex_shrink_0()
                            .px_2()
                            .text_color(rgb(MINT))
                            .child(editor::language(file).name()),
                    ),
            )
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .font_family(terminal::FONT_FAMILY)
                    .child(Input::new(&self.editor).h_full().appearance(false)),
            )
    }
    fn files(&self, cx: &mut Context<Self>) -> Div {
        let mut list = div().id("tree").size_full().overflow_y_scroll().p_1();
        let mut paths = Vec::new();
        collect(&self.root, &self.expanded, 0, &mut paths);
        // The active repository goes last because its snapshot is the most recent.
        let others = self.repos.iter().filter(|r| r.path != self.repo);
        let states: BTreeMap<PathBuf, &str> = others
            .map(|r| (&r.path, &r.changes))
            .chain([(&self.repo, &self.git.changes)])
            .flat_map(|(repo, changes)| {
                changes
                    .iter()
                    .map(move |(state, file)| (repo.join(file), state.as_str()))
            })
            .collect();
        for (i, (path, is_dir, depth)) in paths.into_iter().enumerate() {
            let (kind, tint) = file_kind(&path);
            let symbol = if is_dir || kind.is_empty() {
                let icon = if !is_dir {
                    IconName::File
                } else if self.expanded.contains(&path) {
                    IconName::FolderOpen
                } else {
                    IconName::Folder
                };
                Icon::new(icon)
                    .size(px(15.))
                    .text_color(rgb(if is_dir { 0x8fbfff } else { MUTED }))
                    .into_any_element()
            } else {
                div()
                    .text_size(px(10.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(rgb(tint))
                    .child(kind)
                    .into_any_element()
            };
            let marker = states.get(&path).map_or("", |state| git_label(state));
            let label = path.file_name().unwrap().to_string_lossy().into_owned();
            let insert = path.clone();
            list =
                list.child(
                    row()
                        .pl(px(depth as f32 * 13.))
                        .child(
                            div()
                                .id(("file", i))
                                .flex()
                                .items_center()
                                .gap_1()
                                .cursor_pointer()
                                .rounded_md()
                                .h(px(26.))
                                .hover(|s| s.bg(rgb(STRIP)))
                                .child(
                                    div()
                                        .flex()
                                        .justify_center()
                                        .flex_shrink_0()
                                        .w(px(32.))
                                        .child(symbol),
                                )
                                .child(div().flex_1().min_w_0().truncate().child(label))
                                .child(
                                    div()
                                        .flex_shrink_0()
                                        .text_size(px(11.))
                                        .text_color(rgb(MINT))
                                        .child(marker.to_owned()),
                                )
                                .flex_1()
                                .min_w_0()
                                .overflow_hidden()
                                .bg(rgb(SURFACE))
                                .text_color(rgb(TEXT))
                                .on_click(cx.listener(move |s, _, w, cx| {
                                    if is_dir {
                                        if !s.expanded.remove(&path) {
                                            s.expanded.insert(path.clone());
                                        }
                                        cx.notify()
                                    } else {
                                        s.open_file(path.clone(), w, cx)
                                    }
                                })),
                        )
                        .child(button(format!("path-{i}"), "→", false).px_1().on_click(
                            cx.listener(move |s, _, w, cx| {
                                let id = s.last_term;
                                if let Some(t) = s.terms.get(&id) {
                                    let value = insert.to_string_lossy();
                                    if !value.contains(['\r', '\n']) {
                                        t.update(cx, |t, _| {
                                            t.paste(&format!(
                                                "'{}' ",
                                                value.replace('\'', "'\"'\"'")
                                            ))
                                        });
                                        s.activate(Term(id), w, cx)
                                    }
                                }
                            }),
                        )),
                );
        }
        let mut panel = div().size_full().flex().flex_col();
        if let Some(input) = &self.new_file {
            let mut form = div()
                .p_1()
                .flex()
                .flex_col()
                .gap_1()
                .flex_shrink_0()
                .child(Input::new(input))
                .child(
                    row()
                        .child(
                            button("create-file", "Crear", true)
                                .on_click(cx.listener(|s, _, w, cx| s.create_file(w, cx))),
                        )
                        .child(
                            button("cancel-file", "Cancelar", false).on_click(cx.listener(
                                |s, _, w, cx| {
                                    s.new_file = None;
                                    w.focus(&s.focus);
                                    cx.notify();
                                },
                            )),
                        ),
                );
            if !self.file_error.is_empty() {
                form = form.child(
                    div()
                        .text_color(rgb(0xffac91))
                        .child(self.file_error.clone()),
                );
            }
            panel = panel.child(form);
        } else {
            panel = panel.child(
                row().p_1().child(
                    button("new-file", "+ Nuevo archivo", false)
                        .on_click(cx.listener(|s, _, w, cx| s.begin_file(w, cx))),
                ),
            );
        }
        panel.child(div().flex_1().min_h_0().child(list))
    }
    fn publish_view(&self, cx: &mut Context<Self>) -> Div {
        let git = &self.git;
        let mut panel = div()
            .size_full()
            .flex()
            .flex_col()
            .p_3()
            .gap_3()
            .overflow_hidden()
            .child(
                row()
                    .child(button("back-git", "‹ Cambios", false).on_click(cx.listener(
                        |s, _, _, cx| {
                            s.publishing = false;
                            cx.notify();
                        },
                    )))
                    .child(
                        div()
                            .text_color(rgb(MINT))
                            .child(format!("Push · {}", self.git_title())),
                    ),
            );
        if git.remote.is_empty() {
            panel = panel
                .child("Repositorio de GitHub")
                .child(Input::new(&self.repo_input))
                .child(
                    div()
                        .text_color(rgb(MUTED))
                        .child("Escribe un nombre o pega la URL de un repositorio existente."),
                );
            match &self.lookup {
                git::Lookup::Checking => panel = panel.child("Consultando GitHub…"),
                git::Lookup::Error(error) => {
                    panel = panel
                        .child(div().text_color(rgb(0xffce82)).child(error.clone()))
                        .child(
                            row().child(
                                button("retry-github", "Volver a comprobar", false)
                                    .on_click(cx.listener(|s, _, _, cx| s.check_repo(cx))),
                            ),
                        );
                }
                git::Lookup::Found { name, visibility } => {
                    let slug = name.clone();
                    let input = if self
                        .repo_input
                        .read(cx)
                        .value()
                        .trim()
                        .starts_with("git@github.com:")
                    {
                        format!("git@github.com:{name}.git")
                    } else {
                        name.clone()
                    };
                    panel = panel
                        .child(
                            div()
                                .p_2()
                                .rounded_md()
                                .bg(rgb(STRIP))
                                .child(div().text_color(rgb(MINT)).child(name.clone()))
                                .child(format!("Repositorio existente · {visibility}")),
                        )
                        .child(
                            row()
                                .child(button("connect", "Conectar", true).on_click(cx.listener(
                                    move |s, _, w, cx| {
                                        s.git_action(git::Action::Connect(input.clone()), w, cx);
                                    },
                                )))
                                .child(button("view-repo", "Ver en GitHub", false).on_click(
                                    move |_, _, cx| {
                                        cx.open_url(&format!("https://github.com/{slug}"))
                                    },
                                )),
                        );
                }
                git::Lookup::Missing(name) => {
                    let full = name.clone();
                    let mut choices = row();
                    for visibility in [git::Visibility::Private, git::Visibility::Public] {
                        choices = choices.child(
                            button(
                                visibility.label(),
                                visibility.label(),
                                self.visibility == visibility,
                            )
                            .on_click(cx.listener(
                                move |s, _, _, cx| {
                                    s.visibility = visibility;
                                    cx.notify();
                                },
                            )),
                        );
                    }
                    let public = self.visibility == git::Visibility::Public;
                    panel = panel
                        .child(
                            div()
                                .p_2()
                                .rounded_md()
                                .bg(rgb(STRIP))
                                .child(div().text_color(rgb(MUTED)).child("Nuevo repositorio"))
                                .child(div().text_color(rgb(MINT)).child(name.clone())),
                        )
                        .child(choices)
                        .child(
                            div()
                                .text_color(rgb(if public { 0xffce82 } else { MUTED }))
                                .child(if public {
                                    "Cualquier persona podrá ver el código que subas."
                                } else {
                                    "Solo las personas con acceso podrán ver el código."
                                }),
                        )
                        .child(
                            row().child(
                                button(
                                    "new-repo",
                                    if public {
                                        "Crear repositorio público"
                                    } else {
                                        "Crear repositorio privado"
                                    },
                                    true,
                                )
                                .on_click(cx.listener(
                                    move |s, _, w, cx| {
                                        s.git_action(
                                            git::Action::Create(full.clone(), s.visibility),
                                            w,
                                            cx,
                                        );
                                    },
                                )),
                            ),
                        );
                }
            }
            panel = panel.child(
                div()
                    .text_color(rgb(MUTED))
                    .child("El código se sube al confirmar Push en el siguiente paso."),
            );
        } else if git.history.is_empty() || git.branch == "HEAD" {
            panel = panel.child("Necesitas una rama con al menos un commit para hacer Push.");
        } else {
            panel = panel.child("Subir los commits de esta rama").child(
                div()
                    .text_color(rgb(MUTED))
                    .child(format!("Último commit · {}", git.history[0])),
            );
            for (i, name) in git.remote.iter().enumerate() {
                panel = panel.child(
                    div()
                        .text_color(rgb(MINT))
                        .child(git.destinations[i].clone()),
                );
                let remote = name.clone();
                let branch = git.branch.clone();
                panel = panel.child(
                    row().child(
                        button(
                            format!("push-{i}"),
                            format!("Push a {name}/{}", git.branch),
                            true,
                        )
                        .on_click(cx.listener(move |s, _, w, cx| {
                            s.git_action(git::Action::Push(remote.clone(), branch.clone()), w, cx)
                        })),
                    ),
                );
            }
        }
        panel.child(
            div()
                .id("publish-note")
                .min_h_0()
                .overflow_y_scroll()
                .text_color(rgb(TEXT))
                .child(self.publish_note.clone()),
        )
    }
    fn git_view(&self, width: f32, floating: bool, cx: &mut Context<Self>) -> Div {
        let git = &self.git;
        if self.publishing {
            return self.publish_view(cx);
        }
        if let Some((path, staged)) = &git.selected {
            return self.git_review(path, *staged, width, floating, cx);
        }
        let count = git
            .changes
            .iter()
            .filter(|(state, _)| git::in_group(state, true))
            .count();
        let mut panel = div()
            .size_full()
            .flex()
            .flex_col()
            .p_2()
            .gap_2()
            .overflow_hidden();
        if self.repos.len() > 1 {
            let mut choices = div()
                .id("repos")
                .flex()
                .flex_wrap()
                .gap_1()
                .flex_shrink_0()
                .max_h(px(90.))
                .overflow_y_scroll();
            for (i, repo) in self.repos.iter().enumerate() {
                let active = repo.path == self.repo;
                let (branch, count) = if active && !git.branch.is_empty() {
                    (&git.branch, git.changes.len())
                } else {
                    (&repo.branch, repo.changes.len())
                };
                let path = repo.path.clone();
                choices = choices.child(
                    button(
                        format!("repo-{i}"),
                        format!("{} · {branch} ({count})", self.repo_name(&repo.path)),
                        active,
                    )
                    .on_click(cx.listener(move |s, _, w, cx| s.select_repo(path.clone(), w, cx))),
                );
            }
            panel = panel.child(choices);
        } else if self.repos.is_empty() && git.branch.is_empty() {
            panel = panel.child(if self.scanned {
                "No hay repositorios Git en esta carpeta."
            } else {
                "Buscando repositorios…"
            });
        }
        let mut panel = panel
            .child(
                row()
                    .child(
                        div()
                            .flex_1()
                            .text_color(rgb(MINT))
                            .truncate()
                            .child(format!("Cambios · {}", self.git_title())),
                    )
                    .child(button("push-open", "Push ↑", true).on_click(cx.listener(
                        |s, _, _, cx| {
                            s.publish_note.clear();
                            s.publishing = true;
                            s.check_repo(cx);
                        },
                    )))
                    .child(
                        button(
                            "refresh",
                            if self.git_busy {
                                "Cargando…"
                            } else {
                                "Actualizar"
                            },
                            false,
                        )
                        .on_click(
                            cx.listener(|s, _, w, cx| s.git_action(git::Action::Refresh, w, cx)),
                        ),
                    ),
            )
            .child(
                div()
                    .flex_shrink_0()
                    .truncate()
                    .text_color(rgb(MUTED))
                    .child(format!(
                        "{}  ·  {}",
                        if git.remote.is_empty() {
                            "Solo local".to_owned()
                        } else {
                            git.remote.join(", ")
                        },
                        git.history
                            .first()
                            .map(String::as_str)
                            .unwrap_or("Sin commits")
                    )),
            );
        if !git.changes.is_empty() {
            panel = panel.child(
                div()
                    .flex_shrink_0()
                    .rounded_md()
                    .p_2()
                    .bg(rgb(STRIP))
                    .child(if count == 0 {
                        "Revisa un archivo y pulsa + para incluirlo en el commit."
                    } else {
                        "Solo los archivos preparados se incluirán en el commit."
                    }),
            );
        }
        let mut list = div().id("changes").flex_1().min_h_0().overflow_y_scroll();
        if git.changes.is_empty() && !git.branch.is_empty() {
            list = list.child(div().py_2().child("Sin cambios pendientes"));
        }
        for staged in [true, false] {
            let files = git
                .changes
                .iter()
                .enumerate()
                .filter(|(_, (state, _))| git::in_group(state, staged))
                .collect::<Vec<_>>();
            if files.is_empty() {
                continue;
            }
            let title = if staged { "Preparados" } else { "Sin preparar" };
            let mut group = row().py_1().child(
                div()
                    .flex_1()
                    .text_color(rgb(MUTED))
                    .child(format!("{title} ({})", files.len())),
            );
            if !staged && files.len() > 1 {
                let paths: Vec<_> = files.iter().map(|(_, (_, path))| path.clone()).collect();
                group = group.child(button("stage-all", "Preparar todos", false).on_click(
                    cx.listener(move |s, _, w, cx| {
                        s.git_action(git::Action::StageAll(paths.clone()), w, cx)
                    }),
                ));
            }
            list = list.child(group);
            for (i, (state, path)) in files {
                let file = path.clone();
                let name = path.display().to_string();
                let inspect = path.clone();
                let code = state.as_bytes()[usize::from(!staged)];
                let (label, color) = match code {
                    b'?' | b'A' => ("Nuevo", MINT),
                    b'D' => ("Eliminado", 0xff8888),
                    b'M' => ("Modificado", 0xffce82),
                    _ => (git_label(state), TEXT),
                };
                list = list.child(
                    row()
                        .py(px(2.))
                        .child(
                            button(
                                format!("stage-{staged}-{i}"),
                                if staged { "−" } else { "+" },
                                !staged,
                            )
                            .on_click(cx.listener(
                                move |s, _, w, cx| {
                                    s.git_action(
                                        if staged {
                                            git::Action::Unstage(file.clone())
                                        } else {
                                            git::Action::Stage(file.clone())
                                        },
                                        w,
                                        cx,
                                    )
                                },
                            )),
                        )
                        .child(
                            div()
                                .id(SharedString::from(format!("inspect-{staged}-{i}")))
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .items_center()
                                .gap_2()
                                .h(px(26.))
                                .px_1()
                                .rounded_md()
                                .cursor_pointer()
                                .bg(rgb(SURFACE))
                                .hover(|d| d.bg(rgb(0x344155)))
                                .child(div().text_color(rgb(color)).child(label.to_owned()))
                                .child(div().flex_1().truncate().child(path.display().to_string()))
                                .child(div().text_color(rgb(0x89bfff)).child("Ver ›"))
                                .on_mouse_down(
                                    MouseButton::Right,
                                    cx.listener(move |s, _, _, cx| s.copy(name.clone(), cx)),
                                )
                                .on_click(cx.listener(move |s, _, w, cx| {
                                    s.git_action(
                                        git::Action::Inspect(inspect.clone(), staged),
                                        w,
                                        cx,
                                    )
                                })),
                        ),
                );
            }
        }
        panel = panel.child(list);
        if !git.history.is_empty() {
            let mut history = div().id("history").max_h(px(92.)).overflow_y_scroll();
            for entry in &git.history {
                let text = entry.clone();
                history = history.child(
                    div()
                        .id(SharedString::from(format!("history-{entry}")))
                        .truncate()
                        .cursor_pointer()
                        .hover(|d| d.bg(rgb(0x344155)))
                        .child(entry.clone())
                        .on_click(cx.listener(move |s, _, _, cx| s.copy(text.clone(), cx))),
                );
            }
            panel = panel
                .child(
                    div()
                        .text_color(rgb(MUTED))
                        .child("Historial reciente · clic para copiar"),
                )
                .child(history);
        }
        let mut actions = row();
        if count > 0 {
            actions = actions.child(
                button("commit", format!("Crear commit ({count})"), true).on_click(cx.listener(
                    |s, _, w, cx| {
                        s.git_action(
                            git::Action::Commit(s.message.read(cx).value().to_string()),
                            w,
                            cx,
                        )
                    },
                )),
            );
            let label = if self.suggesting.is_some() {
                "Cancelar sugerencia"
            } else {
                "Sugerir con IA"
            };
            actions = actions.child(
                button("suggest", label, false)
                    .on_click(cx.listener(|s, _, w, cx| s.suggest(w, cx))),
            );
        } else {
            actions = actions.child(
                div()
                    .flex_1()
                    .truncate()
                    .text_color(rgb(MUTED))
                    .child("Sin archivos preparados"),
            );
        }
        panel = panel.child(Input::new(&self.message));
        if self.suggesting.is_some() {
            let elapsed = self.suggesting_since.elapsed();
            let step = elapsed.as_millis() / LOADER_STEP.as_millis() % 8;
            panel = panel.child(
                row()
                    .gap_2()
                    .text_color(rgb(MINT))
                    .child(
                        Icon::new(IconName::LoaderCircle)
                            .size(px(16.))
                            .transform(Transformation::rotate(percentage(step as f32 / 8.))),
                    )
                    .child(div().flex_1().min_w_0().truncate().child(format!(
                        "La IA está escribiendo el mensaje… {} s",
                        elapsed.as_secs()
                    ))),
            );
        }
        panel.child(actions)
    }
}
fn collect(
    dir: &Path,
    expanded: &BTreeSet<PathBuf>,
    depth: usize,
    out: &mut Vec<(PathBuf, bool, usize)>,
) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut items = entries
        .flatten()
        .filter(|e| e.file_name() != ".git")
        .map(|e| (e.path(), e.file_type().is_ok_and(|t| t.is_dir())))
        .collect::<Vec<_>>();
    items.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    for (path, is_dir) in items {
        out.push((path.clone(), is_dir, depth));
        if is_dir && expanded.contains(&path) {
            collect(&path, expanded, depth + 1, out)
        }
    }
}
impl Render for Workspace {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let size = w.viewport_size();
        let r = Rect {
            x: 6.,
            y: self.top + 46.,
            w: (f32::from(size.width) - 12.).max(1.),
            h: (f32::from(size.height) - self.top - 86.).max(1.),
        };
        let mut regions = Vec::new();
        if self.layout.hidden.contains(&self.active) || self.detached.contains(&self.active) {
            self.zoom = None;
        }
        if let Some(p) = self.zoom {
            regions.push(Region::Pane(r, vec![p], p))
        } else {
            let hidden = self.layout.hidden.union(&self.detached).copied().collect();
            self.layout
                .tree
                .regions(r, &hidden, &mut vec![], &mut regions);
        }
        if !regions
            .iter()
            .any(|region| matches!(region,Region::Pane(_,_,p) if *p==self.active))
            && let Some(Region::Pane(_, _, visible)) = regions
                .iter()
                .find(|region| matches!(region, Region::Pane(..)))
        {
            self.active = *visible;
        }
        let mut top = row()
            .id("toolbar")
            .flex_1()
            .min_w_0()
            .overflow_x_scroll()
            .h(px(44.))
            .px_2()
            .child(img(LOGO.clone()).size(px(32.)).flex_shrink_0())
            .child(
                div()
                    .px_2()
                    .text_color(rgb(MINT))
                    .font_weight(FontWeight::BOLD)
                    .child(
                        self.root
                            .file_name()
                            .unwrap_or_default()
                            .to_string_lossy()
                            .into_owned(),
                    ),
            )
            .child(
                button("project", "Abrir carpeta", false)
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(projects::Request::OpenHere))),
            )
            .child(
                button("project-window", "↗ Ventana", false)
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(projects::Request::OpenWindow))),
            );
        for key in self.agents.keys() {
            let name = key.clone();
            top = top.child(
                button(format!("new-{name}"), format!("+ {name}"), false)
                    .on_click(cx.listener(move |s, _, w, cx| s.launch(name.clone(), None, w, cx))),
            );
        }
        // The meter stays outside the scrolling area so it is always visible.
        let mut top = row().w_full().child(top);
        for usage in &self.usage {
            top = top.child(
                div()
                    .flex_shrink_0()
                    .px_2()
                    .text_color(rgb(if usage.is_app() { MUTED } else { MINT }))
                    .child(usage.label()),
            );
        }
        let mut bottom = row()
            .id("bottom")
            .overflow_x_scroll()
            .absolute()
            .bottom_0()
            .w_full()
            .h(px(36.))
            .px_2();
        for p in [Files, Editor, Browser, Git, Term(0)].into_iter().chain(
            self.layout
                .hidden
                .iter()
                .copied()
                .filter(|p| matches!(p,Term(id) if *id!=0)),
        ) {
            let visible = regions
                .iter()
                .any(|v| matches!(v,Region::Pane(_,_,which) if *which==p));
            bottom = bottom.child(
                button(format!("dock-{p:?}"), self.label(p), visible).on_click(cx.listener(
                    move |s, _, w, cx| {
                        if p == Term(0) && !s.terms.contains_key(&0) {
                            s.start(0, cx)
                        }
                        s.toggle(p, w, cx)
                    },
                )),
            );
        }
        bottom = bottom
            .child(
                div()
                    .flex_1()
                    .overflow_hidden()
                    .text_color(rgb(MUTED))
                    .child(self.status.clone()),
            )
            .child(self.git_title());
        if w.focused(cx).is_none()
            || self.terms.iter().any(|(&id, t)| {
                t.read(cx).focus.is_focused(w)
                    && !regions
                        .iter()
                        .any(|r| matches!(r,Region::Pane(_,_,Term(t)) if *t==id))
            })
        {
            w.focus(&self.focus);
        }
        let mut root = div()
            .track_focus(&self.focus)
            .relative()
            .size_full()
            .bg(rgb(BASE))
            .text_color(rgb(TEXT))
            .text_size(px(13.))
            .child(div().h(px(self.top)))
            .child(top)
            .child(bottom);
        if !regions
            .iter()
            .any(|r| matches!(r,Region::Pane(rect,_,Browser) if rect.h>76.))
        {
            self.hide_browser();
        }
        for (i, region) in regions.into_iter().enumerate() {
            match region {
                Region::Pane(rect, tabs, p) => {
                    root = root.child(self.pane(rect, tabs, p, false, w, cx))
                }
                Region::Bar(rect, path, vertical, parent) => {
                    root = root.child(
                        area(rect)
                            .id(("bar", i))
                            .cursor(if vertical {
                                CursorStyle::ResizeUpDown
                            } else {
                                CursorStyle::ResizeLeftRight
                            })
                            .hover(|s| s.bg(rgb(MINT)))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |s, _, _, _| {
                                    s.resizing = Some((path.clone(), vertical, parent))
                                }),
                            ),
                    );
                }
            }
        }
        root.on_mouse_move(cx.listener(|s, e: &MouseMoveEvent, _, cx| {
            if let Some((path, vertical, parent)) = &s.resizing {
                if !e.dragging() {
                    s.resizing = None;
                    s.save_layout();
                    return;
                }
                let pos = if *vertical {
                    (f32::from(e.position.y) - parent.y) / parent.h
                } else {
                    (f32::from(e.position.x) - parent.x) / parent.w
                };
                s.layout.tree.resize(path, pos);
                cx.notify()
            }
        }))
        .on_mouse_up(
            MouseButton::Left,
            cx.listener(|s, _, _, _| {
                if s.resizing.take().is_some() {
                    s.save_layout()
                }
            }),
        )
        .capture_key_down(cx.listener(|s, e: &KeyDownEvent, w, cx| {
            let k = &e.keystroke;
            // Ctrl+letra sin Shift es del programa que corre en la terminal (Ctrl+S de
            // hiveCode, Ctrl+B de bash/tmux): el workspace solo las toma fuera de una terminal.
            let in_term = matches!(s.active, Term(_));
            if in_term
                && k.modifiers.control
                && !k.modifiers.shift
                && matches!(k.key.to_lowercase().as_str(), "s" | "b")
            {
                return;
            }
            match (
                k.modifiers.control,
                k.modifiers.shift,
                k.key.to_lowercase().as_str(),
            ) {
                (true, false, "b") => s.toggle(Files, w, cx),
                (true, true, "b") => s.toggle(Browser, w, cx),
                (true, true, "g") => s.toggle(Git, w, cx),
                (true, true, "enter") => {
                    s.zoom = if s.zoom.is_some() {
                        None
                    } else {
                        Some(s.active)
                    }
                }
                (true, true, "d") => s.launch("Shell".into(), Some(false), w, cx),
                (true, true, "t") => s.launch("Shell".into(), None, w, cx),
                (true, false, "s") => s.save_file(w, cx),
                (true, false, "tab") => {
                    if let Some(Node::Tabs { items, .. }) = s.layout.tree.group(s.active) {
                        let list = items
                            .iter()
                            .copied()
                            .filter(|p| !s.layout.hidden.contains(p) && !s.detached.contains(p))
                            .collect::<Vec<_>>();
                        if let Some(i) = list.iter().position(|p| *p == s.active) {
                            s.activate(list[(i + 1) % list.len()], w, cx)
                        }
                    }
                }
                (false, false, "f11") => w.toggle_fullscreen(),
                _ => return,
            }
            cx.stop_propagation();
            cx.notify();
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::{Path, file_kind, git_label};

    #[test]
    fn file_types_and_git_status_are_independent() {
        for (path, kind) in [
            ("src/main.rs", "RS"),
            ("Cargo.toml", "TOML"),
            ("app.TSX", "TSX"),
            (".gitignore", "Git"),
            (".env.local", "Env"),
            ("unknown", ""),
        ] {
            assert_eq!(file_kind(Path::new(path)).0, kind);
        }
        assert_eq!(git_label("??"), "Nuevo");
        assert_eq!(git_label(" M"), "M");
        assert_eq!(git_label("MM"), "MM");
    }
}
