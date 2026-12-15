use std::io::Cursor;

use burn::tensor::{Device, Tensor, TensorData};
use image::{GenericImageView, ImageReader, imageops::FilterType};

use nim_ai::BoundingBox;

#[derive(serde::Deserialize)]
pub struct MobileNetProcessor {
    size: MobileNetSize,
    crop_size: MobileNetSize,
    image_mean: [f32; 3],
    image_std: [f32; 3],
    rescale_factor: f32,
    resample: u8,
}

#[derive(serde::Deserialize)]
struct MobileNetSize {
    height: Option<usize>,
    width: Option<usize>,
    shortest_edge: Option<usize>,
}

impl MobileNetProcessor {
    pub fn tensor(&self, bytes: &[u8], device: &Device) -> nim_error::Result<(Tensor<4>, BoundingBox)> {
        let image = ImageReader::new(Cursor::new(bytes)).with_guessed_format()?.decode()?;
        let shortest = self
            .size
            .shortest_edge
            .ok_or_else(|| nim_error::Diagnostic::message("missing shortest_edge"))?;

        if shortest == 0
            || u32::try_from(shortest).is_err()
            || !self.rescale_factor.is_finite()
            || self.image_mean.iter().any(|value| !value.is_finite())
            || self.image_std.iter().any(|value| !value.is_finite() || *value <= 0.0)
        {
            return Err(nim_error::Diagnostic::message(
                "invalid MobileNet image preprocessing configuration",
            ));
        }

        let (source_width, source_height) = image.dimensions();

        if source_width == 0 || source_height == 0 {
            return Err(nim_error::Diagnostic::message("image dimensions must be nonzero"));
        }

        let scale = shortest as f64 / source_width.min(source_height) as f64;
        let image = image.resize_exact(
            (source_width as f64 * scale).round() as u32,
            (source_height as f64 * scale).round() as u32,
            filter(self.resample),
        );
        let width = u32::try_from(
            self.crop_size
                .width
                .ok_or_else(|| nim_error::Diagnostic::message("missing crop width"))?,
        )?;
        let height = u32::try_from(
            self.crop_size
                .height
                .ok_or_else(|| nim_error::Diagnostic::message("missing crop height"))?,
        )?;

        if width == 0 || height == 0 || width > image.width() || height > image.height() {
            return Err(nim_error::Diagnostic::message("invalid MobileNet image crop dimensions"));
        }

        let pixels = (width as usize)
            .checked_mul(height as usize)
            .ok_or_else(|| nim_error::Diagnostic::message("image crop dimensions overflow"))?;
        let elements = pixels
            .checked_mul(3)
            .ok_or_else(|| nim_error::Diagnostic::message("image crop dimensions overflow"))?;
        let image = image
            .crop_imm((image.width() - width) / 2, (image.height() - height) / 2, width, height)
            .to_rgb8();
        let mut values = vec![0f32; elements];

        for (x, y, pixel) in image.enumerate_pixels() {
            let index = y as usize * width as usize + x as usize;

            for channel in 0..3 {
                values[channel * pixels + index] =
                    (pixel[channel] as f32 * self.rescale_factor - self.image_mean[channel]) / self.image_std[channel];
            }
        }

        Ok((
            Tensor::from_data(TensorData::new(values, [1, 3, height as usize, width as usize]), device),
            BoundingBox {
                xmin: 0.0,
                ymin: 0.0,
                xmax: source_width as f32,
                ymax: source_height as f32,
            },
        ))
    }
}

fn filter(resample: u8) -> FilterType {
    match resample {
        0 => FilterType::Nearest,
        2 => FilterType::Triangle,
        3 => FilterType::CatmullRom,
        _ => FilterType::Lanczos3,
    }
}
