// The record on the desktop as a thing in space: for every pixel a ray is sent there and lit. One unit is one unit
// of the interface, the middle of the record is 0, y points down and z at the one who looks.
cbuffer All : register(b0) {
    float4 tile;   // where this picture begins, in pixels; pixels in a unit; seconds
    float4 pose;   // where the record is; how much of it can be seen
    float4 lean;   // how it leans, two angles; how far it is turned; how many moments are kept
    float4 arm;    // its angle; how far it is lifted; how bright the lamps are; how high the wide light of them is
    float4 sun;    // where the light in the room is
    float4 accent; // and whether there is a cover
    float4 heat;   // deep notes; high ones; where the light ends before an edge (1 above, 2 on the right, 4 on the left); all together
    float4 lamp[48]; // colour, and how strong the wide light is
    float4 tight[12]; // the light close to the record
    float4 kept[24];
};
Texture2D grooves : register(t0);
Texture2D cover : register(t1);
SamplerState soft : register(s0);

static const float R = 56, LABEL = 34.72, HALF = 150, FAR = 460, WALL = -15;
static const float2 PIVOT = float2(62, -62);

float4 vs(uint i : SV_VertexID) : SV_Position {
    return float4(i == 1 ? 3 : -1, i == 2 ? -3 : 1, 0, 1);
}
float hash(float2 p) {
    float3 q = frac(p.xyx * 0.1031);
    q += dot(q, q.yzx + 33.33);
    return frac((q.x + q.y) * q.z);
}
float3 leant(float3 v) {
    float2 a, b;
    sincos(lean.x, a.x, a.y);
    sincos(lean.y, b.x, b.y);
    v = float3(v.x * a.y - v.z * a.x, v.y, v.x * a.x + v.z * a.y);
    return float3(v.x, v.y * b.y - v.z * b.x, v.y * b.x + v.z * b.y);
}
void ray(float2 at, out float3 from, out float3 way) {
    float2 p = (at - tile.xy) / tile.z - HALF;
    from = leant(float3(0, 0, FAR));
    way = normalize(leant(float3(p, 0)) - from);
}
// The colour of the lamps in a direction.
float3 lamps(float2 d) {
    float k = frac(atan2(d.y, d.x) / 6.2831853 + 1) * 48;
    uint i = (uint)k % 48, j = (i + 1) % 48;
    float a = tight[i / 4][i % 4], b = tight[j / 4][j % 4];
    return lerp(lamp[i].rgb * (0.35 + a), lamp[j].rgb * (0.35 + b), frac(k)) * arm.z;
}
// What a shining thing mirrors: a dark room with two long windows, and the lamps below.
float3 room(float3 d, float3 p) {
    // It is not endless, so what is flat does not mirror the same everywhere.
    d = normalize(d + p * float3(0.011, 0.011, 0));
    float up = saturate(d.z);
    float3 c = lerp(0.05, 0.3, up * up);
    float a = dot(d, normalize(float3(-0.55, -0.62, 0.45))), b = dot(d, normalize(float3(0.7, 0.35, 0.5)));
    c += 1.25 * smoothstep(0.80, 0.95, a) + 0.32 * smoothstep(0.86, 0.97, b);
    return c + lamps(d.xy) * saturate(0.55 - d.z) * 0.9;
}

