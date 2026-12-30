//! Image loading: bytes from the cache decoded off the Slint thread, then shown as a `slint::Image`.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet, VecDeque};
use std::rc::Rc;
use std::sync::Arc;

use crate::app::App;
use crate::state::{GenerationId, Msg};
use image::{ColorType, DynamicImage, ImageDecoder};
use oxyfin_core::{CoreError, ImageCache, ImagePriority, ImageRef, ImageSize, TrickplaySheet};
use slint::{Rgb8Pixel, Rgba8Pixel, SharedPixelBuffer};
use std::io::Cursor;
use tokio::sync::Semaphore;
use tokio::task::AbortHandle;

/// Decoded pixels, without an alpha channel when the image has none.
pub enum Pixels {
    /// An opaque image.
    Rgb(SharedPixelBuffer<Rgb8Pixel>),
    /// An image with transparency.
    Rgba(SharedPixelBuffer<Rgba8Pixel>),
}

impl Pixels {
    /// Width and height, in pixels.
    pub fn size(&self) -> (u32, u32) {
        match self {
            Self::Rgb(pixels) => (pixels.width(), pixels.height()),
            Self::Rgba(pixels) => (pixels.width(), pixels.height()),
        }
    }

    /// The pixels as an image Slint can show.
    pub fn into_image(self) -> slint::Image {
        match self {
            Self::Rgb(pixels) => slint::Image::from_rgb8(pixels),
            Self::Rgba(pixels) => slint::Image::from_rgba8(pixels),
        }
    }
}

/// Decodes JPEG, PNG or WebP bytes; `None` for anything else.
///
/// 8-bit RGB and RGBA images are decoded straight into the buffer Slint keeps.
pub fn decode(bytes: &[u8]) -> Option<Pixels> {
    let decoder = image::ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .ok()?
        .into_decoder()
        .ok()?;
    let (width, height) = decoder.dimensions();
    match decoder.color_type() {
        ColorType::Rgb8 => {
            let mut pixels = SharedPixelBuffer::<Rgb8Pixel>::new(width, height);
            decoder.read_image(pixels.make_mut_bytes()).ok()?;
            Some(Pixels::Rgb(pixels))
        }
        ColorType::Rgba8 => {
            let mut pixels = SharedPixelBuffer::<Rgba8Pixel>::new(width, height);
            decoder.read_image(pixels.make_mut_bytes()).ok()?;
            Some(Pixels::Rgba(pixels))
        }
        _ => {
            let image = DynamicImage::from_decoder(decoder).ok()?;
            Some(if image.color().has_alpha() {
                let image = image.into_rgba8();
                Pixels::Rgba(SharedPixelBuffer::clone_from_slice(
                    image.as_raw(),
                    width,
                    height,
                ))
            } else {
                let image = image.into_rgb8();
                Pixels::Rgb(SharedPixelBuffer::clone_from_slice(
                    image.as_raw(),
                    width,
                    height,
                ))
            })
        }
    }
}

/// Decodes at most this many images at once, to bound the memory of buffers being filled.
const DECODES: usize = 3;

static DECODING: Semaphore = Semaphore::const_new(DECODES);

/// Decodes `bytes` on the blocking pool once a decode slot is free.
async fn decode_off_thread(bytes: Arc<[u8]>) -> Option<Pixels> {
    let _permit = DECODING.acquire().await.ok()?;
    tokio::task::spawn_blocking(move || decode(&bytes))
        .await
        .ok()
        .flatten()
}

/// Fetches `image` at `size` and decodes it on the runtime, then calls `apply`
/// with the result on the Slint thread. A fetch rejected with 401 ends the
/// session of generation `id`; any other failure shows nothing. Aborting the
/// returned handle drops the load and frees its download slot.
pub fn load_into(
    app: &App,
    id: GenerationId,
    images: &Arc<ImageCache>,
    image: ImageRef,
    size: ImageSize,
    apply: impl FnOnce(slint::Image) + 'static,
) -> AbortHandle {
    load(app, id, images, image, size, app.image_priority(), apply)
}

