// Derived from Paper Shaders (Apache-2.0), Lost Coast Labs, Inc.
// Upstream 6a745ab08e96aadab785e52923bab84d41a5f9fe, packages/shaders/src/shaders/mesh-gradient.ts.
// Translated by Naga; Bud ink palette, sizing, clock, and noise sampler adapted.
struct FragmentOutput {
    fragColor: vec4<f32>,
}

const u_colors: array<vec4<f32>, 10> = array<vec4<f32>, 10>(vec4<f32>(1f, 1f, 1f, 0.05f), vec4<f32>(1f, 1f, 1f, 0.85f), vec4<f32>(1f, 1f, 1f, 0.3f), vec4<f32>(1f, 1f, 1f, 0f), vec4<f32>(1f, 1f, 1f, 0f), vec4<f32>(1f, 1f, 1f, 0f), vec4<f32>(1f, 1f, 1f, 0f), vec4<f32>(1f, 1f, 1f, 0f), vec4<f32>(1f, 1f, 1f, 0f), vec4<f32>(1f, 1f, 1f, 0f));
const u_colorsCount: f32 = 3f;
const u_distortion: f32 = 0.46f;
const u_swirl: f32 = 0.64f;
const u_grainMixer: f32 = 0.1f;
const u_grainOverlay: f32 = 0f;

var<private> bud_uv_1: vec2<f32>;
var<private> bud_size_1: vec2<f32>;
var<private> bud_time_1: f32;
var<private> u_time: f32;
var<private> v_objectUV: vec2<f32>;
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
    let _e16: f32 = th_1;
    let _e18: f32 = th_1;
    let _e20: f32 = th_1;
    let _e23: f32 = th_1;
    let _e28: vec2<f32> = uv_1;
    return (mat2x2<f32>(vec2<f32>(cos(_e16), sin(_e18)), vec2<f32>(-(sin(_e20)), cos(_e23))) * _e28);
}

fn hash21_(p_2: vec2<f32>) -> f32 {
    var p_3: vec2<f32>;

    p_3 = p_2;
    let _e14: vec2<f32> = p_3;
    p_3 = (fract((_e14 * vec2<f32>(0.3183099f, 0.3678794f))) + vec2(0.1f));
    let _e23: vec2<f32> = p_3;
    let _e24: vec2<f32> = p_3;
    let _e25: vec2<f32> = p_3;
    p_3 = (_e23 + vec2(dot(_e24, (_e25 + vec2(19.19f)))));
    let _e32: vec2<f32> = p_3;
    let _e34: vec2<f32> = p_3;
    return fract((_e32.x * _e34.y));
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
    let _e14: vec2<f32> = st_1;
    i = floor(_e14);
    let _e17: vec2<f32> = st_1;
    f = fract(_e17);
    let _e20: vec2<f32> = i;
    let _e21: f32 = hash21_(_e20);
    a = _e21;
    let _e23: vec2<f32> = i;
    let _e28: f32 = hash21_((_e23 + vec2<f32>(1f, 0f)));
    b = _e28;
    let _e30: vec2<f32> = i;
    let _e35: f32 = hash21_((_e30 + vec2<f32>(0f, 1f)));
    c_1 = _e35;
    let _e37: vec2<f32> = i;
    let _e42: f32 = hash21_((_e37 + vec2<f32>(1f, 1f)));
    d = _e42;
    let _e44: vec2<f32> = f;
    let _e45: vec2<f32> = f;
    let _e49: vec2<f32> = f;
    u = ((_e44 * _e45) * (vec2(3f) - (2f * _e49)));
    let _e55: f32 = a;
    let _e56: f32 = b;
    let _e57: vec2<f32> = u;
    x1_ = mix(_e55, _e56, _e57.x);
    let _e61: f32 = c_1;
    let _e62: f32 = d;
    let _e63: vec2<f32> = u;
    x2_ = mix(_e61, _e62, _e63.x);
    let _e67: f32 = x1_;
    let _e68: f32 = x2_;
    let _e69: vec2<f32> = u;
    return mix(_e67, _e68, _e69.y);
}

fn noise(n: vec2<f32>, seedOffset: vec2<f32>) -> f32 {
    var n_1: vec2<f32>;
    var seedOffset_1: vec2<f32>;

    n_1 = n;
    seedOffset_1 = seedOffset;
    let _e16: vec2<f32> = n_1;
    let _e17: vec2<f32> = seedOffset_1;
    let _e19: f32 = valueNoise((_e16 + _e17));
    return _e19;
}

