# `show.py JSON prefix...`: occurrences, pages, files, key
import json, sys
d = json.load(open(sys.argv[1]))
for k in sorted(d):
    if any(k.startswith(p) for p in sys.argv[2:]): print('%7d %5d %4d %s' % (*d[k], k))
