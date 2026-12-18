#version 100
// Ink as geometry: each edge `kit_parts::edges` found is a strip of fixed
// width in screen pixels, placed with its part's instance.
//
// An edge drawn only as a silhouette collapses unless one of its faces turns
// toward the view and the other away.
attribute vec3 in_a;
attribute vec3 in_b;
attribute vec3 in_n1;
attribute vec3 in_n2;
// x: 0 at a, 1 at b. y: -1 or 1, which side of the line. z: 1 when the edge
// is drawn only as a silhouette.
attribute vec3 in_corner;

attribute vec3 in_mx;
attribute vec3 in_my;
attribute vec3 in_mz;
attribute vec3 in_mt;
attribute vec3 in_nx;
attribute vec3 in_ny;
attribute vec3 in_nz;

uniform mat4 view;
// xyz: toward the camera.
uniform vec4 toward;
// x: half the strip's width, pixels, with half a pixel for its soft edge.
// y, z: the target's size, pixels. w: how far behind what the tone pass saw a
// line may be and still show, in its depth units.
uniform vec4 line;

// Pixels from the line's middle, across it.
varying float across;
// Where the line's middle is in the tone pass, and its depth there.
varying vec2 middle;
varying float middle_depth;

vec3 place(vec3 p) {
    return in_mx * p.x + in_my * p.y + in_mz * p.z + in_mt;
}

vec3 facing(vec3 n) {
    return in_nx * n.x + in_ny * n.y + in_nz * n.z;
}

void main() {
    across = 0.0;
    middle = vec2(0.0);
    middle_depth = 0.0;
    if (in_corner.z > 0.5
        && dot(facing(in_n1), toward.xyz) * dot(facing(in_n2), toward.xyz) > 0.0) {
        gl_Position = vec4(2.0, 2.0, 2.0, 1.0);
        return;
    }
    vec4 pa = view * vec4(place(in_a), 1.0);
    vec4 pb = view * vec4(place(in_b), 1.0);
    vec2 half_size = line.yz * 0.5;
    vec2 run = (pb.xy - pa.xy) * half_size;
    float length_px = length(run);
    vec2 along = length_px > 1e-4 ? run / length_px : vec2(1.0, 0.0);
    vec2 side = vec2(-along.y, along.x);

    vec4 p = mix(pa, pb, in_corner.x);
    middle = p.xy * 0.5 + 0.5;
    middle_depth = p.z * 0.5 + 0.5;
    // Out to the side, and past each end by as much, so a run of edges joins.
    vec2 out_px = side * in_corner.y * line.x + along * (in_corner.x * 2.0 - 1.0) * line.x;
    p.xy += out_px / half_size;
    across = in_corner.y * line.x;
    gl_Position = p;
}
