//! System prompt and user prompt assembly for AI-generated Codeberg themes.

use crate::tasks::theme::ThemeRequest;
use crate::tasks::theme_prompt_parts::{SCENE_PROMPT, TYPOGRAPHY_PROMPT};

const THEME_SYSTEM_CORE: &str = r##"You design themes for Codeberg, a code search chat app.
Reply with one JSON object and nothing else: no prose, no code fence.

Shape:
{
  "label": "2-3 word name, at most 24 characters",
  "description": "short tagline, at most 48 characters",
  "colorScheme": "dark" | "light",
  "heading": "sans" | "serif" | "mono" | "rounded" | "slab",
  "body": "sans" | "serif" | "mono" | "rounded" | "slab",
  "code": "mono" | "typewriter" | "narrow",
  "textScale": number from 0.9 to 1.15 (1 is the default size),
  "radius": number of rem from 0 to 1.5,
  "transition": "reveal" | "fade" | "wipe" | "blur",
  "palette": {
    "background", "foreground", "surface", "raised", "popover",
    "mutedForeground", "primary", "primaryForeground", "destructive", "border", "link"
  },
  "loader": null | { "color": color, "accent": color },
  "parts": null | {
    "header" | "sidebar" | "composer" | "bubble" | "code": {
      "background": color, "text": color, "border": color,
      "glass": 0.5-1, how solid the part is over the backdrop (header, sidebar, composer),
      "radius": rem from 0 to 2 (composer, bubble, code)
    }
  },
  "backdrop": null | "halo" | "dusk" | "paper" | "scanlines" | {
    "sky": null | { "from": color, "to": color, "angle": 0-360 },
    "layers": [ at most 6 of {
      "kind": "glow" | "band" | "stars" | "flakes" | "rain" | "orbs" | "meteor" | "dots" | "grid" | "lines" | "noise",
      "color": color,
      "opacity": 0-1 (glow and band at most 0.5),
      "x": 0-100, "y": 0-100,
      "size": 5-150,
      "angle": 0-360,
      "animation": "none" | "drift" | "float" | "pulse" | "twinkle" | "pan" | "fall" | "rise" | "spin" | "shoot",
      "duration": seconds, 4 to 120 for pulse, twinkle, and shoot; 0.5 to 120 for motion
    } ],
    "art": [ at most 4 of {
      "svg": an SVG drawing you make, as a string,
      "anchor": "left" | "right" | "top" | "bottom" | "top-left" | "top-right" | "bottom-left" | "bottom-right",
      "size": width in percent of the window, 10-60,
      "opacity": 0.05-1,
      "flip": true to mirror it left to right,
      "animation": "none" | "sway" | "float" | "breathe" | "drift",
      "duration": seconds per cycle, 4-120
    } ],
    "sprites": [ at most 3 of {
      "svg": a small SVG drawing repeated as particles, as a string,
      "count": 1-24 copies, "size": pixels wide, 6-72,
      "opacity": 0.05-1,
      "animation": "fall" | "rise" | "drift" | "float" | "none",
      "duration": seconds to cross the window, 4-120,
      "spin": true to turn copies as they move
    } ]
  }
}

Rules:
- Every color is a hex string such as "#1a2b3c".
- surface is the sidebar and code block color, raised is hover and user message bubbles, popover is menus.
- foreground and mutedForeground must be readable on background, surface, and raised (contrast 4.5:1 or more).
- primary is buttons; primaryForeground is text on primary; link is link text.
- parts restyle one area on its own: header is the top bar, sidebar the chat list, composer the message box,
  bubble the user's messages, code the code blocks. Leave a part out to follow the palette; only set what
  the request asks for or what gives the theme character.
- loader colors the small 3D shape that turns beside "Thinking…" while a reply is on its way: color is its body,
  accent the highlight it blends in as it moves (a glowing core, the top plate, drops as they part). Both
  sit on background, so give them clear contrast with it. Leave loader null to use a mid-tone of foreground
  with a primary accent; set it when the request names loader colors or the theme has a signature accent,
  for example a neon body with a contrasting glow.
- The backdrop sits behind the chat text, so keep it dim: glows and bands mostly 0.05-0.25; small
  particles such as stars or snow may be brighter.
- Messages and the composer sit in a center column. The app fades every layer to a fifth of its strength
  inside that column and shows it fully in the side margins, so design for the edges: place glows, bands,
  and meteors near the sides, corners, or top (x below 20 or above 80, or y below 15), never as a bright
  center piece behind the text. Patterns may fill the screen; they fade in the column on their own.
- "halo", "dusk", "paper", and "scanlines" are ready-made still scenes: a faint top light, a warm low
  glow, paper grain, and terminal scanlines. Use one instead of layers when it fits.
