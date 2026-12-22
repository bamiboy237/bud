from pathlib import Path
import re, subprocess, sys
source=Path(sys.argv[1])
out=Path(sys.argv[2]); out.mkdir(parents=True,exist_ok=True)
compiler=sys.argv[3]
utils=dict(re.findall(r'export const (\w+) = `([\s\S]*?)`;', (source/'shader-utils.ts').read_text()))
default={
    'u_time':'bud_time * 0.12','u_resolution':'bud_size','u_pixelRatio':'1.',
    'u_originX':'.5','u_originY':'.5','u_worldWidth':'0.','u_worldHeight':'0.','u_fit':'0.','u_scale':'1.','u_rotation':'0.',
    'u_offsetX':'0.','u_offsetY':'0.','u_colorFront':'vec4(1.)','u_colorBack':'vec4(0.)',
    'u_colorsCount':'3.','u_colorMid':'vec4(1.,1.,1.,.55)',
}
# The alpha palette is a scalar ink mask painted in Bud's theme. Values below tune the published effects.
presets={
 'dithering': (5., {'u_shape':'1.','u_type':'4.','u_pxSize':'3.','u_scale':'.32'}),
 'grain-gradient': (5., {'u_shape':'1.','u_softness':'.66','u_intensity':'.65','u_noise':'.44','u_scale':'1.'}),
 'neuro-noise': (12., {'u_brightness':'.28','u_contrast':'.15'}),
 'warp': (7., {'u_proportion':'.45','u_softness':'.53','u_shape':'1.','u_shapeScale':'.8','u_distortion':'.22','u_swirl':'.8','u_swirlIterations':'8.'}),
 'waves': (2.7, {'u_shape':'2.25','u_frequency':'.58','u_amplitude':'.4','u_spacing':'.6','u_proportion':'.2','u_softness':'.07'}),
 'dot-orbit': (10., {'u_size':'.52','u_sizeRange':'.2','u_spreading':'.48','u_stepsPerColor':'2.'}),
 'mesh-gradient': (1., {'u_distortion':'.46','u_swirl':'.64','u_grainMixer':'.1','u_grainOverlay':'0.'}),
 'voronoi': (7., {'u_distortion':'.38','u_gap':'.018','u_glow':'.4','u_scale':'1.','u_stepsPerColor':'2.','u_colorGlow':'vec4(1.,1.,1.,.20)','u_colorGap':'vec4(1.,1.,1.,.8)'}),
}
palettes={
 'grain-gradient':[0.25,.55,1.],
 'warp':[.10,.85,.15],
 'dot-orbit':[.6,.8,1.],
 'mesh-gradient':[.05,.85,.3],
 'voronoi':[.06,.18,.32],
}
sizes={'v_objectBoxSize':'bud_size','v_patternBoxSize':'bud_size','v_objectUV':'centered','v_patternUV':'pattern'}
noise='''// Rune has no spare shader texture slot. Use a stable procedural random texture lookup.
vec4 bud_noise(vec2 p) {
  vec2 c = floor(fract(p) * 128.);
  float v = dot(c, vec2(12.9898, 78.233));
  return vec4(fract(sin(v + 1.7) * 43758.5453), fract(sin(v + 4.1) * 43758.5453), fract(sin(v + 11.4) * 43758.5453), 1.);
}
'''
for name,(freq,overrides) in presets.items():
    original=(source/'shaders'/f'{name}.ts').read_text()
    fragment = re.search(r'FragmentShader: string = `([\s\S]*?)`;', original)
    if fragment is None:
        raise ValueError(f'{name}: missing fragment shader')
    shader = fragment[1]
    colors = re.search(r'maxColorCount: (\d+)', original)
    def expand(match: re.Match[str]) -> str:
        key = match[1]
        if key.endswith('Meta'):
            if colors is None:
                raise ValueError(f'{name}: missing maxColorCount')
            return colors[1]
        return utils[key]
    shader = re.sub(r'\$\{\s*(\w+)(?:\.maxColorCount)?\s*\}', expand, shader)
    shader=re.sub(r'^#version.*$', '#version 450', shader, flags=re.M)
    shader=re.sub(r'^precision .*?;\s*','',shader,flags=re.M)
    shader=re.sub(r'\b(?:mediump|lowp|highp)\s+', '',shader)
    shader=shader.replace('texture(u_noiseTexture,','bud_noise(')
    shader=shader.replace('gl_FragCoord.xy','(bud_uv * bud_size)')
    params={**default,**overrides}
    setup=[]
    def uniform(m):
        typ,key,count=m[1],m[2],m[3]
        if typ=='sampler2D': return ''
        if count:
            assert key=='u_colors'
            vals=palettes[name]+[0.]*(int(count)-len(palettes[name]))
            return f'const vec4 {key}[{count}] = vec4[{count}]('+','.join(f'vec4(1.,1.,1.,{float(a)})' for a in vals)+');'
        expr=params[key]
        if expr.startswith('bud_'):
            setup.append(f'{key} = {expr};')
            return f'{typ} {key};'
        return f'const {typ} {key} = {expr};'
    shader=re.sub(r'uniform\s+(\w+)\s+(\w+)(?:\[(\d+)\])?;',uniform,shader)
    def varying(m):
        key=m[1]; setup.append(f'{key} = {sizes[key]};'); return f'vec2 {key};'
    shader=re.sub(r'^in vec2 (\w+);',varying,shader,flags=re.M)
    shader=shader.replace('out vec4 fragColor;','layout(location=0) out vec4 fragColor;')
    shader=shader.replace('#version 450','#version 450\nlayout(location=0) in vec2 bud_uv;\nlayout(location=1) in vec2 bud_size;\nlayout(location=2) in float bud_time;\n'+noise)
    shader=shader.replace('void main() {','void main() {\n vec2 centered = (bud_uv - .5) * vec2(bud_size.x/bud_size.y, 1.);\n vec2 pattern = centered * '+str(float(freq))+';\n '+'\n '.join(setup))
    glsl=out/f'{name}.glsl'; glsl.write_text(shader)
    run=subprocess.run([compiler,str(glsl)],capture_output=True,text=True)
    if run.returncode: print(name,run.stderr); continue
    (out/f'{name}.raw.wgsl').write_text(run.stdout)
    print(name, 'translated', len(run.stdout))
    raw=run.stdout
    raw=re.sub(r'@location\(0\) fragColor:', 'fragColor:', raw, count=1)
    raw=re.sub(r'@fragment\s*\nfn main\(@location\(0\) bud_uv: vec2<f32>, @location\(1\) bud_size: vec2<f32>, @location\(2\) bud_time: f32\)', 'fn paper_effect(bud_uv: vec2<f32>, bud_size: vec2<f32>, bud_time: f32)',raw)
    assert 'fn paper_effect' in raw
    adapter='''
@fragment fn fs_main(in: RuneShaderIn) -> @location(0) vec4<f32> {
    let sample = paper_effect(in.uv, vec2<f32>(640.,360.), u_rune.time).fragColor;
    let opacity = clamp(sample.a, 0., 1.) * rune_param(3u);
    let tint = vec3<f32>(rune_param(0u), rune_param(1u), rune_param(2u));
    if (u_rune.srgb_blend != 0u) {
        return vec4<f32>(rune_linear_to_srgb(tint) * opacity, opacity);
    }
    return vec4<f32>(tint * opacity, opacity);
}
'''
    license='// Derived from Paper Shaders (Apache-2.0), Lost Coast Labs, Inc.\n// Upstream 6a745ab08e96aadab785e52923bab84d41a5f9fe, packages/shaders/src/shaders/'+name+'.ts.\n// Translated by Naga; Bud ink palette, sizing, clock, and noise sampler adapted.\n'
    (out/f'{name}.wgsl').write_text('\n'.join(line.rstrip() for line in (license+raw+adapter).splitlines())+'\n')