// The arm, in its own directions: along it, across it, and up.
float3 armed(float3 p) {
    float2 d, q = p.xy - PIVOT;
    sincos(arm.x, d.y, d.x);
    float u = dot(q, d);
    return float3(u, dot(q, float2(-d.y, d.x)), p.z - arm.y * max(u, 0) / 78);
}
float box(float3 p, float3 b, float r) {
    float3 q = abs(p) - b + r;
    return length(max(q, 0)) + min(max(q.x, max(q.y, q.z)), 0) - r;
}
float tin(float2 q, float2 b, float r) {
    float2 d = abs(q) - b + r;
    return length(max(d, 0)) + min(max(d.x, d.y), 0) - r;
}
float2 nearer(float2 a, float2 b) {
    return a.x < b.x ? a : b;
}
// How far away the arm is, and what of it: 0 bright metal, 1 dark metal, 2 the needle.
float2 arms(float3 p) {
    float3 q = armed(p);
    float foot = length(p.xy - PIVOT);
    float2 d = float2(tin(float2(foot, p.z + 5), float2(8.4, 9), 1.4), 1);
    d = nearer(d, float2(tin(float2(foot, p.z - 6), float2(4.7, 7.5), 1.2), 0));
    float h = saturate((q.x + 8) / 72);
    d = nearer(d, float2(length(q - float3(-8 + 72 * h, 0, 10.5 - 5 * h)) - 1.35, 0));
    d = nearer(d, float2(tin(float2(length(q.yz - float2(0, 10.5)), q.x + 11.5), float2(4.3, 3.6), 0.9), 1));
    d = nearer(d, float2(box(q - float3(69, 0, 5.4), float3(7.6, 3.4, 1.5), 0.9), 0));
    d = nearer(d, float2(box(q - float3(71, 0, 3), float3(4.6, 2.3, 1.7), 0.5), 1));
    d = nearer(d, float2(box(q - float3(70, 5, 5.4), float3(0.8, 3, 0.6), 0.5), 0));
    float t = saturate((q.x - 74.5) / 3.5);
    return nearer(d, float2(length(q - float3(74.5 + 3.5 * t, 0, 2.6 - 2.4 * t)) - 0.55, 2));
}
// How much of the light gets past the arm.
float past(float3 p, float3 l) {
    // Most of it is nowhere near.
    float3 q = armed(p + l * ((7 - p.z) / l.z));
    if (abs(q.y) > (q.x < 20 ? 30 : 17) || q.x < -40 || q.x > 95) return 1;
    float s = 1, t = 1.5;
    [loop] for (int i = 0; i < 22 && t < 60; i++) {
        float d = arms(p + l * t).x;
        s = min(s, 5.5 * d / t);
        t += clamp(d, 0.8, 6);
    }
    s = saturate(s);
    return s * s * (3 - 2 * s);
}

// The light on the wall. It is soft everywhere, so a quarter of its points is enough.
float4 glow(float4 at : SV_Position) : SV_Target {
    float2 p = (at.xy - tile.xy) / tile.z - HALF;
    float r = length(p), high = arm.w * arm.w;
    if (r >= HALF * 0.98) return 0;
    float3 sum = 0;
    [loop] for (uint i = 0; i < 48; i++) {
        float2 d;
        sincos(i * 6.2831853 / 48, d.y, d.x);
        // Leaning, one side of it comes closer to the wall.
        float2 off = p - d * R * 0.93 - lean.xy * float2(34, -34);
        float far = dot(off, off);
        float a = 1 / (far + high), b = 1 / (far + 170);
        sum += lamp[i].rgb * (a * a * lamp[i].a * high * high + b * b * tight[i / 4][i % 4] * 28900);
    }
    // The record keeps it from coming to the front, and the edge of the window shall never be seen.
    float k = arm.z * (0.4 + 0.6 * smoothstep(R * 0.9, R * 1.02, r)) * (1 - smoothstep(HALF * 0.4, HALF * 0.98, r));
    int ends = (int)round(heat.z);
    float2 there = (at.xy - tile.xy) / tile.z;
    if (ends & 1) k *= saturate((there.y - 64) / 96);
    if (ends & 2) k *= saturate((236 - there.x) / 70);
    if (ends & 4) k *= saturate((there.x - 64) / 70);
    float white = dot(sum, 0.07);
    float3 seen = pow(1 - exp(-(sum + white) * k), 0.78);
    float a = max(seen.r, max(seen.g, seen.b));
    float much = saturate(a * a * 0.35 + a * 0.65);
    return float4(seen / max(a, 1e-5) * much, much);
}
// The same in full size, with a little noise, or one would see steps in it.
float4 wide(float4 at : SV_Position) : SV_Target {
    float4 c = grooves.SampleLevel(soft, (at.xy - tile.xy) / tile.z / (HALF * 2), 0);
    float noise = (hash(at.xy + frac(tile.w) * 91) - 0.5) / 255;
    float much = saturate(c.a + noise * step(0.004, c.a));
    return float4(c.rgb / max(c.a, 1e-5) * much, much);
}

