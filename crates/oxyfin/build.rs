//! Compiles the Slint user interface and embeds the icon of the Windows executable.

use std::collections::HashMap;
use std::error::Error;
use std::path::PathBuf;

use slint_build::{CompilerConfiguration, EmbedResourcesKind};

fn main() -> Result<(), Box<dyn Error>> {
    #[cfg(windows)]
    embed_windows_icon()?;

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
    slint_build::compile_with_config("ui/app.slint", config)?;
    Ok(())
}

#[cfg(windows)]
fn embed_windows_icon() -> std::io::Result<()> {
    const ICON: &str = "../../packaging/windows/oxyfin.ico";
    println!("cargo:rerun-if-changed={ICON}");
    // `cfg(windows)` is the host here, not the target.
    if std::env::var_os("CARGO_CFG_WINDOWS").is_none() {
        return Ok(());
    }
    winresource::WindowsResource::new()
        .set_icon(ICON)
        .set("ProductName", "Oxyfin")
        .set("FileDescription", "Oxyfin")
        .compile()
}