fn getPosition(i_1: i32, t: f32) -> vec2<f32> {
    var i_2: i32;
    var t_1: f32;
    var a_1: f32;
    var b_1: f32;
    var c_2: f32;
    var x: f32;
    var y: f32;

    i_2 = i_1;
    t_1 = t;
    let _e16: i32 = i_2;
    a_1 = (f32(_e16) * 0.37f);
    let _e22: i32 = i_2;
    b_1 = (0.6f + (fract((f32(_e22) / 3f)) * 0.9f));
    let _e32: i32 = i_2;
    c_2 = (0.8f + fract((f32((_e32 + 1i)) / 4f)));
    let _e41: f32 = t_1;
    let _e42: f32 = b_1;
    let _e44: f32 = a_1;
    x = sin(((_e41 * _e42) + _e44));
    let _e48: f32 = t_1;
    let _e49: f32 = c_2;
    let _e51: f32 = a_1;
    y = cos(((_e48 * _e49) + (_e51 * 1.5f)));
    let _e59: f32 = x;
    let _e60: f32 = y;
    return (vec2(0.5f) + (0.5f * vec2<f32>(_e59, _e60)));
}

fn main_1() {
    var centered: vec2<f32>;
    var pattern: vec2<f32>;
    var uv_2: vec2<f32>;
    var grainUV: vec2<f32>;
    var mixerGrain: f32 = 0f;
    var firstFrameOffset: f32 = 41.5f;
    var t_2: f32;
    var radius: f32;
    var center: f32;
    var i_3: f32 = 1f;
    var uvRotated: vec2<f32>;
    var angle: f32;
    var color: vec3<f32> = vec3(0f);
    var opacity: f32 = 0f;
    var totalWeight: f32 = 0f;
    var i_4: i32 = 0i;
    var pos: vec2<f32>;
    var local: array<vec4<f32>, 10> = u_colors;
    var local_1: array<vec4<f32>, 10> = u_colors;
    var colorFraction: vec3<f32>;
    var local_2: array<vec4<f32>, 10> = u_colors;
    var opacityFraction: f32;
    var dist: f32;
    var weight: f32;
    var grainOverlay: f32;
    var grainOverlayV: f32;
    var grainOverlayColor: vec3<f32>;
    var local_3: f32;
    var grainOverlayStrength: f32;

    let _e12: vec2<f32> = bud_uv_1;
    let _e16: vec2<f32> = bud_size_1;
    let _e18: vec2<f32> = bud_size_1;
    centered = ((_e12 - vec2(0.5f)) * vec2<f32>((_e16.x / _e18.y), 1f));
    let _e25: vec2<f32> = centered;
    pattern = (_e25 * 1f);
    let _e29: f32 = bud_time_1;
    u_time = (_e29 * 0.12f);
    let _e32: vec2<f32> = centered;
    v_objectUV = _e32;
    let _e33: vec2<f32> = v_objectUV;
    uv_2 = _e33;
    let _e35: vec2<f32> = uv_2;
    uv_2 = (_e35 + vec2(0.5f));
    let _e39: vec2<f32> = uv_2;
    grainUV = (_e39 * 1000f);
    if true {
        {
            let _e51: vec2<f32> = grainUV;
            let _e54: f32 = noise(_e51, vec2(0f));
            mixerGrain = (0.040000003f * (_e54 - 0.5f));
        }
    }
    let _e61: f32 = u_time;
    let _e62: f32 = firstFrameOffset;
    t_2 = (0.5f * (_e61 + _e62));
    let _e68: vec2<f32> = uv_2;
    radius = smoothstep(0f, 1f, length((_e68 - vec2(0.5f))));
    let _e76: f32 = radius;
    center = (1f - _e76);
    loop {
        let _e81: f32 = i_3;
        if !((_e81 <= 2f)) {
            break;
        }
        {
            let _e89: vec2<f32> = uv_2;
            let _e91: f32 = center;
            let _e93: f32 = i_3;
            let _e95: f32 = t_2;
            let _e96: f32 = i_3;
            let _e101: vec2<f32> = uv_2;
            let _e109: f32 = t_2;
            let _e111: f32 = i_3;
            let _e116: vec2<f32> = uv_2;
            uv_2.x = (_e89.x + ((((u_distortion * _e91) / _e93) * sin((_e95 + ((_e96 * 0.4f) * smoothstep(0f, 1f, _e101.y))))) * cos(((0.2f * _e109) + ((_e111 * 2.4f) * smoothstep(0f, 1f, _e116.y))))));
            let _e125: vec2<f32> = uv_2;
            let _e127: f32 = center;
            let _e129: f32 = i_3;
            let _e131: f32 = t_2;
            let _e132: f32 = i_3;
            let _e137: vec2<f32> = uv_2;
            uv_2.y = (_e125.y + (((u_distortion * _e127) / _e129) * cos((_e131 + ((_e132 * 2f) * smoothstep(0f, 1f, _e137.x))))));
        }
        continuing {
            let _e85: f32 = i_3;
            i_3 = (_e85 + 1f);
        }
    }
    let _e145: vec2<f32> = uv_2;
    uvRotated = _e145;
    let _e147: vec2<f32> = uvRotated;
    uvRotated = (_e147 - vec2(0.5f));
    let _e154: f32 = radius;
    angle = (1.92f * _e154);
    let _e157: vec2<f32> = uvRotated;
    let _e158: f32 = angle;
    let _e160: vec2<f32> = rotate(_e157, -(_e158));
    uvRotated = _e160;
    let _e161: vec2<f32> = uvRotated;
    uvRotated = (_e161 + vec2(0.5f));
    loop {
        let _e174: i32 = i_4;
        if !((_e174 < 10i)) {
            break;
        }
        {
            let _e181: i32 = i_4;
            if (_e181 >= 3i) {
                break;
            }
            let _e185: i32 = i_4;
            let _e186: f32 = t_2;
            let _e187: vec2<f32> = getPosition(_e185, _e186);
            let _e188: f32 = mixerGrain;
            pos = (_e187 + vec2(_e188));
            let _e192: i32 = i_4;
            let _e196: vec4<f32> = local[_e192];
            let _e198: i32 = i_4;
            let _e202: vec4<f32> = local_1[_e198];
            colorFraction = (_e196.xyz * _e202.w);
            let _e206: i32 = i_4;
            let _e210: vec4<f32> = local_2[_e206];
            opacityFraction = _e210.w;
            let _e213: vec2<f32> = uvRotated;
            let _e214: vec2<f32> = pos;
            dist = length((_e213 - _e214));
            let _e218: f32 = dist;
            dist = pow(_e218, 3.5f);
            let _e222: f32 = dist;
            weight = (1f / (_e222 + 0.001f));
            let _e227: vec3<f32> = color;
            let _e228: vec3<f32> = colorFraction;
            let _e229: f32 = weight;
            color = (_e227 + (_e228 * _e229));
            let _e232: f32 = opacity;
            let _e233: f32 = opacityFraction;
            let _e234: f32 = weight;
            opacity = (_e232 + (_e233 * _e234));
            let _e237: f32 = totalWeight;
            let _e238: f32 = weight;
            totalWeight = (_e237 + _e238);
        }
        continuing {
            let _e178: i32 = i_4;
            i_4 = (_e178 + 1i);
        }
    }
    let _e240: vec3<f32> = color;
    let _e242: f32 = totalWeight;
    color = (_e240 / vec3(max(0.0001f, _e242)));
    let _e246: f32 = opacity;
    let _e248: f32 = totalWeight;
    opacity = (_e246 / max(0.0001f, _e248));
    if false {
        {
            let _e254: vec2<f32> = grainUV;
            let _e256: vec2<f32> = rotate(_e254, 1f);
            let _e260: f32 = valueNoise((_e256 + vec2(3f)));
            grainOverlay = _e260;
            let _e262: f32 = grainOverlay;
            let _e263: vec2<f32> = grainUV;
            let _e265: vec2<f32> = rotate(_e263, 2f);
            let _e270: f32 = valueNoise((_e265 + vec2(-1f)));
            grainOverlay = mix(_e262, _e270, 0.5f);
            let _e273: f32 = grainOverlay;
            grainOverlay = pow(_e273, 1.3f);
            let _e276: f32 = grainOverlay;
            grainOverlayV = ((_e276 * 2f) - 1f);
            let _e283: f32 = grainOverlayV;
            grainOverlayColor = vec3(step(0f, _e283));
            if true {
                local_3 = u_grainOverlay;
            } else {
                local_3 = 0f;
            }
            let _e293: f32 = local_3;
            let _e294: f32 = grainOverlayV;
            grainOverlayStrength = (_e293 * abs(_e294));
            let _e298: f32 = grainOverlayStrength;
            grainOverlayStrength = pow(_e298, 0.8f);
            let _e301: vec3<f32> = color;
            let _e302: vec3<f32> = grainOverlayColor;
            let _e305: f32 = grainOverlayStrength;
            color = mix(_e301, _e302, vec3(min(1f, (0.35f * _e305))));
            let _e310: f32 = opacity;
            let _e312: f32 = grainOverlayStrength;
            opacity = (_e310 + (0.5f * _e312));
        }
    }
    let _e315: f32 = opacity;
    opacity = clamp(_e315, 0f, 1f);
    let _e319: vec3<f32> = color;
    let _e320: f32 = opacity;
    fragColor = vec4<f32>(_e319.x, _e319.y, _e319.z, _e320);
    return;
}

fn paper_effect(bud_uv: vec2<f32>, bud_size: vec2<f32>, bud_time: f32) -> FragmentOutput {
    bud_uv_1 = bud_uv;
    bud_size_1 = bud_size;
    bud_time_1 = bud_time;
    main_1();
    let _e31: vec4<f32> = fragColor;
    return FragmentOutput(_e31);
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
