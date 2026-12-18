#version 100
// The sun's shadow map: depth from the sun, packed into RGBA8 so WebGL1 can
// read it back without a depth-texture extension.
precision highp float;

varying vec3 world;
varying vec3 normal;
varying vec2 ids;
varying vec4 light_pos;
varying float depth;

vec4 pack(float v) {
    vec4 e = fract(vec4(1.0, 255.0, 65025.0, 16581375.0) * min(v, 0.999999));
    return e - e.yzww * vec4(1.0 / 255.0, 1.0 / 255.0, 1.0 / 255.0, 0.0);
}

void main() {
    gl_FragColor = pack(depth);
}
