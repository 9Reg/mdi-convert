"""RLGR1 decoder as in MS-RDPRFX 3.1.8.1.7.3 (from memory). Hostile-safe: caps on output and bits."""
KPMAX=80; LSGR=3; UP_GR=4; DN_GR=6; UQ_GR=3; DQ_GR=3
class Bits:
    def __init__(s,b): s.b=b; s.n=len(b)*8; s.p=0
    def bit(s):
        if s.p>=s.n: s.p+=1; return 0   # past end reads 0, counted
        v=(s.b[s.p>>3]>>(7-(s.p&7)))&1; s.p+=1; return v
    def read(s,k):
        v=0
        for _ in range(k): v=(v<<1)|s.bit()
        return v
P=dict(LS=3,k0=1,kr0=1,KRDN=2,UP=4,DN=6,UQ=3,DQ=3,KRUPMIN=2)
def rlgr1(data,count,mode=1,maxun=64):
    LSGR=P['LS']; UP_GR=P['UP']; DN_GR=P['DN']; UQ_GR=P['UQ']; DQ_GR=P['DQ']
    lastnz=[0]; bs=Bits(data); out=[]; k=P['k0']; kp=k<<LSGR; kr=P['kr0']; krp=kr<<LSGR
    def gr():
        nonlocal kr,krp
        vk=0
        while bs.bit():
            vk+=1
            if vk>maxun: raise ValueError('unary overflow')
        mag=(vk<<kr)|bs.read(kr)
        if vk==0: krp=max(0,krp-P['KRDN'])
        elif vk>=P['KRUPMIN']: krp=min(KPMAX,krp+vk)
        kr=krp>>LSGR
        return mag
    while len(out)<count:
        if bs.p>bs.n+64: raise ValueError('overrun')
        if k:
            run=0
            while not bs.bit():
                run+=1<<k; kp=min(KPMAX,kp+UP_GR); k=kp>>LSGR
                if len(out)+run>=count: break
                if bs.p>bs.n: break
            else:
                run+=bs.read(k); out.extend([0]*run)
                if len(out)>=count: break
                sgn=bs.bit(); mag=gr()+1
                out.append(-mag if sgn else mag); lastnz[0]=bs.p
                kp=max(0,kp-DN_GR); k=kp>>LSGR
                continue
            out.extend([0]*run)
        else:
            mag=gr()
            if mode==1:
                if mag==0: out.append(0); kp=min(KPMAX,kp+UQ_GR); k=kp>>LSGR
                else:
                    out.append(-((mag+1)>>1) if mag&1 else mag>>1); lastnz[0]=bs.p; kp=max(0,kp-DQ_GR); k=kp>>LSGR
            else: raise NotImplementedError
    rlgr1.lastnz=lastnz[0]
    return out[:count], bs.p