/// Like [`load_into`], for the main artwork of the page shown: it is downloaded before the other
/// images of the page.
pub fn load_artwork(
    app: &App,
    id: GenerationId,
    images: &Arc<ImageCache>,
    image: ImageRef,
    size: ImageSize,
    apply: impl FnOnce(slint::Image) + 'static,
) -> AbortHandle {
    let priority = app.image_priority().artwork();
    load(app, id, images, image, size, priority, apply)
}

fn load(
    app: &App,
    id: GenerationId,
    images: &Arc<ImageCache>,
    image: ImageRef,
    size: ImageSize,
    priority: ImagePriority,
    apply: impl FnOnce(slint::Image) + 'static,
) -> AbortHandle {
    let images = Arc::clone(images);
    app.spawn(
        async move {
            let bytes = match images.get(&image, size, priority).await {
                Ok(bytes) => bytes,
                Err(CoreError::SessionExpired) => return Loaded::Expired,
                Err(error) => {
                    log::debug!(
                        "cannot fetch image {:?} of {}: {error}",
                        image.image_type,
                        image.item_id
                    );
                    return Loaded::Failed;
                }
            };
            match decode_off_thread(bytes).await {
                Some(pixels) => Loaded::Pixels(pixels),
                _ => {
                    log::debug!(
                        "cannot decode image {:?} of {}",
                        image.image_type,
                        image.item_id
                    );
                    Loaded::Failed
                }
            }
        },
        move |app, loaded| match loaded {
            Loaded::Pixels(pixels) => apply(pixels.into_image()),
            Loaded::Expired => app.dispatch(Msg::Expired(id)),
            Loaded::Failed => {}
        },
    )
}

/// Fetches the image `key` of another source than the Jellyfin server with `fetch` unless it is
/// cached, decodes it, then calls `apply` with it on the Slint thread. A failure shows nothing and
/// never ends the Jellyfin session.
pub fn load_external(
    app: &App,
    images: &Arc<ImageCache>,
    key: String,
    fetch: impl Future<Output = oxyfin_core::Result<Vec<u8>>> + Send + 'static,
    apply: impl FnOnce(slint::Image) + 'static,
) -> AbortHandle {
    let images = Arc::clone(images);
    let priority = app.image_priority();
    app.spawn(
        async move {
            match images.external(&key, priority, fetch).await {
                Ok(bytes) => decode_off_thread(bytes).await,
                Err(error) => {
                    log::debug!("cannot fetch the image {key}: {error}");
                    None
                }
            }
        },
        move |_, pixels| {
            if let Some(pixels) = pixels {
                apply(pixels.into_image());
            }
        },
    )
}

/// The image loads of one page, aborted together when the page shows something else.
#[derive(Default)]
pub(crate) struct PageLoads(RefCell<Loads>);

#[derive(Default)]
struct Loads {
    /// Loads started by [`PageLoads::once`], by key.
    keyed: HashMap<String, AbortHandle>,
    /// Loads kept by [`PageLoads::track`].
    other: Vec<AbortHandle>,
    /// Length of `other` after its last pruning.
    pruned: usize,
}

impl PageLoads {
    /// Keeps `load` to abort it with the others.
    pub(crate) fn track(&self, load: AbortHandle) {
        let mut loads = self.0.borrow_mut();
        // Pruned once the list doubles, so that tracking stays cheap on a long page.
        if loads.other.len() >= 2 * loads.pruned.max(16) {
            loads.other.retain(|kept| !kept.is_finished());
            loads.pruned = loads.other.len();
        }
        loads.other.push(load);
    }

    /// Starts the load of `key` with `load` unless it is already running, and keeps it.
    pub(crate) fn once(&self, key: String, load: impl FnOnce() -> AbortHandle) {
        let running = self
            .0
            .borrow()
            .keyed
            .get(&key)
            .is_some_and(|kept| !kept.is_finished());
        if !running {
            let load = load();
            self.0.borrow_mut().keyed.insert(key, load);
        }
    }

