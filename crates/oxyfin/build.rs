//! Compiles the Slint user interface.

use std::collections::HashMap;
use std::path::PathBuf;

use slint_build::{CompilerConfiguration, EmbedResourcesKind};

fn main() -> Result<(), slint_build::CompileError> {
    // Slint has no conditional compilation: a build without an integration gets its stub.
    let seerr = match std::env::var_os("CARGO_FEATURE_SEERR") {
        Some(_) => "seerr",
        None => "seerr_off",
    };
    let seerr = PathBuf::from("ui/integrations")
        .join(seerr)
        .join("lib.slint");
    // Fonts and icons ship inside the binary, whatever SLINT_EMBED_RESOURCES says.
    let config = CompilerConfiguration::new()
        .embed_resources(EmbedResourcesKind::EmbedFiles)
        .with_library_paths(HashMap::from([("seerr".to_owned(), seerr)]))
        .with_bundled_translations("po");
    slint_build::compile_with_config("ui/app.slint", config)
}
