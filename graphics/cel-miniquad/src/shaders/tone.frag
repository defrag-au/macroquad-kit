#version 100
// Which tone each pixel takes, and whose: Blender's cel step, live.
//
// Red: surface number / 255. Green: (tone + 4 × lamplight + 12 × grime) / 23,
// tone 0 to 3 (shadow, sky-lit, mid, light: `Tone` in lib.rs), lamplight 0 to
// 2 (none, far, near), grime 0 or 1 (`Grime` in lib.rs; the composite keeps
// it for the surfaces the palette marks). Blue, alpha: depth from the camera,
// 16-bit, for the ink.
//
// Brightness is Blender's for a white diffuse surface: the sun's strength
// times how squarely it faces the sun, if the sun reaches it, plus the sky.
precision highp float;

varying vec3 world;
varying vec3 normal;
varying vec2 ids;
varying vec4 light_pos;
varying float depth;

uniform sampler2D shadow;
// xyz: toward the camera. w: shadow-map offset (unused here).
uniform vec4 toward;
// xyz: toward the sun. w: its strength.
uniform vec4 sun;
// x: the sky's strength. y, z: the tone steps. w: shadow depth bias.
uniform vec4 shade;
// x: where a patched surface's patches start. y: the patch field's scale, over
// the ground plane (world x, y).
uniform vec4 ground;
// x: one shadow-map texel, in the map's 0..1. y: how far up a shadowed face
// turned from the sun must point to be sky-lit (its normal's height). z, w:
// the lamplight steps, far and near.
uniform vec4 map;
// Three for each lamp (`lamp_uniforms` in lib.rs): where it is and its
// power, 0 for no lamp; the way it throws and the tangent of half its spread,
// 0 for a round lamp; the panel's half width and half height, its area over
// π, and 1 when elliptical.
uniform vec4 lamps[48];
// x: the height everything under is splashed. y: how far that edge wanders.
// z: the share of a wall that streaks. w: the field's frequency.
uniform vec4 grime;
// x: how steep a face must be to streak (its normal's height, at most).
uniform vec4 wear;

float unpack(vec4 c) {
    return dot(c, vec4(1.0, 1.0 / 255.0, 1.0 / 65025.0, 1.0 / 16581375.0));
}

float hash(vec2 p) {
    return fract(sin(dot(p, vec2(127.1, 311.7))) * 43758.5453);
}

float value_noise(vec2 p) {
    vec2 i = floor(p);
    vec2 f = fract(p);
    vec2 u = f * f * (3.0 - 2.0 * f);
    return mix(mix(hash(i), hash(i + vec2(1.0, 0.0)), u.x),
               mix(hash(i + vec2(0.0, 1.0)), hash(i + vec2(1.0, 1.0)), u.x), u.y);
}

float patches(vec2 p) {
    return 0.67 * value_noise(p) + 0.33 * value_noise(p * 2.0 + 17.0);
}

// 1 where the sun reaches depth `z` at shadow-map texel centre `uv`, else 0.
float reaches(vec2 uv, float z) {
    return z - shade.w > unpack(texture2D(shadow, uv)) ? 0.0 : 1.0;
}

// How much of the sun reaches `lp`: the four nearest texels' answers, blended
// by how near each is. Stepped afterwards like any brightness, the shadow's
// edge then follows a smooth line between texels rather than their stairs,
// and stays as hard as the cel look wants.
float reached(vec3 lp) {
    float t = map.x;
    vec2 st = lp.xy / t - 0.5;
    vec2 cell = floor(st);
    vec2 f = st - cell;
    vec2 uv = (cell + 0.5) * t;
    float a = reaches(uv, lp.z);
    float b = reaches(uv + vec2(t, 0.0), lp.z);
    float c = reaches(uv + vec2(0.0, t), lp.z);
    float d = reaches(uv + vec2(t, t), lp.z);
    return mix(mix(a, b, f.x), mix(c, d, f.x), f.y);
}

