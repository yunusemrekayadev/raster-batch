use crate::domain::Format;
use image::{DynamicImage, ImageDecoder, ImageFormat, ImageReader, Limits, imageops::FilterType};
use std::io::Cursor;

#[derive(Debug, PartialEq, Eq)]
pub enum ConversionError {
    Invalid,
    TooLarge,
    Encode,
}

#[derive(Debug)]
pub struct Encoded {
    pub format: Format,
    pub width: u32,
    pub height: u32,
    pub bytes: Vec<u8>,
}

const MAX_DIMENSION: u32 = 8_192;
const MAX_PIXELS: u64 = 24_000_000;

pub fn convert(
    bytes: &[u8],
    formats: &[Format],
    edge: u32,
) -> Result<Vec<Encoded>, ConversionError> {
    let image_format = image::guess_format(bytes).map_err(|_| ConversionError::Invalid)?;
    if !matches!(
        image_format,
        ImageFormat::Jpeg | ImageFormat::Png | ImageFormat::WebP
    ) {
        return Err(ConversionError::Invalid);
    }
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_DIMENSION);
    limits.max_image_height = Some(MAX_DIMENSION);
    limits.max_alloc = Some(160 * 1024 * 1024);
    let mut reader = ImageReader::with_format(Cursor::new(bytes), image_format);
    reader.limits(limits);
    let mut decoder = reader.into_decoder().map_err(decode_error)?;
    let (width, height) = decoder.dimensions();
    if width == 0 || height == 0 || u64::from(width) * u64::from(height) > MAX_PIXELS {
        return Err(ConversionError::TooLarge);
    }
    let orientation = decoder.orientation().map_err(decode_error)?;
    let mut source = DynamicImage::from_decoder(decoder).map_err(decode_error)?;
    source.apply_orientation(orientation);
    let resized = if source.width().max(source.height()) > edge {
        source.resize(edge, edge, FilterType::Lanczos3)
    } else {
        source
    };
    formats
        .iter()
        .map(|format| encode(&resized, *format))
        .collect()
}

fn decode_error(error: image::ImageError) -> ConversionError {
    match error {
        image::ImageError::Limits(_) => ConversionError::TooLarge,
        _ => ConversionError::Invalid,
    }
}

fn encode(input: &DynamicImage, format: Format) -> Result<Encoded, ConversionError> {
    let mut output = Cursor::new(Vec::new());
    match format {
        Format::Webp => image::codecs::webp::WebPEncoder::new_lossless(&mut output).encode(
            input.to_rgba8().as_raw(),
            input.width(),
            input.height(),
            image::ExtendedColorType::Rgba8,
        ),
        Format::Png => input.write_to(&mut output, ImageFormat::Png),
        Format::Jpeg => {
            let rgba = input.to_rgba8();
            let background = image::RgbImage::from_fn(input.width(), input.height(), |x, y| {
                let pixel = rgba.get_pixel(x, y).0;
                let alpha = u16::from(pixel[3]);
                image::Rgb([pixel[0], pixel[1], pixel[2]].map(|channel| {
                    ((u16::from(channel) * alpha + 255 * (255 - alpha) + 127) / 255) as u8
                }))
            });
            image::codecs::jpeg::JpegEncoder::new_with_quality(&mut output, 86)
                .encode_image(&background)
        }
    }
    .map_err(|_| ConversionError::Encode)?;

    Ok(Encoded {
        format,
        width: input.width(),
        height: input.height(),
        bytes: output.into_inner(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png(width: u32, height: u32) -> Vec<u8> {
        let mut output = Cursor::new(Vec::new());
        DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(
            width,
            height,
            image::Rgba([255, 0, 0, 0]),
        ))
        .write_to(&mut output, ImageFormat::Png)
        .unwrap();
        output.into_inner()
    }

    #[test]
    fn preserves_aspect_ratio_and_encodes_all_selected_formats() {
        let results = convert(
            &png(100, 200),
            &[Format::Webp, Format::Jpeg, Format::Png],
            80,
        )
        .unwrap();
        for result in &results {
            assert_eq!((result.width, result.height), (40, 80));
            assert_eq!(image::load_from_memory(&result.bytes).unwrap().width(), 40);
        }
        let jpeg = image::load_from_memory(&results[1].bytes)
            .unwrap()
            .to_rgb8();
        assert_eq!(jpeg.get_pixel(0, 0).0, [255, 255, 255]);
        let webp = image::load_from_memory(&results[0].bytes)
            .unwrap()
            .to_rgba8();
        assert_eq!(webp.get_pixel(0, 0).0[3], 0);
    }

    #[test]
    fn rejects_invalid_input_and_never_upscales() {
        assert_eq!(
            convert(b"not an image", &[Format::Png], 640).unwrap_err(),
            ConversionError::Invalid
        );
        let results = convert(&png(3, 2), &[Format::Png], 640).unwrap();
        assert_eq!((results[0].width, results[0].height), (3, 2));
    }

    #[test]
    fn converts_a_sixteen_bit_grayscale_png_to_webp() {
        let mut source = Cursor::new(Vec::new());
        DynamicImage::new_luma16(6, 5)
            .write_to(&mut source, ImageFormat::Png)
            .unwrap();
        let result = convert(source.get_ref(), &[Format::Webp], 640).unwrap();
        assert_eq!(
            image::guess_format(&result[0].bytes).unwrap(),
            ImageFormat::WebP
        );
    }
}
