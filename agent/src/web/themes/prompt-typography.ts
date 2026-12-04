/*
 * How to choose a theme's faces and text size. The model only picks preset
 * stacks; the web UI sets letter spacing, weights, and line height per face.
 */
export const TYPOGRAPHY_PROMPT = `Typography:
- Comfort comes first: people read long answers and code in this theme for hours. Pick faces for
  reading, then for character.
- body carries every message, so keep it "sans" or "serif". Use "mono" for body only when the request asks
  for a terminal, typewriter, or retro computer look, and never use "rounded" or "slab" for body: their
  shapes tire the eye over long text.
- heading is where personality goes. Pair it with body by clear contrast or by match, never a near miss:
  a serif heading over sans body is the classic elegant pairing; the same face for both is calm and
  modern; "slab" and "rounded" headings suit bold, playful, or friendly moods over sans body.
- Use at most two faces for heading and body together, plus the code face. More looks cluttered.
- Match the faces to the mood, as a calligrapher matches the hand to the occasion: serif for classic,
  literary, painted, or nocturnal themes; sans for clean, technical, or minimal ones; mono for terminals.
- code stays "mono" unless the mood asks otherwise: "typewriter" for paper, vintage, or noir themes,
  "narrow" for dense, technical, or futuristic ones.
- textScale is usually 1. Use 1.05 to 1.1 for serif body, thin pastel colors on light backgrounds, or busy
  backdrops; go below 1 only when the request asks for small or dense text.
- Type needs quiet around it: when body is serif or the backdrop is busy, keep backdrop layers behind the
  text dimmer, and keep foreground contrast at least 7:1 on background where the palette allows.
- When the request names faces or a size, follow it exactly; these rules guide only what you choose.`;
