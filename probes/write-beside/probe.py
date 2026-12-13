#!/usr/bin/env python3
"""Headless probe: how mdi-convert's write-out (spec 0001 §4.1, plan mdi-64 D1-D3) behaves in a folder.

Run it once on a folder of a network share and once on a local folder (the control):

    python3 probe.py --bin <macos-arm64 mdi-convert> --dir <empty folder> --out <results.json>

The folder must exist and be empty; the probe never makes or removes it. Every file the probe makes
is made up (a G4 page of random runs, encoded here; no real file is read) and is written in a ledger;
at the end each one is removed by its exact name (never a glob, never a whole folder). A file in the
folder the probe did not make is left alone and reported. Nothing opens a window.

Part A measures the file-system calls the code relies on, from Python's `os` (the same calls std
makes on macOS: open(O_CREAT|O_EXCL), fstat, lstat, rename, link). Part B runs the release binary.
"""

import argparse
import bisect
import hashlib
import json
import os
import platform
import random
import re
import signal
import subprocess
import sys
import time

HERE = os.path.dirname(os.path.abspath(__file__))
REPO = os.path.dirname(os.path.dirname(HERE))
TABLES = os.path.join(REPO, "src", "raster", "g4_tables.rs")

# ------------------------------------------------------------------ the ledger


class Ledger:
    """Every name the probe made in the folder; removed one by one, by exact name, at the end."""

    def __init__(self, folder):
        self.folder = folder
        self.names = []

    def path(self, name):
        if "/" in name or name in ("", ".", ".."):
            raise ValueError("a plain name in the probe folder only")
        if name not in self.names:
            self.names.append(name)
        return os.path.join(self.folder, name)

    def remove(self, name):
        """Removes one name the probe made, if it is there. Returns True when it is gone."""
        if name not in self.names:
            raise ValueError("not a name the probe made: refused")
        p = os.path.join(self.folder, name)
        try:
            os.remove(p)
        except FileNotFoundError:
            pass
        except OSError as e:
            print(f"cannot remove {name}: {e}", file=sys.stderr)
            return False
        return True

    def clean(self):
        removed, failed = [], []
        for name in list(self.names):
            if os.path.lexists(os.path.join(self.folder, name)):
                (removed if self.remove(name) else failed).append(name)
        foreign = sorted(set(os.listdir(self.folder)) - set(self.names))
        return {"removed": removed, "failed": failed, "not_ours_left": foreign}


# ------------------------------------------------------------------ a made-up MDI (G4 pages)


def g4_tables():
    src = open(TABLES, encoding="utf-8").read()
    out = {}
    for name in ("WHITE_TERM", "BLACK_TERM", "WHITE_MAKEUP", "BLACK_MAKEUP", "EXT_MAKEUP"):
        m = re.search(name + r"\s*:\s*\[&str;\s*\d+\]\s*=\s*\[(.*?)\];", src, re.S)
        out[name] = re.findall(r'"([01]+)"', m.group(1))
    return out


