//! Shared text metrics for shape sizing, label wrapping, and overflow detection.

pub const CHAR_WIDTH: f64 = 0.6;
pub const LINE_HEIGHT: f64 = 1.25;

const PADDING_X: f64 = 24.0;
const PADDING_Y: f64 = 16.0;
const MIN_WIDTH: f64 = 160.0;
const MIN_HEIGHT: f64 = 72.0;

/// Wrapped text lines and bounding box dimensions.
#[derive(Debug, Clone, PartialEq)]
pub struct TextBox {
    pub lines: Vec<String>,
    pub width: f64,
    pub height: f64,
}

fn shape_scale(element_type: &str) -> f64 {
    match element_type {
        "ellipse" => 1.42,
        "diamond" => 1.9,
        _ => 1.0,
    }
}

/// Word-wrap `text` into lines of at most `max_chars` Unicode characters.
pub fn wrap_lines(text: &str, max_chars: f64) -> Vec<String> {
    let limit = (max_chars.floor() as usize).max(1);
    let mut lines = Vec::new();

    for paragraph in text.split('\n') {
        let mut line = String::new();

        for word in paragraph.split_whitespace() {
            let chars: Vec<char> = word.chars().collect();

            for chunk in chars.chunks(limit) {
                let piece: String = chunk.iter().collect();

                if !line.is_empty() && line.chars().count() + piece.chars().count() + 1 > limit {
                    lines.push(std::mem::take(&mut line));
                }

                if !line.is_empty() {
                    line.push(' ');
                }

                line.push_str(&piece);
            }
        }

        lines.push(line);
    }

    lines
}

/// Measure a wrapped text box at `font_size` using Excalidraw-compatible estimates.
pub fn text_box(text: &str, font_size: f64, max_chars: f64) -> TextBox {
    let lines = wrap_lines(text, max_chars);
    let longest = lines
        .iter()
        .map(|line| line.chars().count())
        .max()
        .unwrap_or(1)
        .max(1);

    TextBox {
        width: (longest as f64 * font_size * CHAR_WIDTH).ceil(),
        height: (lines.len() as f64 * font_size * LINE_HEIGHT).ceil(),
        lines,
    }
}

/// Compute a shape size that comfortably encloses its wrapped label.
pub fn shape_size(element_type: &str, text: &str, font_size: f64) -> (f64, f64) {
    let box_metrics = text_box(text, font_size, 28.0);
    let scale = shape_scale(element_type);

    let width = ((box_metrics.width + PADDING_X * 2.0) * scale)
        .ceil()
        .max(MIN_WIDTH);
    let height = ((box_metrics.height + PADDING_Y * 2.0) * scale)
        .ceil()
        .max(MIN_HEIGHT);

    (width, height)
}

/// Compute horizontal width available to a bound label inside `element_type`.
pub fn inner_width(element_type: &str, container_width: f64) -> f64 {
    let scale = shape_scale(element_type);
    (container_width / scale - PADDING_X).max(20.0)
}

/// Return true when `text` at `font_size` fits within the container shape.
pub fn label_fits(element_type: &str, width: f64, height: f64, text: &str, font_size: f64) -> bool {
    let available = inner_width(element_type, width);
    let lines = wrap_lines(text, available / (font_size * CHAR_WIDTH));
    let scale = shape_scale(element_type);
    let needed = lines.len() as f64 * font_size * LINE_HEIGHT * scale + 8.0;

    needed <= height
}
