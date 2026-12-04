//! Native clipboard access and a test-only in-memory clipboard.
use egui::{ColorImage, Context};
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
        let bytes: Vec<u8> = image
            .pixels()
            .iter()
            .flat_map(|pixel| pixel.to_srgba_unmultiplied())
            .collect();
        native_clipboard(native)
            .and_then(|clipboard| {
                clipboard.set_image(arboard::ImageData {
                    width: image.width(),
                    height: image.height(),
                    bytes: Cow::Owned(bytes),
                })
            })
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

fn native_clipboard(
    native: &mut Option<arboard::Clipboard>,
) -> Result<&mut arboard::Clipboard, arboard::Error> {
    if native.is_none() {
        *native = Some(arboard::Clipboard::new()?);
    }
    Ok(native.as_mut().expect("initialized clipboard"))
}
