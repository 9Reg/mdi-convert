// pass-wise model: 4 passes (L2 p1, L2 p2, L1 p1, L1 p2); each op has mode and granularity
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <stdint.h>
#include <pthread.h>
typedef int64_t I;
#define F 22
typedef struct {signed char m,g;} O1;
enum {Z1,Z2,PX,S5,X1R,X2R,X3R,HA,HB,END,NOP};
typedef struct {O1 o[NOP];} Pa;
typedef struct {int hf[2]; Pa p[4];} P;   // hf[level 0 = L2, 1 = L1]: 1 = h pass first
static inline I rg(I x,O1 q){ if(!q.m) return x; int f=F+q.g; I o=(I)1<<f;
 switch(q.m){case 1:return x>>f<<f;case 2:return (x+o-1)>>f<<f;case 3:return (x+o/2)>>f<<f;case 4:return x/o*o;default:return (x+o/2-1)>>f<<f;} }
static inline void pass1(const I*q,int st,I*o,int so,const Pa*p){ // 8 in, 4 out; /2 at the end
 I c[8]; for(int b=0;b<2;b++){ I c0=q[4*b*st],c1=q[(4*b+1)*st],c2=q[(4*b+2)*st],c3=q[(4*b+3)*st]; c[4*b]=c0;c[4*b+2]=c2;c[4*b+1]=c1+rg(c3>>1,p->o[Z1]);c[4*b+3]=c3-rg(c1>>1,p->o[Z2]); }
 I L0=c[0]-c[1],R0=c[4]+c[5],l=c[2]-c[3],r=c[6]+c[7]; I x0=L0+R0,x1=R0-L0,x2=l+r,x3=r-l;
 x0=rg(x0,p->o[PX]); x0=rg(x0+(x0>>2),p->o[S5]); x1=rg(x1,p->o[X1R]);x2=rg(x2,p->o[X2R]);x3=rg(x3,p->o[X3R]);
 I A=x0+x2,B=x0-x2,C=x1+rg(x3>>1,p->o[HA]),D=rg(x1>>1,p->o[HB])-x3;
 o[0]=rg((A-C)>>1,p->o[END]);o[so]=rg((B-D)>>1,p->o[END]);o[2*so]=rg((B+D)>>1,p->o[END]);o[3*so]=rg((A+C)>>1,p->o[END]); }
static I cellv(I M[8][8],int hf,const Pa*p,int oy,int ox){ I T[8][4],o[4];
 if(hf){for(int y=0;y<8;y++)pass1(M[y],1,T[y],1,p); pass1(&T[0][ox],4,o,1,p+1); return o[oy];}
 for(int x=0;x<8;x++)pass1(&M[0][x],8,T[x],1,p); pass1(&T[0][oy],4,o,1,p+1); return o[ox]; }
typedef struct {int cls,bad,y,x,n,up,hdr,t,pg; int A[144],H[144];} K;
static K*ks; static int nk;
static int evalp(const K*k,const P*c,I*out){
 I q=(I)((double)k->hdr*.16+.5);
 int by0=(k->y/4)+((k->y%4)>=2?0:-1), bx0=(k->x/4)+((k->x%4)>=2?0:-1);
 int oy=(k->y%4>=2)?k->y%4-2:k->y%4+2, ox=(k->x%4>=2)?k->x%4-2:k->x%4+2;
 int qy=k->y/4-1,qx=k->x/4-1; I M[8][8];
 for(int r=0;r<2;r++)for(int s=0;s<2;s++){ int by=by0+r,bx=bx0+s; 
  for(int i=0;i<4;i++)for(int j=0;j<4;j++) M[4*r+i][4*s+j]=((I)k->H[(4*(by-qy)+i)*12+4*(bx-qx)+j]*k->hdr)<<F;
  int sy=by+4,sx=bx+4; int cy=(sy-2)/4,cx=(sx-2)/4; I N[8][8];
  for(int u=0;u<8;u++)for(int v=0;v<8;v++){ int py=4*cy+u,px=4*cx+v; N[u][v]=((I)k->A[((py/4)*3+px/4)*16+(py%4)*4+px%4]*q)<<F; }
  M[4*r][4*s]=cellv(N,c->hf[0],c->p,(sy-2)%4,(sx-2)%4); }
 I y=cellv(M,c->hf[1],c->p+2,oy,ox); y+=((I)(64+128*32768))<<F; if(out)*out=y-((I)k->n<<(F+15));
 return (y>>(F+15))>=k->n;
}
static void loadk(const char*f,int(*sel)(const K*)){ FILE*fp=fopen(f,"rb"); K b; nk=0; ks=malloc(sizeof(K)*30000); while(fread(&b,sizeof(K),1,fp)==1) if(sel(&b)) ks[nk++]=b; fclose(fp);}
