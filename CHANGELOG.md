# Changelog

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
