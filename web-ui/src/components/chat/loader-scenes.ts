/*
 * One GLSL scene per working loader. Each moves, rests, and moves again, and
 * every cycle ends in a pose identical to its start by symmetry, so the loop
 * never jumps. `time` is in seconds; world y points up. Each scene blends in
 * the theme's accent where it moves most, so a theme can color the motion.
 */

/* A square column winds into a spiral and unwinds, turning a quarter turn as it does. */
const TWIST = `
vec3 scene(vec3 p) {
  float phase = fract(time / 2.6);
  float wind = move(phase, 0.05, 0.45) - move(phase, 0.55, 0.95);
  float glow = wind * smoothstep(-0.5, 0.5, p.y);

  p.xz = spin(0.5 * PI * move(phase, 0.05, 0.95) + 2.6 * wind * p.y) * p.xz;

  // Winding stretches distances, so the step is shortened to keep the march exact.
  return vec3(0.8 * roundBox(p, vec3(0.2, 0.52, 0.2), 0.05), 1.0, glow);
}`;

/* One solid melts from a cube to a sphere to a diamond and back while it slowly turns. */
const MORPH = `
vec3 scene(vec3 p) {
  float phase = fract(time / 3.6);
  p.xz = spin(time * 0.9) * p.xz;

  float cube = roundBox(p, vec3(0.34), 0.06);
  float ball = length(p) - 0.46;
  float diamond = octahedron(p, 0.62) - 0.02;

  float rounded = move(phase, 0.1, 0.3);
  float squared = move(phase, 0.76, 0.96);

  float d = mix(cube, ball, rounded);
  d = mix(d, diamond, move(phase, 0.43, 0.63));
  d = mix(d, cube, squared);

  // The accent flows in as the cube rounds off and drains as it squares up again.
  return vec3(d, 1.0, rounded - squared);
}`;

/* Three drops pull apart, circle a third of a turn, and flow back into one. */
const BLOB = `
vec3 scene(vec3 p) {
  float phase = fract(time / 2.6);
  float reach = 0.34 * (move(phase, 0.0, 0.4) - move(phase, 0.5, 0.92));
  float turn = 2.0 * PI / 3.0 * move(phase, 0.1, 0.85);

  p.xz = spin(turn) * p.xz;

  float d = 1e9;
  for (int i = 0; i < 3; i++) {
    float angle = 2.0 * PI * float(i) / 3.0;
    vec3 center = vec3(cos(angle), 0.0, sin(angle)) * reach;
    d = smoothUnion(d, length(p - center) - 0.25, 0.22);
  }

  return vec3(d, 1.0, reach / 0.34);
}`;

/* Three nested rings lie flat, then flip a half turn each on alternating axes, lighting up as they turn. */
const GYRO = `
vec3 ring(vec3 p, float radius, float flip, bool acrossX, float tone) {
  if (acrossX) p.yz = spin(PI * flip) * p.yz;
  else p.xy = spin(PI * flip) * p.xy;

  return vec3(torus(p, radius, 0.055), tone, sin(PI * flip));
}

vec3 scene(vec3 p) {
  float phase = fract(time / 2.8);

  vec3 outer = ring(p, 0.6, move(phase, 0.05, 0.55), true, 1.0);
  vec3 middle = ring(p, 0.43, move(phase, 0.17, 0.67), false, 0.88);
  vec3 inner = ring(p, 0.26, move(phase, 0.29, 0.79), true, 0.76);
  vec3 core = vec3(length(p) - 0.11, 1.15, 1.0);

  return nearest(nearest(outer, middle), nearest(inner, core));
}`;

/* Eight small cubes start as one block, spread along their diagonals, turn, and close again. */
const BURST = `
vec3 scene(vec3 p) {
  float phase = fract(time / 2.4);
  float gap = 0.155 + 0.13 * (move(phase, 0.08, 0.42) - move(phase, 0.58, 0.92));

  p.xz = spin(0.5 * PI * move(phase, 0.25, 0.75)) * p.xz;

  vec3 cell = abs(p) - vec3(gap);
  return vec3(roundBox(cell, vec3(0.15), 0.035), 1.0, (gap - 0.155) / 0.13);
}`;

/* Three plates close into a stack, twist a quarter turn one after another, and fan out again. */
const STACK = `
vec3 plate(vec3 p, float index, float phase) {
  float lag = 0.08 * index;
  float closed = move(phase, 0.04, 0.3) - move(phase, 0.7, 0.94);
  float twist = 0.5 * PI * move(phase, 0.22 + lag, 0.62 + lag);

  p.y -= (1.0 - index) * mix(0.24, 0.12, closed);
  p.xz = spin(twist) * p.xz;

  // The top plate carries the accent.
  return vec3(roundBox(p, vec3(0.4, 0.045, 0.4), 0.035), 1.15 - 0.2 * index, index < 0.5 ? 1.0 : 0.0);
}

vec3 scene(vec3 p) {
  float phase = fract(time / 2.6);

  return nearest(nearest(plate(p, 0.0, phase), plate(p, 1.0, phase)), plate(p, 2.0, phase));
}`;

export const loaderScenes = { morph: MORPH, twist: TWIST, blob: BLOB, gyro: GYRO, burst: BURST, stack: STACK } as const;

export type LoaderVariant = keyof typeof loaderScenes;
