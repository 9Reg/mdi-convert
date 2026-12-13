"""T.832 (JPEG XR) 9.9 inverse transform for one plane, written from the Recommendation's pseudocode,
vectorised with numpy int64 (>> is arithmetic). Interior only: the image-edge 4-point filters are not
applied (score away from the plane's edges).
recon(dclp, hp=None, ov=2) -> int64 plane (4*MBH x 4*MBW of the quarter plane, then 16x).
  dclp: (MBH, MBW, 16) dequantised DC/LP per macroblock (index j: x = j%4, y = j//4 after ICT4x4).
  hp:   (MBH*16, MBW*16) plane holding HP coefficients at non-(0,0) positions of each 4x4 block, or None.
  ov:   0 none, 1 second level only (OVERLAP_MODE 1), 2 both levels (OVERLAP_MODE 2), 3 first level only
        (not in T.832; a test).
SIGNS (step 11, default True): the inputs at the 8 positions where exactly one of x, y is >= 2 (i 2, 3, 6, 7, 8, 9,
  12, 13) are negated before the transform, in the DC/LP array and in each HP block: 34720's coefficients there have the
  opposite sign to this basis (rendered against the key, NOTES steps 10-11). A fixed convention of the transform as
  written here, not a fitted constant; SIGNS = False gives T.832's basis as before step 11."""
import numpy as np
FLOAT = False   # True: the same lifting steps in real arithmetic (rounding offsets dropped, x / 2^k)
SIGNS = True    # step 11: negate inputs at NEG (exactly one of x, y >= 2)
NEG = (2, 3, 6, 7, 8, 9, 12, 13)
def R(x, a, k):
    return x / (1 << k) if FLOAT else (x + a) >> k
def T2x2h(c, a, b, d, e, r):
    c0, c1, c2, c3 = c[a], c[b], c[d], c[e]
    c0 = c0 + c3; c1 = c1 - c2
    t1 = R(c0 - c1, r, 1); t2 = c2
    c2 = t1 - c3; c3 = t1 - t2
    c0 = c0 - c3; c1 = c1 + c2
    c[a], c[b], c[d], c[e] = c0, c1, c2, c3
def InvTodd(c, a, b, d, e):
    c0, c1, c2, c3 = c[a], c[b], c[d], c[e]
    c1 = c1 + c3; c0 = c0 - c2
    c3 = c3 - R(c1, 0, 1); c2 = c2 + R(c0, 1, 1)
    c0 = c0 - R(3 * c1, 4, 3); c1 = c1 + R(3 * c0, 4, 3)
    c2 = c2 - R(3 * c3, 4, 3); c3 = c3 + R(3 * c2, 4, 3)
    c2 = c2 - R(c1, 1, 1); c3 = R(c0, 1, 1) - c3
    c1 = c1 + c2; c0 = c0 - c3
    c[a], c[b], c[d], c[e] = c0, c1, c2, c3
def InvToddodd(c, a, b, d, e):
    c0, c1, c2, c3 = c[a], c[b], c[d], c[e]
    c3 = c3 + c0; c2 = c2 - c1
    t1 = R(c3, 0, 1); t2 = R(c2, 0, 1)
    c0 = c0 - t1; c1 = c1 + t2
    c0 = c0 - R(c1 * 3, 3, 3); c1 = c1 + R(c0 * 3, 3, 2); c0 = c0 - R(c1 * 3, 4, 3)
    c1 = c1 - t2; c0 = c0 + t1; c2 = c2 + c1; c3 = c3 - c0
    c1 = -c1; c2 = -c2
    c[a], c[b], c[d], c[e] = c0, c1, c2, c3
INVPERM = [0, 8, 4, 13, 2, 15, 3, 14, 1, 12, 5, 9, 7, 11, 6, 10]
def ICT4x4(c):
    """c: list of 16 arrays, modified in place."""
    t = [None] * 16
    for i in range(16): t[INVPERM[i]] = c[i]
    c[:] = t
    T2x2h(c, 0, 1, 4, 5, 1); InvTodd(c, 2, 3, 6, 7); InvTodd(c, 8, 12, 9, 13); InvToddodd(c, 10, 11, 14, 15)
    T2x2h(c, 0, 3, 12, 15, 0); T2x2h(c, 5, 6, 9, 10, 0); T2x2h(c, 1, 2, 13, 14, 0); T2x2h(c, 4, 7, 8, 11, 0)
def InvRotate(c, a, b):
    c[a] = c[a] - R(c[b], 1, 1); c[b] = c[b] + R(c[a], 1, 1)
def InvScale(c, a, b):
    c[a] = c[a] + c[b]; c[b] = R(c[a], 0, 1) - c[b]
    c[a] = c[a] + R(c[b] * 3, 0, 3); c[b] = c[b] + R(c[a] * 3, 0, 4)
    c[b] = c[b] + R(c[a], 0, 7); c[b] = c[b] - R(c[a], 0, 10)
