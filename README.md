# winman

`man` for Windows — and everywhere else.

Windows has no `man`, and most CLI tools don't ship docs you can read from a terminal. **winman** gives you
one command, `man mytool`, that finds the docs for `mytool` in **one central folder** — whatever format they
are in — and shows them in colour (default theme: Pygments' **`fruity`**), with a pager.

```
man tmux            # man page (roff / mdoc, also .gz)
man ripgrep         # README.md rendered: headings, tables, highlighted code blocks
man gntp-hub api    # one file of a tool's docs folder (also: man gntp-hub/api)
man 5 crontab       # a specific section
man -k json         # search names + descriptions
man -K "dedup\w+"   # search inside the text of every doc
man cargo           # no docs? falls back to `cargo --help`, coloured
```

* Also a local website with search, dark/light theme and Mermaid diagrams: `man --web`.
* Single static binary, written in Rust. Windows (x64/ARM64), Linux, macOS.
* Formats: man pages (`man(7)` and most of `mdoc(7)`, `.gz` ok), Markdown, HTML, plain text, `--help` captures.
* Real syntax highlighting inside Markdown code blocks (Rust, Go, Python, Bash, TOML, JSON, YAML, batch, C/C++, …).
* No PowerShell, no external tools, no `groff`, no `less` required.

## Install

**Prebuilt (Windows):** download `man-<version>-x86_64-pc-windows-msvc.zip` (or `aarch64-…` for ARM) from the
[Releases](https://github.com/cumulus13/winman/releases) page, unzip, and put `man.exe` in a folder on your `PATH`:

```bat
copy man.exe %USERPROFILE%\.cargo\bin\
man --version
```

**From crates.io:** `cargo install winman` (installs the binary as `man`).

**From source:** `git clone https://github.com/cumulus13/winman && cd winman && cargo install --path .`

Use Windows Terminal (or any terminal with ANSI colour). Legacy consoles work too: winman enables ANSI mode itself.

## Quick start

```bat
man --init                                     :: create the docs folder, print its path
man --add C:\src\mytool\README.md --name mytool
man --add C:\src\mytool\docs --name mytool     :: whole folder (only doc files are copied)
man --add mytool.1                             :: man pages carry their own name
man --import cargo rustc                       :: save `cargo --help` etc. as docs
man mytool
```

## Web version: `man --web`

```bat
man --web                       :: serve all docs at http://127.0.0.1:7878 and open the browser
man --web mpd-lyrics usage      :: open straight at that doc (unknown words open the search page)
man --web --port 9000 --no-open :: pick the port / do not launch a browser
```

A local documentation site built from the same folders as the CLI, nothing to install or build:

* **Pretty, organised reading:** per-tool sidebar, "On this page" table of contents with scroll-spy, breadcrumbs,
  previous/next, reading time, last-updated date, heading anchors, *Source* and *Copy path* buttons, mobile layout, print styles.
* **Scoped search:** type `mpdpop:fade lines` to search only inside the tool *mpdpop* (a unique prefix works: `mpd:fade`;
  `mpdpop:` alone lists its documents). On a document page the **in: tool** button next to the search box does the same
  without typing. Full syntax below.
* **Search:** instant suggestions while typing (`/` or `Ctrl+K` focuses the box), a full-text results page with highlighted
  snippets (all words must match; names rank above descriptions above body text), and the matches highlighted inside the opened doc.
  The home page filters hundreds of tools as you type.
* **Dark / light theme:** follows the system by default; the ☀/☾/◐ button cycles light → dark → auto and is remembered.
  Code blocks, man pages and diagrams follow the theme (the dark palette is `fruity`).
* **Mermaid diagrams:** ```` ```mermaid ```` blocks in Markdown become real diagrams (flowchart, sequence, class, state, ER, Gantt, …),
  re-rendered when you switch theme, click to enlarge. Mermaid 11 is embedded in the binary, so it works offline.
* **Markdown:** CommonMark + tables, task lists, footnotes, strikethrough, GitHub alerts (`> [!NOTE]`), server-side syntax highlighting
  (100+ languages), copy buttons. Relative links between docs (`[Usage](USAGE.md)`, `docs/api.md#x`) and images
  (`![logo](assets/logo.svg)`) are resolved to the right page/file, even when docs were copied flat with `--add`.
* **Everything else:** man pages (roff/mdoc), HTML docs (sanitised), text and `--help` captures are rendered too, with a section TOC.
* **Live:** new/changed files appear within ~2 seconds, no restart.

### Search syntax (web)

| You type | Meaning |
|---|---|
| `fade lines` | all words must match; names rank above descriptions above body text |
| `mpdpop:fade lines` | only inside the tool `mpdpop` (unique prefix ok); `mpdpop:` alone lists its documents |
| `mpdpop/usage:keys` | only inside one document, or a sub-folder (`mpdpop/docs:keys`) |
| `"exact phrase"` | the words in that order |
| `!draft` | exclude documents containing the word (a leading `-` is *not* an operator, so `-pipe` and `--add` are found literally) |
| `fmt:md` | one format only: `md`, `man`, `html`, `text`, `help` (`fmt:man` alone lists all man pages) |
| `in:mpdpop` | explicit form of `mpdpop:`; combine freely: `in:mpdpop fmt:md "fade lines" !beta` |

While you type a single word, the dropdown also offers **Search only in <tool> →** (click or `Tab` to insert `tool:`).
The results page shows removable chips for the active scope/format and a *Search tips* box. If the part before `:` is not a tool
(a URL, `key: value`), the text is searched as plain words; an explicit `in:nosuch` or an ambiguous prefix explains itself.
The same queries work against the JSON endpoint `/api/search?q=…&in=TOOL&limit=N`.

Security: binds to `127.0.0.1` only (`--host 0.0.0.0` exposes your docs to the network and prints a warning); requests whose
`Host` is not loopback are rejected (DNS-rebinding protection); raw HTML inside Markdown/HTML docs goes through an allow-list sanitiser
(no scripts, iframes, event handlers or `javascript:` URLs); a strict Content-Security-Policy is sent; `/raw/` serves only image/PDF files
inside the docs folders (symlink/`..` escapes are refused); SVGs are served sandboxed.

Slimmer binary without the web server and Mermaid: `cargo install winman --no-default-features`.

## Opening one file of a tool

A tool can have many files (`gntp-hub/README.md`, `api.md`, `architecture.md`, …).

```
man gntp-hub              # the main doc (README); the other topics are listed at the bottom
man gntp-hub api          # one topic = a file name
man gntp-hub/api          # same (also gntp-hub\api)
man gntp-hub arch         # a unique prefix (or substring) is enough; ambiguous ones list the candidates
man gntp-hub conf api     # several topics in a row
man -l gntp-hub           # list all files of the tool with descriptions
man -a gntp-hub           # show every file, one after another
man -w gntp-hub api       # print the path
```

Unknown topic → the error lists the topics that exist. `man ls cat` (two different tools) still works: a second word that
is not a topic of the first tool is looked up as its own tool.

## Hundreds or thousands of docs

Every file gets a unique **label** (path below the docs folder, no extension; a `README`/`index` stands for its folder):
`mpd-lyrics`, `mpd-lyrics/USAGE`, `mpd-lyrics/docs/API`. The label is what `-l`, `-k` and the picker show, and
`man TOOL TOPIC` / `man TOOL/TOPIC` open it (a unique prefix is enough, `docs/api` works for nested files).

| Want | Command |
|---|---|
| browse and filter interactively | `man` (bare, in a terminal) or `man -i [words]` — type to filter, ↑↓, Enter opens. Words are ANDed over label + description (`mpd usage`); fuzzy subsequence as fallback |
| one line per tool (name, number of docs, description) | `man -l` |
| every file | `man -l -a` |
| the files of one tool | `man -l mpd-lyrics` |
| a tool by unique prefix | `man mpd` → `(mpd → mpd-lyrics)`; ambiguous prefixes list the candidates |
| inside the text of all docs | `man -K "regex"` (3 hits per doc with line numbers), then `man TOOL TOPIC -s "regex"` |
| tab completion for tools and topics | `source <(man --completions bash)` · zsh: `man --completions zsh > ~/.zfunc/_man` · fish: `man --completions fish > ~/.config/fish/completions/man.fish` |

One-line descriptions are cached (path + mtime + size) in `<user cache dir>/winman/desc.tsv` (`WINMAN_CACHE` overrides),
so listing stays instant. Measured on 5,000 Markdown files in 500 tool folders (release build, Linux):
`man -l` 0.03 s, `man -l -a` 0.10 s, `man tool topic` 0.05 s, `man -K word` (renders every doc) 0.75 s.

## Where do docs live? Is a folder structure required?

**No structure is required.** winman scans the docs folder recursively and matches your argument against:

| Layout | Matches `man mytool` because… |
|---|---|
| `mytool.1`, `mytool.1.gz`, `mytool.md`, `mytool.html`, `mytool.txt`, `mytool.help` | file name (stem) |
| `mytool/README.md`, `mytool/usage.md`, `mytool/anything.txt` | a parent folder is named `mytool` |
| `man1/mytool.1`, `man5/mytool.5` | file name; the section comes from the `manN` folder |
| `mytool.1.md` | file name; section `1` |

Recommended: one folder per tool for READMEs (`mytool/README.md`), flat files for man pages. `--add` does that for you.
If several docs match, the best one is shown (man page > Markdown > HTML > help capture > text) and the others
are listed at the bottom; `man -a mytool` shows all. Name matching is case-insensitive and ignores `.exe`.

Folders searched, in order:

1. the primary folder: `%LOCALAPPDATA%\winman\docs` (Windows), `~/.local/share/winman/docs` (Linux),
   `~/Library/Application Support/winman/docs` (macOS) — override with `WINMAN_HOME`; this is where `--add` writes;
2. every folder in `WINMAN_PATH` (`;`-separated on Windows, `:` elsewhere) — read-only extra sources, e.g. a
   folder of HTML docs shipped by another program.

`man --paths` prints them.

## Usage

```
man [OPTIONS] [SECTION] NAME...

  man NAME                 show the best doc for NAME
  man SECTION NAME         e.g. man 1 git
  man git commit           tries git-commit first, then git and commit
  man PATH/TO/FILE         render any file directly (md, html, roff, txt, .gz)
  command | man -t md -    render stdin (-t man|md|html|text|help)

  -a, --all                show every matching doc
  -w, --where              print matching file paths
  -r, --raw                print the file unrendered
  -k, --apropos KEYWORD    search names, folders and one-line descriptions
  -K, --grep REGEX         search the text of every doc (first 3 hits per doc, with line numbers)
  -s, --search REGEX       open the pager at the first match (highlighted)
  -l, --list [NAME]        one line per tool; with -a every file; with NAME the files of NAME
  -i, --pick [WORDS]       interactive picker (default for a bare `man` in a terminal)
      --names [TOOL]       tool names (or topics of TOOL), one per line — used by completion
      --completions SHELL  bash | zsh | fish
      --doctor             print diagnostics (terminal, colours, pager, folders) for bug reports
      --keep               leave the document on screen after quitting the pager (like `less -X`)

      --add PATH...        copy files/folders into the docs folder (use --name TOOL to file them under TOOL/)
      --web                serve the docs as a website (--port N, --host ADDR, --no-open)
      --import TOOL...     run `TOOL --help` and save it as TOOL.help
      --remove NAME...     delete a tool's docs from the primary folder (dry run; add -y/--yes to delete)
      --init               create the docs folder
      --paths              print searched folders
      --no-fallback        do not run `TOOL --help` when no doc exists

  -T, --theme NAME         fruity (default), monokai, native      (--themes lists them)
      --color WHEN         auto | always | never
  -W, --width COLS         output width (default: terminal width, max 100)
  -P, --pager CMD          external pager, e.g. "less -R"          --no-pager
```

Environment: `WINMAN_CACHE`, `WINMAN_KEEP`, `WINMAN_HOME`, `WINMAN_PATH`, `WINMAN_THEME`, `MAN_PAGER`/`PAGER`, `MANWIDTH`, `NO_COLOR`,
`WINMAN_COLORS` (`truecolor` | `256` | `none`).

Output that fits the screen, or goes to a pipe/file, is not paged. Otherwise `MAN_PAGER`/`PAGER` is used if set
(e.g. `less` from Git for Windows), else the built-in full-screen pager below. `MAN_PAGER=builtin` forces the built-in one
even when `PAGER` is set, `MAN_PAGER=none` (or `--no-pager`) prints everything. `-s REGEX` always uses the built-in pager.

If the screen stays blank or the document "vanishes" after quitting (the pager uses the terminal's alternate screen,
like `less`/`vim`): run `man --doctor`, try `man TOOL TOPIC --no-pager`, or use `--keep` / `MAN_PAGER=none`.

### The built-in pager (less / vim keys)

| Keys | Action |
|---|---|
| `j` `k` `↓` `↑` `Enter` | line down / up |
| `space` `f` `PgDn` · `b` `PgUp` | page down · page up |
| `d` · `u` | half page down · up |
| `g` `Home` · `G` `End` | top · bottom |
| `/regex` Enter · `?regex` Enter | search forward · backward (all matches highlighted, current one in orange) |
| `n` · `N` | next · previous match (wraps around, with a message) |
| `Esc` | clear highlight |
| `h` `F1` · `r` `Ctrl-L` · `q` `Ctrl-C` | help · redraw · quit |

Patterns are regular expressions, smart-case (case-insensitive unless the pattern contains an uppercase letter);
an invalid regex is searched literally. The status line shows position, `%`/`END` and `[current/total]` matches.
The screen re-wraps when the terminal is resized. Works with `NO_COLOR` (matches are shown in reverse video).

### The `--help` fallback

If no doc matches and `NAME` is an executable on your `PATH`, winman runs it with `--help` (then `-h`, and `/?` on
Windows; 5 s timeout, no stdin) and shows the output with coloured flags and arguments. Only a `PATH` match is ever executed.
`man --import NAME` stores that output as a doc so it works offline and shows up in `man -l` / `man -k`.
Disable with `--no-fallback`.

## Themes

`fruity` uses the exact Pygments `fruity` colours: keywords `#fb660a` bold, strings `#0086d2`, numbers `#0086f7` bold,
comments `#008800` italic, functions `#ff0086` bold, types `#cdcaa9` bold, preprocessor `#ff0007` bold, text `#ffffff`,
code background `#111111`. Headings, flags, links and bullets reuse that palette. `monokai` and `native` are also built in.
These are dark themes; on a light terminal use `--color never`.

## Supported formats and limits

See [docs/FORMATS.md](docs/FORMATS.md). In short: groff man macros and common mdoc are rendered; tables
(`tbl`), `eqn`/`pic` and exotic troff requests are not. Markdown: CommonMark + tables, strikethrough, task lists, front matter skipped; inline HTML is stripped to text.

## Troubleshooting

* Nothing is printed: `man --doctor` shows the terminal/pager/folder state; `man NAME --no-pager` bypasses the pager.
* A file is missing from `man -l NAME`: only `.md .html .txt .rst .adoc .org .pod .help .1-.9 .man .roff` (+ `.gz`) and
  extension-less files are indexed; hidden files/folders, `.git`, `node_modules`, `target` are skipped; depth limit 8.
* Wrong colours on a light terminal: the themes are dark; use `--color never`.

## Development

```
cargo test          # unit + end-to-end tests (real binary, temp docs folder)
cargo clippy --all-targets -- -D warnings
cargo fmt --check
```

Third-party notices (embedded Mermaid): [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md). Architecture notes: [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md). Contributing: [CONTRIBUTING.md](CONTRIBUTING.md).
Changes: [CHANGELOG.md](CHANGELOG.md). A man page for winman itself is in [docs/man.1](docs/man.1): `man docs/man.1`.

## License

MIT — see [LICENSE](LICENSE).

## 👤 Author
        
[Hadi Cahyadi](mailto:cumulus13@gmail.com)
    

[![Buy Me a Coffee](https://www.buymeacoffee.com/assets/img/custom_images/orange_img.png)](https://www.buymeacoffee.com/cumulus13)

[![Donate via Ko-fi](https://ko-fi.com/img/githubbutton_sm.svg)](https://ko-fi.com/cumulus13)
 
[Support me on Patreon](https://www.patreon.com/cumulus13)
