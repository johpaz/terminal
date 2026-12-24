use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::path::PathBuf;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
pub enum Panel {
    Files,
    Editor,
    Browser,
    Git,
    Term(u32),
}
use Panel::*;
#[derive(Clone, Serialize, Deserialize)]
pub enum Node {
    Tabs {
        items: Vec<Panel>,
        active: Panel,
    },
    Split {
        vertical: bool,
        ratio: f32,
        first: Box<Node>,
        second: Box<Node>,
    },
}
#[derive(Clone, Serialize, Deserialize)]
pub struct Layout {
    pub tree: Node,
    pub hidden: BTreeSet<Panel>,
    /// Perfil de cada sesión según su `Term`; vacío si se cerró.
    pub profiles: Vec<String>,
    pub url: String,
    /// Repositorio elegido en el panel Git.
    #[serde(default)]
    pub repo: Option<PathBuf>,
    /// Los agentes de la carpeta pueden usar el navegador.
    #[serde(default)]
    pub agent_browser: bool,
}
impl Default for Layout {
    fn default() -> Self {
        Self {
            tree: Node::split(
                false,
                0.19,
                Node::tabs(vec![Files]),
                Node::split(
                    false,
                    0.59,
                    Node::tabs(vec![Term(0), Editor]),
                    Node::tabs(vec![Browser, Git]),
                ),
            ),
            hidden: BTreeSet::new(),
            profiles: vec!["Shell".into()],
            url: String::new(),
            repo: None,
            agent_browser: false,
        }
    }
}
impl Layout {
    /// Kind of session and its position among the open ones of that kind.
    pub fn session_name(&self, id: u32) -> String {
        // A damaged layout may mention a session that no longer exists.
        let Some(before) = self.profiles.get(..=id as usize) else {
            return "Sesión".into();
        };
        let name = &before[id as usize];
        let number = before.iter().filter(|p| *p == name).count();
        format!("{name} {number}")
    }
    /// New sessions always go last, so opening one never renumbers the others.
    pub fn add_profile(&mut self, name: String) -> u32 {
        self.trim_profiles();
        self.profiles.push(name);
        self.profiles.len() as u32 - 1
    }
    pub fn close_profile(&mut self, id: u32) {
        self.profiles[id as usize].clear();
        self.trim_profiles();
    }
    fn trim_profiles(&mut self) {
        while self.profiles.last().is_some_and(String::is_empty) {
            self.profiles.pop();
        }
    }
}
#[derive(Clone, Copy, Default, Debug)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}
pub enum Region {
    Pane(Rect, Vec<Panel>, Panel),
    Bar(Rect, Vec<bool>, bool, Rect),
}
impl Node {
    fn tabs(items: Vec<Panel>) -> Self {
        Self::Tabs {
            active: items[0],
            items,
        }
    }
    fn split(vertical: bool, ratio: f32, a: Node, b: Node) -> Self {
        Self::Split {
            vertical,
            ratio,
            first: Box::new(a),
            second: Box::new(b),
        }
    }
    pub fn group(&mut self, p: Panel) -> Option<&mut Self> {
        match self {
            Self::Tabs { items, .. } if items.contains(&p) => Some(self),
            Self::Split { first, second, .. } => first.group(p).or_else(|| second.group(p)),
            _ => None,
        }
    }
    pub fn activate(&mut self, p: Panel) {
        if let Some(Self::Tabs { active, .. }) = self.group(p) {
            *active = p;
        }
    }
    pub fn add(&mut self, p: Panel, target: Panel, axis: Option<bool>) {
        if let Some(group) = self.group(target) {
            if let Some(vertical) = axis {
                *group = Self::split(vertical, 0.5, group.clone(), Self::tabs(vec![p]));
            } else if let Self::Tabs { items, active } = group {
                items.push(p);
                *active = p;
            }
        }
    }
    pub fn remove(&mut self, p: Panel) -> bool {
        match self {
            Self::Tabs { items, active } => {
                items.retain(|&item| item != p);
                if items.is_empty() {
                    return true;
                }
                if *active == p {
                    *active = items[0]
                }
            }
            Self::Split { first, second, .. } => {
                if first.remove(p) {
                    *self = *second.clone()
                } else if second.remove(p) {
                    *self = *first.clone()
                }
            }
        }
        false
    }
    pub fn resize(&mut self, path: &[bool], value: f32) {
        if let Self::Split {
            ratio,
            first,
            second,
            ..
        } = self
        {
            match path.split_first() {
                None => *ratio = value.clamp(0.08, 0.92),
                Some((right, tail)) => if *right { second } else { first }.resize(tail, value),
            }
        }
    }
    fn visible(&self, hidden: &BTreeSet<Panel>) -> bool {
        match self {
            Self::Tabs { items, .. } => items.iter().any(|p| !hidden.contains(p)),
            Self::Split { first, second, .. } => first.visible(hidden) || second.visible(hidden),
        }
    }
    pub fn regions(
        &self,
        r: Rect,
        hidden: &BTreeSet<Panel>,
        path: &mut Vec<bool>,
        out: &mut Vec<Region>,
    ) {
        match self {
            Self::Tabs { items, active } => {
                let visible: Vec<_> = items
                    .iter()
                    .copied()
                    .filter(|p| !hidden.contains(p))
                    .collect();
                if let Some(&first) = visible.first() {
                    let selected = if visible.contains(active) {
                        *active
                    } else {
                        first
                    };
                    out.push(Region::Pane(r, visible, selected));
                }
            }
            Self::Split {
                vertical,
                ratio,
                first,
                second,
            } => {
                let mut a = r;
                let mut b = r;
                if first.visible(hidden) && second.visible(hidden) {
                    let space = if *vertical { r.h } else { r.w };
                    let min = (space * 0.44).min(if *vertical { 112. } else { 175. });
                    let pos = (space * ratio).clamp(min, space - min);
                    let bar = if *vertical {
                        a.h = pos - 3.;
                        b.y += pos + 3.;
                        b.h -= pos + 3.;
                        Rect {
                            y: r.y + pos - 3.,
                            h: 6.,
                            ..r
                        }
                    } else {
                        a.w = pos - 3.;
                        b.x += pos + 3.;
                        b.w -= pos + 3.;
                        Rect {
                            x: r.x + pos - 3.,
                            w: 6.,
                            ..r
                        }
                    };
                    out.push(Region::Bar(bar, path.clone(), *vertical, r));
                }
                for (right, node, area) in [(false, first, a), (true, second, b)] {
                    path.push(right);
                    node.regions(area, hidden, path, out);
                    path.pop();
                }
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn collapse_and_restore() {
        let mut layout = Layout::default();
        layout.tree.resize(&[], 0.3);
        let area = Rect {
            x: 0.,
            y: 0.,
            w: 1000.,
            h: 700.,
        };
        for (hidden, width) in [(true, 587.), (false, 297.)] {
            layout.hidden.clear();
            if hidden {
                layout.hidden.insert(Files);
            }
            let mut regions = vec![];
            layout
                .tree
                .regions(area, &layout.hidden, &mut vec![], &mut regions);
            let first = regions
                .into_iter()
                .find_map(|r| {
                    if let Region::Pane(r, ..) = r {
                        Some(r.w)
                    } else {
                        None
                    }
                })
                .unwrap();
            assert!((first - width).abs() < 0.1);
        }
    }
    #[test]
    fn numbers_count_only_open_sessions_of_each_kind() {
        let mut layout = Layout::default();
        // Saved by earlier versions, which kept every closed session.
        layout.profiles.resize(18, String::new());
        layout.profiles.push("Claude".into());
        layout.profiles.resize(22, String::new());
        assert_eq!(layout.session_name(0), "Shell 1");
        assert_eq!(layout.session_name(18), "Claude 1");
        let shell = layout.add_profile("Shell".into());
        let claude = layout.add_profile("Claude".into());
        assert_eq!((shell, claude), (19, 20));
        assert_eq!(layout.session_name(shell), "Shell 2");
        assert_eq!(layout.session_name(claude), "Claude 2");
        layout.close_profile(18);
        assert_eq!(layout.session_name(claude), "Claude 1");
        layout.close_profile(claude);
        layout.close_profile(shell);
        assert_eq!(layout.profiles, ["Shell"]);
        let claude = layout.add_profile("Claude".into());
        assert_eq!((claude, layout.session_name(1)), (1, "Claude 1".into()));
        assert_eq!(layout.session_name(9), "Sesión");
    }
    #[test]
    fn move_and_split() {
        let mut tree = Layout::default().tree;
        tree.remove(Files);
        tree.add(Files, Git, Some(true));
        tree.remove(Git);
        tree.remove(Browser);
        assert!(tree.group(Files).is_some());
        assert!(tree.group(Term(0)).is_some());
    }
}
