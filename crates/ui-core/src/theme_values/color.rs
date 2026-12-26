//! Reading CSS colours and measuring WCAG contrast. Only the forms the looks use.

/// A colour with its opacity, each part from 0 to 1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Color {
    pub red: f64,
    pub green: f64,
    pub blue: f64,
    pub alpha: f64,
}

impl Color {
    /// Reads `#rgb`, `#rrggbb`, `rgb()`, `rgba()` and `transparent`.
    #[must_use]
    pub fn parse(text: &str) -> Option<Color> {
        let text = text.trim();
        if text == "transparent" {
            return Some(Color {
                red: 0.0,
                green: 0.0,
                blue: 0.0,
                alpha: 0.0,
            });
        }
        if let Some(hex) = text.strip_prefix('#') {
            return Self::from_hex(hex);
        }
        let inner = text
            .strip_prefix("rgba(")
            .or_else(|| text.strip_prefix("rgb("))?
            .strip_suffix(')')?;
        let parts: Vec<f64> = inner
            .split(',')
            .map(|p| p.trim().parse().ok())
            .collect::<Option<_>>()?;
        let in_range = parts.iter().take(3).all(|p| (0.0..=255.0).contains(p));
        let alpha = match parts.len() {
            3 => 1.0,
            4 => parts[3],
            _ => return None,
        };
        (in_range && (0.0..=1.0).contains(&alpha)).then(|| Color {
            red: parts[0] / 255.0,
            green: parts[1] / 255.0,
            blue: parts[2] / 255.0,
            alpha,
        })
    }

    fn from_hex(hex: &str) -> Option<Color> {
        if !hex.chars().all(|c| c.is_ascii_hexdigit()) {
            return None;
        }
        let full: String = match hex.len() {
            3 => hex.chars().flat_map(|c| [c, c]).collect(),
            6 => hex.to_string(),
            _ => return None,
        };
        let part = |at: usize| {
            u8::from_str_radix(&full[at..at + 2], 16)
                .ok()
                .map(|n| f64::from(n) / 255.0)
        };
        Some(Color {
            red: part(0)?,
            green: part(2)?,
            blue: part(4)?,
            alpha: 1.0,
        })
    }

    /// This colour laid over an opaque one.
    #[must_use]
    pub fn over(self, below: Color) -> Color {
        let mix = |top: f64, under: f64| top * self.alpha + under * (1.0 - self.alpha);
        Color {
            red: mix(self.red, below.red),
            green: mix(self.green, below.green),
            blue: mix(self.blue, below.blue),
            alpha: 1.0,
        }
    }

    /// The hue in degrees, or `None` for a grey, which has none.
    #[must_use]
    pub fn hue(self) -> Option<f64> {
        let max = self.red.max(self.green).max(self.blue);
        let min = self.red.min(self.green).min(self.blue);
        let spread = max - min;
        if spread < 0.12 {
            return None;
        }
        let sixth = if max == self.red {
            ((self.green - self.blue) / spread).rem_euclid(6.0)
        } else if max == self.green {
            (self.blue - self.red) / spread + 2.0
        } else {
            (self.red - self.green) / spread + 4.0
        };
        Some(sixth * 60.0)
    }

    /// The relative luminance of WCAG 2.2.
    fn luminance(self) -> f64 {
        let part = |c: f64| {
            if c <= 0.04045 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * part(self.red) + 0.7152 * part(self.green) + 0.0722 * part(self.blue)
    }
}

/// The WCAG contrast of a text colour on an opaque background, from 1 to 21.
#[must_use]
pub fn contrast(text: Color, background: Color) -> f64 {
    let text = text.over(background).luminance();
    let background = background.luminance();
    (text.max(background) + 0.05) / (text.min(background) + 0.05)
}

/// Every colour a background has: one for a plain colour, each stop for a gradient.
#[must_use]
pub fn paint_stops(paint: &str) -> Vec<Color> {
    let mut stops = Vec::new();
    let mut rest = paint;
    while let Some(at) = rest.find(['#', 'r', 't']) {
        rest = &rest[at..];
        let end = if rest.starts_with("rgb") {
            rest.find(')').map_or(rest.len(), |i| i + 1)
        } else if let Some(digits) = rest.strip_prefix('#') {
            digits
                .find(|c: char| !c.is_ascii_hexdigit())
                .map_or(rest.len(), |i| i + 1)
        } else if rest.starts_with("transparent") {
            "transparent".len()
        } else {
            1
        };
        stops.extend(Color::parse(&rest[..end]));
        rest = &rest[end..];
    }
    stops
}

/// The layers of a background, the top one first, as CSS writes them.
fn layers_of(paint: &str) -> Vec<&str> {
    let mut depth = 0;
    let mut layers = Vec::new();
    let mut from = 0;
    for (at, c) in paint.char_indices() {
        match c {
            '(' => depth += 1,
            ')' => depth -= 1,
            ',' if depth == 0 => {
                layers.push(paint[from..at].trim());
                from = at + 1;
            }
            _ => {}
        }
    }
    layers.push(paint[from..].trim());
    layers
}

/// Every colour that can end up behind a text when `grounds` lie on each other, the lowest first.
/// A gradient counts with each of its stops, so the worst place is always among them. A layer with
/// `no-repeat` is a line drawn at the edge, where no text stands, and does not count.
#[must_use]
pub fn flatten(grounds: &[&str]) -> Vec<Color> {
    let mut below: Vec<Color> = Vec::new();
    for ground in grounds {
        let layers = layers_of(ground).into_iter().rev();
        for layer in layers.filter(|l| !l.ends_with("no-repeat")) {
            let stops = paint_stops(layer);
            below = if below.is_empty() {
                stops
            } else {
                below
                    .iter()
                    .flat_map(|b| stops.iter().map(|s| s.over(*b)))
                    .collect()
            };
        }
    }
    below
}
