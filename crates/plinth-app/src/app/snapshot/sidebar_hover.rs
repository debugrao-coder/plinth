//! 侧栏悬停滑出与宽屏模式的测试：鼠标移到窗口左边缘时侧栏浮在编辑区之上滑出，移开后收回；
//! 宽屏模式下正文不设宽度上限，导出仍按配置的档位排版。

use super::*;

#[test]
fn hovering_the_left_edge_slides_the_sidebar_over_the_editor() {
    let dir = sample_folder("sidebar-hover-reveal");
    let mut app = app_with(&dir.join("short.rs"), false);
    app.set_sidebar(false);
    paint(&mut app);
    assert!(!app.sidebar_open());
    assert_eq!(app.layout.editor.x, 0.0);

    // 鼠标进入左边缘热区：侧栏滑出并浮在编辑区之上，编辑区左边缘不动，正文不重排。
    app.on_mouse_move(1.0, 400.0);
    paint(&mut app);
    assert!(app.panels.sidebar.hover_reveal);
    assert!(app.sidebar_interactive());
    assert_eq!(app.layout.sidebar.x, 0.0);
    assert_eq!(app.layout.editor.x, 0.0);

    // 鼠标移出侧栏：侧栏收回，编辑区仍然不动。
    app.on_mouse_move(900.0, 400.0);
    paint(&mut app);
    assert!(!app.panels.sidebar.hover_reveal);
    assert!(app.layout.sidebar.right() <= 0.0);
    assert_eq!(app.layout.editor.x, 0.0);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_pinned_sidebar_is_not_affected_by_hover_reveal() {
    let dir = sample_folder("sidebar-hover-pinned");
    let mut app = app_with(&dir.join("short.rs"), false);
    paint(&mut app);
    assert!(app.sidebar_open());

    // 固定显示时鼠标经过左边缘不触发滑出，侧栏继续挤压编辑区。
    app.on_mouse_move(1.0, 400.0);
    paint(&mut app);
    assert!(!app.panels.sidebar.hover_reveal);
    assert_eq!(app.layout.editor.x, app.layout.sidebar.right());

    // 收起之后悬停滑出才重新生效。
    app.set_sidebar(false);
    app.on_mouse_move(1.0, 400.0);
    paint(&mut app);
    assert!(app.panels.sidebar.hover_reveal);
    assert_eq!(app.layout.editor.x, 0.0);

    // 光标离开窗口时收起，不留在滑出状态。
    app.cursor_left();
    paint(&mut app);
    assert!(!app.panels.sidebar.hover_reveal);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn hover_reveal_can_be_turned_off() {
    let dir = sample_folder("sidebar-hover-off");
    let mut app = app_with(&dir.join("short.rs"), false);
    app.config.ui_sidebar_hover_reveal = Some(false);
    app.set_sidebar(false);
    paint(&mut app);

    app.on_mouse_move(1.0, 400.0);
    paint(&mut app);
    assert!(!app.panels.sidebar.hover_reveal);
    assert!(app.layout.sidebar.right() <= 0.0);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn wide_mode_drops_the_width_cap_and_export_keeps_the_configured_one() {
    let dir = sample_folder("wide-mode");
    let mut app = app_with(&dir.join("short.rs"), false);
    app.config.markdown_content_width = Some(768);

    // 未开启时正文按配置的上限排版。
    assert!(!app.markdown_wide_mode());
    assert_eq!(app.markdown_content_width(), 768.0);

    // 开启后不设上限，正文铺满可用的编辑区宽度；导出仍按原来的档位。
    app.config.markdown_wide_mode = Some(true);
    assert!(app.markdown_wide_mode());
    assert_eq!(app.markdown_content_width(), f32::MAX);
    assert_eq!(app.markdown_configured_width(), 768.0);

    let _ = std::fs::remove_dir_all(&dir);
}
