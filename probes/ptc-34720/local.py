"""Local render of a 3x3 tile neighbourhood (OVERLAP_MODE 2) and its comparison with the key.
reg(dc3): dc3 (3, 3*n) int array of macroblock DC values for bands b-1, b, b+1 (plane order, bottom band
first), tiles t-1..t+1. Returns the centre tile's 16 x TW output pixels in image orientation.
Integer mode (xr.FLOAT False): DC*q rounded, out = ((P + rnd) >> 3) + 128.
Real mode (xr.FLOAT True): q = grey levels per DC step on a flat area, rnd = offset added before floor."""
import numpy as np
import os, xr
OV = int(os.environ.get('OV') or 2)
PREC = int(os.environ.get('PREC') or 0)   # integer mode: extra fraction bits carried through the transform
Qd, RND = 225.0, 0
G = None
def gain():
    global G
    if G is None:
        f = xr.FLOAT; xr.FLOAT = True
        a = np.zeros((3, 3, 16)); a[:, :, 0] = 1.0; G = float(xr.recon(a, ov=OV)[24, 24]); xr.FLOAT = f
    return G
def reg(dc3, q=None, rnd=None, full=False):
    q = Qd if q is None else q; rnd = RND if rnd is None else rnd
    a = np.zeros((dc3.shape[0], dc3.shape[1], 16), np.float64 if xr.FLOAT else np.int64)
    a[:, :, 0] = dc3 * (q / gain()) if xr.FLOAT else np.round(dc3 * q * (1 << PREC)).astype(np.int64)
    P = xr.recon(a, ov=OV)
    n = dc3.shape[1] // 3
    c = P if full else P[16:32, 16 * n:32 * n]
    o = np.floor(c + 128 + rnd).astype(np.int64) if xr.FLOAT else ((c + int(rnd)) >> (3 + PREC)) + 128
    return np.clip(o, 0, 255)[::-1]
def keytile(ref, H, TW, b, t):
    r0 = H - 16 * (b + 1)
    return ref[r0:r0 + 16, t * TW:(t + 1) * TW]
