use std::{
    path::PathBuf,
    ptr,
    sync::{Arc, Once, Weak},
};

use egui::{Color32, ColorImage, Rect, pos2};
use objc2::{AnyThread, rc::autoreleasepool};
use objc2_core_foundation::{CFData, CFRetained, CGRect};
use objc2_core_graphics::{
    CGBitmapInfo, CGColorRenderingIntent, CGColorSpace, CGDataProvider, CGImage, CGImageAlphaInfo,
};
use objc2_foundation::{NSArray, NSBundle, NSDictionary, NSRange};
use objc2_vision::{VNImageRequestHandler, VNRecognizeTextRequest, VNRequest};
use snip2pin::pin::{ImageText, OcrError, TextLine, TextSpan};
use unicode_segmentation::UnicodeSegmentation;

pub(super) fn model_directory() -> Result<PathBuf, OcrError> {
    NSBundle::mainBundle()
        .resourceURL()
        .and_then(|url| url.to_file_path())
        .map(|path| path.join(snip2pin::ocr::model_files::DIRECTORY))
        .ok_or(OcrError::ModelMissing)
}

pub fn supports_size(_: [u32; 2]) -> bool {
    true
}

// Model compilation can take seconds. A pin need not wait for the sample.
static WARM_UP: Once = Once::new();

pub fn warm_up() {
    WARM_UP.call_once(|| {
        let Ok(sample) =
            image::load_from_memory(include_bytes!("../../../tests/fixtures/ocr-sample.png"))
        else {
            return;
        };
        let rgba = sample.to_rgba8();
        let size = [rgba.width() as usize, rgba.height() as usize];
        let pixels = Arc::new(ColorImage::from_rgba_unmultiplied(size, rgba.as_raw()));
        let _ = recognize_image(&Arc::downgrade(&pixels));
    });
}

pub fn recognize(source: &Weak<ColorImage>) -> Result<ImageText, OcrError> {
    if !WARM_UP.is_completed() {
        return super::portable::recognize(source).or_else(|_| recognize_image(source));
    }
    // A failed Vision model can stay broken across fresh requests. Try the
    // independent reader once. An empty result is a successful recognition.
    recognize_image(source).or_else(|error| super::portable::recognize(source).map_err(|_| error))
}

