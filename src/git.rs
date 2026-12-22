use anyhow::{Result, bail};
use std::{
    os::unix::ffi::OsStrExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};
#[derive(Default, PartialEq)]
pub struct Snapshot {
    pub branch: String,
    pub changes: Vec<(String, PathBuf)>,
    pub diff: String,
    pub counts: (usize, usize),
    pub selected: Option<(PathBuf, bool)>,
    pub history: Vec<String>,
    pub remote: Vec<String>,
    pub destinations: Vec<String>,
}
pub enum Action {
    Refresh,
    Inspect(PathBuf, bool),
    Stage(PathBuf),
    StageAll(Vec<PathBuf>),
    Unstage(PathBuf),
    Commit(String),
    Connect(String),
    Create(String, Visibility),
    Push(String, String),
}
pub fn run(root: &Path, args: &[&str], path: Option<&Path>) -> Result<Vec<u8>> {
    let mut cmd = Command::new("git");
    cmd.current_dir(root)
        .env("GIT_TERMINAL_PROMPT", "0")
        // Background polling must not take index.lock from git commands in the shells.
        .env("GIT_OPTIONAL_LOCKS", "0")
        .arg("--literal-pathspecs")
        .args(args)
        .stdin(Stdio::null());
    if let Some(path) = path {
        cmd.arg("--").arg(path);
    }
    let out = cmd.output()?;
    if !(out.status.success() || (args.contains(&"--no-index") && out.status.code() == Some(1))) {
        bail!(
            "{} {}",
            String::from_utf8_lossy(&out.stderr),
            String::from_utf8_lossy(&out.stdout)
        )
    }
    Ok(out.stdout)
}
fn github_name(input: &str, create: bool) -> Result<String> {
    let input = input.trim().trim_end_matches('/');
    let name = input
        .strip_prefix("https://github.com/")
        .or_else(|| input.strip_prefix("git@github.com:"))
        .unwrap_or(input);
    let name = name.strip_suffix(".git").unwrap_or(name);
    let parts: Vec<_> = name.split('/').collect();
    anyhow::ensure!(
        (parts.len() == 2 || (create && parts.len() == 1))
            && parts.iter().all(|p| !p.is_empty()
                && !p.starts_with('-')
                && !matches!(*p, "." | "..")
                && p.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))),
        "Usa usuario/repositorio o una URL de GitHub válida."
    );
    Ok(name.to_owned())
}
#[derive(Clone, Copy, Default, PartialEq)]
pub enum Visibility {
    #[default]
    Private,
    Public,
}
impl Visibility {
    pub fn label(self) -> &'static str {
        match self {
            Self::Private => "Privado",
            Self::Public => "Público",
        }
    }
    fn flag(self) -> &'static str {
        match self {
            Self::Private => "--private",
            Self::Public => "--public",
        }
    }
}
pub enum Lookup {
    Checking,
    Found { name: String, visibility: String },
    Missing(String),
    Error(String),
}
pub fn suggestion(root: &Path) -> String {
    let name = root.file_name().unwrap_or_default().to_string_lossy();
    let normalized: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || "._-".contains(c) {
                c
            } else {
                '-'
            }
        })
        .take(100)
        .collect();
    normalized
        .trim_matches('-')
        .trim_end_matches(".git")
        .to_owned()
}
fn gh_output(root: &Path, args: &[&str]) -> Result<std::process::Output> {
    Ok(Command::new("gh")
        .current_dir(root)
        .env("GH_HOST", "github.com")
        .env("GH_PROMPT_DISABLED", "1")
        .args(args)
        .stdin(Stdio::null())
        .output()?)
}
pub fn lookup(root: &Path, input: &str) -> Result<Lookup> {
    let name = github_name(input, true)?;
    let simple = !name.contains('/');
    let full = if simple {
        let user = gh_output(root, &["api", "user", "--jq", ".login"])?;
        anyhow::ensure!(
            user.status.success(),
            "No se pudo consultar la cuenta. Revisa la conexión y gh auth status."
        );
        let login = String::from_utf8(user.stdout)?;
        github_name(&format!("{}/{}", login.trim(), name), false)?
    } else {
        name
    };
    let out = gh_output(root, &["api", &format!("repos/{full}")])?;
    if !out.status.success() {
        if String::from_utf8_lossy(&out.stderr).contains("HTTP 404") {
            if simple {
                return Ok(Lookup::Missing(full));
            }
            anyhow::bail!(
                "No se encontró {full} o falta acceso. Para crear uno en tu cuenta escribe solo el nombre."
            );
        }
        anyhow::bail!("No se pudo verificar el repositorio. Revisa tu conexión y gh auth status.");
    }
    let value: serde_json::Value = serde_json::from_slice(&out.stdout)?;
    let name = github_name(value["full_name"].as_str().unwrap_or_default(), false)?;
    let visibility = match value["visibility"].as_str() {
        Some("public") => "Público",
        Some("private") => "Privado",
        _ => "Interno",
    }
    .to_owned();
    Ok(Lookup::Found { name, visibility })
}
fn gh(root: &Path, args: &[&str]) -> Result<()> {
    let out = gh_output(root, args)?;
    anyhow::ensure!(
        out.status.success(),
        "GitHub · {}",
        String::from_utf8_lossy(&out.stderr).trim()
    );
    Ok(())
}
pub fn toplevel(root: &Path) -> Result<PathBuf> {
    let mut top = run(root, &["rev-parse", "--show-toplevel"], None)?;
    if top.last() == Some(&b'\n') {
        top.pop();
    }
    Ok(PathBuf::from(std::ffi::OsStr::from_bytes(&top)))
}
type Changes = Vec<(String, PathBuf)>;
fn changes(root: &Path) -> Result<Changes> {
    let status = run(
        root,
        &["status", "--porcelain=v1", "--no-renames", "-z", "-uall"],
        None,
    )?;
    Ok(status
        .split(|&v| v == 0)
        .filter(|v| v.len() > 3)
        .map(|v| {
            (
                String::from_utf8_lossy(&v[..2]).into_owned(),
                PathBuf::from(std::ffi::OsStr::from_bytes(&v[3..])),
            )
        })
        .collect())
}
fn branch(root: &Path) -> Result<String> {
    let name = run(root, &["rev-parse", "--abbrev-ref", "HEAD"], None)
        .or_else(|_| run(root, &["symbolic-ref", "--short", "HEAD"], None))?;
    Ok(String::from_utf8_lossy(&name).trim().to_owned())
}
#[derive(Clone, PartialEq)]
pub struct Repo {
    pub path: PathBuf,
    pub branch: String,
    pub changes: Changes,
}
/// Repositorio que contiene la carpeta y los que hay hasta tres niveles por debajo.
pub fn repos(root: &Path) -> Vec<Repo> {
    const DEPTH: usize = 3;
    const MAX_REPOS: usize = 20;
    // Opening a huge folder such as $HOME must not scan the whole disk.
    const MAX_DIRS: usize = 5000;
    let mut found: Vec<_> = toplevel(root).into_iter().collect();
    let mut queue = std::collections::VecDeque::from([(root.to_owned(), 0)]);
    let mut visited = 0;
    while let Some((dir, depth)) = queue.pop_front() {
        visited += 1;
        if visited > MAX_DIRS || found.len() >= MAX_REPOS {
            break;
        }
        // Worktrees and submodules have a .git file instead of a folder.
        if dir.join(".git").exists() && !found.contains(&dir) {
            found.push(dir.clone());
        }
        if depth == DEPTH {
            continue;
        }
        let mut children: Vec<_> = std::fs::read_dir(&dir)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
            .filter(|e| {
                let name = e.file_name();
                !name.as_bytes().starts_with(b".")
                    && !["node_modules", "target", "vendor"]
                        .iter()
                        .any(|n| name == *n)
            })
            .map(|e| e.path())
            .collect();
        children.sort();
        queue.extend(children.into_iter().map(|path| (path, depth + 1)));
    }
    found
        .into_iter()
        .filter_map(|path| {
            Some(Repo {
                branch: branch(&path).ok()?,
                changes: changes(&path).ok()?,
                path,
            })
        })
        .collect()
}
pub fn perform(root: &Path, action: Action) -> Result<Snapshot> {
    // Porcelain paths are always relative to the repository root.
    let root = &toplevel(root)?;
    let mut selected = None;
    match action {
        Action::Inspect(p, staged) => selected = Some((p, staged)),
        Action::Refresh => {}
        Action::StageAll(paths) => {
            anyhow::ensure!(!paths.is_empty(), "No hay cambios que preparar");
            let out = Command::new("git")
                .current_dir(root)
                .args(["--literal-pathspecs", "add", "--"])
                .args(paths)
                .stdin(Stdio::null())
                .output()?;
            anyhow::ensure!(
                out.status.success(),
                "{}",
                String::from_utf8_lossy(&out.stderr)
            );
        }
        Action::Stage(p) => {
            run(root, &["add"], Some(&p))?;
            selected = Some((p, true));
        }
        Action::Unstage(p) => {
            if run(root, &["rev-parse", "--verify", "HEAD"], None).is_ok() {
                run(root, &["restore", "--staged"], Some(&p))?;
            } else {
                run(root, &["rm", "--cached"], Some(&p))?;
            }
            selected = Some((p, false));
        }
        Action::Commit(msg) => {
            anyhow::ensure!(!msg.trim().is_empty(), "Escribe un mensaje");
            run(root, &["commit", "-m", &msg], None)?;
        }
        Action::Connect(input) => {
            let name = github_name(&input, false)?;
            gh(root, &["repo", "view", &name, "--json", "nameWithOwner"])?;
            let url = if input.trim().starts_with("git@github.com:") {
                format!("git@github.com:{name}.git")
            } else {
                format!("https://github.com/{name}.git")
            };
            run(root, &["remote", "add", "origin", &url], None)?;
        }
        Action::Create(input, visibility) => {
            let name = github_name(&input, true)?;
            anyhow::ensure!(
                run(root, &["remote"], None)?.is_empty(),
                "Ya hay un remoto. Actualiza Git."
            );
            gh(
                root,
                &[
                    "repo",
                    "create",
                    &name,
                    visibility.flag(),
                    "--source=.",
                    "--remote=origin",
                ],
            )?;
        }
        Action::Push(remote, branch) => {
            let current = run(root, &["symbolic-ref", "--short", "HEAD"], None)?;
            anyhow::ensure!(
                String::from_utf8_lossy(&current).trim() == branch,
                "La rama cambió. Actualiza Git."
            );
            let names = run(root, &["remote"], None)?;
            anyhow::ensure!(
                String::from_utf8_lossy(&names).lines().any(|r| r == remote),
                "El remoto cambió. Actualiza Git."
            );
            let reference = format!("refs/heads/{branch}:refs/heads/{branch}");
            run(
                root,
                &["push", "--set-upstream", "--", &remote, &reference],
                None,
            )?;
        }
    }
    let changes = changes(root)?;
    let branch = branch(root)?;
    let remote: Vec<String> = String::from_utf8_lossy(&run(root, &["remote"], None)?)
        .lines()
        .map(str::to_owned)
        .collect();
    let destinations = remote
        .iter()
        .map(|name| {
            let Ok(bytes) = run(root, &["remote", "get-url", "--push", "--", name], None) else {
                return name.clone();
            };
            let addr = String::from_utf8_lossy(&bytes);
            let addr = addr.trim();
            if let Some(slug) = addr.strip_prefix("git@github.com:") {
                return format!("github.com/{}", slug.trim_end_matches(".git"));
            }
            if let Ok(url) = url::Url::parse(addr)
                && let Some(host) = url.host_str()
            {
                return format!("{}{}", host, url.path().trim_end_matches(".git"));
            }
            name.clone()
        })
        .collect();
    let history = if run(root, &["rev-parse", "--verify", "HEAD"], None).is_ok() {
        String::from_utf8_lossy(&run(
            root,
            &["log", "-20", "--format=%h  %s", "--no-color"],
            None,
        )?)
        .lines()
        .map(str::to_owned)
        .collect()
    } else {
        Vec::new()
    };
    let mut diff = String::new();
    let mut counts = (0, 0);
    if let Some((path, staged)) = &selected {
        let state = changes
            .iter()
            .find(|(_, p)| p == path)
            .map(|(v, _)| v.as_str());
        if state.is_some_and(|v| in_group(v, *staged)) {
            let mut args = vec![
                "diff",
                "--no-color",
                "--no-ext-diff",
                "--no-textconv",
                "--no-renames",
            ];
            if *staged {
                args.push("--cached");
            } else if state == Some("??") {
                args.extend(["--no-index", "/dev/null"]);
            }
            let bytes = run(root, &args, Some(path))?;
            let raw = String::from_utf8_lossy(&bytes);
            let mut lines = raw.lines().skip_while(|line| !line.starts_with("@@ "));
            if let Some(first) = lines.next() {
                for line in std::iter::once(first).chain(lines) {
                    match line.as_bytes().first() {
                        Some(b'+') => counts.0 += 1,
                        Some(b'-') => counts.1 += 1,
                        _ => {}
                    }
                }
                diff = raw
                    .lines()
                    .skip_while(|line| !line.starts_with("@@ "))
                    .take(501)
                    .map(|line| {
                        let mut chars = line.chars();
                        let mut text = chars.by_ref().take(500).collect::<String>();
                        if chars.next().is_some() {
                            text.push('…');
                        }
                        text
                    })
                    .collect::<Vec<_>>()
                    .join("\n");
            } else if raw.contains("Binary files") || bytes.contains(&0) {
                diff = "Archivo binario · Sin vista de texto".into();
            } else if raw.contains("old mode") {
                diff = "Cambio de permisos del archivo".into();
            }
            if diff.is_empty() {
                diff = "Archivo vacío o sin diferencias de texto".into();
            }
        } else {
            selected = None;
        }
    }
    Ok(Snapshot {
        branch,
        changes,
        diff,
        counts,
        selected,
        history,
        remote,
        destinations,
    })
}

