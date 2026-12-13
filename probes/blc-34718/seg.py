import struct,sys
name=sys.argv[1]; y0,x0,y1,x1=map(int,sys.argv[2:6]); want=int(sys.argv[6],2)
raw=open('out/%s.raw'%name,'rb').read(); W,H,l=struct.unpack('<III',raw[:12]); key=raw[12+l:]
def px(y,x): return 0 if y<0 or x<0 or x>=W else key[y*W+x]
seg=[]
for y in range(y0,y1+1):
    for x in range(W):
        if (y,x)<(y0,x0) or (y,x)>(y1,x1): continue
        c=0
        for t in(-1,0,1): c=c<<1|px(y-2,x+t)
        for t in (-2,-1,0,1,2): c=c<<1|px(y-1,x+t)
        for t in (-2,-1): c=c<<1|px(y,x+t)
        if c==want:
            if seg and seg[-1][0]==y and seg[-1][2]==x-1: seg[-1][2]=x
            else: seg.append([y,x,x])
for y,a,b in seg:
    print(y,a,b, 'v',''.join(str(px(y,x)) for x in range(a-4,a+4)),'n-1',''.join(str(px(y-1,x)) for x in range(a-6,a+5)),'n-2',''.join(str(px(y-2,x)) for x in range(a-6,a+5)))
