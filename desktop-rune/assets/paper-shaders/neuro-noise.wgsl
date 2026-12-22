// Derived from Paper Shaders (Apache-2.0), Lost Coast Labs, Inc.
// Upstream 6a745ab08e96aadab785e52923bab84d41a5f9fe, packages/shaders/src/shaders/neuro-noise.ts.
// Translated by Naga; Bud ink palette, sizing, clock, and noise sampler adapted.
struct FragmentOutput {
    fragColor: vec4<f32>,
}

const u_colorFront: vec4<f32> = vec4(1f);
const u_colorMid: vec4<f32> = vec4<f32>(1f, 1f, 1f, 0.55f);
const u_colorBack: vec4<f32> = vec4(0f);
const u_brightness: f32 = 0.28f;
const u_contrast: f32 = 0.15f;

var<private> bud_uv_1: vec2<f32>;
var<private> bud_size_1: vec2<f32>;
var<private> bud_time_1: f32;
var<private> u_time: f32;
var<private> v_patternUV: vec2<f32>;
var<private> fragColor: vec4<f32>;

fn bud_noise(p: vec2<f32>) -> vec4<f32> {
    var p_1: vec2<f32>;
    var c: vec2<f32>;
    var v: f32;

    p_1 = p;
    let _e5: vec2<f32> = p_1;
    c = floor((fract(_e5) * 128f));
    let _e11: vec2<f32> = c;
    v = dot(_e11, vec2<f32>(12.9898f, 78.233f));
    let _e17: f32 = v;
    let _e24: f32 = v;
    let _e31: f32 = v;
    return vec4<f32>(fract((sin((_e17 + 1.7f)) * 43758.547f)), fract((sin((_e24 + 4.1f)) * 43758.547f)), fract((sin((_e31 + 11.4f)) * 43758.547f)), 1f);
}

fn rotate(uv: vec2<f32>, th: f32) -> vec2<f32> {
    var uv_1: vec2<f32>;
    var th_1: f32;

    uv_1 = uv;
    th_1 = th;
    let _e15: f32 = th_1;
    let _e17: f32 = th_1;
    let _e19: f32 = th_1;
    let _e22: f32 = th_1;
    let _e27: vec2<f32> = uv_1;
    return (mat2x2<f32>(vec2<f32>(cos(_e15), sin(_e17)), vec2<f32>(-(sin(_e19)), cos(_e22))) * _e27);
}

fn neuroShape(uv_2: vec2<f32>, t: f32) -> f32 {
    var uv_3: vec2<f32>;
    var t_1: f32;
    var sine_acc: vec2<f32> = vec2(0f);
    var res: vec2<f32> = vec2(0f);
    var scale: f32 = 8f;
    var j: i32 = 0i;
    var layer: vec2<f32>;

    uv_3 = uv_2;
    t_1 = t;
    loop {
        let _e25: i32 = j;
        if !((_e25 < 15i)) {
            break;
        }
        {
            let _e32: vec2<f32> = uv_3;
            let _e34: vec2<f32> = rotate(_e32, 1f);
            uv_3 = _e34;
            let _e35: vec2<f32> = sine_acc;
            let _e37: vec2<f32> = rotate(_e35, 1f);
            sine_acc = _e37;
            let _e38: vec2<f32> = uv_3;
            let _e39: f32 = scale;
            let _e41: i32 = j;
            let _e45: vec2<f32> = sine_acc;
            let _e47: f32 = t_1;
            layer = ((((_e38 * _e39) + vec2(f32(_e41))) + _e45) - vec2(_e47));
            let _e51: vec2<f32> = sine_acc;
            let _e52: vec2<f32> = layer;
            sine_acc = (_e51 + sin(_e52));
            let _e55: vec2<f32> = res;
            let _e58: vec2<f32> = layer;
            let _e63: f32 = scale;
            res = (_e55 + ((vec2(0.5f) + (0.5f * cos(_e58))) / vec2(_e63)));
            let _e67: f32 = scale;
            scale = (_e67 * 1.2f);
        }
        continuing {
            let _e29: i32 = j;
            j = (_e29 + 1i);
        }
    }
    let _e70: vec2<f32> = res;
    let _e72: vec2<f32> = res;
    return (_e70.x + _e72.y);
}

