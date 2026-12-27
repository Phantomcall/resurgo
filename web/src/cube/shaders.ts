/**
 * Everything the picture is made of, by night and by day. Space is right-handed, the camera looks along -z and stays level,
 * so the horizon never tilts and the lens decides where on the page it sits.
 *
 * The water doesn't show the cube's mirror image. It shows the newest save.
 *
 * Night is the astral world. Day is the light mode: the same place in white, where the cube is a hole of living ink.
 * Changing between them spreads out from the cube, so for a moment both are on the page.
 */

const common = `#version 300 es
precision highp float;
precision highp sampler2D;
uniform vec2 uRes;   // this target, in pixels
uniform vec4 uLens;  // middle x, horizon from the bottom, zoom, unused
uniform vec3 uCam;
uniform vec4 uDay;   // where the day comes from (x and y), how far it has spread, and how soft its edge is
float sq(float x){return x*x;}
float edge(float facing,float k){return pow(clamp(1.-facing,0.,1.),k);} // how much a surface mirrors when you look along it
float h11(float p){p=fract(p*.1031);p*=p+33.33;p*=p+p;return fract(p);}
float h21(vec2 p){vec3 q=fract(vec3(p.xyx)*.1031);q+=dot(q,q.yzx+33.33);return fract((q.x+q.y)*q.z);}
/* 0 where it is night, 1 where the white has come */
float day(vec2 frag){return smoothstep(-uDay.w,uDay.w,uDay.z-length((frag-uLens.xy*uRes)/uRes.y*uLens.z-uDay.xy));}
vec4 place(vec3 p){
  float d=uCam.z-p.z;
  return vec4((2.*uLens.x-1.)*d+(p.x-uCam.x)*2.*uRes.y/(uLens.z*uRes.x),(2.*uLens.y-1.)*d+(p.y-uCam.y)*2./uLens.z,1.005*d-.401,d);
}
`;

/** What wet ink mirrors by day: a white room with tall windows. */
const room = `
vec3 room(vec3 d){ // tall lights at the sides and behind, nothing in front, so ink that faces you stays black
  float a=atan(d.x,d.z);
  float tall=exp(-sq((a-1.22)*7.5))+.75*exp(-sq((a+1.02)*4.2))*(1.-.9*exp(-sq((a+1.02)*22.)))+.8*exp(-sq((a-2.45)*5.))+.8*exp(-sq((a+2.35)*5.));
  tall*=smoothstep(-.42,-.05,d.y)*smoothstep(.94,.62,d.y);
  float lamp=smoothstep(.80,.90,d.y)*smoothstep(.55,.30,length(d.xz-vec2(-.1,.12)));
  return vec3(.92,1.,1.08)*(tall*6.4+lamp*3.6)+vec3(.012,.016,.030);
}
vec3 wet(vec3 G,vec3 V){ // black, with light only where it is wet
  vec3 R=reflect(-V,G);
  float F=.040+.50*edge(dot(G,V),4.5);
  float spark=1.8*pow(max(dot(R,normalize(vec3(-.50,.72,.48))),0.),90.)+1.2*pow(max(dot(R,normalize(vec3(.70,.38,.60))),0.),220.);
  vec3 m=room(R)*F; m*=m/(m+.16);                    // weak reflections vanish and strong ones stay, so it is wet and not dusty
  return vec3(.0006,.0008,.0014)+min(m,vec3(1.2))+vec3(.90,.97,1.06)*spark;
}
`;

export const quad = `#version 300 es
void main(){vec2 p=vec2(gl_VertexID==1?3.:-1.,gl_VertexID==2?3.:-1.);gl_Position=vec4(p,0.,1.);}`;

/** Four kinds of cloud in one small tile that repeats without a seam. Printed once. */
export const noise = common + `
out vec4 frag;
float vn(vec2 p,float per,float s){
  vec2 i=floor(p),f=fract(p);f=f*f*f*(f*(f*6.-15.)+10.);
  return mix(mix(h21(mod(i,per)+s),h21(mod(i+vec2(1,0),per)+s),f.x),mix(h21(mod(i+vec2(0,1),per)+s),h21(mod(i+vec2(1,1),per)+s),f.x),f.y);
}
float fbm(vec2 u,float per,float s,bool ridge){
  float a=0.,k=.5,t=0.;
  for(int i=0;i<6;i++){float n=vn(u*per,per,s+float(i)*17.);a+=k*(ridge?1.-abs(n*2.-1.):n);t+=k;per*=2.;k*=.52;}
  return a/t;
}
void main(){vec2 u=gl_FragCoord.xy/uRes;frag=vec4(fbm(u,4.,1.,false),fbm(u,5.,40.,false),fbm(u,4.,80.,true),fbm(u,16.,120.,false));}`;