def T2x2hPOST(c, a, b, d, e):
    c0, c1, c2, c3 = c[a], c[b], c[d], c[e]
    c1 = c1 - c2; c0 = c0 + R(c3 * 3, 4, 3); c3 = c3 - R(c1, 0, 1)
    c2 = R(c0 - c1, 0, 1) - c2
    c2, c3 = c3, c2
    c0 = c0 - c3; c1 = c1 + c2
    c[a], c[b], c[d], c[e] = c0, c1, c2, c3
def InvToddoddPOST(c, a, b, d, e):
    c0, c1, c2, c3 = c[a], c[b], c[d], c[e]
    c3 = c3 + c0; c2 = c2 - c1
    t1 = R(c3, 0, 1); t2 = R(c2, 0, 1)
    c0 = c0 - t1; c1 = c1 + t2
    c0 = c0 - R(c1 * 3, 6, 3); c1 = c1 + R(c0 * 3, 2, 2); c0 = c0 - R(c1 * 3, 4, 3)
    c1 = c1 - t2; c0 = c0 + t1; c2 = c2 + c1; c3 = c3 - c0
    c[a], c[b], c[d], c[e] = c0, c1, c2, c3
def OPF4x4(c):
    for q in ((0, 3, 12, 15), (1, 2, 13, 14), (4, 7, 8, 11), (5, 6, 9, 10)): T2x2h(c, *q, 0)
    for a, b in ((13, 12), (9, 8), (7, 3), (6, 2)): InvRotate(c, a, b)
    InvToddoddPOST(c, 10, 11, 14, 15)
    for a, b in ((0, 15), (1, 14), (4, 11), (5, 10)): InvScale(c, a, b)
    for q in ((0, 3, 12, 15), (1, 2, 13, 14), (4, 7, 8, 11), (5, 6, 9, 10)): T2x2hPOST(c, *q)
def OPF4(c):
    """4-point filter on list c[0..3] (edges)."""
    c[0] = c[0] + c[3]; c[1] = c[1] + c[2]
    c[3] = c[3] - R(c[0], 1, 1); c[2] = c[2] - R(c[1], 1, 1)
    InvScale(c, 0, 3); InvScale(c, 1, 2)
    c[0] = c[0] + R(c[3] * 3, 4, 3); c[1] = c[1] + R(c[2] * 3, 4, 3)
    c[3] = c[3] - R(c[0], 0, 1); c[2] = c[2] - R(c[1], 0, 1)
    c[0] = c[0] + c[3]; c[1] = c[1] + c[2]
    c[3] = -c[3]; c[2] = -c[2]
    InvRotate(c, 2, 3)
    c[3] = c[3] + R(c[0], 1, 1); c[2] = c[2] + R(c[1], 1, 1)
    c[0] = c[0] - c[3]; c[1] = c[1] - c[2]
def blocks(P, oy, ox, ny, nx):
    """16 strided views (row-major: k = 4*row + col) of the 4x4 windows starting at (oy, ox), ny x nx of them."""
    return [P[oy + r:oy + r + 4 * ny:4, ox + q:ox + q + 4 * nx:4] for r in range(4) for q in range(4)]
def apply16(P, oy, ox, ny, nx, fn):
    if ny <= 0 or nx <= 0: return
    v = blocks(P, oy, ox, ny, nx); c = [x.copy() for x in v]; fn(c)
    for x, y in zip(v, c): x[...] = y
def overlap(P):
    """Interior 4x4 overlap filter at every 4-block corner (windows at offset 2)."""
    h, w = P.shape
    apply16(P, 2, 2, (h - 4) // 4, (w - 4) // 4, OPF4x4)
def recon(dclp, hp=None, ov=2):
    MBH, MBW, _ = dclp.shape
    dt = np.float64 if FLOAT else np.int64
    c = [dclp[:, :, j].astype(dt).copy() for j in range(16)]
    if SIGNS:
        for j in NEG: c[j] = -c[j]
    ICT4x4(c)
    D = np.zeros((4 * MBH, 4 * MBW), dt)
    for j in range(16): D[j // 4::4, j % 4::4] = c[j]
    if ov in (2, 3): overlap(D)
    P = np.zeros((16 * MBH, 16 * MBW), dt) if hp is None else hp.astype(dt).copy()
    if SIGNS and hp is not None:
        for j in NEG: P[j // 4::4, j % 4::4] *= -1
    P[0::4, 0::4] = D
    apply16(P, 0, 0, 4 * MBH, 4 * MBW, ICT4x4)
    if ov in (1, 2): overlap(P)
    return P
if __name__ == '__main__':
    for D in (1, 16, 100, 1000):
        a = np.zeros((3, 3, 16), np.int64); a[:, :, 0] = D
        p = recon(a, ov=0); print('DC', D, 'flat ->', np.unique(p))
