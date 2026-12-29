//! Native clipboard access and a test-only in-memory clipboard.
use egui::{Color32, ColorImage, Context};
#[cfg(test)]
use idea2crate_virtual_desktop::BrowserSession;
use snip2pin::i18n::{Message, Text};
use snip2pin::pin::validate_clipboard_image_size;
use std::{borrow::Cow, sync::Arc};

/// Hold on to the provider so the app retains X11 clipboard ownership.
pub enum Clipboard {
    Native(Option<arboard::Clipboard>),
    #[cfg(test)]
    Demo,
    #[cfg(test)]
    ImageWriter(TestImageWriter),
}

#[cfg(test)]
type TestImageWriter = fn(&ColorImage) -> Result<(), Message>;

impl Clipboard {
    pub fn read(&mut self, _ctx: &Context, max_edge: usize) -> Result<Arc<ColorImage>, Message> {
        let native = match self {
            Self::Native(native) => native,
            #[cfg(test)]
            Self::Demo => {
                return BrowserSession::install(_ctx)
                    .image()
                    .ok_or(Text::InvalidClipboardImage.into());
            }
            #[cfg(test)]
            Self::ImageWriter(_) => return Err(Text::InvalidClipboardImage.into()),
        };
        let image = native_clipboard(native)
            .and_then(arboard::Clipboard::get_image)
            .map_err(|error| match error {
                arboard::Error::ContentNotAvailable => Text::InvalidClipboardImage.into(),
                _ => Text::PasteError.with(error),
            })?;
        let size = [image.width, image.height];
        validate_clipboard_image_size(size, max_edge)?;
        let length = image
            .width
            .checked_mul(image.height)
            .and_then(|n| n.checked_mul(4));
        if length != Some(image.bytes.len()) {
            return Err(Text::InvalidClipboardImage.into());
        }
        Ok(Arc::new(ColorImage::from_rgba_unmultiplied(
            size,
            &image.bytes,
        )))
    }

    pub fn write(&mut self, _ctx: &Context, image: Arc<ColorImage>) -> Result<(), Message> {
        let native = match self {
            Self::Native(native) => native,
            #[cfg(test)]
            Self::Demo => {
                BrowserSession::install(_ctx).set_image(Some(image));
                return Ok(());
            }
            #[cfg(test)]
            Self::ImageWriter(write) => return write(&image),
        };
        native_clipboard(native)
            .and_then(|clipboard| clipboard.set_image(clipboard_image(&image)))
            .map_err(|error| Text::ClipboardError.with(error))
    }

    pub fn write_text(&mut self, _ctx: &Context, text: String) -> Result<(), Message> {
        match self {
            Self::Native(native) => native_clipboard(native)
                .and_then(|clipboard| clipboard.set_text(text))
                .map_err(|error| Text::TextClipboardError.with(error)),
            #[cfg(test)]
            Self::Demo => {
                BrowserSession::install(_ctx).set_text(text);
                Ok(())
            }
            #[cfg(test)]
            Self::ImageWriter(_) => Err(Text::TextClipboardError.with("image-only test clipboard")),
        }
    }
}

fn clipboard_image(image: &ColorImage) -> arboard::ImageData<'_> {
    // Only translucent pixels need conversion from egui's premultiplied RGBA.
    let bytes = if image.pixels().iter().all(Color32::is_opaque) {
        Cow::Borrowed(image.as_raw())
    } else {
        Cow::Owned(
            image
                .pixels()
                .iter()
                .flat_map(Color32::to_srgba_unmultiplied)
                .collect(),
        )
    };
    arboard::ImageData {
        width: image.width(),
        height: image.height(),
        bytes,
    }
}

fn native_clipboard(
    native: &mut Option<arboard::Clipboard>,
) -> Result<&mut arboard::Clipboard, arboard::Error> {
    if native.is_none() {
        *native = Some(arboard::Clipboard::new()?);
    }
    Ok(native.as_mut().expect("initialized clipboard"))
}

#[test]
fn clipboard_borrows_opaque_pixels_and_preserves_straight_alpha() {
    let mut image = ColorImage::filled([2, 1], Color32::from_rgb(1, 2, 3));
    assert!(matches!(clipboard_image(&image).bytes, Cow::Borrowed(_)));
    image[(1, 0)] = Color32::from_rgba_premultiplied(128, 0, 0, 128);
    assert_eq!(
        clipboard_image(&image).bytes.as_ref(),
        &[1, 2, 3, 255, 255, 0, 0, 128]
    );
}