/** The night, the world on the horizon and the water in front of it. */
export const world = common + `
uniform sampler2D uNoise,uCity,uPool,uFarTown,uMidTown,uNearTown;
uniform float uSheet; // pixels of a town sheet per unit
uniform float uTime,uDim,uPulse,uRainClock,uSplash;
uniform vec2 uWave;   // how far the dark has spread, and how far the light has come back
uniform vec4 uGlow;   // the light the cube throws on the water, and how wide
uniform vec3 uFoot;   // the cube's x and z, and how hard the water around it is moving
uniform float uFire;  // 1 when that light is the red of a dead cube, which never keeps still
out vec4 frag;

const vec3 PLANET=vec3(.10,-.93,1.20); // middle and size, as seen from here
#define HAZE mix(vec3(.0125,.0560,.0530),vec3(.0058,.0205,.0225),uDim)
#define NIGHT mix(vec3(.0009,.0050,.0074),vec3(.0006,.0030,.0046),uDim)

/* 1 where there is power */
float powered(vec2 q){
  float d=length(q*vec2(1.,1.25))+(texture(uNoise,q*1.3).a-.5)*.22;
  return clamp(max(1.-smoothstep(d-.035,d+.035,uWave.x),smoothstep(d-.05,d+.05,uWave.y)),0.,1.);
}

vec3 stars(vec2 q,float s,float many,float px){
  vec2 g=q*s,id=floor(g),f=fract(g)-.5;
  float h=h21(id+s);
  if(h>many) return vec3(0.);
  vec2 o=(vec2(h21(id+s+7.1),h21(id+s+3.7))-.5)*.7;
  float m=pow(h21(id+s+1.3),9.),r=length(f-o)/s,w=px*mix(.62,1.25,m);
  float b=exp(-r*r/(w*w))*mix(.05,1.15,m);
  b*=.72+.28*sin(uTime*mix(.5,2.2,h21(id+5.))+h*90.);
  vec2 e=abs(f-o)/s;
  b+=smoothstep(.55,1.,m)*.34*exp(-min(e.x,e.y)/(px*.45))*exp(-max(e.x,e.y)/(px*5.)); // the few brightest have rays
  return b*mix(vec3(.55,.92,1.),vec3(.95,1.,.92),h21(id+9.));
}

/* A river of gas and dust across the sky. */
vec3 galaxy(vec2 q,out float thick){
  vec2 way=normalize(vec2(1.,.47));
  float along=dot(q,way),off=dot(q,vec2(-way.y,way.x))-.235;
  off+=(texture(uNoise,q*.35+.4).r-.5)*.16;
  vec2 drift=vec2(uTime*.0007,0.);
  float a=texture(uNoise,q*.62+drift).r,b=texture(uNoise,q*1.45+a*.30-drift).g,c=texture(uNoise,q*3.6+b*.14).r;
  float band=exp(-off*off*30.);
  float gas=smoothstep(.33,1.02,band*(.12+1.45*b)*(.40+1.15*a)+c*.13);
  float dust=smoothstep(.52,.80,texture(uNoise,q*vec2(1.5,2.3)+b*.18+.2).b)*exp(-sq(off+.02)*90.);
  thick=gas*(1.-.7*dust);
  vec3 col=mix(vec3(.0010,.0060,.0125),vec3(.0052,.0240,.0262),gas)*gas;
  col+=vec3(.060,.142,.124)*pow(gas,3.)*(.02+1.9*c*c*c*c);
  col+=vec3(.0010,.0030,.0125)*band*smoothstep(.40,.75,a); // a little blue at the edges
  return col*(1.-.86*dust);
}

/* An enormous world behind the water, its night side covered in cities. They go dark when the power does. */
vec3 planet(vec2 q,float px,vec3 c,float on){
  vec2 d=(q-PLANET.xy)/PLANET.z;
  float r=length(d),e=px/PLANET.z,cover=smoothstep(1.+e,1.-e,r);
  float sun=smoothstep(-.10,.98,dot(d/r,normalize(vec2(-.36,.93))));
  float air=mix(.34,1.,sun)*mix(1.,.30,uDim);
  if(cover>0.){
    float z=sqrt(max(1.-r*r,0.));
    vec3 n=vec3(d,z);
    n.yz=mat2(.857,.515,-.515,.857)*n.yz;
    vec2 at=vec2(atan(n.x,n.z)+uTime*.0022,asin(clamp(n.y,-1.,1.)));
    vec2 uv=at*3.6;
    float lod=log2(max(1.,1024.*3.6*e/max(z,.05)));
    vec4 t=textureLod(uCity,uv,max(lod-.55,0.));
    vec4 k=textureLod(uCity,uv*.37+.31,max(lod-1.9,0.));
    float where=texture(uNoise,uv*.115+.13).r*.62+texture(uNoise,uv*.33+.4).g*.42;
    float land=smoothstep(.47,.66,where);
    float run=pow(.5+.5*sin((uv.x+uv.y)*46.+uTime*1.6+t.a*30.),6.); // traffic
    vec3 night=mix(vec3(.0006,.0036,.0046),vec3(.0011,.0066,.0068),land)*(.7+.6*texture(uNoise,uv*.5).b);
    vec3 lit=vec3(.050,.215,.160)*t.g*(.22+.9*run)*land;
    lit+=vec3(.40,.74,.58)*t.r*smoothstep(.46,.74,where);
    lit+=vec3(.0070,.0400,.0300)*t.b*land;
    lit+=vec3(.040,.150,.115)*k.r*.55*smoothstep(.40,.60,where);
    lit*=on*mix(.62,1.,z)*(1.-.35*uDim);
    float veil=pow(1.-z,2.6);
    vec3 b=night+lit*(1.-.72*veil)+vec3(.0085,.0430,.0380)*veil*air;
    b+=vec3(.11,.33,.28)*pow(1.-z,14.)*air;
    c=mix(c,b,cover);
  }
  float o=max(r-1.,0.);
  c+=(vec3(.42,.92,.78)*exp(-o*420.)*.55+vec3(.022,.098,.086)*exp(-o*70.)*.75+vec3(.0040,.0200,.0185)*exp(-o*13.))*air*(1.-cover);
  return c;
}

/* The city across the water, one sheet per distance (see city.ts). Steel-blue walls, white and warm light. */
vec3 town(sampler2D sheet,vec2 q,float px,vec3 c,float on,float deep,float bright){
  q/=1.17; // the size of the whole city
  float up=q.y/.275;
  vec4 t=textureLod(sheet,vec2(q.x/2.2+.5,1.-up),max(log2(px*uSheet/1.17)-.35,0.));
  vec3 wall=vec3(.0030,.0076,.0118)*(.25+t.r+6.6*t.r*t.r)*(1.-deep)*mix(1.,.62,uDim)+HAZE*deep*(.62+.5*exp(-up*9.));
  vec2 l=pow(t.gb,vec2(1.4))*bright*on*1.3;
  return mix(c,wall,t.a)+vec3(.42,.60,.66)*l.x+vec3(.62,.40,.19)*l.y;
}
vec3 skyline(vec2 q,float px,vec3 c,float on){
  c+=vec3(.0065,.0088,.0082)*on*exp(-q.y*15.); // the glow every big city has over it
  if(q.y>.318) return c;
  c=town(uFarTown,q,px,c,on,.60,.42);
  c=town(uMidTown,q,px,c,on,.30,.75);
  return town(uNearTown,q,px,c,on,.04,1.);
}

vec3 sky(vec3 rd,float px){
  float z=max(-rd.z,.12);
  vec2 q=rd.xy/z;
  float thick,h=max(q.y,0.);
  vec3 c=mix(HAZE,NIGHT,1.-exp(-h*7.5));
  vec3 g=galaxy(q,thick);
  c+=g*mix(1.,.46,uDim);
  float clear=smoothstep(.015,.16,h);
  c+=(stars(q,24.,.26,px)+stars(q,52.,.24+.3*thick,px)*.7+(stars(q,120.,.20+.7*thick,px)*.55+stars(q,230.,.75*thick,px)*.42)*smoothstep(.0024,.0010,px))*clear*mix(1.,.70,uDim);
  float on=powered(q);
  c=planet(q,px,c,on);
  c+=HAZE*exp(-h*30.)*.30;
  return skyline(q,px,c,on);
}

/* ---- the same place by day ---- */

#define MILK vec3(.930,.955,.963)
#define GREY vec3(.905,.880,.886)
uniform vec3 uHole;   // the cube on the page: x, y and its size
uniform float uDrawn; // how much it has drawn in so far
uniform sampler2D uWarp; // how it bends the light
uniform float uSunk;  // 1 when it lies in the water

vec3 dayTown(sampler2D sheet,vec2 q,float px,vec3 c,float on,float mist){
  q/=1.17;
  vec4 t=textureLod(sheet,vec2(q.x/2.2+.5,1.-q.y/.275),max(log2(px*uSheet/1.17)-.35,0.));
  vec3 wall=mix(vec3(.33,.41,.46)*(.60+1.5*t.r),c,mist);
  float clear=1.-mist*.55;
  wall=mix(wall,vec3(1.),t.g*on*.60*clear); wall=mix(wall,vec3(1.,.79,.54),t.b*on*.45*clear);
  return mix(c,wall,t.a);
}
vec3 daySky(vec3 rd,float px,float calm,float low,float free){ // calm: 0 where light has been bent a lot. low: 0 where it was bent down over the cube. free: 0 near the cube
  float z=max(-rd.z,.12);
  vec2 q=rd.xy/z;
  float h=max(q.y,0.),on=powered(q);
  vec3 c=mix(vec3(.955,.972,.980),mix(vec3(.838,.892,.910),vec3(1.),1.-exp(-h*8.)),low);
  // a world of porcelain, its cities engraved
  vec2 d=(q-PLANET.xy)/PLANET.z;
  float r=length(d),e=px/PLANET.z,cover=smoothstep(1.+e,1.-e,r)*calm*free,o=abs(r-1.);
  if(cover>0.){
    float zz=sqrt(max(1.-r*r,0.));
    vec3 n=vec3(d,zz);
    n.yz=mat2(.857,.515,-.515,.857)*n.yz;
    vec2 uv=vec2(atan(n.x,n.z)+uTime*.0022,asin(clamp(n.y,-1.,1.)))*3.6;
    vec4 t=textureLod(uCity,uv,max(log2(max(1.,1024.*3.6*e/max(zz,.05)))-.55,0.));
    float where=texture(uNoise,uv*.115+.13).r*.62+texture(uNoise,uv*.33+.4).g*.42;
    c*=1.-cover*(vec3(.085,.055,.044)*exp(-(1.-r)*15.)+vec3(.016,.010,.008)+vec3(.150,.090,.066)*(t.g*.8+t.r)*smoothstep(.46,.68,where)*(.25+.75*on)*calm);
  }
  c*=1.-vec3(.40,.255,.200)*exp(-o*560.)*(.4+.6*on)*free;
  if(q.y<.318){
    float mist=1.-smoothstep(.0,.45,calm)*low; vec3 clear=c;
    c=dayTown(uFarTown,q,px,c,on,mix(.90,1.,mist));
    c=dayTown(uMidTown,q,px,c,on,mix(.79,.97,mist));
    c=dayTown(uNearTown,q,px,c,on,mix(.60,.94,mist)); c=mix(clear,c,low);
  }
  return c*mix(vec3(1.),GREY,uDim);
}

vec2 drops(vec2 p,float s,float o){
  vec2 q=p*s,id=floor(q),f=fract(q)-.5;
  float r=h21(id+o);
  vec2 e=f-(vec2(h21(id+o+3.),h21(id+o+9.))-.5)*.4;
  float d=length(e)+1e-4,ph=fract(uRainClock*.09+r),rad=ph*.30;
  return e/d*sin((d-rad)*70.)*smoothstep(.055,0.,abs(d-rad))*(1.-ph)*step(.35,h21(id+o+5.));
}

void main(){
  vec2 q=(gl_FragCoord.xy-uLens.xy*uRes)/uRes.y*uLens.z,flat1=q;
  float light=day(gl_FragCoord.xy),calm=1.; vec4 bent=vec4(0.,0.,9.,0.);
  if(light>0.){ vec2 u=gl_FragCoord.xy/uRes,e=1.5*2./uRes; bent=.28*texture(uWarp,u)+.18*(texture(uWarp,u+vec2(e.x,0.))+texture(uWarp,u-vec2(e.x,0.))+texture(uWarp,u+vec2(0.,e.y))+texture(uWarp,u-vec2(0.,e.y))); }
  q+=bent.xy*light; calm=exp(-dot(bent.xy,bent.xy)*300.);    // everything behind the cube bends around it
  float wide=max(length(dFdx(q)),length(dFdy(q)));           // and is drawn as softly as it is stretched
  vec3 rd=normalize(vec3(q,-1.)),c=vec3(0.);
  float px=uLens.z/uRes.y;
  if(rd.y>=0.){
    if(light<1.) c=sky(rd,px);
    if(light>0.) c=mix(c,daySky(rd,max(px,.7*wide),calm,smoothstep(.07,.012,flat1.y-q.y),smoothstep(2.7,3.9,bent.z)),light);
  } else {
    float t=uCam.y/-rd.y;
    vec3 p=uCam+rd*t;
    vec2 w=p.xz,e=w-uFoot.xy;
    float near=1./(1.+t*.20),far=length(e);
    vec2 s=.0065*vec2(cos(w.x*1.7+w.y*1.1+uTime*.6),.6*cos(w.y*2.9-uTime*.8+w.x*.5));
    s+=.0042*vec2(cos(w.x*4.3-w.y*1.8-uTime*.95),cos(w.y*6.3+uTime*1.1+sin(w.x*1.6)));
    vec2 ring=drops(w,.72,0.)+drops(w+7.3,1.2,20.)*.8+drops(w*1.1+3.1,1.9,40.)*.5;
    s+=(texture(uNoise,w*vec2(.07,.17)+uTime*vec2(.004,.007)).wx-.5)*.052*near*smoothstep(2.,9.,t);
    float wash=0.; vec2 big=vec2(0.);
    if(uPulse<3.2){ // a save has just landed in the water
      float r=.5+uPulse*4.4,g=exp(-sq((far-r)*2.1))*(1.-uPulse/3.2);
      s+=e/far*g*.024*sin((far-r)*7.); wash+=g*exp(-far*.10);
    }
    if(uSplash<4.){ // something heavy has
      float r=.4+uSplash*3.0,g=exp(-sq((far-r)*1.1))*(1.-uSplash/4.);
      big=e/far*g*.085*sin((far-r)*6.5); s+=big;
    }
    s+=e/(far+.05)*uFoot.z*.020*sin(far*7.-uTime*3.2)*exp(-far*.55);
    vec2 swell=s-big*.72; s+=ring*near*.050;
    s*=mix(1.,smoothstep(40.,7.,t)*(.1+.9*calm),light); // white water shows every flicker, so far away it lies still
    vec3 n=normalize(vec3(-s.x,1.,-s.y)),rr=reflect(rd,n);
    rr.y=abs(rr.y)+1e-4;
    // the picture of the newest save, pushed about by the ripples and drawn out towards you
    vec2 u=gl_FragCoord.xy/uRes,push=(vec2(swell.x*1.7,swell.y*2.3)+clamp(ring*near*.018,-.004,.004))*vec2(uRes.y/uRes.x,1.);
    vec4 pool=vec4(0.);
    float jit=h21(gl_FragCoord.xy)*.6;
    float deep=smoothstep(uLens.y,0.,u.y);
    for(int i=0;i<8;i++){float a=(float(i)+jit)/8.;pool+=texture(uPool,u+push*(.70+.7*a)+vec2((fract(a*7.3+jit)-.5)*.0016,(a-.5)*mix(.006,.020,deep)));}
    pool/=8.;
    float lick=mix(1.,.15+2.6*smoothstep(.34,.72,texture(uNoise,w*.085+uTime*vec2(.043,-.031)).r*.6+texture(uNoise,w*.19-uTime*vec2(.029,.052)).g*.4),uFire);
    if(light<1.){
      vec3 m=sky(rr,px*(1.+t*.10))*vec3(.80,.94,.92);
      float F=.40+.60*edge(dot(-rd,n),2.5);
      c=mix(vec3(.0008,.0050,.0054),m,F);
      c=c*(1.-min(pool.a*1.01,1.))+pool.rgb*vec3(.80,1.,.96)*mix(1.12,.70,deep)+vec3(.0005,.0032,.0032)*pool.a;
      float shine=max(0.,1.+(s.y*24.+s.x*9.));
      c+=uGlow.rgb*exp(-far*far*uGlow.a)*(.25+.75*shine*shine)*lick;
      c+=wash*vec3(.020,.135,.092)*(1.-pool.a*.5);
      c+=HAZE*max(ring.y,0.)*near*.8;
      c=mix(c,HAZE*.62,1.-exp(-max(t-14.,0.)*.0085));
    }
    if(light>0.){ // milk: the deeper something lies in it, the paler it gets
      vec3 b=mix(MILK,daySky(rr,px*(1.+t*.10),1.,1.,1.),.30+.70*edge(dot(-rd,n),2.));
      b*=1.-clamp(s.y*6.+s.x*2.5,-.05,.20)*vec3(1.,.72,.62)*smoothstep(24.,5.,t);
      b=mix(b,mix(pool.rgb/max(pool.a,.001),MILK,mix(.04,.66,deep)),min(pool.a*1.01,1.));
      b*=1.-.38*exp(-far*far*.20);
      if(uFire>.001){ // without power it bleeds into the milk, all around where it lies, and the milk turns with it
        float turn=2.6/(far+.8)-uTime*.045,reach=mix(.7,3.3,1.-exp(-max(uWave.x,0.)*.9)); vec2 m=mat2(cos(turn),sin(turn),-sin(turn),cos(turn))*e*.17;
        float cloud=texture(uNoise,m).r*.62+texture(uNoise,m*2.3+.4).g*.38;
        float blood=exp(-sq(far/reach))*(.30+1.9*smoothstep(.36,.64,cloud))*(.62+.5*uGlow.r*5.)+.9*exp(-sq(far*1.1));
        b*=exp(-blood*uFire*(1.-smoothstep(.15,1.05,uWave.y))*vec3(.16,1.9,2.1));
      }
      b*=1.-wash*vec3(.42,.27,.21)*(1.-pool.a*.6);
      b*=1.-max(ring.y,0.)*near*vec3(1.1,.8,.7);
      b=mix(b,vec3(.888,.925,.938),1.-exp(-max(t-14.,0.)*.0085))*mix(vec3(1.),GREY,uDim);
      b=mix(b,mix(vec3(.955,.972,.980),vec3(.880,.862,.868),uDim),smoothstep(-.02,.06,flat1.y)); // light bent down over the cube shows the water. That is only haze
      c=mix(c,b,light);
    }
  }
  if(light>0.){ // the light around it is drawn in, in long threads of ink
    float shore=-uCam.y/uCam.z,under=uSunk*smoothstep(shore+.003,shore-.003,flat1.y); // when the cube lies in the water, the threads end there too. Below it is only their mirror image
    vec2 v=flat1-uHole.xy; v.y+=under*2.*(shore-flat1.y); float hd=length(v)/uHole.z; hd=mix(hd,.70+max(bent.z,0.)*.40,.30*smoothstep(3.6,1.2,bent.z)); // round, but it leans into the shape of the cube
    float a=atan(v.y,v.x)/6.28318,l=log(max(hd,.05)),turn=a*2.+l*1.35;
    float n=textureLod(uNoise,vec2(turn,l*.55+uDrawn*.050),1.).r*.60+textureLod(uNoise,vec2(turn*2.+.37,l*1.3+uDrawn*.085),1.).g*.40;
    float ink=smoothstep(.51,.68,n)*(.35+.65*exp(-sq(max(hd-.8,0.)*1.9)))*exp(-sq(max(hd-.60,0.)*.98)),aura=exp(-sq(max(hd-.62,0.)*2.3));
    c=mix(c,mix(vec3(.018,.026,.058),vec3(.20,.004,.003),uFire),light*clamp(ink*.90+aura*.46,0.,.96)*(1.-under*(1.-.34*exp((flat1.y-shore)*9.))));
  }
  frag=vec4(c,1.);
}`;

