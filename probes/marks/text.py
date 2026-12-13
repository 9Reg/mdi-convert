"""Text nodes of surveyed 37686 blobs: header fields, boxes, matrix, and the RTF's control words. Names, numbers and counts only, never text:
the only words printed are control words and font names that are in KNOWN. usage: text.py <blob>..."""
import sys,os,collections,re,base64,struct; sys.path.insert(0,os.path.dirname(os.path.abspath(__file__)))
from ink import *
KNOWN={b'Arial',b'Tahoma',b'Verdana',b'Times New Roman',b'Courier New',b'MS Sans Serif',b'Microsoft Sans Serif',b'MS Shell Dlg',b'Calibri',b'Segoe UI',b'Symbol'}
NUM={b'fs',b'f',b'cf',b'red',b'green',b'blue',b'fcharset',b'deff',b'viewkind',b'uc',b'ansicpg',b'rtf',b'deflang',b'lang',b'ulnone',b'b',b'i',b'li',b'ri',b'fi',b'sa',b'sb'}
TOK=re.compile(rb"\\([a-z]+)(-?\d+)? ?|\\'[0-9a-fA-F]{2}|\\(.)|([{}])|([^\\{}\r\n]+)",re.S)
def node(h):
    """<HostedNode> -> list of (box, hosted box, matrix or None, u32 fields, rtf, tail)"""
    B=[tuple(map(int,re.search(rb'<'+t+rb' X="(-?\d+)" Y="(-?\d+)" Width="(\d+)" Height="(\d+)"',h).groups())) for t in(b'BoundingRect',b'HostedBoundingRect')]
    m=re.search(rb'<ScalarTransform([^>]*)>',h); M=[float(dict((int(k),v) for k,v in re.findall(rb'Mat(\d)="([^"]*)"',m[1]))[k]) for k in range(1,10)] if m else None
    for t in re.findall(rb'<Text>base64:([^<]*)',h):
        d=base64.b64decode(t); n=struct.unpack_from('<I',d)[0]
        if n!=12 or len(d)<13: raise ValueError('text header %d'%n)
        e=d.find(b'\0',n); yield B[0],B[1],M,struct.unpack_from('<2I',d,4),d[n:e],d[e:]
if __name__=='__main__':
    c=collections.Counter(); words=collections.Counter(); nums=collections.Counter(); N=0
    for f in sys.argv[1:]:
        x=nodes(blob(open(f,'rb').read())[2]['InkStream'])[1]
        for h in re.findall(rb'<HostedNode>(.*?)</HostedNode>',x,re.S):
            for b,hb,M,(u,v),rtf,tail in node(h):
                N+=1; c['fields colour1, colour2',u,v]+=1; c['tail bytes',len(tail),sum(tail)]+=1
                c['matrix','none' if M is None else tuple(M[:2]+M[3:5]+M[6:]),'box = hosted + shift',M is None and b==hb or M is not None and (hb[0]+M[2],hb[1]+M[5],hb[2],hb[3])==b]+=1
                depth=mx=chars=fonts=0; esc=sym=0; grp=[]; tab=[False]; seen=collections.Counter(); seq=[]
                for m in TOK.finditer(rtf):
                    if m[4]==b'{': depth+=1; mx=max(mx,depth); tab.append(tab[-1])
                    elif m[4]: depth-=1; tab.pop()
                    elif m[1]:
                        seen[m[1]]+=1
                        if m[1] in(b'fonttbl',b'colortbl',b'stylesheet',b'generator'): tab[-1]=m[1]
                        if m[1] in NUM: nums[m[1].decode()+(m[2] or b'').decode()]+=1
                        if not tab[-1]: seq.append(m[1].decode())
                    elif m[3]: sym+=1; c['control symbol','*' if m[3]==b'*' else '~' if m[3]==b'~' else 'escaped brace or backslash' if m[3] in b'{}\\' else 'line end' if m[3] in b'\r\n' else 'other']+=1
                    elif m[0][:2]==b"\\'": esc+=1
                    elif m[5]:
                        if tab[-1]==b'fonttbl': c['font',next((k.decode() for k in KNOWN if m[5].strip(b' ;')==k),'not in KNOWN')]+=1
                        elif not tab[-1]: chars+=len(m[5])
                c['group depth ends at 0',depth==0,'deepest',mx]+=1; c['escaped bytes',esc]+=1; c['text characters',chars]+=1
                for k,v in seen.items(): words[k.decode()]+=v; c['nodes with',k.decode()]+=1
                c['body words in order',' '.join(seq)]+=1
    print('text nodes',N); print('control words',sorted(words.items())); print('numbers',sorted(nums.items()))
    for k,v in sorted(c.items(),key=str): print(v,k)
