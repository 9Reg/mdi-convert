# Print aggregated census counts. Usage: python3 -I show.py <census.json> <key-prefix> [<key-prefix> ...]
# Output columns: key, occurrences, pages, files. Keys hold classes and numbers only.
import json, sys
d = json.load(open(sys.argv[1]))
print('files in run:', d['n_files'])
for k, v in sorted(d['agg'].items()):
    if any(k.startswith(p) for p in sys.argv[2:]): print('%-100s %9d %8d %6d' % (k[:100], v[0], v[1], v[2]))
