//! Photos without background: a PNG with its transparency.

use std::io;
use std::path::{Path, PathBuf};

/// Writes `pixels` (RGBA, 8 bits, with the colour not multiplied by the opacity)
/// as a PNG.
pub fn save(file: &Path, pixels: &[u8], (width, height): (u32, u32)) -> io::Result<()> {
    if let Some(folder) = file.parent() {
        std::fs::create_dir_all(folder)?;
    }
    // Written aside and then put in place: a full disk does not leave half a photo.
    let temporary = file.with_extension("png.tmp");
    let result = write(&temporary, pixels, (width, height)).and_then(|()| std::fs::rename(&temporary, file));
    if result.is_err() {
        let _ = std::fs::remove_file(&temporary);
    }
    result
}

fn write(file: &Path, pixels: &[u8], (width, height): (u32, u32)) -> io::Result<()> {
    let mut encoder = png::Encoder::new(io::BufWriter::new(std::fs::File::create(file)?), width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_compression(png::Compression::Fast);
    encoder.set_source_srgb(png::SrgbRenderingIntent::Perceptual);
    let mut writer = encoder.write_header().map_err(io::Error::other)?;
    writer.write_image_data(pixels).map_err(io::Error::other)?;
    writer.finish().map_err(io::Error::other)
}

/// `name` in `folder`, or with a number if there is one already: two photos in the
/// same second.
pub fn free_file(folder: &Path, name: &str) -> PathBuf {
    let first = folder.join(name);
    if !first.exists() {
        return first;
    }
    let base = name.strip_suffix(".png").unwrap_or(name);
    (2..).map(|number| folder.join(format!("{base} ({number}).png"))).find(|file| !file.exists()).unwrap_or(first)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_photo_keeps_its_colours_and_its_transparency() {
        let folder = std::env::temp_dir().join(format!("sharkstream-foto-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        let file = free_file(&folder, "foto.png");
        // Opaque orange, blue at half and nothing: a colour under no opacity stays too.
        let pixels = [240, 128, 32, 255, 10, 90, 250, 128, 0, 0, 0, 0, 255, 255, 255, 1];
        save(&file, &pixels, (2, 2)).unwrap();

        let decoder = png::Decoder::new(io::BufReader::new(std::fs::File::open(&file).unwrap()));
        let mut reader = decoder.read_info().unwrap();
        assert_eq!((reader.info().width, reader.info().height), (2, 2));
        assert_eq!(reader.info().color_type, png::ColorType::Rgba);
        let mut read = vec![0; 16];
        reader.next_frame(&mut read).unwrap();
        assert_eq!(read, pixels);

        // Another in the same second does not write over it.
        assert_eq!(free_file(&folder, "foto.png"), folder.join("foto (2).png"));
        assert!(!folder.join("foto.png.tmp").exists());
        let _ = std::fs::remove_dir_all(folder);
    }
}
