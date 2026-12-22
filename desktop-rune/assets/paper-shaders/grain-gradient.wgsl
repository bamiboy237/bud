// Derived from Paper Shaders (Apache-2.0), Lost Coast Labs, Inc.
// Upstream 6a745ab08e96aadab785e52923bab84d41a5f9fe, packages/shaders/src/shaders/grain-gradient.ts.
// Translated by Naga; Bud ink palette, sizing, clock, and noise sampler adapted.
struct FragmentOutput {
    fragColor: vec4<f32>,
}

const u_pixelRatio: f32 = 1f;
const u_colorBack: vec4<f32> = vec4(0f);
const u_colors: array<vec4<f32>, 7> = array<vec4<f32>, 7>(vec4<f32>(1f, 1f, 1f, 0.25f), vec4<f32>(1f, 1f, 1f, 0.55f), vec4<f32>(1f, 1f, 1f, 1f), vec4<f32>(1f, 1f, 1f, 0f), vec4<f32>(1f, 1f, 1f, 0f), vec4<f32>(1f, 1f, 1f, 0f), vec4<f32>(1f, 1f, 1f, 0f));
const u_colorsCount: f32 = 3f;
const u_softness: f32 = 0.66f;
const u_intensity: f32 = 0.65f;
const u_noise: f32 = 0.44f;
const u_shape: f32 = 1f;
const u_worldWidth: f32 = 0f;
const u_worldHeight: f32 = 0f;
const u_fit: f32 = 0f;
const u_scale: f32 = 1f;
const u_rotation: f32 = 0f;
const u_offsetX: f32 = 0f;
const u_offsetY: f32 = 0f;

var<private> bud_uv_1: vec2<f32>;
var<private> bud_size_1: vec2<f32>;
var<private> bud_time_1: f32;
var<private> u_time: f32;
var<private> u_resolution: vec2<f32>;
var<private> v_objectUV: vec2<f32>;
var<private> v_patternUV: vec2<f32>;
var<private> v_objectBoxSize: vec2<f32>;
var<private> v_patternBoxSize: vec2<f32>;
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

fn permute(x: vec3<f32>) -> vec3<f32> {
    var x_1: vec3<f32>;

    x_1 = x;
    let _e27: vec3<f32> = x_1;
    let _e33: vec3<f32> = x_1;
    let _e34: vec3<f32> = (((_e27 * 34f) + vec3(1f)) * _e33);
    let _e36: vec3<f32> = vec3(289f);
    return (_e34 - (floor((_e34 / _e36)) * _e36));
}

