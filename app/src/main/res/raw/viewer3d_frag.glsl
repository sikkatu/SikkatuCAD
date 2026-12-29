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
flat in int vMeant;
in vec3 vAway;

uniform int uMode;          // 0 = shaded surface, 1 = line, 2 = id pass (picking), 3 = ghost surface, 4 = ghost line, 5 = the ground
uniform int uCutCount;      // so many planes of uCuts cut the model
uniform vec4 uCuts[2];      // what lies beyond dot(xyz, p) = w is not drawn, relative to the model centre
uniform int uPass;          // 1 = the shadows of the elements that are not looked at
uniform uint uSelected;     // image id of the selected element, 0 = none
uniform vec4 uSelColor;     // rgb = tint, a = how much of it
uniform vec4 uGhostColor;   // the ghost: rgb, a = its opacity in this pass
uniform highp sampler2D uBands; // C14.2: the layers of walls (SectionBands.kt), read by image id
uniform int uBandsOn;       // 1 = there are bands
uniform int uBandPer;       // elements per row of uBands
uniform vec3 uEye;          // the eye, relative to the model centre
uniform vec4 uSun;          // for one who walks: the light, that stays where it is when the head turns, in camera space; w = 1
uniform vec4 uFloors[8];    // left, front, right, back of the floors of the house: the ground is not drawn there
uniform int uFloorCount;
uniform vec3 uSky;

out vec4 outColor;

// camera space here is x right, y up, z towards the viewer (Rust: z forward), so z flips
const vec3 LIGHT = vec3(-0.35, 0.55, 0.76);
const vec3 CAP = vec3(0.1686, 0.1843, 0.2196);   // #2B2F38

const vec3 GRASS = vec3(0.735, 0.775, 0.700);

const vec3 VEIL = vec3(0.4863, 0.5333, 0.6078);  // #7C889B, as in view.rs
const float PALE = 0.28;
const float EDGE = 0.8;        // of the edges of a shadow that is selected

// The colour of the cut under this pixel: the back face seen through the cut is moved along the ray of the eye onto
// the cut plane, and the band of the wall's layers it falls in gives the colour (the CPU renderer does the same). With
// two planes it is the one through which the ray comes into what is kept: the last that it meets.
vec3 capColour(uint id) {
    if (uBandsOn == 0) return CAP;
    int i = int(id);
    ivec2 at = ivec2((i % uBandPer) * 9, i / uBandPer);
    if (at.y >= textureSize(uBands, 0).y) return CAP;
    vec4 h = texelFetch(uBands, at, 0);
    int n = int(h.w + 0.5);
    if (n <= 0) return CAP;
    float t = 0.0;
    for (int k = 0; k < uCutCount; k++) {
        float eye = uCuts[k].w - dot(uCuts[k].xyz, uEye);
        float here = uCuts[k].w - dot(uCuts[k].xyz, vWorld);
        if (eye < 0.0 && here - eye > 1e-6) t = max(t, -eye / (here - eye));
    }
    vec3 pc = uEye + (vWorld - uEye) * t;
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
    for (int k = 0; k < uCutCount; k++) {
        if (dot(uCuts[k].xyz, vWorld) > uCuts[k].w) discard;
    }
    uint id = vId & 0x7FFFFFFFu;
    if (uMode == 5) {
        for (int k = 0; k < uFloorCount; k++) {
            if (vWorld.x > uFloors[k].x && vWorld.y > uFloors[k].y && vWorld.x < uFloors[k].z && vWorld.y < uFloors[k].w) discard;
        }
        // a line every metre, so that one sees how far it is and that one moves
        float away = distance(vWorld, uEye);
        vec2 wide = max(fwidth(vWorld.xy), vec2(1e-4));
        vec2 off = (0.5 - abs(fract(vWorld.xy) - 0.5)) / wide;
        float line = (1.0 - min(min(off.x, off.y), 1.0)) * (1.0 - smoothstep(8.0, 35.0, away));
        outColor = vec4(mix(GRASS * (1.0 - 0.13 * line), uSky, smoothstep(30.0, 220.0, away)), 1.0);
        return;
    }
    if (uMode == 4) {
        outColor = vec4(uGhostColor.rgb, min(1.0, uGhostColor.a * 2.0));
        return;
    }
    if (uMode == 1) {
        if (uPass == 1) {
            outColor = id == uSelected ? vec4(uSelColor.rgb, EDGE) : vec4(VEIL, PALE);
            return;
        }
        vec3 c = vColor.rgb;
        if (id == uSelected) c = mix(c, uSelColor.rgb, uSelColor.a);
        outColor = vec4(c, 1.0);
        return;
    }
    bool closed = (vId & 0x80000000u) != 0u;
    bool front = gl_FrontFacing;
    vec3 own = uPass == 1 ? VEIL : vColor.rgb;
    vec3 rgb;
    if (!front && closed) {
        if (uCutCount == 0) {
            discard;                      // the inside of a solid is never seen from outside
        }
        // a colour that stands for something is on the cut face too, not the layers of the wall
        rgb = vMeant == 1 || uPass == 1 ? own : capColour(id);
    } else {
        // a bar is round, the lids at its ends and everything else have flat faces
        vec3 n = dot(vAway, vAway) > 0.36 ? normalize(vAway) : normalize(cross(dFdx(vView), dFdy(vView)));
        // always towards the viewer, like the Rust renderer; a floor close by is seen from above although it does not look at the eye
        if (uSun.w > 0.5 ? dot(n, vView) > 0.0 : n.z < 0.0) n = -n;
        float lit = max(dot(n, normalize(LIGHT)), 0.0);
        // such a colour is shaded a little only, so that it is found in the legend
        float k = vMeant == 1 ? 0.76 + 0.24 * lit : (0.38 + 0.62 * lit) * 1.08;
        if (uSun.w > 0.5) {
            // four walls, floor and ceiling of a room are six shades, none of them dark
            float half_lit = 0.5 + 0.5 * dot(n, uSun.xyz);
            k = vMeant == 1 ? 0.7 + 0.3 * half_lit : 0.5 + 0.5 * half_lit;
        }
        rgb = min(own * k, vec3(1.0));
    }
    if (uMode == 2) {
        outColor = vec4(float(id & 255u), float((id >> 8) & 255u), float((id >> 16) & 255u), 255.0) / 255.0;
        return;
    }
    if (uMode == 3) {
        // a bar is too thin for a veil
        outColor = vec4(mix(rgb, uGhostColor.rgb, 0.6), dot(vAway, vAway) > 0.0 ? max(uGhostColor.a, 0.85) : uGhostColor.a);
        return;
    }
    if (uPass == 1) {
        // what lies in it is seen as well as before
        if (id == uSelected) rgb = mix(rgb, uSelColor.rgb, uSelColor.a);
        outColor = vec4(rgb, PALE);
        return;
    }
    if (id == uSelected) rgb = mix(rgb, uSelColor.rgb, uSelColor.a);
    outColor = vec4(rgb, vColor.a);
}
