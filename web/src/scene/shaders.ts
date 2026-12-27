/**
 * The scene, ray-traced against a handful of boxes. Two towers stand in a pool; the pool shows their snapshots,
 * not their mirror image. Windows are characters running down each block of floors.
 */
const common = `#version 300 es
precision highp float;
uniform vec2 uRes; uniform vec4 uLens; // centre x, horizon from the bottom, zoom, unused
uniform vec3 uCam;
float h11(float p){p=fract(p*.1031);p*=p+33.33;p*=p+p;return fract(p);}
float h21(vec2 p){vec3 q=fract(vec3(p.xyx)*.1031);q+=dot(q,q.yzx+33.33);return fract((q.x+q.y)*q.z);}
`;
export const quad = `#version 300 es
void main(){vec2 p=vec2(gl_VertexID==1?3.:-1.,gl_VertexID==2?3.:-1.);gl_Position=vec4(p,0.,1.);}`;

export const city = common + `
uniform sampler2D uGlyphs;
uniform float uPoolClock, uRainClock, uDim, uFog, uSlots;
uniform int uTowers, uGhosts;
uniform vec4 uTower[4]; // x, z, cos, sin
uniform vec4 uState[4]; // power, crown light, warning light, ember: still faintly lit because it may be running
uniform float uPulse[4]; // seconds since its last snapshot landed in the pool
uniform vec4 uBlock[24], uPool[24]; // six places per tower: seed, memory, lit, kind
uniform vec4 uGhost[4], uPath[4]; // a snapshot on its way: the block, then from tower and place to tower and place
uniform float uGhostAt[4];
out vec4 frag;

const float W=1.2, CW=.2, FH=.17, BASE=.22, ROOF=7.46;
#define PITCH (7.30/uSlots)
#define FLOORS floor((PITCH-.2)/FH)
#define HAZE (mix(vec3(.034,.118,.098),vec3(.012,.046,.044),uDim))
#define NIGHT (mix(vec3(.0022,.0125,.0118),vec3(.0012,.0065,.0072),uDim))
float n2(vec2 p){vec2 i=floor(p),f=fract(p);f=f*f*(3.-2.*f);return mix(mix(h21(i),h21(i+vec2(1,0)),f.x),mix(h21(i+vec2(0,1)),h21(i+vec2(1,1)),f.x),f.y);}
float cloud(vec2 p){float a=0.,k=.55;for(int i=0;i<3;i++){a+=k*n2(p);p=p*2.03+7.1;k*=.5;}return a;}

vec3 sky(vec3 rd){
  float h=max(rd.y,0.)/max(rd.z,.2);
  vec3 c=mix(HAZE,NIGHT,1.-exp(-h*5.2));
  vec2 q=vec2(rd.x/max(rd.z,.2)*1.6,h*4.6)+vec2(uPoolClock*.012,0.);
  float k=cloud(q+n2(q*1.7)*.7);
  c+=HAZE*.42*smoothstep(.42,.86,k)*exp(-h*1.9);
  return c;
}
/* No news: we can't see, so the picture says so. */
vec3 fogged(vec3 c,vec3 rd,float dist){
  if(uFog<=0.) return c;
  vec2 q=rd.xy/max(rd.z,.2);
  float bank=cloud(q*vec2(1.5,4.)+vec2(uPoolClock*.05,0.))+.5*cloud(q*vec2(.8,2.2)-vec2(uPoolClock*.03,3.));
  vec3 fog=vec3(.030,.064,.058)*(.55+.85*bank)*(1.-.62*smoothstep(0.,.75,abs(q.y+.05)));
  return mix(c,fog,uFog*(1.-exp(-dist*(.12+.12*bank))));
}
/* Distant blocks, one flat sheet per distance. */
vec3 skyline(vec3 ro,vec3 rd,vec3 c,float soft){
  for(int i=3;i>=0;i--){
    float z=i==0?19.:i==1?28.:i==2?42.:64.;
    float t=(z-ro.z)/rd.z; if(t<0.) continue;
    vec3 p=ro+rd*t; float px=t*uLens.z/uRes.y*1.2, w=i==0?1.7:i==1?1.9:i==2?2.4:3.0;
    float g=p.x/w+float(i)*.37, id=floor(g), r=h11(id+float(i)*51.);
    float hgt=i==0?.7+2.1*r*r:i==1?1.4+4.4*r*r:i==2?2.4+8.5*r*r*r:4.+13.*r*r*r;
    float inx=abs(fract(g)-.5)*2., wd=.70+.27*h11(id*3.1);
    float set=step(.55,h11(id*7.7)), in2=wd*(.35+.4*h11(id*9.3));
    float a=smoothstep(wd+px/w,wd-px/w,inx)*smoothstep(hgt+px,hgt-px,p.y);
    a=max(a,set*smoothstep(in2+px/w,in2-px/w,inx)*smoothstep(hgt*1.22+px,hgt*1.22-px,p.y));
    a=max(a,step(.86,h11(id*4.9))*smoothstep(.02+px,.02,abs(inx)*w*.5)*smoothstep(hgt*1.6+px,hgt*1.6-px,p.y)); // masts
    if(a<=0.) continue;
    float deep=float(i)*.22+.05;
    vec3 b=mix(vec3(.0016,.0075,.0072),HAZE,deep);
    b=mix(b,HAZE*.92,exp(-max(p.y,0.)*(1.5-.25*float(i)))*(.45+.12*float(i)));
    vec2 q=vec2(p.x/.115,p.y/.165), gi=floor(q), gf=fract(q); vec2 e=vec2(px)/vec2(.115,.165);
    float lit=step(.90-.05*r,h21(gi+float(i)*17.+id))*step(.3,h21(vec2(id,gi.y)));
    float m=smoothstep(.22-e.x,.22+e.x,gf.x)*smoothstep(.78+e.x,.78-e.x,gf.x)*smoothstep(.25-e.y,.25+e.y,gf.y)*smoothstep(.75+e.y,.75-e.y,gf.y);
    m=mix(m,.28,clamp(e.x*1.2-.2,0.,1.));
    b+=lit*m*(.3+h21(gi*1.7))*vec3(.085,.19,.165)*exp(-float(i)*.65)*soft;
    c=mix(c,b,a);
  }
  return c;
}
bool box(vec3 ro,vec3 rd,vec4 tw,float y0,float y1,out float t,out vec3 n,out vec3 p){
  vec3 o=ro-vec3(tw.x,0.,tw.y);
  o.xz=vec2(tw.z*o.x+tw.w*o.z,-tw.w*o.x+tw.z*o.z);
  vec3 d=rd; d.xz=vec2(tw.z*d.x+tw.w*d.z,-tw.w*d.x+tw.z*d.z);
  vec3 a=(vec3(-W,y0,-W)-o)/d,b=(vec3(W,y1,W)-o)/d;
  vec3 lo=min(a,b),hi=max(a,b);
  t=max(lo.x,max(lo.y,lo.z)); float f=min(hi.x,min(hi.y,hi.z));
  if(t>f||t<0.) return false;
  n=-sign(d)*step(lo.yzx,lo.xyz)*step(lo.zxy,lo.xyz); p=o+d*t; return true;
}
/* Memory as lit windows: code running down a block of floors. */
vec3 windows(vec2 at,vec2 px,float face,vec4 m,float top){
  if(m.w<.5) return vec3(0.);
  vec2 id=floor(at),f=fract(at);
  float c=id.x+face*37.;
  float a=h11(c+m.x*13.7),b=h11(c*1.7+m.x*5.1);
  float len=mix(9.,17.,a), sp=mix(2.2,5.5,b);
  float head=m.y*sp+a*40., d=mod(head-id.y,len), turn=floor((head-id.y)/len);
  float v=exp(-d*.20)*.95;
  float steady=step(.70,h21(vec2(c,id.y)+m.x))*.24;
  v=max(v,steady);
  vec2 e=max(px,vec2(.02));
  vec2 r=smoothstep(vec2(.10,.13)-e,vec2(.10,.13)+e,f)*(1.-smoothstep(vec2(.90,.87)-e,vec2(.90,.87)+e,f));
  float g=h21(vec2(c*3.1+turn,id.y*1.3)+m.x);
  float gi=floor(g*64.); vec2 cell=vec2(mod(gi,8.),floor(gi/8.));
  float ink=textureLod(uGlyphs,(cell+clamp((f-.5)*1.05+.5,.02,.98))/8.,log2(max(1.,64.*px.y))).r;
  float hot=smoothstep(1.2,0.,d);
  vec3 col=m.w<1.5?mix(vec3(.010,.115,.080),vec3(.10,.78,.50),v):mix(vec3(.030,.055,.065),vec3(.26,.40,.46),v);
  col=mix(col,m.w<1.5?vec3(.78,1.35,1.06):vec3(.42,.58,.66),hot*.75);
  col*=(.13+1.75*ink)*(.22+1.05*v);
  float up=1.-(id.y+.5)/FLOORS;               // light it from the water up
  float on=smoothstep(up-.02,up+.02,m.z*1.05-.01);
  col=col*on+on*step(m.z,.995)*smoothstep(.14,0.,m.z*1.05-up)*vec3(.35,.8,.6);
  return col*r.x*r.y;
}
vec3 tower(vec3 p,vec3 n,float dist,int k,bool mirror,vec3 haze){
  vec4 st=uState[k]; float power=st.x, BAND=FLOORS*FH;
  vec3 c=vec3(.0065,.021,.0195);
  if(abs(n.y)>.5) return c*.6;
  bool side=abs(n.x)>.5; float u=side?p.z:p.x; float face=side?1.:0.;
  c*=side?.5:1.15; c*=.72+.5*n2(vec2(u*9.,p.y*3.))*n2(vec2(u*2.,p.y*31.));
  c+=HAZE*.10*exp(-max(p.y,0.)*.55)+HAZE*.16*smoothstep(W-.035,W,abs(u));
  float x=(u+W)/CW; vec2 px=vec2(dist*uLens.z/uRes.y)/vec2(CW,FH);
  float ny=p.y-BASE, band=floor(ny/PITCH), y=ny-band*PITCH;
  c*=1.-.35*smoothstep(.10,.02,abs(fract(x)-.5)*-1.+.5); // piers
  if(ny>0.&&band<uSlots&&y<BAND){
    vec2 at=vec2(x,(BAND-y)/FH); int i=k*6+int(band);
    vec4 m=mirror?uPool[i]:uBlock[i];
    vec2 f=fract(at); float glass=smoothstep(.1,.14,f.x)*smoothstep(.9,.86,f.x)*smoothstep(.13,.18,f.y)*smoothstep(.87,.82,f.y);
    c=mix(c,vec3(.0035,.014,.0135)+haze*.05*h21(floor(at)+float(i)),glass);
    float lit=mirror?1.:mix(.14*st.w,1.,smoothstep(-.01,.01,power*1.02-(p.y/ROOF)));
    c+=windows(at,px,face,m,0.)*lit*(side?.72:1.);
  }
  float crown=smoothstep(.035,.0,abs(p.y-(ROOF-.10)));
  c+=crown*vec3(.45,.85,.70)*st.y*(mirror?.5:1.);
  c+=vec3(.9,.06,.035)*st.z*exp(-(ROOF-p.y)*2.6)*.35;
  return c;
}
vec3 world(vec3 ro,vec3 rd,bool mirror){
  vec3 c, haze=HAZE; float best=1e9;
  for(int k=0;k<uTowers;k++){
    float t;vec3 n,p;
    if(box(ro,rd,uTower[k],-.5,ROOF,t,n,p)&&t<best){
      best=t; c=mix(haze*.55,tower(p,n,t,k,mirror,haze),exp(-t*.017));
    }
  }
  if(best>1e8) c=skyline(ro,rd,sky(rd),mirror?.6:1.); // the costly part, so only where it shows
  for(int k=0;k<uTowers;k++){
    if(uState[k].z>0.){ // warning light on the roof
      vec3 q=vec3(uTower[k].x,ROOF+.22,uTower[k].y)-ro; float l=dot(q,rd); vec3 e=q-rd*l; float d=dot(e,e);
      c+=uState[k].z*(vec3(6.,.35,.2)*smoothstep(.006,.002,d)+vec3(.55,.035,.02)*exp(-d*3.2)*.55);
    }
  }
  if(mirror) for(int j=0;j<uGhosts;j++){
    float BAND=FLOORS*FH; vec4 path=uPath[j];
    for(int g=0;g<5;g++){
      float a=clamp(uGhostAt[j]-float(g)*.060*sin(uGhostAt[j]*3.1416),0.,1.);
      vec4 tw=mix(uTower[int(path.x)],uTower[int(path.z)],a); tw.y-=1.6*sin(a*3.1416); tw.zw=normalize(tw.zw);
      float y0=BASE+PITCH*mix(path.y,path.w,a);
      float t;vec3 n,p;
      if(box(ro,rd,tw,y0,y0+BAND,t,n,p)&&abs(n.y)<.5&&t<best+3.){
        bool side=abs(n.x)>.5; float u=side?p.z:p.x;
        vec2 px=vec2(t*uLens.z/uRes.y)/vec2(CW,FH);
        c=mix(c,vec3(.004,.02,.018),g==0?.7:0.)+windows(vec2((u+W)/CW,(BAND-(p.y-y0))/FH),px,side?1.:0.,uGhost[j],0.)*(g==0?1.35:.34/float(g));
      }
    }
  }
  if(!mirror) c=fogged(c,rd,min(best,40.));
  return c;
}
vec2 drops(vec2 p,float s,float o){
  vec2 q=p*s,id=floor(q),f=fract(q)-.5; float r=h21(id+o);
  vec2 c=(vec2(h21(id+o+3.),h21(id+o+9.))-.5)*.4; vec2 e=f-c; float d=length(e)+1e-4;
  float ph=fract(uRainClock*.09+r), rad=ph*.30;
  float w=sin((d-rad)*70.)*smoothstep(.055,0.,abs(d-rad))*(1.-ph)*step(.35,h21(id+o+5.));
  return e/d*w;
}
void main(){
  vec2 q=(gl_FragCoord.xy-vec2(uLens.x*uRes.x,uLens.y*uRes.y))/uRes.y*uLens.z;
  vec3 rd=normalize(vec3(q,1.)), c;
  if(rd.y>=0.){ c=world(uCam,rd,false); }
  else {
    float t=uCam.y/-rd.y; vec3 p=uCam+rd*t;
    // towers stand in the water, so they can hide it
    bool hit=false; for(int k=0;k<uTowers;k++){float a;vec3 n,l; if(box(uCam,rd,uTower[k],0.,ROOF,a,n,l)&&a<t) hit=true;}
    if(hit){ c=world(uCam,rd,false); }
    else {
      float near=1./(1.+t*.30); float calm=mix(.45,1.,smoothstep(1.5,6.,t)); vec2 w=p.xz;
      vec2 s=vec2(0.);
      s+=.0075*vec2(cos(w.x*2.1+w.y*1.3+uPoolClock*.7),.6*cos(w.y*3.7-uPoolClock*.9+w.x*.6));
      s+=.0050*vec2(cos(w.x*5.3-w.y*2.2-uPoolClock*1.1),cos(w.y*8.1+uPoolClock*1.3+sin(w.x*2.)));
      vec2 ring=drops(w,1.3,0.)+drops(w+7.3,2.1,20.)*.8+drops(w*1.1+3.1,3.4,40.)*.5;
      s+=ring*near*.085; s*=calm;
      vec2 fine=vec2(n2(w*vec2(9.,22.)+uPoolClock*vec2(.5,.9))-.5,n2(w*vec2(11.,27.)-uPoolClock*vec2(.6,.7)+9.)-.5);
      s+=fine*.030*near*smoothstep(1.2,4.5,t);
      float glow=0.;
      for(int k=0;k<uTowers;k++){
        float a=uPulse[k]; if(a>2.4) continue;
        vec2 e=w-uTower[k].xy; float d=length(e),r=1.4+a*2.6,g=exp(-pow((d-r)*5.,2.))*(1.-a/2.4);
        s+=e/d*g*.035*sin((d-r)*16.); glow+=g;
      }
      vec3 n=normalize(vec3(-s.x,1.,-s.y)); vec3 rr=reflect(rd,n); rr.y=abs(rr.y)+1e-4;
      vec3 m=world(vec3(p.x,.002,p.z),rr,true);
      float F=.42+.58*pow(1.-max(dot(-rd,n),0.),2.5);
      c=mix(vec3(.0008,.0052,.0050),m*vec3(.90,1.,.97),F);
      c+=glow*vec3(.012,.075,.052)*(1.-uDim*.6); c+=HAZE*max(ring.y,0.)*near*1.1;
      c=mix(c,HAZE*.55,1.-exp(-t*.010));
      c=fogged(c,rd,t);
    }
  }
  frag=vec4(c,1.);
}`;

