import { BRAIN_SHAPES } from './learning-brain-sdf';

/*
 * The learning brain as a real solid: a signed distance field raymarched per
 * pixel, so every side of it (hemispheres, folds, cerebellum, stem) is drawn
 * from geometry rather than painted onto flat layers. The geometry is in
 * learning-brain-sdf.ts.
 */
export const BRAIN_VERTEX = `#version 300 es
in vec2 corner;
out vec2 uv;

void main() {
  uv = corner;
  gl_Position = vec4(corner, 0.0, 1.0);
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
 * How brightly a point glows, 0 to 1: the cerebrum's grooves light once the
 * sweep, running front (x -0.95) to back (x 0.95) as lit goes 0 to 1, has
 * passed them. A soft leading edge keeps the sweep from flickering.
 */
float glowAt(vec3 p, vec3 hit) {
  if (hit.y > 0.5) return 0.0;

  float line = smoothstep(0.45, 0.85, hit.z);
  float at = (p.x + 0.95) / 1.9;
  float reach = lit * 1.2 - 0.05;

  return line * (1.0 - smoothstep(reach - 0.12, reach, at));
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
  vec3 surface = tint * (0.3 + 0.3 * sky + 0.8 * diffuse) * cavity;
  surface += vec3(0.35 * glint * cavity + 0.1 * rim * sky);

  float g = glowAt(p, hit);
  return mix(surface, glow, 0.85 * g) + glow * 0.2 * g;
}`;

export const BRAIN_FRAGMENT = `#version 300 es
precision highp float;

in vec2 uv;
out vec4 color;

uniform vec3 base;
uniform vec3 glow;
uniform float lit;
uniform float yaw;
uniform float pixel;

const float VIEW = 1.7;
const float PITCH = 0.38;
${BRAIN_SHAPES}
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