def g4_encode(rows, width, t):
    """T.6 coding of rows given as sorted lists of changing positions (white first), as
    tests/enc/g4.rs does it for pixels. Returns the strip, EOFB included, MSB first."""
    bits = []

    def code(black, run):
        term, mk = (t["BLACK_TERM"], t["BLACK_MAKEUP"]) if black else (t["WHITE_TERM"], t["WHITE_MAKEUP"])
        if run < 64:
            return term[run]
        if run <= 1728:
            return mk[run // 64 - 1]
        return t["EXT_MAKEUP"][(run - 1792) // 64]

    def put_run(black, n):
        while n >= 2560 + 64:
            bits.append(code(black, 2560))
            n -= 2560
        if n >= 64:
            bits.append(code(black, n // 64 * 64))
            n %= 64
        bits.append(code(black, n))

    vcodes = {-3: "0000010", -2: "000010", -1: "010", 0: "1", 1: "011", 2: "000011", 3: "0000011"}
    ref = []
    for cur in rows:
        a0, col = -1, 0
        while a0 < width:
            i = bisect.bisect_right(cur, a0)
            a1 = cur[i] if i < len(cur) else width
            j = bisect.bisect_right(ref, a0)
            while j < len(ref) and j % 2 != col:
                j += 1
            b1 = ref[j] if j < len(ref) else width
            b2 = ref[j + 1] if j + 1 < len(ref) else width
            d = a1 - b1
            if b2 < a1:
                bits.append("0001")
                a0 = b2
            elif -3 <= d <= 3:
                bits.append(vcodes[d])
                a0, col = a1, 1 - col
            else:
                a2 = cur[i + 1] if i + 1 < len(cur) else width
                bits.append("001")
                put_run(col == 1, a1 - max(a0, 0))
                put_run(col == 0, a2 - a1)
                a0 = a2
        ref = cur
    bits.append("000000000001000000000001")
    s = "".join(bits)
    s += "0" * (-len(s) % 8)
    return int(s, 2).to_bytes(len(s) // 8, "big")


def made_up_mdi(pages, width, height, seed):
    """An MDI of `pages` G4 pages of random runs (rows in bands of 8), laid out as
    tests/common/mod.rs `build_tiff` lays it out."""
    rnd = random.Random(seed)
    t = g4_tables()
    out = bytearray(b"EP*\0\0\0\0\0")
    next_at, ifds = [], []
    for _ in range(pages):
        rows = []
        while len(rows) < height:
            x, band = 0, []
            while True:
                x += rnd.randint(1, 300)
                if x >= width:
                    break
                band.append(x)
            if len(band) % 2:
                band.pop()
            rows.extend([band] * min(8, height - len(rows)))
        strip = g4_encode(rows, width, t)
        strip_off = len(out)
        out += strip
        if len(out) % 2:
            out.append(0)
        rat = len(out)
        out += (300).to_bytes(4, "little") + (1).to_bytes(4, "little")
        entries = [
            (254, 4, 1, 0), (256, 4, 1, width), (257, 4, 1, height), (258, 3, 1, 1), (259, 3, 1, 4),
            (262, 3, 1, 0), (273, 4, 1, strip_off), (277, 3, 1, 1), (278, 4, 1, height),
            (279, 4, 1, len(strip)), (282, 5, 1, rat), (283, 5, 1, rat), (296, 3, 1, 2),
        ]
        ifds.append(len(out))
        out += len(entries).to_bytes(2, "little")
        for tag, ty, n, v in entries:
            out += tag.to_bytes(2, "little") + ty.to_bytes(2, "little") + n.to_bytes(4, "little")
            out += v.to_bytes(4, "little")
        next_at.append(len(out))
        out += b"\0\0\0\0"
    out[4:8] = ifds[0].to_bytes(4, "little")
    for i, at in enumerate(next_at[:-1]):
        out[at:at + 4] = ifds[i + 1].to_bytes(4, "little")
    return bytes(out)


# ------------------------------------------------------------------ part A: the calls themselves


def put(path, data, excl=True):
    flags = os.O_WRONLY | os.O_CREAT | (os.O_EXCL if excl else os.O_TRUNC)
    fd = os.open(path, flags, 0o644)
    os.write(fd, data)
    os.fsync(fd)
    return fd


def read(path):
    with open(path, "rb") as f:
        return f.read()


def ident(st):
    return {"dev": st.st_dev, "ino": st.st_ino, "mtime_ns": st.st_mtime_ns,
            "birth": repr(getattr(st, "st_birthtime", None)), "size": st.st_size}


def a_create_new_race(led, rounds):
    """Two processes open(O_CREAT|O_EXCL) one name at the same moment: how many win."""
    tally = {"one_winner": 0, "two_winners": 0, "no_winner": 0, "loser_errno": {}}
    for r in range(rounds):
        name = f"a1-race-{r}.claim"
        p = led.path(name)
        go_r, go_w = os.pipe()
        kids = []
        for _ in range(2):
            pid = os.fork()
            if pid == 0:
                os.close(go_w)
                os.read(go_r, 1)
                try:
                    fd = os.open(p, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o644)
                    os.close(fd)
                    os._exit(0)
                except OSError as e:
                    os._exit(100 + (e.errno % 100))
            kids.append(pid)
        os.close(go_r)
        os.write(go_w, b"gg")
        os.close(go_w)
        codes = [os.waitstatus_to_exitcode(os.waitpid(k, 0)[1]) for k in kids]
        wins = codes.count(0)
        tally[["no_winner", "one_winner", "two_winners"][wins]] += 1
        for c in codes:
            if c:
                k = str(c - 100)
                tally["loser_errno"][k] = tally["loser_errno"].get(k, 0) + 1
        led.remove(name)
    tally["rounds"] = rounds
    return tally


def a_identity(led, rounds):
    """A claim's and a written file's identity: from the handle, from the path, over seconds,
    and after close (D1's "ours": device, inode, birth time, modified time)."""
    res = {"claim": [], "written": []}
    for r in range(rounds):
        name = f"a2-claim-{r}.claim"
        p = led.path(name)
        fd = os.open(p, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o644)
        h = ident(os.fstat(fd))
        l0 = ident(os.lstat(p))
        time.sleep(1.0)
        l1 = ident(os.lstat(p))
        os.close(fd)
        l2 = ident(os.lstat(p))
        res["claim"].append({"handle": h, "path_0s": l0, "path_1s": l1, "path_closed": l2})
        led.remove(name)

        name = f"a2-written-{r}.tmp"
        p = led.path(name)
        fd = put(p, os.urandom(256 * 1024))
        h = ident(os.fstat(fd))
        t0 = time.monotonic()
        seq = []
        for wait in (0.0, 0.5, 1.0, 2.0, 3.0, 5.0):
            time.sleep(max(0.0, t0 + wait - time.monotonic()))
            seq.append({"at_s": wait, "path": ident(os.lstat(p)), "handle": ident(os.fstat(fd))})
        os.close(fd)
        closed = ident(os.lstat(p))
        res["written"].append({"handle_after_write": h, "over_time": seq, "path_closed": closed})
        led.remove(name)

    def same(a, b, keys):
        return all(a[k] == b[k] for k in keys)

    summ = {"rounds": rounds}
    c = res["claim"]
    summ["claim_ino_zero"] = sum(1 for x in c if x["handle"]["ino"] == 0)
    summ["claim_ino_path_eq_handle"] = sum(1 for x in c if x["path_0s"]["ino"] == x["handle"]["ino"])
    summ["claim_ino_stable_1s"] = sum(1 for x in c if x["path_1s"]["ino"] == x["path_0s"]["ino"])
    summ["claim_ino_stable_after_close"] = sum(1 for x in c if x["path_closed"]["ino"] == x["handle"]["ino"])
    summ["claim_dev_path_eq_handle"] = sum(1 for x in c if x["path_0s"]["dev"] == x["handle"]["dev"])
    summ["claim_mtime_birth_stable_after_close"] = sum(
        1 for x in c if same(x["path_closed"], x["handle"], ("mtime_ns", "birth")))
    w = res["written"]
    summ["written_mtime_moved_open"] = sum(
        1 for x in w if any(s["path"]["mtime_ns"] != x["handle_after_write"]["mtime_ns"] for s in x["over_time"]))
    summ["written_mtime_moved_at_s"] = sorted({
        s["at_s"] for x in w for s in x["over_time"]
        if s["path"]["mtime_ns"] != x["handle_after_write"]["mtime_ns"]})
    summ["written_birth_moved_open"] = sum(
        1 for x in w if any(s["path"]["birth"] != x["handle_after_write"]["birth"] for s in x["over_time"]))
    summ["written_ino_moved_open"] = sum(
        1 for x in w if any(s["path"]["ino"] != x["handle_after_write"]["ino"] for s in x["over_time"]))
    summ["written_mtime_moved_by_close"] = sum(
        1 for x in w if x["path_closed"]["mtime_ns"] != x["over_time"][-1]["path"]["mtime_ns"])
    summ["written_mtime_resolution_ns"] = sorted({x["handle_after_write"]["mtime_ns"] % 1_000_000_000 == 0
                                                  for x in w})
    res["summary"] = summ
    return res


def a_rename(led, rounds):
    """rename(2) over an existing name, in each state the code can meet."""
    cases = {}

    def one(case, dest_bytes, tmp_open, dest_open):
        tally = cases.setdefault(case, {"ok": 0, "errno": {}, "dest_is_tmp_bytes": 0, "tmp_name_gone": 0})
        for r in range(rounds):
            dn, tn = f"a3-{case}-{r}.pdf", f"a3-{case}-{r}.tmp"
            dp, tp = led.path(dn), led.path(tn)
            dfd = put(dp, dest_bytes)
            if not dest_open:
                os.close(dfd)
            body = os.urandom(64 * 1024)
            tfd = put(tp, body)
            if not tmp_open:
                os.close(tfd)
            try:
                os.rename(tp, dp)
                tally["ok"] += 1
            except OSError as e:
                k = f"{e.errno} {os.strerror(e.errno)}"
                tally["errno"][k] = tally["errno"].get(k, 0) + 1
            if tmp_open:
                os.close(tfd)
            if dest_open:
                os.close(dfd)
            if read(dp) == body:
                tally["dest_is_tmp_bytes"] += 1
            if not os.path.lexists(tp):
                tally["tmp_name_gone"] += 1
            led.remove(dn)
            led.remove(tn)
        tally["rounds"] = rounds

    # The code's own step: tmp handle open, our empty claim closed just before (R2).
    one("tmp_open_over_empty_closed_claim", b"", True, False)
    one("tmp_closed_over_empty_closed_claim", b"", False, False)
    one("tmp_open_over_empty_open_claim", b"", True, True)
    # What D1 rules out a plain rename for: it replaces a file that is not ours.
    one("tmp_closed_over_nonempty_closed_file", b"someone else's bytes, made up", False, False)
    return cases


def a_link_and_dirsync(led):
    res = {}
    src, dst = led.path("a4-link-src.tmp"), led.path("a4-link-dst.pdf")
    os.close(put(src, b"made up"))
    try:
        os.link(src, dst)
        res["link"] = "ok"
    except OSError as e:
        res["link"] = f"{e.errno} {os.strerror(e.errno)}"
    led.remove("a4-link-dst.pdf")
    led.remove("a4-link-src.tmp")
    try:
        fd = os.open(led.folder, os.O_RDONLY)
        try:
            os.fsync(fd)
            res["dir_fsync"] = "ok"
        except OSError as e:
            res["dir_fsync"] = f"{e.errno} {os.strerror(e.errno)}"
        os.close(fd)
    except OSError as e:
        res["dir_fsync"] = f"open: {e.errno} {os.strerror(e.errno)}"
    return res


def a_sync_calls(led):
    """The flushes a writer can ask for: fsync(2), and fcntl F_FULLFSYNC, which Rust's
    `File::sync_all` calls on macOS (std's unix `fs.rs`, `os_fsync` on Apple targets)."""
    import fcntl
    res = {}
    name = "a5-sync.tmp"
    fd = put(led.path(name), os.urandom(64 * 1024))
    for label, call in (("fsync", lambda: os.fsync(fd)),
                        ("F_FULLFSYNC", lambda: fcntl.fcntl(fd, fcntl.F_FULLFSYNC)),
                        ("F_BARRIERFSYNC", lambda: fcntl.fcntl(fd, getattr(fcntl, "F_BARRIERFSYNC", 85)))):
        try:
            call()
            res[label] = "ok"
        except OSError as e:
            res[label] = f"{e.errno} {os.strerror(e.errno)}"
    os.close(fd)
    led.remove(name)
    return res


# ------------------------------------------------------------------ part B: the release binary


def temp_names(folder, pid):
    pat = re.compile(r"\.mdi-convert-%d-\d+\.tmp\Z" % pid)
    return sorted(n for n in os.listdir(folder) if pat.match(n))


def is_pdf(b):
    return b.startswith(b"%PDF-") and b.rstrip().endswith(b"%%EOF")


def b_convert(led, binary, inp, rounds):
    res = {"rounds": rounds, "exit": {}, "pdf_whole": 0, "report_json": 0, "temps_left": 0,
           "stderr_samples": [], "seconds": []}
    for r in range(rounds):
        on, rn = f"b1-{r}.pdf", f"b1-{r}.json"
        op, rp = led.path(on), led.path(rn)
        args = [binary, inp, op] if r % 2 == 0 else [binary, "--report", rp, inp, op]
        t0 = time.monotonic()
        p = subprocess.Popen(args, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
        p.stderr_bytes = p.communicate()[1]
        res["seconds"].append(round(time.monotonic() - t0, 3))
        k = str(p.returncode)
        res["exit"][k] = res["exit"].get(k, 0) + 1
        if p.returncode != 0 and len(res["stderr_samples"]) < 5:
            res["stderr_samples"].append(redact(p.stderr_bytes, led.folder))
        if os.path.exists(op) and is_pdf(read(op)):
            res["pdf_whole"] += 1
        if r % 2 == 1 and os.path.exists(rp):
            try:
                json.loads(read(rp))
                res["report_json"] += 1
            except ValueError:
                pass
        left = temp_names(led.folder, p.pid)
        res["temps_left"] += len(left)
        for n in left:
            led.path(n)
            led.remove(n)
        led.remove(on)
        led.remove(rn)
    p = subprocess.run([binary, inp, led.path("b1-size.pdf")], capture_output=True)
    res["pdf_bytes"] = os.path.getsize(led.path("b1-size.pdf")) if p.returncode == 0 else None
    led.remove("b1-size.pdf")
    return res


def redact(stderr, folder):
    return stderr.decode("utf-8", "replace").replace(folder, "<dir>")[:400]


def b_exists(led, binary, inp, rounds):
    res = {"rounds": rounds, "exit": {}, "bytes_untouched": 0, "temps_left": 0}
    for r in range(rounds):
        on = f"b2-{r}.pdf"
        op = led.path(on)
        body = b"made-up bytes that are not ours to touch " + os.urandom(32)
        os.close(put(op, body))
        h0, m0 = hashlib.sha256(read(op)).hexdigest(), os.lstat(op).st_mtime_ns
        p = subprocess.Popen([binary, inp, op], stdout=subprocess.PIPE, stderr=subprocess.PIPE)
        _, err = p.communicate()
        k = str(p.returncode)
        res["exit"][k] = res["exit"].get(k, 0) + 1
        if hashlib.sha256(read(op)).hexdigest() == h0 and os.lstat(op).st_mtime_ns == m0:
            res["bytes_untouched"] += 1
        left = temp_names(led.folder, p.pid)
        res["temps_left"] += len(left)
        for n in left:
            led.path(n)
            led.remove(n)
        led.remove(on)
    return res


def b_race(led, binary, inp, rounds):
    """Two runs of the binary to one output, started together: they pass the early check together
    and meet at the claim."""
    res = {"rounds": rounds, "pairs": {}, "pdf_whole": 0, "temps_left": 0, "other_files_left": 0,
           "stderr_samples": []}
    for r in range(rounds):
        on = f"b3-{r}.pdf"
        op = led.path(on)
        before = set(os.listdir(led.folder))
        t0 = time.monotonic()
        ps = [subprocess.Popen([binary, inp, op], stdout=subprocess.DEVNULL, stderr=subprocess.PIPE)
              for _ in range(2)]
        ends = [None, None]
        while None in ends:
            for i, p in enumerate(ps):
                if ends[i] is None and p.poll() is not None:
                    ends[i] = time.monotonic() - t0
            time.sleep(0.001)
        outs = [p.communicate() for p in ps]
        codes = [p.returncode for p in ps]
        if sorted(codes) == [0, 4]:
            win, lose = ends[codes.index(0)], ends[codes.index(4)]
            # A loser that ran about as long as the winner converted and lost at the claim; one
            # that ended at once lost at the early check (the winner's claim already there).
            key = "loser_at_claim" if lose > 0.5 * win else "loser_at_early_check"
            res[key] = res.get(key, 0) + 1
        pair = ",".join(sorted(str(p.returncode) for p in ps))
        res["pairs"][pair] = res["pairs"].get(pair, 0) + 1
        for p, (_, err) in zip(ps, outs):
            if p.returncode not in (0, 4) and len(res["stderr_samples"]) < 5:
                res["stderr_samples"].append(redact(err, led.folder))
        if os.path.exists(op) and is_pdf(read(op)):
            res["pdf_whole"] += 1
        for p in ps:
            left = temp_names(led.folder, p.pid)
            res["temps_left"] += len(left)
            for n in left:
                led.path(n)
                led.remove(n)
        led.remove(on)
        extra = set(os.listdir(led.folder)) - before
        res["other_files_left"] += len(extra)
    return res


def b_kill(led, binary, inp, rounds, span):
    """SIGKILL at delays spread over one run's length: what is left at the output's name and in
    temporary files."""
    res = {"rounds": rounds, "span_s": span, "states": {}, "rows": []}
    for r in range(rounds):
        on = f"b4-{r}.pdf"
        op = led.path(on)
        # Spread over the last 40% of a run and a little past it: the write-out is at the end.
        delay = span * (0.6 + 0.5 * (r + 0.5) / rounds)
        p = subprocess.Popen([binary, inp, op], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        time.sleep(delay)
        p.send_signal(signal.SIGKILL)
        p.wait()
        killed = p.returncode == -signal.SIGKILL
        if not os.path.lexists(op):
            out = "none"
        else:
            b = read(op)
            out = "empty" if not b else ("whole" if is_pdf(b) else "PARTIAL")
        temps = temp_names(led.folder, p.pid)
        sizes = [os.path.getsize(os.path.join(led.folder, n)) for n in temps]
        state = f"{'killed' if killed else 'finished'}; out {out}; temps {len(temps)}"
        res["states"][state] = res["states"].get(state, 0) + 1
        res["rows"].append({"delay_s": round(delay, 3), "state": state, "temp_bytes": sizes})
        for n in temps:
            led.path(n)
            led.remove(n)
        led.remove(on)
    return res


# ------------------------------------------------------------------ main


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--bin", required=True)
    ap.add_argument("--dir", required=True)
    ap.add_argument("--out", required=True)
    ap.add_argument("--rounds", type=int, default=50)
    ap.add_argument("--pages", type=int, default=30)
    a = ap.parse_args()
    folder = os.path.abspath(a.dir)
    if os.listdir(folder):
        sys.exit("probe: the folder must be empty")
    led = Ledger(folder)
    results = {
        "date": time.strftime("%Y-%m-%d"),
        "macos": platform.mac_ver()[0],
        "python": platform.python_version(),
        "binary_version": subprocess.run([a.bin, "--version"], capture_output=True).stdout.decode().strip(),
    }
    n = a.rounds
    try:
        data = made_up_mdi(a.pages, 2480, 3508, seed=67)
        inp = led.path("made-up.mdi")
        os.close(put(inp, data))
        results["input_bytes"] = len(data)
        results["A1_create_new_race"] = a_create_new_race(led, n * 4)
        print("A1 done", file=sys.stderr)
        results["A2_identity"] = a_identity(led, max(3, n // 10))
        print("A2 done", file=sys.stderr)
        results["A3_rename"] = a_rename(led, max(5, n // 5))
        print("A3 done", file=sys.stderr)
        results["A4_link_dirsync"] = a_link_and_dirsync(led)
        results["A5_sync_calls"] = a_sync_calls(led)
        results["B1_convert"] = b_convert(led, a.bin, inp, max(4, n // 5))
        print("B1 done", file=sys.stderr)
        results["B2_exists"] = b_exists(led, a.bin, inp, max(4, n // 5))
        print("B2 done", file=sys.stderr)
        results["B3_race"] = b_race(led, a.bin, inp, n)
        print("B3 done", file=sys.stderr)
        secs = sorted(results["B1_convert"]["seconds"])
        span = secs[len(secs) // 2]
        results["B4_kill"] = b_kill(led, a.bin, inp, n, span)
        print("B4 done", file=sys.stderr)
    finally:
        results["cleanup"] = led.clean()
        with open(a.out, "w") as f:
            json.dump(results, f, indent=1)
    print(json.dumps(results["cleanup"]))


if __name__ == "__main__":
    main()