fn main_1() {
    var centered: vec2<f32>;
    var pattern: vec2<f32>;
    var shape_uv: vec2<f32>;
    var t_2: f32;
    var noise: f32;
    var blend: f32;
    var frontC: vec4<f32> = u_colorFront;
    var midC: vec4<f32> = u_colorMid;
    var blendFront: vec4<f32>;
    var safeNoise: f32;
    var color: vec3<f32>;
    var opacity: f32;
    var bgColor: vec3<f32> = vec3<f32>(0f, 0f, 0f);

    let _e11: vec2<f32> = bud_uv_1;
    let _e15: vec2<f32> = bud_size_1;
    let _e17: vec2<f32> = bud_size_1;
    centered = ((_e11 - vec2(0.5f)) * vec2<f32>((_e15.x / _e17.y), 1f));
    let _e24: vec2<f32> = centered;
    pattern = (_e24 * 12f);
    let _e28: f32 = bud_time_1;
    u_time = (_e28 * 0.12f);
    let _e31: vec2<f32> = pattern;
    v_patternUV = _e31;
    let _e32: vec2<f32> = v_patternUV;
    shape_uv = _e32;
    let _e34: vec2<f32> = shape_uv;
    shape_uv = (_e34 * 0.13f);
    let _e38: f32 = u_time;
    t_2 = (0.5f * _e38);
    let _e41: vec2<f32> = shape_uv;
    let _e42: f32 = t_2;
    let _e43: f32 = neuroShape(_e41, _e42);
    noise = _e43;
    let _e48: f32 = noise;
    let _e50: f32 = noise;
    noise = ((1.28f * _e48) * _e50);
    let _e52: f32 = noise;
    noise = pow(_e52, 1.6f);
    let _e60: f32 = noise;
    noise = min(1.4f, _e60);
    let _e64: f32 = noise;
    blend = smoothstep(0.7f, 1.4f, _e64);
    let _e68: vec4<f32> = frontC;
    let _e70: vec4<f32> = frontC;
    let _e72: vec4<f32> = frontC;
    let _e74: vec3<f32> = (_e70.xyz * _e72.w);
    frontC.x = _e74.x;
    frontC.y = _e74.y;
    frontC.z = _e74.z;
    let _e82: vec4<f32> = midC;
    let _e84: vec4<f32> = midC;
    let _e86: vec4<f32> = midC;
    let _e88: vec3<f32> = (_e84.xyz * _e86.w);
    midC.x = _e88.x;
    midC.y = _e88.y;
    midC.z = _e88.z;
    let _e95: vec4<f32> = midC;
    let _e96: vec4<f32> = frontC;
    let _e97: f32 = blend;
    blendFront = mix(_e95, _e96, vec4(_e97));
    let _e101: f32 = noise;
    safeNoise = max(_e101, 0f);
    let _e105: vec4<f32> = blendFront;
    let _e107: f32 = safeNoise;
    color = (_e105.xyz * _e107);
    let _e110: vec4<f32> = blendFront;
    let _e112: f32 = safeNoise;
    opacity = clamp((_e110.w * _e112), 0f, 1f);
    let _e129: vec3<f32> = color;
    let _e130: vec3<f32> = bgColor;
    let _e132: f32 = opacity;
    color = (_e129 + (_e130 * (1f - _e132)));
    let _e136: f32 = opacity;
    let _e140: f32 = opacity;
    opacity = (_e136 + (0f * (1f - _e140)));
    let _e144: vec3<f32> = color;
    let _e149: vec2<f32> = bud_uv_1;
    let _e150: vec2<f32> = bud_size_1;
    color = (_e144 + vec3((0.00390625f * (fract((sin(dot((0.014f * (_e149 * _e150)), vec2<f32>(12.9898f, 78.233f))) * 43758.547f)) - 0.5f))));
    let _e166: vec3<f32> = color;
    let _e167: f32 = opacity;
    fragColor = vec4<f32>(_e166.x, _e166.y, _e166.z, _e167);
    return;
}

fn paper_effect(bud_uv: vec2<f32>, bud_size: vec2<f32>, bud_time: f32) -> FragmentOutput {
    bud_uv_1 = bud_uv;
    bud_size_1 = bud_size;
    bud_time_1 = bud_time;
    main_1();
    let _e29: vec4<f32> = fragColor;
    return FragmentOutput(_e29);
}

@fragment fn fs_main(in: RuneShaderIn) -> @location(0) vec4<f32> {
    let sample = paper_effect(in.uv, vec2<f32>(640.,360.), u_rune.time).fragColor;
    let opacity = clamp(sample.a, 0., 1.) * rune_param(3u);
    let tint = vec3<f32>(rune_param(0u), rune_param(1u), rune_param(2u));
    if (u_rune.srgb_blend != 0u) {
        return vec4<f32>(rune_linear_to_srgb(tint) * opacity, opacity);
    }
    return vec4<f32>(tint * opacity, opacity);
}
