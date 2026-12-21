use std::{
    sync::{Arc, Weak, mpsc},
    time::Duration,
};

use egui::{
    ColorImage, Context, Pos2, Rect, TextureHandle, TextureOptions, Vec2, ViewportId,
    emath::RectTransform, mutex::Mutex,
};

use super::{ImageText, TextLine, TextSpan};

#[derive(Clone, Default)]
pub enum TextRecognition {
    #[default]
    Queued,
    Running,
    Empty,
    Unavailable,
    Ready(Arc<ImageText>),
    Failed(OcrError),
}

#[derive(Clone, Copy, Debug)]
pub enum OcrError {
    Image,
    ModelMissing,
    ModelUnavailable,
}

impl TextRecognition {
    pub fn text(&self) -> Option<&Arc<ImageText>> {
        match self {
            Self::Ready(text) => Some(text),
            _ => None,
        }
    }
}

/// Model input and results live with the immutable original, independently of its textures.
pub(super) struct RecognitionSource {
    pixels: Arc<ColorImage>,
    recognition: Mutex<TextRecognition>,
}

impl RecognitionSource {
    pub(super) fn new(pixels: Arc<ColorImage>) -> Arc<Self> {
        Arc::new(Self {
            pixels,
            recognition: Mutex::new(TextRecognition::default()),
        })
    }

    fn finish(&self, result: Result<ImageText, OcrError>) {
        *self.recognition.lock() = match result {
            Ok(text) if text.0.is_empty() => TextRecognition::Empty,
            Ok(text) => TextRecognition::Ready(Arc::new(text)),
            Err(error) => TextRecognition::Failed(error),
        };
    }
}

struct CropRecognition {
    fractions: Rect,
    result: Mutex<Option<(Weak<ImageText>, TextRecognition)>>,
}

/// Live pins can share a bitmap. Editing replaces the display without replacing its OCR source.
pub struct PinBitmap {
    pub pixels: Arc<ColorImage>,
    pub texture: TextureHandle,
    pub(super) source: Arc<RecognitionSource>,
    crop: Option<Arc<CropRecognition>>,
}

impl PinBitmap {
    // Preserve individual screen pixels at native size. Smooth only downscaled images.
    pub(crate) const SAMPLING: TextureOptions = TextureOptions {
        magnification: egui::TextureFilter::Nearest,
        ..TextureOptions::LINEAR
    };

    pub fn upload(ctx: &Context, id: u64, pixels: Arc<ColorImage>) -> Arc<Self> {
        let texture = ctx.load_texture(format!("pin-{id}"), pixels.clone(), Self::SAMPLING);
        Self::with_texture(pixels, texture)
    }

    pub fn with_texture(pixels: Arc<ColorImage>, texture: TextureHandle) -> Arc<Self> {
        Arc::new(Self {
            source: RecognitionSource::new(pixels.clone()),
            pixels,
            texture,
            crop: None,
        })
    }

    pub(crate) fn edited(
        &self,
        ctx: &Context,
        id: u64,
        pixels: Arc<ColorImage>,
        crop: Rect,
    ) -> Arc<Self> {
        Self::upload_view(
            ctx,
            id,
            pixels,
            self.source.clone(),
            Some(crop),
            self.crop.as_ref(),
        )
    }

    pub(super) fn with_source(
        ctx: &Context,
        id: u64,
        pixels: Arc<ColorImage>,
        source: Arc<RecognitionSource>,
        crop: Option<Rect>,
    ) -> Arc<Self> {
        Self::upload_view(ctx, id, pixels, source, crop, None)
    }