pub fn in_group(state: &str, staged: bool) -> bool {
    if staged {
        !matches!(state.as_bytes()[0], b' ' | b'?')
    } else {
        state.as_bytes()[1] != b' '
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, os::unix::fs::PermissionsExt};

    #[test]
    fn repo_defaults() {
        assert_eq!(suggestion(Path::new("/project/mi proyecto")), "mi-proyecto");
        assert_eq!(suggestion(Path::new("/apps/terminal")), "terminal");
        assert_eq!(Visibility::default().flag(), "--private");
        assert_eq!(Visibility::Public.flag(), "--public");
    }
    #[test]
    fn finds_nested_repositories() -> Result<()> {
        let root = std::env::temp_dir()
            .canonicalize()?
            .join(format!("terminal-repos-{}", std::process::id()));
        for dir in [
            "b",
            "a",
            "a/x/inner",
            "node_modules/dep",
            "1/2/3/4",
            "plain",
        ] {
            fs::create_dir_all(root.join(dir))?;
            if dir != "plain" {
                run(&root.join(dir), &["init", "-q"], None)?;
            }
        }
        fs::write(root.join("b/new"), "x")?;
        let names = |from: &Path| -> Vec<_> {
            repos(from)
                .into_iter()
                .map(|r| r.path.strip_prefix(&root).unwrap().display().to_string())
                .collect()
        };
        assert_eq!(names(&root), ["a", "b", "a/x/inner"]);
        assert_eq!(names(&root.join("a/x")), ["a", "a/x/inner"]);
        assert!(names(&root.join("plain")).is_empty());
        let all = repos(&root);
        assert!(!all[1].branch.is_empty());
        assert_eq!(all[1].changes, [("??".to_string(), PathBuf::from("new"))]);
        // Each action stays in the chosen repository.
        perform(&root.join("b"), Action::Stage("new".into()))?;
        assert_eq!(repos(&root)[1].changes[0].0, "A ");
        assert!(repos(&root)[0].changes.iter().all(|(s, _)| s == "??"));
        fs::remove_dir_all(root)?;
        Ok(())
    }
    #[test]
    fn github_input() {
        for valid in [
            "https://github.com/user/project.git",
            "git@github.com:user/project.git",
            "user/project",
        ] {
            assert_eq!(github_name(valid, false).unwrap(), "user/project");
        }
        for invalid in [
            "",
            "--public",
            "https://example.com/org/repo",
            "user/../repo",
            "user/r?token",
            "project",
        ] {
            assert!(github_name(invalid, false).is_err());
        }
        assert_eq!(github_name("project", true).unwrap(), "project");
    }
    #[test]
    fn commit_only_staged_files_and_surface_hook_errors() -> Result<()> {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("target")
            .join(format!("git-test-{}", std::process::id()));
        fs::create_dir_all(&root)?;
        run(&root, &["init", "-q"], None)?;
        run(&root, &["config", "user.name", "Test"], None)?;
        run(
            &root,
            &["config", "user.email", "test@example.invalid"],
            None,
        )?;
        run(&root, &["config", "commit.gpgsign", "false"], None)?;
        run(&root, &["config", "core.hooksPath", ".git/hooks"], None)?;
        fs::write(root.join("file a"), "one")?;
        fs::write(root.join("other"), "two")?;
        let new = perform(&root, Action::Inspect("file a".into(), false))?;
        assert!(new.diff.contains("+one"));
        assert!(new.history.is_empty() && new.remote.is_empty());
        perform(&root, Action::Stage("file a".into()))?;
        perform(&root, Action::Unstage("file a".into()))?;
        let staged = perform(&root, Action::Stage("file a".into()))?;
        assert!(staged.diff.contains("+one"));
        let result = perform(&root, Action::Commit("test".into()))?;
        assert_eq!(
            result.changes,
            vec![("??".to_string(), PathBuf::from("other"))]
        );
        assert!(result.history[0].ends_with("test"));
        fs::write(root.join("file a"), "edited")?;
        let modified = perform(&root, Action::Inspect("file a".into(), false))?;
        assert_eq!(modified.counts, (1, 1));
        assert!(modified.diff.contains("-one") && modified.diff.contains("+edited"));
        let local = root.join(".git/test-remote.git");
        run(&root, &["init", "--bare", local.to_str().unwrap()], None)?;
        run(
            &root,
            &["remote", "add", "origin", local.to_str().unwrap()],
            None,
        )?;
        let pushed = perform(&root, Action::Push("origin".into(), result.branch.clone()))?;
        assert_eq!(pushed.remote, vec!["origin"]);
        assert_eq!(
            run(&root, &["rev-parse", "@{u}"], None)?,
            run(&root, &["rev-parse", "HEAD"], None)?
        );
        let hook = root.join(".git/hooks/pre-commit");
        fs::write(&hook, "#!/bin/sh\necho blocked >&2\nexit 1\n")?;
        fs::set_permissions(hook, fs::Permissions::from_mode(0o755))?;
        let all = perform(
            &root,
            Action::StageAll(modified.changes.into_iter().map(|(_, p)| p).collect()),
        )?;
        assert_eq!(all.changes.len(), 2);
        assert!(all.changes.iter().all(|(state, _)| in_group(state, true)));
        assert!(
            perform(&root, Action::Commit("blocked".into()))
                .err()
                .unwrap()
                .to_string()
                .contains("blocked")
        );
        fs::remove_dir_all(root)?;
        Ok(())
    }
}
