export type RGB = [number, number, number];

/**
 * Resolves one of an element's color properties (its text color by default) to
 * sRGB channels from 0 to 1, whatever color syntax the theme uses.
 */
export function readColor(element: Element, probe: CanvasRenderingContext2D, property = 'color'): RGB {
  probe.clearRect(0, 0, 1, 1);
  probe.fillStyle = getComputedStyle(element).getPropertyValue(property);
  probe.fillRect(0, 0, 1, 1);

  const [red = 0, green = 0, blue = 0] = probe.getImageData(0, 0, 1, 1).data;
  return [red / 255, green / 255, blue / 255];
}
