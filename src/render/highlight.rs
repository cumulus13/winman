//! Syntax highlighting of code blocks via syntect (pure-Rust regex engine), recoloured with
//! the active theme.

use super::theme::Theme;
use super::{Line, Rgb, Span, Style};
use std::sync::OnceLock;
use syntect::easy::HighlightLines;
use syntect::highlighting::FontStyle;
#[cfg(feature = "web")]
use syntect::html::{css_for_theme_with_class_style, ClassStyle, ClassedHTMLGenerator};
use syntect::parsing::SyntaxSet;
use syntect::util::LinesWithEndings;

static SYNTAXES: OnceLock<SyntaxSet> = OnceLock::new();

pub(crate) fn syntaxes() -> &'static SyntaxSet {
    SYNTAXES.get_or_init(two_face::syntax::extra_newlines)
}

fn normalize(lang: &str) -> String {
    let l = lang
        .trim()
        .trim_start_matches('{')
        .split(|c: char| c == ',' || c.is_whitespace() || c == '{' || c == '}')
        .next()
        .unwrap_or("")
        .trim_start_matches('.')
        .to_ascii_lowercase();
    match l.as_str() {
        "sh" | "shell" | "console" | "terminal" | "zsh" | "shell-session" | "shellsession"
        | "bash" => "bash".into(),
        "rs" => "rust".into(),
        "py" | "python3" => "python".into(),
        "js" | "node" => "javascript".into(),
        "ts" => "typescript".into(),
        "yml" => "yaml".into(),
        "cmd" | "batch" | "bat" | "dos" => "bat".into(),
        "ps1" | "pwsh" | "powershell" => "powershell".into(),
        "golang" => "go".into(),
        "c++" => "cpp".into(),
        "cs" | "csharp" => "c#".into(),
        "md" => "markdown".into(),
        "jsonc" | "json5" => "json".into(),
        "text" | "txt" | "plain" | "plaintext" | "output" | "none" => String::new(),
        other => other.to_string(),
    }
}

/// Highlight `code`. Returns one `Line` per source line (no trailing newline, tabs expanded,
/// no padding). Unknown or missing languages yield plain code-block colouring.
pub fn highlight(theme: &Theme, lang: Option<&str>, code: &str) -> Vec<Line> {
    let code = code.replace('\t', "    ");
    let base = theme.code_block;
    let ss = syntaxes();
    let token = lang.map(normalize).unwrap_or_default();
    let syntax = if token.is_empty() {
        None
    } else {
        ss.find_syntax_by_token(&token)
    };

    let Some(syntax) = syntax else {
        return code
            .lines()
            .map(|l| {
                if l.is_empty() {
                    Vec::new()
                } else {
                    vec![Span::new(l, base)]
                }
            })
            .collect();
    };

    let mut h = HighlightLines::new(syntax, &theme.syn);
    let mut out: Vec<Line> = Vec::new();
    for raw in LinesWithEndings::from(&code) {
        let mut line: Line = Vec::new();
        match h.highlight_line(raw, ss) {
            Ok(ranges) => {
                for (s, txt) in ranges {
                    let txt = txt.trim_end_matches(['\n', '\r']);
                    if txt.is_empty() {
                        continue;
                    }
                    let style = Style {
                        fg: Some(Rgb(s.foreground.r, s.foreground.g, s.foreground.b)),
                        bg: base.bg,
                        bold: s.font_style.contains(FontStyle::BOLD),
                        italic: s.font_style.contains(FontStyle::ITALIC),
                        underline: s.font_style.contains(FontStyle::UNDERLINE),
                        reverse: false,
                    };
                    line.push(Span::new(txt, style));
                }
            }
            Err(_) => {
                let txt = raw.trim_end_matches(['\n', '\r']);
                if !txt.is_empty() {
                    line.push(Span::new(txt, base));
                }
            }
        }
        out.push(line);
    }
    out
}

#[cfg(feature = "web")]
const CLASS: ClassStyle = ClassStyle::SpacedPrefixed { prefix: "s-" };

/// Highlight to HTML using `s-*` classes (styled by [`css_for`]). Unknown languages are escaped plain text.
#[cfg(feature = "web")]
pub fn highlight_html(lang: Option<&str>, code: &str) -> String {
    let ss = syntaxes();
    let token = lang.map(normalize).unwrap_or_default();
    let syntax = if token.is_empty() {
        None
    } else {
        ss.find_syntax_by_token(&token)
    };
    let Some(syntax) = syntax else {
        return crate::render::html::escape(code);
    };
    let mut g = ClassedHTMLGenerator::new_with_class_style(syntax, ss, CLASS);
    for line in LinesWithEndings::from(code) {
        if g.parse_html_for_line_which_includes_newline(line).is_err() {
            return crate::render::html::escape(code);
        }
    }
    g.finalize()
}

/// CSS for the `s-*` classes of `theme`, every rule prefixed with `scope` (e.g. `:root[data-theme="dark"]`).
#[cfg(feature = "web")]
pub fn css_for(theme: &syntect::highlighting::Theme, scope: &str) -> String {
    let raw = css_for_theme_with_class_style(theme, CLASS).unwrap_or_default();
    let mut out = String::new();
    for rule in raw.split('}') {
        let Some((sel, body)) = rule.split_once('{') else {
            continue;
        };
        let sel = sel.trim();
        if sel.is_empty() || sel == ".code" {
            continue; // block background/foreground come from the page CSS variables
        }
        let body: String = body
            .lines()
            .filter(|l| !l.trim_start().starts_with("background-color"))
            .collect::<Vec<_>>()
            .join(" ");
        out.push_str(&format!("{scope} {sel} {{ {} }}\n", body.trim()));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::{line_text, theme};

    #[test]
    fn rust_keyword_is_orange() {
        let th = theme::by_name("fruity").unwrap();
        let l = highlight(&th, Some("rust"), "fn main() { let x = 1; }");
        assert_eq!(line_text(&l[0]), "fn main() { let x = 1; }");
        let fn_span = l[0]
            .iter()
            .find(|s| s.text.trim() == "fn")
            .expect("fn span");
        assert_eq!(fn_span.style.fg, Some(Rgb(0xfb, 0x66, 0x0a)));
        assert!(fn_span.style.bold);
    }

    #[test]
    fn unknown_lang_is_plain() {
        let th = theme::by_name("fruity").unwrap();
        let l = highlight(&th, Some("zzzz"), "a\n\nb");
        assert_eq!(l.len(), 3);
        assert!(l[1].is_empty());
    }

    #[test]
    fn toml_and_bash_are_known() {
        let th = theme::by_name("fruity").unwrap();
        for lang in ["toml", "bash", "json", "python", "go", "bat", "yaml"] {
            let l = highlight(&th, Some(lang), "x");
            assert_eq!(l.len(), 1, "{lang}");
        }
        let ss = syntaxes();
        for lang in ["toml", "bash", "go", "bat"] {
            assert!(
                ss.find_syntax_by_token(&normalize(lang)).is_some(),
                "{lang}"
            );
        }
    }
}
