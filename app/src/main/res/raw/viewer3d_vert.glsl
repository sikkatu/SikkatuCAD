#version 300 es
// Vertex shader of the 3D viewer (phase 4B). Vertices arrive already placed in the world, relative to
// the model centre (MeshModel), so there is no model matrix. The ghost of an element that is being moved,
// turned or copied is the same element drawn again with a turn and a shift (modes 3 and 4).
layout(location = 0) in vec3 aPos;
layout(location = 1) in uint aId;       // image id, bit 31 = element is a closed solid
layout(location = 2) in vec4 aColor;    // normalised bytes

uniform mat4 uView;
uniform mat4 uProj;
uniform int uMode;      // 3, 4 = the ghost: only the element uGhost, turned about uPivot and shifted by uOffset
uniform uint uGhost;
uniform vec3 uOffset;
uniform vec2 uRot;      // cos, sin of the turn about the vertical line through uPivot
uniform vec2 uPivot;

out vec3 vView;
out vec3 vWorld;
out vec4 vColor;
flat out uint vId;

void main() {
    vec3 p = aPos;
    vColor = aColor;
    vId = aId;
    if (uMode >= 3) {
        if ((aId & 0x7FFFFFFFu) != uGhost) {
            // not the ghost: every vertex goes to the same point outside the view, the triangle is dropped
            vView = vec3(0.0);
            vWorld = vec3(0.0);
            gl_Position = vec4(2.0, 2.0, 2.0, 1.0);
            return;
        }
        vec2 r = p.xy - uPivot;
        p.xy = uPivot + vec2(uRot.x * r.x - uRot.y * r.y, uRot.y * r.x + uRot.x * r.y);
        p += uOffset;
    }
    vec4 v = uView * vec4(p, 1.0);
    vView = v.xyz;
    vWorld = p;
    gl_Position = uProj * v;
}
