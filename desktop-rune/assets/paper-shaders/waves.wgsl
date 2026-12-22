// Derived from Paper Shaders (Apache-2.0), Lost Coast Labs, Inc.
// Upstream 6a745ab08e96aadab785e52923bab84d41a5f9fe, packages/shaders/src/shaders/waves.ts.
// Translated by Naga; Bud ink palette, sizing, clock, and noise sampler adapted.
struct FragmentOutput {
    fragColor: vec4<f32>,
}

const u_colorFront: vec4<f32> = vec4(1f);
const u_colorBack: vec4<f32> = vec4(0f);
const u_shape: f32 = 2.25f;
const u_frequency: f32 = 0.58f;
const u_amplitude: f32 = 0.4f;
const u_spacing: f32 = 0.6f;
const u_proportion: f32 = 0.2f;
const u_softness: f32 = 0.07f;

var<private> bud_uv_1: vec2<f32>;
var<private> bud_size_1: vec2<f32>;
var<private> bud_time_1: f32;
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

fn main_1() {
    var centered: vec2<f32>;
    var pattern: vec2<f32>;
    var shape_uv: vec2<f32>;
    var wave: f32;
    var zigzag: f32;
    var irregular: f32;
    var irregular2_: f32;
    var offset: f32;
    var spacing: f32 = 0.601f;
    var shape: f32;
    var aa: f32;
    var dc: f32 = 0.8f;
    var e0_: f32;
    var e1_: f32;
    var res: f32;
    var fgColor: vec3<f32> = vec3<f32>(1f, 1f, 1f);
    var fgOpacity: f32 = 1f;
    var bgColor: vec3<f32> = vec3<f32>(0f, 0f, 0f);
    var bgOpacity: f32 = 0f;
    var color: vec3<f32>;
    var opacity: f32;

    let _e13: vec2<f32> = bud_uv_1;
    let _e17: vec2<f32> = bud_size_1;
    let _e19: vec2<f32> = bud_size_1;
    centered = ((_e13 - vec2(0.5f)) * vec2<f32>((_e17.x / _e19.y), 1f));
    let _e26: vec2<f32> = centered;
    pattern = (_e26 * 2.7f);
    let _e30: vec2<f32> = pattern;
    v_patternUV = _e30;
    let _e31: vec2<f32> = v_patternUV;
    shape_uv = _e31;
    let _e33: vec2<f32> = shape_uv;
    shape_uv = (_e33 * 4f);
    let _e37: vec2<f32> = shape_uv;
    wave = (0.5f * cos(((_e37.x * u_frequency) * 6.2831855f)));
    let _e46: vec2<f32> = shape_uv;
    zigzag = (2f * abs((fract((_e46.x * u_frequency)) - 0.5f)));
    let _e55: vec2<f32> = shape_uv;
    let _e63: vec2<f32> = shape_uv;
    irregular = (sin((((_e55.x * 0.25f) * u_frequency) * 6.2831855f)) * cos(((_e63.x * u_frequency) * 6.2831855f)));
    let _e72: vec2<f32> = shape_uv;
    let _e79: vec2<f32> = shape_uv;
    irregular2_ = (0.75f * (sin(((_e72.x * u_frequency) * 6.2831855f)) + (0.5f * cos((((_e79.x * 0.5f) * u_frequency) * 6.2831855f)))));
    let _e91: f32 = zigzag;
    let _e92: f32 = wave;
    offset = mix(_e91, _e92, smoothstep(0f, 1f, u_shape));
    let _e99: f32 = offset;
    let _e100: f32 = irregular;
    offset = mix(_e99, _e100, smoothstep(1f, 2f, u_shape));
    let _e106: f32 = offset;
    let _e107: f32 = irregular2_;
    offset = mix(_e106, _e107, smoothstep(2f, 3f, u_shape));
    let _e113: f32 = offset;
    offset = (_e113 * 0.8f);
    let _e124: vec2<f32> = shape_uv;
    let _e126: f32 = offset;
    let _e130: f32 = spacing;
    shape = (0.5f + (0.5f * sin((((_e124.y + _e126) * 3.1415927f) / _e130))));
    let _e137: f32 = shape;
    let _e138: f32 = fwidth(_e137);
    aa = (0.0001f + _e138);
    let _e148: f32 = dc;
    let _e150: f32 = aa;
    e0_ = ((_e148 - u_softness) - _e150);
    let _e153: f32 = dc;
    let _e155: f32 = aa;
    e1_ = ((_e153 + u_softness) + _e155);
    let _e158: f32 = e0_;
    let _e159: f32 = e1_;
    let _e161: f32 = e0_;
    let _e162: f32 = e1_;
    let _e164: f32 = shape;
    res = smoothstep(min(_e158, _e159), max(_e161, _e162), _e164);
    let _e195: vec3<f32> = fgColor;
    let _e196: f32 = res;
    color = (_e195 * _e196);
    let _e199: f32 = fgOpacity;
    let _e200: f32 = res;
    opacity = (_e199 * _e200);
    let _e203: vec3<f32> = color;
    let _e204: vec3<f32> = bgColor;
    let _e206: f32 = opacity;
    color = (_e203 + (_e204 * (1f - _e206)));
    let _e210: f32 = opacity;
    let _e211: f32 = bgOpacity;
    let _e213: f32 = opacity;
    opacity = (_e210 + (_e211 * (1f - _e213)));
    let _e217: vec3<f32> = color;
    let _e218: f32 = opacity;
    fragColor = vec4<f32>(_e217.x, _e217.y, _e217.z, _e218);
    return;
}

fn paper_effect(bud_uv: vec2<f32>, bud_size: vec2<f32>, bud_time: f32) -> FragmentOutput {
    bud_uv_1 = bud_uv;
    bud_size_1 = bud_size;
    bud_time_1 = bud_time;
    main_1();
    let _e33: vec4<f32> = fragColor;
    return FragmentOutput(_e33);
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
