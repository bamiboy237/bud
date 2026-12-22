// Derived from Paper Shaders (Apache-2.0), Lost Coast Labs, Inc.
// Upstream 6a745ab08e96aadab785e52923bab84d41a5f9fe, packages/shaders/src/shaders/voronoi.ts.
// Translated by Naga; Bud ink palette, sizing, clock, and noise sampler adapted.
struct FragmentOutput {
    fragColor: vec4<f32>,
}

const u_scale: f32 = 1f;
const u_colors: array<vec4<f32>, 5> = array<vec4<f32>, 5>(vec4<f32>(1f, 1f, 1f, 0.06f), vec4<f32>(1f, 1f, 1f, 0.18f), vec4<f32>(1f, 1f, 1f, 0.32f), vec4<f32>(1f, 1f, 1f, 0f), vec4<f32>(1f, 1f, 1f, 0f));
const u_colorsCount: f32 = 3f;
const u_stepsPerColor: f32 = 2f;
const u_colorGlow: vec4<f32> = vec4<f32>(1f, 1f, 1f, 0.2f);
const u_colorGap: vec4<f32> = vec4<f32>(1f, 1f, 1f, 0.8f);
const u_distortion: f32 = 0.38f;
const u_gap: f32 = 0.018f;
const u_glow: f32 = 0.4f;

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

fn randomGB(p_2: vec2<f32>) -> vec2<f32> {
    var p_3: vec2<f32>;
    var uv: vec2<f32>;

    p_3 = p_2;
    let _e17: vec2<f32> = p_3;
    uv = ((floor(_e17) / vec2(100f)) + vec2(0.5f));
    let _e26: vec2<f32> = uv;
    let _e28: vec4<f32> = bud_noise(fract(_e26));
    return _e28.yz;
}

fn voronoi(x: vec2<f32>, t: f32) -> vec4<f32> {
    var x_1: vec2<f32>;
    var t_1: f32;
    var ip: vec2<f32>;
    var fp: vec2<f32>;
    var mg: vec2<f32>;
    var mr: vec2<f32>;
    var md: f32 = 8f;
    var rand: f32 = 0f;
    var j: i32 = -1i;
    var i: i32;
    var g: vec2<f32>;
    var o: vec2<f32>;
    var raw_hash: f32;
    var r: vec2<f32>;
    var d: f32;
    var j_1: i32 = -2i;
    var i_1: i32;
    var g_1: vec2<f32>;
    var o_1: vec2<f32>;
    var r_1: vec2<f32>;

    x_1 = x;
    t_1 = t;
    let _e19: vec2<f32> = x_1;
    ip = floor(_e19);
    let _e22: vec2<f32> = x_1;
    fp = fract(_e22);
    loop {
        let _e34: i32 = j;
        if !((_e34 <= 1i)) {
            break;
        }
        {
            i = -1i;
            loop {
                let _e44: i32 = i;
                if !((_e44 <= 1i)) {
                    break;
                }
                {
                    let _e51: i32 = i;
                    let _e53: i32 = j;
                    g = vec2<f32>(f32(_e51), f32(_e53));
                    let _e57: vec2<f32> = ip;
                    let _e58: vec2<f32> = g;
                    let _e60: vec2<f32> = randomGB((_e57 + _e58));
                    o = _e60;
                    let _e62: vec2<f32> = o;
                    raw_hash = _e62.x;
                    let _e66: f32 = t_1;
                    let _e68: vec2<f32> = o;
                    o = (vec2(0.5f) + (u_distortion * sin((vec2(_e66) + (6.2831855f * _e68)))));
                    let _e76: vec2<f32> = g;
                    let _e77: vec2<f32> = o;
                    let _e79: vec2<f32> = fp;
                    r = ((_e76 + _e77) - _e79);
                    let _e82: vec2<f32> = r;
                    let _e83: vec2<f32> = r;
                    d = dot(_e82, _e83);
                    let _e86: f32 = d;
                    let _e87: f32 = md;
                    if (_e86 < _e87) {
                        {
                            let _e89: f32 = d;
                            md = _e89;
                            let _e90: vec2<f32> = r;
                            mr = _e90;
                            let _e91: vec2<f32> = g;
                            mg = _e91;
                            let _e92: f32 = raw_hash;
                            rand = _e92;
                        }
                    }
                }
                continuing {
                    let _e48: i32 = i;
                    i = (_e48 + 1i);
                }
            }
        }
        continuing {
            let _e38: i32 = j;
            j = (_e38 + 1i);
        }
    }
    md = 8f;
    loop {
        let _e97: i32 = j_1;
        if !((_e97 <= 2i)) {
            break;
        }
        {
            i_1 = -2i;
            loop {
                let _e107: i32 = i_1;
                if !((_e107 <= 2i)) {
                    break;
                }
                {
                    let _e114: vec2<f32> = mg;
                    let _e115: i32 = i_1;
                    let _e117: i32 = j_1;
                    g_1 = (_e114 + vec2<f32>(f32(_e115), f32(_e117)));
                    let _e122: vec2<f32> = ip;
                    let _e123: vec2<f32> = g_1;
                    let _e125: vec2<f32> = randomGB((_e122 + _e123));
                    o_1 = _e125;
                    let _e128: f32 = t_1;
                    let _e130: vec2<f32> = o_1;
                    o_1 = (vec2(0.5f) + (u_distortion * sin((vec2(_e128) + (6.2831855f * _e130)))));
                    let _e138: vec2<f32> = g_1;
                    let _e139: vec2<f32> = o_1;
                    let _e141: vec2<f32> = fp;
                    r_1 = ((_e138 + _e139) - _e141);
                    let _e144: vec2<f32> = mr;
                    let _e145: vec2<f32> = r_1;
                    let _e147: vec2<f32> = mr;
                    let _e148: vec2<f32> = r_1;
                    if (dot((_e144 - _e145), (_e147 - _e148)) > 0.00001f) {
                        {
                            let _e153: f32 = md;
                            let _e155: vec2<f32> = mr;
                            let _e156: vec2<f32> = r_1;
                            let _e159: vec2<f32> = r_1;
                            let _e160: vec2<f32> = mr;
                            md = min(_e153, dot((0.5f * (_e155 + _e156)), normalize((_e159 - _e160))));
                        }
                    }
                }
                continuing {
                    let _e111: i32 = i_1;
                    i_1 = (_e111 + 1i);
                }
            }
        }
        continuing {
            let _e101: i32 = j_1;
            j_1 = (_e101 + 1i);
        }
    }
    let _e165: f32 = md;
    let _e166: vec2<f32> = mr;
    let _e167: f32 = rand;
    return vec4<f32>(_e165, _e166.x, _e166.y, _e167);
}

