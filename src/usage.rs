//! CPU y memoria de la aplicación y, por separado, de los agentes abiertos en ella.
use std::{
    collections::{BTreeSet, HashMap},
    fs,
    time::Instant,
};

// USER_HZ is fixed at 100 on every Linux architecture this app supports.
const TICKS_PER_SECOND: f64 = 100.;

const APP: &str = "Terminal";
/// Nombre del proceso y etiqueta de cada agente.
const AGENTS: [(&str, &str); 5] = [
    ("claude", "Claude"),
    ("codex", "Codex"),
    ("hivecode", "HiveCode"),
    ("opencode", "OpenCode"),
    ("kimi", "Kimi"),
];

#[derive(Clone, Debug)]
pub struct Usage {
    name: &'static str,
    sessions: usize,
    /// Porcentaje de la capacidad total del equipo.
    cpu: f64,
    memory: u64,
}
impl Usage {
    pub fn label(&self) -> String {
        let count = if self.sessions > 1 {
            format!(" ×{}", self.sessions)
        } else {
            String::new()
        };
        format!(
            "{}{count}: CPU {:.0}% · RAM {}",
            self.name,
            self.cpu,
            size(self.memory)
        )
    }
    pub fn is_app(&self) -> bool {
        self.name == APP
    }
}
fn size(bytes: u64) -> String {
    let mb = bytes as f64 / (1 << 20) as f64;
    if mb < 1000. {
        format!("{mb:.0} MB")
    } else {
        format!("{:.1} GB", mb / 1024.)
    }
}

struct Process {
    pid: u32,
    parent: u32,
    name: String,
    ticks: u64,
    start: u64,
}
fn parse(stat: &str) -> Option<Process> {
    // The name may contain spaces and parentheses, so split at the last one.
    let (head, tail) = stat.rsplit_once(')')?;
    let (pid, name) = head.split_once('(')?;
    let fields: Vec<_> = tail.split_whitespace().collect();
    let number = |i: usize| fields.get(i)?.parse::<u64>().ok();
    Some(Process {
        pid: pid.trim().parse().ok()?,
        name: name.to_owned(),
        parent: number(1)? as u32,
        ticks: number(11)? + number(12)?,
        start: number(19)?,
    })
}
/// Sesiones abiertas desde la aplicación, por el PID de su primer proceso.
#[derive(Default, PartialEq)]
pub struct Sessions {
    /// Tienen un agente en marcha.
    pub agents: BTreeSet<u32>,
    /// Tienen un agente u otro programa en marcha, y no solo la shell.
    pub busy: BTreeSet<u32>,
}
struct Owned {
    process: Process,
    owner: &'static str,
    /// Es el proceso principal y no uno que este abrió.
    main: bool,
}
/// Asigna cada proceso a la aplicación o a un agente. Lo que abre un agente, como sus
/// servidores MCP, cuenta como suyo. Las shells y las otras ventanas se omiten.
fn assign(all: Vec<Process>, own: u32) -> (Vec<Owned>, Sessions) {
    let mut children: HashMap<u32, Vec<Process>> = HashMap::new();
    let mut found = Vec::new();
    let mut sessions = Sessions::default();
    let mut window = String::new();
    for process in all {
        if process.pid == own {
            window = process.name.clone();
            found.push(Owned {
                process,
                owner: APP,
                main: true,
            });
        } else {
            children.entry(process.parent).or_default().push(process);
        }
    }
    let mut pending = vec![(own, None, None)];
    while let Some((parent, inside, session)) = pending.pop() {
        for process in children.remove(&parent).unwrap_or_default() {
            if process.name == window {
                continue;
            }
            let agent = AGENTS
                .iter()
                .find(|(command, _)| *command == process.name)
                .map(|(_, label)| *label);
            let agent = inside.or(agent);
            if agent.is_some() {
                sessions.agents.insert(session.unwrap_or(process.pid));
            }
            if agent.is_some() || session.is_some() {
                sessions.busy.insert(session.unwrap_or(process.pid));
            }
            pending.push((process.pid, agent, session.or(Some(process.pid))));
            let browser = parent == own && process.name.starts_with("WebKit");
            if let Some(owner) = agent.or(browser.then_some(APP)) {
                found.push(Owned {
                    process,
                    owner,
                    main: inside.is_none() && !browser,
                });
            }
        }
    }
    (found, sessions)
}
/// PSS reparte la memoria compartida para no contarla una vez por proceso.
fn memory(pid: u32) -> u64 {
    let field = |file: &str, key: &str| -> Option<u64> {
        fs::read_to_string(format!("/proc/{pid}/{file}"))
            .ok()?
            .lines()
            .find_map(|line| line.strip_prefix(key))?
            .split_whitespace()
            .next()?
            .parse()
            .ok()
    };
    field("smaps_rollup", "Pss:")
        .or_else(|| field("status", "VmRSS:"))
        .unwrap_or(0)
        * 1024
}

