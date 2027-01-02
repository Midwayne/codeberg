import type { RGB } from '@/features/themes/css-color';
import { BRAIN_FRAGMENT, BRAIN_VERTEX } from './learning-brain-shader';

/* Half the visible width, in world units; matches VIEW in the shader. */
const VIEW = 1.7;

/** How the brain looks in one frame. */
export interface BrainLook {
  yaw: number;
  base: RGB;
  /** The color lit grooves glow with. */
  glow: RGB;
  /** How far the glow has swept through the grooves, front to back: 0 to 1. */
  lit: number;
}

export interface BrainRenderer {
  draw(look: BrainLook): void;
  dispose(): void;
}

/** Draws the brain into a canvas with WebGL 2, or returns null where that is unavailable. */
export function createBrainRenderer(canvas: HTMLCanvasElement): BrainRenderer | null {
  const gl = canvas.getContext?.('webgl2', { alpha: true, premultipliedAlpha: true, antialias: false });
  if (!gl) return null;

  const program = linkProgram(gl);
  if (!program) return null;

  const corners = gl.createBuffer();
  gl.bindBuffer(gl.ARRAY_BUFFER, corners);
  gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([-1, -1, 1, -1, -1, 1, 1, 1]), gl.STATIC_DRAW);

  const corner = gl.getAttribLocation(program, 'corner');
  gl.enableVertexAttribArray(corner);
  gl.vertexAttribPointer(corner, 2, gl.FLOAT, false, 0, 0);

  const yawAt = gl.getUniformLocation(program, 'yaw');
  const baseAt = gl.getUniformLocation(program, 'base');
  const glowAt = gl.getUniformLocation(program, 'glow');
  const litAt = gl.getUniformLocation(program, 'lit');
  const pixelAt = gl.getUniformLocation(program, 'pixel');

  return {
    draw({ yaw, base, glow, lit }) {
      gl.viewport(0, 0, canvas.width, canvas.height);
      gl.uniform1f(yawAt, yaw);
      gl.uniform3f(baseAt, ...base);
      gl.uniform3f(glowAt, ...glow);
      gl.uniform1f(litAt, lit);
      gl.uniform1f(pixelAt, (2 * VIEW) / canvas.width);
      gl.drawArrays(gl.TRIANGLE_STRIP, 0, 4);
    },
    dispose() {
      gl.deleteBuffer(corners);
      gl.deleteProgram(program);
    },
  };
}

function linkProgram(gl: WebGL2RenderingContext): WebGLProgram | null {
  const program = gl.createProgram();
  const vertex = compile(gl, gl.VERTEX_SHADER, BRAIN_VERTEX);
  const fragment = compile(gl, gl.FRAGMENT_SHADER, BRAIN_FRAGMENT);
  if (!vertex || !fragment) return null;

  gl.attachShader(program, vertex);
  gl.attachShader(program, fragment);
  gl.linkProgram(program);

  gl.deleteShader(vertex);
  gl.deleteShader(fragment);

  if (!gl.getProgramParameter(program, gl.LINK_STATUS)) return null;

  gl.useProgram(program);
  return program;
}

function compile(gl: WebGL2RenderingContext, type: number, source: string): WebGLShader | null {
  const shader = gl.createShader(type);
  if (!shader) return null;

  gl.shaderSource(shader, source);
  gl.compileShader(shader);

  return gl.getShaderParameter(shader, gl.COMPILE_STATUS) ? shader : null;
}
