//! Decode the embedded PNG icons (tray + window) into raw RGBA for tao/tray-icon.

pub struct RgbaImage {
    pub rgba: Vec<u8>,
    pub width: u32,
    pub height: u32,
}

pub fn decode_png(bytes: &[u8]) -> Result<RgbaImage, String> {
    let decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    let mut reader = decoder.read_info().map_err(|error| format!("invalid PNG: {error}"))?;
    let mut buffer = vec![0u8; reader.output_buffer_size()];
    let info = reader.next_frame(&mut buffer).map_err(|error| format!("invalid PNG frame: {error}"))?;
    let width = info.width;
    let height = info.height;
    let frame = &buffer[..info.buffer_size()];
    let rgba = match info.color_type {
        png::ColorType::Rgba => frame.to_vec(),
        png::ColorType::Rgb => {
            let mut out = Vec::with_capacity(width as usize * height as usize * 4);
            for pixel in frame.chunks_exact(3) {
                out.extend_from_slice(pixel);
                out.push(255);
            }
            out
        }
        png::ColorType::Grayscale => {
            let mut out = Vec::with_capacity(width as usize * height as usize * 4);
            for &gray in frame {
                out.extend_from_slice(&[gray, gray, gray, 255]);
            }
            out
        }
        png::ColorType::GrayscaleAlpha => {
            let mut out = Vec::with_capacity(width as usize * height as usize * 4);
            for pixel in frame.chunks_exact(2) {
                out.extend_from_slice(&[pixel[0], pixel[0], pixel[0], pixel[1]]);
            }
            out
        }
        other => return Err(format!("unsupported PNG color type: {other:?}")),
    };
    Ok(RgbaImage { rgba, width, height })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_the_tray_icon() {
        let image = decode_png(include_bytes!("../../../../desktop/assets/tray.png")).expect("tray png");
        assert_eq!(image.width, 32);
        assert_eq!(image.height, 32);
        assert_eq!(image.rgba.len(), 32 * 32 * 4);
    }

    #[test]
    fn decodes_the_window_icon() {
        let image = decode_png(include_bytes!("../../../../desktop/assets/icon.png")).expect("icon png");
        assert_eq!(image.width, 256);
        assert_eq!(image.height, 256);
        assert_eq!(image.rgba.len(), 256 * 256 * 4);
    }
}
