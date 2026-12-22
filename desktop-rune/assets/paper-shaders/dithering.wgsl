// Derived from Paper Shaders (Apache-2.0), Lost Coast Labs, Inc.
// Upstream 6a745ab08e96aadab785e52923bab84d41a5f9fe, packages/shaders/src/shaders/dithering.ts.
// Translated by Naga; Bud ink palette, sizing, clock, and noise sampler adapted.
struct FragmentOutput {
    fragColor: vec4<f32>,
}

const u_pixelRatio: f32 = 1f;
const u_originX: f32 = 0.5f;
const u_originY: f32 = 0.5f;
const u_worldWidth: f32 = 0f;
const u_worldHeight: f32 = 0f;
const u_fit: f32 = 0f;
const u_scale: f32 = 0.32f;
const u_rotation: f32 = 0f;
const u_offsetX: f32 = 0f;
const u_offsetY: f32 = 0f;
const u_pxSize: f32 = 3f;
const u_colorBack: vec4<f32> = vec4(0f);
const u_colorFront: vec4<f32> = vec4(1f);
const u_shape: f32 = 1f;
const u_type: f32 = 4f;
const bayer2x2_: array<i32, 4> = array<i32, 4>(0i, 2i, 3i, 1i);
const bayer4x4_: array<i32, 16> = array<i32, 16>(0i, 8i, 2i, 10i, 12i, 4i, 14i, 6i, 3i, 11i, 1i, 9i, 15i, 7i, 13i, 5i);
const bayer8x8_: array<i32, 64> = array<i32, 64>(0i, 32i, 8i, 40i, 2i, 34i, 10i, 42i, 48i, 16i, 56i, 24i, 50i, 18i, 58i, 26i, 12i, 44i, 4i, 36i, 14i, 46i, 6i, 38i, 60i, 28i, 52i, 20i, 62i, 30i, 54i, 22i, 3i, 35i, 11i, 43i, 1i, 33i, 9i, 41i, 51i, 19i, 59i, 27i, 49i, 17i, 57i, 25i, 15i, 47i, 7i, 39i, 13i, 45i, 5i, 37i, 63i, 31i, 55i, 23i, 61i, 29i, 53i, 21i);

