//! Compiles the Slint user interface.

use std::collections::HashMap;
use std::path::PathBuf;

use slint_build::{CompilerConfiguration, EmbedResourcesKind};

fn main() -> Result<(), slint_build::CompileError> {
    // Slint has no conditional compilation: a build without an integration gets its stub.
    let library = |name: &str, built_in: bool| {
        let folder = if built_in {
            name.to_owned()
        } else {
            format!("{name}_off")
        };
        let path = PathBuf::from("ui/integrations")
            .join(folder)
            .join("lib.slint");
        (name.to_owned(), path)
    };
    let libraries = HashMap::from([
        library("discord", cfg!(feature = "discord")),
        library("seerr", cfg!(feature = "seerr")),
    ]);
    // Fonts and icons ship inside the binary, whatever SLINT_EMBED_RESOURCES says.
    let config = CompilerConfiguration::new()
        .embed_resources(EmbedResourcesKind::EmbedFiles)
        .with_library_paths(libraries)
        .with_bundled_translations("po");
    slint_build::compile_with_config("ui/app.slint", config)
}
