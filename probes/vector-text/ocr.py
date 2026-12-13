# ocr.py CACHE LIST : what 37679 holds on every vector page; alignment of its letters with the private-use codes under four rules.
from txt import *
from collections import Counter, defaultdict
import difflib
L = open(sys.argv[2]).read().split('\n'); D = {}
C = {}; R = defaultdict(list); pos = Counter()
def K(*a):
    s = C.setdefault(a, [0, set()]); s[0] += 1; s[1].add(fi)
rules = {'ascii c': lambda c: c & 255, 'mirror 0x120-c': lambda c: 32 if c & 255 == 32 else 0x120 - (c & 255), 'xor 0xde': lambda c: (c & 255) ^ 0xde, 'neg 0xff-c': lambda c: 255 - (c & 255)}
for fi, pi, t, h, z in load(sys.argv[1]):
    if fi not in D: D = {fi: open(L[fi], 'rb').read()}
    e = zlib.decompress(z); T = list(text(e))
    pg = [x for x in T if x[1] and x[0] == 84 and x[4] and x[4]['cs'] == 1 and all(map(pua, x[1]))]
    other = sum(len(x[1]) for x in T) - sum(len(x[1]) for x in pg); n = sum(len(x[1]) for x in pg)
    k = 'private-use only' if n and not other else 'private-use and plain' if n else 'plain text' if other else 'no text'
    if 37679 not in t: K('37679 absent', k); continue
    a, l = t[37679]; b = D[fi][a:a + l]; v, m = struct.unpack_from('<HI', b); body = b[6:]
    K('37679 head: version, length field - body', v, 'equal' if m == len(body) else m - len(body)); K('ends with NUL', body[-1:] == b'\0')
    s = body[:m].rstrip(b'\0')
    if not s: K('37679 empty', k); continue
    hi = any(x > 127 for x in s)
    try: u = s.decode('utf-8'); ok = True
    except UnicodeDecodeError: ok = False
    np = sum(pua(ord(c)) for c in u) if ok else -1; let = sum(c.isalnum() and c < '\x80' for c in s.decode('latin1'))
    K('kind', k, 'bytes', 'ascii' if not hi else 'utf-8 valid' if ok else 'not utf-8', 'pua in it', np > 0 if ok else None, 'has ascii letters', let > 0)
    if not ok:
        try: s.decode('cp1252'); K('not utf-8: cp1252 decodes')
        except UnicodeDecodeError: K('not utf-8, not cp1252')
    if ok and np > 0:
        w = [ord(c) for c in u if pua(ord(c)) and ord(c) & 255 != 32]; g = [c for x in pg for c in x[1] if c & 255 != 32]
        K('pua in 37679 against codes: same order', w == g, 'same multiset', Counter(w) == Counter(g), 'share tenths', int(10 * sum((Counter(w) & Counter(g)).values()) / max(1, max(len(w), len(g)))))
        K('non-pua chars of it', sorted({hex(ord(c)) for c in u if not pua(ord(c)) and ord(c) < 33}).__str__(), 'others', any(ord(c) > 32 and not pua(ord(c)) for c in u))
    elif ok and n > 50 and let > 50:
        tx = [c for c in u if c > ' ']
        for nm, rl in rules.items():
            g = [chr(rl(c)) for x in pg for c in x[1] if c & 255 != 32]
            inter = sum((Counter(g) & Counter(tx)).values()) / max(len(g), len(tx)); R[nm].append((inter, fi))
        g = [chr(rules['mirror 0x120-c'](c)) for x in pg for c in x[1] if c & 255 != 32]
        if len(g) < 6000:
            sm = difflib.SequenceMatcher(None, g, tx, autojunk=False); R['mirror, in order'].append((sum(q.size for q in sm.get_matching_blocks()) / max(len(g), len(tx)), fi))
for a in sorted(C, key=str): print(C[a][0], len(C[a][1]), '|', *a)
for k, v in R.items():
    q = sorted(x for x, _ in v); print(k, 'pages', len(q), 'files', len({f for _, f in v}), 'multiset/aligned share min, 10%, median, max', [round(q[i], 3) for i in (0, len(q) // 10, len(q) // 2, -1)])