    /// Aborts every load still running.
    pub(crate) fn abort(&self) {
        let mut loads = self.0.borrow_mut();
        for (_, load) in loads.keyed.drain() {
            load.abort();
        }
        for load in loads.other.drain(..) {
            load.abort();
        }
        loads.pruned = 0;
    }

    #[cfg(test)]
    fn is_empty(&self) -> bool {
        let loads = self.0.borrow();
        loads.keyed.is_empty() && loads.other.is_empty()
    }
}

/// The `width` by `height` pixels of `pixels` at `x`, `y`, as an image;
/// `None` when they fall outside it.
pub fn crop(
    pixels: &SharedPixelBuffer<Rgba8Pixel>,
    x: u32,
    y: u32,
    width: u32,
    height: u32,
) -> Option<slint::Image> {
    let stride = usize::try_from(pixels.width()).ok()?;
    let fits = x.checked_add(width)? <= pixels.width() && y.checked_add(height)? <= pixels.height();
    if !fits || width == 0 || height == 0 {
        return None;
    }
    let (x, y, width) = (
        usize::try_from(x).ok()?,
        usize::try_from(y).ok()?,
        usize::try_from(width).ok()?,
    );
    let source = pixels.as_slice();
    let mut tile = SharedPixelBuffer::<Rgba8Pixel>::new(u32::try_from(width).ok()?, height);
    for (row, target) in tile.make_mut_slice().chunks_exact_mut(width).enumerate() {
        let start = (y + row) * stride + x;
        target.copy_from_slice(source.get(start..start + width)?);
    }
    Some(slint::Image::from_rgba8(tile))
}

/// Fetches a trickplay sheet and decodes it on the runtime, then calls
/// `apply` with the result on the Slint thread, `None` on a failure. A fetch
/// rejected with 401 ends the session of generation `id` instead.
pub fn load_sheet(
    app: &App,
    id: GenerationId,
    images: &Arc<ImageCache>,
    sheet: TrickplaySheet,
    apply: impl FnOnce(&Rc<App>, Option<slint::Image>) + 'static,
) {
    let images = Arc::clone(images);
    app.spawn(
        async move {
            let bytes = match images.trickplay_sheet(&sheet).await {
                Ok(bytes) => bytes,
                Err(CoreError::SessionExpired) => return Loaded::Expired,
                Err(error) => {
                    log::debug!("cannot fetch trickplay sheet {sheet:?}: {error}");
                    return Loaded::Failed;
                }
            };
            match decode_off_thread(bytes).await {
                Some(pixels) => Loaded::Pixels(pixels),
                _ => {
                    log::debug!("cannot decode trickplay sheet {sheet:?}");
                    Loaded::Failed
                }
            }
        },
        move |app, loaded| match loaded {
            Loaded::Pixels(pixels) => apply(app, Some(pixels.into_image())),
            Loaded::Expired => {
                apply(app, None);
                app.dispatch(Msg::Expired(id));
            }
            Loaded::Failed => apply(app, None),
        },
    );
}

/// Decoded trickplay sheets of the seek bar preview: the last
/// [`DECODED_SHEETS`] shown, and the ones being loaded.
///
/// A decoded sheet of 10 by 10 thumbnails 320 pixels wide takes 23 MB, so
/// few are kept; the encoded ones stay in the [`ImageCache`].
#[derive(Default)]
pub struct SheetCache {
    decoded: VecDeque<(TrickplaySheet, slint::Image)>,
    loading: HashSet<TrickplaySheet>,
}

/// Number of decoded trickplay sheets kept.
pub const DECODED_SHEETS: usize = 4;

impl SheetCache {
    /// The decoded `sheet`, if kept; it becomes the most recent one.
    pub fn get(&mut self, sheet: &TrickplaySheet) -> Option<slint::Image> {
        let index = self.decoded.iter().position(|(kept, _)| kept == sheet)?;
        let entry = self.decoded.remove(index)?;
        let image = entry.1.clone();
        self.decoded.push_back(entry);
        Some(image)
    }

    /// Marks `sheet` as loading; false when it already is.
    pub fn start(&mut self, sheet: &TrickplaySheet) -> bool {
        self.loading.insert(sheet.clone())
    }

