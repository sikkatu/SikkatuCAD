#version 300 es
// Fragment shader of what a calculation puts over the model. The same look as `layer.rs` of the Rust core gives it.
precision highp float;
precision highp int;

in vec3 vView;
in vec4 vColor;
in float vAlong;
flat in uint vId;

uniform int uMode;      // 0 = a solid body, 1 = a veil or a line as it is, 2 = id pass (picking)
uniform float uFlow;    // so many stripes of a stream have gone by

out vec4 outColor;

const float STRIPE = 0.625;     // metres, as in layer.rs
const float WHITE = 0.55;

void main() {
    if (uMode == 2) {
        if (vId == 0u) discard;         // a finger goes through an arrow
        // the bit above the elements of the model says that it is of the layer
        outColor = vec4(float(vId & 255u), float((vId >> 8) & 255u), float((vId >> 16) & 127u) + 128.0, 255.0) / 255.0;
        return;
    }
    vec3 c = vColor.rgb;
    if (uMode == 0) {
        if (vAlong >= 0.0) {
            float t = vAlong / STRIPE;
            float s = fract(t - uFlow);
            float white = smoothstep(0.0, 0.08, s) * (1.0 - smoothstep(0.3, 0.42, s));
            // from far away the stripes are finer than the pixels: their mean
            white = mix(white, 0.32, clamp(fwidth(t) * 2.5 - 0.5, 0.0, 1.0));
            c = mix(c, vec3(1.0), white * WHITE);
        }
        // a map is read by its scale: no light on it (`FLAT` of layer.rs)
        if (vAlong > -1.5) {
            vec3 n = normalize(cross(dFdx(vView), dFdy(vView)));
            c *= 0.72 + 0.28 * abs(n.z);
        }
    }
    outColor = vec4(c, vColor.a);
}
