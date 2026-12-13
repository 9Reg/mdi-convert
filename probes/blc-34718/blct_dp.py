"""BLCT step 6: places every line of marks on key components (dynamic program, reads the line bits of POSI); exact except among identical marks. usage: blct_dp.py <page> <file.mdi> [-v]"""
import pickle,sys,struct
pg=int(sys.argv[1])
D=open(sys.argv[2],'rb').read()
o,l=((8,21986),(28464,99668),(146806,96213))[pg]; s=D[o+24:o+l]; p=s.find(b'POSI'); n=struct.unpack_from('<I',s,p+20)[0]
LB=[(s[p+24+i//8]>>(7-i%8))&1 for i in range(n)]
R=pickle.load(open(f'cand{pg}.pkl','rb'))
C=[[(d,x,y+h-1,w) for d,y,x in c if d<=c[0][0]+12] for t,i,w,h,c in R]
st=[k for k in range(n) if LB[k]]+[n]
done={}; used=set()
def solve(a,b,used):
    best=None; prev=[(d,[(x,bt,w)]) for d,x,bt,w in C[a] if (x,bt) not in used]
    prev=[(d+ (bt*0),q) for d,q in prev for bt in [0]]
    for k in range(a+1,b):
        cur=[]
        for d,x,bt,w in C[k]:
            if (x,bt) in used: continue
            bb=None
            for cst,q in prev:
                px,pb,pw=q[-1]; gap=x-px-pw
                if (x,bt)==(px,pb): continue
                c=cst+d+ (gap if gap>=0 else -8*gap)*1+2*abs(bt-pb)
                if bb is None or c<bb[0]: bb=(c,q)
            if bb: cur.append((bb[0],bb[1]+[(x,bt,w)]))
        prev=cur
        if not prev: return []
    return sorted(prev,key=lambda t:t[0])
todo=list(zip(st,st[1:])); POS=[None]*n
while todo:
    sol=[]
    for a,b in todo:
        r=solve(a,b,used)
        if not r: sol.append((-1,0,a,b,None)); continue
        # margin
        m=(r[1][0]-r[0][0]) if len(r)>1 else 10**6
        if b-a==1: m=m if len(C[a])==1 or len(r)==1 else 0
        sol.append((-m,r[0][0]/(b-a),a,b,r[0][1]))
    # longest, cheapest first; singles last
    sol.sort(key=lambda t:(t[4] is None, t[3]-t[2]==1 and t[0]>-10**6, t[1], -(t[3]-t[2])))
    _,c,a,b,q=sol[0]; todo.remove((a,b))
    if q is None: print('fail',a,b); continue
    for k,v in zip(range(a,b),q): POS[k]=v; used.add(v[:2])
print('unplaced',POS.count(None))
pickle.dump((POS,LB,R,st[:-1]),open(f'pos{pg}.pkl','wb'))
ps=POS
for a,b in zip(st,st[1:]):
    q=ps[a:b]
    if '-v' in sys.argv: print(a,b-a,q[0],[None if not(u and v) else v[0]-u[0]-u[2] for u,v in zip(q,q[1:])],[u and u[1] for u in q])
