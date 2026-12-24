mod agent;
mod browser;
mod editor;
mod git;
mod panels;
mod projects;
mod suggest;
mod terminal;
mod usage;
mod views;
use Panel::*;
use gpui::*;
use gpui_component::{
    Root, Theme, ThemeMode,
    input::{InputEvent, InputState},
};
use panels::{Layout, Node, Panel, Rect};
use projects::Projects;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
    process::Command,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};
use terminal::Session;

/// The loader icon turns an eighth on each step.
const LOADER_STEP: Duration = Duration::from_millis(125);
const APP_ID: &str = "io.github.johnpaez.TerminalGPUI";

fn window_options() -> WindowOptions {
    WindowOptions {
        app_id: Some(APP_ID.into()),
        ..Default::default()
    }
}

struct Workspace {
    focus: FocusHandle,
    root: PathBuf,
    config: PathBuf,
    layout: Layout,
    active: Panel,
    zoom: Option<Panel>,
    detached: BTreeSet<Panel>,
    resizing: Option<(Vec<bool>, bool, Rect)>,
    agents: BTreeMap<String, Vec<String>>,
    terms: BTreeMap<u32, Entity<Session>>,
    expanded: BTreeSet<PathBuf>,
    file: Option<PathBuf>,
    new_file: Option<Entity<InputState>>,
    file_error: String,
    original: String,
    editor: Entity<InputState>,
    address: Entity<InputState>,
    web: Option<browser::Page>,
    web_visible: bool,
    /// Momento en que se ocultó la página; tras `browser::IDLE` se cierra.
    web_hidden: Option<Instant>,
    web_error: String,
    /// Conexión de los agentes con el navegador; `None` si no se pudo crear.
    agent: Option<agent::Host>,
    access: views::Access,
    /// Repositorio activo: puede ser la carpeta abierta, una superior o una interior.
    repo: PathBuf,
    repos: Vec<git::Repo>,
    scanning: bool,
    scanned: bool,
    drafts: BTreeMap<PathBuf, String>,
    git: git::Snapshot,
    git_busy: bool,
    /// Texto seleccionado en la comparación de un archivo.
    review: Option<views::Selection>,
    review_focus: FocusHandle,
    publishing: bool,
    repo_input: Entity<InputState>,
    lookup: git::Lookup,
    lookup_id: u64,
    visibility: git::Visibility,
    publish_note: String,
    git_revision: u64,
    message: Entity<InputState>,
    suggesting: Option<Arc<AtomicBool>>,
    suggesting_since: Instant,
    suggested: String,
    status: String,
    usage: Vec<usage::Usage>,
    /// Alto reservado arriba para las pestañas de las carpetas.
    top: f32,
    /// La carpeta se está mostrando en la ventana principal.
    shown: bool,
    last_term: u32,
}
fn config_dir() -> PathBuf {
    std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(std::env::var_os("HOME").unwrap()).join(".config"))
        .join("terminal-gpui")
}
impl Workspace {
    fn new(root: PathBuf, w: &mut Window, cx: &mut Context<Self>) -> Self {
        let dir = config_dir();
        let mut agents = BTreeMap::from([(
            "Shell".to_owned(),
            vec![std::env::var("SHELL").unwrap_or("/bin/bash".into())],
        )]);
        for (name, cmd) in [
            ("Claude", "claude"),
            ("Codex", "codex"),
            ("HiveCode", "hivecode"),
            ("OpenCode", "opencode"),
            ("Kimi", "kimi"),
        ] {
            agents.insert(name.into(), vec![cmd.into()]);
        }
        if let Ok(bytes) = fs::read(dir.join("profiles.json"))
            && let Ok(extra) = serde_json::from_slice::<BTreeMap<String, Vec<String>>>(&bytes)
        {
            agents.extend(extra.into_iter().filter(|(_, args)| !args.is_empty()));
        }
        use std::hash::{BuildHasher, BuildHasherDefault, DefaultHasher};
        let id = BuildHasherDefault::<DefaultHasher>::default().hash_one(&root);
        let config = dir.join(format!("{id:x}.json"));
        let layout: Layout = fs::read(&config)
            .ok()
            .and_then(|v| serde_json::from_slice(&v).ok())
            .unwrap_or_default();
        let repo = layout
            .repo
            .clone()
            .filter(|repo| {
                (repo.starts_with(&root) || root.starts_with(repo)) && repo.join(".git").exists()
            })
            .or_else(|| git::toplevel(&root).ok())
            .unwrap_or_else(|| root.clone());
        let address = cx.new(|cx| {
            InputState::new(w, cx)
                .placeholder("localhost:5173")
                .default_value(layout.url.clone())
        });
        cx.subscribe_in(&address, w, |s, _, event, _, cx| {
            if matches!(event, InputEvent::PressEnter { .. }) {
                s.navigate(cx)
            }
        })
        .detach();
        let repo_input = cx.new(|cx| {
            InputState::new(w, cx)
                .placeholder("Nombre o URL de GitHub")
                .default_value(git::suggestion(&repo))
        });
        cx.subscribe(&repo_input, |s, _, event, cx| {
            if s.publishing && matches!(event, InputEvent::Change | InputEvent::PressEnter { .. }) {
                s.check_repo(cx);
            }
        })
        .detach();
        let mut s = Self {
            focus: cx.focus_handle(),
            root,
            config,
            layout,
            active: Term(0),
            zoom: None,
            detached: Default::default(),
            resizing: None,
            agents,
            terms: Default::default(),
            expanded: Default::default(),
            file: None,
            new_file: None,
            file_error: String::new(),
            original: String::new(),
            editor: cx.new(|cx| InputState::new(w, cx).code_editor("text")),
            address,
            web: None,
            web_visible: false,
            web_hidden: None,
            web_error: String::new(),
            agent: None,
            access: Default::default(),
            repo,
            repos: Default::default(),
            scanning: false,
            scanned: false,
            drafts: Default::default(),
            git: Default::default(),
            git_busy: false,
            review: None,
            review_focus: cx.focus_handle(),
            publishing: false,
            repo_input,
            lookup: git::Lookup::Checking,
            lookup_id: 0,
            visibility: Default::default(),
            publish_note: String::new(),
            git_revision: 0,
            message: cx.new(|cx| InputState::new(w, cx).placeholder("Mensaje del commit")),
            suggesting: None,
            suggesting_since: Instant::now(),
            suggested: String::new(),
            status: String::new(),
            usage: Vec::new(),
            top: 0.,
            shown: true,
            last_term: 0,
        };
        match agent::Host::new() {
            Ok((host, requests)) => {
                s.agent = Some(host);
                s.serve_agents(requests, w, cx);
            }
            Err(e) => s.status = format!("Los agentes no podrán usar el navegador: {e}"),
        }
        s.start(0, cx);
        if let Some(term) = s.terms.get(&0) {
            w.focus(&term.read(cx).focus)
        }
        s.git_action(git::Action::Refresh, w, cx);
        // Background refresh never blocks a user action or overwrites a newer snapshot.
        cx.spawn(async move |this, cx| {
            loop {
                Timer::after(Duration::from_secs(3)).await;
                let Ok(job) = this.update(cx, |s, cx| {
                    if s.git_busy || s.git.branch.is_empty() || !s.git_visible() {
                        return None;
                    }
                    let revision = s.git_revision;
                    let root = s.repo.clone();
                    let action = match s.git.selected.clone() {
                        Some((file, staged)) => git::Action::Inspect(file, staged),
                        None => git::Action::Refresh,
                    };
                    Some((
                        revision,
                        cx.background_executor()
                            .spawn(async move { git::perform(&root, action) }),
                    ))
                }) else {
                    break;
                };
                if let Some((revision, job)) = job
                    && let Ok(snapshot) = job.await
                {
                    let _ = this.update(cx, |s, cx| {
                        if revision == s.git_revision && !s.git_busy && snapshot != s.git {
                            s.git = snapshot;
                            cx.notify();
                        }
                    });
                }
            }
        })
        .detach();
        // Finds repositories created or removed while the panel is open.
        cx.spawn_in(w, async move |this, cx| {
            loop {
                Timer::after(Duration::from_secs(15)).await;
                let scan = this.update_in(cx, |s, w, cx| {
                    if s.git_visible() {
                        s.scan_repos(w, cx)
                    }
                });
                if scan.is_err() {
                    break;
                }
            }
        })
        .detach();
        cx.spawn(async move |this, cx| {
            loop {
                Timer::after(Duration::from_millis(20)).await;
                if this
                    .update(cx, |s, cx| {
                        for session in s.terms.values() {
                            session.update(cx, |t, cx| {
                                if t.poll() {
                                    cx.notify()
                                }
                            });
                        }
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
        s
    }
    fn save_layout(&mut self) {
        let result = (|| -> anyhow::Result<()> {
            fs::create_dir_all(self.config.parent().unwrap())?;
            let tmp = self
                .config
                .with_extension(format!("{}.tmp", std::process::id()));
            fs::write(&tmp, serde_json::to_vec(&self.layout)?)?;
            fs::rename(tmp, &self.config)?;
            Ok(())
        })();
        if let Err(e) = result {
            self.status = e.to_string()
        }
    }
    fn start(&mut self, id: u32, cx: &mut Context<Self>) {
        let Some(profile) = self.layout.profiles.get(id as usize) else {
            return;
        };
        let Some(args) = self.agents.get(profile) else {
            self.status = "Perfil ausente".into();
            return;
        };
        let (args, env) = match &self.agent {
            Some(host) => agent::connect(args, &host.socket),
            None => (args.clone(), Vec::new()),
        };
        match Session::open(&self.root, &args, &env, cx) {
            Ok(s) => {
                self.terms.insert(id, cx.new(|_| s));
            }
            Err(e) => self.status = format!("{profile} · {e}"),
        }
    }
    fn activate(&mut self, p: Panel, w: &mut Window, cx: &mut Context<Self>) {
        if self.detached.contains(&p) {
            self.status = "Panel en otra ventana".into();
            cx.notify();
            return;
        }
        w.focus(&self.focus);
        if let Some(Node::Tabs { items, .. }) = self.layout.tree.group(p) {
            for tab in items {
                self.layout.hidden.remove(tab);
            }
        }
        self.layout.tree.activate(p);
        self.active = p;
        if self.zoom.is_some() {
            self.zoom = Some(p)
        }
        if let Term(id) = p {
            self.last_term = id;
            if let Some(term) = self.terms.get(&id) {
                w.focus(&term.read(cx).focus)
            }
        }
        if p == Git {
            self.git_action(git::Action::Refresh, w, cx)
        }
        self.save_layout();
        cx.notify();
    }
    fn toggle(&mut self, p: Panel, w: &mut Window, cx: &mut Context<Self>) {
        if self.layout.hidden.contains(&p)
            || self.zoom.is_some_and(|z| z != p)
            || !matches!(self.layout.tree.group(p),Some(Node::Tabs{active,..}) if *active==p)
        {
            self.activate(p, w, cx)
        } else {
            self.minimize(p, cx)
        }
    }
    fn minimize(&mut self, p: Panel, cx: &mut Context<Self>) {
        if let Some(Node::Tabs { items, .. }) = self.layout.tree.group(p) {
            self.layout.hidden.extend(items.iter().copied());
        }
        self.zoom = None;
        self.save_layout();
        cx.notify()
    }
    fn launch(&mut self, name: String, axis: Option<bool>, w: &mut Window, cx: &mut Context<Self>) {
        let target = if axis.is_some() || self.detached.contains(&Term(self.last_term)) {
            self.active
        } else {
            Term(self.last_term)
        };
        // The first session keeps its place when closed, so it is used again.
        let id = if self.layout.profiles[0] == name
            && self.layout.hidden.contains(&Term(0))
            && !self.terms.contains_key(&0)
        {
            0
        } else {
            self.layout.add_profile(name)
        };
        if id != 0 {
            self.layout.tree.add(Term(id), target, axis);
        } else if target != Term(0) {
            self.layout.tree.remove(Term(0));
            self.layout.tree.add(Term(0), target, axis);
        }
        self.start(id, cx);
        self.zoom = None;
        self.activate(Term(id), w, cx);
    }
    fn hide_browser(&mut self) {
        if self.web_visible && !self.detached.contains(&Browser) {
            if let Some(web) = &self.web {
                let _ = web.focus_parent();
                let _ = web.set_visible(false);
            }
            self.web_visible = false;
            self.web_hidden = Some(Instant::now());
        }
    }
    /// Another folder takes the window. The sessions keep running.
    fn suspend(&mut self) {
        self.shown = false;
        self.resizing = None;
        self.hide_browser();
    }
    fn resume(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.shown = true;
        match self.active {
            Term(id) if self.terms.contains_key(&id) => w.focus(&self.terms[&id].read(cx).focus),
            _ => w.focus(&self.focus),
        }
        if self.git_visible() {
            self.git_action(git::Action::Refresh, w, cx);
        }
        cx.notify();
    }
    /// The folder is closing for good.
    fn finish(&mut self) {
        if let Some(flag) = self.suggesting.take() {
            flag.store(true, Ordering::Relaxed);
        }
        self.web.take();
        self.web_visible = false;
        self.save_layout();
    }
    /// Frees the memory of a page that has been hidden for a while.
    fn release_browser(&mut self) {
        let Some(web) = &self.web else { return };
        if self.web_visible || self.web_hidden.is_none_or(|t| t.elapsed() < browser::IDLE) {
            return;
        }
        if browser::playing(web) {
            self.web_hidden = Some(Instant::now());
            return;
        }
        // Come back to the page being viewed, not only to the last typed address.
        if let Some(url) = web.url().ok().and_then(|u| browser::address(&u).ok()) {
            self.layout.url = url;
            self.save_layout();
        }
        self.web.take();
        self.web_hidden = None;
    }
    fn navigate(&mut self, cx: &mut Context<Self>) {
        match browser::address(&self.address.read(cx).value()) {
            Ok(url) => {
                self.web_error.clear();
                if let Some(web) = &self.web
                    && let Err(e) = web.load_url(&url)
                {
                    self.web_error = e.to_string();
                    self.web.take();
                    self.web_visible = false;
                }
                self.layout.url = url;
                self.save_layout();
            }
            Err(e) => self.status = e.to_string(),
        }
        cx.notify();
    }
    fn check_repo(&mut self, cx: &mut Context<Self>) {
        self.lookup_id += 1;
        self.visibility = Default::default();
        self.publish_note.clear();
        self.lookup = git::Lookup::Checking;
        cx.notify();
        if !self.git.remote.is_empty() {
            return;
        }
        let id = self.lookup_id;
        let input = self.repo_input.read(cx).value().to_string();
        let root = self.repo.clone();
        cx.spawn(async move |this, cx| {
            Timer::after(Duration::from_millis(450)).await;
            if !this
                .read_with(cx, |s, _| {
                    s.lookup_id == id && s.publishing && s.git.remote.is_empty()
                })
                .unwrap_or(false)
            {
                return;
            }
            let result = cx
                .background_executor()
                .spawn(async move { git::lookup(&root, &input) })
                .await;
            let _ = this.update(cx, |s, cx| {
                if s.lookup_id == id {
                    s.lookup = result.unwrap_or_else(|e| git::Lookup::Error(e.to_string()));
                    cx.notify();
                }
            });
        })
        .detach();
    }
    fn git_action(&mut self, action: git::Action, w: &mut Window, cx: &mut Context<Self>) {
        if self.git_busy {
            return;
        }
        if matches!(action, git::Action::Refresh) && !self.repo.join(".git").exists() {
            self.scan_repos(w, cx);
            return;
        }
        let rescan = !matches!(action, git::Action::Inspect(..));
        self.git_revision += 1;
        self.git_busy = true;
        let action = match (action, self.git.selected.clone()) {
            (git::Action::Refresh, Some((file, staged))) => git::Action::Inspect(file, staged),
            (other, _) => other,
        };
        let root = self.repo.clone();
        let reviewing = self.git.selected.is_some() || matches!(action, git::Action::Inspect(..));
        let publish = match &action {
            git::Action::Push(..) => Some("Push completado"),
            git::Action::Connect(_) => {
                Some("Repositorio conectado. Pulsa Push para subir los commits.")
            }
            git::Action::Create(..) => {
                Some("Repositorio creado. Pulsa Push para subir los commits.")
            }
            _ => None,
        };
        if publish.is_some() {
            self.publish_note = "Procesando…".into();
        }
        cx.notify();
        let commit = matches!(action, git::Action::Commit(_));
        let refresh = matches!(action, git::Action::Refresh | git::Action::Inspect(..));
        if !refresh {
            self.cancel_suggestion();
        }
        let task = cx
            .background_executor()
            .spawn(async move { git::perform(&root, action) });
        cx.spawn_in(w, async move |this, cx| {
            let result = task.await;
            let _ = this.update_in(cx, |s, w, cx| {
                s.git_busy = false;
                match result {
                    Ok(snapshot) => {
                        s.git = snapshot;
                        if !reviewing {
                            s.git.selected = None;
                        }
                        if commit {
                            s.message.update(cx, |input, cx| input.set_value("", w, cx))
                        }
                        if let Some(note) = publish {
                            s.publish_note = note.into();
                            s.status = note.into();
                        } else if !refresh {
                            s.status = "Git · Operación completada".into()
                        }
                    }
                    Err(e) => {
                        s.status = e.to_string();
                        if publish.is_some() {
                            s.publish_note = e.to_string();
                        }
                    }
                }
                if rescan {
                    s.scan_repos(w, cx);
                }
                cx.notify()
            });
        })
        .detach();
    }
    fn git_visible(&mut self) -> bool {
        self.detached.contains(&Git)
            || (self.shown
                && !self.layout.hidden.contains(&Git)
                && matches!(
                    self.layout.tree.group(Git),
                    Some(Node::Tabs { active: Git, .. })
                ))
    }
    fn scan_repos(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.scanning {
            return;
        }
        self.scanning = true;
        let root = self.root.clone();
        let task = cx
            .background_executor()
            .spawn(async move { git::repos(&root) });
        cx.spawn_in(w, async move |this, cx| {
            let repos = task.await;
            let _ = this.update_in(cx, |s, w, cx| {
                s.scanning = false;
                if !s.scanned || repos != s.repos {
                    s.scanned = true;
                    s.repos = repos;
                    cx.notify();
                }
                if !s.repos.iter().any(|r| r.path == s.repo)
                    && !s.repo.join(".git").exists()
                    && let Some(first) = s.repos.first()
                {
                    s.select_repo(first.path.clone(), w, cx);
                }
            });
        })
        .detach();
    }
    fn select_repo(&mut self, path: PathBuf, w: &mut Window, cx: &mut Context<Self>) {
        if path == self.repo {
            return;
        }
        cx.notify();
        // A running action still belongs to the current repository.
        if self.git_busy {
            self.status = "Espera a que termine la operación de Git".into();
            return;
        }
        self.cancel_suggestion();
        let old = std::mem::replace(&mut self.repo, path);
        let draft = self.drafts.remove(&self.repo).unwrap_or_default();
        self.drafts
            .insert(old, self.message.read(cx).value().to_string());
        self.message
            .update(cx, |input, cx| input.set_value(draft, w, cx));
        self.publishing = false;
        self.publish_note.clear();
        self.lookup_id += 1;
        let name = git::suggestion(&self.repo);
        self.repo_input
            .update(cx, |input, cx| input.set_value(name, w, cx));
        self.git = Default::default();
        self.status.clear();
        self.layout.repo = Some(self.repo.clone());
        self.save_layout();
        self.git_action(git::Action::Refresh, w, cx);
    }
    fn repo_name(&self, path: &Path) -> String {
        match path.strip_prefix(&self.root) {
            Ok(inner) if !inner.as_os_str().is_empty() => inner.display().to_string(),
            _ => path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned(),
        }
    }
    /// Rama activa, precedida por el repositorio cuando hay varios.
    fn git_title(&self) -> String {
        if self.repos.len() > 1 {
            format!("{} · {}", self.repo_name(&self.repo), self.git.branch)
        } else {
            self.git.branch.clone()
        }
    }
    fn copy(&mut self, text: String, cx: &mut Context<Self>) {
        if !text.is_empty() {
            terminal::copy_text(text, cx);
            self.status = "Copiado".into();
            cx.notify();
        }
    }
    fn cancel_suggestion(&mut self) {
        if let Some(cancel) = self.suggesting.take() {
            cancel.store(true, Ordering::Relaxed);
        }
    }
    fn suggest(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        cx.notify();
        if self.suggesting.is_some() {
            self.cancel_suggestion();
            self.status = "Sugerencia cancelada".into();
            return;
        }
        let before = self.message.read(cx).value();
        if !before.trim().is_empty() && before.as_ref() != self.suggested {
            self.status = "Borra el mensaje para recibir una sugerencia".into();
            return;
        }
        let config = match suggest::Config::load(&config_dir()) {
            Ok(config) => config,
            Err(e) => {
                self.status = format!("{e:#}");
                return;
            }
        };
        let cancel = Arc::new(AtomicBool::new(false));
        self.suggesting = Some(cancel.clone());
        self.suggesting_since = Instant::now();
        self.status.clear();
        // Moves the loader. A few steps per second are enough and leave the CPU to the model.
        let current = cancel.clone();
        cx.spawn(async move |this, cx| {
            loop {
                Timer::after(LOADER_STEP).await;
                let working = this.update(cx, |s, cx| {
                    let working = s
                        .suggesting
                        .as_ref()
                        .is_some_and(|c| Arc::ptr_eq(c, &current));
                    if working && s.git_visible() {
                        cx.notify();
                    }
                    working
                });
                if !working.unwrap_or(false) {
                    break;
                }
            }
        })
        .detach();
        let root = self.repo.clone();
        let flag = cancel.clone();
        let task = cx
            .background_executor()
            .spawn(async move { suggest::commit_message(&root, &config, &flag) });
        cx.spawn_in(w, async move |this, cx| {
            let result = task.await;
            let _ = this.update_in(cx, |s, w, cx| {
                // A cancelled or replaced request must not touch the message.
                if !s
                    .suggesting
                    .as_ref()
                    .is_some_and(|c| Arc::ptr_eq(c, &cancel))
                {
                    return;
                }
                s.suggesting = None;
                match result {
                    Ok(text) if s.message.read(cx).value() == before => {
                        s.suggested = text.clone();
                        s.message
                            .update(cx, |input, cx| input.set_value(text, w, cx));
                        s.status = "Sugerencia lista. Revísala antes de crear el commit.".into();
                    }
                    Ok(text) => s.status = format!("Sugerencia · {text}"),
                    Err(e) => s.status = format!("{e:#}"),
                }
                cx.notify();
            });
        })
        .detach();
    }
    fn begin_file(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.new_file.is_none() {
            let input =
                cx.new(|cx| InputState::new(w, cx).placeholder("Nombre o ruta del archivo"));
            cx.subscribe_in(&input, w, |s, _, event, w, cx| {
                if matches!(event, InputEvent::PressEnter { .. }) {
                    s.create_file(w, cx);
                }
            })
            .detach();
            self.new_file = Some(input);
            self.file_error.clear();
        }
        if let Some(input) = &self.new_file {
            input.update(cx, |input, cx| input.focus(w, cx));
        }
        cx.notify();
    }
    fn create_file(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(input) = &self.new_file else { return };
        let value = input.read(cx).value();
        match create_empty_file(&self.root, &value) {
            Err(err) => self.file_error = err.to_string(),
            Ok(path) => {
                self.new_file = None;
                self.file_error.clear();
                self.expanded.extend(
                    path.ancestors()
                        .skip(1)
                        .take_while(|dir| *dir != self.root)
                        .map(Path::to_owned),
                );
                if self.dirty(cx) {
                    self.status =
                        format!("Creado {value}. Guarda los cambios del editor para abrirlo.");
                    w.focus(&self.focus);
                } else {
                    self.open_file(path, w, cx);
                }
                self.git_action(git::Action::Refresh, w, cx);
            }
        }
        cx.notify();
    }
    fn dirty(&self, cx: &App) -> bool {
        self.file.is_some() && self.editor.read(cx).value().as_ref() != self.original
    }
    fn open_file(&mut self, path: PathBuf, w: &mut Window, cx: &mut Context<Self>) {
        if self.dirty(cx) {
            self.status =
                "Guarda el archivo abierto o descarta sus cambios antes de continuar".into();
            cx.notify();
            return;
        }
        match fs::read(&path) {
            Ok(bytes) => {
                let len = bytes.len();
                match String::from_utf8(bytes) {
                    Ok(text) if !text.contains('\0') && len <= 2_000_000 => {
                        let language = editor::language(&path);
                        let tab = editor::indentation(language, &text);
                        let wrap = matches!(
                            language,
                            gpui_component::highlighter::Language::Plain
                                | gpui_component::highlighter::Language::Markdown
                        );
                        // Each document owns its parser, selection and undo history.
                        self.editor = cx.new(|cx| {
                            InputState::new(w, cx)
                                .code_editor(language)
                                .tab_size(tab)
                                .soft_wrap(wrap)
                                .default_value(text.clone())
                        });
                        self.original = text;
                        self.file = Some(path);
                        self.status.clear();
                        self.activate(Editor, w, cx);
                        if !self.detached.contains(&Editor) && !self.detached.contains(&Files) {
                            self.editor.update(cx, |editor, cx| editor.focus(w, cx));
                        }
                    }
                    _ => {
                        self.status = format!(
                            "{} · {len} bytes · vista binaria o archivo grande",
                            path.display()
                        )
                    }
                }
            }
            Err(e) => self.status = e.to_string(),
        }
        cx.notify()
    }
    fn save_file(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(file) = &self.file {
            let value = editor::for_disk(&self.original, self.editor.read(cx).value().to_string());
            if fs::read_to_string(file).as_ref().ok() != Some(&self.original) {
                self.status =
                    "El archivo cambió en disco. Copia tus cambios antes de recargar.".into()
            } else {
                match fs::write(file, &value) {
                    Ok(()) => {
                        if self.editor.read(cx).value().as_ref() != value {
                            self.editor
                                .update(cx, |editor, cx| editor.set_value(value.clone(), w, cx));
                        }
                        self.original = value;
                        self.status = "Guardado".into();
                        self.git_action(git::Action::Refresh, w, cx)
                    }
                    Err(e) => self.status = e.to_string(),
                }
            }
            cx.notify()
        }
    }
}
fn create_empty_file(root: &Path, name: &str) -> anyhow::Result<PathBuf> {
    use std::path::Component;
    let relative = Path::new(name);
    anyhow::ensure!(
        !name.trim().is_empty()
            && !name.ends_with('/')
            && !name.ends_with("/.")
            && relative
                .components()
                .all(|part| matches!(part,Component::Normal(s) if s!=".git")),
        "Escribe un nombre o una ruta relativa al proyecto"
    );
    let parent = root.join(relative.parent().unwrap_or(Path::new("")));
    let parent = parent
        .canonicalize()
        .map_err(|_| anyhow::anyhow!("La carpeta de destino debe existir"))?;
    let inside = parent
        .strip_prefix(root)
        .map_err(|_| anyhow::anyhow!("La carpeta debe estar dentro del proyecto"))?;
    anyhow::ensure!(
        !inside.components().any(|part| part.as_os_str() == ".git"),
        "Elige una carpeta del proyecto fuera de .git"
    );
    let path = parent.join(
        relative
            .file_name()
            .ok_or_else(|| anyhow::anyhow!("Falta el nombre del archivo"))?,
    );
    match fs::File::create_new(&path) {
        Ok(_) => Ok(path),
        Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => {
            anyhow::bail!("El archivo ya existe")
        }
        Err(err) => Err(err.into()),
    }
}

fn main() {
    if std::env::args_os().nth(1).is_some_and(|arg| arg == "--mcp") {
        let socket = std::env::args_os()
            .nth(2)
            .or_else(|| std::env::var_os(agent::SOCKET));
        return agent::bridge(socket.map(PathBuf::from));
    }
    let folder = std::env::args_os().nth(1).map(|arg| {
        let folder = PathBuf::from(arg).canonicalize().expect("Carpeta inválida");
        assert!(folder.is_dir(), "Elige una carpeta");
        folder
    });
    // Set the backends before GTK or GPUI starts worker threads.
    unsafe {
        if let Some(v) = std::env::var_os("WAYLAND_DISPLAY") {
            std::env::set_var("TERMINAL_ORIGINAL_WAYLAND", v);
        }
        std::env::remove_var("WAYLAND_DISPLAY");
        std::env::set_var("GDK_BACKEND", "x11");
    }
    let gtk_ready = gtk::init().is_ok();
    Application::new()
        .with_assets(gpui_component_assets::Assets)
        .run(move |cx| {
            gpui_component::init(cx);
            terminal::init(cx);
            editor::init();
            Theme::change(ThemeMode::Dark, None, cx);
            if gtk_ready {
                cx.spawn(async move |_| {
                    loop {
                        for _ in 0..32 {
                            if !gtk::events_pending() {
                                break;
                            }
                            gtk::main_iteration_do(false);
                        }
                        Timer::after(Duration::from_millis(12)).await;
                    }
                })
                .detach();
            }
            cx.open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                        None,
                        size(px(1320.), px(820.)),
                        cx,
                    ))),
                    ..window_options()
                },
                |w, cx| {
                    let projects = cx.new(|cx| Projects::new(folder, w, cx));
                    let handle = projects.downgrade();
                    w.on_window_should_close(cx, move |w, cx| {
                        handle.update(cx, |s, cx| s.quit(w, cx)).unwrap_or(true)
                    });
                    cx.new(|cx| Root::new(projects, w, cx))
                },
            )
            .unwrap();
            cx.on_window_closed(|cx| {
                if cx.windows().is_empty() {
                    // GPUI still holds its X11 client here; quitting at once panics.
                    cx.spawn(async move |cx| cx.update(|cx| cx.quit())).detach();
                }
            })
            .detach();
            cx.activate(true);
        });
}

#[cfg(test)]
mod file_tests {
    use super::create_empty_file;
    use std::{fs, path::PathBuf};
    #[test]
    fn creates_files_only_in_project_and_preserves_existing_content() -> anyhow::Result<()> {
        let base = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("target")
            .join(format!("files-{}", std::process::id()));
        let project = base.join("project");
        fs::create_dir_all(project.join("src"))?;
        std::os::unix::fs::symlink(&base, project.join("outside"))?;
        let file = create_empty_file(&project, "src/mi archivo.rs")?;
        assert_eq!(fs::metadata(&file)?.len(), 0);
        fs::write(&file, "original")?;
        for name in [
            "",
            "src/mi archivo.rs",
            "../escape",
            "outside/escape",
            "missing/new",
            "src/",
            ".git/config",
            "/absolute",
        ] {
            assert!(create_empty_file(&project, name).is_err(), "{name}");
        }
        assert_eq!(fs::read_to_string(file)?, "original");
        assert!(create_empty_file(&project, ".env")?.is_file());
        fs::remove_dir_all(base)?;
        Ok(())
    }
}
