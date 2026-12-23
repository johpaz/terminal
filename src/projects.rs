//! Carpetas abiertas en la ventana principal. Cada una es un `Workspace` independiente.
use crate::{
    views::{BASE, MINT, MUTED, TEXT, button, row},
    *,
};
use gpui::prelude::FluentBuilder;
use serde::{Deserialize, Serialize};
use std::{ffi::OsStr, os::unix::ffi::OsStrExt};

const STRIP: f32 = 34.;

/// Peticiones de una carpeta a la ventana que la contiene.
pub enum Request {
    OpenHere,
    OpenWindow,
}
impl EventEmitter<Request> for Workspace {}

#[derive(Default, Serialize, Deserialize)]
struct Saved {
    open: Vec<PathBuf>,
    active: usize,
}
struct Tab {
    root: PathBuf,
    /// Se crea al mostrarla, para que recuperar muchas carpetas no abra sus shells.
    workspace: Option<Entity<Workspace>>,
}
pub struct Projects {
    tabs: Vec<Tab>,
    active: usize,
    usage: Vec<usage::Usage>,
    sessions: usage::Sessions,
    /// Pestaña con trabajo en marcha que espera un segundo clic para cerrarse.
    closing: Option<PathBuf>,
    /// Solo una ventana recuerda sus carpetas; el bloqueo indica cuál.
    _lock: Option<fs::File>,
    saved: Option<PathBuf>,
}
impl Projects {
    /// Sin carpeta recupera las de la última vez; con una abre solo esa.
    pub fn new(folder: Option<PathBuf>, w: &mut Window, cx: &mut Context<Self>) -> Self {
        let dir = config_dir();
        let lock = if folder.is_none() {
            remember(&dir)
        } else {
            None
        };
        let saved = lock.is_some().then(|| dir.join("projects.json"));
        let (roots, active) = match folder {
            Some(folder) => (vec![folder], 0),
            None => restore(saved.as_deref()),
        };
        let mut s = Self {
            tabs: roots
                .into_iter()
                .map(|root| Tab {
                    root,
                    workspace: None,
                })
                .collect(),
            active,
            usage: Vec::new(),
            sessions: Default::default(),
            closing: None,
            _lock: lock,
            saved,
        };
        s.show(active, w, cx);
        cx.spawn(async move |this, cx| {
            let mut sampler = usage::Sampler::default();
            loop {
                let task = cx.background_executor().spawn(async move {
                    let sample = sampler.sample();
                    (sampler, sample)
                });
                let (back, (usage, sessions)) = task.await;
                sampler = back;
                if this
                    .update(cx, |s, cx| s.measured(usage, sessions, cx))
                    .is_err()
                {
                    break;
                }
                Timer::after(Duration::from_secs(2)).await;
            }
        })
        .detach();
        s
    }
    fn measured(
        &mut self,
        usage: Vec<usage::Usage>,
        sessions: usage::Sessions,
        cx: &mut Context<Self>,
    ) {
        // Redraw only when something visible changes.
        let changed = !self
            .usage
            .iter()
            .map(usage::Usage::label)
            .eq(usage.iter().map(usage::Usage::label));
        self.usage = usage;
        if self.sessions != sessions {
            self.sessions = sessions;
            cx.notify();
        }
        for tab in &self.tabs {
            if let Some(workspace) = &tab.workspace {
                workspace.update(cx, |s, _| s.release_browser());
            }
        }
        if changed {
            self.share_usage(cx);
        }
    }
    fn share_usage(&self, cx: &mut Context<Self>) {
        if let Some(workspace) = self.current() {
            let usage = self.usage.clone();
            workspace.update(cx, |s, cx| {
                s.usage = usage;
                cx.notify();
            });
        }
    }
    fn current(&self) -> Option<Entity<Workspace>> {
        self.tabs.get(self.active)?.workspace.clone()
    }
    fn show(&mut self, index: usize, w: &mut Window, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.get(index) else {
            return;
        };
        let root = tab.root.clone();
        self.closing = None;
        if index != self.active
            && let Some(previous) = self.current()
        {
            previous.update(cx, |s, _| s.suspend());
        }
        self.active = index;
        // The browser finds this window by its title, so it changes before drawing.
        w.set_window_title(&window_title(&root));
        match self.current() {
            Some(workspace) => workspace.update(cx, |s, cx| s.resume(w, cx)),
            None => {
                let workspace = cx.new(|cx| Workspace::new(root, w, cx));
                cx.subscribe_in(&workspace, w, |s, _, request, w, cx| {
                    s.choose(matches!(request, Request::OpenHere), w, cx)
                })
                .detach();
                self.tabs[index].workspace = Some(workspace);
            }
        }
        self.arrange(cx);
        self.share_usage(cx);
        self.save();
        cx.notify();
    }
    /// Leaves room for the tabs only when there is more than one folder.
    fn arrange(&self, cx: &mut Context<Self>) {
        let top = if self.tabs.len() > 1 { STRIP } else { 0. };
        for tab in &self.tabs {
            if let Some(workspace) = &tab.workspace {
                workspace.update(cx, |s, cx| {
                    s.top = top;
                    cx.notify();
                });
            }
        }
    }
    fn open(&mut self, root: PathBuf, w: &mut Window, cx: &mut Context<Self>) {
        let index = self
            .tabs
            .iter()
            .position(|t| t.root == root)
            .unwrap_or_else(|| {
                self.tabs.push(Tab {
                    root,
                    workspace: None,
                });
                self.tabs.len() - 1
            });
        self.show(index, w, cx);
    }
    fn choose(&mut self, here: bool, w: &mut Window, cx: &mut Context<Self>) {
        let task = cx.background_executor().spawn(async move {
            let out = Command::new("zenity")
                .args(["--file-selection", "--directory"])
                .output()?;
            // Cancelling is not an error.
            if !out.status.success() {
                return Ok(None);
            }
            let path = out.stdout.strip_suffix(b"\n").unwrap_or(&out.stdout);
            let path = Path::new(OsStr::from_bytes(path)).canonicalize()?;
            anyhow::ensure!(path.is_dir(), "Elige una carpeta");
            if here {
                return Ok(Some(path));
            }
            Command::new(std::env::current_exe()?).arg(path).spawn()?;
            anyhow::Ok(None)
        });
        cx.spawn_in(w, async move |this, cx| {
            let result = task.await;
            let _ = this.update_in(cx, |s, w, cx| match result {
                Ok(Some(path)) => s.open(path, w, cx),
                Ok(None) => {}
                Err(e) => s.warn(format!("Abrir carpeta · {e}"), cx),
            });
        })
        .detach();
    }
    fn warn(&self, text: String, cx: &mut Context<Self>) {
        if let Some(workspace) = self.current() {
            workspace.update(cx, |s, cx| {
                s.status = text;
                cx.notify();
            });
        }
    }
    /// Why a folder can't be closed yet, shown in the folder itself.
    fn blocked(&mut self, index: usize, w: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(workspace) = self.tabs[index].workspace.clone() else {
            return false;
        };
        let s = workspace.read(cx);
        let reason = if s.dirty(cx) {
            "Guarda o descarta los cambios antes de cerrar"
        } else if !s.detached.is_empty() {
            "Cierra las ventanas de paneles antes de salir"
        } else {
            return false;
        };
        self.show(index, w, cx);
        self.warn(reason.into(), cx);
        true
    }
    fn close(&mut self, index: usize, w: &mut Window, cx: &mut Context<Self>) {
        if self.tabs.len() < 2 || self.blocked(index, w, cx) {
            return;
        }
        let root = self.tabs[index].root.clone();
        if self.any(index, &self.sessions.busy, cx) && self.closing.as_ref() != Some(&root) {
            self.closing = Some(root);
            cx.notify();
            return;
        }
        if let Some(workspace) = &self.tabs[index].workspace {
            workspace.update(cx, |s, _| s.finish());
        }
        // Leave the folder before dropping it, so the focus moves to the next one.
        if index == self.active {
            let next = if index + 1 < self.tabs.len() {
                index + 1
            } else {
                index - 1
            };
            self.show(next, w, cx);
        }
        self.tabs.remove(index);
        if self.active > index {
            self.active -= 1;
        }
        self.closing = None;
        self.arrange(cx);
        self.save();
        cx.notify();
    }
    /// Returns whether the window can close.
    pub fn quit(&mut self, w: &mut Window, cx: &mut Context<Self>) -> bool {
        // Checks the visible folder first to avoid jumping to another without need.
        let order = std::iter::once(self.active).chain(0..self.tabs.len());
        for index in order.collect::<Vec<_>>() {
            if self.blocked(index, w, cx) {
                return false;
            }
        }
        for tab in &self.tabs {
            if let Some(workspace) = &tab.workspace {
                workspace.update(cx, |s, _| s.finish());
            }
        }
        self.save();
        true
    }
    fn any(&self, index: usize, pids: &BTreeSet<u32>, cx: &App) -> bool {
        self.tabs[index].workspace.as_ref().is_some_and(|s| {
            s.read(cx)
                .terms
                .values()
                .any(|t| t.read(cx).pid().is_some_and(|pid| pids.contains(&pid)))
        })
    }
    fn save(&self) {
        let Some(file) = &self.saved else { return };
        let saved = Saved {
            open: self.tabs.iter().map(|t| t.root.clone()).collect(),
            active: self.active,
        };
        if let Ok(bytes) = serde_json::to_vec(&saved) {
            let tmp = file.with_extension("tmp");
            let _ = fs::write(&tmp, bytes).and_then(|_| fs::rename(tmp, file));
        }
    }
}
pub fn window_title(root: &Path) -> String {
    format!("Terminal · {}", root.display())
}
fn remember(dir: &Path) -> Option<fs::File> {
    fs::create_dir_all(dir).ok()?;
    let file = fs::File::create(dir.join("projects.lock")).ok()?;
    file.try_lock().ok()?;
    Some(file)
}
fn restore(file: Option<&Path>) -> (Vec<PathBuf>, usize) {
    let saved: Saved = file
        .and_then(|f| fs::read(f).ok())
        .and_then(|v| serde_json::from_slice(&v).ok())
        .unwrap_or_default();
    let current = saved.open.get(saved.active).cloned();
    let mut open: Vec<PathBuf> = Vec::new();
    for root in saved.open {
        if root.is_dir() && !open.contains(&root) {
            open.push(root);
        }
    }
    if open.is_empty() {
        let folder = std::env::current_dir().and_then(|d| d.canonicalize());
        open.push(folder.unwrap_or_else(|_| PathBuf::from("/")));
    }
    let active = open.iter().position(|r| Some(r) == current.as_ref());
    (open, active.unwrap_or(0))
}
/// Nombre de cada carpeta, con la que la contiene si otra se llama igual.
fn names(roots: &[&Path]) -> Vec<String> {
    let name = |p: &Path| {
        p.file_name()
            .unwrap_or(p.as_os_str())
            .to_string_lossy()
            .into_owned()
    };
    roots
        .iter()
        .map(|root| {
            let own = name(root);
            let repeated = roots.iter().filter(|r| name(r) == own).count() > 1;
            match root.parent() {
                Some(parent) if repeated => format!("{}/{own}", name(parent)),
                _ => own,
            }
        })
        .collect()
}
impl Render for Projects {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut root = terminal::share_copies(div())
            .relative()
            .size_full()
            .bg(rgb(BASE))
            .text_color(rgb(TEXT))
            .text_size(px(13.))
            .children(self.current());
        if self.tabs.len() > 1 {
            let mut strip = row()
                .id("projects")
                .absolute()
                .top_0()
                .left_0()
                .w_full()
                .h(px(STRIP))
                .px_2()
                .overflow_x_scroll();
            let roots: Vec<_> = self.tabs.iter().map(|t| t.root.as_path()).collect();
            for (i, name) in names(&roots).into_iter().enumerate() {
                let active = i == self.active;
                let agent = self.any(i, &self.sessions.agents, cx);
                let sure = self.closing.as_ref() == Some(&self.tabs[i].root);
                strip = strip.child(
                    row()
                        .gap_0()
                        .child(
                            button(format!("project-{i}"), name, active)
                                .gap_1()
                                .when(agent, |b| b.child(div().text_color(rgb(MINT)).child("●")))
                                .on_click(cx.listener(move |s, _, w, cx| s.show(i, w, cx))),
                        )
                        .child(
                            button(
                                format!("project-close-{i}"),
                                if sure { "¿Terminar y cerrar?" } else { "×" },
                                sure,
                            )
                            .px_1()
                            .when(!sure, |b| b.bg(rgb(BASE)).text_color(rgb(MUTED)))
                            .on_click(cx.listener(move |s, _, w, cx| s.close(i, w, cx))),
                        ),
                );
            }
            strip = strip.child(
                button("project-add", "+", false)
                    .on_click(cx.listener(|s, _, w, cx| s.choose(true, w, cx))),
            );
            root = root.child(strip);
        }
        root.capture_key_down(cx.listener(|s, e: &KeyDownEvent, w, cx| {
            let k = &e.keystroke;
            if !(k.modifiers.control && k.modifiers.shift) || k.modifiers.alt {
                return;
            }
            let count = s.tabs.len();
            match k.key.to_lowercase().as_str() {
                "o" => s.choose(true, w, cx),
                "pagedown" if count > 1 => s.show((s.active + 1) % count, w, cx),
                "pageup" if count > 1 => s.show((s.active + count - 1) % count, w, cx),
                _ => return,
            }
            cx.stop_propagation();
        }))
    }
}