var<private> bud_uv_1: vec2<f32>;
var<private> bud_size_1: vec2<f32>;
var<private> bud_time_1: f32;
var<private> u_time: f32;
var<private> u_resolution: vec2<f32>;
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
    let _e23: vec3<f32> = x_1;
    let _e29: vec3<f32> = x_1;
    let _e30: vec3<f32> = (((_e23 * 34f) + vec3(1f)) * _e29);
    let _e32: vec3<f32> = vec3(289f);
    return (_e30 - (floor((_e30 / _e32)) * _e32));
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
    let _e30: vec2<f32> = v_2;
    let _e31: vec2<f32> = v_2;
    let _e32: vec4<f32> = C;
    i = floor((_e30 + vec2(dot(_e31, _e32.yy))));
    let _e39: vec2<f32> = v_2;
    let _e40: vec2<f32> = i;
    let _e42: vec2<f32> = i;
    let _e43: vec4<f32> = C;
    x0_ = ((_e39 - _e40) + vec2(dot(_e42, _e43.xx)));
    let _e50: vec2<f32> = x0_;
    let _e52: vec2<f32> = x0_;
    if (_e50.x > _e52.y) {
        local = vec2<f32>(1f, 0f);
    } else {
        local = vec2<f32>(0f, 1f);
    }
    let _e62: vec2<f32> = local;
    i1_ = _e62;
    let _e63: vec2<f32> = x0_;
    let _e65: vec4<f32> = C;
    x12_ = (_e63.xyxy + _e65.xxzz);
    let _e69: vec4<f32> = x12_;
    let _e71: vec4<f32> = x12_;
    let _e73: vec2<f32> = i1_;
    let _e74: vec2<f32> = (_e71.xy - _e73);
    x12_.x = _e74.x;
    x12_.y = _e74.y;
    let _e79: vec2<f32> = i;
    let _e81: vec2<f32> = vec2(289f);
    i = (_e79 - (floor((_e79 / _e81)) * _e81));
    let _e86: vec2<f32> = i;
    let _e89: vec2<f32> = i1_;
    let _e95: vec3<f32> = permute((vec3(_e86.y) + vec3<f32>(0f, _e89.y, 1f)));
    let _e96: vec2<f32> = i;
    let _e101: vec2<f32> = i1_;
    let _e106: vec3<f32> = permute(((_e95 + vec3(_e96.x)) + vec3<f32>(0f, _e101.x, 1f)));
    p_2 = _e106;
    let _e109: vec2<f32> = x0_;
    let _e110: vec2<f32> = x0_;
    let _e112: vec4<f32> = x12_;
    let _e114: vec4<f32> = x12_;
    let _e117: vec4<f32> = x12_;
    let _e119: vec4<f32> = x12_;
    m = max((vec3(0.5f) - vec3<f32>(dot(_e109, _e110), dot(_e112.xy, _e114.xy), dot(_e117.zw, _e119.zw))), vec3(0f));
    let _e129: vec3<f32> = m;
    let _e130: vec3<f32> = m;
    m = (_e129 * _e130);
    let _e132: vec3<f32> = m;
    let _e133: vec3<f32> = m;
    m = (_e132 * _e133);
    let _e136: vec3<f32> = p_2;
    let _e137: vec4<f32> = C;
    x_2 = ((2f * fract((_e136 * _e137.www))) - vec3(1f));
    let _e146: vec3<f32> = x_2;
    h = (abs(_e146) - vec3(0.5f));
    let _e152: vec3<f32> = x_2;
    ox = floor((_e152 + vec3(0.5f)));
    let _e158: vec3<f32> = x_2;
    let _e159: vec3<f32> = ox;
    a0_ = (_e158 - _e159);
    let _e162: vec3<f32> = m;
    let _e165: vec3<f32> = a0_;
    let _e166: vec3<f32> = a0_;
    let _e168: vec3<f32> = h;
    let _e169: vec3<f32> = h;
    m = (_e162 * (vec3(1.7928429f) - (0.85373473f * ((_e165 * _e166) + (_e168 * _e169)))));
    let _e178: vec3<f32> = a0_;
    let _e180: vec2<f32> = x0_;
    let _e183: vec3<f32> = h;
    let _e185: vec2<f32> = x0_;
    g.x = ((_e178.x * _e180.x) + (_e183.x * _e185.y));
    let _e189: vec3<f32> = g;
    let _e191: vec3<f32> = a0_;
    let _e193: vec4<f32> = x12_;
    let _e196: vec3<f32> = h;
    let _e198: vec4<f32> = x12_;
    let _e201: vec2<f32> = ((_e191.yz * _e193.xz) + (_e196.yz * _e198.yw));
    g.y = _e201.x;
    g.z = _e201.y;
    let _e207: vec3<f32> = m;
    let _e208: vec3<f32> = g;
    return (130f * dot(_e207, _e208));
}

fn hash11_(p_3: f32) -> f32 {
    var p_4: f32;

    p_4 = p_3;
    let _e23: f32 = p_4;
    p_4 = (fract((_e23 * 0.3183099f)) + 0.1f);
    let _e29: f32 = p_4;
    let _e30: f32 = p_4;
    p_4 = (_e29 * (_e30 + 19.19f));
    let _e34: f32 = p_4;
    let _e35: f32 = p_4;
    return fract((_e34 * _e35));
}

fn hash21_(p_5: vec2<f32>) -> f32 {
    var p_6: vec2<f32>;

    p_6 = p_5;
    let _e23: vec2<f32> = p_6;
    p_6 = (fract((_e23 * vec2<f32>(0.3183099f, 0.3678794f))) + vec2(0.1f));
    let _e32: vec2<f32> = p_6;
    let _e33: vec2<f32> = p_6;
    let _e34: vec2<f32> = p_6;
    p_6 = (_e32 + vec2(dot(_e33, (_e34 + vec2(19.19f)))));
    let _e41: vec2<f32> = p_6;
    let _e43: vec2<f32> = p_6;
    return fract((_e41.x * _e43.y));
}

