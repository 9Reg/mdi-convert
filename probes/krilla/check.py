# Compare pdftotext -bbox word boxes with the requested glyph positions. Usage: check.py expected.json bbox.html
import json, re, sys
exp = json.load(open(sys.argv[1]))
words = [(float(a), float(b), float(c), float(d), w) for a, b, c, d, w in
         re.findall(r'<word xMin="([\d.]+)" yMin="([\d.]+)" xMax="([\d.]+)" yMax="([\d.]+)">(.*?)</word>', open(sys.argv[2], encoding="utf8").read())]
import html
worst = 0.0
for run in exp:
    g = run["glyphs"]; text = "".join(c for c, _, _ in g)
    # words of this run: those whose yMax is near the baseline
    ws = [w for w in words if abs(w[3] - run["y"]) < run["size"] * 0.5 and w[0] >= 49]
    i = 0; ok = 0; n = 0
    for w in ws:
        s = html.unescape(w[4])
        j = text.find(s, i)
        if j < 0: continue
        first, last = g[j], g[j + len(s) - 1]
        dx0 = w[0] - first[1]
        dx1 = w[2] - (last[1] + last[2])
        worst = max(worst, abs(dx0))
        n += 1; ok += abs(dx0) <= 0.5
        print(f"run{run['run']} {s!r:12} xMin {w[0]:8.2f} want {first[1]:8.2f} d={dx0:+.2f}   xMax {w[2]:8.2f} want {last[1]+last[2]:8.2f} d={dx1:+.2f}")
        i = j + len(s)
print(f"worst |xMin error| = {worst:.3f} pt")
