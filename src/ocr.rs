//! Local PP-OCR inference shared by the portable recognition backends.

use std::{io, path::PathBuf, sync::Arc};

use egui::{Color32, Rect, pos2};
use image::{GenericImageView, Rgb, RgbImage, imageops};
use rusto_core::{
    ArrayD, CalRecBoxes, CoreError, CtcDecoder, DetConfig, Mat, Point2f, config::PPV6_MODEL_CONFIG,
    decode_det_predictions, get_rotate_crop_image, prepare_det_input, resize_norm_rec_img,
    resolve_det_params, sort_det_boxes,
};
use rusto_nn::{Model, Session, Tensor, TensorLayout};

use crate::pin::{ImageText, TextLine, TextSpan};

pub mod model_files;

const MAX_ANALYSIS_EDGE: u32 = 1536;
const MIN_SNIPPET_EDGE: u32 = 96;
const MAX_SNIPPET_SCALE: u32 = 4;

pub struct Engine {
    detector: Session<'static>,
    reader: Session<'static>,
    decoder: CtcDecoder,
}

impl Engine {
    pub fn read(directory: &std::path::Path) -> io::Result<Self> {
        let [detection, recognition, dictionary] = model_files::NAMES;
        let read = |name| {
            let path = directory.join(name);
            std::fs::read(&path).map_err(|error| {
                io::Error::new(error.kind(), format!("{}: {error}", path.display()))
            })
        };
        Self::new([read(detection)?, read(recognition)?, read(dictionary)?])
            .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error.to_string()))
    }

    fn new([detection, recognition, dictionary]: [Vec<u8>; 3]) -> Result<Self, CoreError> {
        let dictionary = std::str::from_utf8(&dictionary)
            .map_err(|error| CoreError::Model(format!("invalid OCR dictionary: {error}")))?;
        let session = |bytes| {
            let model = Model::from_bytes(bytes).map_err(model_error)?;
            Session::from_arc(Arc::new(model)).map_err(model_error)
        };
        Ok(Self {
            detector: session(detection)?,
            reader: session(recognition)?,
            decoder: CtcDecoder::from_string(dictionary),
        })
    }

    /// The input is tightly packed premultiplied RGBA, as stored by egui.
    pub fn recognize(
        &mut self,
        [width, height]: [u32; 2],
        rgba: impl AsRef<[u8]>,
    ) -> Result<ImageText, CoreError> {
        let pixels = rgba.as_ref();
        if width == 0
            || height == 0
            || u64::from(width) * u64::from(height) != (pixels.len() / 4) as u64
            || !pixels.len().is_multiple_of(4)
        {
            return Err(CoreError::InvalidShape("invalid screenshot pixels".into()));
        }
        let Some(image) = analysis_image(width, height, pixels) else {
            return Ok(ImageText::default());
        };
        // Inference only needs the analysis image; release the original input now.
        drop(rgba);
        let (width, height) = image.dimensions();
        let mat = Mat::from_rgb8(width, height, image.into_raw())?;
        let mut config = DetConfig::ppv6(PathBuf::new());
        config.limit_type = "max".into();
        config.limit_side_len = MAX_ANALYSIS_EDGE as i32;
        let params = resolve_det_params(&config, None, None, mat.cols(), mat.rows());
        let (input, dx, dy) = prepare_det_input(&mat, false, &params, mat.cols(), mat.rows())?;
        let output = run(&mut self.detector, input)?;
        let (mut boxes, _) =
            decode_det_predictions(&output, false, mat.cols(), mat.rows(), dx, dy, &params)?;
        sort_det_boxes(&mut boxes);

        let [channels, crop_height, default_width] =
            PPV6_MODEL_CONFIG.rec_img_shape.map(|value| value as usize);
        let mut lines = Vec::new();
        for quad in boxes {
            let Ok(crop) = get_rotate_crop_image(&mat, &quad) else {
                continue;
            };
            let ratio = crop.cols() as f32 / crop.rows() as f32;
            let padded_ratio = ratio.max(default_width as f32 / crop_height as f32);
            let input = resize_norm_rec_img(&crop, channels, crop_height, padded_ratio)?;
            let output = run(&mut self.reader, input.insert_axis(0))?;
            let (mut decoded, info) = self.decoder.decode(output, true, &[ratio], padded_ratio);
            let Some((text, confidence)) = decoded.pop() else {
                continue;
            };
            if confidence < PPV6_MODEL_CONFIG.text_score || text.trim().is_empty() {
                continue;
            }
            let bounds = normalized_bounds(quad, width, height);
            if !bounds.is_positive() {
                continue;
            }
            let positions = CalRecBoxes::new().calc_word_boxes(
                &[quad],
                std::slice::from_ref(&text),
                &[info.into_iter().next()],
                true,
            );
            let mut end = 0;
            let spans = positions
                .into_iter()
                .flatten()
                .filter_map(|(part, _, quad)| {
                    let start = end + text.get(end..)?.find(&part)?;
                    end = start + part.len();
                    let bounds = normalized_bounds(quad, width, height);
                    (!part.is_empty() && bounds.is_positive()).then_some(TextSpan {
                        bytes: start..end,
                        bounds,
                    })
                })
                .collect();
            lines.push(TextLine {
                text,
                bounds,
                spans,
            });
        }
        Ok(ImageText(lines))
    }
}