    /// Ends the load of `sheet`, keeping its image when it has one.
    pub fn finish(&mut self, sheet: &TrickplaySheet, image: Option<slint::Image>) {
        self.loading.remove(sheet);
        if let Some(image) = image {
            self.decoded.retain(|(kept, _)| kept != sheet);
            self.decoded.push_back((sheet.clone(), image));
            while self.decoded.len() > DECODED_SHEETS {
                self.decoded.pop_front();
            }
        }
    }

    /// Drops every decoded sheet, to free their memory after playback.
    pub fn clear(&mut self) {
        self.decoded.clear();
    }
}

enum Loaded {
    Pixels(Pixels),
    Expired,
    Failed,
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{ImageFormat, Rgba, RgbaImage};

    #[test]
    fn page_loads_abort_every_running_load() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .unwrap();
        let loads = PageLoads::default();
        let running: Vec<_> = (0..3)
            .map(|_| runtime.spawn(std::future::pending::<()>()))
            .collect();
        for task in &running {
            loads.track(task.abort_handle());
        }
        loads.abort();
        for task in running {
            let error = runtime.block_on(task).unwrap_err();
            assert!(error.is_cancelled());
        }
        assert!(loads.is_empty());
    }

    #[test]
    fn a_load_already_running_is_not_started_again() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        let loads = PageLoads::default();
        let started = std::cell::Cell::new(0);
        let start = |key: &str| {
            loads.once(key.to_owned(), || {
                started.set(started.get() + 1);
                runtime.spawn(std::future::pending::<()>()).abort_handle()
            });
        };
        start("a");
        start("a");
        start("b");
        assert_eq!(started.get(), 2);
        loads.abort();
        start("a");
        assert_eq!(started.get(), 3, "an aborted load starts again");
    }

    #[test]
    fn crop_copies_the_tile_and_rejects_one_outside() {
        let mut sheet = SharedPixelBuffer::<Rgba8Pixel>::new(4, 3);
        for (index, pixel) in sheet.make_mut_slice().iter_mut().enumerate() {
            *pixel = Rgba8Pixel::new(index as u8, 0, 0, 255);
        }
        let tile = crop(&sheet, 1, 1, 2, 2).unwrap().to_rgba8().unwrap();
        let reds: Vec<u8> = tile.as_slice().iter().map(|pixel| pixel.r).collect();
        assert_eq!(reds, [5, 6, 9, 10]);
        assert!(crop(&sheet, 3, 0, 2, 1).is_none());
        assert!(crop(&sheet, 0, 2, 1, 2).is_none());
    }

    fn png(width: u32, height: u32) -> Vec<u8> {
        let image = RgbaImage::from_pixel(width, height, Rgba([10, 20, 30, 255]));
        let mut bytes = Cursor::new(Vec::new());
        image.write_to(&mut bytes, ImageFormat::Png).unwrap();
        bytes.into_inner()
    }

    #[test]
    fn decodes_a_png_with_its_size() {
        let Some(Pixels::Rgba(buffer)) = decode(&png(3, 2)) else {
            panic!("a PNG with alpha decodes as RGBA");
        };
        assert_eq!((buffer.width(), buffer.height()), (3, 2));
        assert_eq!(buffer.as_slice()[0], Rgba8Pixel::new(10, 20, 30, 255));
    }

    #[test]
    fn decodes_an_opaque_jpeg_without_alpha() {
        let image = image::RgbImage::from_pixel(8, 4, image::Rgb([200, 100, 50]));
        let mut bytes = Cursor::new(Vec::new());
        image.write_to(&mut bytes, ImageFormat::Jpeg).unwrap();
        let Some(Pixels::Rgb(buffer)) = decode(&bytes.into_inner()) else {
            panic!("a JPEG decodes as RGB");
        };
        assert_eq!((buffer.width(), buffer.height()), (8, 4));
        let pixel = buffer.as_slice()[0];
        assert!(pixel.r.abs_diff(200) < 8 && pixel.g.abs_diff(100) < 8 && pixel.b.abs_diff(50) < 8);
    }

    #[test]
    fn decodes_a_jpeg_with_one_scan_per_component() {
        let pixels = |bytes: &[u8]| {
            let Some(Pixels::Rgb(buffer)) = decode(bytes) else {
                panic!("a JPEG decodes as RGB");
            };
            buffer.as_bytes().to_vec()
        };
        let three_scans = pixels(include_bytes!("../tests/fixtures/jpeg_three_scans.jpg"));
        let one_scan = pixels(include_bytes!("../tests/fixtures/jpeg_one_scan.jpg"));
        assert!(three_scans == one_scan, "both files hold the same picture");
    }

    #[test]
    fn decodes_a_grey_png_as_rgb() {
        let image = image::GrayImage::from_pixel(2, 2, image::Luma([90]));
        let mut bytes = Cursor::new(Vec::new());
        image.write_to(&mut bytes, ImageFormat::Png).unwrap();
        let Some(Pixels::Rgb(buffer)) = decode(&bytes.into_inner()) else {
            panic!("a grey PNG decodes as RGB");
        };
        assert_eq!(buffer.as_slice()[3], Rgb8Pixel::new(90, 90, 90));
    }

    #[test]
    fn truncated_bytes_do_not_decode() {
        let bytes = png(16, 16);
        assert!(decode(&bytes[..bytes.len() / 2]).is_none());
    }

    fn sheet(index: u32) -> TrickplaySheet {
        TrickplaySheet {
            item: "item".into(),
            media_source: "source".into(),
            resolution: 320,
            index,
            layout: (10_000, 10, 10),
        }
    }

    fn image(width: u32) -> slint::Image {
        slint::Image::from_rgba8(SharedPixelBuffer::new(width, 1))
    }

    #[test]
    fn sheet_cache_keeps_four_sheets() {
        let mut cache = SheetCache::default();
        assert!(cache.start(&sheet(0)));
        assert!(!cache.start(&sheet(0)), "already loading");
        for index in 0..5 {
            cache.finish(&sheet(index), Some(image(index + 1)));
        }
        assert!(cache.get(&sheet(0)).is_none(), "the least recent goes");
        for index in 1..5 {
            assert_eq!(
                cache.get(&sheet(index)).map(|i| i.size().width),
                Some(index + 1)
            );
        }
        assert!(cache.get(&sheet(1)).is_some());
        cache.finish(&sheet(5), Some(image(6)));
        assert!(cache.get(&sheet(2)).is_none(), "a sheet shown again stays");
        assert!(cache.get(&sheet(1)).is_some());
        cache.clear();
        assert!(cache.get(&sheet(1)).is_none());
    }

    #[test]
    #[ignore = "timing, run by hand"]
    fn decodes_a_full_sheet_quickly() {
        let pixels: Vec<u8> = (0..3200u32 * 1800 * 3).map(|i| (i % 251) as u8).collect();
        let mut bytes = Cursor::new(Vec::new());
        image::RgbImage::from_raw(3200, 1800, pixels)
            .unwrap()
            .write_to(&mut bytes, ImageFormat::Jpeg)
            .unwrap();
        let bytes = bytes.into_inner();
        let start = std::time::Instant::now();
        let pixels = decode(&bytes).unwrap();
        let took = start.elapsed();
        eprintln!("decoded a 3200x1800 sheet in {took:?}");
        assert_eq!(pixels.size(), (3200, 1800));
        assert!(took < std::time::Duration::from_millis(400), "{took:?}");
    }

    #[test]
    fn a_failed_sheet_can_be_loaded_again() {
        let mut cache = SheetCache::default();
        assert!(cache.start(&sheet(4)));
        cache.finish(&sheet(4), None);
        assert!(cache.get(&sheet(4)).is_none());
        assert!(cache.start(&sheet(4)));
    }

    #[test]
    fn svg_does_not_decode() {
        let svg = br#"<svg xmlns="http://www.w3.org/2000/svg" width="4" height="4"><rect width="4" height="4"/></svg>"#;
        assert!(decode(svg).is_none());
    }
}