/**
 * By day the cube bends the light that passes it. Every ray is followed through the space around it, so the bend has the
 * cube's own shape: it turns when the cube turns, and opens when a layer does.
 */
export const bend = common + `
uniform mat3 uPose;
uniform vec3 uAt;
uniform vec4 uLayer;  // the axis that is turning, and how far each of its three layers is
uniform float uGap,uSunk; // uSunk: 1 when the cube lies in the water
out vec4 frag;        // how far the light was turned aside, and how closely it passed the cube (below 0: it ended there)
const float REACH=5.4;
float box(vec3 p,vec3 b){vec3 q=abs(p)-b+.07;return min(max(q.x,max(q.y,q.z)),0.)+length(max(q,0.))-.07;}
float away(vec3 p){ // how far a point is from the cube. p is in the cube's own frame
  p/=1.+uGap; vec3 b=vec3(1.488);
  if(abs(uLayer.y)+abs(uLayer.z)+abs(uLayer.w)<.001) return box(p,b);
  int k=int(uLayer.x+.5); float d=9.;
  for(int i=0;i<3;i++){
    float a=-uLayer[i+1],c=cos(a),s=sin(a);
    vec3 q=k==0?vec3(p.x,c*p.y-s*p.z,s*p.y+c*p.z):k==1?vec3(c*p.x+s*p.z,p.y,c*p.z-s*p.x):vec3(c*p.x-s*p.y,s*p.x+c*p.y,p.z);
    b=vec3(1.488); b[k]=.488; q[k]-=float(i)-1.;
    float e=box(q,b),m=clamp(.5+(e-d)*2.5,0.,1.); d=mix(e,d,m)-.2*m*(1.-m);
  }
  return d;
}
void main(){
  vec2 q=(gl_FragCoord.xy-uLens.xy*uRes)/uRes.y*uLens.z;
  vec3 rd=normalize(vec3(q,-1.)),o=uCam-uAt;
  float b=dot(o,rd),k=b*b-dot(o,o)+REACH*REACH;
  frag=vec4(0.,0.,9.,0.);
  if(k<=0.) return;
  k=sqrt(k);
  float t=max(-b-min(k,2.7),0.),end=-b+k,least=9.,slope=0.,last=9.,s=0.,high=0.;
  vec3 v=rd,p=o+rd*t; bool inside=false;
  for(int i=0;i<48;i++){
    high=p.y+uAt.y; if(high<=0.) break;                                       // it has reached the water
    vec3 u=p*uPose; float d=away(u); bool behind=t>-b;
    if(d<0.&&!behind) inside=true;
    vec3 to=u-clamp(u,-1.488,1.488); float l=length(to);
    vec3 pull=l>1e-3?normalize(uPose*(to/l)+.45*normalize(p)):vec3(0.);     // towards the nearest point of the cube, and a little towards its middle
    float now=dot(v,pull);
    least=min(least,slope<0.&&now>0.?min(d,last)+slope*s*.5*(slope/(slope-now)):d); // also between two steps
    slope=now; last=d;
    s=min(clamp(.05+.20*d,.08,.42),max(end-t,.001)); if(v.y<0.) s=min(s,high/-v.y+.001);
    if(inside||t>end-.002||(behind&&d<-.03)) break;
    float on=clamp((t+s+b)/s,0.,1.);                                          // it starts to turn where it is nearest
    pull*=mix(1.,smoothstep(.35,2.5,high),uSunk);                             // the water it lies in holds still, so there is water behind it as well
    v=normalize(v-pull*s*on*.56*exp(-d*.95)*smoothstep(REACH,2.6,length(p)));
    p+=v*s; t+=s;
  }
  vec2 to=v.xy/max(-v.z,.15);
  if(v.y<0.){ vec3 w=p-o+v*max(p.y+uAt.y,0.)/-v.y; if(w.z<-1.) to=w.xy/-w.z; } // the spot of water it lands on, as you see it
  frag=vec4(clamp(inside?vec2(0.):to-q,-2.,2.),least,0.);
}`;

