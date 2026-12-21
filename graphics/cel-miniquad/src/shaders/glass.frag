#version 100
// Glass, into the ink target's red before the lines are drawn over it: 0.5
// where a pane is seen, 1.0 where it glints. The composite washes what is
// behind a pane toward the glass's colour.
//
// Only the side of a pane facing the camera is drawn, and only where no
// surface the tone pass saw stands in front of it.
precision highp float;

varying vec3 normal;
varying float depth;

uniform sampler2D tone;
// xyz: toward the camera.
uniform vec4 toward;
// xyz: toward the sun.
uniform vec4 sun;
// x, y: one texel of the tone pass. z: how squarely a pane must face halfway
// between the sun and the camera to glint (a cosine). w: how far behind the
// surface the tone pass saw a pane may be and still show.
uniform vec4 pane;

void main() {
    vec3 n = normalize(normal);
    if (dot(n, toward.xyz) <= 0.0) {
        discard;
    }
    vec4 t = texture2D(tone, gl_FragCoord.xy * pane.xy);
    float surface = floor(t.r * 255.0 + 0.5);
    float seen = (floor(t.b * 255.0 + 0.5) + t.a) / 255.0;
    if (surface > 0.5 && depth > seen + pane.w) {
        discard;
    }
    vec3 halfway = normalize(sun.xyz + toward.xyz);
    float level = dot(n, halfway) > pane.z ? 1.0 : 0.5;
    gl_FragColor = vec4(level, 0.0, 0.0, 0.0);
}
