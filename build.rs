use resvg::{tiny_skia, usvg};
use std::{env, error::Error, fs, path::PathBuf};

fn render(tree: &usvg::Tree, size: u32) -> tiny_skia::Pixmap {
    let mut pixmap = tiny_skia::Pixmap::new(size, size).expect("icon dimensions are nonzero");
    let scale = size as f32 / tree.size().width();
    resvg::render(
        tree,
        tiny_skia::Transform::from_scale(scale, scale),
        &mut pixmap.as_mut(),
    );
    pixmap
}

fn main() -> Result<(), Box<dyn Error>> {
    println!("cargo:rerun-if-changed=assets/redis-manager.svg");
    println!("cargo:rerun-if-changed=build.rs");
    let output = PathBuf::from(env::var_os("OUT_DIR").ok_or("OUT_DIR is missing")?);
    let source = fs::read("assets/redis-manager.svg")?;
    let tree = usvg::Tree::from_data(&source, &usvg::Options::default())?;

    // ICO directory entries point to lossless PNG images supported on Windows 10/11.
    let sizes = [16_u32, 20, 24, 32, 40, 48, 64, 128, 256];
    let images: Vec<Vec<u8>> = sizes
        .iter()
        .map(|&size| render(&tree, size).encode_png())
        .collect::<Result<_, _>>()?;
    let mut ico = Vec::new();
    ico.extend_from_slice(&0_u16.to_le_bytes());
    ico.extend_from_slice(&1_u16.to_le_bytes());
    ico.extend_from_slice(&(sizes.len() as u16).to_le_bytes());
    let mut offset = 6 + 16 * sizes.len() as u32;
    for (&size, image) in sizes.iter().zip(&images) {
        let dimension = if size == 256 { 0 } else { size as u8 };
        ico.extend_from_slice(&[dimension, dimension, 0, 0]);
        ico.extend_from_slice(&1_u16.to_le_bytes());
        ico.extend_from_slice(&32_u16.to_le_bytes());
        ico.extend_from_slice(&(image.len() as u32).to_le_bytes());
        ico.extend_from_slice(&offset.to_le_bytes());
        offset += image.len() as u32;
    }
    for image in images {
        ico.extend_from_slice(&image);
    }
    let icon_path = output.join("redis-manager.ico");
    fs::write(&icon_path, ico)?;
    render(&tree, 512).save_png(output.join("redis-manager.png"))?;

    // Iced expects straight RGBA, whereas tiny-skia stores premultiplied RGBA.
    let pixmap = render(&tree, 64);
    let rgba: Vec<u8> = pixmap
        .pixels()
        .iter()
        .flat_map(|pixel| {
            let color = pixel.demultiply();
            [color.red(), color.green(), color.blue(), color.alpha()]
        })
        .collect();
    fs::write(output.join("redis-manager.rgba"), rgba)?;

    if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        winresource::WindowsResource::new()
            .set_icon(icon_path.to_str().ok_or("icon path is not valid UTF-8")?)
            .set("ProductName", "Redis Manager")
            .set("FileDescription", "Redis Manager")
            .set("OriginalFilename", "redis-manager.exe")
            .compile()?;
    }
    Ok(())
}
