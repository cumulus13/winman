# Formats

| Extension | Format | Notes |
|---|---|---|
| `.1`–`.9`, `.1p`, `.3pm`, `.man`, `.roff`, `.nroff`, `.mdoc` (+ `.gz`) | man(7) / mdoc(7) | see below |
| `.md`, `.markdown`, `.mdown`, `.mkd` | Markdown | CommonMark + tables, strikethrough, task lists |
| `.html`, `.htm`, `.xhtml` | HTML | headings, lists, `pre`, links, simple tables; `script`/`style` skipped |
| `.txt`, `.text`, `.rst`, `.adoc`, `.asciidoc`, `.org`, `.pod`, no extension | text | underlined titles and ALL-CAPS lines become headings, URLs highlighted. Files that start like a man page are rendered as one |
| `.help` | `--help` capture | flags/arguments coloured |

Anything else (images, executables, …) is ignored. Files are decoded as UTF-8, UTF-8 with BOM, or UTF-16 (BOM).
Binary files are refused. Hidden files/folders, `.git`, `node_modules` and `target` are skipped. Depth limit: 8.

## man(7) support

Implemented: `.TH .SH .SS .PP/.P/.LP .HP .TP/.TQ .IP .RS/.RE .B .I .SM .SB .BR .BI .IB .IR .RB .RI .nf/.fi .EX/.EE
.br .sp .SY/.OP/.YS .UR/.UE .MT/.ME .ft .TS/.TE` (tables are shown as preformatted text),
`.de/.am/.ig` (skipped), `.ds`, `.if/.ie/.el` with the usual conditions (`n`, `t`, `\n(.g`, numeric and string comparisons,
`\{ \}` blocks), `.so` alias pages, and the escapes `\f \* \( \[ \- \e \& \| \^ \~ \0 \c \s \m \N \h \v …`,
special characters (`\(em \(bu \(co \[u2500] …`).
Ignored silently: layout requests (`.ll .in .ti .ad .nh .ne .ce .ps .vs …`).
Pod2man's `.Vb/.Ve/.Sp` helpers are understood.

## mdoc(7) support

Implemented: `.Dd .Dt .Os .Sh .Ss .Pp .Nm .Nd .Fl .Ar .Cm .Ic .Pa .Em .Sy .Va .Ev .Dv .Li .Ql .Op .Oo/.Oc .Xr .Ns
.Dq .Sq .Pq .Qq .Bq .Aq .Sx .Lk .Mt .Pf .Ta .Bl/.It/.El` (tag, hang, ohang, inset, bullet, dash, enum, item, column),
`.Bd/.Ed` (literal), `.Dl/.D1`. Not implemented: `.Fn/.Ft/.Fo` prototype layout, `.Rs` reference blocks, `.Ex/.Rv` boilerplate.

## Listing descriptions

`man -l` and `man -k` show a one-line description: the `NAME` section for man pages, the first paragraph for Markdown,
`<title>` for HTML, the first line for text.

## 👤 Author
        
[Hadi Cahyadi](mailto:cumulus13@gmail.com)
    

[![Buy Me a Coffee](https://www.buymeacoffee.com/assets/img/custom_images/orange_img.png)](https://www.buymeacoffee.com/cumulus13)

[![Donate via Ko-fi](https://ko-fi.com/img/githubbutton_sm.svg)](https://ko-fi.com/cumulus13)
 
[Support me on Patreon](https://www.patreon.com/cumulus13)