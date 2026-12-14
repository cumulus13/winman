# Architecture

```
src/
  main.rs        CLI (clap), argument interpretation, orchestration, colour/width detection
  config.rs      docs folders: WINMAN_HOME (primary) + WINMAN_PATH
  index.rs       scan + classify files, name matching/ranking, descriptions, text decoding, .so aliases
  manage.rs      --init / --add / --import
  helpcap.rs     PATH lookup and `tool --help` capture (timeout, threads for pipes)
  pager.rs       decides: print, external pager, or the built-in viewer
  picker.rs      interactive fuzzy picker (filter, select, open)
  cache.rs       on-disk description cache (path + mtime + size -> one-liner)
  viewer.rs      full-screen pager: scrolling, regex search, highlight, help, resize (crossterm, alt screen)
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
  web/           `man --web` (feature `web`): mod.rs (axum routes, snapshot, pages), md.rs (Markdown → HTML),
                 sanitize.rs (HTML allow-list), lines.rs (terminal Lines → HTML), search.rs (in-memory full-text index),
                 assets/ (app.css, app.js, theme.js, embedded mermaid.min.js.gz)
tests/cli.rs     end-to-end tests with the real binary
tests/web.rs     end-to-end tests of the web server (real process, raw HTTP)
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

## Topics

`index::topic()` narrows the docs matching a tool name by file stem: exact, else unique prefix, else unique substring.
`main.rs` uses it for `man TOOL TOPIC` and `man TOOL/TOPIC`; if the second word is not a topic but is itself a tool, it is
treated as a separate name.

## Pager

`main.rs` builds `Item`s (documents, notes, listings) and hands the pager a `render(cols) -> Vec<Line>` closure, so the viewer can
re-wrap on resize. Search runs on the plain text of rendered lines; highlighting splits spans at match boundaries
(`viewer::highlight_line`) and `View::screen()` is a pure function, which is how the viewer is unit-tested without a terminal.

## Web UI

A `Snapshot` (docs, unique slugs, tools, link-resolution maps, lazily built search index) is rebuilt when the (path, mtime, size) stamp of any
doc changes (checked at most every 2 s). Pages are server-rendered; Markdown goes through `pulldown-cmark` events (code blocks → syntect HTML or
`<pre class="mermaid">`, headings → ids + TOC, links/images → resolved URLs, raw HTML → `Sanitizer`). Light/dark are CSS variables on
`:root[data-theme]`; syntax colours are generated from the same syntect themes (`fruity` for dark, `InspiredGitHub` for light).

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