// How brightly the lamps light a white surface at `p` facing `n` (`Throw` in
// lib.rs).
float lamplit(vec3 p, vec3 n) {
    float lit = 0.0;
    for (int i = 0; i < 16; i++) {
        vec4 lamp = lamps[3 * i];
        vec4 aim = lamps[3 * i + 1];
        vec4 panel = lamps[3 * i + 2];
        if (lamp.w <= 0.0) {
            continue;
        }
        vec3 to = lamp.xyz - p;
        float d2 = max(dot(to, to), 1e-4);
        vec3 l = to * inversesqrt(d2);
        float thrown = 1.0;
        if (aim.w > 0.0) {
            vec3 out_ = aim.xyz;
            // Out of the opening's face, and only out of it.
            float off = dot(-l, out_);
            if (off <= 0.0) {
                continue;
            }
            // The panel's nearest point to `p`, for the spread.
            // Its width runs level; its height is upright, or tipped with it.
            vec3 across = normalize(vec3(-out_.y, out_.x, 0.0));
            vec3 up = cross(out_, across);
            vec2 on = vec2(dot(-to, across), dot(-to, up)) / panel.xy;
            on = panel.w > 0.5 ? on / max(length(on), 1.0) : clamp(on, -1.0, 1.0);
            vec3 nearest = lamp.xyz + across * on.x * panel.x + up * on.y * panel.y;
            vec3 from = p - nearest;
            float ahead = dot(from, out_);
            if (ahead <= 0.0) {
                continue;
            }
            float tangent = length(from - out_ * ahead) / ahead;
            thrown = off * max(1.0 - tangent / aim.w, 0.0);
        }
        lit += lamp.w * max(dot(n, l), 0.0) * thrown / (d2 + panel.z);
    }
    return lit;
}

void main() {
    vec3 n = normalize(normal);
    // Facing away from the camera means its winding is the other way round.
    if (dot(n, toward.xyz) < 0.0) {
        n = -n;
    }
    float facing = max(dot(n, sun.xyz), 0.0);
    float sunlit = 1.0;
    vec3 lp = light_pos.xyz / light_pos.w * 0.5 + 0.5;
    if (facing > 0.0 && lp.x > 0.0 && lp.x < 1.0 && lp.y > 0.0 && lp.y < 1.0) {
        sunlit = reached(lp);
    }
    float lit = sun.w * facing * sunlit + shade.x;
    float tone = lit < shade.y ? 0.0 : (lit < shade.z ? 2.0 : 3.0);
    // A shadowed face keeps its form by the sky it sees. A cast shadow, where
    // something stands between a face and the sun, stays the darkest tone.
    // (`cast` is a reserved word in GLSL ES.)
    bool blocked = facing > 0.0 && sunlit < 0.5;
    if (tone < 0.5 && !blocked && n.z > map.y) {
        tone = 1.0;
    }

    float id = ids.x;
    if (ids.y > 0.5 && patches(world.xy * ground.y) > ground.x) {
        id = ids.y;
    }
    float lamp = lamplit(world, n);
    float level = lamp < map.z ? 0.0 : (lamp < map.w ? 1.0 : 2.0);
    // Dirt: splashed up from the ground to a ragged edge, and run down the
    // walls in streaks, which vary fast along a wall and slowly down it.
    float edge = grime.x + grime.y * (2.0 * value_noise(world.xy * grime.w) - 1.0);
    // How far along the level line through this point it is: the same all
    // the way down a wall, a dome's meridian or round a pipe, so a streak
    // follows the way water runs off each.
    bool steep = abs(n.z) < wear.x;
    float along = steep ? dot(world.xy, normalize(vec2(-n.y, n.x))) : 0.0;
    float run = value_noise(vec2(along * grime.w * 3.0, world.z * grime.w * 0.2));
    bool streaked = steep && run > 1.0 - grime.z;
    float dirty = world.z < edge || streaked ? 1.0 : 0.0;
    float d = clamp(depth, 0.0, 0.99999) * 255.0;
    gl_FragColor = vec4(id / 255.0, (tone + 4.0 * level + 12.0 * dirty) / 23.0,
                        floor(d) / 255.0, fract(d));
}
