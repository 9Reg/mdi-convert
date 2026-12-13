"""Key colour x bilevel layer, and the yellow runs. usage: chars.py <rgb> <layer> <W>"""
import sys,collections
k=open(sys.argv[1],'rb').read(); b=open(sys.argv[2],'rb').read(); W=int(sys.argv[3]); H=len(b)//W
c=collections.Counter(zip(k[0::3],k[1::3],k[2::3],b))
for x,n in sorted(c.items()): print(x[:3],'layer',x[3],n)