float flat_(float3 p) {
    float2 q = float2(length(p.xy) - R + 1.3, abs(p.z + 2.3) - 1);
    float d = length(max(q, 0)) + min(max(q.x, q.y), 0) - 1.3;
    // The pin in the middle.
    float pin = length(p - float3(0, 0, clamp(p.z, -2, 2.4))) - 2;
    return min(d, pin);
}
// The cover, softer than it is when many of its points are in one of the screen.
float3 print_(float2 q) {
    float3 c = 0;
    [unroll] for (int i = 0; i < 4; i++) c += cover.SampleLevel(soft, (q + (float2(i & 1, i >> 1) - 0.5) * 0.55 / tile.z) / LABEL * 0.5 + 0.5, 0).rgb;
    return c / 4;
}
float4 record(float4 at : SV_Position) : SV_Target {
    float3 from, way;
    ray(at.xy, from, way);
    float3 wall = from + way * ((WALL - from.z) / way.z);
    from -= pose.xyz;
    float t = (8 - from.z) / way.z, near = 99;
    float3 p = from + way * t;
    // Far beside it there is only its shadow.
    [loop] for (int i = 0; i < 40 && length(p.xy) < R + 14; i++) {
        float d = flat_(p);
        near = min(near, d);
        if (d < 0.02 || p.z < -7) break;
        p += way * max(d, 0.03);
    }
    float there = saturate(1 - near * tile.z);
    // Its shadow on the wall, the softer the higher it is; the lamps under it fill it.
    float3 l = normalize(sun.xyz);
    float high = pose.z - WALL;
    float away_ = length(wall.xy - pose.xy + l.xy / l.z * high) - R;
    float dark = 0.5 * (1 - smoothstep(-high * 0.75, high * 0.95, away_)) * (1 - 0.65 * saturate(arm.z * heat.w * 1.6));
    if (there <= 0) return float4(0, 0, 0, dark * pose.a);

    float r = length(p.xy);
    float2 out_ = p.xy / max(r, 0.001);
    float3 v = -way, col;
    float body = 0.93;
    float3 real = p + pose.xyz;
    float lit = past(real + float3(0, 0, 0.3), normalize(sun.xyz - real));
    float2 turn;
    sincos(-lean.z, turn.x, turn.y);
    float2 q = float2(p.x * turn.y - p.y * turn.x, p.x * turn.x + p.y * turn.y);
    if (p.z > 0.6) {
        // The pin.
        float3 n = normalize(p - float3(0, 0, min(p.z, 2.4)));
        col = room(reflect(way, n), p) * 0.85 + 0.05;
        body = 1;
    } else {
        // Its rim is thicker, the label lies a little lower, and nothing of it is quite even.
        float bead = smoothstep(R - 3.2, R - 1.4, r) * (1 - smoothstep(R - 1.4, R - 0.6, r));
        float edge = smoothstep(R - 1.6, R, r);
        float step_ = exp(-pow((r - LABEL - 0.5) / 0.55, 2));
        float3 n = normalize(float3(out_ * (edge * 1.6 - bead * 0.5 - step_ * 0.75), 1));
        float warp = sin(atan2(q.y, q.x) * 2 + 0.7) * 0.012;
        n = normalize(n + float3(out_ * warp, 0));
        float3 round_ = float3(-out_.y, out_.x, 0);
        float3 ll = normalize(sun.xyz - real), h = normalize(ll + v);
        if (r < LABEL) {
            float3 print = accent.a > 0 ? print_(q) : accent.rgb;
            col = print * (0.42 + 0.62 * saturate(dot(n, ll)) * lerp(0.4, 1, lit));
            col += 0.16 * pow(saturate(dot(n, h)), 26) * lit;
            col *= 1 - 0.55 * smoothstep(LABEL - 1, LABEL, r);
            // The hole, with the shadow of the pin in it.
            col *= smoothstep(1.8, 3.6, length(p.xy + ll.xy * 0.8));
            body = 0.97;
        } else {
            float4 g = grooves.SampleLevel(soft, q / (R * 1.06) * 0.5 + 0.5, 0);
            float cut = smoothstep(LABEL + 1, LABEL + 2.4, r) * (1 - smoothstep(R - 3.2, R - 2.4, r));
            // Light on something with grooves runs along them: two bright wedges, wider where the song is loud.
            float loud = saturate(g.r * 4);
            float along = dot(round_, h), wide = lerp(120, 30, loud);
            float wedge = pow(saturate(1 - along * along), wide);
            float3 fill = normalize(float3(-sun.y * 1.1, sun.x * 0.8, 190)) , hf = normalize(fill + v);
            float other = pow(saturate(1 - pow(dot(round_, hf), 2)), wide * 0.6);
            float line_ = lerp(0.3, 0.34 + 4.2 * g.r, cut);
            col = 0.02 + 0.03 * g.r;
            // What is split by the grooves has a hint of colours.
            float3 split = 1 + 0.17 * cos(6.2831853 * (along * 3.2 + r * 0.013 + float3(0, 0.33, 0.67)));
            col += (0.78 * wedge * split * lit + 0.13 * other * lerp(1, accent.rgb, 0.6)) * line_;
            col -= (g.a - g.r) * 0.03 * cut;
            // Polished, it mirrors a little of the room, and the more the flatter one looks at it.
            float shine_ = 0.035 + 0.5 * pow(1 - saturate(dot(n, v)), 3);
            col += room(reflect(way, n), p * 0.4) * shine_ * lerp(0.5, 1, lit);
            // The lamps behind it creep around the rim.
            float3 back = lamps(out_);
            col += back * (edge * (0.5 + 0.9 * heat.x) + bead * 0.22 + 0.05 * smoothstep(LABEL, R, r) * (0.3 + heat.x));
            // High notes glitter there: points of light that come and go.
            float a = atan2(q.y, q.x) * 14, k = floor(a), when = tile.w * 7 + hash(float2(k, 5)) * 9;
            float bit = pow(hash(float2(k, floor(when))), 6) * sin(frac(when) * 3.1416) * heat.y;
            float2 off = float2((frac(a) - 0.5) / 14 * r, r - R + 1);
            col += bit * (1.1 * exp(-dot(off, off) * 2.2) + 0.35 * exp(-abs(off.x) * 2.4 - off.y * off.y * 6)) * (0.6 + back);
        }
        // The moments that are kept.
        [loop] for (uint i = 0; i < (uint)lean.w; i++) {
            float d = length(q - kept[i].xy);
            col = lerp(col, float3(1, 0.8, 0.42), 1 - smoothstep(0.9, 1.7, d));
            col += float3(1, 0.7, 0.3) * 0.35 * exp(-d * d / 7);
        }
        col += (hash(at.xy) - 0.5) / 255;
    }
    float a = there * body;
    return float4(saturate(col) * a, a + dark * (1 - a)) * pose.a;
}

