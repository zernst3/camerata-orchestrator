//! The fonts the UI draws with, bundled in the app (#1105, story 1b).
//!
//! The UI names two families: **Inter** for text and **JetBrains Mono** for every monospace rule.
//! Both are the files the PDF report already ships (`crates/server/templates/fonts/`, SIL Open
//! Font License 1.1), included here unmodified, so the same bytes draw the page on every machine:
//! the pinned test container, the owner's Mac and a client's Mac. Nothing is loaded from the
//! network, and no rule falls back to a system monospace face (`ui-monospace`, `SFMono-Regular`,
//! `Menlo` and the like draw differently on every machine, which is what the pinned test
//! container exists to remove). Courier Prime was never bundled, so it never drew; it is gone.
//!
//! Each surface hands the same bytes to its page in the way it can:
//!
//! - the desktop window puts [`font_face_css_inline`] in its head (a `data:` URL per file, so the
//!   page needs no request at all);
//! - the liveview build serves the files under [`LIVEVIEW_PREFIX`] and puts
//!   [`font_face_css`]`(LIVEVIEW_PREFIX)` in its page;
//! - the review gallery writes the files once beside its pages ([`write_font_files`]) and each
//!   page links them relative to itself.
//!
//! The OFL requires each license file to travel with the font: [`LICENSES`] embeds both, the
//! liveview build serves them beside the fonts, and the gallery writes them with the fonts.
//! `docs/THIRD_PARTY_NOTICES.md` lists both families.
//!
//! Only weights 400 and 600 of Inter and weight 400 of JetBrains Mono are bundled, as in the
//! report. A bolder request draws the nearest bundled face (Inter 600) or, for JetBrains Mono, the
//! regular face with the browser's own synthetic bold. That is deterministic on one browser build.

use std::path::Path;

/// The text family.
pub const SANS_FAMILY: &str = "Inter";
/// The monospace family.
pub const MONO_FAMILY: &str = "JetBrains Mono";

/// The `font-family` value of every monospace rule in the UI's CSS. The last entry is the generic
/// family a browser uses only if the bundled face cannot load; no named system font is listed.
pub const MONO_STACK: &str = "\"JetBrains Mono\", monospace";

/// Where the liveview build serves the files from.
pub const LIVEVIEW_PREFIX: &str = "/__fonts/";

/// One bundled font file and the `@font-face` that names it.
pub struct FontFile {
    /// The file's name, as the pages and the route refer to it.
    pub file: &'static str,
    pub family: &'static str,
    pub weight: u16,
    pub italic: bool,
    pub bytes: &'static [u8],
}

/// The bundled faces: the same files the PDF report embeds (`report_export::TEMPLATE_ASSETS`).
pub const FONTS: [FontFile; 5] = [
    FontFile {
        file: "Inter-Regular.ttf",
        family: SANS_FAMILY,
        weight: 400,
        italic: false,
        bytes: include_bytes!("../../server/templates/fonts/Inter-Regular.ttf"),
    },
    FontFile {
        file: "Inter-Italic.ttf",
        family: SANS_FAMILY,
        weight: 400,
        italic: true,
        bytes: include_bytes!("../../server/templates/fonts/Inter-Italic.ttf"),
    },
    FontFile {
        file: "Inter-SemiBold.ttf",
        family: SANS_FAMILY,
        weight: 600,
        italic: false,
        bytes: include_bytes!("../../server/templates/fonts/Inter-SemiBold.ttf"),
    },
    FontFile {
        file: "Inter-SemiBoldItalic.ttf",
        family: SANS_FAMILY,
        weight: 600,
        italic: true,
        bytes: include_bytes!("../../server/templates/fonts/Inter-SemiBoldItalic.ttf"),
    },
    FontFile {
        file: "JetBrainsMono-Regular.ttf",
        family: MONO_FAMILY,
        weight: 400,
        italic: false,
        bytes: include_bytes!("../../server/templates/fonts/JetBrainsMono-Regular.ttf"),
    },
];

/// The license files, shipped with the fonts they cover (SIL OFL 1.1).
pub const LICENSES: [(&str, &str); 2] = [
    (
        "Inter-OFL.txt",
        include_str!("../../server/templates/fonts/Inter-OFL.txt"),
    ),
    (
        "JetBrainsMono-OFL.txt",
        include_str!("../../server/templates/fonts/JetBrainsMono-OFL.txt"),
    ),
];

/// A bundled file by name: its content type and bytes. Only the fonts and their licenses; any other
/// name is `None`, so a route built on this serves nothing else.
pub fn asset(file: &str) -> Option<(&'static str, &'static [u8])> {
    if let Some(font) = FONTS.iter().find(|f| f.file == file) {
        return Some(("font/ttf", font.bytes));
    }
    LICENSES
        .iter()
        .find(|(name, _)| *name == file)
        .map(|(_, text)| ("text/plain; charset=utf-8", text.as_bytes()))
}

/// `@font-face` rules for every bundled face, each `src` being `url("<prefix><file>")`.
pub fn font_face_css(prefix: &str) -> String {
    face_rules(|f| format!("url(\"{prefix}{}\") format(\"truetype\")", f.file))
}

/// `@font-face` rules with the files inside the CSS as `data:` URLs, for a page that has no server
/// to ask (the desktop window). About 3 MB of text, parsed once per page load.
pub fn font_face_css_inline() -> String {
    face_rules(|f| {
        format!(
            "url(\"data:font/ttf;base64,{}\") format(\"truetype\")",
            base64(f.bytes)
        )
    })
}

fn face_rules(src: impl Fn(&FontFile) -> String) -> String {
    let mut css = String::new();
    for f in &FONTS {
        css.push_str(&format!(
            "@font-face {{ font-family: \"{}\"; font-weight: {}; font-style: {}; \
             font-display: block; src: {}; }}\n",
            f.family,
            f.weight,
            if f.italic { "italic" } else { "normal" },
            src(f)
        ));
    }
    css
}

/// Write every font and license file into `dir` (created when missing), for pages that link them
/// by a path relative to themselves.
pub fn write_font_files(dir: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    for f in &FONTS {
        std::fs::write(dir.join(f.file), f.bytes)?;
    }
    for (name, text) in &LICENSES {
        std::fs::write(dir.join(name), text)?;
    }
    Ok(())
}

/// Standard base64 with padding (RFC 4648), so the crate takes no dependency for one use.
fn base64(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let n = (u32::from(chunk[0]) << 16)
            | (u32::from(*chunk.get(1).unwrap_or(&0)) << 8)
            | u32::from(*chunk.get(2).unwrap_or(&0));
        out.push(TABLE[(n >> 18) as usize & 63] as char);
        out.push(TABLE[(n >> 12) as usize & 63] as char);
        out.push(if chunk.len() > 1 {
            TABLE[(n >> 6) as usize & 63] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            TABLE[n as usize & 63] as char
        } else {
            '='
        });
    }
    out
}

#[cfg(test)]
mod tests;