#[derive(Default)]
pub struct Sampler {
    last: Option<(Instant, HashMap<(u32, u64), u64>)>,
}
impl Sampler {
    /// La aplicación va primero y después los agentes en uso.
    pub fn sample(&mut self) -> (Vec<Usage>, Sessions) {
        let own = std::process::id();
        let all = fs::read_dir("/proc")
            .into_iter()
            .flatten()
            .flatten()
            .filter(|e| e.file_name().as_encoded_bytes()[0].is_ascii_digit())
            .filter_map(|e| parse(&fs::read_to_string(e.path().join("stat")).ok()?))
            .collect();
        let now = Instant::now();
        let cores = std::thread::available_parallelism().map_or(1, |n| n.get()) as f64;
        let mut usages: Vec<_> = std::iter::once(APP)
            .chain(AGENTS.map(|(_, label)| label))
            .map(|name| Usage {
                name,
                sessions: 0,
                cpu: 0.,
                memory: 0,
            })
            .collect();
        let mut ticks = HashMap::new();
        let (found, sessions) = assign(all, own);
        for Owned {
            process,
            owner,
            main,
        } in found
        {
            let usage = usages.iter_mut().find(|u| u.name == owner).unwrap();
            usage.sessions += usize::from(main);
            usage.memory += memory(process.pid);
            let key = (process.pid, process.start);
            if let Some((then, before)) = &self.last {
                // A process missing from the previous sample started after it.
                let used = process
                    .ticks
                    .saturating_sub(before.get(&key).copied().unwrap_or(0));
                let seconds = now.duration_since(*then).as_secs_f64().max(0.001);
                usage.cpu += used as f64 / TICKS_PER_SECOND / seconds / cores * 100.;
            }
            ticks.insert(key, process.ticks);
        }
        self.last = Some((now, ticks));
        usages.retain(|u| u.sessions > 0);
        (usages, sessions)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn parses_names_with_parentheses() {
        let p = parse("42 (a (b) c) S 7 1 1 0 -1 0 0 0 0 0 30 12 0 0 20 0 1 0 999 0").unwrap();
        assert_eq!((p.pid, p.parent, p.ticks, p.start), (42, 7, 42, 999));
        assert_eq!(p.name, "a (b) c");
        assert!(parse("").is_none());
    }
    #[test]
    fn separates_the_app_from_each_agent() {
        let process = |pid, parent, name: &str| Process {
            pid,
            parent,
            name: name.into(),
            ticks: 0,
            start: 0,
        };
        let all = vec![
            process(1, 0, "systemd"),
            process(2, 1, "terminal-gpui"),
            process(3, 2, "WebKitWebProces"),
            process(4, 2, "bash"),
            process(5, 4, "claude"),
            process(6, 5, "node"),
            process(7, 6, "codex"),
            process(8, 2, "codex"),
            process(9, 4, "cargo"),
            // Another window opened from this one, and an agent outside of it.
            process(10, 2, "terminal-gpui"),
            process(11, 10, "claude"),
            process(12, 1, "claude"),
            process(13, 2, "bash"),
            process(14, 2, "bash"),
            process(15, 14, "vite"),
        ];
        let (found, sessions) = assign(all, 2);
        assert_eq!(sessions.agents, [4, 8].into());
        assert_eq!(sessions.busy, [4, 8, 14].into());
        let mut found: Vec<_> = found
            .iter()
            .map(|o| (o.process.pid, o.owner, o.main))
            .collect();
        found.sort();
        assert_eq!(
            found,
            [
                (2, "Terminal", true),
                (3, "Terminal", false),
                (5, "Claude", true),
                (6, "Claude", false),
                (7, "Claude", false),
                (8, "Codex", true),
            ]
        );
    }
    #[test]
    fn measures_its_own_work() {
        let mut sampler = Sampler::default();
        sampler.sample();
        let start = Instant::now();
        while start.elapsed() < Duration::from_millis(700) {
            std::hint::spin_loop();
        }
        let usage = sampler.sample().0.remove(0);
        assert!(usage.is_app() && usage.memory > 1 << 20);
        assert!(usage.cpu > 0.5 && usage.cpu <= 105., "{usage:?}");
    }
    #[test]
    fn formats_sizes() {
        assert_eq!(size(512 << 20), "512 MB");
        assert_eq!(size(1536 << 20), "1.5 GB");
        let usage = Usage {
            name: "Claude",
            sessions: 2,
            cpu: 3.2,
            memory: 700 << 20,
        };
        assert_eq!(usage.label(), "Claude ×2: CPU 3% · RAM 700 MB");
    }
}