export const rainV = common + `
uniform float uFall, uSpeed, uSeen; uniform vec2 uQuiet;
out vec2 vUv; flat out vec4 vD; flat out vec2 vN; // seed, brightness, blur, streak; characters, how close
void main(){
  float i=float(gl_InstanceID);
  float a=h11(i*1.31+.7),b=h11(i*2.17+3.1),c=h11(i*3.77+8.3),d=h11(i*5.19+1.9);
  float z=mix(1.25,9.,pow(a,.55));
  float sp=mix(6.5,9.,d), n=floor(mix(4.,11.,h11(i*9.1))), w=.066*(.8+.4*c), hgt=n*w*1.12;
  vec3 p=vec3((b-.5)*mix(5.,24.,(z-1.25)/7.75)+1.2,mod(c*12.-uFall*sp,12.)-.6,z);
  vec2 k=vec2(gl_VertexID&1,gl_VertexID>>1); vUv=k;
  p.xy+=vec2((k.x-.5)*w,k.y*hgt);
  vec2 s=vec2(p.x-uCam.x,p.y-uCam.y)/(z-uCam.z*.6)/uLens.z*uRes.y+uLens.xy*uRes;
  float quiet=mix(.16,1.,smoothstep(uQuiet.x,uQuiet.y,s.x/uRes.x));
  float close=smoothstep(2.6,1.25,z);
  float water=smoothstep(-.25,.15,p.y-k.y*hgt+(z>8.?0.:.2));
  float size=w/z/uLens.z*uRes.y; // one character, in pixels
  vD=vec4(i,uSeen*quiet*water*mix(1.,.30,close)*mix(1.,.55,smoothstep(3.,9.,z)),max(close*2.4,log2(max(1.,64./size))-.15),uSpeed); vN=vec2(n,close);
  gl_Position=vec4(s/uRes*2.-1.,0.,1.);
}`;
export const rainF = common + `
uniform sampler2D uGlyphs; in vec2 vUv; flat in vec4 vD; flat in vec2 vN; out vec4 frag;
void main(){
  float st=smoothstep(.03,.40,vD.w), y=vUv.y*vN.x, i=floor(y);
  float g=floor(h21(vec2(vD.x*1.7,i))*64.); vec2 cell=vec2(mod(g,8.),floor(g/8.));
  float ink=textureLod(uGlyphs,(cell+vec2(vUv.x,1.-fract(y))*.94+.03)/8.,vD.z).r;
  float trail=pow(1.-i/vN.x,1.5);
  float line=exp(-pow((vUv.x-.5)*mix(11.,6.,vN.y),2.))*smoothstep(0.,.10,vUv.y)*pow(1.-vUv.y,1.4);
  vec3 code=mix(vec3(.10,.72,.46)*trail,vec3(.75,1.2,1.),i<.5?1.:0.)*ink;
  vec3 c=mix(code*.95,vec3(.42,.78,.66)*line*.30,st);
  frag=vec4(c*vD.y,0.);
}`;
export const down = `#version 300 es
precision highp float; uniform sampler2D uTex; uniform vec2 uPx; uniform float uFirst; out vec4 frag;
void main(){ vec2 u=gl_FragCoord.xy*2.*uPx; vec3 c=texture(uTex,u).rgb*4.;
 for(int i=0;i<4;i++){vec2 o=vec2(i&1,i>>1)*2.-1.; c+=texture(uTex,u+o*uPx).rgb;} c/=8.;
 if(uFirst>.5){float l=max(c.r,max(c.g,c.b)); c*=smoothstep(.12,.75,l);} frag=vec4(c,1.);}`;