// One ray at the arm: its colour, and in how much of the pixel it is.
float4 metal(float2 at, out float3 wall) {
    float3 from, way;
    ray(at, from, way);
    float3 p = from + way * ((24 - from.z) / way.z);
    wall = from + way * ((WALL - from.z) / way.z);
    float2 best = float2(99, 0);
    float3 spot = p;
    [loop] for (int i = 0; i < 48; i++) {
        float2 d = arms(p);
        if (d.x < best.x) { best = d; spot = p; }
        if (d.x < 0.02 || p.z < WALL) break;
        p += way * max(d.x * 0.95, 0.03);
    }
    float there = saturate(1 - best.x * tile.z);
    if (there <= 0) return 0;
    float2 e = float2(0.05, 0);
    float3 n = normalize(float3(arms(spot + e.xyy).x - arms(spot - e.xyy).x, arms(spot + e.yxy).x - arms(spot - e.yxy).x, arms(spot + e.yyx).x - arms(spot - e.yyx).x));
    float3 l = normalize(sun.xyz - spot), h = normalize(l - way);
    float lit = saturate(dot(n, l));
    float3 q = armed(spot), local = float3(spot.xy - PIVOT, 0);
    if (q.x > 55) local = float3(spot.xy - PIVOT - normalize(spot.xy - PIVOT) * 69, 0) * 4;
    float3 mirror = room(reflect(way, n), local * 2.4);
    float3 bright = 0.10 + 0.30 * lit + mirror * 0.62 + 0.7 * pow(saturate(dot(n, h)), 60);
    float3 dim = 0.03 + 0.09 * lit + mirror * 0.24 + 0.35 * pow(saturate(dot(n, h)), 40);
    float3 col = best.y == 1 ? dim : best.y == 2 ? bright + accent.rgb * 0.25 : bright;
    // A ring turned into the foot, and brushed metal at the head.
    float foot = length(spot.xy - PIVOT);
    if (best.y == 1 && spot.z > 3 && foot < 8.4) col += 0.16 * exp(-pow((foot - 6.6) / 0.35, 2));
    if (best.y == 0 && q.x > 60) col *= 0.93 + 0.14 * hash(float2(floor(q.y * 5), 3));
    col += lamps(normalize(spot.xy + 0.001)) * saturate(-n.z + 0.35) * 0.35;
    return float4(saturate(col), 1) * there;
}
float4 needle(float4 at : SV_Position) : SV_Target {
    float3 from, way, wall;
    ray(at.xy, from, way);
    // Nothing of it is here.
    float3 near_ = armed(from + way * ((6 - from.z) / way.z));
    if (near_.y > 30 || near_.y < -72 || near_.x < -50 || near_.x > 150) return 0;
    float4 c = 0;
    if (abs(near_.y) < (near_.x < 16 ? 14 : 10) && near_.x > -24 && near_.x < 86) {
        // It is thin, so four rays for every pixel.
        [unroll] for (int i = 0; i < 4; i++) c += metal(at.xy + float2((i & 1) - 0.25 - (i >> 1) * 0.25, (i >> 1) - 0.75 + (i & 1) * 0.5) * 0.5, wall) / 4;
    }
    wall = from + way * ((WALL - from.z) / way.z);
    // Its shadow on the wall; the one on the record is part of the record.
    float dark = 0;
    if (length(wall.xy) > R) dark = 0.26 * (1 - past(wall, normalize(sun.xyz - wall)));
    return float4(c.rgb, c.a + dark * (1 - c.a));
}