    fn upload_view(
        ctx: &Context,
        id: u64,
        pixels: Arc<ColorImage>,
        source: Arc<RecognitionSource>,
        crop: Option<Rect>,
        previous: Option<&Arc<CropRecognition>>,
    ) -> Arc<Self> {
        let original = Vec2::from(source.pixels.resolution().map(|side| side as f32));
        let crop = crop
            .filter(|rect| *rect != Rect::from_min_size(Pos2::ZERO, original))
            .map(|rect| {
                let fractions = Rect::from_min_max(
                    (rect.min.to_vec2() / original).to_pos2(),
                    (rect.max.to_vec2() / original).to_pos2(),
                );
                previous
                    .filter(|previous| previous.fractions == fractions)
                    .cloned()
                    .unwrap_or_else(|| {
                        Arc::new(CropRecognition {
                            fractions,
                            result: Mutex::new(None),
                        })
                    })
            });
        let texture = ctx.load_texture(format!("pin-{id}"), pixels.clone(), Self::SAMPLING);
        Arc::new(Self {
            pixels,
            texture,
            source,
            crop,
        })
    }

    pub fn recognition(&self) -> TextRecognition {
        let original = self.source.recognition.lock().clone();
        let (Some(crop), TextRecognition::Ready(text)) = (&self.crop, &original) else {
            return original;
        };
        let mut cache = crop.result.lock();
        if let Some((source, result)) = cache.as_ref()
            && std::ptr::eq(source.as_ptr(), Arc::as_ptr(text))
        {
            return result.clone();
        }
        let visible = text.in_crop(crop.fractions);
        let result = if visible.0.is_empty() {
            TextRecognition::Empty
        } else {
            TextRecognition::Ready(Arc::new(visible))
        };
        *cache = Some((Arc::downgrade(text), result.clone()));
        result
    }

    /// No result means the worker failed. A successful empty result stays cached.
    pub fn finish_recognition(&self, result: Option<ImageText>) {
        self.source.finish(result.ok_or(OcrError::Image));
    }

    pub fn retry_recognition(&self) -> bool {
        let mut recognition = self.source.recognition.lock();
        if matches!(*recognition, TextRecognition::Failed(_)) {
            *recognition = TextRecognition::Queued;
            true
        } else {
            false
        }
    }
}

impl ImageText {
    fn in_crop(&self, crop: Rect) -> Self {
        let project =
            RectTransform::from_to(crop, Rect::from_min_size(Pos2::ZERO, Vec2::splat(1.0)));
        Self(
            self.0
                .iter()
                .filter_map(|line| {
                    if crop.contains_rect(line.bounds) {
                        let mut line = line.clone();
                        line.bounds = project.transform_rect(line.bounds);
                        for span in &mut line.spans {
                            span.bounds = project.transform_rect(span.bounds);
                        }
                        return Some(line);
                    }
                    if !line.bounds.intersect(crop).is_positive() {
                        return None;
                    }
                    let mut text = String::new();
                    let mut spans = Vec::new();
                    let mut bounds = Rect::NOTHING;
                    let mut previous_end = None;
                    for span in line
                        .grapheme_bounds()
                        .into_iter()
                        .filter(|span| crop.contains(span.bounds.center()))
                    {
                        if let Some(previous) = previous_end
                            && let Some(gap) = line.text.get(previous..span.bytes.start)
                            && gap.chars().all(char::is_whitespace)
                        {
                            text.push_str(gap);
                        }
                        let start = text.len();
                        text.push_str(&line.text[span.bytes.clone()]);
                        previous_end = Some(span.bytes.end);
                        let rect = project.transform_rect(span.bounds.intersect(crop));
                        bounds = bounds.union(rect);
                        spans.push(TextSpan {
                            bytes: start..text.len(),
                            bounds: rect,
                        });
                    }
                    (!text.trim().is_empty()).then_some(TextLine {
                        text,
                        bounds,
                        spans,
                    })
                })
                .collect(),
        )
    }
}

struct RecognitionJob {
    target: Weak<RecognitionSource>,
    result: mpsc::Receiver<Result<ImageText, OcrError>>,
}

/// A recognition result sent to the UI thread.
pub struct RecognitionCompletion {
    sender: mpsc::Sender<Result<ImageText, OcrError>>,
}

impl RecognitionCompletion {
    pub fn finish(self, result: Result<ImageText, OcrError>) {
        let _ = self.sender.send(result);
    }
}

/// Dispatch one host recognition job.
pub trait RecognitionBackend {
    fn supports_size(&self, size: [u32; 2]) -> bool;
    fn start(
        &self,
        pixels: &Arc<ColorImage>,
        completion: RecognitionCompletion,
    ) -> std::io::Result<()>;
}

