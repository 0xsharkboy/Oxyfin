//! Images of TMDB, through Seerr or not.

use std::sync::Arc;

use oxyfin_core::{CoreError, ImageCache};
use oxyfin_seerr::{SeerrClient, SeerrServer};
use slint::ComponentHandle;
use tokio::task::AbortHandle;

use crate::app::App;
use crate::images::load_external;

/// A size TMDB offers: its width and its name.
type Size = (u32, &'static str);

/// Sizes of posters.
pub(super) const POSTER_SIZES: [Size; 5] = [
    (185, "w185"),
    (342, "w342"),
    (500, "w500"),
    (780, "w780"),
    (u32::MAX, "original"),
];

/// Sizes of backdrops.
pub(super) const BACKDROP_SIZES: [Size; 3] =
    [(780, "w780"), (1280, "w1280"), (u32::MAX, "original")];

/// Sizes of the photos of people.
pub(super) const PERSON_SIZES: [Size; 3] = [(185, "w185"), (421, "h632"), (u32::MAX, "original")];

/// The smallest of `sizes` that is not enlarged to show `width` pixels.
fn size_for(width: f32, sizes: &[Size]) -> &'static str {
    sizes
        .iter()
        .find(|(size, _)| *size as f32 >= width)
        .or(sizes.last())
        .map_or("original", |(_, name)| name)
}

/// Where the images come from.
pub(super) struct Source {
    client: SeerrClient,
    server: SeerrServer,
    images: Arc<ImageCache>,
    scale: f32,
}

impl Source {
    /// The one of the current connection.
    pub(super) fn of(app: &App) -> Option<Self> {
        let (_, _, images) = app.services()?;
        let link = app.seerr.link()?;
        Some(Self {
            client: link.client,
            server: link.server?,
            images,
            scale: app.window()?.window().scale_factor(),
        })
    }

    /// Loads the image `path` to show it `width` logical pixels wide, then calls `apply` with it.
    pub(super) fn load(
        &self,
        app: &App,
        path: &str,
        width: f32,
        sizes: &[Size],
        apply: impl FnOnce(slint::Image) + 'static,
    ) -> AbortHandle {
        let size = size_for(width * self.scale, sizes);
        let key = format!("tmdb/{size}{path}");
        let (client, server, path) = (self.client.clone(), self.server.clone(), path.to_owned());
        let fetch = async move {
            let image = client.image(&server, &path, size).await;
            image.map_err(|error| CoreError::Decode(error.to_string()))
        };
        load_external(app, &self.images, key, fetch, apply)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_image_is_never_enlarged_nor_far_too_large() {
        assert_eq!(size_for(160.0, &POSTER_SIZES), "w185");
        assert_eq!(size_for(200.0, &POSTER_SIZES), "w342");
        assert_eq!(size_for(342.0, &POSTER_SIZES), "w342");
        assert_eq!(size_for(900.0, &POSTER_SIZES), "original");
    }
}
