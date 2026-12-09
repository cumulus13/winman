# Architecture

```
src/
  main.rs        CLI (clap), argument interpretation, orchestration, colour/width detection
  config.rs      docs folders: WINMAN_HOME (primary) + WINMAN_PATH
  index.rs       scan + classify files, name matching/ranking, descriptions, text decoding, .so aliases
  manage.rs      --init / --add / --import
  helpcap.rs     PATH lookup and `tool --help` capture (timeout, threads for pipes)
  pager.rs       external pager or built-in pager (crossterm raw mode)
  render/
    mod.rs       Style/Span/Line, ANSI output (truecolor / 256), strip_ansi
    theme.rs     palettes (fruity, monokai, native) -> UI styles + a syntect theme
    highlight.rs syntect (pure-Rust regex) + two-face extra syntaxes
    wrap.rs      word wrap over styled spans, hard split
    blocks.rs    block emitter: prefix stack (quotes, list items), gaps, code blocks, rules
    markdown.rs  pulldown-cmark events -> blocks
    html.rs      tiny lexer + renderer
    roff.rs      man(7) + mdoc subset interpreter
    plain.rs     text and --help renderers
tests/cli.rs     end-to-end tests with the real binary
```

## Flow

1. `config::roots()` → `index::scan()` builds a flat list of `Doc { path, stem, section, format, ancestors }`.
2. `index::find()` matches `stem == name` (kind 0) or any ancestor folder `== name` (kind 1), then ranks by
   kind, format (man < md < html < help < text), generic-name (README first), section, root order, path.
3. The doc is read (`.gz` and UTF-16 handled), `.so` aliases are followed, then rendered into `Vec<Line>`
   (`Line = Vec<Span>`, `Span = text + Style`). Renderers never emit escape codes.
4. `to_ansi()` converts lines to SGR sequences (adjacent equal styles are merged); `pager` prints.

Because rendering produces styled spans first, width calculations are exact (Unicode width) and `--color never`
is just "skip the SGR step".

## Adding a theme

Add a `Palette` constant in `theme.rs` (colours taken from a Pygments style) and register it in `by_name` and `NAMES`.

## Adding a format

Add a variant to `index::Format`, extension mapping in `classify`, a renderer returning `Vec<Line>`, and a branch in
`main::render_text`.

## 👤 Author
        
[Hadi Cahyadi](mailto:cumulus13@gmail.com)
    

[![Buy Me a Coffee](https://www.buymeacoffee.com/assets/img/custom_images/orange_img.png)](https://www.buymeacoffee.com/cumulus13)

[![Donate via Ko-fi](https://ko-fi.com/img/githubbutton_sm.svg)](https://ko-fi.com/cumulus13)
 
[Support me on Patreon](https://www.patreon.com/cumulus13)