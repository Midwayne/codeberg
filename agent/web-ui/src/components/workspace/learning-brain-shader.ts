/*
 * The learning brain as a real solid: a signed distance field raymarched per
 * pixel, so every side of it (hemispheres, folds, cerebellum, stem) is drawn
 * from geometry rather than painted onto flat layers.
 *
 * World units: x runs front (negative) to back, y up, z across the hemispheres.
 */
export const BRAIN_VERTEX = `#version 300 es
in vec2 corner;
out vec2 uv;

void main() {
  uv = corner;
  gl_Position = vec4(corner, 0.0, 1.0);
}`;

const SHAPES = `
float ellipsoid(vec3 p, vec3 r) {
  float k0 = length(p / r);
  float k1 = length(p / (r * r));
  return k0 * (k0 - 1.0) / k1;
}

float smoothUnion(float a, float b, float k) {
  float h = clamp(0.5 + 0.5 * (b - a) / k, 0.0, 1.0);
  return mix(b, a, h) - k * h * (1.0 - h);
}

float capsule(vec3 p, vec3 a, vec3 b, float r) {
  vec3 pa = p - a;
  vec3 ba = b - a;
  float h = clamp(dot(pa, ba) / dot(ba, ba), 0.0, 1.0);
  return length(pa - ba * h) - r;
}

/*
 * Folds: rounded ridges with narrow grooves between them, where a warped
 * gyroid crosses zero. Returns 0 deep in a groove and 1 on top of a ridge.
 */
float ridges(vec3 p) {
  vec3 q = p * 8.0 + 0.7 * sin(p.yzx * 4.5 + 1.3);
  float g = dot(sin(q), cos(q.yzx));
  return sqrt(smoothstep(0.0, 0.95, abs(g)));
}

/* The lateral fissure: a deep groove on the outer face that sets off the temporal lobe. */
float lateralFissure(vec3 p) {
  float rise = p.x + 0.6;
  float line = abs(p.y + 0.2 - 0.32 * rise + 0.12 * rise * rise);
  float span = smoothstep(-0.7, -0.5, p.x) * (1.0 - smoothstep(0.15, 0.4, p.x));
  float outer = smoothstep(0.0, 0.25, p.z);
  return 0.8 * (1.0 - smoothstep(0.0, 0.07, line)) * span * outer;
}

/* One hemisphere, long and low: frontal lobe, crown, occipital point, temporal lobe below. */
float hemisphere(vec3 p) {
  float crown = ellipsoid(p - vec3(0.05, 0.1, 0.0), vec3(0.9, 0.55, 0.44));
  float frontal = ellipsoid(p - vec3(-0.5, 0.02, -0.02), vec3(0.46, 0.46, 0.41));
  float occipital = ellipsoid(p - vec3(0.6, 0.0, -0.02), vec3(0.42, 0.42, 0.38));
  float temporal = ellipsoid(p - vec3(-0.08, -0.27, 0.08), vec3(0.5, 0.26, 0.3));

  float upper = smoothUnion(smoothUnion(crown, frontal, 0.15), occipital, 0.15);
  return smoothUnion(upper, temporal, 0.08);
}

/* x: distance, y: 0 cerebrum, 1 cerebellum, 2 stem, z: how deep in a groove (0 to 1). */
vec3 brain(vec3 p) {
  // The hemispheres blend into one another, so they read as one connected brain.
  vec3 side = vec3(p.x, p.y, abs(p.z) - 0.36);
  float left = hemisphere(vec3(p.x, p.y, p.z - 0.36));
  float right = hemisphere(vec3(p.x, p.y, -p.z - 0.36));

  float groove = max(1.0 - ridges(p), lateralFissure(side));
  float crown = ellipsoid(p - vec3(0.0, 0.08, 0.0), vec3(0.9, 0.55, 0.62));
  float front = ellipsoid(p - vec3(-0.45, 0.0, 0.0), vec3(0.5, 0.45, 0.6));
  float bridge = smoothUnion(crown, front, 0.15);

  float cortex = smoothUnion(smoothUnion(left, right, 0.16), bridge, 0.1) + 0.05 * groove;

  vec3 c = p - vec3(0.52, -0.44, 0.0);
  float folia = 0.5 + 0.5 * sin(c.y * 75.0 - c.x * 18.0);
  float cerebellum = ellipsoid(vec3(c.x, c.y, abs(c.z) - 0.22), vec3(0.32, 0.2, 0.32)) + 0.01 * folia;

  float stem = capsule(p, vec3(0.22, -0.3, 0.0), vec3(0.14, -0.74, 0.0), 0.11);

  if (stem < cortex && stem < cerebellum) return vec3(stem, 2.0, 0.0);
  if (cerebellum < cortex) return vec3(cerebellum, 1.0, 0.5 * folia);
  return vec3(cortex, 0.0, groove);
}`;

