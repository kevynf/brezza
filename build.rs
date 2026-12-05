use std::path::Path;

const APP: &str = "assets/brezza-app.svg";
const SIZES: [u32; 6] = [16, 24, 32, 48, 64, 256];

fn render(source: &str, size: u32) -> resvg::tiny_skia::Pixmap {
    println!("cargo:rerun-if-changed={source}");
    let svg = std::fs::read(source).expect("read icon");
    let tree =
        resvg::usvg::Tree::from_data(&svg, &resvg::usvg::Options::default()).expect("parse icon");
    let mut pixmap = resvg::tiny_skia::Pixmap::new(size, size).expect("pixmap");
    let scale = size as f32 / tree.size().width();
    resvg::render(
        &tree,
        resvg::tiny_skia::Transform::from_scale(scale, scale),
        &mut pixmap.as_mut(),
    );
    pixmap
}

fn write_ico(source: &str, path: &Path, sizes: &[u32]) {
    let pngs: Vec<(u32, Vec<u8>)> = sizes
        .iter()
        .map(|&size| {
            (
                size,
                render(source, size).encode_png().expect("encode icon"),
            )
        })
        .collect();
    let mut ico = vec![0, 0, 1, 0];
    ico.extend((pngs.len() as u16).to_le_bytes());
    let mut offset = 6 + 16 * pngs.len() as u32;
    for (size, png) in &pngs {
        let side = if *size >= 256 { 0 } else { *size as u8 };
        ico.extend([side, side, 0, 0]);
        ico.extend(1u16.to_le_bytes());
        ico.extend(32u16.to_le_bytes());
        ico.extend((png.len() as u32).to_le_bytes());
        ico.extend(offset.to_le_bytes());
        offset += png.len() as u32;
    }
    for (_, png) in &pngs {
        ico.extend(png);
    }
    std::fs::write(path, ico).expect("write icon");
}

fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let out = std::env::var("OUT_DIR").expect("OUT_DIR");
        let out = Path::new(&out);
        let app = out.join("brezza.ico");
        let light = out.join("brezza-mark-black.ico");
        let dark = out.join("brezza-mark-white.ico");
        write_ico(APP, &app, &SIZES);
        write_ico("assets/brezza-mark-black.svg", &light, &[64]);
        write_ico("assets/brezza-mark-white.svg", &dark, &[64]);
        winresource::WindowsResource::new()
            .set_icon(&app.to_string_lossy())
            .set_icon_with_id(&light.to_string_lossy(), "2")
            .set_icon_with_id(&dark.to_string_lossy(), "3")
            .compile()
            .expect("embed app icon");
    }
}