fn snoise(v_1: vec2<f32>) -> f32 {
    var v_2: vec2<f32>;
    var C: vec4<f32> = vec4<f32>(0.21132487f, 0.36602542f, -0.57735026f, 0.024390243f);
    var i: vec2<f32>;
    var x0_: vec2<f32>;
    var i1_: vec2<f32>;
    var local: vec2<f32>;
    var x12_: vec4<f32>;
    var p_2: vec3<f32>;
    var m: vec3<f32>;
    var x_2: vec3<f32>;
    var h: vec3<f32>;
    var ox: vec3<f32>;
    var a0_: vec3<f32>;
    var g: vec3<f32>;

    v_2 = v_1;
    let _e34: vec2<f32> = v_2;
    let _e35: vec2<f32> = v_2;
    let _e36: vec4<f32> = C;
    i = floor((_e34 + vec2(dot(_e35, _e36.yy))));
    let _e43: vec2<f32> = v_2;
    let _e44: vec2<f32> = i;
    let _e46: vec2<f32> = i;
    let _e47: vec4<f32> = C;
    x0_ = ((_e43 - _e44) + vec2(dot(_e46, _e47.xx)));
    let _e54: vec2<f32> = x0_;
    let _e56: vec2<f32> = x0_;
    if (_e54.x > _e56.y) {
        local = vec2<f32>(1f, 0f);
    } else {
        local = vec2<f32>(0f, 1f);
    }
    let _e66: vec2<f32> = local;
    i1_ = _e66;
    let _e67: vec2<f32> = x0_;
    let _e69: vec4<f32> = C;
    x12_ = (_e67.xyxy + _e69.xxzz);
    let _e73: vec4<f32> = x12_;
    let _e75: vec4<f32> = x12_;
    let _e77: vec2<f32> = i1_;
    let _e78: vec2<f32> = (_e75.xy - _e77);
    x12_.x = _e78.x;
    x12_.y = _e78.y;
    let _e83: vec2<f32> = i;
    let _e85: vec2<f32> = vec2(289f);
    i = (_e83 - (floor((_e83 / _e85)) * _e85));
    let _e90: vec2<f32> = i;
    let _e93: vec2<f32> = i1_;
    let _e99: vec3<f32> = permute((vec3(_e90.y) + vec3<f32>(0f, _e93.y, 1f)));
    let _e100: vec2<f32> = i;
    let _e105: vec2<f32> = i1_;
    let _e110: vec3<f32> = permute(((_e99 + vec3(_e100.x)) + vec3<f32>(0f, _e105.x, 1f)));
    p_2 = _e110;
    let _e113: vec2<f32> = x0_;
    let _e114: vec2<f32> = x0_;
    let _e116: vec4<f32> = x12_;
    let _e118: vec4<f32> = x12_;
    let _e121: vec4<f32> = x12_;
    let _e123: vec4<f32> = x12_;
    m = max((vec3(0.5f) - vec3<f32>(dot(_e113, _e114), dot(_e116.xy, _e118.xy), dot(_e121.zw, _e123.zw))), vec3(0f));
    let _e133: vec3<f32> = m;
    let _e134: vec3<f32> = m;
    m = (_e133 * _e134);
    let _e136: vec3<f32> = m;
    let _e137: vec3<f32> = m;
    m = (_e136 * _e137);
    let _e140: vec3<f32> = p_2;
    let _e141: vec4<f32> = C;
    x_2 = ((2f * fract((_e140 * _e141.www))) - vec3(1f));
    let _e150: vec3<f32> = x_2;
    h = (abs(_e150) - vec3(0.5f));
    let _e156: vec3<f32> = x_2;
    ox = floor((_e156 + vec3(0.5f)));
    let _e162: vec3<f32> = x_2;
    let _e163: vec3<f32> = ox;
    a0_ = (_e162 - _e163);
    let _e166: vec3<f32> = m;
    let _e169: vec3<f32> = a0_;
    let _e170: vec3<f32> = a0_;
    let _e172: vec3<f32> = h;
    let _e173: vec3<f32> = h;
    m = (_e166 * (vec3(1.7928429f) - (0.85373473f * ((_e169 * _e170) + (_e172 * _e173)))));
    let _e182: vec3<f32> = a0_;
    let _e184: vec2<f32> = x0_;
    let _e187: vec3<f32> = h;
    let _e189: vec2<f32> = x0_;
    g.x = ((_e182.x * _e184.x) + (_e187.x * _e189.y));
    let _e193: vec3<f32> = g;
    let _e195: vec3<f32> = a0_;
    let _e197: vec4<f32> = x12_;
    let _e200: vec3<f32> = h;
    let _e202: vec4<f32> = x12_;
    let _e205: vec2<f32> = ((_e195.yz * _e197.xz) + (_e200.yz * _e202.yw));
    g.y = _e205.x;
    g.z = _e205.y;
    let _e211: vec3<f32> = m;
    let _e212: vec3<f32> = g;
    return (130f * dot(_e211, _e212));
}

fn rotate(uv: vec2<f32>, th: f32) -> vec2<f32> {
    var uv_1: vec2<f32>;
    var th_1: f32;

    uv_1 = uv;
    th_1 = th;
    let _e29: f32 = th_1;
    let _e31: f32 = th_1;
    let _e33: f32 = th_1;
    let _e36: f32 = th_1;
    let _e41: vec2<f32> = uv_1;
    return (mat2x2<f32>(vec2<f32>(cos(_e29), sin(_e31)), vec2<f32>(-(sin(_e33)), cos(_e36))) * _e41);
}

fn randomR(p_3: vec2<f32>) -> f32 {
    var p_4: vec2<f32>;
    var uv_2: vec2<f32>;

    p_4 = p_3;
    let _e27: vec2<f32> = p_4;
    uv_2 = ((floor(_e27) / vec2(100f)) + vec2(0.5f));
    let _e36: vec2<f32> = uv_2;
    let _e38: vec4<f32> = bud_noise(fract(_e36));
    return _e38.x;
}

