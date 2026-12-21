#version 100
// Both face passes draw the scene with this: the sun's shadow map and the
// tone pass. Each fragment shader reads what it needs.
//
// A part's vertices are in its own frame; each instance carries where that
// frame stands (its axes and origin, columns), the columns that carry a
// normal there, and which surface its member faces are.
attribute vec3 in_pos;
attribute vec3 in_normal;
// x: the surface number, or -1 on a member face (the instance says whose).
// y: the patches' surface number (0 when none).
attribute vec2 in_ids;

attribute vec3 in_mx;
attribute vec3 in_my;
attribute vec3 in_mz;
attribute vec3 in_mt;
attribute vec3 in_nx;
attribute vec3 in_ny;
attribute vec3 in_nz;
attribute float in_member;

uniform mat4 view;
uniform mat4 light;
// xyz: from the surface toward the camera. w: how far along its normal a
// point is pushed before it looks itself up in the shadow map, metres.
uniform vec4 toward;
// xyz: toward the sun. w: its strength.
uniform vec4 sun;

varying vec3 world;
varying vec3 normal;
varying vec2 ids;
varying vec4 light_pos;
varying float depth;
// The point and its normal in the part's own frame, as it was built: what a
// decal is placed in, so it goes wherever the part does.
varying vec3 local;
varying vec3 local_normal;

void main() {
    local = in_pos;
    local_normal = in_normal;
    world = in_mx * in_pos.x + in_my * in_pos.y + in_mz * in_pos.z + in_mt;
    normal = normalize(in_nx * in_normal.x + in_ny * in_normal.y + in_nz * in_normal.z);
    ids = in_ids.x < 0.0 ? vec2(in_member, 0.0) : in_ids;
    // The side the camera sees: the inside of a bowl is drawn with its
    // normals pointing out of the bowl, and pushing along those would sink
    // the point into its own surface and shadow it.
    vec3 seen = dot(normal, toward.xyz) < 0.0 ? -normal : normal;
    // Pushed further the more the face slants from the sun, where one shadow
    // texel spans the most depth along it.
    float square = clamp(dot(seen, sun.xyz), 0.0, 1.0);
    float slant = sqrt(1.0 - square * square);
    light_pos = light * vec4(world + seen * toward.w * (0.25 + slant), 1.0);
    gl_Position = view * vec4(world, 1.0);
    depth = gl_Position.z / gl_Position.w * 0.5 + 0.5;
}
