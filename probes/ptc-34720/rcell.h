// cell evaluator with rounding modes; values carry F fractional bits
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <stdint.h>
#include <pthread.h>
typedef int64_t I;
#define F 22
// modes: 0 exact, 1 floor, 2 ceil, 3 nearest(half up), 4 trunc, 5 nearest (half down)
static inline I rg(I x,int m,int f){ I o=(I)1<<f;
 switch(m){case 0:return x;case 1:return x>>f<<f;case 2:return (x+o-1)>>f<<f;case 3:return (x+o/2)>>f<<f;case 4:return x/o*o;default:return (x+o/2-1)>>f<<f;} }
#define rd(x,m) rg(x,m,f)
typedef struct {int arr, zo, z[4], so, s[4], dor, d[4], e[2], l1[3], g, p1, pg;} C;
// arr 0 stage-wise, 1 pass-wise; zo/so/dor order (0 h first, 1 v first; so 2 joint); z: h.H1 h.H2 v.H1 v.H2; s: X00first X00second X0j(h scale) Xi0(v scale)
// d: h.Ha h.Hb v.Ha v.Hb; e: level-2 end mode (0 none / total shift 2 mode), or per pass; l1: level-1 end
static inline void zr(I*p,int st,int a,int b,int f){ I c1=p[st],c3=p[3*st]; p[st]=c1+rd(c3>>1,a); p[3*st]=c3-rd(c1>>1,b);}
static inline void dct(I*p,int st,int a,int b,int f){ I x0=p[0],x1=p[st],x2=p[2*st],x3=p[3*st]; I A=x0+x2,B=x0-x2,c=x1+rd(x3>>1,a),d=rd(x1>>1,b)-x3;
 p[0]=A-c;p[st]=B-d;p[2*st]=B+d;p[3*st]=A+c;}
static inline void haar(const I*q,int st,I*o,int so){ // 8 in -> 4 out
 I L0=q[0]-q[st],R0=q[4*st]+q[5*st],l=q[2*st]-q[3*st],r=q[6*st]+q[7*st]; o[0]=L0+R0;o[so]=R0-L0;o[2*so]=l+r;o[3*so]=r-l;}
static inline I s54(I x,int m,int f){return rd(x+(x>>2),m);}
static void cell(I M[8][8],I O[4][4],const C*c){ const int f=F+c->g;
 if(c->arr==0){
  for(int k=0;k<2;k++){ int h=(c->zo==k); // k-th pass: h if zo==0&&k==0 or zo==1&&k==1
   if(h) for(int y=0;y<8;y++){zr(M[y],1,c->z[0],c->z[1],f);zr(M[y]+4,1,c->z[0],c->z[1],f);}
   else for(int x=0;x<8;x++){zr(&M[0][x],8,c->z[2],c->z[3],f);zr(&M[4][x],8,c->z[2],c->z[3],f);} }
  I T[8][4]; for(int y=0;y<8;y++) haar(M[y],1,T[y],1);
  for(int x=0;x<4;x++) haar(&T[0][x],4,&O[0][x],4);
  if(c->so==2) O[0][0]=rd(O[0][0]+(O[0][0]>>1)+(O[0][0]>>4),c->s[0]);
  else O[0][0]=s54(s54(O[0][0],c->s[0],f),c->s[1],f);
  for(int j=1;j<4;j++){O[j][0]=s54(O[j][0],c->s[2],f);O[0][j]=s54(O[0][j],c->s[3],f);}
  for(int k=0;k<2;k++){ int h=(c->dor==k);
   if(h) for(int y=0;y<4;y++) dct(O[y],1,c->d[0],c->d[1],f); else for(int x=0;x<4;x++) dct(&O[0][x],4,c->d[2],c->d[3],f);
   if(k==0&&c->p1) for(int y=0;y<4;y++)for(int x=0;x<4;x++) O[y][x]=rg(O[y][x],c->p1,f+c->pg);}
 } else {
  // pass-wise, first axis by zo
  I T[8][4]; int h=c->zo==0;
  for(int y=0;y<8;y++){ I*p; int st; if(h){p=M[y];st=1;}else{p=&M[0][y];st=8;}
   zr(p,st,c->z[0],c->z[1],f);zr(p+4*st,st,c->z[0],c->z[1],f); haar(p,st,T[y],1); T[y][0]=s54(T[y][0],c->s[0],f); dct(T[y],1,c->d[0],c->d[1],f);}
  for(int x=0;x<4;x++){ I o[4]; I*p=&T[0][x]; zr(p,4,c->z[2],c->z[3],f);zr(p+16,4,c->z[2],c->z[3],f); haar(p,4,o,1); o[0]=s54(o[0],c->s[1],f); dct(o,1,c->d[2],c->d[3],f);
   for(int y=0;y<4;y++) if(h) O[y][x]=o[y]; else O[x][y]=o[y]; }
 }
}
typedef struct {int cls,bad,y,x,n,up,hdr,t,pg; int A[144],H[144];} K;
static K*ks; static int nk;
static int eval2(const K*k,const C*c,const C*c1,I*out){
 I q=(I)((double)k->hdr*.16+.5);
 // level-1 cell: blocks by0,by0+1
 int by0=(k->y/4)+((k->y%4)>=2?0:-1), bx0=(k->x/4)+((k->x%4)>=2?0:-1); // relative to centre MB
 int oy=(k->y%4>=2)?k->y%4-2:k->y%4+2, ox=(k->x%4>=2)?k->x%4-2:k->x%4+2;
 int qy=k->y/4-1,qx=k->x/4-1; // H patch origin block
 I M[8][8];
 for(int r=0;r<2;r++)for(int s=0;s<2;s++){ int by=by0+r,bx=bx0+s; 
  for(int i=0;i<4;i++)for(int j=0;j<4;j++) M[4*r+i][4*s+j]=((I)k->H[(4*(by-qy)+i)*12+4*(bx-qx)+j]*k->hdr)<<F;
  // level-2 sample at sy=by+4 in 12 grid
  int sy=by+4,sx=bx+4; int cy=(sy-2)/4,cx=(sx-2)/4; I N[8][8],O[4][4];
  for(int u=0;u<8;u++)for(int v=0;v<8;v++){ int py=4*cy+u,px=4*cx+v; N[u][v]=((I)k->A[((py/4)*3+px/4)*16+(py%4)*4+px%4]*q)<<F; }
  cell(N,O,c); I S=O[(sy-2)%4][(sx-2)%4]; S=rg(S>>2,c->e[0],F+c->e[1]); M[4*r][4*s]=S; }
 I O[4][4]; cell(M,O,c1); I y=O[oy][ox];
 // l1[0]: end mode of >>2, then +64>>7 to 1/256
 y=rg(y>>2,c1->l1[0],F+c1->l1[1]); if(out)*out=y+((I)64<<F)+((I)(128*32768)<<F)-((I)k->n<<(F+15)); y+=((I)64)<<F; y+=((I)(128*32768))<<F; 
 return (y>>(F+15))>=k->n;
}
static int evalk(const K*k,const C*c){return eval2(k,c,c,0);}
static void loadk(const char*f,int(*sel)(const K*)){ FILE*fp=fopen(f,"rb"); K b; nk=0; ks=malloc(sizeof(K)*30000); while(fread(&b,sizeof(K),1,fp)==1) if(sel(&b)) ks[nk++]=b; fclose(fp);}