const LIGHTING = `
vec3 turn(vec3 p) {
  float cy = cos(yaw);
  float sy = sin(yaw);
  float cp = cos(PITCH);
  float sp = sin(PITCH);

  p = vec3(p.x, cp * p.y - sp * p.z, sp * p.y + cp * p.z);
  return vec3(cy * p.x + sy * p.z, p.y, -sy * p.x + cy * p.z);
}

vec3 normalAt(vec3 p) {
  vec2 e = vec2(0.004, 0.0);

  return normalize(vec3(
    brain(p + e.xyy).x - brain(p - e.xyy).x,
    brain(p + e.yxy).x - brain(p - e.yxy).x,
    brain(p + e.yyx).x - brain(p - e.yyx).x));
}

/* Ambient occlusion: how much nearby surface crowds this point, from 0 (open) to 1. */
float occlusion(vec3 p, vec3 n) {
  float crowd = 0.0;

  for (int i = 1; i <= 3; i++) {
    float h = 0.04 * float(i);
    crowd += (h - brain(p + n * h).x) / h;
  }

  return clamp(crowd / 3.0, 0.0, 1.0);
}

/*
 * Lit from the viewer's upper left with a brighter sky above, so the crown
 * catches light and the underside falls into shade. Grooves and creases
 * darken, and a faint rim separates the brain from the header.
 */
vec3 shade(vec3 p, vec3 hit, vec3 view) {
  vec3 n = normalAt(p);
  vec3 light = normalize(turn(vec3(-0.5, 0.75, 0.6)));
  vec3 up = turn(vec3(0.0, 1.0, 0.0));

  float diffuse = max(dot(n, light), 0.0);
  float sky = 0.5 + 0.5 * dot(n, up);
  float glint = pow(max(dot(reflect(-light, n), view), 0.0), 24.0);
  float rim = pow(1.0 - max(dot(n, view), 0.0), 3.0);
  float cavity = (1.0 - 0.42 * hit.z) * (1.0 - 0.4 * occlusion(p, n));

  vec3 tint = hit.y > 1.5 ? base * 0.72 : hit.y > 0.5 ? base * 0.82 : base;
  vec3 lit = tint * (0.3 + 0.3 * sky + 0.8 * diffuse) * cavity;
  return lit + vec3(0.35 * glint * cavity + 0.1 * rim * sky);
}`;

export const BRAIN_FRAGMENT = `#version 300 es
precision highp float;

in vec2 uv;
out vec4 color;

uniform vec3 base;
uniform float yaw;
uniform float pixel;

const float VIEW = 1.7;
const float PITCH = 0.38;
${SHAPES}
${LIGHTING}

void main() {
  vec3 origin = turn(vec3(uv * VIEW + vec2(0.0, 0.05), 2.0));
  vec3 dir = turn(vec3(0.0, 0.0, -1.0));

  float t = 0.0;
  float nearest = 1e9;
  vec3 hit = vec3(1e9);

  for (int i = 0; i < 80; i++) {
    hit = brain(origin + dir * t);
    nearest = min(nearest, hit.x);
    if (hit.x < 0.001 || t > 4.0) break;
    t += hit.x * 0.7;
  }

  if (hit.x >= 0.001) {
    float edge = (1.0 - smoothstep(0.0, pixel, nearest)) * 0.6;
    color = vec4(base * 0.5 * edge, edge);
    return;
  }

  color = vec4(shade(origin + dir * t, hit, -dir), 1.0);
}`;
