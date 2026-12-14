# Third-party notices

winman is MIT-licensed (see LICENSE). Rust dependencies are listed in `Cargo.lock`; their licenses are in their crates.

## Mermaid (embedded, feature `web`)

`src/web/assets/mermaid.min.js.gz` is the unmodified `dist/mermaid.min.js` of **mermaid 11.17.2** (https://mermaid.js.org),
gzip-compressed, served by `man --web` so diagrams render offline.

Mermaid is MIT-licensed — full text in `src/web/assets/MERMAID-LICENSE.txt`. The upstream bundle also contains third-party
libraries (for example d3, dagre, DOMPurify, Cytoscape, KaTeX, …) under their own permissive licenses; see the mermaid npm package
(`npm view mermaid`) for the complete list. If you do not want to redistribute it, build with `--no-default-features`.