/** One rounded piece, drawn 26 times. */
export const cubeV = common + `
layout(location=0) in vec3 aPos;
layout(location=1) in vec3 aNor;
layout(location=2) in float aFace;
layout(location=3) in vec3 aHome;
layout(location=4) in mat3 aTurn;
uniform mat3 uPose;
uniform vec3 uAt;
uniform float uGap,uMirror,uTime,uGlitch,uAlive;
uniform vec4 uBulge;  // something that moves along under the skin: where, and how big
uniform sampler2D uNoise;
centroid out vec3 vPos,vNor,vLoc,vIn,vEye;
flat out vec3 vHome,vTu,vTv;
flat out int vFace;
flat out float vSeed;
const vec3 TU[6]=vec3[6](vec3(0,0,-1),vec3(0,0,1),vec3(1,0,0),vec3(1,0,0),vec3(1,0,0),vec3(-1,0,0));
const vec3 TV[6]=vec3[6](vec3(0,1,0),vec3(0,1,0),vec3(0,0,-1),vec3(0,0,1),vec3(0,1,0),vec3(0,1,0));
void main(){
  mat3 r=uPose*aTurn;
  vIn=aTurn*(aHome*(1.+uGap)+aPos);
  if(uAlive>.001){ // by day it is liquid: it swells, creeps, and is pushed out from inside
    vec3 out1=aTurn*aNor,e=vIn-uBulge.xyz;
    float n=textureLod(uNoise,vIn.xy*.21+vec2(.017,-.041)*uTime,1.).r*.36+textureLod(uNoise,vIn.yz*.24+vec2(-.035,.02)*uTime+.37,1.).g*.34+textureLod(uNoise,vIn.zx*.19+vec2(.028,.037)*uTime+.71,1.).r*.30;
    vIn+=out1*uAlive*((n-.46)*.34+uBulge.w*exp(-dot(e,e)*2.1));
  }
  vec3 kick=vec3(0.);
  if(uGlitch>.01){ // a fault: for a blink some pieces are not where they should be, and one layer slides
    float tick=floor(uTime*21.),a=h11(float(gl_InstanceID)*3.71+tick*1.93),b=h11(tick*2.37+.5);
    kick=(vec3(h11(a*91.+1.),h11(a*57.+2.),h11(a*33.+3.))-.5)*step(1.-.30*uGlitch,a)*.40;
    float layer=floor(b*2.999)-1.; vec3 mine=aTurn*aHome;
    if(b>.35&&abs(mine.y-layer)<.5) kick.xz+=(vec2(h11(tick+7.),h11(tick+3.))-.5)*.34*uGlitch;
  }
  vPos=uAt+uPose*(vIn+kick*uGlitch); vNor=r*aNor; vLoc=aPos; vHome=aHome;
  vFace=int(aFace+.5); vTu=r*TU[vFace]; vTv=r*TV[vFace];
  vSeed=float(gl_InstanceID);
  vec3 eye=vec3(uCam.x,uMirror>.5?-uCam.y:uCam.y,uCam.z);
  vEye=eye-vPos;
  gl_Position=place(uMirror>.5?vPos*vec3(1,-1,1):vPos);
}`;

