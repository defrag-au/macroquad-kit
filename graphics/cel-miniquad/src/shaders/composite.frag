#version 100
// The picture: each pixel's tone from the palette, the grade, glow on the
// surfaces the palette marks, and the ink the line pass drew.
precision highp float;

varying vec2 uv;

// The tone pass: surface number, tone, depth.
uniform sampler2D Texture;
// The line pass: how much of each pixel ink covers.
uniform sampler2D ink;
uniform sampler2D palette;
// The mark pass: each decal's paint where it is seen, and how much of the
// pixel it covers.
uniform sampler2D marks;
// How bright a decal's paint is on a surface in each tone: shadow, sky-lit,
// mid, light.
uniform vec4 mark_tones;

// x, y: one texel. z: 1 to read the passes upside down. w: unused.
uniform vec4 texel;
// rgb: every tone's tint. a: how far it is washed toward `toward_lamps.rgb`.
uniform vec4 tint_wash;
// a: how far a glowing surface goes toward `glow.rgb`.
uniform vec4 toward_lamps;
uniform vec4 glow;
// x, y: how far far and near lamplight pull a surface toward `glow.rgb`, at
// full lamps (`toward_lamps.a`).
uniform vec4 lamplight;
// rgb: glass's colour. a: how far what is behind a pane goes toward it.
uniform vec4 glass;
// rgb: a glint's colour. a: how far a glinting pane goes toward it.
uniform vec4 glint;
// rgb: dirt's colour. a: how far a grimed surface goes toward it.
uniform vec4 grime;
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
    vec4 over = texture2D(ink, at);
    float cover = over.a;
    if (id < 0.5) {
        gl_FragColor = vec4(srgb3(linear3(ink_colour.rgb) * cover), 1.0);
        return;
    }
    float column = (id + 0.5) / 256.0;
    // Green packs the tone and the lamplight (tone.frag). Rows 0 to 3 are the
    // tones (shadow, sky-lit, mid, light); row 4 flags.
    // (`packed` is a reserved word in GLSL ES.)
    float both = floor(t.g * 23.0 + 0.5);
    float dirty = floor(both / 12.0);
    both -= 12.0 * dirty;
    float level = floor(both / 4.0);
    float row = both - 4.0 * level;
    vec3 tone = texture2D(palette, vec2(column, (row + 0.5) / 5.0)).rgb;
    vec4 flags = texture2D(palette, vec2(column, 4.5 / 5.0));
    // A decal: its own paint in place of the surface's, stepped with the
    // surface's tone so it sits in the same light, and under the dirt.
    vec4 mark = texture2D(marks, at);
    if (mark.a > 0.0) {
        float bright = row < 0.5 ? mark_tones.x
            : (row < 1.5 ? mark_tones.y : (row < 2.5 ? mark_tones.z : mark_tones.w));
        tone = mix(tone, mark.rgb * bright, mark.a);
    }
    // Dirt, on the surfaces that take it: the same tone, gone toward the
    // dirt's colour.
    if (dirty > 0.5 && flags.g > 0.5) {
        tone = mix(tone, grime.rgb, grime.a);
    }
    // Behind glass: washed toward the glass's colour, and further toward its
    // glint where the pane catches the sun. Red is 0.5 for a pane, 1 for a
    // glint, less where it is only part of the pixel.
    if (over.r > 0.0) {
        tone = mix(tone, glass.rgb, glass.a * min(over.r * 2.0, 1.0));
        tone = mix(tone, glint.rgb, glint.a * clamp(over.r * 2.0 - 1.0, 0.0, 1.0));
    }
    vec3 painted = mix(tone * tint_wash.rgb, toward_lamps.rgb, tint_wash.a);
    if (level > 0.5) {
        float pull = level > 1.5 ? lamplight.y : lamplight.x;
        painted = mix(painted, glow.rgb, pull * toward_lamps.a);
    }
    // A surface that glows, by how brightly its flag says it is lit now.
    if (flags.r > 0.0) {
        painted = mix(painted, glow.rgb, toward_lamps.a * flags.r);
    }
    // A surface in its own light: its tone as the palette has it, whatever
    // the hour and the lamps make of everything round it.
    if (flags.b > 0.0) {
        painted = mix(painted, tone, flags.b);
    }

    vec3 out_linear = linear3(painted) * (1.0 - cover) + linear3(ink_colour.rgb) * cover;
    gl_FragColor = vec4(srgb3(out_linear), 1.0);
}
