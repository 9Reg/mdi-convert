# write-beside: the write-out on an SMB share (plan mdi-64 slice 4)

Measures what spec 0001 §4.1 and the command-line plan's D1-D3 assume of the file
system where the PDF is written: `create_new` is exclusive, a claim's identity is stable, `rename(2)`
over our own claim works, and the temporary file can be flushed. It also measures what a SIGKILL leaves.
Settles R1 and R2 (below).

```
python3 probes/write-beside/probe.py --bin packaging/mdi-convert/macos-arm64/mdi-convert \
    --dir <an empty folder> --out <results.json> [--rounds 50] [--pages 30]
```

Headless. The folder must exist and be empty; the probe never makes or removes it. The input is made
up: 30 G4 pages of random runs (2480 × 3508 px at 300 dpi, 629 364 bytes; the PDF is 826 822 bytes),
coded by a Python port of `tests/enc/g4.rs` that reads `src/raster/g4_tables.rs`. Every name the probe
makes goes in a ledger and is removed by its exact name; a file it did not make is left and reported.

## The run (2026-12-10)

- macOS 27.0.1 (26A434), Apple silicon; Python 3.9.6.
- Binary: `scripts/build-release.sh` at df59357 (`mdi-convert 0.1.0`, rustc 1.98.1), `macos-arm64`.
- The share: the NAS share (smbfs), per `mount`: `//<user>@<host>/<share> on /Volumes/<share>
  (smbfs, nodev, nosuid, mounted by <user>)`. One new, empty folder on it, removed at the end.
- The control: a local APFS folder in the session's scratch area.
- Results as measured: [`results-smb.json`](results-smb.json), [`results-local.json`](results-local.json)
  (pids and timings; folder names replaced by `<dir>`). Both runs ended with nothing left in the
  folder (`cleanup.not_ours_left` and `failed` empty).

## Numbers

