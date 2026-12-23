#version 300 es
// Vertex shader of what a calculation puts over the model (SceneLayer.kt): vertices relative to the model centre.
layout(location = 0) in vec3 aPos;
layout(location = 1) in uint aId;       // the thing of the layer, counted from 1; 0 = none
layout(location = 2) in vec4 aColor;    // normalised bytes
layout(location = 3) in float aAlong;   // metres along a stream; below zero: no stream

uniform mat4 uView;
uniform mat4 uProj;

out vec3 vView;
out vec4 vColor;
out float vAlong;
flat out uint vId;

void main() {
    vec4 v = uView * vec4(aPos, 1.0);
    vView = v.xyz;
    vColor = aColor;
    vAlong = aAlong;
    vId = aId;
    gl_Position = uProj * v;
}