#[cfg(test)]
mod tests {
    // `super::*` would replace `#[test]` with the one from GPUI.
    use super::{Saved, names, remember, restore};
    use std::{fs, path::Path};

    #[test]
    fn repeated_names_include_their_parent() {
        let roots = ["/a/web", "/b/web", "/b/api", "/"].map(Path::new);
        assert_eq!(names(&roots), ["a/web", "b/web", "api", "/"]);
    }
    #[test]
    fn restores_existing_folders_once_and_only_in_one_window() -> anyhow::Result<()> {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("target")
            .join(format!("projects-{}", std::process::id()));
        let (a, b) = (dir.join("a"), dir.join("b"));
        fs::create_dir_all(&a)?;
        fs::create_dir_all(&b)?;
        let file = dir.join("projects.json");
        let saved = Saved {
            open: vec![dir.join("borrada"), a.clone(), a.clone(), b.clone()],
            active: 3,
        };
        fs::write(&file, serde_json::to_vec(&saved)?)?;
        assert_eq!(restore(Some(&file)), (vec![a, b], 1));
        fs::write(&file, "dañado")?;
        assert_eq!(restore(Some(&file)).0.len(), 1);
        let first = remember(&dir);
        assert!(first.is_some() && remember(&dir).is_none());
        drop(first);
        // A process started by another test may hold a copy of the lock until it executes.
        let free = (0..100).any(|_| {
            std::thread::sleep(std::time::Duration::from_millis(20));
            remember(&dir).is_some()
        });
        assert!(free);
        fs::remove_dir_all(dir)?;
        Ok(())
    }
}
