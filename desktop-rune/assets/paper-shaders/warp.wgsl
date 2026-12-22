// Derived from Paper Shaders (Apache-2.0), Lost Coast Labs, Inc.
// Upstream 6a745ab08e96aadab785e52923bab84d41a5f9fe, packages/shaders/src/shaders/warp.ts.
// Translated by Naga; Bud ink palette, sizing, clock, and noise sampler adapted.
struct FragmentOutput {
    fragColor: vec4<f32>,
}

const u_colors: array<vec4<f32>, 10> = array<vec4<f32>, 10>(vec4<f32>(1f, 1f, 1f, 0.1f), vec4<f32>(1f, 1f, 1f, 0.85f), vec4<f32>(1f, 1f, 1f, 0.15f), vec4<f32>(1f, 1f, 1f, 0f), vec4<f32>(1f, 1f, 1f, 0f), vec4<f32>(1f, 1f, 1f, 0f), vec4<f32>(1f, 1f, 1f, 0f), vec4<f32>(1f, 1f, 1f, 0f), vec4<f32>(1f, 1f, 1f, 0f), vec4<f32>(1f, 1f, 1f, 0f));
const u_colorsCount: f32 = 3f;
const u_proportion: f32 = 0.45f;
const u_softness: f32 = 0.53f;
const u_shape: f32 = 1f;
const u_shapeScale: f32 = 0.8f;
const u_distortion: f32 = 0.22f;
const u_swirl: f32 = 0.8f;
const u_swirlIterations: f32 = 8f;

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
    let _e19: f32 = th_1;
    let _e21: f32 = th_1;
    let _e23: f32 = th_1;
    let _e26: f32 = th_1;
    let _e31: vec2<f32> = uv_1;
    return (mat2x2<f32>(vec2<f32>(cos(_e19), sin(_e21)), vec2<f32>(-(sin(_e23)), cos(_e26))) * _e31);
}

fn randomG(p_2: vec2<f32>) -> f32 {
    var p_3: vec2<f32>;
    var uv_2: vec2<f32>;

    p_3 = p_2;
    let _e17: vec2<f32> = p_3;
    uv_2 = ((floor(_e17) / vec2(100f)) + vec2(0.5f));
    let _e26: vec2<f32> = uv_2;
    let _e28: vec4<f32> = bud_noise(fract(_e26));
    return _e28.y;
}

fn valueNoise(st: vec2<f32>) -> f32 {
    var st_1: vec2<f32>;
    var i: vec2<f32>;
    var f: vec2<f32>;
    var a: f32;
    var b: f32;
    var c_1: f32;
    var d: f32;
    var u: vec2<f32>;
    var x1_: f32;
    var x2_: f32;

    st_1 = st;
    let _e17: vec2<f32> = st_1;
    i = floor(_e17);
    let _e20: vec2<f32> = st_1;
    f = fract(_e20);
    let _e23: vec2<f32> = i;
    let _e24: f32 = randomG(_e23);
    a = _e24;
    let _e26: vec2<f32> = i;
    let _e31: f32 = randomG((_e26 + vec2<f32>(1f, 0f)));
    b = _e31;
    let _e33: vec2<f32> = i;
    let _e38: f32 = randomG((_e33 + vec2<f32>(0f, 1f)));
    c_1 = _e38;
    let _e40: vec2<f32> = i;
    let _e45: f32 = randomG((_e40 + vec2<f32>(1f, 1f)));
    d = _e45;
    let _e47: vec2<f32> = f;
    let _e48: vec2<f32> = f;
    let _e52: vec2<f32> = f;
    u = ((_e47 * _e48) * (vec2(3f) - (2f * _e52)));
    let _e58: f32 = a;
    let _e59: f32 = b;
    let _e60: vec2<f32> = u;
    x1_ = mix(_e58, _e59, _e60.x);
    let _e64: f32 = c_1;
    let _e65: f32 = d;
    let _e66: vec2<f32> = u;
    x2_ = mix(_e64, _e65, _e66.x);
    let _e70: f32 = x1_;
    let _e71: f32 = x2_;
    let _e72: vec2<f32> = u;
    return mix(_e70, _e71, _e72.y);
}

