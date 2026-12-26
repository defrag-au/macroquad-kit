#version 100
// How much of each pixel a line covers, premultiplied, into the ink target.
//
// A line shows where its middle is no further than `line.w` behind the
// surface the tone pass saw there: testing the middle rather than each pixel
// of the strip keeps a silhouette's inner half from sinking into its own
// surface, which bulges toward the view just inside it.
precision highp float;

uniform sampler2D tone;
uniform vec4 line;

varying float across;
varying vec2 middle;
varying float middle_depth;

void main() {
    vec4 t = texture2D(tone, middle);
    float surface = floor(t.r * 255.0 + 0.5);
    float seen = (floor(t.b * 255.0 + 0.5) + t.a) / 255.0;
    if (surface > 0.5 && middle_depth > seen + line.w) {
        discard;
    }
    // Full across the line's width, falling off over its last pixel; a line
    // narrower than a pixel covers that share of one.
    float width = line.x * 2.0 - 1.0;
    float cover = clamp(line.x - abs(across), 0.0, min(width, 1.0));
    // Alpha alone: red is the glass pass's, which a line then covers.
    gl_FragColor = vec4(0.0, 0.0, 0.0, cover);
}
