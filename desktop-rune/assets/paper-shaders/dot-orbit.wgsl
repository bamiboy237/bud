// Derived from Paper Shaders (Apache-2.0), Lost Coast Labs, Inc.
// Upstream 6a745ab08e96aadab785e52923bab84d41a5f9fe, packages/shaders/src/shaders/dot-orbit.ts.
// Translated by Naga; Bud ink palette, sizing, clock, and noise sampler adapted.
struct FragmentOutput {
    fragColor: vec4<f32>,
}

const u_colorBack: vec4<f32> = vec4(0f);
const u_colors: array<vec4<f32>, 10> = array<vec4<f32>, 10>(vec4<f32>(1f, 1f, 1f, 0.6f), vec4<f32>(1f, 1f, 1f, 0.8f), vec4<f32>(1f, 1f, 1f, 1f), vec4<f32>(1f, 1f, 1f, 0f), vec4<f32>(1f, 1f, 1f, 0f), vec4<f32>(1f, 1f, 1f, 0f), vec4<f32>(1f, 1f, 1f, 0f), vec4<f32>(1f, 1f, 1f, 0f), vec4<f32>(1f, 1f, 1f, 0f), vec4<f32>(1f, 1f, 1f, 0f));
const u_colorsCount: f32 = 3f;
const u_stepsPerColor: f32 = 2f;
const u_size: f32 = 0.52f;
const u_sizeRange: f32 = 0.2f;
const u_spreading: f32 = 0.48f;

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
    let _e17: f32 = th_1;
    let _e19: f32 = th_1;
    let _e21: f32 = th_1;
    let _e24: f32 = th_1;
    let _e29: vec2<f32> = uv_1;
    return (mat2x2<f32>(vec2<f32>(cos(_e17), sin(_e19)), vec2<f32>(-(sin(_e21)), cos(_e24))) * _e29);
}

fn randomR(p_2: vec2<f32>) -> f32 {
    var p_3: vec2<f32>;
    var uv_2: vec2<f32>;

    p_3 = p_2;
    let _e15: vec2<f32> = p_3;
    uv_2 = ((floor(_e15) / vec2(100f)) + vec2(0.5f));
    let _e24: vec2<f32> = uv_2;
    let _e26: vec4<f32> = bud_noise(fract(_e24));
    return _e26.x;
}

fn randomGB(p_4: vec2<f32>) -> vec2<f32> {
    var p_5: vec2<f32>;
    var uv_3: vec2<f32>;

    p_5 = p_4;
    let _e15: vec2<f32> = p_5;
    uv_3 = ((floor(_e15) / vec2(100f)) + vec2(0.5f));
    let _e24: vec2<f32> = uv_3;
    let _e26: vec4<f32> = bud_noise(fract(_e24));
    return _e26.yz;
}