export const cubeF = common + room + `
uniform mat3 uPose;
uniform vec4 uEye;    // what lives in there: where it is, and how wide its hole is open
uniform float uLid;   // how far it has opened its eye
uniform sampler2D uGlyphs,uNoise;
uniform vec3 uTone[6];
uniform float uMirror,uTime,uSurge,uGlitch,uMem,uLit,uRed,uHeat,uFlash,uSweep,uAmbient,uFade;
centroid in vec3 vPos,vNor,vLoc,vIn,vEye;
flat in vec3 vHome,vTu,vTv;
flat in int vFace;
flat in float vSeed;
out vec4 frag;
const vec3 NO[6]=vec3[6](vec3(1,0,0),vec3(-1,0,0),vec3(0,1,0),vec3(0,-1,0),vec3(0,0,1),vec3(0,0,-1));
const vec3 TU[6]=vec3[6](vec3(0,0,-1),vec3(0,0,1),vec3(1,0,0),vec3(1,0,0),vec3(1,0,0),vec3(-1,0,0));
const vec3 TV[6]=vec3[6](vec3(0,1,0),vec3(0,1,0),vec3(0,0,-1),vec3(0,0,1),vec3(0,1,0),vec3(0,1,0));
const float TILE=.408,ROUND=.075;

/* What the glossy parts mirror: a big soft light up to the left, a strip to the right, the bright edge of the world behind. */
vec3 around(vec3 d,float rough){
  float w=.05+rough;
  vec3 c=mix(vec3(.0060,.0220,.0220),vec3(.0015,.0070,.0090),smoothstep(0.,.7,d.y));
  c=mix(c,vec3(.0012,.0060,.0062),smoothstep(w*.6,-w*.6,d.y));
  float key=smoothstep(.80-w,.80+w,dot(d,normalize(vec3(-.52,.72,.46))));
  float bar=smoothstep(.20+w,.20-w,abs(d.x*.45-d.z*.9+.12))*smoothstep(.35-w,.35+w,d.x)*smoothstep(-.5-w,-.5+w,d.y);
  float rim=exp(-abs(d.y-.20)*7./(1.+rough*4.))*smoothstep(.15,-.8,d.z);
  c+=vec3(1.30,1.62,1.52)*key+vec3(.045,.20,.17)*bar+vec3(.018,.075,.065)*rim;
  c+=vec3(.003,.014,.012)*exp(-abs(d.y)*9.);
  return c*uAmbient;
}

/* Heat that wanders through the cube: one tile of cloud, looked at from three sides while it drifts. */
float flow(vec3 p){
  p*=.23;
  return texture(uNoise,p.xy+vec2(.019,-.052)*uTime).r*.36+texture(uNoise,p.yz*1.07+vec2(-.041,.024)*uTime+.37).g*.34+texture(uNoise,p.zx*.93+vec2(.033,.045)*uTime+.71).r*.30;
}

float specks(vec2 p,float many){ // a few stars, as sharp as the screen allows
  vec2 id=floor(p),f=fract(p)-.5; float h=h21(id+3.1),w=max(.030,length(fwidth(p))*.55);
  vec2 o=(vec2(h21(id+7.1),h21(id+3.7))-.5)*.72;
  float r=length(f-o),m=h21(id+1.3);
  return step(h,many)*exp(-r*r/(w*w))*min(1.,.0014/(w*w))*(.12+4.6*m*m*m*m*m);
}

float square(vec2 p,float b,float r){vec2 q=abs(p)-b+r;return min(max(q.x,q.y),0.)+length(max(q,0.))-r;}

/* A piece of sky behind a tile: thin gas, brighter wisps and dark dust, at two depths. */
void clouds(vec2 uv,vec2 tilt,out vec2 d1,out vec2 d2,out float seed,out float gas,out float wisp,out float dust,out float n3){
  vec2 side=vec2(dot(vHome,TU[vFace]),dot(vHome,TV[vFace]))+uv,drift=uMem*vec2(.0046,.0029);
  d1=side-tilt*.16; d2=side-tilt*.62; seed=float(vFace)*.377;
  float n1=texture(uNoise,d2*.118+seed+drift).r,n2=texture(uNoise,d2*.31+n1*.26+seed*1.7-drift*.8).g; n3=texture(uNoise,d1*.86+n2*.18+seed).r;
  gas=smoothstep(.35,.80,n1*.52+n2*.60); wisp=gas*(.30+1.55*smoothstep(.40,.78,n3)); wisp*=1.25/(1.+.45*wisp); dust=smoothstep(.50,.80,texture(uNoise,d1*.44+n2*.2+seed).b);
}

vec3 nightSide(vec3 V,vec3 N){
  vec2 uv=vec2(dot(vLoc,TU[vFace]),dot(vLoc,TV[vFace]));
  bool shown=dot(vHome,NO[vFace])>.5;
  float hub=length(vIn);
  // light coming back climbs out of the water
  float climb=smoothstep(-.35,.35,uSweep-vPos.y);
  float lit=uLit*climb,red=uRed*(1.-climb);
  // without power the red never keeps still: it crawls in veins, beats out from the middle, and climbs with every try
  float vein=0.,fire=1.;
  if(red>.001){
    float f=flow(vIn),reach=mix(-2.6,1.1,uSurge);
    vein=pow(clamp(1.-abs(f-.5)*11.,0.,1.),2.);
    fire=.16+1.5*smoothstep(.47,.66,f)+1.5*vein+(.3+1.3*uSurge)*pow(.5+.5*sin(hub*2.7-uTime*4.6),4.)+1.6*exp(-sq((vIn.y-reach)*1.5))*uSurge;
  }
  vec3 ember=vec3(1.75,.014,.007)*uHeat*red*min(fire,3.2);
  vec3 core=vec3(.10,.66,.74)*lit*(.55+uFlash);
  vec3 c;
  float rimq=max(abs(uv.x),abs(uv.y));

  if(!shown){ // the plain sides you only see while a layer turns, lit by what is inside
    float F=.04+.30*edge(dot(N,V),5.);
    c=vec3(.0011,.0034,.0034)*(.6+.4*uAmbient)+around(reflect(-V,N),.45)*F*.5;
    c+=(core*exp(-hub*hub*1.25)+ember*(.015+.42*exp(-hub*hub*.80))+vec3(1.1,.09,.02)*uHeat*red*exp(-hub*hub*5.))*(1.-.45*smoothstep(.30,.48,rimq));
    return c;
  }

  float sd=square(uv,TILE,ROUND),aa=fwidth(sd)*.75+1e-5;
  float tile=smoothstep(aa,-aa,sd);
  // body
  float F=.045+.40*edge(dot(N,V),5.);
  vec3 body=vec3(.0016,.0050,.0050)*(.5+.5*uAmbient)+around(reflect(-V,N),.22)*F*1.5;
  body*=mix(.45,1.,smoothstep(.0,.022,sd));
  body+=(core*.022+ember*.22)*exp(-max(hub-1.25,0.)*1.5)*smoothstep(.418,.487,rimq); // what leaks through the seams

  // a pane of glass, and behind it a piece of the same sky that is around the cube
  vec2 g2=vec2(square(uv+vec2(.004,0.),TILE,ROUND)-sd,square(uv+vec2(0.,.004),TILE,ROUND)-sd);
  vec2 lean=length(g2)>1e-6?normalize(g2):vec2(0.);
  float lip=smoothstep(-.042,-.004,sd);
  vec3 G=normalize(N+(vTu*lean.x+vTv*lean.y)*lip*.85);
  vec3 view=vec3(dot(V,vTu),dot(V,vTv),max(dot(V,normalize(cross(vTu,vTv))),.22));
  vec2 in2=uv-view.xy/view.z*.050;                                   // it sits a little deeper than the glass
  vec2 at=(in2/(2.*TILE)+.5)*vec2(5.,6.); at.y=6.-at.y;
  vec2 gx=dFdx(at),gy=dFdy(at);
  float lod=log2(max(1.,64.*sqrt(max(dot(gx,gx),dot(gy,gy)))))-.35;
  vec2 id=floor(at),f=fract(at);
  float col=id.x+vSeed*7.+float(vFace)*61.,a=h11(col+.7),b=h11(col*1.7+3.1);
  float len=mix(6.,11.,a),head=uMem*mix(1.6,4.2,b)+a*40.,d=mod(head-id.y,len),turns=floor((head-id.y)/len);
  float v=exp(-d*.34);
  float gi=floor(h21(vec2(col*3.1+turns,id.y*1.3+vSeed))*64.);
  vec2 cell=vec2(mod(gi,8.),floor(gi/8.));
  float ink=textureLod(uGlyphs,(cell+clamp((f-.5)*1.06+.5,.03,.97))/8.,max(lod,0.)).r;
  float inside=smoothstep(.0,-.035,square(in2,TILE-.012,ROUND));
  float hot=smoothstep(1.15,0.,d);
  vec3 tone=uTone[vFace];
  vec2 c2=uv/TILE;
  float pool=.30+1.10*exp(-dot(c2-vec2(0.,-.12),c2-vec2(0.,-.12))*1.35);  // lit from behind, brightest in the middle
  float seen=mix(.55,1.,pow(clamp(dot(N,V),0.,1.),.7));                    // a screen fades when you look along it
  // each side of the solved cube is one picture of the sky, so every formation is that sky in pieces
  vec2 d1,d2; float seed,gas,wisp,dust,n3; clouds(uv,view.xy/view.z,d1,d2,seed,gas,wisp,dust,n3);
  vec3 star=vec3(.62,.93,1.);
  vec3 on=tone*(.16+.72*wisp)*(1.-.62*dust)*(.55+.45*pool);
  on+=mix(tone,star*.42,.42)*gas*gas*gas*smoothstep(.45,.85,n3)*(1.-dust)*.38;
  on+=star*(specks(d2*5.2+seed*9.,.30)*.60+specks(d2*11.+seed*3.,.34)*.30+specks(d1*17.+seed*5.,.30)*.22)*(1.-.5*dust);
  on+=mix(tone,star*.4,.35)*ink*inside*(.05*v+.75*hot);                // the memory still runs in it, as faint as stardust
  on*=1.+uFlash*.30;
  on+=vec3(.050,.220,.235)*smoothstep(-.030,-.008,sd)*.36;            // the planet's light along the edge of the glass
  on*=seen;
  float blink=floor(uTime*13.)*step(1.-.75*uGlitch,h11(vSeed*1.7+floor(uTime*13.)*.37)); // the code falls apart for a moment
  float grit=h21(vec2(col,id.y+vSeed*3.+blink));
  vec3 off=vec3(.0040,.0115,.0130)+tone*.012;
  vec3 dead=vec3(.052,.0009,.0005)*pool*pool*uHeat+vec3(1.45,.020,.009)*ink*inside*step(.40,grit)*(.15+.85*grit*grit)*uHeat;
  dead=dead*(.22+.42*fire)+vec3(1.05,.010,.005)*vein*(.35+.65*pool)*uHeat*.60;
  dead+=vec3(1.1,.012,.006)*smoothstep(-.036,-.008,sd)*uHeat*(.10+.20*fire);
  vec3 pane=mix(off,on,lit)+dead*red*seen;
  float Fg=.05+.42*edge(dot(G,V),5.);
  pane+=around(reflect(-V,G),.10)*Fg*1.6;
  return mix(body,pane,tile);
}

/* ---- by day: a hole in the white ---- */

/* The skin is ink that never lies still. */
float skin(vec3 p){
  return textureLod(uNoise,p.xy*.25+vec2(.016,-.036)*uTime,3.6).r*.36+textureLod(uNoise,p.yz*.28+vec2(-.030,.018)*uTime+.37,3.6).g*.34+textureLod(uNoise,p.zx*.23+vec2(.024,.032)*uTime+.71,3.6).r*.30;
}

/* Through the windows: nothing, a few stars on their way in, the hole, the light that circles it, and a gaze. */
vec3 within(vec3 o,vec3 d,float red){
  vec3 to=uEye.xyz-o; float s=dot(to,d);
  vec3 p=d*s-to; float b=length(p),R=.56*uEye.w;
  vec3 cold=vec3(.075,.260,.95),pale=vec3(.62,.86,1.25),hot=vec3(1.30,.020,.008),glow=mix(cold,hot,red),ring=mix(pale,vec3(1.9,.17,.07),red),c=vec3(0.),front=vec3(0.);
  // the disc that is being pulled in, seen where this line of sight goes through it
  const vec3 n=vec3(0.29861,0.91575,0.26875),u1=vec3(0.95073,-0.31002,0.00000),u2=vec3(0.08332,0.25551,-0.96321);
  float k=dot(d,n),t=dot(to,n)/(abs(k)<.002?.002:k);
  vec3 h=d*t-to; float r=length(h);
  if(t>0.&&r<2.2&&(t<s||b>R)){
    float a=atan(dot(h,u2),dot(h,u1))/6.28318,l=log(r);
    float f=textureLod(uNoise,vec2(a*2.+l*1.1-uTime*.055,l*.7+uTime*.030),1.2).r*.6+textureLod(uNoise,vec2(a*3.+l*2.-uTime*.11,l*1.6+.4),1.2).g*.4;
    vec3 q=abs(uEye.xyz+h);                          // it fades before it reaches the skin, so no window cuts it off
    float disc=smoothstep(R*1.08,R*1.55,r)*smoothstep(1.95,.75,r)*smoothstep(1.44,.92,max(q.x,max(q.y,q.z)));
    float side=1.+.75*dot(normalize(cross(n,h)),-d); // the half that comes towards you is brighter
    vec3 fell=mix(glow,ring,.55*smoothstep(1.1,R,r))*disc*(.10+1.9*smoothstep(.44,.74,f))*side*1.15;
    if(t<s) front=fell; else c=fell;
  }
  c+=ring*exp(-sq((b-R*1.05)*21.))*1.35+glow*step(R,b)*exp(-(b-R)*4.6)*.17;
  c=c*smoothstep(-.02,.10,b-R*.93)+front;
  // it can close its eye
  vec3 up=normalize(vec3(0.,1.,0.)*uPose-d*dot(vec3(0.,1.,0.)*uPose,d));
  c*=smoothstep(uLid*1.9,uLid*1.9-.16-.3*uLid,abs(dot(p,up)))*step(.02,uLid);
  vec3 far=d+p*.35/(b*b+.12); vec2 g=vec2(atan(far.x,far.z),far.y/length(far.xz+1e-4))*7.;
  c+=mix(vec3(.55,.80,1.),vec3(1.,.25,.15),red)*(specks(g,.30)*.75+specks(g*2.1+3.,.30)*.35)*step(R,b);
  return c;
}

vec3 daySide(vec3 V,vec3 N){
  vec2 uv=vec2(dot(vLoc,TU[vFace]),dot(vLoc,TV[vFace]));
  float climb=smoothstep(-.35,.35,uSweep-vPos.y),red=uRed*(1.-climb),hub=length(vIn);
  vec3 d=normalize(-V*uPose);
  float e=.09,s0=skin(vIn);
  vec3 g=uPose*((vec3(skin(vIn+vec3(e,0.,0.)),skin(vIn+vec3(0.,e,0.)),skin(vIn+vec3(0.,0.,e)))-s0)/e);
  vec3 G=normalize(N-(g-N*dot(g,N))*(.95+.55*red+.35*uSurge));
  vec3 c=wet(G,V);
  // red forces its way out through the skin while there is no power
  float f=red>.001?flow(vIn):0.,vein=pow(clamp(1.-abs(f-.5)*10.,0.,1.),2.);
  float fire=.10+1.2*smoothstep(.48,.66,f)+1.5*vein+(.3+1.2*uSurge)*pow(.5+.5*sin(hub*2.7-uTime*4.6),4.)+1.4*exp(-sq((vIn.y-mix(-2.6,1.1,uSurge))*1.5))*uSurge;
  vec3 blood=vec3(1.25,.010,.006)*red*uHeat*min(fire,3.);
  float seam=max(abs(uv.x),abs(uv.y));
  bool shown=dot(vHome,NO[vFace])>.5;
  if(!shown){ c=c*.55+blood*(.10+.9*exp(-hub*hub*.8))+vec3(.02,.09,.34)*exp(-hub*hub*1.1)*(1.-red)*(.5+uFlash); return c; }
  c+=blood*(.05+.95*smoothstep(.418,.487,seam)+.30*vein);
  c+=vec3(.020,.085,.30)*smoothstep(.43,.487,seam)*exp(-max(hub-1.25,0.)*1.5)*(1.-red)*(.25+uFlash);
  // two sides are windows. The ink creeps over their edges and draws back again
  bool window=vFace==0||vFace==2,amethyst=vFace==1||vFace==4;
  float sd=square(uv,TILE,ROUND)+(s0-.46)*.46-.012;
  if(window){
    float open=smoothstep(.016,-.016,sd);
    vec3 w=within(vIn,d,red)*(1.+uFlash*.5)+blood*.16*vein;
    w+=uMirror*(1.-red)*vec3(.030,.125,.470)*(.35+.9*exp(-dot(uv,uv)*9.))*(1.+uFlash*.5);
    w*=mix(.22+.78*uLit,1.,red);                 // it dims while nobody knows how things are
    w+=wet(normalize(mix(N,G,.15)),V)*.10;
    c=mix(c,w,open);
    c+=(mix(vec3(.10,.30,.90),vec3(1.,.05,.03)*1.4,red)*.50)*exp(-sq(sd*95.)); // a thread of light where the ink ends
  } else {
    // the other four are the thing itself: thicker, smoother, more of a mirror
    float pad=smoothstep(.02,-.05,sd);
    vec3 H=normalize(mix(G,N,.25*pad));
    vec3 deep=vec3(.0004,.0009,.0030);
    if(amethyst){ // and two of those have smoke and stars under the skin
      vec3 view=vec3(dot(V,vTu),dot(V,vTv),max(dot(V,normalize(cross(vTu,vTv))),.22)); vec2 d1,d2,c2=uv/TILE; float seed,gas,wisp,dust,n3;
      clouds(uv,view.xy/view.z*1.5,d1,d2,seed,gas,wisp,dust,n3);
      float pool=.22+1.05*exp(-dot(c2-vec2(0.,-.10),c2-vec2(0.,-.10))*1.7),lit=(1.-.94*red)*(.25+.75*uLit);
      deep=uTone[1]*(.10+1.6*wisp)*(1.-.72*dust)*pool+vec3(.34,.15,.85)*gas*gas*gas*smoothstep(.45,.85,n3)*(1.-dust)*.20*pool;
      deep+=vec3(.80,.70,1.)*(specks(d2*5.2+seed*9.,.30)*.55+specks(d2*11.+seed*3.,.34)*.30)*(1.-.6*dust);
      deep*=lit*(1.+uFlash*.6)*(1.+4.5*uMirror);       // milk swallows most of it, so the copy in the water glows more
      c+=vec3(.36,.11,.86)*(.42+.5*uMirror)*lit*exp(-sq(sd*95.));   // and the same thread of light around them as the windows
    }
    c=mix(c,wet(H,V)*(amethyst?.75:1.15)+deep+blood*(.10+.5*vein),pad);
  }
  return c;
}

void main(){
  if(vPos.y<0.) discard; // under water
  vec3 V=normalize(vEye),N=normalize(vNor),c=vec3(0.);
  float light=day(gl_FragCoord.xy);
  if(light<1.) c=nightSide(V,N);
  if(light>0.) c=mix(c,daySide(V,N),light);
  frag=vec4(c,1.)*mix(1.,exp(-vPos.y*mix(2.6,1.2,light))*uRed,uFade);
}`;

