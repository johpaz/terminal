use anyhow::{Result, bail};
use std::{
    os::unix::ffi::OsStrExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};
#[derive(Default)]
pub struct Snapshot {
    pub branch: String,
    pub changes: Vec<(String, PathBuf)>,
    pub diff: String,
    pub selected: Option<(PathBuf, bool)>,
    pub history: Vec<String>,
    pub remote: String,
}
pub enum Action {
    Refresh,
    Inspect(PathBuf, bool),
    Stage(PathBuf),
    Unstage(PathBuf),
    Commit(String),
    Push,
}
fn run(root: &Path, args: &[&str], path: Option<&Path>) -> Result<Vec<u8>> {
    let mut cmd = Command::new("git");
    cmd.current_dir(root)
        .env("GIT_TERMINAL_PROMPT", "0")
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
pub fn perform(root: &Path, action: Action) -> Result<Snapshot> {
    // Porcelain paths are always relative to the repository root.
    let mut top = run(root, &["rev-parse", "--show-toplevel"], None)?;
    if top.last() == Some(&b'\n') {
        top.pop();
    }
    let root = Path::new(std::ffi::OsStr::from_bytes(&top));
    let mut selected = None;
    match action {
        Action::Inspect(p, staged) => selected = Some((p, staged)),
        Action::Refresh => {}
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
        Action::Push => {
            run(root, &["push"], None)?;
        }
    }
    let status = run(
        root,
        &["status", "--porcelain=v1", "--no-renames", "-z", "-uall"],
        None,
    )?;
    let changes: Vec<_> = status
        .split(|&v| v == 0)
        .filter(|v| v.len() > 3)
        .map(|v| {
            (
                String::from_utf8_lossy(&v[..2]).into_owned(),
                PathBuf::from(std::ffi::OsStr::from_bytes(&v[3..])),
            )
        })
        .collect();
    let branch = String::from_utf8_lossy(
        &run(root, &["rev-parse", "--abbrev-ref", "HEAD"], None)
            .or_else(|_| run(root, &["symbolic-ref", "--short", "HEAD"], None))?,
    )
    .trim()
    .to_string();
    let remote = String::from_utf8_lossy(&run(root, &["remote"], None)?)
        .lines()
        .collect::<Vec<_>>()
        .join(", ");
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
            diff = String::from_utf8_lossy(&bytes)
                .lines()
                .skip_while(|l| l.starts_with("diff --git ") || l.starts_with("index "))
                .take(501)
                .map(|line| line.chars().take(500).collect::<String>())
                .collect::<Vec<_>>()
                .join("\n");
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
        selected,
        history,
        remote,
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
        assert!(modified.diff.contains("-one") && modified.diff.contains("+edited"));
        let hook = root.join(".git/hooks/pre-commit");
        fs::write(&hook, "#!/bin/sh\necho blocked >&2\nexit 1\n")?;
        fs::set_permissions(hook, fs::Permissions::from_mode(0o755))?;
        perform(&root, Action::Stage("other".into()))?;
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
