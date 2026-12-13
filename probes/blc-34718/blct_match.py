"""BLCT step 6: every mark's shape against the key components of its size. usage: python3 -I blct_match.py <page 0..2> (after blct_prep.py; writes cand<page>.pkl)"""
import pickle,sys
O=pickle.load(open('pre2.pkl','rb'))
pg=int(sys.argv[1]); q=O[pg]; W=q['W']; key=q['key']; resi=q['resi']
by={}
for y,x,h,w,n in q['box']:
    if n>8: by.setdefault((w,h),[]).append((y,x))
res=[]
for t,i in q['seq']:
    w,h,g=(q['shapes'] if t=='p' else O['dict'])[i]; c=[]
    for y,x in by.get((w,h),[]):
        dif=0
        for r in range(h):
            row=key[(y+r)*W+x:(y+r)*W+x+w]
            if row!=g[r]:
                dif+=sum(a!=b for a,b in zip(row,g[r]))
        c.append((dif,y,x))
    c.sort(); res.append((t,i,w,h,c))
import collections
print(pg,'unique',sum(len(c)==1 for *_,c in res),'best dif hist',collections.Counter(min(c[0][0],20) for *_,c in res))
pickle.dump(res,open(f'cand{pg}.pkl','wb'))
