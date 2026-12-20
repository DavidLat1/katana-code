/// App-Symbol als RGBA (Kreis in Akzentfarbe mit hellem Funken), für Fenster und Tray.
#[allow(dead_code)]
pub fn icon_rgba(size: u32) -> Vec<u8> {
    let mut px = vec![0u8; (size * size * 4) as usize];
    let c = size as f32 / 2.0;
    let r = c - 0.5;
    for y in 0..size {
        for x in 0..size {
            let (fx, fy) = (x as f32 + 0.5 - c, y as f32 + 0.5 - c);
            let d = (fx * fx + fy * fy).sqrt();
            // Kantenglättung am Kreisrand
            let a = (r - d + 0.5).clamp(0.0, 1.0);
            if a <= 0.0 { continue; }
            // vierzackiger Funke: |x|^0.5 + |y|^0.5 <= k
            let (nx, ny) = (fx.abs() / c, fy.abs() / c);
            let s = nx.sqrt() + ny.sqrt();
            let spark = ((0.78 - s) * c * 0.9).clamp(0.0, 1.0);
            let (br, bg, bb) = (0xD9u8 as f32, 0x77u8 as f32, 0x57u8 as f32);
            let mix = |base: f32| base + (255.0 - base) * spark;
            let i = ((y * size + x) * 4) as usize;
            px[i] = mix(br) as u8;
            px[i + 1] = mix(bg) as u8;
            px[i + 2] = mix(bb) as u8;
            px[i + 3] = (a * 255.0) as u8;
        }
    }
    px
}
// change 001 - Logo als RGBA, gemeinsam fuer Fenster, Tray und EXE-Symbol