fn model_error(error: rusto_nn::MnnError) -> CoreError {
    CoreError::Model(error.to_string())
}

fn run(session: &mut Session<'_>, input: ArrayD<f32>) -> Result<ArrayD<f32>, CoreError> {
    let shape = input.shape().to_vec();
    let input = Tensor::from_floats(&shape, input.into_raw_vec(), TensorLayout::NCHW);
    let output = session.run_single(&input).map_err(model_error)?;
    let shape = output.shape().to_vec();
    Ok(ArrayD::from_data(&shape, output.into_f32_vec()))
}

/// Whether the detector can analyze these dimensions after resampling.
pub fn supports_size(size: [u32; 2]) -> bool {
    analysis_size(size).is_some()
}

/// Resampled image size before alignment to the detector grid.
fn analysis_size([width, height]: [u32; 2]) -> Option<[u32; 2]> {
    let shortest = width.min(height);
    if shortest == 0 {
        return None;
    }
    let longest = width.max(height);
    let desired_scale = MIN_SNIPPET_EDGE.div_ceil(shortest).min(MAX_SNIPPET_SCALE);
    let scale = (desired_scale as f64).min(f64::from(MAX_ANALYSIS_EDGE) / f64::from(longest));
    let size = [width, height].map(|side| (f64::from(side) * scale).round() as u32);
    // The detector's input grid rounds to multiples of 32 pixels.
    size.into_iter().all(|side| side >= 16).then_some(size)
}

struct Composite<'a> {
    pixels: &'a [[u8; 4]],
    width: u32,
    height: u32,
    background: Color32,
}

impl GenericImageView for Composite<'_> {
    type Pixel = Rgb<u8>;

    fn dimensions(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    fn get_pixel(&self, x: u32, y: u32) -> Self::Pixel {
        let [r, g, b, a] = self.pixels[y as usize * self.width as usize + x as usize];
        if a == u8::MAX {
            return Rgb([r, g, b]);
        }
        let [r, g, b, _] = self
            .background
            .blend(Color32::from_rgba_premultiplied(r, g, b, a))
            .to_array();
        Rgb([r, g, b])
    }
}

fn analysis_image(width: u32, height: u32, rgba: &[u8]) -> Option<RgbImage> {
    let size = analysis_size([width, height])?;
    let (pixels, _) = rgba.as_chunks::<4>();
    let opaque = pixels.iter().all(|pixel| pixel[3] == u8::MAX);
    let background = if opaque {
        Color32::BLACK
    } else {
        let (brightness, coverage) = pixels.iter().fold((0_u64, 0_u64), |sum, p| {
            let brightness = u64::from(p[0]) + u64::from(p[1]) + u64::from(p[2]);
            (sum.0 + brightness, sum.1 + u64::from(p[3]))
        });
        if coverage == 0 {
            return None;
        }
        if brightness * 2 < coverage * 3 {
            Color32::WHITE
        } else {
            Color32::BLACK
        }
    };
    // Composite as the resampler reads pixels instead of allocating a second full image.
    let image = Composite {
        pixels,
        width,
        height,
        background,
    };
    Some(if size == [width, height] {
        RgbImage::from_fn(width, height, |x, y| image.get_pixel(x, y))
    } else {
        imageops::resize(&image, size[0], size[1], imageops::FilterType::Triangle)
    })
}

fn normalized_bounds(quad: [Point2f; 4], width: u32, height: u32) -> Rect {
    Rect::from_points(&quad.map(|point| {
        pos2(
            (point.x / width as f32).clamp(0.0, 1.0),
            (point.y / height as f32).clamp(0.0, 1.0),
        )
    }))
}
