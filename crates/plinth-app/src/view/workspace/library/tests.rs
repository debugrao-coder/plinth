use super::*;

#[test]
fn image_filename_stays_at_the_bottom_when_preview_arrives() {
    let p = Palette::for_dark(false);
    let area = Rect::new(0.0, 0.0, 200.0, 240.0);
    let capture = |preview| {
        let mut renderer =
            plinth_render::Renderer::offscreen(area.w, area.h, 1.0, p.editor_bg, None, None)
                .unwrap();
        renderer.draw(|frame| {
            frame.rect(area, p.editor_bg);
            let brush = CardBrush {
                p,
                clip: area,
                shadow_clip: area,
                hot: false,
            };
            brush.attachment(
                frame,
                area,
                "01.webp",
                AttachmentKind::Raster,
                preview,
                false,
            );
        });
        let image = renderer.image().unwrap();
        let title_row = (image.width * 205) as usize;
        (
            image.pixels[..title_row].to_vec(),
            image.pixels[title_row..].to_vec(),
        )
    };
    let image = AttachmentPreview::Image(plinth_preview::image::Pixels {
        width: 2,
        height: 2,
        rgba: [210, 20, 20, 255].repeat(4),
    });
    let (empty_preview, waiting_title) = capture(None);
    let (loaded_preview, loaded_title) = capture(Some(&image));
    assert!(empty_preview.iter().all(|pixel| *pixel == empty_preview[0]));
    assert!(empty_preview != loaded_preview);
    assert!(waiting_title.iter().any(|pixel| *pixel != empty_preview[0]));
    assert!(
        waiting_title == loaded_title,
        "the preview must not move the filename"
    );
}