fn getSimplexNoise(uv: vec2<f32>, t: f32) -> f32 {
    var uv_1: vec2<f32>;
    var t_1: f32;
    var noise: f32;

    uv_1 = uv;
    t_1 = t;
    let _e26: vec2<f32> = uv_1;
    let _e29: f32 = t_1;
    let _e33: f32 = snoise((_e26 - vec2<f32>(0f, (0.3f * _e29))));
    noise = (0.5f * _e33);
    let _e36: f32 = noise;
    let _e39: vec2<f32> = uv_1;
    let _e43: f32 = t_1;
    let _e47: f32 = snoise(((2f * _e39) + vec2<f32>(0f, (0.32f * _e43))));
    noise = (_e36 + (0.5f * _e47));
    let _e50: f32 = noise;
    return _e50;
}

fn getBayerValue(uv_2: vec2<f32>, size: i32) -> f32 {
    var uv_3: vec2<f32>;
    var size_1: i32;
    var pos: vec2<i32>;
    var index: i32;
    var local_1: array<i32, 4> = bayer2x2_;
    var local_2: array<i32, 16> = bayer4x4_;
    var local_3: array<i32, 64> = bayer8x8_;

    uv_3 = uv_2;
    size_1 = size;
    let _e28: vec2<f32> = uv_3;
    let _e29: i32 = size_1;
    let _e34: i32 = size_1;
    pos = vec2<i32>((fract((_e28 / vec2(f32(_e29)))) * f32(_e34)));
    let _e39: vec2<i32> = pos;
    let _e41: i32 = size_1;
    let _e43: vec2<i32> = pos;
    index = ((_e39.y * _e41) + _e43.x);
    let _e47: i32 = size_1;
    if (_e47 == 2i) {
        {
            let _e50: i32 = index;
            let _e54: i32 = local_1[_e50];
            return (f32(_e54) / 4f);
        }
    } else {
        let _e58: i32 = size_1;
        if (_e58 == 4i) {
            {
                let _e61: i32 = index;
                let _e65: i32 = local_2[_e61];
                return (f32(_e65) / 16f);
            }
        } else {
            let _e69: i32 = size_1;
            if (_e69 == 8i) {
                {
                    let _e72: i32 = index;
                    let _e76: i32 = local_3[_e72];
                    return (f32(_e76) / 64f);
                }
            }
        }
    }
    return 0f;
}

