import numpy as np
def load(base,pg,key=True):
    d=dict(np.load('/s/out/%s-p%d-c3.npz'%(base,pg))); H,W,TW=int(d['H']),int(d['W']),int(d['TW'])
    nb,mw,_=d['A0'].shape; Hp,Wp=16*nb,16*mw; d.update(Hp=Hp,Wp=Wp,H=H,W=W,TW=TW,hdr=int(d['hdr']),name='%s p%d'%(base,pg))
    if key:
        rgb=np.load('/s/out/%s-p%d.npy'%(base,pg)); w=min(W,Wp); k=np.zeros((Hp,Wp,3),np.uint8); v=np.zeros((Hp,Wp),bool)
        k[Hp-H:,:w]=rgb[:,:w]; v[Hp-H:,:w]=1; d['key']=k[::-1]; d['valid']=v[::-1]
    return d
def plane(d, c, hs=1.):
    """Component c rendered at its own resolution in pixels (no 128): rctl.py's transform, real arithmetic."""
    import rctl
    e = dict(A=d['A%d' % c], HPP=d['P%d' % c], hdr=d['hdr']); return rctl.render(e, c=0) - 128
def raw(d, c):
    """Component c in units of 2^-15 pixel, real arithmetic (no 128)."""
    return plane(d, c) * 32768
def inner(d):
    """Judged pixels: in the image, 2 bands / 32 px away from the plane's bottom and left, 3 bands / 1 tile + the edge tile from its top and right."""
    m = d['valid'].copy(); m[:32] = m[-48:] = False; m[:, :32] = False; m[:, (d['OK'].shape[1] - 2) * d['TW']:] = False; return m
def upsample(s, f=lambda a, b: (3 * a + b) / 4):
    """2:1 horizontally: pixel 2k = f(s[k], s[k - 1]), 2k + 1 = f(s[k], s[k + 1]); edge sample repeated."""
    o = np.empty((s.shape[0], 2 * s.shape[1]), s.dtype); o[:, ::2] = f(s, np.concatenate([s[:, :1], s[:, :-1]], 1)); o[:, 1::2] = f(s, np.concatenate([s[:, 1:], s[:, -1:]], 1)); return o
def score(p, d, m, tag=''):
    e = np.abs(p.astype(np.int16) - d['key'])[m]; px = e.max(1); print('%-28s %-26s px %9d  exact %8.4f%%  within1 %8.4f%%  wrong px %d (R %d G %d B %d) max %d' % (d['name'], tag, len(px), 100 * (px == 0).mean(), 100 * (px <= 1).mean(), (px > 0).sum(), *(e > 0).sum(0), px.max()), flush=True)