fn main_1() {
    var centered: vec2<f32>;
    var pattern: vec2<f32>;
    var shape_uv: vec2<f32>;
    var t_2: f32;
    var voronoiRes: vec4<f32>;
    var shape: f32;
    var mixer: f32;
    var steps: f32 = 2f;
    var gradient: vec4<f32> = vec4<f32>(1f, 1f, 1f, 0.06f);
    var i_2: i32 = 1i;
    var localT: f32;
    var local: array<vec4<f32>, 5> = u_colors;
    var c_1: vec4<f32>;
    var localT_1: f32;
    var cFst: vec4<f32> = vec4<f32>(1f, 1f, 1f, 0.06f);
    var cLast: vec4<f32> = vec4<f32>(1f, 1f, 1f, 0.32f);
    var cellColor: vec3<f32>;
    var cellOpacity: f32;
    var glows: f32;
    var color: vec3<f32>;
    var opacity: f32;
    var edge: f32;
    var smoothEdge: f32 = 0.010089999f;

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
    shape_uv = _e36;
    let _e38: vec2<f32> = shape_uv;
    shape_uv = (_e38 * 1.25f);
    let _e41: f32 = u_time;
    t_2 = _e41;
    let _e43: vec2<f32> = shape_uv;
    let _e44: f32 = t_2;
    let _e45: vec4<f32> = voronoi(_e43, _e44);
    voronoiRes = _e45;
    let _e47: vec4<f32> = voronoiRes;
    shape = clamp(_e47.w, 0f, 1f);
    let _e53: f32 = shape;
    mixer = ((_e53 - 0.16666667f) * u_colorsCount);
    let _e69: vec4<f32> = vec4<f32>(1f, 1f, 1f, 0.06f);
    let _e92: vec4<f32> = gradient;
    let _e94: vec4<f32> = gradient;
    let _e96: vec4<f32> = gradient;
    let _e98: vec3<f32> = (_e94.xyz * _e96.w);
    gradient.x = _e98.x;
    gradient.y = _e98.y;
    gradient.z = _e98.z;
    loop {
        let _e107: i32 = i_2;
        if !((_e107 < 5i)) {
            break;
        }
        {
            let _e114: i32 = i_2;
            if (_e114 >= 3i) {
                break;
            }
            let _e118: f32 = mixer;
            let _e119: i32 = i_2;
            localT = clamp((_e118 - f32((_e119 - 1i))), 0f, 1f);
            let _e128: f32 = localT;
            let _e129: f32 = steps;
            let _e132: f32 = steps;
            localT = (round((_e128 * _e129)) / _e132);
            let _e134: i32 = i_2;
            let _e138: vec4<f32> = local[_e134];
            c_1 = _e138;
            let _e140: vec4<f32> = c_1;
            let _e142: vec4<f32> = c_1;
            let _e144: vec4<f32> = c_1;
            let _e146: vec3<f32> = (_e142.xyz * _e144.w);
            c_1.x = _e146.x;
            c_1.y = _e146.y;
            c_1.z = _e146.z;
            let _e153: vec4<f32> = gradient;
            let _e154: vec4<f32> = c_1;
            let _e155: f32 = localT;
            gradient = mix(_e153, _e154, vec4(_e155));
        }
        continuing {
            let _e111: i32 = i_2;
            i_2 = (_e111 + 1i);
        }
    }
    let _e158: f32 = mixer;
    let _e161: f32 = mixer;
    if ((_e158 < 0f) || (_e161 > 2f)) {
        {
            let _e167: f32 = mixer;
            localT_1 = (_e167 + 1f);
            let _e171: f32 = mixer;
            if (_e171 > 2f) {
                {
                    let _e176: f32 = mixer;
                    localT_1 = (_e176 - 2f);
                }
            }
            let _e181: f32 = localT_1;
            let _e182: f32 = steps;
            let _e185: f32 = steps;
            localT_1 = (round((_e181 * _e182)) / _e185);
            let _e192: vec4<f32> = vec4<f32>(1f, 1f, 1f, 0.06f);
            let _e215: vec4<f32> = cFst;
            let _e217: vec4<f32> = cFst;
            let _e219: vec4<f32> = cFst;
            let _e221: vec3<f32> = (_e217.xyz * _e219.w);
            cFst.x = _e221.x;
            cFst.y = _e221.y;
            cFst.z = _e221.z;
            let _e246: vec4<f32> = vec4<f32>(1f, 1f, 1f, 0.32f);
            let _e259: vec4<f32> = cLast;
            let _e261: vec4<f32> = cLast;
            let _e263: vec4<f32> = cLast;
            let _e265: vec3<f32> = (_e261.xyz * _e263.w);
            cLast.x = _e265.x;
            cLast.y = _e265.y;
            cLast.z = _e265.z;
            let _e272: vec4<f32> = cLast;
            let _e273: vec4<f32> = cFst;
            let _e274: f32 = localT_1;
            gradient = mix(_e272, _e273, vec4(_e274));
        }
    }
    let _e277: vec4<f32> = gradient;
    cellColor = _e277.xyz;
    let _e280: vec4<f32> = gradient;
    cellOpacity = _e280.w;
    let _e283: vec4<f32> = voronoiRes;
    glows = length((_e283.yz * u_glow));
    let _e288: f32 = glows;
    glows = pow(_e288, 1.5f);
    let _e291: vec3<f32> = cellColor;
    let _e313: f32 = glows;
    color = mix(_e291, vec3<f32>(0.2f, 0.2f, 0.2f), vec3((0.2f * _e313)));
    let _e318: f32 = cellOpacity;
    let _e324: f32 = glows;
    opacity = (_e318 + (0.2f * _e324));
    let _e328: vec4<f32> = voronoiRes;
    edge = _e328.x;
    let _e343: f32 = smoothEdge;
    let _e345: f32 = smoothEdge;
    let _e347: f32 = edge;
    edge = smoothstep((u_gap - _e343), (u_gap + _e345), _e347);
    let _e365: vec3<f32> = color;
    let _e366: f32 = edge;
    color = mix(vec3<f32>(0.8f, 0.8f, 0.8f), _e365, vec3(_e366));
    let _e374: f32 = opacity;
    let _e375: f32 = edge;
    opacity = mix(0.8f, _e374, _e375);
    let _e377: vec3<f32> = color;
    let _e378: f32 = opacity;
    fragColor = vec4<f32>(_e377.x, _e377.y, _e377.z, _e378);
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
