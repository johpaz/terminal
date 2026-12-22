//! CPU y memoria de esta ventana y de los procesos que abrió, leídas de /proc.
use std::{collections::HashMap, fs, time::Instant};

// USER_HZ is fixed at 100 on every Linux architecture this app supports.
const TICKS_PER_SECOND: f64 = 100.;

#[derive(Clone, Copy, Default, Debug)]
pub struct Load {
    /// Porcentaje de la capacidad total del equipo.
    pub cpu: f64,
    pub memory: u64,
}
#[derive(Clone, Copy, Default, Debug)]
pub struct Usage {
    pub app: Load,
    pub children: Load,
}
impl Usage {
    pub fn label(&self) -> String {
        format!(
            "CPU {:.0}% · RAM {}",
            self.app.cpu + self.children.cpu,
            size(self.app.memory + self.children.memory)
        )
    }
    pub fn detail(&self) -> String {
        format!(
            "Aplicación: {:.1}% · {}  |  Shells, agentes y navegador: {:.1}% · {}",
            self.app.cpu,
            size(self.app.memory),
            self.children.cpu,
            size(self.children.memory)
        )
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
/// El proceso indicado y sus descendientes, sin las otras ventanas de la aplicación.
fn family(all: Vec<Process>, own: u32) -> Vec<Process> {
    let mut children: HashMap<u32, Vec<Process>> = HashMap::new();
    let mut found = Vec::new();
    for process in all {
        if process.pid == own {
            found.push(process);
        } else {
            children.entry(process.parent).or_default().push(process);
        }
    }
    let Some(name) = found.first().map(|p| p.name.clone()) else {
        return found;
    };
    let mut next = 0;
    while next < found.len() {
        let nested = children.remove(&found[next].pid).unwrap_or_default();
        found.extend(nested.into_iter().filter(|p| p.name != name));
        next += 1;
    }
    found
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
    pub fn sample(&mut self) -> Usage {
        let all = fs::read_dir("/proc")
            .into_iter()
            .flatten()
            .flatten()
            .filter(|e| e.file_name().as_encoded_bytes()[0].is_ascii_digit())
            .filter_map(|e| parse(&fs::read_to_string(e.path().join("stat")).ok()?))
            .collect();
        let own = std::process::id();
        let now = Instant::now();
        let cores = std::thread::available_parallelism().map_or(1, |n| n.get()) as f64;
        let mut usage = Usage::default();
        let mut ticks = HashMap::new();
        for process in family(all, own) {
            let load = if process.pid == own {
                &mut usage.app
            } else {
                &mut usage.children
            };
            load.memory += memory(process.pid);
            let key = (process.pid, process.start);
            if let Some((then, before)) = &self.last {
                // A process missing from the previous sample started after it.
                let used = process
                    .ticks
                    .saturating_sub(before.get(&key).copied().unwrap_or(0));
                let seconds = now.duration_since(*then).as_secs_f64().max(0.001);
                load.cpu += used as f64 / TICKS_PER_SECOND / seconds / cores * 100.;
            }
            ticks.insert(key, process.ticks);
        }
        self.last = Some((now, ticks));
        usage
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{process::Command, thread::sleep, time::Duration};

    #[test]
    fn parses_names_with_parentheses() {
        let p = parse("42 (a (b) c) S 7 1 1 0 -1 0 0 0 0 0 30 12 0 0 20 0 1 0 999 0").unwrap();
        assert_eq!((p.pid, p.parent, p.ticks, p.start), (42, 7, 42, 999));
        assert_eq!(p.name, "a (b) c");
        assert!(parse("").is_none());
    }
    #[test]
    fn skips_other_windows_and_their_children() {
        let process = |pid, parent, name: &str| Process {
            pid,
            parent,
            name: name.into(),
            ticks: 0,
            start: 0,
        };
        let all = vec![
            process(4, 3, "node"),
            process(1, 0, "systemd"),
            process(2, 1, "app"),
            process(3, 2, "bash"),
            process(5, 2, "app"),
            process(6, 5, "bash"),
            process(7, 1, "bash"),
        ];
        let pids: Vec<_> = family(all, 2).iter().map(|p| p.pid).collect();
        assert_eq!(pids, [2, 3, 4]);
    }
    #[test]
    fn measures_a_busy_child() {
        let mut sampler = Sampler::default();
        let mut child = Command::new("sh")
            .args(["-c", "while :; do :; done"])
            .spawn()
            .unwrap();
        sampler.sample();
        sleep(Duration::from_millis(700));
        let usage = sampler.sample();
        child.kill().unwrap();
        child.wait().unwrap();
        assert!(usage.app.memory > 1 << 20 && usage.children.memory > 0);
        assert!(usage.children.cpu > 0.5, "{usage:?}");
        assert!(usage.app.cpu + usage.children.cpu <= 105., "{usage:?}");
    }
    #[test]
    fn formats_sizes() {
        assert_eq!(size(512 << 20), "512 MB");
        assert_eq!(size(1536 << 20), "1.5 GB");
    }
}