export const up = `#version 300 es
precision highp float; uniform sampler2D uTex; uniform vec2 uPx; out vec4 frag;
void main(){ vec2 u=gl_FragCoord.xy*.5*uPx; vec3 c=vec3(0.);
 for(int i=0;i<4;i++){vec2 o=vec2(i&1,i>>1)*2.-1.; c+=texture(uTex,u+o*uPx*.5).rgb*2.; c+=texture(uTex,u+(i<2?vec2(o.x,0.):vec2(0.,float(i)*2.-5.))*uPx).rgb;}
 frag=vec4(c/12.,1.);}`;
export const finish = common + `
uniform sampler2D uTex,uBloom; uniform float uTime; uniform vec2 uQuiet; uniform vec4 uLabel[32]; uniform int uLabels; uniform float uShade; /* centre and half size, in pixels */ out vec4 frag;
void main(){ vec2 u=gl_FragCoord.xy/uRes; vec3 c=texture(uTex,u).rgb+texture(uBloom,u).rgb*.85;
 vec2 v=u-vec2(.6,.5); c*=1.-dot(v,v)*.6; c*=mix(.42,1.,smoothstep(uQuiet.x-.22,uQuiet.y+.02,u.x));
 float shade=0.; for(int i=0;i<uLabels;i++){ vec2 e=max(abs(gl_FragCoord.xy-uLabel[i].xy)-uLabel[i].zw,0.)/(uRes.y*.040); shade=max(shade,exp(-dot(e,e))); }
 c*=1.-uShade*shade;
 c=c*2.05; c=(c*(2.2*c+.03))/(c*(2.0*c+.62)+.14); c=pow(clamp(c,0.,1.),vec3(1./2.2));
 c+=(h21(gl_FragCoord.xy+fract(uTime)*91.)-.5)*.014;
 frag=vec4(c,1.);}`;