fn valueNoiseR(st: vec2<f32>) -> f32 {
    var st_1: vec2<f32>;
    var i_1: vec2<f32>;
    var f: vec2<f32>;
    var a: f32;
    var b: f32;
    var c_1: f32;
    var d: f32;
    var u: vec2<f32>;
    var x1_: f32;
    var x2_: f32;

    st_1 = st;
    let _e27: vec2<f32> = st_1;
    i_1 = floor(_e27);
    let _e30: vec2<f32> = st_1;
    f = fract(_e30);
    let _e33: vec2<f32> = i_1;
    let _e34: f32 = randomR(_e33);
    a = _e34;
    let _e36: vec2<f32> = i_1;
    let _e41: f32 = randomR((_e36 + vec2<f32>(1f, 0f)));
    b = _e41;
    let _e43: vec2<f32> = i_1;
    let _e48: f32 = randomR((_e43 + vec2<f32>(0f, 1f)));
    c_1 = _e48;
    let _e50: vec2<f32> = i_1;
    let _e55: f32 = randomR((_e50 + vec2<f32>(1f, 1f)));
    d = _e55;
    let _e57: vec2<f32> = f;
    let _e58: vec2<f32> = f;
    let _e62: vec2<f32> = f;
    u = ((_e57 * _e58) * (vec2(3f) - (2f * _e62)));
    let _e68: f32 = a;
    let _e69: f32 = b;
    let _e70: vec2<f32> = u;
    x1_ = mix(_e68, _e69, _e70.x);
    let _e74: f32 = c_1;
    let _e75: f32 = d;
    let _e76: vec2<f32> = u;
    x2_ = mix(_e74, _e75, _e76.x);
    let _e80: f32 = x1_;
    let _e81: f32 = x2_;
    let _e82: vec2<f32> = u;
    return mix(_e80, _e81, _e82.y);
}

fn fbmR(n0_: vec2<f32>, n1_: vec2<f32>, n2_: vec2<f32>, n3_: vec2<f32>) -> vec4<f32> {
    var n0_1: vec2<f32>;
    var n1_1: vec2<f32>;
    var n2_1: vec2<f32>;
    var n3_1: vec2<f32>;
    var amplitude: f32 = 0.2f;
    var total: vec4<f32> = vec4(0f);
    var i_2: i32 = 0i;

    n0_1 = n0_;
    n1_1 = n1_;
    n2_1 = n2_;
    n3_1 = n3_;
    loop {
        let _e40: i32 = i_2;
        if !((_e40 < 3i)) {
            break;
        }
        {
            let _e47: vec2<f32> = n0_1;
            let _e49: vec2<f32> = rotate(_e47, 0.3f);
            n0_1 = _e49;
            let _e50: vec2<f32> = n1_1;
            let _e52: vec2<f32> = rotate(_e50, 0.3f);
            n1_1 = _e52;
            let _e53: vec2<f32> = n2_1;
            let _e55: vec2<f32> = rotate(_e53, 0.3f);
            n2_1 = _e55;
            let _e56: vec2<f32> = n3_1;
            let _e58: vec2<f32> = rotate(_e56, 0.3f);
            n3_1 = _e58;
            let _e60: vec4<f32> = total;
            let _e62: vec2<f32> = n0_1;
            let _e63: f32 = valueNoiseR(_e62);
            let _e64: f32 = amplitude;
            total.x = (_e60.x + (_e63 * _e64));
            let _e68: vec4<f32> = total;
            let _e70: vec2<f32> = n1_1;
            let _e71: f32 = valueNoiseR(_e70);
            let _e72: f32 = amplitude;
            total.y = (_e68.y + (_e71 * _e72));
            let _e76: vec4<f32> = total;
            let _e78: vec2<f32> = n2_1;
            let _e79: f32 = valueNoiseR(_e78);
            let _e80: f32 = amplitude;
            total.z = (_e76.z + (_e79 * _e80));
            let _e84: vec4<f32> = total;
            let _e86: vec2<f32> = n3_1;
            let _e87: f32 = valueNoiseR(_e86);
            let _e88: f32 = amplitude;
            total.z = (_e84.z + (_e87 * _e88));
            let _e91: vec2<f32> = n0_1;
            n0_1 = (_e91 * 1.99f);
            let _e94: vec2<f32> = n1_1;
            n1_1 = (_e94 * 1.99f);
            let _e97: vec2<f32> = n2_1;
            n2_1 = (_e97 * 1.99f);
            let _e100: vec2<f32> = n3_1;
            n3_1 = (_e100 * 1.99f);
            let _e103: f32 = amplitude;
            amplitude = (_e103 * 0.6f);
        }
        continuing {
            let _e44: i32 = i_2;
            i_2 = (_e44 + 1i);
        }
    }
    let _e106: vec4<f32> = total;
    return _e106;
}

fn hash11_(p_5: f32) -> f32 {
    var p_6: f32;

    p_6 = p_5;
    let _e27: f32 = p_6;
    p_6 = (fract((_e27 * 0.3183099f)) + 0.1f);
    let _e33: f32 = p_6;
    let _e34: f32 = p_6;
    p_6 = (_e33 * (_e34 + 19.19f));
    let _e38: f32 = p_6;
    let _e39: f32 = p_6;
    return fract((_e38 * _e39));
}

