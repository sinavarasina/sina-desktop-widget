//! Wayland `Layer::Background` wallpaper surface with zero-retention SHM and
//! reclaimable decoded pixels (`ReleaseAfterCommit` + `ReclaimAfterPresent`).

use sina_core::palette::ThemePalette;
use waywi::prelude::*;

use crate::WallpaperMsg;
use crate::config::WallpaperFit;

pub(crate) fn build_wallpaper_surface(
    asset: ImageAsset,
    fit: WallpaperFit,
    tint: Option<Color>,
    width: f32,
    height: f32,
    palette: &ThemePalette,
    redraw_epoch: u32,
) -> Surface<WallpaperMsg> {
    let bg = palette.crust;
    let key = (
        asset,
        fit,
        tint,
        width.to_bits(),
        height.to_bits(),
        palette.cache_key_u8(),
        redraw_epoch,
    );
    Surface::memo(
        "desktop-wallpaper",
        &key,
        move |&(img, fit_mode, img_tint, wb, hb, _pal, epoch)| {
            let w = f32::from_bits(wb).max(320.0);
            let h = f32::from_bits(hb).max(240.0);
            LayerSurface::overlay("desktop-wallpaper", Output::All)
                .layer(Layer::Background)
                .ignore_exclusive_zone()
                .anchor(Anchor::TOP | Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT)
                .size(Size::new(px(w), px(h)))
                .input_mode(InputMode::PassThrough)
                .keyboard_interactivity(KeyboardInteractivity::None)
                .buffer_retention(BufferRetention::ReleaseAfterCommit)
                .background(bg)
                .child(
                    image(img)
                        .key(("desktop-wallpaper-img", epoch))
                        .size(Size::fill())
                        .fit(fit_mode.to_image_fit())
                        .filter(ImageFilter::Bilinear)
                        .when_some(img_tint, Image::tint),
                )
        },
    )
}
