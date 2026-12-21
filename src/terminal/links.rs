use super::{CellPoint, Column, Dimensions, Line, Reply, Term};
use alacritty_terminal::{
    index::{Boundary, Direction},
    term::search::{Match, RegexIter, RegexSearch},
};
use std::borrow::Cow;

pub(super) struct Links {
    regex: RegexSearch,
    ranges: Vec<(Match, String)>,
    pub dirty: bool,
}

fn web_url(text: &str) -> bool {
    url::Url::parse(text)
        .is_ok_and(|url| matches!(url.scheme(), "http" | "https") && url.has_host())
}

fn trim_url(mut text: &str) -> &str {
    while let Some(last) = text.chars().next_back() {
        let open = match last {
            ')' => '(',
            ']' => '[',
            '}' => '{',
            '.' | ',' | ';' | ':' | '!' => {
                text = &text[..text.len() - 1];
                continue;
            }
            _ => break,
        };
        if text.matches(open).count() >= text.matches(last).count() {
            break;
        }
        text = &text[..text.len() - 1];
    }
    text
}

impl Links {
    pub fn new() -> Self {
        Self {
            regex: RegexSearch::new(r#"(?i)https?://[^\s<>"'“”‘’]+"#).unwrap(),
            ranges: Vec::new(),
            dirty: true,
        }
    }
    pub fn refresh(&mut self, term: &Term<Reply>) {
        if !self.dirty {
            return;
        }
        self.dirty = false;
        self.ranges.clear();
        // Include the rest of any soft-wrapped lines crossing the viewport.
        let top = Line(-(term.grid().display_offset() as i32));
        let start = term.line_search_left(CellPoint::new(top, Column(0)));
        let end = term.line_search_right(CellPoint::new(
            Line(top.0 + term.screen_lines() as i32 - 1),
            term.last_column(),
        ));
        for range in RegexIter::new(start, end, Direction::Right, term, &mut self.regex) {
            let raw = term.bounds_to_string(*range.start(), *range.end());
            let text = trim_url(&raw);
            if web_url(text) {
                let last = range
                    .end()
                    .sub(term, Boundary::Grid, raw.len() - text.len());
                self.ranges.push((*range.start()..=last, text.to_owned()));
            }
        }
    }
    pub fn at(&self, term: &Term<Reply>, p: CellPoint) -> Option<Cow<'_, str>> {
        if self.dirty
            || p.column > term.last_column()
            || p.line < term.topmost_line()
            || p.line > term.bottommost_line()
        {
            return None;
        }
        if let Some(link) = term.grid()[p].hyperlink() {
            return web_url(link.uri()).then(|| Cow::Owned(link.uri().to_owned()));
        }
        let i = self.ranges.partition_point(|(range, _)| *range.end() < p);
        let (range, url) = self.ranges.get(i)?;
        range.contains(&p).then_some(Cow::Borrowed(url))
    }
}

#[cfg(test)]
mod tests {
    use super::{CellPoint, Column, Line, Links, Reply, Term};
    use crate::terminal::{Processor, Selection, SelectionType, Side, SizeGrid};

    fn screen(data: &[u8]) -> (Term<Reply>, Links) {
        let mut term = Term::new(
            Default::default(),
            &SizeGrid(20, 8),
            Reply(std::sync::mpsc::channel().0),
        );
        let mut parser: Processor = Processor::new();
        parser.advance(&mut term, data);
        let mut links = Links::new();
        links.refresh(&term);
        (term, links)
    }
    #[test]
    fn github_device_link_wraps_and_copies_without_newlines() {
        let (mut term, links) = screen(b"Go (https://github.com/login/device).\r\ncode");
        let start = CellPoint::new(Line(0), Column(4));
        let end = CellPoint::new(Line(1), Column(14));
        let url = "https://github.com/login/device";
        for p in [start, end] {
            assert_eq!(links.at(&term, p).as_deref(), Some(url));
        }
        assert!(
            links
                .at(&term, CellPoint::new(Line(1), Column(15)))
                .is_none()
        );
        let mut selection = Selection::new(SelectionType::Simple, end, Side::Left);
        selection.update(start, Side::Right);
        selection.include_all();
        term.selection = Some(selection);
        assert_eq!(term.selection_to_string().as_deref(), Some(url));
    }
    #[test]
    fn osc8_allows_only_web_links() {
        let (term,links)=screen(b"\x1b]8;;https://github.com\x07Open\x1b]8;;\x07 \x1b]8;;file:///tmp/file\x07File\x1b]8;;\x07");
        assert_eq!(
            links
                .at(&term, CellPoint::new(Line(0), Column(1)))
                .as_deref(),
            Some("https://github.com")
        );
        assert!(
            links
                .at(&term, CellPoint::new(Line(0), Column(6)))
                .is_none()
        );
    }
    #[test]
    fn preserves_query_fragment_and_balanced_parentheses() {
        let (_, links) = screen(b"http://localhost:3000/a(b)?x=1&y=2#hash.\r\nhttps://example.org");
        assert_eq!(links.ranges[0].1, "http://localhost:3000/a(b)?x=1&y=2#hash");
        assert_eq!(links.ranges[1].1, "https://example.org");
    }
}
