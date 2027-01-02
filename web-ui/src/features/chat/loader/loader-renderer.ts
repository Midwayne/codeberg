import type { RGB } from '@/features/themes/css-color';
import { LOADER_VERTEX, loaderFragment } from './loader-glsl';
import { loaderScenes, type LoaderVariant } from './loader-scenes';

/* Half the visible width, in world units; matches VIEW in the shader. */
const VIEW = 0.78;

type Uniform = WebGLUniformLocation | null;

type Program = { program: WebGLProgram; time: Uniform; base: Uniform; accent: Uniform; pixel: Uniform };

/** The theme's loader colors, as sRGB channels from 0 to 1. */
export type LoaderColors = { base: RGB; accent: RGB };

type Shared = { canvas: HTMLCanvasElement; gl: WebGL2RenderingContext; programs: Map<LoaderVariant, Program | null> };

/*
 * Every loader draws through one WebGL context and copies the result into its
 * own 2D canvas. A loader mounts for each turn, and browsers cap live WebGL
 * contexts, so one shared context never runs out. Undefined means not tried
 * yet; null means WebGL is unavailable or was lost.
 */
let shared: Shared | null | undefined;

/** Draws one frame of a loader into a 2D canvas; false when WebGL cannot draw it. */
export function drawLoader(target: CanvasRenderingContext2D, variant: LoaderVariant, seconds: number, colors: LoaderColors): boolean {
  const context = sharedContext();
  const program = context && programFor(context, variant);
  if (!context || !program) return false;

  const { canvas, gl } = context;
  const { width, height } = target.canvas;
  if (canvas.width !== width || canvas.height !== height) {
    canvas.width = width;
    canvas.height = height;
  }

  gl.viewport(0, 0, width, height);
  gl.useProgram(program.program);
  gl.uniform1f(program.time, seconds);
  gl.uniform3f(program.base, ...colors.base);
  gl.uniform3f(program.accent, ...colors.accent);
  gl.uniform1f(program.pixel, (2 * VIEW) / width);
  gl.drawArrays(gl.TRIANGLE_STRIP, 0, 4);

  // The drawing buffer is still intact within this task, so it can be copied now.
  target.clearRect(0, 0, width, height);
  target.drawImage(canvas, 0, 0);

  return true;
}

function sharedContext(): Shared | null {
  if (shared !== undefined) return shared;

  const canvas = document.createElement('canvas');
  const gl = canvas.getContext?.('webgl2', { alpha: true, premultipliedAlpha: true, antialias: false });
  if (!gl) return (shared = null);

  const corners = gl.createBuffer();
  gl.bindBuffer(gl.ARRAY_BUFFER, corners);
  gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([-1, -1, 1, -1, -1, 1, 1, 1]), gl.STATIC_DRAW);
  gl.enableVertexAttribArray(0);
  gl.vertexAttribPointer(0, 2, gl.FLOAT, false, 0, 0);

  canvas.addEventListener('webglcontextlost', () => {
    shared = null;
  });

  return (shared = { canvas, gl, programs: new Map() });
}

/* Shaders compile the first time each loader is shown, not all at once. */
function programFor({ gl, programs }: Shared, variant: LoaderVariant): Program | null {
  if (programs.has(variant)) return programs.get(variant)!;

  const program = linkProgram(gl, loaderFragment(loaderScenes[variant]));
  const entry = program && {
    program,
    time: gl.getUniformLocation(program, 'time'),
    base: gl.getUniformLocation(program, 'base'),
    accent: gl.getUniformLocation(program, 'accent'),
    pixel: gl.getUniformLocation(program, 'pixel'),
  };

  programs.set(variant, entry);
  return entry;
}

function linkProgram(gl: WebGL2RenderingContext, fragmentSource: string): WebGLProgram | null {
  const vertex = compile(gl, gl.VERTEX_SHADER, LOADER_VERTEX);
  const fragment = compile(gl, gl.FRAGMENT_SHADER, fragmentSource);
  if (!vertex || !fragment) return null;

  const program = gl.createProgram();
  gl.attachShader(program, vertex);
  gl.attachShader(program, fragment);
  gl.linkProgram(program);

  gl.deleteShader(vertex);
  gl.deleteShader(fragment);

  return gl.getProgramParameter(program, gl.LINK_STATUS) ? program : null;
}

function compile(gl: WebGL2RenderingContext, type: number, source: string): WebGLShader | null {
  const shader = gl.createShader(type);
  if (!shader) return null;

  gl.shaderSource(shader, source);
  gl.compileShader(shader);

  if (gl.getShaderParameter(shader, gl.COMPILE_STATUS)) return shader;

  console.warn('Loader shader failed to compile:', gl.getShaderInfoLog(shader));
  return null;
}