| Case | NAS share (smbfs) | Local APFS |
|---|---|---|
| A1 `open(O_CREAT\|O_EXCL)` by two processes at once, one name | 200 / 200 one winner; loser `EEXIST` (17) | 200 / 200 one winner; `EEXIST` |
| A2 claim: inode from the handle = from the path; after 1 s; after close | 5 / 5, 5 / 5, 5 / 5; inode never 0; device equal | the same |
| A2 claim: modified and birth time, handle vs path after close | equal 5 / 5 | equal 5 / 5 |
| A2 written file (256 KiB, fsync, handle open): modified time read at 0, 0.5, 1, 2, 3, 5 s | **never moved** (0 / 5), nor birth time or inode; unchanged by close | the same |
| A3 rename tmp (handle open) over our empty claim (closed): the code's step | 10 / 10 ok, destination holds the tmp's bytes | 10 / 10 |
| A3 the same, tmp closed; or the claim's handle still open | 10 / 10 ok each | 10 / 10 each |
| A3 rename over a non-empty file that is not ours | **10 / 10 replaced** (why D1 claims first) | 10 / 10 replaced |
| A4 `link(2)` | **`ENOTSUP` (45)** | ok |
| A4 `fsync` of the folder | ok | ok |
| A5 `fsync(2)` on a written file | ok | ok |
| A5 `fcntl(F_FULLFSYNC)` (Rust's `File::sync_all` on macOS) | **`ENOTSUP` (45)** | ok |
| A5 `fcntl(F_BARRIERFSYNC)` | `ENOTSUP` (45) | ok |
| B1 convert (half with `--report`) | **10 / 10 exit 5**: `cannot write <dir>/.mdi-convert-<pid>-0.tmp: Operation not supported (os error 45)`; no file left | 10 / 10 exit 0, whole PDF, report JSON; no tmp left |
| B1 seconds a run | 0.45-0.69 | 0.40-0.42 |
| B2 output exists (made-up bytes) | 10 / 10 exit 4, bytes and modified time untouched, no tmp | the same |
| B3 two runs to one output at once | **50 / 50 both exit 5** (as B1): the claim is never reached | 50 / 50 one 0 and one 4, the loser at the claim (ran the whole conversion); whole PDF; nothing else left |
| B4 SIGKILL at 60-110% of a run (50 delays) | 24 nothing; **14 a tmp left** (13 of 0 bytes, 1 whole, 826 822); 12 finished (exit 5); final name never written | 34 nothing; 1 tmp left (whole); 1 whole PDF (killed after the rename); 14 finished |

## What it says

1. **Every conversion to the share fails, exit 5** (B1, B3). `Held::write` (`src/output.rs`) ends with
   `File::sync_all`, which std on Apple targets implements as `fcntl(fd, F_FULLFSYNC)` (std
   `library/std/src/sys/fs/unix.rs`, `os_fsync` and `os_datasync`, `#[cfg(target_vendor = "apple")]`),
   and smbfs refuses `F_FULLFSYNC` with `ENOTSUP` (A5) while plain `fsync(2)` works. The failure path is
   sound: the temporary file is removed, nothing else is left. D1 says "a failure is exit 5"; it did not
   foresee that the flush is unsupported, not failed. `src/` is not changed here: the fix is a ruling
   (R8).
2. **`create_new` is exclusive on smbfs** (A1, 200 of 200), so the claim holds there.
3. **Inode numbers are stable and non-zero on smbfs** (A2), so the device-and-inode identity works there.
4. **R1 not reproduced:** with the handle open, the written file's modified time did not move in 5 s
   on this server (A2). Another server may still do so (Samba's delayed write time); not ruled out.
5. **R2 does not happen on smbfs:** renaming the temporary file while its handle is open, over the
   claim closed just before, works 10 of 10 (A3); so does renaming over a claim still open.
6. `link(2)` is `ENOTSUP` on smbfs (A4): D1's table is right to rule out the hard-link way.
7. **A kill leaves a temporary file that can be empty** (B4): on smbfs 13 of 14 left were 0 bytes (the
   client had not sent the bytes yet). RENEW's clean-up (plan Q2) must not take a `.tmp`'s size as a sign.
   The final name was never partial in any run; the claim-to-rename window was not hit on either side
   (on smbfs the run stops before the claim; locally it lasts well under a millisecond).

## After the fix (2026-12-10, R8)

The same probe, same machine and share, one new empty folder (removed at the end) and a new local
APFS control. Binary: `scripts/build-release.sh` at c9f8792 (`macos-arm64`), whose `Held::write` and
`sync_dir` (`src/output.rs`, `sync_to_disk`) call `sync_all` and, only on `ENOTSUP` (45), plain
`fsync(2)` through `rustix` (spec 0001 §9). Results:
[`results-smb-after-fix.json`](results-smb-after-fix.json),
[`results-local-after-fix.json`](results-local-after-fix.json). Both ended with nothing left
(`cleanup.failed` and `not_ours_left` empty).

| Case | NAS share, before | NAS share, after | Local APFS, after |
|---|---|---|---|
| A1-A5 | as above | unchanged (A4 `link` and A5 `F_FULLFSYNC`, `F_BARRIERFSYNC` still `ENOTSUP`; `fsync` ok) | unchanged |
| B1 convert | 10 / 10 exit 5 | **10 / 10 exit 0**, whole PDF (826 822 bytes), 5 / 5 report JSON, no tmp left | 10 / 10 exit 0, the same |
| B1 seconds a run | 0.45-0.69 | 0.57-1.00 | 0.42-0.45 |
| B2 output exists | 10 / 10 exit 4 | 10 / 10 exit 4, untouched, no tmp | the same |
| B3 two runs at once | 50 / 50 both exit 5 | **50 / 50 one 0 and one 4**, the loser at the claim; whole PDF; nothing else left | 50 / 50 the same |
| B4 SIGKILL (50 delays) | 24 nothing; 14 a tmp (13 empty); 12 finished (exit 5) | 1 nothing; 6 a whole tmp; **7 the empty claim at the final name with a whole tmp**; 3 a whole PDF; 33 finished (exit 0) | 35 nothing; 1 a whole PDF; 14 finished |

What it says: the fallback makes the share work as the local disk does (B1, B3). A kill on the share
now reaches the claim-to-rename window (7 of 50: the final name holds our empty claim, never a partial
file, as §4.1 says), so RENEW's clean-up meets an empty claim at the output's name after a kill, not
only a `.tmp`. Every tmp left was whole (826 822 bytes): with the flush done, the bytes reach the
server before the claim.

Names removed on the share (each by exact name; the NAS keeps deleted files in its recycle folder):
`made-up.mdi`; `a1-race-0.claim` to `-199`; `a2-claim-0.claim` to `-4`; `a2-written-0.tmp` to `-4`;
`a3-<case>-0.pdf` to `-9` for the four cases of `results-*.json` `A3_rename`; `a4-link-src.tmp`;
`a5-sync.tmp`; `b1-0.pdf` to `-9`, `b1-<r>.json` for the 5 report runs, `b1-size.pdf`; `b2-0.pdf` to
`-9`; `b3-0.pdf` to `-49`; `b4-<r>.pdf` for the 43 runs that left one; 13 `.mdi-convert-<pid>-0.tmp`
from B4 (pids not recorded).
