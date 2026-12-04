//! In-memory metadata for the current clipboard image, shared across hosts.
use std::{
    hash::{DefaultHasher, Hash, Hasher},
    sync::{Arc, Mutex, Weak},
};

use egui::{ColorImage, Context, Rect};

use super::bitmap::RecognitionSource;
use super::{ClipboardPlacement, Orientation, PasteArea, PinBitmap, PinContent};
use crate::editor::ClipboardDocument;
use crate::i18n::{Message, Text};

#[derive(Default)]
pub struct PinClipboard(Option<ClipboardImage>);

#[derive(Default)]
struct ClipboardImage {
    fingerprint: u64,
    placement: ClipboardPlacement,
    document: Option<ClipboardDocument>,
    bitmap: Weak<PinBitmap>,
    original: Weak<RecognitionSource>,
    orientation: Orientation,
}

pub struct PastedPin {
    pub area: usize,
    pub bounds: Rect,
    pub content: PinContent,
}

/// A validated clipboard image and the state used to place its next pin.
pub struct PreparedPaste<'a> {
    source: &'a mut ClipboardImage,
    pixels: Arc<ColorImage>,
}

pub fn validate_clipboard_image_size(size: [usize; 2], max_edge: usize) -> Result<(), Message> {
    if size.contains(&0) {
        return Err(Text::InvalidClipboardImage.into());
    }
    if size.into_iter().any(|edge| edge > max_edge) {
        return Err(Text::ClipboardImageTooLarge.with(max_edge));
    }
    Ok(())
}

impl PinClipboard {
    pub fn clear(&mut self) {
        self.0 = None;
    }

    /// Write the displayed orientation and retain an editable snapshot only on success.
    /// A locked pin or one with an active edit rejects a cut before writing.
    pub fn copy<E>(
        &mut self,
        bounds: Option<Rect>,
        cut: bool,
        content: &PinContent,
        write: impl FnOnce(Arc<ColorImage>) -> Result<(), E>,
    ) -> Result<bool, E> {
        if cut && !content.can_transform() {
            return Ok(false);
        }
        let pixels = content.orientation.image(content.bitmap.pixels.clone());
        let fingerprint = fingerprint(&pixels);
        write(pixels)?;

        let document = content
            .edits()
            .and_then(|edits| edits.lock().ok())
            .map(|session| ClipboardDocument::from_session(&session));
        self.0 = Some(ClipboardImage {
            fingerprint,
            placement: ClipboardPlacement::from_copy(bounds, cut),
            document,
            bitmap: Arc::downgrade(&content.bitmap),
            original: Arc::downgrade(&content.bitmap.source),
            orientation: content.orientation,
        });
        Ok(true)
    }

    /// A successful text copy replaces the clipboard image and its edit snapshot.
    pub(crate) fn copy_text<E>(
        &mut self,
        text: String,
        write: impl FnOnce(String) -> Result<(), E>,
    ) -> Result<(), E> {
        write(text)?;
        self.clear();
        Ok(())
    }

    /// Observe the clipboard before asking the host for window placement.
    /// Replacing its image invalidates the old snapshot even if placement fails.
    pub fn prepare_paste(
        &mut self,
        image: Result<Arc<ColorImage>, Message>,
        max_edge: usize,
    ) -> Result<PreparedPaste<'_>, Message> {
        let image = image.and_then(|pixels| {
            validate_clipboard_image_size(pixels.resolution(), max_edge)?;
            Ok(pixels)
        });
        if let Err(Message::Text(Text::InvalidClipboardImage | Text::ClipboardImageTooLarge, _)) =
            &image
        {
            self.clear();
        }
        let pixels = image?;
        let fingerprint = fingerprint(&pixels);
        self.0.take_if(|source| source.fingerprint != fingerprint);
        let source = self.0.get_or_insert_with(|| ClipboardImage {
            fingerprint,
            ..Default::default()
        });
        Ok(PreparedPaste { source, pixels })
    }
}

impl PreparedPaste<'_> {
    /// Restore independent editable state and reuse the bitmap when possible.
    /// The host supplies placement areas in its own coordinates.
    pub fn place(
        self,
        ctx: &Context,
        id: u64,
        areas: &[PasteArea],
        fallback: usize,
    ) -> Option<PastedPin> {
        let Self { source, pixels } = self;
        let (area, bounds) = source
            .placement
            .paste(pixels.resolution(), areas, fallback)?;
        let shared = source.bitmap.upgrade();
        let original = source.original.upgrade();
        if shared.is_none() && original.is_none() && source.document.is_none() {
            // Clipboard pixels already have their final orientation.
            source.orientation = Orientation::default();
        }
        let orientation = source.orientation;
        let bitmap = shared.unwrap_or_else(|| {
            let pixels = orientation.image(pixels);
            if let Some(document) = &source.document {
                let (source_pixels, crop) = document.source();
                let original =
                    original.unwrap_or_else(|| RecognitionSource::new(source_pixels.clone()));
                PinBitmap::with_source(ctx, id, pixels, original, Some(crop))
            } else if let Some(original) = original {
                PinBitmap::with_source(ctx, id, pixels, original, None)
            } else {
                PinBitmap::upload(ctx, id, pixels)
            }
        });
        source.bitmap = Arc::downgrade(&bitmap);
        source.original = Arc::downgrade(&bitmap.source);
        Some(PastedPin {
            area,
            bounds,
            content: PinContent {
                orientation,
                edits: source
                    .document
                    .as_ref()
                    .map(|document| Arc::new(Mutex::new(document.session()))),
                ..PinContent::new(bitmap)
            },
        })
    }
}

fn fingerprint(image: &ColorImage) -> u64 {
    let mut hash = DefaultHasher::new();
    image.resolution().hash(&mut hash);
    hash.write(image.as_raw());
    hash.finish()
}
