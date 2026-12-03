#version 300 es
// Vertex shader of the 3D viewer (phase 4B). Vertices arrive already placed in the world, relative to
// the model centre (MeshModel), so there is no model matrix.
layout(location = 0) in vec3 aPos;
layout(location = 1) in uint aId;       // image id, bit 31 = element is a closed solid
layout(location = 2) in vec4 aColor;    // normalised bytes

uniform mat4 uView;
uniform mat4 uProj;

out vec3 vView;
out vec3 vWorld;
out vec4 vColor;
flat out uint vId;

void main() {
    vec4 v = uView * vec4(aPos, 1.0);
    vView = v.xyz;
    vWorld = aPos;
    vColor = aColor;
    vId = aId;
    gl_Position = uProj * v;
}
