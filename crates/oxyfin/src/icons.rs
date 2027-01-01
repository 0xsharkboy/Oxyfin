//! Icons in the colors the interface asks for.

use slint::{Color, Image};

/// Color every base shape is drawn in.
const FILE_COLOR: &str = "#E8EBF1";

macro_rules! shapes {
    ($($name:literal),* $(,)?) => {
        &[$(($name, include_str!(concat!("../ui/icons/", $name, ".svg")))),*]
    };
}

/// Every shape of `ui/icons`, in its base color.
static SHAPES: &[(&str, &str)] = shapes![
    "activity",
    "arrow-left",
    "check",
    "chevron-down",
    "chevron-left",
    "chevron-right",
    "eye",
    "filter",
    "forward-10",
    "fullscreen",
    "heart",
    "heart-filled",
    "info",
    "layers",
    "list",
    "minus",
    "monitor",
    "pause",
    "play",
    "plus",
    "rewind-10",
    "rotate-ccw",
    "search",
    "server",
    "settings",
    "skip-next",
    "skip-prev",
    "star",
    "subtitles",
    "user",
    "volume",
    "volume-muted",
    "wifi",
    "x",
];

/// Returns the icon `name` of `ui/icons` drawn in `color`; an empty image if there is none.
pub fn tinted(name: &str, color: Color) -> Image {
    let Some(svg) = svg(name, color) else {
        log::error!("no icon named {name}");
        return Image::default();
    };
    Image::load_from_svg_data(svg.as_bytes()).unwrap_or_else(|err| {
        log::error!("cannot load the icon {name}: {err}");
        Image::default()
    })
}

fn svg(name: &str, color: Color) -> Option<String> {
    let (_, shape) = SHAPES.iter().find(|(shape, _)| *shape == name)?;
    let color = format!(
        "#{:02X}{:02X}{:02X}",
        color.red(),
        color.green(),
        color.blue()
    );
    Some(shape.replace(FILE_COLOR, &color))
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    /// Suffixes naming a color, as in `tests/icon_colors.rs`.
    const SUFFIXES: [&str; 5] = ["-on-accent", "-accent", "-secondary", "-muted", "-watched"];

    #[test]
    fn a_shape_takes_the_color_asked() {
        let svg = svg("star", Color::from_rgb_u8(0x05, 0x74, 0xad)).unwrap();
        assert!(svg.contains("#0574AD"));
        assert!(!svg.contains("#E8EBF1"));
    }

    #[test]
    fn an_unknown_shape_is_an_empty_image() {
        let size = tinted("nope", Color::from_rgb_u8(0, 0, 0)).size();
        assert_eq!((size.width, size.height), (0, 0));
    }

    #[test]
    fn every_base_icon_is_known() {
        let folder =
            PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").unwrap()).join("ui/icons");
        let mut known = 0;
        for entry in std::fs::read_dir(&folder).unwrap() {
            let path = entry.unwrap().path();
            let name = path.file_stem().unwrap().to_str().unwrap();
            let variant = name != "volume-muted"
                && SUFFIXES.iter().any(|suffix| {
                    name.strip_suffix(suffix)
                        .is_some_and(|base| folder.join(format!("{base}.svg")).exists())
                });
            if name == "logo" || variant {
                continue;
            }
            let size = tinted(name, Color::from_rgb_u8(0x05, 0x74, 0xad)).size();
            assert_eq!((size.width, size.height), (24, 24), "{name}");
            known += 1;
        }
        assert_eq!(known, SHAPES.len());
    }
}
