//! Colour themes. The default, `fruity`, uses the exact colours of the Pygments `fruity` style
//! (keyword #fb660a bold, string #0086d2, number #0086f7 bold, comment #008800 italic,
//! function #ff0086 bold, type #cdcaa9 bold, preproc #ff0007 bold, text #ffffff, bg #111111).

use super::{Rgb, Style};
use std::str::FromStr;
use syntect::highlighting::{
    Color, FontStyle, ScopeSelectors, StyleModifier, Theme as SynTheme, ThemeItem, ThemeSettings,
};

pub const NAMES: [&str; 3] = ["fruity", "monokai", "native"];

#[derive(Clone, Copy)]
struct Tok {
    c: Rgb,
    bold: bool,
    italic: bool,
}

const fn t(r: u8, g: u8, b: u8, bold: bool, italic: bool) -> Tok {
    Tok {
        c: Rgb(r, g, b),
        bold,
        italic,
    }
}

struct Palette {
    name: &'static str,
    bg: Rgb,
    text: Rgb,
    dim: Rgb,
    keyword: Tok,
    kw_type: Tok,
    number: Tok,
    string: Tok,
    comment: Tok,
    function: Tok,
    class: Tok,
    attribute: Tok,
    tag: Tok,
    constant: Tok,
    preproc: Tok,
    builtin: Tok,
    operator: Tok,
}

const FRUITY: Palette = Palette {
    name: "fruity",
    bg: Rgb(0x11, 0x11, 0x11),
    text: Rgb(0xff, 0xff, 0xff),
    dim: Rgb(0x88, 0x88, 0x88),
    keyword: t(0xfb, 0x66, 0x0a, true, false),
    kw_type: t(0xcd, 0xca, 0xa9, true, false),
    number: t(0x00, 0x86, 0xf7, true, false),
    string: t(0x00, 0x86, 0xd2, false, false),
    comment: t(0x00, 0x88, 0x00, false, true),
    function: t(0xff, 0x00, 0x86, true, false),
    class: t(0xff, 0xff, 0xff, false, false),
    attribute: t(0xff, 0x00, 0x86, true, false),
    tag: t(0xfb, 0x66, 0x0a, true, false),
    constant: t(0x00, 0x86, 0xd2, false, false),
    preproc: t(0xff, 0x00, 0x07, true, false),
    builtin: t(0xff, 0xff, 0xff, false, false),
    operator: t(0xff, 0xff, 0xff, false, false),
};

const MONOKAI: Palette = Palette {
    name: "monokai",
    bg: Rgb(0x27, 0x28, 0x22),
    text: Rgb(0xf8, 0xf8, 0xf2),
    dim: Rgb(0x95, 0x90, 0x77),
    keyword: t(0x66, 0xd9, 0xef, false, false),
    kw_type: t(0x66, 0xd9, 0xef, false, false),
    number: t(0xae, 0x81, 0xff, false, false),
    string: t(0xe6, 0xdb, 0x74, false, false),
    comment: t(0x95, 0x90, 0x77, false, false),
    function: t(0xa6, 0xe2, 0x2e, false, false),
    class: t(0xa6, 0xe2, 0x2e, false, false),
    attribute: t(0xa6, 0xe2, 0x2e, false, false),
    tag: t(0xff, 0x46, 0x89, false, false),
    constant: t(0x66, 0xd9, 0xef, false, false),
    preproc: t(0x95, 0x90, 0x77, false, false),
    builtin: t(0xa6, 0xe2, 0x2e, false, false),
    operator: t(0xff, 0x46, 0x89, false, false),
};

const NATIVE: Palette = Palette {
    name: "native",
    bg: Rgb(0x20, 0x20, 0x20),
    text: Rgb(0xd0, 0xd0, 0xd0),
    dim: Rgb(0xab, 0xab, 0xab),
    keyword: t(0x6e, 0xbf, 0x26, true, false),
    kw_type: t(0x6e, 0xbf, 0x26, true, false),
    number: t(0x51, 0xb2, 0xfd, false, false),
    string: t(0xed, 0x9d, 0x13, false, false),
    comment: t(0xab, 0xab, 0xab, false, true),
    function: t(0x71, 0xad, 0xff, false, false),
    class: t(0x71, 0xad, 0xff, false, false),
    attribute: t(0xbb, 0xbb, 0xbb, false, false),
    tag: t(0x6e, 0xbf, 0x26, true, false),
    constant: t(0x40, 0xff, 0xff, false, false),
    preproc: t(0xff, 0x3a, 0x3a, true, false),
    builtin: t(0x2f, 0xbc, 0xcd, false, false),
    operator: t(0xd0, 0xd0, 0xd0, false, false),
};

