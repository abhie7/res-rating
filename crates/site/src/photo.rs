//! Photos attached to a submission: found, shrunk, stripped of metadata and saved.

use std::{fs, io::Cursor, path::PathBuf};

use domain::Uuid;
use image::{DynamicImage, ImageDecoder, ImageReader, Limits, codecs::jpeg::JpegEncoder};

use crate::Result;

const PREFIX: &str = "https://github.com/user-attachments/assets/";
/// Twice the largest size shown on the site.
const MAX_SIDE: u32 = 1200;

pub struct Photos {
    /// Where the workflow put the attachments, each named by its ID.
    pub downloads: PathBuf,
    pub images: PathBuf,
}

impl Photos {
    /// Saves the first GitHub attachment in a form field and returns its file name.
    pub fn save(&self, field: &str) -> Result<Option<String>> {
        if field.is_empty() || field == "-" {
            return Ok(None);
        }
        let id: Uuid = field
            .split_once(PREFIX)
            .and_then(|(_, rest)| rest.get(..36)?.parse().ok())
            .ok_or("The photo must be uploaded into the Photo box, not linked.")?;
        let bytes = fs::read(self.downloads.join(id.to_string()))
            .map_err(|_| "The photo could not be downloaded. Upload it again.")?;
        let name = format!("{id}.jpg");
        fs::create_dir_all(&self.images).map_err(|e| e.to_string())?;
        fs::write(self.images.join(&name), shrink(&bytes)?).map_err(|e| e.to_string())?;
        Ok(Some(name))
    }
}

/// Re-encoding drops all metadata, including where the photo was taken.
fn shrink(bytes: &[u8]) -> Result<Vec<u8>> {
    let bad = |_| "The photo could not be read. Use a JPEG, PNG or WebP image.".to_string();
    let mut reader = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|e| e.to_string())?;
    let mut limits = Limits::default();
    limits.max_image_width = Some(12_000);
    limits.max_image_height = Some(12_000);
    reader.limits(limits);
    let mut decoder = reader.into_decoder().map_err(bad)?;
    let orientation = decoder.orientation().map_err(bad)?;
    let mut photo = DynamicImage::from_decoder(decoder).map_err(bad)?;
    photo.apply_orientation(orientation);
    if photo.width().max(photo.height()) > MAX_SIDE {
        photo = photo.resize(MAX_SIDE, MAX_SIDE, image::imageops::FilterType::Lanczos3);
    }
    let mut out = Vec::new();
    photo
        .to_rgb8()
        .write_with_encoder(JpegEncoder::new_with_quality(&mut out, 78))
        .map_err(bad)?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saves_a_small_upright_copy_without_metadata() {
        let dir = std::env::temp_dir().join(format!("food-journal-photo-{}", std::process::id()));
        let photos = Photos {
            downloads: dir.join("in"),
            images: dir.join("out"),
        };
        fs::create_dir_all(&photos.downloads).unwrap();

        // A wide JPEG whose EXIF says "rotate 90 degrees" and carries a marker string.
        let mut jpeg = Vec::new();
        DynamicImage::new_rgb8(2000, 1000)
            .to_rgb8()
            .write_with_encoder(JpegEncoder::new(&mut jpeg))
            .unwrap();
        let mut exif =
            b"Exif\0\0MM\0\x2a\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01\0\x06\0\0\0\0\0\0SECRET"
                .to_vec();
        let mut segment = vec![0xff, 0xe1];
        segment.extend((exif.len() as u16 + 2).to_be_bytes());
        segment.append(&mut exif);
        jpeg.splice(2..2, segment);

        let id = "5de5817a-8dc1-5138-808d-0ff53987dd16";
        fs::write(photos.downloads.join(id), jpeg).unwrap();
        let field = format!("<img width=\"1\" alt=\"x\" src=\"{PREFIX}{id}\" />");
        let name = photos.save(&field).unwrap().unwrap();
        let saved = fs::read(photos.images.join(name)).unwrap();
        let size = image::load_from_memory(&saved).unwrap();
        assert_eq!((size.width(), size.height()), (600, 1200));
        assert!(!saved.windows(6).any(|w| w == b"SECRET"));

        fs::write(photos.downloads.join(id), "not a photo").unwrap();
        assert!(
            photos
                .save(&field)
                .unwrap_err()
                .contains("could not be read")
        );
        assert!(photos.save("https://example.com/a.jpg").is_err());
        assert_eq!(photos.save("").unwrap(), None);
        fs::remove_dir_all(dir).unwrap();
    }
}
