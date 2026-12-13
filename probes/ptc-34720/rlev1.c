// Render track 2: exhaustive level-1 rounding on rsamp.py's l1.bin (level 2's samples given as integers)
#include "rcell.h"
typedef struct {I S[4],oy,ox,n,up,t;} Q; static Q*qs;static int nq;
int main(){ FILE*fp=fopen("out/l1.bin","rb"); qs=malloc(sizeof(Q)*20000); nq=fread(qs,sizeof(Q),20000,fp);
 int h[50]={0}; long nc=0; 
 for(int arr=0;arr<2;arr++)for(int zo=0;zo<=arr;zo++)for(int so=0;so<(arr?1:3);so+=2)for(int g=-2;g<=0;g++)for(int s0=0;s0<6;s0++)for(int s1=0;s1<(so==2?1:6);s1++)for(int s2=0;s2<(arr?1:6);s2++)for(int s3=0;s3<(arr?1:6);s3++)for(int dor=0;dor<(arr?1:2);dor++)for(int d1=0;d1<6;d1++)for(int d3=0;d3<6;d3++){
  C c; memset(&c,0,sizeof c); c.arr=arr;c.zo=zo;c.so=so;c.g=g;c.s[0]=s0;c.s[1]=s1;c.s[2]=s2;c.s[3]=s3;c.dor=dor;c.d[1]=d1;c.d[3]=d3; int b=0;
  for(int i=0;i<nq&&b<12;i++){ I M[8][8]; memset(M,0,sizeof M); M[0][0]=qs[i].S[0]<<F;M[0][4]=qs[i].S[1]<<F;M[4][0]=qs[i].S[2]<<F;M[4][4]=qs[i].S[3]<<F; I O[4][4]; cell(M,O,&c); I y=(O[qs[i].oy][qs[i].ox]>>2)+(((I)(64+128*32768))<<F); b+=(y>=qs[i].n<<(F+15))!=qs[i].up; }
  h[b]++; nc++; if(b<=4){ printf("%d arr%d zo%d so%d g%d s%d%d%d%d dor%d dh%d dv%d\n",b,arr,zo,so,g,s0,s1,s2,s3,dor,d1,d3); if(b==3){printf("W ");for(int i=0;i<nq;i++){ I M[8][8]; memset(M,0,sizeof M); M[0][0]=qs[i].S[0]<<F;M[0][4]=qs[i].S[1]<<F;M[4][0]=qs[i].S[2]<<F;M[4][4]=qs[i].S[3]<<F; I O[4][4]; cell(M,O,&c); I y=(O[qs[i].oy][qs[i].ox]>>2)+(((I)(64+128*32768))<<F); if((y>=qs[i].n<<(F+15))!=qs[i].up) printf("%d(up%d o%d%d t%d) ",i,(int)qs[i].up,(int)qs[i].oy,(int)qs[i].ox,(int)qs[i].t);} printf("\n");}} }
 fprintf(stderr,"n %d cands %ld hist:",nq,nc); for(int i=0;i<13;i++)fprintf(stderr," %d",h[i]); fprintf(stderr,"\n"); }
