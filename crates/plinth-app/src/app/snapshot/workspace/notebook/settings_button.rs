use super::*;

#[test]
fn top_bar_settings_button_stays_hidden_to_match_winc() {
    use crate::app::workspace::notebook::FOOTER_IDLE_OPACITY;

    let dir = sample_folder("top-bar-settings-btn");
    let note = dir.join("note.md");
    std::fs::write(&note, "# Title\n\n## Section\n").unwrap();

    // 与 Winc 顶栏对齐：设置齿轮不在顶栏常驻，各模式下都隐藏，设置入口走状态栏。
    let mut single = blank_app(false);
    single.panels.sidebar.legacy_chrome = false;
    single.window.controls = true;
    single.open_path(&note);
    single.close_folder();
    paint(&mut single);
    assert!(single.library_root().is_none());
    assert_eq!(single.layout.settings_button.w, 0.0);
    assert!(
        !single
            .caption_controls()
            .contains(&single.layout.settings_button)
    );

    single.show_outline();
    paint(&mut single);
    assert_eq!(single.layout.settings_button.w, 0.0);

    single.set_sidebar(false);
    paint(&mut single);
    assert_eq!(single.layout.settings_button.w, 0.0);

    assert!(single.run_action(crate::keymap::Action::MarkdownFocusMode));
    single.on_mouse_move(single.layout.editor.x + 20.0, single.layout.editor.y + 80.0);
    paint(&mut single);
    assert!(single.focus_chrome_dimmed());
    assert_eq!(single.layout.settings_button.w, 0.0);
    assert!(single.run_action(crate::keymap::Action::MarkdownFocusMode));

    // 有工作区时同样隐藏（大纲/搜索/终端停靠/最大化各场景）。
    let (mut ws, root) = note_app("top-bar-settings-ws");
    ws.window.controls = true;
    ws.open_path(&root.join("薄荷.md"));
    ws.show_outline();
    paint(&mut ws);
    assert_eq!(ws.panels.sidebar.view, SidebarView::Outline);
    assert_eq!(ws.sidebar_footer_opacity(), FOOTER_IDLE_OPACITY);
    assert!(ws.layout.outline.bottom() <= ws.panels.sidebar.navigation.footer.y);
    assert_eq!(ws.layout.settings_button.w, 0.0);

    ws.focus_global_search(false, None);
    paint(&mut ws);
    assert_eq!(ws.panels.sidebar.view, SidebarView::Search);
    assert_eq!(ws.layout.settings_button.w, 0.0);

    ws.config.terminal_enabled = Some(true);
    ws.terminal.open = true;
    ws.terminal
        .tabs
        .push(crate::app::terminal::TermTab::new(1, ws.terminal_size()));
    ws.config.terminal_right = Some(true);
    paint(&mut ws);
    assert_eq!(ws.layout.settings_button.w, 0.0);

    ws.terminal.maximized = true;
    ws.terminal.grow = None;
    paint(&mut ws);
    assert_eq!(ws.layout.settings_button.w, 0.0);

    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(root.parent().unwrap());
}