fn voronoiShape(uv_4: vec2<f32>, time: f32) -> vec3<f32> {
    var uv_5: vec2<f32>;
    var time_1: f32;
    var i_uv: vec2<f32>;
    var f_uv: vec2<f32>;
    var spreading: f32 = 0.12f;
    var minDist: f32 = 1f;
    var randomizer: vec2<f32> = vec2(0f);
    var y: i32 = -1i;
    var x: i32;
    var tileOffset: vec2<f32>;
    var rand: vec2<f32>;
    var cellCenter: vec2<f32>;
    var dist: f32;

    uv_5 = uv_4;
    time_1 = time;
    let _e17: vec2<f32> = uv_5;
    i_uv = floor(_e17);
    let _e20: vec2<f32> = uv_5;
    f_uv = fract(_e20);
    loop {
        let _e35: i32 = y;
        if !((_e35 <= 1i)) {
            break;
        }
        {
            x = -1i;
            loop {
                let _e45: i32 = x;
                if !((_e45 <= 1i)) {
                    break;
                }
                {
                    let _e52: i32 = x;
                    let _e54: i32 = y;
                    tileOffset = vec2<f32>(f32(_e52), f32(_e54));
                    let _e58: vec2<f32> = i_uv;
                    let _e59: vec2<f32> = tileOffset;
                    let _e61: vec2<f32> = randomGB((_e58 + _e59));
                    rand = _e61;
                    cellCenter = vec2(0.5001f);
                    let _e68: vec2<f32> = cellCenter;
                    let _e69: f32 = spreading;
                    let _e70: f32 = time_1;
                    let _e72: vec2<f32> = rand;
                    cellCenter = (_e68 + (_e69 * cos((vec2(_e70) + (6.2831855f * _e72)))));
                    let _e79: vec2<f32> = cellCenter;
                    cellCenter = (_e79 - vec2(0.5f));
                    let _e83: vec2<f32> = cellCenter;
                    let _e84: vec2<f32> = rand;
                    let _e86: vec2<f32> = rand;
                    let _e89: f32 = randomR(vec2<f32>(_e84.x, _e86.y));
                    let _e91: f32 = time_1;
                    let _e94: vec2<f32> = rotate(_e83, (_e89 + (0.1f * _e91)));
                    cellCenter = _e94;
                    let _e95: vec2<f32> = cellCenter;
                    cellCenter = (_e95 + vec2(0.5f));
                    let _e99: vec2<f32> = tileOffset;
                    let _e100: vec2<f32> = cellCenter;
                    let _e102: vec2<f32> = f_uv;
                    dist = length(((_e99 + _e100) - _e102));
                    let _e106: f32 = dist;
                    let _e107: f32 = minDist;
                    if (_e106 < _e107) {
                        {
                            let _e109: f32 = dist;
                            minDist = _e109;
                            let _e110: vec2<f32> = rand;
                            randomizer = _e110;
                        }
                    }
                }
                continuing {
                    let _e49: i32 = x;
                    x = (_e49 + 1i);
                }
            }
        }
        continuing {
            let _e39: i32 = y;
            y = (_e39 + 1i);
        }
    }
    let _e111: f32 = minDist;
    let _e112: vec2<f32> = randomizer;
    return vec3<f32>(_e111, _e112.x, _e112.y);
}

