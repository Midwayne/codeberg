/*
 * How to choose a theme's faces and text size. The model only picks preset
 * stacks and a text scale; the web UI sets letter spacing, weights, line
 * height, and line length itself.
 *
 * Based on Apple's Human Interface Guidelines (Typography), Figma's
 * "Typography in design" guide, and WCAG 2.2 contrast criteria 1.4.3 and 1.4.6.
 */
export const TYPOGRAPHY_PROMPT = `Typography:
- Readability comes first: people read long answers and code in this theme for hours. Choose faces that
  are easy to read, then ones that carry the mood.
- Use as few faces as you can. heading and body together use at most two; code is the only other face.
  Too many faces blur the hierarchy and make the app feel inconsistent.
- body carries every message, so prefer "sans" or "serif", which are plain and built for long text. Use
  "mono" for body only for a terminal, typewriter, or retro computer look. "rounded" and "slab" are
  display voices: use them for headings rather than body.
- Pair heading and body by clear contrast or by match, never by two faces that are almost alike:
  a serif heading over sans body is a classic pairing; one face for both is calm and consistent;
  "rounded" suits soft, friendly themes and "slab" bold, attention-grabbing ones, over sans body.
- Match the faces to the mood: serif for formal, traditional, editorial, or literary themes; sans for
  simple, modern, or technical ones; mono for terminals and code-heavy looks.
- code stays "mono" unless the mood asks otherwise: "typewriter" for paper, vintage, or noir themes,
  "narrow" for dense, technical, or futuristic ones.
- textScale 1 is the 16 pixel default, a comfortable reading size; keep it unless there is a reason.
  Use 1.05 to 1.1 when text sits over a busy backdrop or the palette is soft; go below 1 only when the
  request asks for small or dense text.
- If text could be hard to read, raise its contrast first, then its size: aim for 7:1 between foreground
  and background where the palette allows, and never below the 4.5:1 minimum.
- When the request names faces or a size, follow it exactly; these rules guide only what you choose.`;
