"""BLCT: the decoded RESI layer against the key. usage: resi.py <page>.raw <RESI .im of that page (blct.py, one page at a time)>"""
import sys,struct
r=open(sys.argv[1],'rb').read(); W,H,l=struct.unpack('<III',r[:12]); k=int.from_bytes(r[12+l:],'big'); d=int.from_bytes(open(sys.argv[2],'rb').read(),'big')
c=lambda v:bin(v).count('1')
print('key black',c(k),'RESI black',c(d),'both',c(k&d),'RESI only',c(d&~k),'key only',c(k&~d),'control: RESI only, moved 1 column',c((d>>8)&~k),'1 row',c((d>>8*W)&~k))
