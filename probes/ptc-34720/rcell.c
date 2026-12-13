// Render track 2: one rounding operation changed at a time, stage-wise transform. rcell <class bits> <header>
#include "rcell.h"
static int HD=314678,CM=1; static int sel(const K*k){return ((CM>>k->cls)&1)&&k->hdr==HD&&abs(k->t)<4000;}
static int cnt(C*a,C*b){int s=0; for(int i=0;i<nk;i++)s+=eval2(&ks[i],a,b,0)!=ks[i].up;return s;}
int main(int ac,char**av){ if(ac>1)CM=atoi(av[1]); if(ac>2)HD=atoi(av[2]); loadk("out/csB.bin",sel); C z; memset(&z,0,sizeof z); 
 printf("cases %d exact %d\n",nk,cnt(&z,&z));
 C b=z; for(int e=0;e<6;e++){b=z;b.e[0]=e;printf("e%d: %d\n",e,cnt(&b,&z));}
 b=z;b.e[0]=3; printf("from e3, one op changed (mode 1 floor 2 ceil 3 near 4 trunc 5 near-down):\n");
 int*f2[]={&b.z[0],&b.z[1],&b.z[2],&b.z[3],&b.s[0],&b.s[1],&b.s[2],&b.s[3],&b.d[0],&b.d[1],&b.d[2],&b.d[3]}; const char*nm[]={"zh1","zh2","zv1","zv2","s00a","s00b","s0j","si0","dha","dhb","dva","dvb"};
 for(int lv=2;lv>=1;lv--) for(int i=0;i<12;i++){ C y=z; C x=b; int off=(int)(f2[i]-(int*)&b); printf("L%d %s:",lv,nm[i]); for(int m=1;m<6;m++){x=b;y=z; if(lv==2)((int*)&x)[off]=m; else ((int*)&y)[off]=m; printf(" %d",cnt(&x,&y));} printf("\n"); }
 C y=z; for(int l=0;l<6;l++){y=z;y.l1[0]=l;printf("l%d %d\n",l,cnt(&b,&y));}
}