fn truchet(uv_3: vec2<f32>, idx: f32) -> vec2<f32> {
    var uv_4: vec2<f32>;
    var idx_1: f32;

    uv_4 = uv_3;
    idx_1 = idx;
    let _e29: f32 = idx_1;
    idx_1 = fract(((_e29 - 0.5f) * 2f));
    let _e35: f32 = idx_1;
    if (_e35 > 0.75f) {
        {
            let _e40: vec2<f32> = uv_4;
            uv_4 = (vec2(1f) - _e40);
        }
    } else {
        let _e42: f32 = idx_1;
        if (_e42 > 0.5f) {
            {
                let _e46: vec2<f32> = uv_4;
                let _e49: vec2<f32> = uv_4;
                uv_4 = vec2<f32>((1f - _e46.x), _e49.y);
            }
        } else {
            let _e52: f32 = idx_1;
            if (_e52 > 0.25f) {
                {
                    let _e57: vec2<f32> = uv_4;
                    let _e60: vec2<f32> = uv_4;
                    uv_4 = (vec2(1f) - vec2<f32>((1f - _e57.x), _e60.y));
                }
            }
        }
    }
    let _e65: vec2<f32> = uv_4;
    return _e65;
}

fn main_1() {
    var centered: vec2<f32>;
    var pattern: vec2<f32>;
    var firstFrameOffset: f32 = 7f;
    var t: f32;
    var shape_uv: vec2<f32> = vec2(0f);
    var grain_uv: vec2<f32> = vec2(0f);
    var r: f32 = 0f;
    var cr: f32;
    var sr: f32;
    var graphicRotation: mat2x2<f32>;
    var graphicOffset: vec2<f32> = vec2<f32>(-0f, 0f);
    var givenBoxSize: vec2<f32> = vec2<f32>(0f, 0f);
    var patternBoxRatio: f32;
    var local_1: f32;
    var local_2: f32;
    var patternBoxGivenSize: vec2<f32>;
    var patternBoxNoFitBoxWidth: f32;
    var patternBoxScale: vec2<f32>;
    var shape: f32 = 0f;
    var wave: f32;
    var stripeIdx: f32;
    var rand: f32;
    var n2_2: f32;
    var tile: vec2<f32>;
    var distance1_: f32;
    var distance2_: f32;
    var outer: vec2<f32> = vec2(0.5f);
    var bl: vec2<f32>;
    var tr: vec2<f32>;
    var dist: f32;
    var waves: f32;
    var f1_traj: vec2<f32>;
    var f2_traj: vec2<f32>;
    var f3_traj: vec2<f32>;
    var f4_traj: vec2<f32>;
    var edge: f32;
    var d_1: f32;
    var pos: vec3<f32>;
    var lightPos: vec3<f32>;
    var baseNoise: f32;
    var fbmVals: vec4<f32>;
    var grainDist: f32;
    var rawNoise: f32;
    var noise: f32;
    var aa: f32;
    var totalShape: f32;
    var mixer: f32;
    var cntStop: i32 = 2i;
    var gradient: vec4<f32> = vec4<f32>(1f, 1f, 1f, 0.25f);
    var i_3: i32 = 1i;
    var localT: f32;
    var local_3: array<vec4<f32>, 7> = u_colors;
    var c_2: vec4<f32>;
    var color: vec3<f32>;
    var opacity: f32;
    var bgColor: vec3<f32> = vec3<f32>(0f, 0f, 0f);

    let _e25: vec2<f32> = bud_uv_1;
    let _e29: vec2<f32> = bud_size_1;
    let _e31: vec2<f32> = bud_size_1;
    centered = ((_e25 - vec2(0.5f)) * vec2<f32>((_e29.x / _e31.y), 1f));
    let _e38: vec2<f32> = centered;
    pattern = (_e38 * 5f);
    let _e42: f32 = bud_time_1;
    u_time = (_e42 * 0.12f);
    let _e45: vec2<f32> = bud_size_1;
    u_resolution = _e45;
    let _e46: vec2<f32> = centered;
    v_objectUV = _e46;
    let _e47: vec2<f32> = pattern;
    v_patternUV = _e47;
    let _e48: vec2<f32> = bud_size_1;
    v_objectBoxSize = _e48;
    let _e49: vec2<f32> = bud_size_1;
    v_patternBoxSize = _e49;
    let _e53: f32 = u_time;
    let _e54: f32 = firstFrameOffset;
    t = (0.1f * (_e53 + _e54));
    let _e70: f32 = r;
    cr = cos(_e70);
    let _e73: f32 = r;
    sr = sin(_e73);
    let _e76: f32 = cr;
    let _e77: f32 = sr;
    let _e78: f32 = sr;
    let _e80: f32 = cr;
    graphicRotation = mat2x2<f32>(vec2<f32>(_e76, _e77), vec2<f32>(-(_e78), _e80));
    if false {
        {
            let _e93: vec2<f32> = v_objectUV;
            shape_uv = _e93;
            let _e94: vec2<f32> = shape_uv;
            grain_uv = _e94;
            let _e95: mat2x2<f32> = graphicRotation;
            let _e97: vec2<f32> = grain_uv;
            grain_uv = (transpose(_e95) * _e97);
            let _e99: vec2<f32> = grain_uv;
            grain_uv = (_e99 * u_scale);
            let _e101: vec2<f32> = grain_uv;
            let _e102: vec2<f32> = graphicOffset;
            grain_uv = (_e101 - _e102);
            let _e104: vec2<f32> = grain_uv;
            let _e105: vec2<f32> = v_objectBoxSize;
            grain_uv = (_e104 * _e105);
            let _e107: vec2<f32> = grain_uv;
            grain_uv = (_e107 * 0.7f);
        }
    } else {
        {
            let _e111: vec2<f32> = v_patternUV;
            shape_uv = (0.5f * _e111);
            let _e114: vec2<f32> = v_patternUV;
            grain_uv = (100f * _e114);
            let _e116: mat2x2<f32> = graphicRotation;
            let _e118: vec2<f32> = grain_uv;
            grain_uv = (transpose(_e116) * _e118);
            let _e120: vec2<f32> = grain_uv;
            grain_uv = (_e120 * u_scale);
            if false {
                {
                    let _e129: vec2<f32> = givenBoxSize;
                    givenBoxSize = (max(_e129, vec2(1f)) * u_pixelRatio);
                    let _e134: vec2<f32> = givenBoxSize;
                    let _e136: vec2<f32> = givenBoxSize;
                    patternBoxRatio = (_e134.x / _e136.y);
                    if true {
                        let _e143: vec2<f32> = u_resolution;
                        local_1 = _e143.x;
                    } else {
                        let _e145: vec2<f32> = givenBoxSize;
                        local_1 = _e145.x;
                    }
                    let _e148: f32 = local_1;
                    if true {
                        let _e152: vec2<f32> = u_resolution;
                        local_2 = _e152.y;
                    } else {
                        let _e154: vec2<f32> = givenBoxSize;
                        local_2 = _e154.y;
                    }
                    let _e157: f32 = local_2;
                    patternBoxGivenSize = vec2<f32>(_e148, _e157);
                    let _e160: vec2<f32> = patternBoxGivenSize;
                    let _e162: vec2<f32> = patternBoxGivenSize;
                    patternBoxRatio = (_e160.x / _e162.y);
                    let _e165: f32 = patternBoxRatio;
                    let _e166: vec2<f32> = patternBoxGivenSize;
                    let _e168: f32 = patternBoxRatio;
                    let _e170: vec2<f32> = patternBoxGivenSize;
                    patternBoxNoFitBoxWidth = (_e165 * min((_e166.x / _e168), _e170.y));
                    let _e175: vec2<f32> = grain_uv;
                    let _e176: f32 = patternBoxNoFitBoxWidth;
                    let _e177: vec2<f32> = v_patternBoxSize;
                    grain_uv = (_e175 / vec2((_e176 / _e177.x)));
                }
            }
            let _e182: vec2<f32> = u_resolution;
            let _e184: vec2<f32> = v_patternBoxSize;
            patternBoxScale = (_e182.xy / _e184);
            let _e187: vec2<f32> = grain_uv;
            let _e188: vec2<f32> = graphicOffset;
            let _e189: vec2<f32> = patternBoxScale;
            grain_uv = (_e187 - (_e188 / _e189));
            let _e192: vec2<f32> = grain_uv;
            grain_uv = (_e192 * 1.6f);
        }
    }
    if true {
        {
            let _e201: vec2<f32> = shape_uv;
            let _e205: f32 = t;
            let _e210: vec2<f32> = shape_uv;
            let _e214: f32 = t;
            let _e222: f32 = t;
            wave = ((cos(((0.5f * _e201.x) - (4f * _e205))) * sin(((1.5f * _e210.x) + (2f * _e214)))) * (0.75f + (0.25f * cos((6f * _e222)))));
            let _e233: vec2<f32> = shape_uv;
            let _e235: f32 = wave;
            shape = (1f - smoothstep(-1f, 1f, (_e233.y + _e235)));
        }
    } else {
        if true {
            {
                let _e243: vec2<f32> = shape_uv;
                stripeIdx = floor(((2f * _e243.x) / 6.2831855f));
                let _e250: f32 = stripeIdx;
                let _e253: f32 = hash11_((_e250 * 100f));
                rand = _e253;
                let _e255: f32 = rand;
                let _e260: f32 = rand;
                rand = (sign((_e255 - 0.5f)) * pow((4f * abs(_e260)), 0.3f));
                let _e266: vec2<f32> = shape_uv;
                let _e269: vec2<f32> = shape_uv;
                let _e272: f32 = rand;
                let _e274: f32 = t;
                shape = (sin(_e266.x) * cos((_e269.y - ((5f * _e272) * _e274))));
                let _e279: f32 = shape;
                shape = pow(abs(_e279), 4f);
            }
        } else {
            if true {
                {
                    let _e286: vec2<f32> = shape_uv;
                    let _e290: f32 = t;
                    let _e294: f32 = valueNoiseR(((_e286 * 0.4f) - vec2((3.75f * _e290))));
                    n2_2 = _e294;
                    let _e297: vec2<f32> = shape_uv;
                    shape_uv.x = (_e297.x + 10f);
                    let _e301: vec2<f32> = shape_uv;
                    shape_uv = (_e301 * 0.6f);
                    let _e304: vec2<f32> = shape_uv;
                    let _e306: vec2<f32> = shape_uv;
                    let _e308: f32 = randomR(floor(_e306));
                    let _e309: vec2<f32> = truchet(fract(_e304), _e308);
                    tile = _e309;
                    let _e311: vec2<f32> = tile;
                    distance1_ = length(_e311);
                    let _e314: vec2<f32> = tile;
                    distance2_ = length((_e314 - vec2(1f)));
                    let _e320: f32 = n2_2;
                    n2_2 = (_e320 - 0.5f);
                    let _e323: f32 = n2_2;
                    n2_2 = (_e323 * 0.1f);
                    let _e328: f32 = distance1_;
                    let _e329: f32 = n2_2;
                    let _e335: f32 = distance1_;
                    let _e336: f32 = n2_2;
                    shape = (smoothstep(0.2f, 0.55f, (_e328 + _e329)) * (1f - smoothstep(0.45f, 0.8f, (_e335 - _e336))));
                    let _e341: f32 = shape;
                    let _e344: f32 = distance2_;
                    let _e345: f32 = n2_2;
                    let _e351: f32 = distance2_;
                    let _e352: f32 = n2_2;
                    shape = (_e341 + (smoothstep(0.2f, 0.55f, (_e344 + _e345)) * (1f - smoothstep(0.45f, 0.8f, (_e351 - _e352)))));
                    let _e358: f32 = shape;
                    shape = pow(_e358, 1.5f);
                }
            } else {
                if true {
                    {
                        let _e364: vec2<f32> = shape_uv;
                        shape_uv = (_e364 * 0.6f);
                        let _e372: vec2<f32> = outer;
                        let _e373: vec2<f32> = shape_uv;
                        let _e377: f32 = t;
                        let _e385: f32 = t;
                        bl = smoothstep(vec2(0f), _e372, (_e373 + vec2<f32>((0.1f + (0.1f * sin((3f * _e377)))), (0.2f - (0.1f * sin((5.25f * _e385)))))));
                        let _e396: vec2<f32> = outer;
                        let _e398: vec2<f32> = shape_uv;
                        tr = smoothstep(vec2(0f), _e396, (vec2(1f) - _e398));
                        let _e404: vec2<f32> = bl;
                        let _e406: vec2<f32> = bl;
                        let _e409: vec2<f32> = tr;
                        let _e412: vec2<f32> = tr;
                        shape = (1f - (((_e404.x * _e406.y) * _e409.x) * _e412.y));
                        let _e416: vec2<f32> = shape_uv;
                        shape_uv = -(_e416);
                        let _e420: vec2<f32> = outer;
                        let _e421: vec2<f32> = shape_uv;
                        let _e425: f32 = t;
                        let _e433: f32 = t;
                        bl = smoothstep(vec2(0f), _e420, (_e421 + vec2<f32>((0.1f + (0.1f * sin((3f * _e425)))), (0.2f - (0.1f * cos((5.25f * _e433)))))));
                        let _e443: vec2<f32> = outer;
                        let _e445: vec2<f32> = shape_uv;
                        tr = smoothstep(vec2(0f), _e443, (vec2(1f) - _e445));
                        let _e449: f32 = shape;
                        let _e450: vec2<f32> = bl;
                        let _e452: vec2<f32> = bl;
                        let _e455: vec2<f32> = tr;
                        let _e458: vec2<f32> = tr;
                        shape = (_e449 - (((_e450.x * _e452.y) * _e455.x) * _e458.y));
                        let _e465: f32 = shape;
                        shape = (1f - smoothstep(0f, 1f, _e465));
                    }
                } else {
                    if true {
                        {
                            let _e471: vec2<f32> = shape_uv;
                            shape_uv = (_e471 * 2f);
                            let _e475: vec2<f32> = shape_uv;
                            dist = length((0.4f * _e475));
                            let _e479: f32 = dist;
                            let _e485: f32 = t;
                            waves = ((sin(((pow(_e479, 1.2f) * 5f) - (3f * _e485))) * 0.5f) + 0.5f);
                            let _e494: f32 = waves;
                            shape = _e494;
                        }
                    } else {
                        if true {
                            {
                                let _e498: f32 = t;
                                t = (_e498 * 2f);
                                let _e503: f32 = t;
                                let _e509: f32 = t;
                                f1_traj = (0.25f * vec2<f32>((1.3f * sin(_e503)), (0.2f + (1.3f * cos(((0.6f * _e509) + 4f))))));
                                let _e521: f32 = t;
                                let _e527: f32 = t;
                                f2_traj = (0.2f * vec2<f32>((1.2f * sin(-(_e521))), (1.3f * sin((1.6f * _e527)))));
                                let _e538: f32 = t;
                                let _e544: f32 = t;
                                f3_traj = (0.25f * vec2<f32>((1.7f * cos((-0.6f * _e538))), cos((-1.6f * _e544))));
                                let _e553: f32 = t;
                                let _e560: f32 = t;
                                f4_traj = (0.3f * vec2<f32>((1.4f * cos((0.8f * _e553))), (1.2f * sin(((-0.6f * _e560) - 3f)))));
                                let _e573: vec2<f32> = shape_uv;
                                let _e574: vec2<f32> = f1_traj;
                                shape = (0.5f * pow((1f - clamp(0f, 1f, length((_e573 + _e574)))), 5f));
                                let _e582: f32 = shape;
                                let _e587: vec2<f32> = shape_uv;
                                let _e588: vec2<f32> = f2_traj;
                                shape = (_e582 + (0.5f * pow((1f - clamp(0f, 1f, length((_e587 + _e588)))), 5f)));
                                let _e597: f32 = shape;
                                let _e602: vec2<f32> = shape_uv;
                                let _e603: vec2<f32> = f3_traj;
                                shape = (_e597 + (0.5f * pow((1f - clamp(0f, 1f, length((_e602 + _e603)))), 5f)));
                                let _e612: f32 = shape;
                                let _e617: vec2<f32> = shape_uv;
                                let _e618: vec2<f32> = f4_traj;
                                shape = (_e612 + (0.5f * pow((1f - clamp(0f, 1f, length((_e617 + _e618)))), 5f)));
                                let _e629: f32 = shape;
                                shape = smoothstep(0f, 0.9f, _e629);
                                let _e633: f32 = shape;
                                edge = smoothstep(0.25f, 0.3f, _e633);
                                let _e637: f32 = shape;
                                let _e638: f32 = edge;
                                shape = mix(0f, _e637, _e638);
                            }
                        } else {
                            {
                                let _e640: vec2<f32> = shape_uv;
                                shape_uv = (_e640 * 2f);
                                let _e644: vec2<f32> = shape_uv;
                                d_1 = (1f - pow(length(_e644), 2f));
                                let _e650: vec2<f32> = shape_uv;
                                let _e651: f32 = d_1;
                                pos = vec3<f32>(_e650.x, _e650.y, sqrt(max(_e651, 0f)));
                                let _e660: f32 = t;
                                let _e665: f32 = t;
                                lightPos = normalize(vec3<f32>(cos((1.5f * _e660)), 0.8f, sin((1.25f * _e665))));
                                let _e673: vec3<f32> = lightPos;
                                let _e674: vec3<f32> = pos;
                                shape = (0.5f + (0.5f * dot(_e673, _e674)));
                                let _e678: f32 = shape;
                                let _e680: f32 = d_1;
                                shape = (_e678 * step(0f, _e680));
                            }
                        }
                    }
                }
            }
        }
    }
    let _e683: vec2<f32> = grain_uv;
    let _e686: f32 = snoise((_e683 * 0.5f));
    baseNoise = _e686;
    let _e689: vec2<f32> = grain_uv;
    let _e695: vec2<f32> = grain_uv;
    let _e698: vec2<f32> = grain_uv;
    let _e701: vec2<f32> = grain_uv;
    let _e704: vec2<f32> = rotate((0.4f * _e701), 2f);
    let _e705: vec4<f32> = fbmR(((0.002f * _e689) + vec2(10f)), (0.003f * _e695), (0.001f * _e698), _e704);
    fbmVals = _e705;
    let _e707: f32 = baseNoise;
    let _e708: vec2<f32> = grain_uv;
    let _e711: f32 = snoise((_e708 * 0.2f));
    let _e713: vec4<f32> = fbmVals;
    let _e716: vec4<f32> = fbmVals;
    grainDist = (((_e707 * _e711) - _e713.x) - _e716.y);
    let _e721: f32 = baseNoise;
    let _e723: vec4<f32> = fbmVals;
    let _e726: vec4<f32> = fbmVals;
    rawNoise = (((0.75f * _e721) - _e723.w) - _e726.z);
    let _e730: f32 = rawNoise;
    noise = clamp(_e730, 0f, 1f);
    let _e735: f32 = shape;
    let _e741: f32 = grainDist;
    shape = (_e735 + (0.4333333f * (_e741 + 0.5f)));
    let _e746: f32 = shape;
    let _e752: f32 = noise;
    shape = (_e746 + (1.4666667f * _e752));
    let _e755: f32 = shape;
    let _e756: f32 = fwidth(_e755);
    aa = _e756;
    let _e758: f32 = shape;
    shape = clamp((_e758 - 0.16666667f), 0f, 1f);
    let _e768: f32 = aa;
    let _e771: f32 = shape;
    totalShape = smoothstep(0f, (u_softness + (2f * _e768)), clamp((_e771 * u_colorsCount), 0f, 1f));
    let _e778: f32 = shape;
    mixer = (_e778 * 2f);
    let _e794: vec4<f32> = vec4<f32>(1f, 1f, 1f, 0.25f);
    let _e827: vec4<f32> = gradient;
    let _e829: vec4<f32> = gradient;
    let _e831: vec4<f32> = gradient;
    let _e833: vec3<f32> = (_e829.xyz * _e831.w);
    gradient.x = _e833.x;
    gradient.y = _e833.y;
    gradient.z = _e833.z;
    loop {
        let _e842: i32 = i_3;
        if !((_e842 < 7i)) {
            break;
        }
        {
            let _e849: i32 = i_3;
            let _e850: i32 = cntStop;
            if (_e849 > _e850) {
                break;
            }
            let _e852: f32 = mixer;
            let _e853: i32 = i_3;
            localT = clamp((_e852 - f32((_e853 - 1i))), 0f, 1f);
            let _e867: f32 = aa;
            let _e874: f32 = aa;
            let _e876: f32 = localT;
            localT = smoothstep((0.16999999f - _e867), (0.83000004f + _e874), _e876);
            let _e878: i32 = i_3;
            let _e882: vec4<f32> = local_3[_e878];
            c_2 = _e882;
            let _e884: vec4<f32> = c_2;
            let _e886: vec4<f32> = c_2;
            let _e888: vec4<f32> = c_2;
            let _e890: vec3<f32> = (_e886.xyz * _e888.w);
            c_2.x = _e890.x;
            c_2.y = _e890.y;
            c_2.z = _e890.z;
            let _e897: vec4<f32> = gradient;
            let _e898: vec4<f32> = c_2;
            let _e899: f32 = localT;
            gradient = mix(_e897, _e898, vec4(_e899));
        }
        continuing {
            let _e846: i32 = i_3;
            i_3 = (_e846 + 1i);
        }
    }
    let _e902: vec4<f32> = gradient;
    let _e904: f32 = totalShape;
    color = (_e902.xyz * _e904);
    let _e907: vec4<f32> = gradient;
    let _e909: f32 = totalShape;
    opacity = (_e907.w * _e909);
    let _e923: vec3<f32> = color;
    let _e924: vec3<f32> = bgColor;
    let _e926: f32 = opacity;
    color = (_e923 + (_e924 * (1f - _e926)));
    let _e930: f32 = opacity;
    let _e934: f32 = opacity;
    opacity = (_e930 + (0f * (1f - _e934)));
    let _e938: vec3<f32> = color;
    let _e939: f32 = opacity;
    fragColor = vec4<f32>(_e938.x, _e938.y, _e938.z, _e939);
    return;
}

fn paper_effect(bud_uv: vec2<f32>, bud_size: vec2<f32>, bud_time: f32) -> FragmentOutput {
    bud_uv_1 = bud_uv;
    bud_size_1 = bud_size;
    bud_time_1 = bud_time;
    main_1();
    let _e57: vec4<f32> = fragColor;
    return FragmentOutput(_e57);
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
