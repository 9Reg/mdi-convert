# probes/vector-census

Counts, over every MDI file of the share, of what the vector decoder (spec 0001 section 3a) and the marks and
text-layer designs still need: EMF record types and their parameter values, the 34719 strip header, tags
37679 / 37680 / 37681 / 37686 on **every** page kind. Python 3 standard library only; run as `python3 -I -B`.

## Privacy rule (hard)

What a command prints goes to a cloud model. The census prints and stores **counts, sizes, offsets and
structure only**: no file or folder name, no page text, no font name, no XML text, no base64, no pixel. Result
files carry file *indexes* (line order of the list), never paths. OLE2 stream names are shown only when they match a
format-defined shape, else as their length. Do not `ls` or glob in `test-media/` or on the share; scripts
enumerate and print indices. Tracebacks in `mklist.py` are caught so no path is shown; set `CENSUS_DEBUG=1` only on
local sample files.

## Files

| File | What |
|---|---|
| `mklist.py` | NAS list + raster list -> `all.list` (448 Mac paths under `--root`) and `vector.list` (the 136 not in the raster list). Prints counts, fails unless 448 / 312 / 136. |
| `walk.py` | the older single-folder walker of a mounted share (resumable); not needed when `mklist.py` is used |
| `census.py` | `scan` (resumable, 1 worker, 60 s read watchdog) and `merge` |
| `container.py` | the IFD chain, layout of the file, tags 37679 / 37680 / 37681 / 37686, OLE2 |
| `emf.py` | the EMF walk: record counts, parameter values, state checks |
| `show.py` | print merged counts by key prefix |
| `limits.py SHAREDIR` | the largest of everything a vector page or tag 37681 asks for, per page and per file (spec 0001 §8's "Seen"); `render`'s charge by the rule of §8, at the page's own dpi: boxes through the real transforms cut to the page, a glyph as size × size, a mask each time one is built. Control: a box clip path taken as a mask, 2,932 times the page |
| `state.py SHAREDIR` | what drawing records use before any record set it; text by weight, style, height, mapping, pitch and family; EXTTEXTOUTW bounds against ΣDx and height under a scale; pens under a scale; pictures by rop, depth, masks, signs |
| `names.py SHAREDIR` | named text by the substitute rule of spec 0001 §3a; code points of named text; undefined letter bytes; report bytes a file; dash entries |
| `layer.py SHAREDIR` | raster words of control characters only, and of height or width field 0 |
| `samples.py` | copy files with an odd structure into `test-media/` as samples (reads originals only) |

## How to run

```
V=~/Dev/mdi-convert/.claude/worktrees/vector/probes/vector-census   # or the merged path
W=~/Dev/mdi-convert/test-media/vector-census-run                    # gitignored; counts only
python3 -I -B $V/mklist.py $W/lists                       # --root DIR if the files were copied (default /Volumes/SHARE)
python3 -I -B $V/census.py scan $W/run $W/lists/all.list  # one reader; rerun the same line to resume
python3 -I -B $V/census.py merge $W/run $W/census.json
python3 -I -B $V/show.py $W/census.json error container\|pages unsup strip34719 tagpresent pairing m86 emf\|rec
```

- `scan` writes `<work>/res/<index>.json` per file when the file is done; a rerun skips those. `--only A-B`
  runs an index range, `--fresh` redoes, `--workers N` (default 1) uses N threads: keep 1 on the share.
- The watchdog stops the run with exit 4 and `STOP: a read of file index N took over 60 s` when one open, seek or
  read hangs (a stalled mount). Remount and rerun the same command.
- A file that raises is recorded as `error|<ExceptionType>` and the run goes on.
- `all.list` (448) covers the raster files too, so marks and 37681 on raster pages are counted; only tag data
  is read for them (strips of raster pages are not touched). Use `vector.list` (136) for vector-only.
- Output of `show.py`: key, occurrences, pages, files. A key `kind <code>|<key>` repeats `<key>` for pages of
  tag 259 = `<code>` only.

## Key families

`container|`, `layout|`, `tag|`, `size|`, `strips|`, `sig|`: the file and IFD. `strip34719|`: strip header, zlib.
`emf|hdr|`, `emf|rec|<NAME>(<n>)`: header and record counts. `emf|<mode|color|font|pen|brush|clip|xform|text|bitmap|poly|...>|`:
parameter values. `unsup|`: record types outside the spec's 50. `refuse|`: what the decoder would refuse.
`t37679|`, `t37681|`: text and positions. `tag|37680`, `ole2|`, `layout|37680`: the property storage.
`m86|`, `m86ole2|`: marks (37686). `tagpresent|kind <code>: tag <t>`, `pairing|kind <code>: ...`: which tags go on which page kind.
`error|<type>`: files that failed.

## Spec lines this answers (branch `mdi-33/decode-spec`)

| Line | Pending question | Keys |
|---|---|---|
| 0001:66 | vector record types supported, each with the parameter values seen | `emf|rec|*`; values: `emf|mode|`, `color|`, `font|`, `pen|`, `brush|`, `clip|`, `xform|`, `mapmode|`, `ext|`, `org|`, `poly|`, `text|`, `bitmap|`, `stock|`, `palette|`, `rec123|`; beyond the 50: `unsup|` |
| 0001:109 | text of picture pages (37679 words, 37681 positions) | `kind 34720|t37679|*`, `kind 34720|t37681|*`, `kind 34718|`, `kind 4|`, `tagpresent|`, `pairing|`; 37681 body size per word: `t37681|body bytes ...` |
| MDI-FORMAT:86 | no EMF+ needed | `strip34719|inflated stream ... EMF+`, `emf|comment|*`, `emf|rec|COMMENT(70)` |
| :92, :203 | EMF record table over every vector page; records outside the 54 pages | `emf|rec|*` (occurrences, pages, files), `unsup|record type ...` |
| :131, :171 | layouts of 37679, 37680, 37681; strip header values | `t37679|*`, `t37681|*`, `tag|37680 *`, `ole2|*`, `layout|37680 *`, `strip34719|field1..7`, `strip34719|zlib *` |
| :180, :498 | marks in vector files | `tagpresent|kind 34719: tag 37686`, `pairing|kind 34719: ...`, `kind 34719|m86|*`, `m86|*` |
| STATE:31 | the same three | as above |

Not answered by counting: the **meaning** of 37681's body (words and rectangles). The census gives the head's
constant dwords, which fields match 37679's counts, and the body bytes per word; decoding needs a probe on a sample.

## Local results (61 sample MDI files, 2026-11-24)

280 pages, 0 errors. Pages by tag 259: 34720 169, 34719 56 (5 files), 34718 44, 4 11. 34719: strip header fields
as spec 2 on 56 of 56; zlib complete 56; the bytes `EMF+` in none. 42,070 EMF records of 52 types: the 50 of
MDI-FORMAT section 3 plus **38 CREATEPEN (3 records, 2 pages)** and **77 STRETCHBLT (4 records, 1 page)**, reported as unsupported. Tag
37686 on 33 pages of 8 files (31 of kind 34720, 2 of 34718, none vector): 617 ink strokes, 53 text notes, 1 picture;
each file's InkStream layout equals section 13. 37679 and 37681 always go together (245 of 245 pages that have either).
