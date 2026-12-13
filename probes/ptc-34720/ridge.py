"""Step 12: which (offset c, DC step s) pairs render every flat-area level dcflat.py measured, with pixel =
floor(128.5 + c + d s) (c 0 = nearest rounding, c -0.5 = truncation) and s proportional to the header value at 48 (both
header values at once). Levels: 0x4cd36 d 22..33 (ten pages, dcflat2.log), 0xd567 d 189 -> 251, 195 -> 254, 196 -> 255;
also d 34 -> 255 on 0x4cd36. Prints the window of s on 0x4cd36 per c, and two named candidates.
usage: ridge.py   (plain python3, no input files)"""
F4 = {22: 210, 23: 214, 24: 218, 25: 221, 26: 225, 27: 229, 28: 233, 30: 240, 31: 244, 32: 248, 33: 251}
F5 = {189: 251, 195: 254}
h4, h5 = 314678 / 65536, 54631 / 65536
def window(c):
    lo, hi = 0.0, 9.0
    for D, h in ((F4, h4), (F5, h5)):
        for d, g in D.items(): lo = max(lo, (g - 128.5 - c) / (d * h)); hi = min(hi, (g - 127.5 - c) / (d * h))
    lo = max(lo, (254.5 - 128.5 - c) / (196 * h5), (254.5 - 128.5 - c) / (34 * h4))
    return lo * h4, hi * h4
if __name__ == '__main__':
    for i in range(-5, 6):
        c = i / 10; lo, hi = window(c)
        print('c %+.1f: s on 0x4cd36 %s' % (c, '[%.5f, %.5f)' % (lo, hi) if lo < hi else 'none'))
    for name, c, k in (('A nearest, header x 7/9', 0.0, 7 / 9), ('B truncation, header / 1.28', -0.5, 25 / 32)):
        lo, hi = window(c); s = h4 * k
        print('%s: s %.6f (0xd567 %.6f) inside %s' % (name, s, h5 * k, lo <= s < hi))
