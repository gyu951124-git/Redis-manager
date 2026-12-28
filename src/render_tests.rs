use crate::style;
use iced::advanced::{Renderer as _, graphics::Viewport, renderer::Quad};
use iced::{Font, Pixels, Rectangle, Size};

#[test]
fn partial_modal_redraw_does_not_corrupt_unchanged_pixels() {
    let mut renderer = iced::Renderer::new(Font::default(), Pixels(14.0));
    let appearance = style::modal(&style::theme());
    renderer.fill_quad(
        Quad {
            bounds: Rectangle::new(iced::Point::new(40.0, 40.0), Size::new(240.0, 200.0)),
            border: appearance.border,
            shadow: appearance.shadow,
            ..Default::default()
        },
        appearance.background.unwrap(),
    );
    let viewport = Viewport::with_physical_size(Size::new(320, 280), 1.0);
    let mut pixels = tiny_skia::Pixmap::new(320, 280).unwrap();
    let mut mask = tiny_skia::Mask::new(320, 280).unwrap();
    renderer.draw(
        &mut pixels.as_mut(),
        &mut mask,
        &viewport,
        &[Rectangle::with_size(Size::new(320.0, 280.0))],
        style::BG,
    );
    let original = pixels.data().to_vec();
    for _ in 0..3 {
        renderer.draw(
            &mut pixels.as_mut(),
            &mut mask,
            &viewport,
            &[Rectangle::new(
                iced::Point::new(100.0, 100.0),
                Size::new(40.0, 24.0),
            )],
            style::BG,
        );
    }
    let changed = original
        .iter()
        .zip(pixels.data())
        .filter(|(before, after)| before != after)
        .count();
    assert_eq!(
        changed, 0,
        "partial updates must not repaint the modal shadow over unchanged content"
    );
}