#[derive(Clone)]
pub struct Theme {
    pub text: Style,
    pub h1: Style,
    pub h2: Style,
    pub h3: Style,
    pub h4: Style,
    pub bold: Style,
    pub italic: Style,
    pub code: Style,
    pub link: Style,
    pub url: Style,
    pub bullet: Style,
    pub quote: Style,
    pub rule: Style,
    pub dim: Style,
    pub flag: Style,
    pub arg: Style,
    pub code_block: Style,
    pub syn: SynTheme,
}

pub fn by_name(name: &str) -> Option<Theme> {
    match name.to_ascii_lowercase().as_str() {
        "fruity" => Some(build(&FRUITY)),
        "monokai" => Some(build(&MONOKAI)),
        "native" => Some(build(&NATIVE)),
        _ => None,
    }
}

fn st(t: Tok) -> Style {
    let mut s = Style::color(t.c);
    s.bold = t.bold;
    s.italic = t.italic;
    s
}

fn build(p: &Palette) -> Theme {
    let bold_of = |t: Tok| st(t).bold();
    Theme {
        text: Style::color(p.text),
        h1: bold_of(p.keyword),
        h2: bold_of(p.function),
        h3: bold_of(p.number),
        h4: bold_of(p.kw_type),
        bold: Style::color(p.text).bold(),
        italic: Style::color(p.kw_type.c).italic(),
        code: Style::color(p.string.c),
        link: Style::color(p.number.c).underline(),
        url: Style::color(p.dim),
        bullet: st(p.keyword),
        quote: Style::color(p.comment.c),
        rule: Style::color(p.dim),
        dim: Style::color(p.dim),
        flag: bold_of(p.attribute),
        arg: Style::color(p.kw_type.c),
        code_block: Style::color(p.text).on(p.bg),
        syn: syn_theme(p),
    }
}

fn color(c: Rgb) -> Color {
    Color {
        r: c.0,
        g: c.1,
        b: c.2,
        a: 0xff,
    }
}

fn item(sel: &str, t: Tok) -> ThemeItem {
    let mut fs = FontStyle::empty();
    if t.bold {
        fs |= FontStyle::BOLD;
    }
    if t.italic {
        fs |= FontStyle::ITALIC;
    }
    ThemeItem {
        scope: ScopeSelectors::from_str(sel).expect("valid scope selector"),
        style: StyleModifier {
            foreground: Some(color(t.c)),
            background: None,
            font_style: Some(fs),
        },
    }
}

fn syn_theme(p: &Palette) -> SynTheme {
    SynTheme {
        name: Some(p.name.to_string()),
        author: None,
        settings: ThemeSettings {
            foreground: Some(color(p.text)),
            background: Some(color(p.bg)),
            ..ThemeSettings::default()
        },
        scopes: vec![
            item("comment", p.comment),
            item("keyword, storage", p.keyword),
            item("keyword.operator", p.operator),
            item("storage.type.numeric, storage.type.primitive, support.type.primitive, support.type.builtin", p.kw_type),
            item("constant.language", p.keyword),
            item("constant.numeric", p.number),
            item("string, constant.character", p.string),
            item("constant.other, support.constant, variable.other.constant", p.constant),
            item("entity.name.function, entity.name.command", p.function),
            item("support.function, support.macro, variable.function", p.builtin),
            item("entity.name.type, entity.name.class, entity.name.struct, entity.name.enum, entity.name.trait, support.class", p.class),
            item("entity.name.tag", p.tag),
            item("entity.other.attribute-name, support.type.property-name, meta.attribute", p.attribute),
            item("meta.preprocessor, keyword.control.import.include, invalid", p.preproc),
            item("markup.heading", p.keyword),
            item("markup.bold", t(p.text.0, p.text.1, p.text.2, true, false)),
            item("markup.italic", t(p.text.0, p.text.1, p.text.2, false, true)),
            item("markup.inserted", p.comment),
            item("markup.deleted", p.preproc),
        ],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fruity_is_default_palette() {
        let t = by_name("fruity").unwrap();
        assert_eq!(t.h1.fg, Some(Rgb(0xfb, 0x66, 0x0a)));
        assert!(t.h1.bold);
        assert!(by_name("nope").is_none());
    }
}
