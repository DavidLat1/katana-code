//! Build script: embeds the Katana logo as the Windows EXE icon (taskbar, pinned shortcut, Explorer)
//! plus version info. The .ico is drawn from the same code as the window and tray icon.

include!("src/ui/icon_art.rs");

/// ICO with 32-bit BMP images in several sizes.
fn make_ico(sizes: &[u32]) -> Vec<u8> {
    let mut images: Vec<Vec<u8>> = Vec::new();
    for &s in sizes {
        let rgba = icon_rgba(s);
        let mut b = Vec::new();
        // BITMAPINFOHEADER (height counts XOR + AND mask)
        for v in [40u32, s, s * 2] { b.extend_from_slice(&v.to_le_bytes()); }
        b.extend_from_slice(&1u16.to_le_bytes());
        b.extend_from_slice(&32u16.to_le_bytes());
        for _ in 0..6 { b.extend_from_slice(&0u32.to_le_bytes()); }
        // pixels bottom-up, BGRA
        for y in (0..s).rev() {
            for x in 0..s {
                let i = ((y * s + x) * 4) as usize;
                b.extend_from_slice(&[rgba[i + 2], rgba[i + 1], rgba[i], rgba[i + 3]]);
            }
        }
        // AND mask: all zero (alpha channel decides), rows padded to 4 bytes
        let row = (s.div_ceil(32) * 4) as usize;
        b.extend(std::iter::repeat_n(0u8, row * s as usize));
        images.push(b);
    }
    let mut out = Vec::new();
    out.extend_from_slice(&[0, 0, 1, 0]);
    out.extend_from_slice(&(sizes.len() as u16).to_le_bytes());
    let mut offset = 6 + 16 * sizes.len() as u32;
    for (&s, img) in sizes.iter().zip(&images) {
        let d = if s >= 256 { 0 } else { s as u8 };
        out.extend_from_slice(&[d, d, 0, 0]);
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&32u16.to_le_bytes());
        out.extend_from_slice(&(img.len() as u32).to_le_bytes());
        out.extend_from_slice(&offset.to_le_bytes());
        offset += img.len() as u32;
    }
    for img in images { out.extend_from_slice(&img); }
    out
}

fn main() {
    println!("cargo:rerun-if-changed=src/ui/icon_art.rs");
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") { return; }
    let out = std::path::PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("katana.ico");
    std::fs::write(&out, make_ico(&[16, 20, 24, 32, 40, 48, 64, 96, 128, 256])).expect("write ico");
    let mut res = winresource::WindowsResource::new();
    res.set_icon(out.to_str().unwrap());
    res.set("ProductName", "Katana Code");
    res.set("FileDescription", "Katana Code");
    if let Err(e) = res.compile() {
        // Without the resource compiler the app still builds, just without the EXE icon
        println!("cargo:warning=EXE icon not embedded: {e}");
    }
}

// change 001 - EXE-Symbol aus dem Logo fuer Taskleiste, angeheftete Verknuepfung und Explorer, dazu Versionsinfo
