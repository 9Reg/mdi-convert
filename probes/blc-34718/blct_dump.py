"""BLCT step 7: key, residue and every mark's shape as one file for blct_place.c. usage: python3 -I blct_dump.py <folder of pre2.pkl>, writes pg0..2.bin"""
import pickle,sys,struct
O=pickle.load(open(sys.argv[1]+'/pre2.pkl','rb'))
for p in (0,1,2):
    q=O[p]; o=struct.pack('<III',q['W'],q['H'],len(q['seq']))+q['key']+q['resi']
    for t,i in q['seq']:
        w,h,g=(q['shapes'] if t=='p' else O['dict'])[i]
        o+=struct.pack('<II',w,h)+b''.join(g)
    open(f'pg{p}.bin','wb').write(o)
