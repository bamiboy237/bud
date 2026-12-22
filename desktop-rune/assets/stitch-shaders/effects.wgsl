// Native adaptation of the four user-approved Stitch HTML studies.
// Uniforms: mode, dark, reduce, intensity, speaking, palette, pointer x/y,
// ink, canvas, primary, accent, warm shade, specular shade.
const BAYER: array<f32,64> = array<f32,64>(
    0.,32.,8.,40.,2.,34.,10.,42.,48.,16.,56.,24.,50.,18.,58.,26.,
    12.,44.,4.,36.,14.,46.,6.,38.,60.,28.,52.,20.,62.,30.,54.,22.,
    3.,35.,11.,43.,1.,33.,9.,41.,51.,19.,59.,27.,49.,17.,57.,25.,
    15.,47.,7.,39.,13.,45.,5.,37.,63.,31.,55.,23.,61.,29.,53.,21.
);
fn rgb(r:f32,g:f32,b:f32)->vec3<f32>{return vec3<f32>(r,g,b)/255.;}
fn color_at(i:u32)->vec3<f32>{
    return rune_linear_to_srgb(vec3<f32>(rune_param(i),rune_param(i+1u),rune_param(i+2u)));
}
fn over(a:vec4<f32>, b:vec4<f32>)->vec4<f32>{
    let opacity=b.a+a.a*(1.-b.a);
    if opacity <= 0. {return vec4<f32>(0.);}
    return vec4<f32>((b.rgb*b.a+a.rgb*a.a*(1.-b.a))/opacity,opacity);
}
fn drift(uv:vec2<f32>,size:vec2<f32>,phase:f32,dark:bool)->vec4<f32>{
    let dim=max(vec2<f32>(1.),floor(size*0.5));
    let cell=vec2<u32>(floor(clamp(uv,vec2<f32>(0.),vec2<f32>(0.999999))*dim));
    let p=vec2<f32>(cell)/dim;
    let x=p.x;let y=p.y;let cx=x-.5;let cy=y-.52;
    let a=sin(x*4.2+phase*.55+cos(y*3.1-phase*.35));
    let b=cos(y*5.-phase*.42+sin(x*2.8+phase*.28));
    let c=sin((x+y)*3.4+phase*.3);
    let mask=clamp((sqrt(cx*cx*1.15+cy*cy*1.45)-.14)/.44,0.,1.);
    let field=(a*.45+b*.35+c*.2)*.5+.5;
    let threshold=(BAYER[(cell.y&7u)*8u+(cell.x&7u)]+.5)/64.;
    let lit=field*(.12+.88*mask*mask)*.62>threshold;
    let base=color_at(12u);
    let neutral=select(color_at(36u),color_at(32u),dark);
    let ink=select(neutral,rgb(168.,164.,152.),rune_param(5u)==0.);
    let fg=select(ink,rgb(94.,92.,82.),dark && rune_param(5u)==0.);
    return vec4<f32>(mix(base,fg,select(0.,select(.34,.38,dark),lit)),1.);
}
fn glass(uv:vec2<f32>,phase:f32,dark:bool,point:vec2<f32>)->vec4<f32>{
    let studio=rune_param(5u)==0.;
    let base=select(color_at(12u),select(rgb(249.,245.,237.),rgb(20.,19.,16.),dark),studio);
    let warm=select(color_at(24u),select(rgb(231.,224.,206.),rgb(48.,45.,36.),dark),studio);
    let spec=select(color_at(28u),select(rgb(255.,253.,248.),rgb(185.,182.,164.),dark),studio);
    let bronze=select(color_at(20u),select(rgb(194.,168.,120.),rgb(115.,98.,68.),dark),studio);
    let angle=uv.x*18.*6.28318530718;let normal=sin(angle);
    let crest=pow(max(0.,cos(angle)),4.);
    let p=vec2<f32>(uv.x+normal*.025,uv.y+sin(uv.y*2.5+phase*.4)*.01)-point;
    let c1=exp(-(p.x*p.x*3.2+p.y*p.y*2.2));
    let c2=.5+.5*sin((uv.x+normal*.025)*3.6-(uv.y+sin(uv.y*2.5+phase*.4)*.01)*2.4+phase*.65+normal*.6);
    let warm_mix=min(1.,c1*.55+c2*.28);let spec_mix=crest*select(.42,.14,dark)*(.55+.45*c1);
    let bronze_mix=c1*crest*select(.22,.18,dark);let r=mix(base,warm,warm_mix);
    let result=(r+(spec-r)*spec_mix+(bronze-r)*bronze_mix)*(1.-max(0.,-normal)*select(.05,.16,dark));
    return vec4<f32>(clamp(result,vec3<f32>(0.),vec3<f32>(1.)),1.);
}
fn horizon(uv:vec2<f32>,size:vec2<f32>,phase:f32,amp:f32,dark:bool,reduced:bool)->vec4<f32>{
    let studio=rune_param(5u)==0.;
    let olive=select(color_at(16u),select(rgb(94.,104.,71.),rgb(200.,199.,183.),dark),studio);
    let bronze=select(color_at(20u),select(rgb(194.,168.,120.),rgb(140.,111.,66.),dark),studio);
    let second=select(color_at(20u),select(rgb(140.,111.,66.),rgb(233.,229.,218.),dark),studio);
    let p=uv*size;
    if reduced{return vec4<f32>(olive,select(0.,.14*amp,p.y>=size.y-2.));}
    let c1=vec2<f32>(size.x*(.5+.32*sin(phase*.9)),size.y+6.);
    let c2=vec2<f32>(size.x*(.5+.28*cos(phase*.62+1.1)),size.y+8.);
    let r1=clamp((distance(c1,p)-4.)/max(1.,size.x*.48-4.),0.,1.);
    let r2=clamp((distance(c2,p)-2.)/max(1.,size.x*.36-2.),0.,1.);
    let a1=select(mix(select(.12,.10,dark),0.,(r1-.5)*2.),mix(select(.16,.20,dark),select(.12,.10,dark),r1*2.),r1<=.5);
    let a2=mix(select(.12,.14,dark),0.,r2);
    let blend1=vec4<f32>(mix(olive,bronze,min(1.,r1*2.)),a1*amp);
    let blend2=vec4<f32>(second,a2*amp);
    let seam=select(0.,(1.-abs(uv.x*2.-1.))*(.28+.14*sin(phase*1.4))*amp,p.y>=size.y-2.);
    return over(over(blend1,blend2),vec4<f32>(olive,seam));
}
fn voice(uv:vec2<f32>,size:vec2<f32>,t:f32,amp:f32,speaking:bool,reduced:bool)->vec4<f32>{
    let p=uv*size;let step=vec2<f32>(size.x*.84/37.,size.y*.72/14.);
    let colf=(p.x-size.x*.08)/step.x;let rowf=(p.y-size.y*.14)/step.y;
    var result=vec4<f32>(0.);
    let freq=select(3.2,5.2,speaking);let speed=select(1.9,3.8,speaking);
    let base=color_at(16u);let accent=select(color_at(8u),rgb(94.,104.,71.),rune_param(5u)==0. && rune_param(1u)<.5);
    for(var i:i32=-1;i<=1;i++){
        for(var j:i32=-3;j<=3;j++){
            let c=round(colf)+f32(i);let r=round(rowf)+f32(j);
            if c<0.||c>37.||r<0.||r>14.{continue;}
            let x=c/37.*2.-1.;let y=r/14.*2.-1.;
            let radial=exp(-(x*x*1.4+y*y*1.8));
            let wave=select(sin(x*freq-t*speed)*.55+cos(x*(freq*.6)+y*2.5+t*(speed*.7))*.45,0.,reduced||amp<=.01);
            let disp=wave*amp*radial*size.y*.085;
            let energy=select(max(0.,(.35+.65*(wave*.5+.5))*amp*radial),radial*.25,reduced);
            let pos=vec2<f32>(size.x*.08+c*step.x,size.y*.14+r*step.y+disp);
            let radius=max(1.,(1.6+energy*3.4)*size.x/540.);
            let d=distance(pos,p);let coverage=1.-smoothstep(radius-.5,radius+.5,d);
            let a=coverage*min(select(.85,.95,energy>.45),.16+energy*.78);
            result=over(result,vec4<f32>(select(base,accent,energy>.45),a));
        }
    }return result;
}
@fragment fn fs_main(in:RuneShaderIn)->@location(0) vec4<f32>{
    let mode=u32(rune_param(0u));let dark=rune_param(1u)>0.5;let reduce=rune_param(2u)>0.5;
    let amplitude=clamp(rune_param(3u),0.,1.);let speaking=rune_param(4u)>.5;
    let t=select(u_rune.time,0.,reduce);
    let size=max(vec2<f32>(1.),u_rune.size);
    var result=vec4<f32>(0.);
    switch mode{
      case 0u:{result=drift(in.uv,size,select(1.4+t*.04,0.,reduce),dark);}
      case 1u:{result=glass(in.uv,t,dark,vec2<f32>(rune_param(6u),rune_param(7u)));}
      case 2u:{result=horizon(in.uv,size,t*select(.9,1.35,amplitude>.8),amplitude,dark,reduce);}
      default:{result=voice(in.uv,size,t,amplitude,speaking,reduce);}
    }
    return rune_from_srgb(result);
}
