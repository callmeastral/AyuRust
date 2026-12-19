//! Regenerate the Windows shell icon from the same Rust drawing as the UI.
//! Run cargo run --example icon from the source root.
use ayurust::ui::widgets::brand_icon;
use image::ImageEncoder;
fn main() -> anyhow::Result<()> {
    let edges = [16usize, 20, 24, 32, 40, 48, 64, 96, 128, 256];
    let mut output = vec![0, 0, 1, 0, edges.len() as u8, 0];
    let mut data = Vec::new();
    for n in edges {
        let image = brand_icon(n);
        let start = data.len();
        image::codecs::png::PngEncoder::new(&mut data).write_image(
            &image.rgba,
            image.width,
            image.height,
            image::ExtendedColorType::Rgba8,
        )?;
        output.extend([n as u8, n as u8, 0, 0, 1, 0, 32, 0]);
        output.extend(((data.len() - start) as u32).to_le_bytes());
        output.extend(((6 + 16 * edges.len() + start) as u32).to_le_bytes());
    }
    output.append(&mut data);
    std::fs::write("assets/AyuRust.ico", &output)?;
    Ok(())
}