fn main_1() {
    var centered: vec2<f32>;
    var pattern: vec2<f32>;
    var t_2: f32;
    var pxSize: f32 = 3f;
    var pxSizeUV: vec2<f32>;
    var canvasPixelizedUV: vec2<f32>;
    var normalizedUV: vec2<f32>;
    var ditheringNoiseUV: vec2<f32>;
    var shapeUV: vec2<f32>;
    var boxOrigin: vec2<f32> = vec2<f32>(0f, 0f);
    var givenBoxSize: vec2<f32> = vec2<f32>(0f, 0f);
    var r: f32 = 0f;
    var graphicRotation: mat2x2<f32>;
    var graphicOffset: vec2<f32> = vec2<f32>(-0f, 0f);
    var patternBoxRatio: f32;
    var local_4: f32;
    var local_5: f32;
    var boxSize: vec2<f32>;
    var objectBoxSize: vec2<f32> = vec2(0f);
    var objectWorldScale: vec2<f32>;
    var patternBoxSize: vec2<f32> = vec2(0f);
    var patternWorldNoFitBoxWidth: f32;
    var patternWorldScale: vec2<f32>;
    var shape: f32 = 0f;
    var i_1: f32 = 1f;
    var stripeIdx: f32;
    var rand: f32;
    var wave: f32;
    var dist: f32;
    var waves: f32;
    var l: f32;
    var angle: f32;
    var twist: f32 = 1.2f;
    var offset: f32;
    var mid: f32;
    var d: f32;
    var pos_1: vec3<f32>;
    var lightPos: vec3<f32>;
    var type_20: i32 = 4i;
    var dithering: f32 = 0f;
    var res: f32;
    var fgColor: vec3<f32> = vec3<f32>(1f, 1f, 1f);
    var fgOpacity: f32 = 1f;
    var bgColor: vec3<f32> = vec3<f32>(0f, 0f, 0f);
    var bgOpacity: f32 = 0f;
    var color: vec3<f32>;
    var opacity: f32;

    let _e24: vec2<f32> = bud_uv_1;
    let _e28: vec2<f32> = bud_size_1;
    let _e30: vec2<f32> = bud_size_1;
    centered = ((_e24 - vec2(0.5f)) * vec2<f32>((_e28.x / _e30.y), 1f));
    let _e37: vec2<f32> = centered;
    pattern = (_e37 * 5f);
    let _e41: f32 = bud_time_1;
    u_time = (_e41 * 0.12f);
    let _e44: vec2<f32> = bud_size_1;
    u_resolution = _e44;
    let _e46: f32 = u_time;
    t_2 = (0.5f * _e46);
    let _e53: vec2<f32> = bud_uv_1;
    let _e54: vec2<f32> = bud_size_1;
    let _e57: vec2<f32> = u_resolution;
    pxSizeUV = ((_e53 * _e54) - (0.5f * _e57));
    let _e61: vec2<f32> = pxSizeUV;
    let _e62: f32 = pxSize;
    pxSizeUV = (_e61 / vec2(_e62));
    let _e65: vec2<f32> = pxSizeUV;
    let _e70: f32 = pxSize;
    canvasPixelizedUV = ((floor(_e65) + vec2(0.5f)) * _e70);
    let _e73: vec2<f32> = canvasPixelizedUV;
    let _e74: vec2<f32> = u_resolution;
    normalizedUV = (_e73 / _e74);
    let _e77: vec2<f32> = canvasPixelizedUV;
    ditheringNoiseUV = _e77;
    let _e79: vec2<f32> = normalizedUV;
    shapeUV = _e79;
    let _e93: vec2<f32> = givenBoxSize;
    givenBoxSize = (max(_e93, vec2(1f)) * u_pixelRatio);
    let _e104: f32 = r;
    let _e106: f32 = r;
    let _e108: f32 = r;
    let _e111: f32 = r;
    graphicRotation = mat2x2<f32>(vec2<f32>(cos(_e104), sin(_e106)), vec2<f32>(-(sin(_e108)), cos(_e111)));
    let _e122: vec2<f32> = givenBoxSize;
    let _e124: vec2<f32> = givenBoxSize;
    patternBoxRatio = (_e122.x / _e124.y);
    if true {
        let _e131: vec2<f32> = u_resolution;
        local_4 = _e131.x;
    } else {
        let _e133: vec2<f32> = givenBoxSize;
        local_4 = _e133.x;
    }
    let _e136: f32 = local_4;
    if true {
        let _e140: vec2<f32> = u_resolution;
        local_5 = _e140.y;
    } else {
        let _e142: vec2<f32> = givenBoxSize;
        local_5 = _e142.y;
    }
    let _e145: f32 = local_5;
    boxSize = vec2<f32>(_e136, _e145);
    if false {
        {
            let _e155: vec2<f32> = boxSize;
            let _e157: vec2<f32> = boxSize;
            objectBoxSize.x = min(_e155.x, _e157.y);
            if false {
                {
                    let _e164: vec2<f32> = u_resolution;
                    let _e166: vec2<f32> = u_resolution;
                    objectBoxSize.x = min(_e164.x, _e166.y);
                }
            } else {
                if false {
                    {
                        let _e173: vec2<f32> = u_resolution;
                        let _e175: vec2<f32> = u_resolution;
                        objectBoxSize.x = max(_e173.x, _e175.y);
                    }
                }
            }
            let _e179: vec2<f32> = objectBoxSize;
            objectBoxSize.y = _e179.x;
            let _e181: vec2<f32> = u_resolution;
            let _e183: vec2<f32> = objectBoxSize;
            objectWorldScale = (_e181.xy / _e183);
            let _e186: vec2<f32> = shapeUV;
            let _e187: vec2<f32> = objectWorldScale;
            shapeUV = (_e186 * _e187);
            let _e189: vec2<f32> = shapeUV;
            let _e190: vec2<f32> = boxOrigin;
            let _e191: vec2<f32> = objectWorldScale;
            shapeUV = (_e189 + (_e190 * (_e191 - vec2(1f))));
            let _e197: vec2<f32> = shapeUV;
            shapeUV = (_e197 + vec2<f32>(-0f, 0f));
            let _e203: vec2<f32> = shapeUV;
            shapeUV = (_e203 / vec2(0.32f));
            let _e207: mat2x2<f32> = graphicRotation;
            let _e208: vec2<f32> = shapeUV;
            shapeUV = (_e207 * _e208);
        }
    } else {
        {
            let _e214: f32 = patternBoxRatio;
            let _e215: vec2<f32> = boxSize;
            let _e217: f32 = patternBoxRatio;
            let _e219: vec2<f32> = boxSize;
            patternBoxSize.x = (_e214 * min((_e215.x / _e217), _e219.y));
            let _e223: vec2<f32> = patternBoxSize;
            patternWorldNoFitBoxWidth = _e223.x;
            if false {
                {
                    let _e230: f32 = patternBoxRatio;
                    let _e231: vec2<f32> = u_resolution;
                    let _e233: f32 = patternBoxRatio;
                    let _e235: vec2<f32> = u_resolution;
                    patternBoxSize.x = (_e230 * min((_e231.x / _e233), _e235.y));
                }
            } else {
                if false {
                    {
                        let _e243: f32 = patternBoxRatio;
                        let _e244: vec2<f32> = u_resolution;
                        let _e246: f32 = patternBoxRatio;
                        let _e248: vec2<f32> = u_resolution;
                        patternBoxSize.x = (_e243 * max((_e244.x / _e246), _e248.y));
                    }
                }
            }
            let _e253: vec2<f32> = patternBoxSize;
            let _e255: f32 = patternBoxRatio;
            patternBoxSize.y = (_e253.x / _e255);
            let _e257: vec2<f32> = u_resolution;
            let _e259: vec2<f32> = patternBoxSize;
            patternWorldScale = (_e257.xy / _e259);
            let _e262: vec2<f32> = shapeUV;
            let _e267: vec2<f32> = patternWorldScale;
            shapeUV = (_e262 + (vec2<f32>(-0f, 0f) / _e267));
            let _e270: vec2<f32> = shapeUV;
            let _e271: vec2<f32> = boxOrigin;
            shapeUV = (_e270 + _e271);
            let _e273: vec2<f32> = shapeUV;
            let _e274: vec2<f32> = boxOrigin;
            let _e275: vec2<f32> = patternWorldScale;
            shapeUV = (_e273 - (_e274 / _e275));
            let _e278: vec2<f32> = shapeUV;
            let _e279: vec2<f32> = u_resolution;
            shapeUV = (_e278 * _e279.xy);
            let _e282: vec2<f32> = shapeUV;
            shapeUV = (_e282 / vec2(1f));
            if false {
                {
                    let _e289: vec2<f32> = shapeUV;
                    let _e290: f32 = patternWorldNoFitBoxWidth;
                    let _e291: vec2<f32> = patternBoxSize;
                    shapeUV = (_e289 * (_e290 / _e291.x));
                }
            }
            let _e295: vec2<f32> = shapeUV;
            shapeUV = (_e295 / vec2(0.32f));
            let _e299: mat2x2<f32> = graphicRotation;
            let _e300: vec2<f32> = shapeUV;
            shapeUV = (_e299 * _e300);
            let _e302: vec2<f32> = shapeUV;
            let _e303: vec2<f32> = boxOrigin;
            let _e304: vec2<f32> = patternWorldScale;
            shapeUV = (_e302 + (_e303 / _e304));
            let _e307: vec2<f32> = shapeUV;
            let _e308: vec2<f32> = boxOrigin;
            shapeUV = (_e307 - _e308);
            let _e310: vec2<f32> = shapeUV;
            shapeUV = (_e310 + vec2(0.5f));
        }
    }
    if true {
        {
            let _e319: vec2<f32> = shapeUV;
            shapeUV = (_e319 * 0.001f);
            let _e324: vec2<f32> = shapeUV;
            let _e325: f32 = t_2;
            let _e326: f32 = getSimplexNoise(_e324, _e325);
            shape = (0.5f + (0.5f * _e326));
            let _e331: f32 = shape;
            shape = smoothstep(0.3f, 0.9f, _e331);
        }
    } else {
        if true {
            {
                let _e336: vec2<f32> = shapeUV;
                shapeUV = (_e336 * 0.003f);
                loop {
                    let _e341: f32 = i_1;
                    if !((_e341 < 6f)) {
                        break;
                    }
                    {
                        let _e349: vec2<f32> = shapeUV;
                        let _e352: f32 = i_1;
                        let _e354: f32 = i_1;
                        let _e357: vec2<f32> = shapeUV;
                        let _e360: f32 = t_2;
                        shapeUV.x = (_e349.x + ((0.6f / _e352) * cos((((_e354 * 2.5f) * _e357.y) + _e360))));
                        let _e366: vec2<f32> = shapeUV;
                        let _e369: f32 = i_1;
                        let _e371: f32 = i_1;
                        let _e374: vec2<f32> = shapeUV;
                        let _e377: f32 = t_2;
                        shapeUV.y = (_e366.y + ((0.6f / _e369) * cos((((_e371 * 1.5f) * _e374.x) + _e377))));
                    }
                    continuing {
                        let _e345: f32 = i_1;
                        i_1 = (_e345 + 1f);
                    }
                }
                let _e384: f32 = t_2;
                let _e385: vec2<f32> = shapeUV;
                let _e388: vec2<f32> = shapeUV;
                shape = (0.15f / max(0.001f, abs(sin(((_e384 - _e385.y) - _e388.x)))));
                let _e397: f32 = shape;
                shape = smoothstep(0.02f, 1f, _e397);
            }
        } else {
            if true {
                {
                    let _e402: vec2<f32> = shapeUV;
                    shapeUV = (_e402 * 0.05f);
                    let _e406: vec2<f32> = shapeUV;
                    stripeIdx = floor(((2f * _e406.x) / 6.2831855f));
                    let _e413: f32 = stripeIdx;
                    let _e416: f32 = hash11_((_e413 * 10f));
                    rand = _e416;
                    let _e418: f32 = rand;
                    let _e423: f32 = rand;
                    rand = (sign((_e418 - 0.5f)) * pow((0.1f + abs(_e423)), 0.4f));
                    let _e429: vec2<f32> = shapeUV;
                    let _e432: vec2<f32> = shapeUV;
                    let _e435: f32 = rand;
                    let _e437: f32 = t_2;
                    shape = (sin(_e429.x) * cos((_e432.y - ((5f * _e435) * _e437))));
                    let _e442: f32 = shape;
                    shape = pow(abs(_e442), 6f);
                }
            } else {
                if true {
                    {
                        let _e449: vec2<f32> = shapeUV;
                        shapeUV = (_e449 * 4f);
                        let _e453: vec2<f32> = shapeUV;
                        let _e457: f32 = t_2;
                        let _e462: vec2<f32> = shapeUV;
                        let _e465: f32 = t_2;
                        let _e472: f32 = t_2;
                        wave = ((cos(((0.5f * _e453.x) - (2f * _e457))) * sin(((1.5f * _e462.x) + _e465))) * (0.75f + (0.25f * cos((3f * _e472)))));
                        let _e483: vec2<f32> = shapeUV;
                        let _e485: f32 = wave;
                        shape = (1f - smoothstep(-1f, 1f, (_e483.y + _e485)));
                    }
                } else {
                    if true {
                        {
                            let _e492: vec2<f32> = shapeUV;
                            dist = length(_e492);
                            let _e495: f32 = dist;
                            let _e501: f32 = t_2;
                            waves = ((sin(((pow(_e495, 1.7f) * 7f) - (3f * _e501))) * 0.5f) + 0.5f);
                            let _e510: f32 = waves;
                            shape = _e510;
                        }
                    } else {
                        if true {
                            {
                                let _e514: vec2<f32> = shapeUV;
                                l = length(_e514);
                                let _e518: vec2<f32> = shapeUV;
                                let _e520: vec2<f32> = shapeUV;
                                let _e525: f32 = t_2;
                                angle = ((6f * atan2(_e518.y, _e520.x)) + (4f * _e525));
                                let _e532: f32 = l;
                                let _e535: f32 = twist;
                                let _e538: f32 = angle;
                                offset = ((1f / pow(max(_e532, 0.000001f), _e535)) + (_e538 / 6.2831855f));
                                let _e545: f32 = l;
                                let _e546: f32 = twist;
                                mid = smoothstep(0f, 1f, pow(_e545, _e546));
                                let _e551: f32 = offset;
                                let _e553: f32 = mid;
                                shape = mix(0f, fract(_e551), _e553);
                            }
                        } else {
                            {
                                let _e555: vec2<f32> = shapeUV;
                                shapeUV = (_e555 * 2f);
                                let _e559: vec2<f32> = shapeUV;
                                d = (1f - pow(length(_e559), 2f));
                                let _e565: vec2<f32> = shapeUV;
                                let _e567: f32 = d;
                                pos_1 = vec3<f32>(_e565.x, _e565.y, sqrt(max(0f, _e567)));
                                let _e575: f32 = t_2;
                                let _e580: f32 = t_2;
                                lightPos = normalize(vec3<f32>(cos((1.5f * _e575)), 0.8f, sin((1.25f * _e580))));
                                let _e588: vec3<f32> = lightPos;
                                let _e589: vec3<f32> = pos_1;
                                shape = (0.5f + (0.5f * dot(_e588, _e589)));
                                let _e593: f32 = shape;
                                let _e595: f32 = d;
                                shape = (_e593 * step(0f, _e595));
                            }
                        }
                    }
                }
            }
        }
    }
    let _e604: i32 = type_20;
    switch _e604 {
        case 1: {
            {
                let _e605: vec2<f32> = ditheringNoiseUV;
                let _e606: f32 = hash21_(_e605);
                let _e607: f32 = shape;
                dithering = step(_e606, _e607);
            }
        }
        case 2: {
            let _e609: vec2<f32> = pxSizeUV;
            let _e611: f32 = getBayerValue(_e609, 2i);
            dithering = _e611;
        }
        case 3: {
            let _e612: vec2<f32> = pxSizeUV;
            let _e614: f32 = getBayerValue(_e612, 4i);
            dithering = _e614;
        }
        default: {
            let _e615: vec2<f32> = pxSizeUV;
            let _e617: f32 = getBayerValue(_e615, 8i);
            dithering = _e617;
        }
    }
    let _e618: f32 = dithering;
    dithering = (_e618 - 0.5f);
    let _e622: f32 = shape;
    let _e623: f32 = dithering;
    res = step(0.5f, (_e622 + _e623));
    let _e655: vec3<f32> = fgColor;
    let _e656: f32 = res;
    color = (_e655 * _e656);
    let _e659: f32 = fgOpacity;
    let _e660: f32 = res;
    opacity = (_e659 * _e660);
    let _e663: vec3<f32> = color;
    let _e664: vec3<f32> = bgColor;
    let _e666: f32 = opacity;
    color = (_e663 + (_e664 * (1f - _e666)));
    let _e670: f32 = opacity;
    let _e671: f32 = bgOpacity;
    let _e673: f32 = opacity;
    opacity = (_e670 + (_e671 * (1f - _e673)));
    let _e677: vec3<f32> = color;
    let _e678: f32 = opacity;
    fragColor = vec4<f32>(_e677.x, _e677.y, _e677.z, _e678);
    return;
}

fn paper_effect(bud_uv: vec2<f32>, bud_size: vec2<f32>, bud_time: f32) -> FragmentOutput {
    bud_uv_1 = bud_uv;
    bud_size_1 = bud_size;
    bud_time_1 = bud_time;
    main_1();
    let _e55: vec4<f32> = fragColor;
    return FragmentOutput(_e55);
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