fn main_1() {
    var centered: vec2<f32>;
    var pattern: vec2<f32>;
    var uv_3: vec2<f32>;
    var firstFrameOffset: f32 = 118f;
    var t: f32;
    var n1_: f32;
    var n2_: f32;
    var angle: f32;
    var swirl: f32 = u_swirl;
    var i_1: i32 = 1i;
    var iFloat: f32;
    var proportion: f32 = u_proportion;
    var shape: f32 = 0f;
    var checksShape_uv: vec2<f32>;
    var stripesShape_uv: vec2<f32>;
    var f_1: f32;
    var shapeScaling: f32 = 0.99999994f;
    var e0_: f32;
    var e1_: f32;
    var mixer: f32;
    var gradient: vec4<f32> = vec4<f32>(1f, 1f, 1f, 0.1f);
    var aa: f32;
    var i_2: i32 = 1i;
    var m: f32;
    var localMixerStart: f32;
    var softness: f32;
    var smoothed: f32;
    var stepped: f32;
    var local: array<vec4<f32>, 10> = u_colors;
    var c_2: vec4<f32>;
    var color: vec3<f32>;
    var opacity: f32;

    let _e15: vec2<f32> = bud_uv_1;
    let _e19: vec2<f32> = bud_size_1;
    let _e21: vec2<f32> = bud_size_1;
    centered = ((_e15 - vec2(0.5f)) * vec2<f32>((_e19.x / _e21.y), 1f));
    let _e28: vec2<f32> = centered;
    pattern = (_e28 * 7f);
    let _e32: f32 = bud_time_1;
    u_time = (_e32 * 0.12f);
    let _e35: vec2<f32> = pattern;
    v_patternUV = _e35;
    let _e36: vec2<f32> = v_patternUV;
    uv_3 = _e36;
    let _e38: vec2<f32> = uv_3;
    uv_3 = (_e38 * 0.5f);
    let _e44: f32 = u_time;
    let _e45: f32 = firstFrameOffset;
    t = (0.0625f * (_e44 + _e45));
    let _e49: vec2<f32> = uv_3;
    let _e52: f32 = t;
    let _e55: f32 = valueNoise(((_e49 * 1f) + vec2(_e52)));
    n1_ = _e55;
    let _e57: vec2<f32> = uv_3;
    let _e60: f32 = t;
    let _e63: f32 = valueNoise(((_e57 * 2f) - vec2(_e60)));
    n2_ = _e63;
    let _e65: f32 = n1_;
    angle = (_e65 * 6.2831855f);
    let _e70: vec2<f32> = uv_3;
    let _e75: f32 = n2_;
    let _e77: f32 = angle;
    uv_3.x = (_e70.x + ((0.88f * _e75) * cos(_e77)));
    let _e82: vec2<f32> = uv_3;
    let _e87: f32 = n2_;
    let _e89: f32 = angle;
    uv_3.y = (_e82.y + ((0.88f * _e87) * sin(_e89)));
    loop {
        let _e96: i32 = i_1;
        if !((_e96 <= 20i)) {
            break;
        }
        {
            let _e103: i32 = i_1;
            if (_e103 >= 8i) {
                break;
            }
            let _e107: i32 = i_1;
            iFloat = f32(_e107);
            let _e111: vec2<f32> = uv_3;
            let _e113: f32 = swirl;
            let _e114: f32 = iFloat;
            let _e116: f32 = t;
            let _e117: f32 = iFloat;
            let _e120: vec2<f32> = uv_3;
            uv_3.x = (_e111.x + ((_e113 / _e114) * cos((_e116 + ((_e117 * 1.5f) * _e120.y)))));
            let _e128: vec2<f32> = uv_3;
            let _e130: f32 = swirl;
            let _e131: f32 = iFloat;
            let _e133: f32 = t;
            let _e134: f32 = iFloat;
            let _e137: vec2<f32> = uv_3;
            uv_3.y = (_e128.y + ((_e130 / _e131) * cos((_e133 + ((_e134 * 1f) * _e137.x)))));
        }
        continuing {
            let _e100: i32 = i_1;
            i_1 = (_e100 + 1i);
        }
    }
    if false {
        {
            let _e150: vec2<f32> = uv_3;
            checksShape_uv = (_e150 * 3.3f);
            let _e160: vec2<f32> = checksShape_uv;
            let _e164: vec2<f32> = checksShape_uv;
            shape = (0.5f + ((0.5f * sin(_e160.x)) * cos(_e164.y)));
            let _e169: f32 = shape;
            let _e171: f32 = proportion;
            let _e176: f32 = proportion;
            shape = (_e169 + ((0.48f * sign((_e171 - 0.5f))) * pow(abs((_e176 - 0.5f)), 0.5f)));
        }
    } else {
        if true {
            {
                let _e187: vec2<f32> = uv_3;
                stripesShape_uv = (_e187 * 1.6f);
                let _e193: vec2<f32> = stripesShape_uv;
                f_1 = fract(_e193.y);
                let _e199: f32 = f_1;
                let _e204: f32 = f_1;
                shape = (smoothstep(0f, 0.55f, _e199) * (1f - smoothstep(0.45f, 1f, _e204)));
                let _e208: f32 = shape;
                let _e210: f32 = proportion;
                let _e215: f32 = proportion;
                shape = (_e208 + ((0.48f * sign((_e210 - 0.5f))) * pow(abs((_e215 - 0.5f)), 0.5f)));
            }
        } else {
            {
                let _e230: f32 = shapeScaling;
                e0_ = (0.45f - _e230);
                let _e234: f32 = shapeScaling;
                e1_ = (0.55f + _e234);
                let _e237: f32 = e0_;
                let _e238: f32 = e1_;
                let _e240: f32 = e0_;
                let _e241: f32 = e1_;
                let _e244: vec2<f32> = uv_3;
                let _e248: f32 = proportion;
                shape = smoothstep(min(_e237, _e238), max(_e240, _e241), ((1f - _e244.y) + (0.3f * (_e248 - 0.5f))));
            }
        }
    }
    let _e254: f32 = shape;
    mixer = (_e254 * 2f);
    let _e265: vec4<f32> = vec4<f32>(1f, 1f, 1f, 0.1f);
    let _e313: vec4<f32> = gradient;
    let _e315: vec4<f32> = gradient;
    let _e317: vec4<f32> = gradient;
    let _e319: vec3<f32> = (_e315.xyz * _e317.w);
    gradient.x = _e319.x;
    gradient.y = _e319.y;
    gradient.z = _e319.z;
    let _e326: f32 = shape;
    let _e327: f32 = fwidth(_e326);
    aa = _e327;
    loop {
        let _e331: i32 = i_2;
        if !((_e331 < 10i)) {
            break;
        }
        {
            let _e338: i32 = i_2;
            if (_e338 >= 3i) {
                break;
            }
            let _e342: f32 = mixer;
            let _e343: i32 = i_2;
            m = clamp((_e342 - f32((_e343 - 1i))), 0f, 1f);
            let _e352: f32 = m;
            localMixerStart = floor(_e352);
            let _e358: f32 = m;
            let _e359: f32 = fwidth(_e358);
            softness = (0.265f + _e359);
            let _e364: f32 = softness;
            let _e366: f32 = aa;
            let _e371: f32 = softness;
            let _e373: f32 = aa;
            let _e376: f32 = m;
            let _e377: f32 = localMixerStart;
            smoothed = smoothstep(max(0f, ((0.5f - _e364) - _e366)), min(1f, ((0.5f + _e371) + _e373)), (_e376 - _e377));
            let _e381: f32 = localMixerStart;
            let _e382: f32 = smoothed;
            stepped = (_e381 + _e382);
            let _e385: f32 = stepped;
            let _e386: f32 = m;
            m = mix(_e385, _e386, u_softness);
            let _e388: i32 = i_2;
            let _e392: vec4<f32> = local[_e388];
            c_2 = _e392;
            let _e394: vec4<f32> = c_2;
            let _e396: vec4<f32> = c_2;
            let _e398: vec4<f32> = c_2;
            let _e400: vec3<f32> = (_e396.xyz * _e398.w);
            c_2.x = _e400.x;
            c_2.y = _e400.y;
            c_2.z = _e400.z;
            let _e407: vec4<f32> = gradient;
            let _e408: vec4<f32> = c_2;
            let _e409: f32 = m;
            gradient = mix(_e407, _e408, vec4(_e409));
        }
        continuing {
            let _e335: i32 = i_2;
            i_2 = (_e335 + 1i);
        }
    }
    let _e412: vec4<f32> = gradient;
    color = _e412.xyz;
    let _e415: vec4<f32> = gradient;
    opacity = _e415.w;
    let _e418: vec3<f32> = color;
    let _e423: vec2<f32> = bud_uv_1;
    let _e424: vec2<f32> = bud_size_1;
    color = (_e418 + vec3((0.00390625f * (fract((sin(dot((0.014f * (_e423 * _e424)), vec2<f32>(12.9898f, 78.233f))) * 43758.547f)) - 0.5f))));
    let _e440: vec3<f32> = color;
    let _e441: f32 = opacity;
    fragColor = vec4<f32>(_e440.x, _e440.y, _e440.z, _e441);
    return;
}

fn paper_effect(bud_uv: vec2<f32>, bud_size: vec2<f32>, bud_time: f32) -> FragmentOutput {
    bud_uv_1 = bud_uv;
    bud_size_1 = bud_size;
    bud_time_1 = bud_time;
    main_1();
    let _e37: vec4<f32> = fragColor;
    return FragmentOutput(_e37);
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