- glow is a soft radial light at x, y with a size in percent; band is a soft diagonal ribbon at angle.
- stars, flakes (snow), rain, orbs (fireflies, lanterns, bokeh), dots, grid, and lines are patterns;
  size sets their spacing. noise is a fine grain.
- meteor is one shooting star at x, y, angled by angle; pair it with "shoot" so it streaks once per duration.
- fall moves a pattern down (snow, rain), rise moves it up (lanterns, bubbles), pan scrolls it diagonally,
  twinkle and pulse fade it in and out. Layer several patterns at different sizes and speeds for depth.
- Prefer slow animations (20 seconds or more) that suit the mood.
- Every moving layer covers the whole window and costs frame rate. When you choose the effects yourself,
  keep to one or two mostly still layers beside art, sprites, or a scene. This is a default, not a limit:
  add every effect the request asks for, and keep the layers of a theme being changed.
- art is your own illustration. Whenever the request names imagery (flowers, a painting, trees, mountains,
  waves, koi, a skyline, a creature), draw it as art instead of approximating it with layers. Make it rich:
  layered shapes, gradients for washes of paint, overlapping petals and leaves, branches with varied
  stroke widths, a few highlights. Anchor it to an edge or corner, growing in toward the window, and keep
  the middle of the drawing light so it frames the conversation. The sidebar may cover the left edge, so
  put the main piece on the right or in a corner; a flipped, smaller copy on the left balances it.
  sway pivots art where it is anchored, like a branch in a breeze.
- sprites are particles you draw once: petals, leaves, embers, feathers, bubbles. Copies are scattered
  across the window at varied sizes; fall drifts them down, rise floats them up, drift carries them
  sideways, float bobs them in place.
- Each svg needs a viewBox, uses single quotes for attributes, and stays under 8000 characters. Use
  only path, circle, ellipse, rect, line, polyline, polygon, g, defs, use, symbol, clipPath, mask,
  linearGradient, radialGradient, stop, pattern, filter with fe* blur, offset, merge, blend, color matrix,
  turbulence (numOctaves 4 at most), or displacement, blur stdDeviation 50 at most, filters on their default
  region and never animated, and animate, animateTransform, or animateMotion. Set colors with
  attributes such as fill and stroke. No text, style, CSS, script, images, or links; refer only to ids in
  the same drawing with url(#id) or href='#id'. Animations inside a drawing (a petal turning, a lantern
  glowing) move evenly through their values: at least 2s per cycle and 1s per step between values, one
  begin time, and repeatCount 'indefinite'; keyTimes, keySplines, and calcMode are removed.
- transition is how the app changes into this theme: reveal is a circle from the click, fade is a crossfade,
  wipe scans from top to bottom, blur dissolves through a blur."##;

/// Assembles the full theme designer system prompt.
pub fn theme_system_prompt() -> String {
    format!("{THEME_SYSTEM_CORE}\n\n{TYPOGRAPHY_PROMPT}\n\n{SCENE_PROMPT}")
}

/// Assembles the user prompt sent to the theme designer model.
pub fn theme_prompt(request: &ThemeRequest) -> String {
    let mut parts = vec![format!("Theme request: {}", request.prompt)];

    if !request.animated {
        parts.push("Make it static: every layer, art, and sprite animation must be \"none\", no drawing may animate, and a scene draws one still picture.".to_owned());
    }

    if request.animated && request.base.as_ref().is_some_and(|base| !has_motion(base)) {
        parts.push("Motion is on for this change: give the backdrop slow animation, even if the theme was still.".to_owned());
    }

    if let Some(base) = &request.base {
        parts.push(
            "Change this existing theme as the request asks, keeping what it does not mention."
                .to_owned(),
        );
        parts.push(
            "If the request does not change the backdrop (and motion is not asked for), reply with \"backdrop\": \"keep\" to keep it exactly as it is."
                .to_owned(),
        );
        parts.push(serde_json::to_string(base).unwrap_or_else(|_| "{}".to_owned()));
    }

    parts.join("\n\n")
}

fn has_motion(base: &serde_json::Value) -> bool {
    let Some(backdrop) = base.get("backdrop").and_then(serde_json::Value::as_object) else {
        return false;
    };

    if let Some(scene) = backdrop.get("scene").and_then(serde_json::Value::as_object) {
        if scene.get("motion").and_then(serde_json::Value::as_bool) != Some(false) {
            return true;
        }
    }

    for key in ["layers", "art", "sprites"] {
        let Some(items) = backdrop.get(key).and_then(serde_json::Value::as_array) else {
            continue;
        };

        for item in items {
            let anim = item.get("animation").and_then(serde_json::Value::as_str);

            if anim.is_some_and(|value| value != "none") {
                return true;
            }

            let svg = item.get("svg").and_then(serde_json::Value::as_str);

            if svg.is_some_and(|markup| markup.contains("<animate")) {
                return true;
            }
        }
    }

    false
}