/// Own one recognition job at a time and publish the result on its original image.
pub struct RecognitionWorker<B> {
    backend: Option<B>,
    pending: Option<RecognitionJob>,
}

impl<B> Default for RecognitionWorker<B> {
    fn default() -> Self {
        Self {
            backend: None,
            pending: None,
        }
    }
}

impl<B: RecognitionBackend> RecognitionWorker<B> {
    pub fn ready(backend: B) -> Self {
        Self {
            backend: Some(backend),
            pending: None,
        }
    }

    pub fn status(&self, bitmap: &PinBitmap) -> TextRecognition {
        if self.backend.is_some() {
            bitmap.recognition()
        } else {
            TextRecognition::Unavailable
        }
    }

    /// Collect results before dispatching work. A completed model
    /// failure still affects queued pins when its original bitmap has closed.
    pub fn update<'a>(
        &mut self,
        ctx: &Context,
        pins: impl Iterator<Item = (u64, &'a Arc<PinBitmap>)>,
        editing: Option<u64>,
        can_start: bool,
    ) {
        let Some(backend) = &self.backend else {
            return;
        };
        let next = Self::refresh(&mut self.pending, ctx, pins, editing, backend);
        if can_start
            && self.pending.is_none()
            && let Some(source) = next
        {
            let (sender, result) = mpsc::channel();
            if backend
                .start(&source.pixels, RecognitionCompletion { sender })
                .is_ok()
            {
                *source.recognition.lock() = TextRecognition::Running;
                self.pending = Some(RecognitionJob {
                    target: Arc::downgrade(source),
                    result,
                });
            } else {
                source.finish(Err(OcrError::Image));
            }
            ctx.request_repaint_of(ViewportId::ROOT);
        }
        if self.pending.is_some() {
            // Keep renderer callbacks on the UI thread, including on the web.
            ctx.request_repaint_after_for(OCR_RESULT_INTERVAL, ViewportId::ROOT);
        }
    }

    /// Apply completed work, classify queued images, and find the next eligible pin.
    fn refresh<'a>(
        pending: &mut Option<RecognitionJob>,
        ctx: &Context,
        pins: impl Iterator<Item = (u64, &'a Arc<PinBitmap>)>,
        editing: Option<u64>,
        backend: &B,
    ) -> Option<&'a Arc<RecognitionSource>> {
        let completed = pending
            .as_ref()
            .and_then(|job| match job.result.try_recv() {
                Ok(result) => Some(result),
                Err(mpsc::TryRecvError::Disconnected) => Some(Err(OcrError::Image)),
                Err(mpsc::TryRecvError::Empty) => None,
            });
        let shared_failure = match completed {
            Some(Err(error @ (OcrError::ModelMissing | OcrError::ModelUnavailable))) => Some(error),
            _ => None,
        };
        let mut changed = completed.is_some();
        if let Some(result) = completed
            && let Some(source) = pending.take().and_then(|job| job.target.upgrade())
        {
            source.finish(result);
        }
        let mut next = None;
        for (id, bitmap) in pins {
            let source = &bitmap.source;
            // Copies of the next candidate already passed the size check.
            if next.is_some_and(|candidate| Arc::ptr_eq(source, candidate)) {
                continue;
            }
            let mut recognition = source.recognition.lock();
            if !matches!(*recognition, TextRecognition::Queued) {
                continue;
            }
            let supported =
                backend.supports_size(source.pixels.resolution().map(|side| side as u32));
            *recognition = if supported {
                if let Some(error) = shared_failure {
                    TextRecognition::Failed(error)
                } else {
                    if editing != Some(id) {
                        next.get_or_insert(source);
                    }
                    continue;
                }
            } else {
                TextRecognition::Empty
            };
            changed = true;
        }
        if changed {
            ctx.request_repaint_of(ViewportId::ROOT);
        }
        next
    }
}

const OCR_RESULT_INTERVAL: Duration = Duration::from_millis(32);
