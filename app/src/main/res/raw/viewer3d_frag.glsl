#version 300 es
// Fragment shader of the 3D viewer (phase 4B). Same look as the CPU renderer of the Rust core
// (raster/mod.rs): flat shading with ambient 0.38 and one light, the inside of a closed solid is
// hidden, except where a section cuts it open: there it is painted in the cap colour.
precision highp float;
precision highp int;

in vec3 vView;
in vec3 vWorld;
in vec4 vColor;
flat in uint vId;

uniform int uMode;          // 0 = shaded surface, 1 = line, 2 = id pass (picking), 3 = ghost surface, 4 = ghost line
uniform int uSection;       // 1 = cut away everything above uSecZ
uniform float uSecZ;        // section height, relative to the model centre
uniform uint uSelected;     // image id of the selected element, 0 = none
uniform vec4 uSelColor;     // rgb = tint, a = how much of it
uniform vec4 uGhostColor;   // the ghost: rgb, a = its opacity in this pass
uniform highp sampler2D uBands; // C14.2: the layers of walls (SectionBands.kt), read by image id
uniform int uBandsOn;       // 1 = there are bands
uniform int uBandPer;       // elements per row of uBands
uniform vec3 uEye;          // the eye, relative to the model centre

out vec4 outColor;

// camera space here is x right, y up, z towards the viewer (Rust: z forward), so z flips
const vec3 LIGHT = vec3(-0.35, 0.55, 0.76);
const vec3 CAP = vec3(0.1686, 0.1843, 0.2196);   // #2B2F38

// The colour of the cut under this pixel: the back face seen through the cut is moved along the ray of the eye onto
// the cut plane, and the band of the wall's layers it falls in gives the colour (the CPU renderer does the same).
vec3 capColour(uint id) {
    if (uBandsOn == 0) return CAP;
    int i = int(id);
    ivec2 at = ivec2((i % uBandPer) * 9, i / uBandPer);
    if (at.y >= textureSize(uBands, 0).y) return CAP;
    vec4 h = texelFetch(uBands, at, 0);
    int n = int(h.w + 0.5);
    if (n <= 0) return CAP;
    float dz = vWorld.z - uEye.z;
    if (abs(dz) < 1e-6) return CAP;
    vec3 pc = uEye + (vWorld - uEye) * ((uSecZ - uEye.z) / dz);
    float s = dot(pc.xy, h.xy);
    if (s < h.z - 1e-3) return CAP;
    for (int k = 1; k <= 8; k++) {
        if (k > n) break;
        vec4 t = texelFetch(uBands, at + ivec2(k, 0), 0);
        if (s <= t.x + 1e-3) return t.yzw;
    }
    return CAP;
}

void main() {
    if (uSection != 0 && vWorld.z > uSecZ) {
        discard;
    }
    uint id = vId & 0x7FFFFFFFu;
    if (uMode == 4) {
        outColor = vec4(uGhostColor.rgb, min(1.0, uGhostColor.a * 2.0));
        return;
    }
    if (uMode == 1) {
        vec3 c = vColor.rgb;
        if (id == uSelected) c = mix(c, uSelColor.rgb, uSelColor.a);
        outColor = vec4(c, 1.0);
        return;
    }
    bool closed = (vId & 0x80000000u) != 0u;
    bool front = gl_FrontFacing;
    vec3 rgb;
    if (!front && closed) {
        if (uSection == 0) {
            discard;                      // the inside of a solid is never seen from outside
        }
        rgb = capColour(id);
    } else {
        vec3 n = normalize(cross(dFdx(vView), dFdy(vView)));
        if (n.z < 0.0) n = -n;            // always towards the viewer, like the Rust renderer
        float k = 0.38 + 0.62 * max(dot(n, normalize(LIGHT)), 0.0);
        rgb = min(vColor.rgb * (k * 1.08), vec3(1.0));
    }
    if (uMode == 2) {
        outColor = vec4(float(id & 255u), float((id >> 8) & 255u), float((id >> 16) & 255u), 255.0) / 255.0;
        return;
    }
    if (uMode == 3) {
        outColor = vec4(mix(rgb, uGhostColor.rgb, 0.6), uGhostColor.a);
        return;
    }
    if (id == uSelected) rgb = mix(rgb, uSelColor.rgb, uSelColor.a);
    outColor = vec4(rgb, vColor.a);
}
