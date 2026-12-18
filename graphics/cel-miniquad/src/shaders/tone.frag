#version 100
// Which tone each pixel takes, and whose: Blender's cel step, live.
//
// Red: surface number / 255. Green: tone step / 2 (shadow, mid, light).
// Blue, alpha: depth from the camera, 16-bit, for the ink.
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

void main() {
    vec3 n = normalize(normal);
    // Facing away from the camera means its winding is the other way round.
    if (dot(n, toward.xyz) < 0.0) {
        n = -n;
    }
    float facing = max(dot(n, sun.xyz), 0.0);
    float reached = 1.0;
    vec3 lp = light_pos.xyz / light_pos.w * 0.5 + 0.5;
    if (facing > 0.0 && lp.x > 0.0 && lp.x < 1.0 && lp.y > 0.0 && lp.y < 1.0) {
        float nearest = unpack(texture2D(shadow, lp.xy));
        if (lp.z - shade.w > nearest) {
            reached = 0.0;
        }
    }
    float lit = sun.w * facing * reached + shade.x;
    float step = lit < shade.y ? 0.0 : (lit < shade.z ? 1.0 : 2.0);

    float id = ids.x;
    if (ids.y > 0.5 && patches(world.xy * ground.y) > ground.x) {
        id = ids.y;
    }
    float d = clamp(depth, 0.0, 0.99999) * 255.0;
    gl_FragColor = vec4(id / 255.0, step / 2.0, floor(d) / 255.0, fract(d));
}
