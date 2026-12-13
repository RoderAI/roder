//! Cache a screen-sized raster for each thumbnail. Opening or dragging the
//! picture still uses the original file. Share the decode budget across tabs.
use gpui::*;
use image::{Frame, ImageBuffer, Rgba};
use std::{path::PathBuf, sync::Arc};

struct Thumbnail;

impl Asset for Thumbnail {
    type Source = PathBuf;
    type Output = Result<(Arc<RenderImage>, (u32, u32)), ImageCacheError>;

    fn load(path: PathBuf, cx: &mut App) -> impl Future<Output = Self::Output> + Send + 'static {
        static DECODES: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(4);
        let load = ImageAssetLoader::load(Resource::Path(path.into()), cx);
        async move {
            let _permit = DECODES.acquire().await.expect("permanent semaphore");
            let full = load.await?;
            let size = full.size(0);
            let (w, h): (u32, u32) = (size.width.into(), size.height.into());
            let longest = w.max(h);
            const EDGE: u32 = 512;
            if longest <= EDGE {
                return Ok((full, (w, h)));
            }
            let src = full
                .as_bytes(0)
                .and_then(|bytes| ImageBuffer::<Rgba<u8>, _>::from_raw(w, h, bytes))
                .ok_or_else(|| anyhow::anyhow!("Invalid thumbnail frame"))?;
            let scale = |n| (u64::from(n) * u64::from(EDGE) / u64::from(longest)).max(1) as u32;
            let small = image::imageops::thumbnail(&src, scale(w), scale(h));
            Ok((Arc::new(RenderImage::new([Frame::new(small)])), (w, h)))
        }
    }
}

fn raster(path: &std::path::Path) -> bool {
    matches!(
        path.extension()
            .and_then(|e| e.to_str())
            .map(str::to_ascii_lowercase)
            .as_deref(),
        Some("png" | "jpg" | "jpeg" | "bmp" | "tif" | "tiff")
    )
}

pub fn dimensions(path: &PathBuf, window: &mut Window, cx: &mut App) -> Option<(u32, u32)> {
    if !raster(path) {
        return None;
    }
    window
        .use_asset::<Thumbnail>(path, cx)?
        .ok()
        .map(|(_, size)| size)
}

pub fn source(path: PathBuf) -> ImageSource {
    if raster(&path) {
        ImageSource::from(move |window: &mut Window, cx: &mut App| {
            window
                .use_asset::<Thumbnail>(&path, cx)
                .map(|result| result.map(|(img, _)| img))
        })
    } else {
        path.into()
    }
}
