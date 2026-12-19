//! Bild-Anhänge für den Composer: aus Datei, Drag & Drop oder Zwischenablage.
//! Große Bilder werden verkleinert (lange Kante max. 1568 px, wie von Anthropic empfohlen),
//! damit sie unter dem Limit von 5 MB pro Bild bleiben.
use base64::Engine as _;
use std::io::Cursor;
use std::path::Path;

/// Empfohlene maximale Kantenlänge; größere Bilder bringen Claude nichts, kosten aber Tokens.
const MAX_EDGE: u32 = 1568;
/// Rohdaten-Grenze vor Base64 (5 MB Base64 ≈ 3,75 MB Rohdaten).
const MAX_RAW: usize = 3_700_000;

#[derive(Clone)]
pub struct Attachment {
    pub name: String,
    pub media: String,
    /// Base64-kodierte Bilddaten.
    pub data: String,
    pub bytes: usize,
    pub size: (u32, u32),
    pub thumb: Option<egui::TextureHandle>,
}

pub fn media_of(path: &Path) -> Option<&'static str> {
    match path.extension()?.to_str()?.to_ascii_lowercase().as_str() {
        "png" => Some("image/png"),
        "jpg" | "jpeg" => Some("image/jpeg"),
        "gif" => Some("image/gif"),
        "webp" => Some("image/webp"),
        _ => None,
    }
}

pub fn is_image(path: &Path) -> bool { media_of(path).is_some() }

fn thumb(ctx: &egui::Context, img: &image::DynamicImage, name: &str) -> egui::TextureHandle {
    let t = img.thumbnail(128, 128).to_rgba8();
    let ci = egui::ColorImage::from_rgba_unmultiplied([t.width() as usize, t.height() as usize], t.as_raw());
    ctx.load_texture(format!("att:{name}"), ci, egui::TextureOptions::LINEAR)
}

fn encode_png(img: &image::DynamicImage) -> Result<Vec<u8>, String> {
    let mut out = Cursor::new(Vec::new());
    img.write_to(&mut out, image::ImageFormat::Png).map_err(|e| e.to_string())?;
    Ok(out.into_inner())
}

fn encode_jpeg(img: &image::DynamicImage) -> Result<Vec<u8>, String> {
    let mut out = Cursor::new(Vec::new());
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 85).encode_image(&img.to_rgb8()).map_err(|e| e.to_string())?;
    Ok(out.into_inner())
}

/// Bild verkleinern und neu kodieren, falls nötig. Gibt (Medientyp, Bytes, Größe) zurück.
fn fit(img: image::DynamicImage, media: &str, raw: Vec<u8>) -> Result<(String, Vec<u8>, (u32, u32)), String> {
    let (w, h) = (img.width(), img.height());
    if w <= MAX_EDGE && h <= MAX_EDGE && raw.len() <= MAX_RAW {
        return Ok((media.to_string(), raw, (w, h)));
    }
    let small = if w > MAX_EDGE || h > MAX_EDGE { img.resize(MAX_EDGE, MAX_EDGE, image::imageops::FilterType::Lanczos3) } else { img };
    let size = (small.width(), small.height());
    // Fotos als JPEG, Screenshots als PNG – PNG nur, wenn es klein genug bleibt
    let png = encode_png(&small)?;
    if png.len() <= MAX_RAW && media != "image/jpeg" { return Ok(("image/png".into(), png, size)); }
    let jpg = encode_jpeg(&small)?;
    if jpg.len() > MAX_RAW { return Err("Bild ist auch verkleinert zu groß".into()); }
    Ok(("image/jpeg".into(), jpg, size))
}

pub fn from_path(ctx: &egui::Context, path: &Path) -> Result<Attachment, String> {
    let media = media_of(path).ok_or("Kein unterstütztes Bildformat (PNG, JPEG, GIF, WebP)")?;
    let raw = std::fs::read(path).map_err(|e| e.to_string())?;
    let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| "Bild".into());
    let img = image::load_from_memory(&raw).map_err(|e| format!("{name}: {e}"))?;
    let th = thumb(ctx, &img, &name);
    let (media, bytes, size) = fit(img, media, raw)?;
    Ok(Attachment { name, media, bytes: bytes.len(), data: base64::engine::general_purpose::STANDARD.encode(&bytes), size, thumb: Some(th) })
}

/// Bild aus der Zwischenablage (Strg+V), z. B. ein Screenshot.
pub fn from_color_image(ctx: &egui::Context, ci: &egui::ColorImage, n: usize) -> Result<Attachment, String> {
    let [w, h] = ci.resolution();
    let mut rgba = Vec::with_capacity(w * h * 4);
    for c in ci.pixels() { rgba.extend_from_slice(&c.to_srgba_unmultiplied()); }
    let buf = image::RgbaImage::from_raw(w as u32, h as u32, rgba).ok_or("Ungültiges Bild in der Zwischenablage")?;
    let img = image::DynamicImage::ImageRgba8(buf);
    let name = format!("Screenshot {n}.png");
    let th = thumb(ctx, &img, &name);
    let png = encode_png(&img)?;
    let (media, bytes, size) = fit(img, "image/png", png)?;
    Ok(Attachment { name, media, bytes: bytes.len(), data: base64::engine::general_purpose::STANDARD.encode(&bytes), size, thumb: Some(th) })
}

pub fn human_size(b: usize) -> String {
    if b >= 1_000_000 { format!("{:.1} MB", b as f64 / 1_000_000.0) } else { format!("{} KB", (b / 1000).max(1)) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn media_types() {
        assert_eq!(media_of(Path::new("a/B.PNG")), Some("image/png"));
        assert_eq!(media_of(Path::new("x.jpeg")), Some("image/jpeg"));
        assert!(!is_image(Path::new("main.rs")));
    }

    #[test]
    fn large_images_are_scaled_down() {
        let img = image::DynamicImage::ImageRgb8(image::RgbImage::from_pixel(3000, 1000, image::Rgb([200, 100, 50])));
        let raw = encode_png(&img).unwrap();
        let (media, bytes, size) = fit(img, "image/png", raw).unwrap();
        assert_eq!(size, (1568, 523));
        assert_eq!(media, "image/png");
        assert!(bytes.len() <= MAX_RAW);
        // kleine Bilder bleiben unverändert
        let small = image::DynamicImage::ImageRgb8(image::RgbImage::new(10, 10));
        let raw = encode_png(&small).unwrap();
        let len = raw.len();
        assert_eq!(fit(small, "image/png", raw).unwrap().1.len(), len);
    }
}

// change 001 - Bild-Anhaenge aus Datei, Drag und Drop und Zwischenablage, Verkleinern auf 1568 px, Vorschaubilder
