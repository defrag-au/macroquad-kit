#version 100
// The picture: each pixel's tone from the palette, the grade, glow on the
// surfaces the palette marks, and the ink the line pass drew.
precision highp float;

varying vec2 uv;

// The tone pass: surface number, tone step, depth.
uniform sampler2D Texture;
// The line pass: how much of each pixel ink covers.
uniform sampler2D ink;
uniform sampler2D palette;

// x, y: one texel. z: 1 to read the passes upside down. w: unused.
uniform vec4 texel;
// rgb: every tone's tint. a: how far it is washed toward `toward_lamps.rgb`.
uniform vec4 tint_wash;
// a: how far a glowing surface goes toward `glow.rgb`.
uniform vec4 toward_lamps;
uniform vec4 glow;
// rgb: the ink, and what shows where there is no surface.
uniform vec4 ink_colour;

float to_linear(float c) {
    return c <= 0.04045 ? c / 12.92 : pow((c + 0.055) / 1.055, 2.4);
}

float to_srgb(float c) {
    c = clamp(c, 0.0, 1.0);
    return c <= 0.0031308 ? c * 12.92 : 1.055 * pow(c, 1.0 / 2.4) - 0.055;
}

vec3 linear3(vec3 c) {
    return vec3(to_linear(c.r), to_linear(c.g), to_linear(c.b));
}

vec3 srgb3(vec3 c) {
    return vec3(to_srgb(c.r), to_srgb(c.g), to_srgb(c.b));
}

void main() {
    vec2 at = vec2(uv.x, texel.z > 0.5 ? 1.0 - uv.y : uv.y);
    vec4 t = texture2D(Texture, at);
    float id = floor(t.r * 255.0 + 0.5);
    float cover = texture2D(ink, at).a;
    if (id < 0.5) {
        gl_FragColor = vec4(srgb3(linear3(ink_colour.rgb) * cover), 1.0);
        return;
    }
    float column = (id + 0.5) / 256.0;
    float row = floor(t.g * 2.0 + 0.5);
    vec3 tone = texture2D(palette, vec2(column, (row + 0.5) / 4.0)).rgb;
    vec3 painted = mix(tone * tint_wash.rgb, toward_lamps.rgb, tint_wash.a);
    if (texture2D(palette, vec2(column, 3.5 / 4.0)).r > 0.5) {
        painted = mix(painted, glow.rgb, toward_lamps.a);
    }

    vec3 out_linear = linear3(painted) * (1.0 - cover) + linear3(ink_colour.rgb) * cover;
    gl_FragColor = vec4(srgb3(out_linear), 1.0);
}
