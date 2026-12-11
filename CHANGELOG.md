# Changelog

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
