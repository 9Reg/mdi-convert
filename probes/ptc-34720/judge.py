import sys,pickle; sys.path.insert(0,'.')
import coder
from itertools import product
S=pickle.load(open('dconly.pkl','rb'))
D=[(x,c,n) for (h,tw,ci,c,x),n in S.items() if h==0xd567 and ci==0]
D2=[(x,c,n) for (h,tw,ci,c,x),n in S.items() if h!=0xd567 or ci]
def zt(x,e): return not any((x[i>>3]>>(7-(i&7)))&1 for i in range(e,len(x)*8))
def dc(q,D=D):
    g=0
    for x,c,n in D:
        try: coder.decode(x,c,q); e=coder.LASTP
        except ValueError: continue
        g+= 0<=len(x)*8-e<8 and zt(x,e)
    return g
def load(p): return [(c, d, m, bs[0]) for c, d, m, bs in pickle.load(open(p, 'rb')) if len(bs) == 1]
A = load('s1.pkl'); R = load('ref.pkl')
def big(d, m):
    try: v, _ = coder.decode(d, m, dict(coder.P))
    except ValueError: return True
    return max(map(abs, v[1:]), default=0) >= 12
GA = [(big(d, m), d, m, b) for c, d, m, b in A]
def ok(d, m, b, q):
    try: coder.decode(d[:b], 16 * m, q); e = coder.LASTP
    except (ValueError, IndexError, ZeroDivisionError, OverflowError): return False
    return 8 * (b - 1) < e <= 8 * b and zt(d[:b],e)
def run(q, ref=True):
    s = [0, 0, 0, 0]
    for g, d, m, b in GA: s[2 * g + 1] += 1; s[2 * g] += ok(d, m, b, q)
    r = sum(ok(d, m, b, q) for c, d, m, b in R) if ref else -1
    return 'small %d/%d large %d/%d ref %d/%d'%(s[0], s[1], s[2], s[3], r, len(R))
if __name__=='__main__':
    P=dict(coder.P); print('base dc',dc(P),len(D),'others',dc(P,D2),len(D2),run(P))
    res=[]
    for u,dq,krm in product(range(2,9),range(0,9),(80,)):
        q=dict(P,HT=3,HUQ=u,HDQ=dq,KRM=krm); res.append((dc(q),u,dq,krm))
    res.sort(reverse=True)
    for r in res[:8]:
        print(r, run(dict(P,HT=3,HUQ=r[1],HDQ=r[2],KRM=r[3])),flush=True)
