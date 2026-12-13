"""Bilevel layer of one 34718 page through probes/blc-34718/blc.c -> W*H bytes, 1 black. usage: layer.py <blc> <mdi> <page> <out>"""
import sys,os,struct,subprocess; sys.path.insert(0,os.path.dirname(os.path.abspath(__file__)))
from cover import load
blc,mdi,n,out=sys.argv[1:5]; d,I,R=load(mdi); o,T,ints=I[int(n)]
W,H,so,sl=ints(256)[0],ints(257)[0],ints(273)[0],ints(279)[0]
open(out+'.in','wb').write(struct.pack('<III',W,H,sl)+d[so:so+sl]+bytes(W*H))
r=subprocess.run([blc,out+'.in','VERB=3'],env={'DUMP':out},capture_output=True,text=True); os.remove(out+'.in'); print(W,H,r.stdout[-200:])
