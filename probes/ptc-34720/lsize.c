/* sizes only: per file, the stored (PNG-filtered, zlib 6) size of every 34720 page. args: list index */
#include "ptcfull.h"
#include <zlib.h>
int main(int ac,char**av){
 FILE*f=fopen(av[1],"r");char path[4096];int ix=atoi(av[2]),k=0;while(fgets(path,4096,f)){if(k++==ix)break;}path[strcspn(path,"\n")]=0;
 size_t n;u8*b=slurp(path,&n);if(!b){printf("%d ERR\n",ix);return 1;}
 long np=0,px=0,sb=0,st=0,mx=0,bad=0;double mr=0;Ifd d;
 for(int pg=0;ifd(b,n,pg,&d);pg++){ if(tag(&d,259,0,0)!=34720)continue; long sl=tag(&d,279,0,0);
  Page q; if(!decode(path,pg,&q)){bad++;continue;} int cs=tag(&d,277,0,0);int W=q.W,H=q.H,wp[3],hp;int32_t*V[3]={0};
  for(int c=0;c<3;c++){I*p=plane(&q,c,&hp,&wp[c]);V[c]=malloc(4l*hp*wp[c]);for(long i=0;i<(long)hp*wp[c];i++)V[c][i]=(p[i]+1024)>>11;free(p);}
  size_t rb=(size_t)W*cs;u8*cur=malloc(rb),*prev=calloc(rb,1),*best=malloc(rb+1),*t=malloc(rb+1);
  z_stream z={0};deflateInit(&z,6);static u8 out[1<<20];long tot=0;int last=W/2-1;
  for(int y=0;y<H;y++){long r=H-1-y;
   for(int x=0;x<W;x++){int j=x/2,i=x&1?j+1:j-1;if(i<0)i=0;if(i>last)i=last;if(j>last)j=last;
    const int32_t*v1=V[1]+r*wp[1],*v2=V[2]+r*wp[2];int o=0,g=0;if(cs==3){o=(3*v1[j]+v1[i]+2)>>2;g=(3*v2[j]+v2[i]+2)>>2;}int Y=V[0][r*wp[0]+x];
    int R[3]={Y+o-g,Y+g,Y-o-g};for(int c=0;c<cs;c++){int v=(R[c]>>8)+128;cur[x*cs+c]=v<0?0:v>255?255:v;}}
   long bs=-1;for(int F=0;F<5;F++){long s=0;t[0]=F;for(size_t i=0;i<rb;i++){int a=i>=cs?cur[i-cs]:0,u=prev[i],cc=i>=cs?prev[i-cs]:0,pr=0;
     if(F==1)pr=a;else if(F==2)pr=u;else if(F==3)pr=(a+u)/2;else if(F==4){int p=a+u-cc,pa=abs(p-a),pb=abs(p-u),pc=abs(p-cc);pr=pa<=pb&&pa<=pc?a:pb<=pc?u:cc;}
     u8 v=cur[i]-pr;t[i+1]=v;s+=v<128?v:256-v;}
    if(bs<0||s<bs){bs=s;u8*q2=best;best=t;t=q2;}}
   z.next_in=best;z.avail_in=rb+1;do{z.next_out=out;z.avail_out=sizeof out;deflate(&z,y==H-1?Z_FINISH:Z_NO_FLUSH);tot+=sizeof out-z.avail_out;}while(z.avail_out==0);
   u8*q2=prev;prev=cur;cur=q2;}
  deflateEnd(&z);free(cur);free(prev);free(best);free(t);for(int c=0;c<3;c++)free(V[c]);freepage(&q);
  np++;px+=(long)W*H;sb+=sl;st+=tot;if(tot>mx)mx=tot;if((double)tot/sl>mr)mr=(double)tot/sl;bad+=q.bad;
  if(getenv("V")){printf("p%d %ld %ld %ld\n",pg,(long)W*H,sl,tot);fflush(stdout);}
 }
 printf("%d pages %ld px %ld strip %ld stored %ld maxpage %ld maxratio %.1f bad %ld file %zu\n",ix,np,px,sb,st,mx,mr,bad,n);return bad != 0;}
