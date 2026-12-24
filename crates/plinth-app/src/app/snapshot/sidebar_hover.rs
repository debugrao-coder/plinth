//! 侧栏自动隐藏与宽屏模式的测试。
//!
//! 自动隐藏开启时侧栏默认收起，鼠标进入编辑区左侧的热区才浮在正文之上滑出，移开后延后收回；
//! 点顶栏图标或把焦点放进侧栏的命令则把它钉住。宽屏模式下正文不设宽度上限。

use super::*;

/// 热区内的横坐标：编辑区左边缘之后 8–24 逻辑像素（避开窗口的缩放边框）。
const HOT: f32 = 16.0;

/// 测试底座默认关掉自动隐藏（既有用例按侧栏常驻写的）；这一组在打开目录之前显式打开。
fn autohide_app(path: &Path, dark: bool) -> App {
    let mut app = blank_app(dark);
    app.config.ui_sidebar_hover_reveal = Some(true);
    if !path.is_dir()
        && let Some(parent) = path.parent()
    {
        app.open_path(parent);
    }
    app.open_path(path);
    app
}

#[test]
fn hovering_the_editor_left_band_slides_the_sidebar_over_the_body() {
    let dir = sample_folder("sidebar-hover-reveal");
    let mut app = autohide_app(&dir.join("short.rs"), false);
    app.set_sidebar(false);
    paint(&mut app);
    assert!(!app.sidebar_open());
    assert_eq!(app.layout.editor.x, 0.0);

    // 鼠标进入热区：侧栏滑出并浮在编辑区之上，编辑区左边缘不动，正文不重排。
    app.on_mouse_move(HOT, 400.0);
    paint(&mut app);
    assert!(app.panels.sidebar.hover_reveal);
    assert!(app.sidebar_interactive());
    assert_eq!(app.layout.sidebar.x, 0.0);
    assert_eq!(app.layout.editor.x, 0.0);

    // 窗口的缩放边框那一段不触发：去左边缘调窗口大小时侧栏不会滑出来。
    app.on_mouse_move(2.0, 400.0);
    paint(&mut app);
    assert!(
        app.panels.sidebar.hover_reveal,
        "已滑出时停在缩放边框上不收回"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_sidebar_waits_before_retracting_and_cancels_if_the_pointer_returns() {
    let dir = sample_folder("sidebar-hover-delay");
    let mut app = autohide_app(&dir.join("short.rs"), false);
    app.set_sidebar(false);
    paint(&mut app);

    app.on_mouse_move(HOT, 400.0);
    paint(&mut app);
    assert!(app.panels.sidebar.hover_reveal);

    // 鼠标移出：记下收回期限，不立刻收。
    app.on_mouse_move(900.0, 400.0);
    let until = app
        .panels
        .sidebar
        .hover_release_at
        .expect("移出后应记下收回期限");
    assert!(app.panels.sidebar.hover_reveal, "期限内仍保持滑出");
    assert_eq!(
        app.sidebar_hover_tick(until - Duration::from_millis(1)),
        Some(until)
    );
    assert!(app.panels.sidebar.hover_reveal, "没到期不收回");

    // 期限内鼠标回到侧栏：取消收回。
    app.on_mouse_move(HOT, 400.0);
    assert!(app.panels.sidebar.hover_release_at.is_none());
    assert!(app.panels.sidebar.hover_reveal);

    // 再次移出并等到期：收回。
    app.on_mouse_move(900.0, 400.0);
    let until = app
        .panels
        .sidebar
        .hover_release_at
        .expect("再次移出应记下期限");
    assert_eq!(app.sidebar_hover_tick(until), None);
    assert!(!app.panels.sidebar.hover_reveal);
    assert!(app.layout.sidebar.right() <= 0.0);
    assert_eq!(app.layout.editor.x, 0.0);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_pinned_sidebar_is_not_affected_by_hover_reveal() {
    let dir = sample_folder("sidebar-hover-pinned");
    let mut app = autohide_app(&dir.join("short.rs"), false);
    app.set_sidebar(true);
    paint(&mut app);
    assert!(app.sidebar_open());

    // 钉住时鼠标经过热区不触发滑出，侧栏继续挤压编辑区。
    app.on_mouse_move(HOT, 400.0);
    paint(&mut app);
    assert!(!app.panels.sidebar.hover_reveal);
    assert_eq!(app.layout.editor.x, app.layout.sidebar.right());

    // 取消钉住之后悬停滑出才重新生效。
    app.set_sidebar(false);
    app.on_mouse_move(HOT, 400.0);
    paint(&mut app);
    assert!(app.panels.sidebar.hover_reveal);
    assert_eq!(app.layout.editor.x, 0.0);

    // 光标离开窗口时立刻收起，不留在滑出状态。
    app.cursor_left();
    paint(&mut app);
    assert!(!app.panels.sidebar.hover_reveal);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn focusing_the_sidebar_pins_it() {
    let dir = sample_folder("sidebar-focus-pins");
    let mut app = autohide_app(&dir.join("short.rs"), false);
    app.set_sidebar(false);
    paint(&mut app);
    assert!(!app.sidebar_open());

    // 把焦点放进侧栏的命令钉住侧栏：临时滑出的侧栏随时会收走，没法在里面打字。
    app.run_action(crate::keymap::Action::FocusSidebar);
    paint(&mut app);
    assert!(app.sidebar_open());
    assert!(!app.panels.sidebar.hover_reveal);
    assert_eq!(app.layout.editor.x, app.layout.sidebar.right());

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn opening_a_folder_starts_with_the_sidebar_collapsed() {
    let dir = sample_folder("sidebar-default-collapsed");
    let app = autohide_app(&dir.join("short.rs"), false);
    assert!(!app.sidebar_open());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn turning_auto_hide_off_restores_the_always_open_sidebar() {
    let dir = sample_folder("sidebar-autohide-off");
    let mut app = autohide_app(&dir.join("short.rs"), false);
    paint(&mut app);
    assert!(!app.sidebar_open(), "自动隐藏开启时默认收起");

    // 开着时鼠标进入热区会滑出。
    app.on_mouse_move(HOT, 400.0);
    paint(&mut app);
    assert!(app.panels.sidebar.hover_reveal);

    // 关掉自动隐藏：侧栏常驻，悬停滑出停用。
    app.settings_toggle(crate::layout::Setting::SidebarAutoHide);
    paint(&mut app);
    assert!(app.sidebar_open());
    assert!(!app.panels.sidebar.hover_reveal);

    // 收起后热区不再触发滑出。
    app.set_sidebar(false);
    app.on_mouse_move(HOT, 400.0);
    paint(&mut app);
    assert!(!app.panels.sidebar.hover_reveal);
    assert!(app.layout.sidebar.right() <= 0.0);

    // 打开目录时固定显示，回到旧行为。
    app.open_folder_now(&dir);
    paint(&mut app);
    assert!(app.sidebar_open());

    let _ = std::fs::remove_dir_all(&dir);
}

/// 把主题颜色换算成帧缓冲里的 `0xRRGGBB`。
fn packed(color: plinth_render::Color) -> u32 {
    let channel = |v: f32| (v * 255.0).round() as u32;
    channel(color.r) << 16 | channel(color.g) << 8 | channel(color.b)
}

#[test]
fn the_hovered_sidebar_covers_the_body_underneath_it() {
    let dir = sample_folder("sidebar-hover-covers");
    let mut app = autohide_app(&dir.join("short.rs"), false);
    app.config.light_theme = Some("plinth.day".to_owned());
    app.select_theme(false);
    app.set_sidebar(false);
    paint(&mut app);

    app.on_mouse_move(HOT, 400.0);
    paint(&mut app);
    assert!(app.panels.sidebar.hover_reveal);

    let sidebar_bg = packed(app.palette.sidebar_bg);
    let editor_bg = packed(app.palette.editor_bg);
    assert_ne!(sidebar_bg, editor_bg, "两种底色要能区分开");

    let image = app.frame.renderer.as_ref().unwrap().image().unwrap();
    let width = image.width as usize;
    // 侧栏正文那一块里不能漏出编辑区的底色：浮层不铺底色时整块都是它，正文和文件树的文字
    // 就叠在一起。顶栏那条归标签页，底部的状态栏在浮层之后画，两头都不算侧栏。
    let sidebar = app.layout.sidebar;
    let rows = (crate::theme::TOP_BAR_END * SCALE) as usize..(app.layout.status.y * SCALE) as usize;
    let cols = (sidebar.x * SCALE) as usize..(sidebar.right() * SCALE) as usize;
    let mut leaked = 0;
    let mut covered = 0;
    for row in rows {
        for col in cols.clone() {
            let pixel = image.pixels[row * width + col] & 0xff_ffff;
            if pixel == editor_bg {
                leaked += 1;
            }
            if pixel == sidebar_bg {
                covered += 1;
            }
        }
    }
    assert_eq!(leaked, 0, "浮层侧栏里漏出了 {leaked} 个编辑区底色像素");
    assert!(covered > 0, "浮层侧栏应当铺上自己的底色");

    // 悬停滑出时侧栏铺满整块（含顶栏那条），视图切换图标出现在侧栏底色上，不被标签页遮挡。
    assert!(!app.sidebar_tabs().is_empty());
    app.set_sidebar(true);
    paint(&mut app);
    assert!(!app.sidebar_tabs().is_empty());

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

#[test]
fn web_page_preview_does_not_slide_the_sidebar_over_the_body() {
    let dir = sample_folder("sidebar-hover-html-preview");
    let page = dir.join("page.html");
    std::fs::write(&page, "<!doctype html><p>hello</p>").unwrap();
    let mut app = autohide_app(&page, false);
    app.set_sidebar(false);
    paint(&mut app);

    // 源码视图仍然可以悬停滑出。
    app.on_mouse_move(HOT, 400.0);
    paint(&mut app);
    assert!(app.panels.sidebar.hover_reveal);

    // 切到只看预览：原生 WebView 盖满编辑区，滑出的侧栏要立刻收回，之后进热区也不滑出。
    app.run_action(crate::keymap::Action::TogglePreview);
    paint(&mut app);
    assert!(app.html_preview_full());
    assert!(!app.panels.sidebar.hover_reveal);
    app.on_mouse_move(400.0, 400.0);
    app.on_mouse_move(HOT, 400.0);
    paint(&mut app);
    assert!(!app.panels.sidebar.hover_reveal);

    // 用按钮固定展开侧栏照常可用：网页让到右边，侧栏完整显示。
    app.set_sidebar(true);
    paint(&mut app);
    assert!(app.sidebar_open());
    assert_eq!(app.layout.editor.x, app.layout.sidebar.right());

    // 切回源码后悬停滑出恢复。
    app.set_sidebar(false);
    app.run_action(crate::keymap::Action::TogglePreview);
    paint(&mut app);
    assert!(!app.html_preview_full());
    app.on_mouse_move(400.0, 400.0);
    app.on_mouse_move(HOT, 400.0);
    paint(&mut app);
    assert!(app.panels.sidebar.hover_reveal);

    let _ = std::fs::remove_dir_all(&dir);
}
