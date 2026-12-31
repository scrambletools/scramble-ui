use iced::widget::image::Handle;
use image::ImageFormat;
use image::imageops::FilterType;
use scramble_control::Part;

/// The widest a tool's picture shows, and its pixels on a dense screen.
pub const WIDTH: f32 = 300.0;
const PIXELS: u32 = 600;

pub fn of(part: &Part) -> Option<Handle> {
    let (bytes, format) = match part {
        Part::Png(png) => (png, ImageFormat::Png),
        Part::Jpeg(jpeg) => (jpeg, ImageFormat::Jpeg),
        Part::Text(_) | Part::Wav(_) => return None,
    };
    let mut picture = image::load_from_memory_with_format(bytes, format).ok()?;
    if picture.width() > PIXELS {
        picture = picture.resize(PIXELS, u32::MAX, FilterType::Triangle);
    }
    let picture = picture.into_rgba8();
    Some(Handle::from_rgba(
        picture.width(),
        picture.height(),
        picture.into_raw(),
    ))
}
