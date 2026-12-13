import sys,os
sys.path.insert(0,os.path.dirname(__file__))
import rlgr
def ok(data,c):
    try: v,u=rlgr.rlgr1(data,c)
    except Exception: return False
    e=rlgr.rlgr1.lastnz; n=len(data)*8
    if e>n: return False
    rest=''.join('{:08b}'.format(x) for x in data)[e:]
    return '1' not in rest and n-e<16