/** Threads of ink that hold the pieces together, tear when a layer turns, and feel around in the air. Only by day. */
export const STRANDS = 128, STRAND = 36; // how many, and how many points each has
export const strandV = common + `
uniform mat3 uPose;
uniform vec3 uAt;
uniform vec4 uLayer;  // the axis that is turning, and how far each of its three layers is
uniform float uTime,uGrow,uWild;
out vec3 vPos,vSide,vFront; out float vW;
const vec3 NO[6]=vec3[6](vec3(1,0,0),vec3(-1,0,0),vec3(0,1,0),vec3(0,-1,0),vec3(0,0,1),vec3(0,0,-1));
const vec3 TU[6]=vec3[6](vec3(0,0,-1),vec3(0,0,1),vec3(1,0,0),vec3(1,0,0),vec3(1,0,0),vec3(-1,0,0));
const vec3 TV[6]=vec3[6](vec3(0,1,0),vec3(0,1,0),vec3(0,0,-1),vec3(0,0,1),vec3(0,1,0),vec3(0,1,0));
mat3 about(int k,float a){float c=cos(a),s=sin(a);return k==0?mat3(1.,0.,0.,0.,c,s,0.,-s,c):k==1?mat3(c,0.,-s,0.,1.,0.,s,0.,c):mat3(c,s,0.,-s,c,0.,0.,0.,1.);}
mat3 layer(vec3 p){int k=int(uLayer.x+.5);float l=p[k];return about(k,l<-.5?uLayer.y:l>.5?uLayer.w:uLayer.z);}
float i,a,b,c,d;
vec3 n,u,v,A; bool bridge; float across;
vec3 along(float s){
  if(bridge){ // from one tile to its neighbour, in a little arch
    vec3 w=(across>.5?u:v)*(.16+.16*c),P=layer(A-w)*(A-w),Q=layer(A+w)*(A+w);
    vec3 up=normalize(layer(A-w)*n+layer(A+w)*n);
    float rise=(.03+.11*d)*(1.+.25*sin(uTime*1.3+a*9.));
    return mix(P,Q,s)+up*rise*4.*s*(1.-s)+up*.05*uWild*sin(uTime*21.+a*40.+s*5.)*s*(1.-s)*4.;
  }
  mat3 m=layer(A);
  float beat=max(0.,sin(uTime*mix(.45,1.15,b)*(1.+uWild)+c*6.283)),L=mix(.26,1.15,a*a)*(.26+.74*beat*beat)*(.74+.70*uWild);
  vec2 sway=vec2(sin(uTime*(1.9+uWild*3.)+s*3.4+a*9.),cos(uTime*(1.5+uWild*2.6)+s*2.8+b*7.))*s*s*L*(.42+.45*uWild);
  return m*(A+n*L*(s-.12*s*s)+u*sway.x+v*sway.y);
}
void main(){
  i=float(gl_InstanceID); a=h11(i*1.73+.31); b=h11(i*2.91+1.13); c=h11(i*4.37+2.71); d=h11(i*6.13+3.37);
  int side=int(h11(i*8.9+.77)*5.999); n=NO[side]; u=TU[side]; v=TV[side];
  bridge=gl_InstanceID<56; across=h11(i*3.3+5.);
  vec2 p=(vec2(b,c)*2.-1.)*1.36;
  if(across>.5) p.x=(p.x<0.?-.5:.5)+(d-.5)*.06; else p.y=(p.y<0.?-.5:.5)+(d-.5)*.06;   // at a gap between two tiles
  if(!bridge&&d>.22){ if(across>.5) p.x=p.x<0.?-1.43:1.43; else p.y=p.y<0.?-1.43:1.43; } // or at an edge of the cube
  A=n*1.455+u*p.x+v*p.y;
  float s=float(gl_VertexID>>1)/float(${36 / 2 - 1}); vW=float(gl_VertexID&1)*2.-1.;
  vec3 P=along(s),T=along(min(s+.03,1.))-along(max(s-.03,0.));
  float thick;
  if(bridge){
    float stretch=length(along(1.)-along(0.))/((.16+.16*c)*2.),hold=smoothstep(2.5,1.5,stretch)*uGrow;
    thick=(.013+.026*pow(abs(2.*s-1.),1.5))*mix(.5,1.7,d*d)*hold/max(1.,stretch);
  } else thick=(.058*pow(1.-s,.72)+.085*exp(-s*10.))*mix(.50,1.45,c*c);
  vPos=uAt+uPose*P; T=normalize(uPose*T+1e-5);
  vec3 eye=normalize(uCam-vPos);
  vec3 across1=cross(T,eye); thick*=smoothstep(.10,.55,length(across1)); // seen from its tip, a thread is only a dot
  vSide=normalize(across1+1e-5); vFront=normalize(cross(vSide,T)); if(dot(vFront,eye)<0.) vFront=-vFront;
  vPos+=vSide*vW*thick;
  gl_Position=place(vPos);
}`;

