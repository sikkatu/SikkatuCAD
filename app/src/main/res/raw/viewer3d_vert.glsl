#version 300 es
// Vertex shader of the 3D viewer (phase 4B). Vertices arrive already placed in the world, relative to
// the model centre (MeshModel), so there is no model matrix. The ghost of an element that is being moved,
// turned or copied is the same element drawn again with a turn and a shift (modes 3 and 4).
layout(location = 0) in vec3 aPos;
layout(location = 1) in uint aId;       // image id, bit 31 = element is a closed solid
layout(location = 2) in vec4 aColor;    // normalised bytes
layout(location = 3) in vec4 aAway;     // of a bar: the way from its axis, and its radius as 1/255 of 63.75 mm; 0 = no bar

uniform mat4 uView;
uniform mat4 uProj;
uniform int uMode;      // 3, 4 = the ghost: only the element uGhost, turned about uPivot and shifted by uOffset; 5 = the ground
uniform uint uGhost;
uniform vec3 uOffset;
uniform vec2 uRot;      // cos, sin of the turn about the vertical line through uPivot
uniform vec2 uPivot;
// What each element looks like (Look.kt), read by image id: rgb = its colour, a = 0 its own colour, 1 not shown,
// 2 only a shadow, 255 painted in rgb.
uniform highp sampler2D uLook;
uniform int uLookOn;    // 1 = there is such a table
uniform int uPass;      // 0 = what is shown, 1 = the shadows
uniform float uPixel;   // the size of a pixel one metre from the eye
uniform float uApart;   // for one who walks: how much nearer each of 61 neighbours in the list lies than the one before

out vec3 vView;
out vec3 vWorld;
out vec4 vColor;
flat out uint vId;
flat out int vMeant;    // 1 = the colour stands for something in a legend
out vec3 vAway;         // of a bar: its normal, for the eye; 0 = no bar

// every vertex goes to the same point outside the view: the triangle is dropped
void drop() {
    vView = vec3(0.0);
    vWorld = vec3(0.0);
    vAway = vec3(0.0);
    gl_Position = vec4(2.0, 2.0, 2.0, 1.0);
}

void main() {
    vec3 p = aPos;
    vColor = aColor;
    vId = aId;
    vMeant = 0;
    uint id = aId & 0x7FFFFFFFu;
    if (uMode < 3) {
        vec4 look = uLookOn != 0 ? texelFetch(uLook, ivec2(int(id & 1023u), int(id >> 10)), 0) : vec4(0.0);
        int state = int(look.a * 255.0 + 0.5);
        if (state == 1 || (state == 2) != (uPass == 1)) {
            drop();
            return;
        }
        if (state == 255) {
            vColor = vec4(look.rgb, aColor.a);
            vMeant = 1;
        }
    } else if (uMode < 5) {
        if (id != uGhost) {
            drop();
            return;
        }
        vec2 r = p.xy - uPivot;
        p.xy = uPivot + vec2(uRot.x * r.x - uRot.y * r.y, uRot.y * r.x + uRot.x * r.y);
        p += uOffset;
    }
    vec4 v = uView * vec4(p, 1.0);
    vAway = vec3(0.0);
    float thick = aAway.w * 0.06375;
    if (thick > 0.0) {
        vec3 away = aAway.xyz * 2.0 - 1.0;
        // seen from afar a bar is a line of one and a half pixels, and of six when it is shown through the walls or moved
        float least = -v.z * uPixel * (uMode == 3 ? 3.0 : 0.75);
        if (uMode <= 3 && least > thick) {
            p += away * (least - thick);
            v = uView * vec4(p, 1.0);
        }
        vAway = mat3(uView) * away;
    }
    vView = v.xyz;
    vWorld = p;
    gl_Position = uProj * v;
    if (uApart > 0.0) {
        // the top of a beam in the plane of the floor would flicker through it: one of the two is always the nearer one
        vec4 near = uProj * vec4(v.xyz * (1.0 - uApart * float(id % 61u)), 1.0);
        gl_Position.z = near.z / near.w * gl_Position.w;
    }
}
