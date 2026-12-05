/*
 * The shared half of every working loader: a signed distance field scene is
 * raymarched per pixel under a fixed isometric camera and lit like the
 * learning brain, so each loader reads as a small solid object.
 *
 * Each scene supplies `vec3 scene(vec3 p)`: x is the distance to the nearest
 * surface in world units, y a tone that scales the color, and z how much of
 * the theme's accent replaces the base color there (0 to 1).
 */
export const LOADER_VERTEX = `#version 300 es
layout(location = 0) in vec2 corner;
out vec2 uv;

void main() {
  uv = corner;
  gl_Position = vec4(corner, 0.0, 1.0);
}`;

const HELPERS = `
const float PI = 3.14159265;

/* easeInOutQuint: a quick launch and a firm landing, with a rest between moves. */
float ease(float x) {
  x = clamp(x, 0.0, 1.0);
  return x < 0.5 ? 16.0 * x * x * x * x * x : 1.0 - pow(-2.0 * x + 2.0, 5.0) / 2.0;
}

/* How far one move has run, eased, when it spans [from, to] of a cycle's phase. */
float move(float phase, float from, float to) {
  return ease((phase - from) / (to - from));
}

mat2 spin(float angle) {
  float c = cos(angle);
  float s = sin(angle);
  return mat2(c, s, -s, c);
}

float roundBox(vec3 p, vec3 extent, float radius) {
  vec3 q = abs(p) - extent + radius;
  return length(max(q, 0.0)) + min(max(q.x, max(q.y, q.z)), 0.0) - radius;
}

float torus(vec3 p, float major, float minor) {
  return length(vec2(length(p.xz) - major, p.y)) - minor;
}

float octahedron(vec3 p, float size) {
  return (dot(abs(p), vec3(1.0)) - size) * 0.57735;
}

float smoothUnion(float a, float b, float k) {
  float h = clamp(0.5 + 0.5 * (b - a) / k, 0.0, 1.0);
  return mix(b, a, h) - k * h * (1.0 - h);
}

/* The nearer of two surfaces, keeping its tone and accent. */
vec3 nearest(vec3 a, vec3 b) {
  return a.x < b.x ? a : b;
}`;

const CAMERA = `
/* The camera looks down at the classic isometric angle, like the CSS loaders it replaces. */
const float PITCH = 0.6155;
const float YAW = 0.7854;
const float VIEW = 0.78;

vec3 toWorld(vec3 v) {
  v.yz = spin(-PITCH) * v.yz;
  v.xz = spin(-YAW) * v.xz;
  return v;
}

vec3 map(vec3 v) {
  return scene(toWorld(v));
}

vec3 normalAt(vec3 p) {
  vec2 e = vec2(0.003, 0.0);

  return normalize(vec3(
    map(p + e.xyy).x - map(p - e.xyy).x,
    map(p + e.yxy).x - map(p - e.yxy).x,
    map(p + e.yyx).x - map(p - e.yyx).x));
}

float occlusion(vec3 p, vec3 n) {
  float crowd = 0.0;

  for (int i = 1; i <= 3; i++) {
    float h = 0.05 * float(i);
    crowd += (h - map(p + n * h).x) / h;
  }

  return clamp(crowd / 3.0, 0.0, 1.0);
}

/* Lit from the viewer's upper left under a brighter sky, with a soft glint and rim. */
vec3 shade(vec3 p, vec3 hit) {
  vec3 n = normalAt(p);
  vec3 light = normalize(vec3(-0.5, 0.8, 0.6));
  vec3 view = vec3(0.0, 0.0, 1.0);

  float diffuse = max(dot(n, light), 0.0);
  float sky = 0.5 + 0.5 * toWorld(n).y;
  float glint = pow(max(dot(reflect(-light, n), view), 0.0), 20.0);
  float rim = pow(1.0 - max(dot(n, view), 0.0), 3.0);
  float cavity = 1.0 - 0.45 * occlusion(p, n);

  vec3 tint = mix(base, accent, hit.z) * hit.y;
  vec3 lit = tint * (0.28 + 0.3 * sky + 0.75 * diffuse) * cavity;
  return lit + vec3(0.3 * glint * cavity + 0.08 * rim * sky);
}`;

const MARCH = `
void main() {
  vec3 origin = vec3(uv * VIEW, 2.0);
  vec3 dir = vec3(0.0, 0.0, -1.0);

  float t = 0.0;
  float closest = 1e9;
  vec3 hit = vec3(1e9, 1.0, 0.0);

  for (int i = 0; i < 72; i++) {
    hit = map(origin + dir * t);
    closest = min(closest, hit.x);
    if (hit.x < 0.0008 || t > 4.0) break;
    t += hit.x * 0.8;
  }

  // A missed ray that grazed the surface fades the silhouette over one pixel.
  if (hit.x >= 0.0008) {
    float edge = (1.0 - smoothstep(0.0, pixel, closest)) * 0.6;
    color = vec4(base * 0.5 * edge, edge);
    return;
  }

  color = vec4(shade(origin + dir * t, hit), 1.0);
}`;

/** A complete fragment shader around one scene's GLSL. */
export function loaderFragment(scene: string): string {
  return `#version 300 es
precision highp float;

in vec2 uv;
out vec4 color;

uniform vec3 base;
uniform vec3 accent;
uniform float time;
uniform float pixel;
${HELPERS}
${scene}
${CAMERA}
${MARCH}`;
}
