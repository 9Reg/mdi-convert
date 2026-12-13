"""BLCT (step 7): places every mark from POSI alone, draws the pages (RESI plus marks) and counts wrong pixels against the key, with controls. Numbers only.
usage: python3 -I -B blct_draw.py <file.mdi>   in the folder of pre2.pkl (blct_prep.py)"""
import sys,os,pickle,collections
sys.path.insert(0,os.path.dirname(os.path.abspath(__file__)))
from bpgr_dec import pages,posi,decode
def place(x0,y0,LB,V,wid,drop=None):
    """left x, bottom y of each mark. wid: the shapes' widths"""
    dx,dy,lx,ly=V; P=[]; Y=y0; l=-1
    for k,first in enumerate(LB):
        if first:
            l+=1
            if l: Y+=ly[l-1]
            x=(lx[l-1] if l else x0)+dx[k]
        else: x=x+wid[k-1]+dx[k]
        P.append((x,Y+dy[k]))
    return P
def draw(q,SH,P,W,H):
    im=bytearray(q['resi']); cov=0
    for (x,b),(w,h,g) in zip(P,SH):
        for r in range(h):
            y=b-h+1+r
            if not 0<=y<H: continue
            for c in range(w):
                if g[r][c] and 0<=x+c<W: im[y*W+x+c]=1
    return im
if __name__=='__main__':
    m=open(sys.argv[1],'rb').read(); O=pickle.load(open('pre2.pkl','rb'))
    for pg,(o,l) in enumerate(pages(m)):
        s=m[o+24:o+l]; x0,y0,LB,S=posi(s[s.find(b'POSI'):]); V=[decode(*t)[0] for t in S]; q=O[pg]; W,H=q['W'],q['H']; key=q['key']
        SH=[(q['shapes'] if t=='p' else O['dict'])[i] for t,i in q['seq']]; wid=[a[0] for a in SH]; st=[k for k in range(len(LB)) if LB[k]]
        print('page',pg,W,'x',H,'marks',len(SH),'lines',len(st),'line-start dx not 0:',sum(V[0][k]!=0 for k in st),'line-start dy not 0:',sum(V[1][k]!=0 for k in st))
        def cmpr(name,P,kk=key,full=False):
            im=draw(q,SH,P,W,H); d=int.from_bytes(im,'big')^int.from_bytes(kk,'big'); xr=d.to_bytes(len(im),'big')
            e=collections.Counter(); p=xr.find(1)
            while p>=0:
                y,x=divmod(p,W); e['black in key only, even x and y' if kk[p] and not(x&1 or y&1) else 'black in key only, other' if kk[p] else 'black in decode only']+=1; p=xr.find(1,p+1)
            out=sum(x<0 or b>=H or x+w>W or b-h+1<0 for (x,b),(w,h,_) in zip(P,SH))
            print('  ',name,dict(e),'marks past the page',out)
            return im
        if os.path.exists(f'place{pg}.txt'):                                            # blct_place.c's output
            U={k:tuple(map(int,l.split(':')[1].split(',')[:2])) for k,l in enumerate(open(f'place{pg}.txt')) if l.endswith('|1\n')}
            for nm,dy in (('settled',V[1]),('dy negated',[-a for a in V[1]])): Q=place(x0,y0,LB,[V[0],dy,V[2],V[3]],wid); print('   marks with one place in the key',len(U),'there',nm,sum(Q[k]==t for k,t in U.items()))
        P=place(x0,y0,LB,V,wid); im=cmpr('as settled',P); open(f'draw{pg}.im','wb').write(im)
        print('   decode black',sum(im),'key black',sum(key),'residue alone',sum(q['resi']))
        if pg==0 or '-c' in sys.argv:
            cmpr('control: residue only',[(-9999,-9999)]*len(P)); cmpr('control: marks one right',[(x+1,b) for x,b in P]); cmpr('control: marks one down',[(x,b+1) for x,b in P])
            cmpr('control: top at y instead of bottom',[(x,b+h-1) for (x,b),(w,h,_) in zip(P,SH)]); cmpr('control: dy negated',place(x0,y0,LB,[V[0],[-a for a in V[1]],V[2],V[3]],wid)); cmpr('control: no dy',place(x0,y0,LB,[V[0],[0]*len(LB),V[2],V[3]],wid))
            cmpr('control: width plus one',place(x0,y0,LB,V,[w+1 for w in wid]))
            z=list(V[3]); z[0]+=1; cmpr('control: one line step off by 1',place(x0,y0,LB,[V[0],V[1],V[2],z],wid))
