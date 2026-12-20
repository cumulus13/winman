# Changelog

## 0.1.11

* Web search can be scoped: `mpdpop:words` searches only inside that tool (unique prefixes work), `mpdpop/usage:words` a single
  document or folder, `mpdpop:` lists a tool's documents. Also `"exact phrase"`, `!exclude`, `fmt:md|man|html|text|help`, `in:tool`.
* "in: tool" toggle on document pages, "Search only in …" suggestions while typing, removable filter chips and search tips on the results page.
* `/api/search` returns an object (`scope`, `note`, `hl`, `scopes`, `items`) and accepts `in=TOOL`.

## 0.1.8

* Credits: author name and e-mail in the `man --web` footer (every page, `<meta name="author">`), `--help`, README, man page, license and crate metadata.

## 0.1.7

* `man --web`: local documentation website (axum + tokio): per-tool navigation, TOC with scroll-spy, live search suggestions and a
  full-text results page, dark/light theme, server-side syntax highlighting, GitHub alerts, tables, task lists, footnotes.
* Mermaid diagrams in Markdown (Mermaid 11 embedded, offline, theme-aware, click to enlarge).
* Man pages, HTML, text and `--help` docs in the web UI (HTML is sanitised); links/images between docs are resolved; new files are picked up live.
* Hardening: loopback-only by default, Host-header check, strict CSP, allow-list HTML sanitiser, path-traversal-safe `/raw/`.
* New cargo feature `web` (default). `--no-default-features` builds the CLI without the server and Mermaid.

## 0.1.6

* Built for large collections: every file has a unique label (`tool/USAGE`, `tool/docs/API`); README/index collapse to their
  folder, other "generic" names (USAGE, HELP, …) no longer collapse into the tool name.
* `man -l` is one line per tool with doc count; `-l -a` lists every file; `-l NAME` lists a tool's files.
* Interactive fuzzy picker (`man`, `man -i`); unique tool-name prefixes (`man mpd`); nested topics (`man tool docs/api`).
* On-disk description cache; descriptions skip "Start with:"-style intros and Markdown noise.
* Shell completion (`--names`, `--completions bash|zsh|fish`), `--doctor`, `--keep`, `MAN_PAGER=none|builtin`.
* Fixed: infinite recursion when a section filter and a prefix lookup were combined.

## 0.1.3

* Open one file of a tool: `man TOOL TOPIC`, `man TOOL/TOPIC`, unique-prefix topics; the main doc lists the other topics.
* `man -l NAME` lists the docs of one tool; unknown/ambiguous topics list the candidates.
* New full-screen pager with `less`/`vim` keys: scroll both ways, `/` `?` `n` `N` regex search with highlight, help, resize.
* `-s REGEX` opens at the first match; `-K REGEX` searches the text of all docs.
* `--remove NAME... [--yes]` deletes a tool's docs from the primary folder.

## 0.1.0

* First release: central docs folder, `man NAME` lookup by file or folder name, sections, `-a -w -r -k -l`.
* Renderers: man(7), mdoc(7) subset, Markdown, HTML, text, `--help` captures; `.gz`, UTF-16, `.so` aliases.
* `fruity` (default), `monokai`, `native` themes; syntax-highlighted code blocks.
* `--add`, `--import`, `--init`, `--paths`; `--help` fallback for tools on `PATH`.
* Built-in pager, external pager support; truecolor / 256-colour output; Windows ANSI enabling.
