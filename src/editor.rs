use gpui_component::{highlighter::Language, input::TabSize};
use std::path::Path;

// GPUI's TSX query covers types but omits standard JS expressions and JSX tags.
pub fn init() {
    use gpui_component::highlighter::LanguageRegistry;
    let registry = LanguageRegistry::singleton();
    let typescript = registry.language("typescript").unwrap();
    let mut tsx = registry.language("tsx").unwrap();
    tsx.highlights = format!(
        "{}\n{}",
        typescript.highlights,
        r#"
        (jsx_opening_element name: (identifier) @tag)
        (jsx_closing_element name: (identifier) @tag)
        (jsx_self_closing_element name: (identifier) @tag)
        (jsx_attribute (property_identifier) @attribute)
    "#
    )
    .into();
    registry.register("tsx", &tsx);
}

pub fn language(path: &Path) -> Language {
    let name = path
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .to_ascii_lowercase();
    match name.as_str() {
        "makefile" | "gnumakefile" => return Language::Make,
        "cmakelists.txt" => return Language::CMake,
        "cargo.lock" => return Language::Toml,
        ".bashrc" | ".zshrc" | ".profile" => return Language::Bash,
        _ => {}
    }
    let ext = name.rsplit_once('.').map_or("", |(_, ext)| ext);
    match ext {
        "jsx" | "mjs" | "cjs" => Language::JavaScript,
        "mts" | "cts" => Language::TypeScript,
        "htm" | "vue" | "svelte" | "svg" | "xml" => Language::Html,
        "sass" | "less" => Language::Css,
        "pyi" | "pyw" => Language::Python,
        "zsh" | "bash" => Language::Bash,
        "h" => Language::C,
        "hpp" | "cc" | "cxx" | "hxx" => Language::Cpp,
        "gql" => Language::GraphQL,
        "patch" => Language::Diff,
        "json5" => Language::Json,
        _ => Language::from_str(ext),
    }
}

pub fn indentation(language: Language, text: &str) -> TabSize {
    let mut spaces = None;
    let mut tabs = 0;
    let mut indented = 0;
    for line in text
        .lines()
        .take(500)
        .filter(|line| !line.trim().is_empty())
    {
        if line.starts_with('\t') {
            tabs += 1;
        } else {
            let width = line.len() - line.trim_start_matches(' ').len();
            if width >= 2 {
                indented += 1;
                spaces = Some(spaces.map_or(width, |previous: usize| previous.min(width)));
            }
        }
    }
    let hard_tabs = if indented + tabs == 0 {
        matches!(language, Language::Go | Language::Make)
    } else {
        tabs > indented
    };
    let default = match language {
        Language::Rust
        | Language::Python
        | Language::Go
        | Language::C
        | Language::Cpp
        | Language::CSharp
        | Language::Java
        | Language::Swift
        | Language::Make => 4,
        _ => 2,
    };
    TabSize {
        tab_size: spaces.filter(|n| *n <= 8).unwrap_or(default),
        hard_tabs,
    }
}

pub fn for_disk(original: &str, edited: String) -> String {
    // Enter inserts LF. Keep a uniformly CRLF file consistent after edits.
    if original.contains("\r\n")
        && original
            .split_inclusive('\n')
            .all(|s| !s.ends_with('\n') || s.ends_with("\r\n"))
    {
        edited.replace("\r\n", "\n").replace('\n', "\r\n")
    } else {
        edited
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_component::{
        Rope,
        highlighter::{HighlightTheme, SyntaxHighlighter},
    };

    #[test]
    fn source_files_have_real_syntax_colors() {
        init();
        for (name, source, expected) in [
            ("main.rs", "fn main() { let x = 42; }", Language::Rust),
            ("App.TSX", "const x = <div>hola</div>;", Language::Tsx),
            ("main.ts", "const x: number = 42;", Language::TypeScript),
            ("main.py", "def f():\n    return 42", Language::Python),
            ("index.mjs", "const s = 'hola';", Language::JavaScript),
            ("Cargo.toml", "[package]\nname = \"test\"", Language::Toml),
            ("app.json", "{\"name\":true}", Language::Json),
            ("style.css", "body { color: red; }", Language::Css),
            ("index.html", "<body>hola</body>", Language::Html),
        ] {
            let lang = language(Path::new(name));
            assert_eq!(lang, expected);
            let mut parser = SyntaxHighlighter::new(lang.name());
            parser.update(None, &Rope::from(source));
            let ranges = parser.styles(&(0..source.len()), &HighlightTheme::default_dark());
            assert!(
                ranges.iter().any(|(_, style)| style.color.is_some()),
                "{name}"
            );
        }
        assert_eq!(language(Path::new("sample.unknown")), Language::Plain);
    }

    #[test]
    fn keeps_existing_indent_and_line_endings() {
        assert_eq!(indentation(Language::Rust, "").tab_size, 4);
        assert_eq!(
            indentation(Language::Rust, "fn main() {\n  test();\n}").tab_size,
            2
        );
        assert!(indentation(Language::JavaScript, "if (x) {\n\ty();\n}").hard_tabs);
        assert_eq!(for_disk("x\r\ny\r\n", "x\r\ny\nz".into()), "x\r\ny\r\nz");
        assert_eq!(for_disk("a\nb", "a\nb".into()), "a\nb");
    }
}
