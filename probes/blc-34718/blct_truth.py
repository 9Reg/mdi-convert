"""BLCT step 6: x and y line steps of the placed marks as a C header for a fit (99999 = unknown). usage: blct_truth.py, in the folder of pos0..2.pkl (blct_dp.py) > truth.h"""
import pickle
o=[]
for p in (0,1,2):
    pos,LB,R,st=pickle.load(open(f'pos{p}.pkl','rb'))
    X=[pos[k] for k in st]
    u=[len([a for a in R[k][4] if a[0]<=R[k][4][0][0]+12])==1 or (k+1<len(LB) and not LB[k+1]) for k in st]
    for c in (0,1):
        o.append([ (b[c]-a[c]) if a and b and ua and ub else 99999 for a,b,ua,ub in zip(X,X[1:],u,u[1:])])

print('static int TN[6]={%s};'%','.join(str(len(x)) for x in o))
for i,x in enumerate(o): print('static int T%d[]={%s};'%(i,','.join(map(str,x))))
print('static int*TT[6]={T0,T1,T2,T3,T4,T5};')