export const strandF = common + room + `
uniform float uRed,uHeat,uSurge,uTime;
in vec3 vPos,vSide,vFront; in float vW;
out vec4 frag;
void main(){
  if(vPos.y<0.||day(gl_FragCoord.xy)<.5) discard;
  vec3 N=normalize(vSide*vW+vFront*sqrt(max(1.-vW*vW,0.)));
  frag=vec4(wet(N,normalize(uCam-vPos))+vec3(.55,.004,.002)*uRed*uHeat*(.15+.9*uSurge)*(.5+.5*sin(vPos.y*9.-uTime*7.)),1.);
}`;



/** Code falling through the air, in front of the cube and behind it. */
export const rainV = common + `
uniform float uFall,uSpeed,uSeen,uWide,uAlive;
uniform vec3 uAt;
uniform vec4 uQuiet; // where the words are: from and to, across and up the page
out vec2 vUv; flat out vec4 vD; flat out vec2 vN;
void main(){
  float i=float(gl_InstanceID);
  float a=h11(i*1.31+.7),b=h11(i*2.17+3.1),c=h11(i*3.77+8.3),d=h11(i*5.19+1.9);
  float far=mix(2.2,24.,pow(a,.72));
  float sp=mix(6.5,9.,d),n=floor(mix(4.,11.,h11(i*9.1))),w=.086*(.8+.4*c),hgt=n*w*1.12;
  float wide=uWide*far*.5+1.;
  vec3 p=vec3(uCam.x+(b*2.-1.)*wide,mod(c*14.-uFall*sp,14.)-.4,uCam.z-far);
  vec2 k=vec2(gl_VertexID&1,gl_VertexID>>1);
  vUv=k;
  if(uAlive>.5){ // nothing falls: it comes from everywhere, in curves, faster and faster
    float life=fract(c+uFall*mix(.030,.062,d)),R=mix(6.2,1.0,pow(life,.62)),turn=a*6.283+5.2/(.9+R*.55);
    vec3 e1=normalize(vec3(h11(i*3.1)-.5,(h11(i*4.7)-.5)*.7,h11(i*5.9)-.5)),e2=normalize(cross(e1,vec3(h11(i*7.7)-.5,.9,h11(i*8.3)-.5)));
    vec3 P=uAt+(e1*cos(turn)+e2*sin(turn))*R,Q=uAt+(e1*cos(turn+.05)+e2*sin(turn+.05))*(R-.07),T=normalize(Q-P),S=normalize(cross(T,uCam-P));
    float len=mix(.10,.75,life*life);
    p=P+T*(k.y-.5)*len+S*(k.x-.5)*.030;
    far=max(uCam.z-P.z,.5); n=1.; hgt=0.; w=.05;
    vD.x=smoothstep(0.,.14,life)*smoothstep(1.,.90,life);
  } else { p.xy+=vec2((k.x-.5)*w,k.y*hgt); vD.x=0.; }
  float taken=vD.x;
  gl_Position=place(p);
  vec2 s=gl_Position.xy/gl_Position.w*.5+.5;
  float quiet=mix(.10,1.,smoothstep(uQuiet.x,uQuiet.y,s.x))*mix(.12,1.,smoothstep(uQuiet.z,uQuiet.w,s.y));
  float close=smoothstep(5.,2.2,far),water=smoothstep(-.05,.35,p.y-k.y*hgt);
  float size=w/far/uLens.z*uRes.y;
  if(uAlive>.5){ vD=vec4(i,taken*quiet*smoothstep(-.02,.25,p.y),0.,uSpeed); vN=vec2(1.,0.); return; }
  vD=vec4(i,uSeen*quiet*water*mix(1.,.24,close)*mix(1.,.42,smoothstep(7.,24.,far)),max(close*2.6,log2(max(1.,64./size))-.15),uSpeed);
  vN=vec2(n,close);
}`;