fn main_1() {
    var centered: vec2<f32>;
    var pattern: vec2<f32>;
    var shape_uv: vec2<f32>;
    var firstFrameOffset: f32 = -10f;
    var t: f32;
    var voronoi: vec3<f32>;
    var radius: f32;
    var dist_1: f32;
    var edgeWidth: f32;
    var dots: f32;
    var shape: f32;
    var mixer: f32;
    var steps: f32 = 2f;
    var gradient: vec4<f32> = vec4<f32>(1f, 1f, 1f, 0.6f);
    var i: i32 = 1i;
    var localT: f32;
    var local: array<vec4<f32>, 10> = u_colors;
    var c_1: vec4<f32>;
    var localT_1: f32;
    var cFst: vec4<f32> = vec4<f32>(1f, 1f, 1f, 0.6f);
    var cLast: vec4<f32> = vec4<f32>(1f, 1f, 1f, 1f);
    var color: vec3<f32>;
    var opacity: f32;
    var bgColor: vec3<f32> = vec3<f32>(0f, 0f, 0f);

    let _e13: vec2<f32> = bud_uv_1;
    let _e17: vec2<f32> = bud_size_1;
    let _e19: vec2<f32> = bud_size_1;
    centered = ((_e13 - vec2(0.5f)) * vec2<f32>((_e17.x / _e19.y), 1f));
    let _e26: vec2<f32> = centered;
    pattern = (_e26 * 10f);
    let _e30: f32 = bud_time_1;
    u_time = (_e30 * 0.12f);
    let _e33: vec2<f32> = pattern;
    v_patternUV = _e33;
    let _e34: vec2<f32> = v_patternUV;
    shape_uv = _e34;
    let _e36: vec2<f32> = shape_uv;
    shape_uv = (_e36 * 1.5f);
    let _e42: f32 = u_time;
    let _e43: f32 = firstFrameOffset;
    t = (_e42 + _e43);
    let _e46: vec2<f32> = shape_uv;
    let _e47: f32 = t;
    let _e48: vec3<f32> = voronoiShape(_e46, _e47);
    voronoi = (_e48 + vec3(0.0001f));
    let _e61: f32 = voronoi.z;
    radius = (0.13f - (0.1f * _e61));
    let _e67: f32 = voronoi.x;
    dist_1 = _e67;
    let _e69: f32 = dist_1;
    let _e70: f32 = fwidth(_e69);
    edgeWidth = _e70;
    let _e73: f32 = radius;
    let _e74: f32 = edgeWidth;
    let _e76: f32 = radius;
    let _e77: f32 = edgeWidth;
    let _e79: f32 = dist_1;
    dots = (1f - smoothstep((_e73 - _e74), (_e76 + _e77), _e79));
    let _e85: f32 = voronoi.y;
    shape = _e85;
    let _e87: f32 = shape;
    mixer = ((_e87 - 0.16666667f) * u_colorsCount);
    let _e103: vec4<f32> = vec4<f32>(1f, 1f, 1f, 0.6f);
    let _e151: vec4<f32> = gradient;
    let _e153: vec4<f32> = gradient;
    let _e155: vec4<f32> = gradient;
    let _e157: vec3<f32> = (_e153.xyz * _e155.w);
    gradient.x = _e157.x;
    gradient.y = _e157.y;
    gradient.z = _e157.z;
    loop {
        let _e166: i32 = i;
        if !((_e166 < 10i)) {
            break;
        }
        {
            let _e173: i32 = i;
            if (_e173 >= 3i) {
                break;
            }
            let _e177: f32 = mixer;
            let _e178: i32 = i;
            localT = clamp((_e177 - f32((_e178 - 1i))), 0f, 1f);
            let _e187: f32 = localT;
            let _e188: f32 = steps;
            let _e191: f32 = steps;
            localT = (round((_e187 * _e188)) / _e191);
            let _e193: i32 = i;
            let _e197: vec4<f32> = local[_e193];
            c_1 = _e197;
            let _e199: vec4<f32> = c_1;
            let _e201: vec4<f32> = c_1;
            let _e203: vec4<f32> = c_1;
            let _e205: vec3<f32> = (_e201.xyz * _e203.w);
            c_1.x = _e205.x;
            c_1.y = _e205.y;
            c_1.z = _e205.z;
            let _e212: vec4<f32> = gradient;
            let _e213: vec4<f32> = c_1;
            let _e214: f32 = localT;
            gradient = mix(_e212, _e213, vec4(_e214));
        }
        continuing {
            let _e170: i32 = i;
            i = (_e170 + 1i);
        }
    }
    let _e217: f32 = mixer;
    let _e220: f32 = mixer;
    if ((_e217 < 0f) || (_e220 > 2f)) {
        {
            let _e226: f32 = mixer;
            localT_1 = (_e226 + 1f);
            let _e230: f32 = mixer;
            if (_e230 > 2f) {
                {
                    let _e235: f32 = mixer;
                    localT_1 = (_e235 - 2f);
                }
            }
            let _e240: f32 = localT_1;
            let _e241: f32 = steps;
            let _e244: f32 = steps;
            localT_1 = (round((_e240 * _e241)) / _e244);
            let _e251: vec4<f32> = vec4<f32>(1f, 1f, 1f, 0.6f);
            let _e299: vec4<f32> = cFst;
            let _e301: vec4<f32> = cFst;
            let _e303: vec4<f32> = cFst;
            let _e305: vec3<f32> = (_e301.xyz * _e303.w);
            cFst.x = _e305.x;
            cFst.y = _e305.y;
            cFst.z = _e305.z;
            let _e330: vec4<f32> = vec4<f32>(1f, 1f, 1f, 1f);
            let _e368: vec4<f32> = cLast;
            let _e370: vec4<f32> = cLast;
            let _e372: vec4<f32> = cLast;
            let _e374: vec3<f32> = (_e370.xyz * _e372.w);
            cLast.x = _e374.x;
            cLast.y = _e374.y;
            cLast.z = _e374.z;
            let _e381: vec4<f32> = cLast;
            let _e382: vec4<f32> = cFst;
            let _e383: f32 = localT_1;
            gradient = mix(_e381, _e382, vec4(_e383));
        }
    }
    let _e386: vec4<f32> = gradient;
    let _e388: f32 = dots;
    color = (_e386.xyz * _e388);
    let _e391: vec4<f32> = gradient;
    let _e393: f32 = dots;
    opacity = (_e391.w * _e393);
    let _e407: vec3<f32> = color;
    let _e408: vec3<f32> = bgColor;
    let _e410: f32 = opacity;
    color = (_e407 + (_e408 * (1f - _e410)));
    let _e414: f32 = opacity;
    let _e418: f32 = opacity;
    opacity = (_e414 + (0f * (1f - _e418)));
    let _e422: vec3<f32> = color;
    let _e423: f32 = opacity;
    fragColor = vec4<f32>(_e422.x, _e422.y, _e422.z, _e423);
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
