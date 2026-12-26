#version 100
// A decal, into the marks target: a picture painted straight through a frame
// on a part, in the part's own frame as built, so it goes where the part
// goes. The composite lays it over the surface's tone, under the ink.
//
// Only where the picture's frame meets the part's skin, on the side the
// frame faces, and only where the tone pass saw this surface and nothing in
// front of it.
precision highp float;

varying vec3 local;
varying vec3 local_normal;
varying float depth;

uniform sampler2D tone;
uniform sampler2D picture;
// x, y: one texel of the tone pass. w: how far behind the surface the tone
// pass saw a point may be and still show.
uniform vec4 pane;
// xyz: the frame's middle. w: how far either side of it, along its normal,
// the picture is painted.
uniform vec4 mark_at;
// xyz: the way the picture's right is. w: one over its width.
uniform vec4 mark_right;
// xyz: the way its top is. w: one over its height.
uniform vec4 mark_up;
// xyz: the way it faces. w: how squarely a face must face that way to take
// it (a cosine).
uniform vec4 mark_out;

void main() {
    vec3 d = local - mark_at.xyz;
    if (abs(dot(d, mark_out.xyz)) > mark_at.w) {
        discard;
    }
    if (dot(normalize(local_normal), mark_out.xyz) < mark_out.w) {
        discard;
    }
    // The picture's first row is its top.
    vec2 uv = vec2(0.5 + dot(d, mark_right.xyz) * mark_right.w,
                   0.5 - dot(d, mark_up.xyz) * mark_up.w);
    if (uv.x < 0.0 || uv.x > 1.0 || uv.y < 0.0 || uv.y > 1.0) {
        discard;
    }
    vec4 t = texture2D(tone, gl_FragCoord.xy * pane.xy);
    float surface = floor(t.r * 255.0 + 0.5);
    float seen = (floor(t.b * 255.0 + 0.5) + t.a) / 255.0;
    if (surface < 0.5 || depth > seen + pane.w) {
        discard;
    }
    vec4 paint = texture2D(picture, uv);
    if (paint.a < 0.02) {
        discard;
    }
    gl_FragColor = paint;
}