#[allow(unsafe_code)]
fn recognize_image(source: &Weak<ColorImage>) -> Result<ImageText, OcrError> {
    autoreleasepool(|_| {
        let Some(pixels) = source.upgrade() else {
            return Ok(ImageText::default());
        };
        let Some(data) = recognition_pixels(&pixels) else {
            return Ok(ImageText::default());
        };
        let [width, height] = pixels.resolution();
        drop(pixels);
        let provider = CGDataProvider::with_cf_data(Some(&data)).ok_or(OcrError::Image)?;
        let color_space = CGColorSpace::new_device_rgb().ok_or(OcrError::Image)?;
        // SAFETY: ColorImage stores tightly packed, premultiplied RGBA8. The
        // provider retains its immutable data and there is no decode array.
        let image = unsafe {
            CGImage::new(
                width,
                height,
                8,
                32,
                width * 4,
                Some(&color_space),
                CGBitmapInfo(CGImageAlphaInfo::PremultipliedLast.0),
                Some(&provider),
                ptr::null(),
                false,
                CGColorRenderingIntent::RenderingIntentDefault,
            )
        }
        .ok_or(OcrError::Image)?;

        // SAFETY: The request and its immutable image are local to this thread.
        // The handler receives an empty, correctly typed options dictionary.
        let (request, handler) = unsafe {
            (
                VNRecognizeTextRequest::new(),
                VNImageRequestHandler::initWithCGImage_options(
                    VNImageRequestHandler::alloc(),
                    &image,
                    &NSDictionary::new(),
                ),
            )
        };
        request.setAutomaticallyDetectsLanguage(true);
        let requests = NSArray::<VNRequest>::from_slice(&[&request]);
        handler
            .performRequests_error(&requests)
            .map_err(|_| OcrError::Image)?;

        let mut lines = Vec::new();
        if let Some(results) = request.results() {
            for observation in results.iter() {
                let Some(candidate) = observation.topCandidates(1).firstObject() else {
                    continue;
                };
                let text = candidate.string().to_string();
                if text.trim().is_empty() {
                    continue;
                }
                // SAFETY: Both kinds of observation come from the completed Vision request.
                let bounds = image_rect(unsafe { observation.boundingBox() });
                if !bounds.is_positive() {
                    continue;
                }
                let mut offset = 0;
                let mut spans: Vec<TextSpan> = Vec::new();
                for (start, character) in text.grapheme_indices(true) {
                    let length = character.encode_utf16().count();
                    let range = NSRange::new(offset, length);
                    offset += length;
                    if character.chars().all(char::is_whitespace) {
                        continue;
                    }
                    // SAFETY: The range comes from grapheme boundaries in the candidate's UTF-16 string.
                    let Ok(span) = (unsafe { candidate.boundingBoxForRange_error(range) }) else {
                        continue;
                    };
                    // SAFETY: This is a rectangle observation returned by Vision.
                    let bounds = image_rect(unsafe { span.boundingBox() });
                    if !bounds.is_positive() {
                        continue;
                    }
                    let end = start + character.len();
                    // Vision can return the whole word for each character. Retain
                    // that coarse box for the shared layer to subdivide.
                    if let Some(last) = spans
                        .last_mut()
                        .filter(|last| last.bounds == bounds && last.bytes.end == start)
                    {
                        last.bytes.end = end;
                    } else {
                        spans.push(TextSpan {
                            bytes: start..end,
                            bounds,
                        });
                    }
                }
                lines.push(TextLine {
                    text,
                    bounds,
                    spans,
                });
            }
        }
        Ok(ImageText(lines))
    })
}

fn recognition_pixels(image: &ColorImage) -> Option<CFRetained<CFData>> {
    let pixels = image.pixels();
    if pixels.iter().all(|pixel| pixel.a() == u8::MAX) {
        return Some(CFData::from_bytes(image.as_raw()));
    }

    // The visible color is premultiplied. Compare its total intensity against
    // the total coverage to choose a contrasting background for transparent pixels.
    let (intensity, coverage) = pixels
        .iter()
        .fold((0.0, 0_u64), |(intensity, coverage), pixel| {
            (
                intensity + f64::from(pixel.intensity()),
                coverage + u64::from(pixel.a()),
            )
        });
    if coverage == 0 {
        return None;
    }
    let background = if intensity < coverage as f64 / f64::from(u8::MAX) * 0.5 {
        Color32::WHITE
    } else {
        Color32::BLACK
    };
    let opaque: Vec<_> = pixels
        .iter()
        .flat_map(|pixel| background.blend(*pixel).to_array())
        .collect();
    Some(CFData::from_bytes(&opaque))
}

fn image_rect(bounds: CGRect) -> Rect {
    Rect::from_min_max(
        pos2(
            bounds.origin.x as f32,
            (1.0 - bounds.origin.y - bounds.size.height) as f32,
        ),
        pos2(
            (bounds.origin.x + bounds.size.width) as f32,
            (1.0 - bounds.origin.y) as f32,
        ),
    )
    .intersect(Rect::from_min_max(egui::Pos2::ZERO, pos2(1.0, 1.0)))
}

#[cfg(test)]
#[test]
#[ignore = "requires access to the macOS Vision service"]
fn vision_recognizes_selectable_text() {
    use super::ocr_tests::{assert_selectable_text, fixture};

    let start = std::time::Instant::now();
    warm_up();
    eprintln!("Vision warm-up: {:?}", start.elapsed());
    let source = Arc::new(fixture());
    let start = std::time::Instant::now();
    assert_selectable_text(&recognize_image(&Arc::downgrade(&source)).expect("Vision OCR failed"));
    eprintln!("Vision first pin after warm-up: {:?}", start.elapsed());
}