export const rainF = common + `
uniform sampler2D uGlyphs;
uniform float uAlive,uFire;
in vec2 vUv; flat in vec4 vD; flat in vec2 vN;
out vec4 frag;
void main(){
  float light=day(gl_FragCoord.xy);
  if(uAlive>.5){ // this one takes light away
    float line=exp(-sq((vUv.x-.5)*5.2))*smoothstep(0.,.55,vUv.y)*smoothstep(1.,.93,vUv.y);
    frag=vec4(mix(vec3(.94,.88,.78),vec3(.42,.95,.96),uFire)*line*vD.y*.62*light,0.); return;
  }
  if(light>.98) discard;
  float st=smoothstep(.03,.40,abs(vD.w)),y=(vD.w<0.?1.-vUv.y:vUv.y)*vN.x,i=floor(y);
  float g=floor(h21(vec2(vD.x*1.7,i))*64.);
  vec2 cell=vec2(mod(g,8.),floor(g/8.));
  float fy=vD.w<0.?fract(y):1.-fract(y);
  float ink=textureLod(uGlyphs,(cell+vec2(vUv.x,fy)*.94+.03)/8.,vD.z).r;
  float trail=pow(max(1.-i/vN.x,0.),1.5),u=clamp(vD.w<0.?1.-vUv.y:vUv.y,0.,1.);
  float line=exp(-sq((vUv.x-.5)*mix(11.,6.,vN.y)))*smoothstep(0.,.10,u)*pow(1.-u,1.4);
  vec3 code=mix(vec3(.10,.72,.46)*trail,vec3(.75,1.2,1.),i<.5?1.:0.)*ink;
  frag=vec4(mix(code*.95,vec3(.42,.78,.66)*line*.30,st)*vD.y*(1.-light),0.);
}`;

/** Light bleeding into the wet air: shrink it five times, then add the sizes back together. */
export const down = `#version 300 es
precision highp float;
precision highp sampler2D;
uniform sampler2D uTex; uniform vec2 uPx; uniform float uFirst; out vec4 frag;
void main(){
  vec2 u=gl_FragCoord.xy*2.*uPx; vec3 c=texture(uTex,u).rgb*4.;
  for(int i=0;i<4;i++){vec2 o=vec2(i&1,i>>1)*2.-1.;c+=texture(uTex,u+o*uPx).rgb;}
  c/=8.;
  if(uFirst>.5){float l=max(c.r,max(c.g,c.b));c*=smoothstep(.16,.95,l);c=min(c,vec3(6.));}
  frag=vec4(c,1.);
}`;

export const up = `#version 300 es
precision highp float;
precision highp sampler2D;
uniform sampler2D uTex; uniform vec2 uPx; out vec4 frag;
void main(){
  vec2 u=gl_FragCoord.xy*.5*uPx; vec3 c=vec3(0.);
  for(int i=0;i<4;i++){vec2 o=vec2(i&1,i>>1)*2.-1.;c+=texture(uTex,u+o*uPx*.5).rgb*2.;c+=texture(uTex,u+(i<2?vec2(o.x,0.):vec2(0.,float(i)*2.-5.))*uPx).rgb;}
  frag=vec4(c/12.,1.);
}`;

export const finish = common + `
uniform sampler2D uTex,uBloom;
uniform float uTime,uShade,uDim,uVeil; // by day: how far the quiet parts of the page turn into paper
uniform vec4 uQuiet,uLabel[8];
uniform vec4 uTear; // where the cube is on the page, its size, and how strong the fault is
uniform int uLabels;
out vec4 frag;
void main(){
  vec2 u=gl_FragCoord.xy/uRes,at=u; float split=0.;
  if(uTear.w>.01){ // for a blink, strips of the picture slide sideways and red comes apart from blue
    vec2 e=(u-uTear.xy)*vec2(uRes.x/uRes.y,1.)/uTear.z;
    float here=smoothstep(1.35,.6,length(e))*uTear.w,tick=floor(uTime*19.);
    float wide=floor(u.y*15.+h11(tick)*4.),fine=floor(u.y*uRes.y/max(2.,uRes.y*.006));
    float a=h21(vec2(wide,tick)),b=h21(vec2(fine,tick+9.));
    at.x+=(step(.62,a)*(h21(vec2(wide+3.,tick))-.5)*.075+step(.86,b)*(h21(vec2(fine,tick+4.))-.5)*.05)*here;
    split=.0042*here*(.4+a);
  }
  vec3 c=texture(uTex,at).rgb;
  if(split>.0002){ c.r=texture(uTex,at+vec2(split,0.)).r; c.b=texture(uTex,at-vec2(split,0.)).b; }
  float light=day(gl_FragCoord.xy),shade=0.,calm=smoothstep(uQuiet.x-.16,uQuiet.y+.05,u.x)*smoothstep(uQuiet.z-.02,uQuiet.w+.05,u.y);
  for(int i=0;i<uLabels;i++){vec2 e=max(abs(gl_FragCoord.xy-uLabel[i].xy)-uLabel[i].zw,0.)/(uRes.y*.052);shade=max(shade,exp(-dot(e,e)));}
  vec3 bright=pow(clamp(c,0.,1.),vec3(1./2.2));       // white stays white, black stays black
  bright=mix(bright,mix(vec3(1.),vec3(.957,.944,.947),uDim),max(uShade*1.15*shade,(1.-calm)*uVeil));
  c+=texture(uBloom,at).rgb*.80;
  vec2 v=(u-vec2(.5,.52))*vec2(1.,.9); c*=1.-dot(v,v)*.75;
  c*=mix(.62,1.,smoothstep(uQuiet.x-.16,uQuiet.y+.05,u.x))*mix(.07,1.,smoothstep(uQuiet.z-.02,uQuiet.w+.05,u.y));
  c*=1.-uShade*shade;
  c*=2.05; c=(c*(2.2*c+.03))/(c*(2.*c+.62)+.14);
  c=pow(clamp(c,0.,1.),vec3(1./2.2));
  c*=mix(1.,.31/max(.31,max(c.r,max(c.g,c.b))),shade); // a star or the edge of the planet is never as bright as the words over it
  c=mix(c,bright,light);
  c=mix(c,vec3(.80,.97,1.),2.2*light*(1.-light));     // the edge of the light while it spreads
  c+=(h21(gl_FragCoord.xy+fract(uTime)*91.)-.5)*mix(.013,.006,light);
  frag=vec4(c,1.);
}`;
