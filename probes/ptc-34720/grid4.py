from judge import *
P=dict(coder.P,HT=3,HUQ=4,HDQ=4,KRM=80)
def t(name,**kw):
    q=dict(P,**kw); print(name,'dc',dc(q),'oth',dc(q,D2),run(q),'negzero',coder.NEGZ[0],flush=True); coder.NEGZ[0]=0
t('rule')
for h in (1,2,4,5): t('HT %d'%h,HT=h)
for m in (70,75,79,81,84,87,88,1000): t('KRM %d'%m,KRM=m)
t('HKZ keep',HKZ=lambda k:k)
for m in ('full','rfx','half','none'): t('kr mode '+m,HKR=lambda k,v,kr,m=m: coder.kr_update(k,v,dict(P,KRMODE=m)))
t('kr any vk>=1 no change',HKR=lambda k,v,kr: max(0,k-1) if v==0 else k)
for u,d in ((6,4),(4,4),(5,4),(4,14)): t('low UQ/DQ %d %d'%(u,d),UQ=u,DQ=d)
