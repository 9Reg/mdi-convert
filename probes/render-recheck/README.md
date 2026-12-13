# render re-check probes (mdi-68)

Not compiled here. Each one is a test file: copy it into `tests/` of a scratch copy of the tree to run it, release builds only.
- `recheck_probe.rs`, `recheck_png.rs`: area A. These include the U-shaped highlighter that walks an uncharged span.
- `probes_rb.rs`: area B: N1 to N5. It was `tests/probes_rb/mod.rs`; copy it back there and add `mod probes_rb;` to `tests/render_vector.rs`.
