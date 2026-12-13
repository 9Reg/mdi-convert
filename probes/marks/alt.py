"""The three table-2 candidates against two things the search did not use: the XML box (1/1000 inch) and the pressure peak."""
import sys,os; sys.path.insert(0,os.path.dirname(os.path.abspath(__file__)))
from ink import *; from isf import *; import packet
for T in ([0,1,1,1,2,4,8,14],[0,1,1,1,2,3,8,14],[0,1,1,1,2,4,7,14]):
    packet.BAB[2]=T; ex=[];ey=[];pk=[]
    for f in sys.argv[1:]:
        for r,b in strokes(nodes(blob(open(f,'rb').read())[2]['InkStream'])[1]):
            q=parse(b)
            for s in q['strokes']:
                try:
                    A,_=packet.points(s,1)
                except Bad: ex.append('bad'); continue
                m=q['tr'][0]; a=q['attrs'][0]; X=[(x*m[0]+m[4])/2.54 for x in A[0]]; Y=[(y*m[3]+m[5])/2.54 for y in A[1]]
                ex.append(round(max(abs(min(X)-a['width']/5.08-r[0]),abs(max(X)+a['width']/5.08-r[0]-r[2])),1)); ey.append(round(max(abs(min(Y)-a['height']/5.08-r[1]),abs(max(Y)+a['height']/5.08-r[1]-r[3])),1))
                if len(A)>2 and A[2] : pk.append(max(A[2]))
    print(T,'box x error',ex,'y error',ey,'pressure peak',pk)
