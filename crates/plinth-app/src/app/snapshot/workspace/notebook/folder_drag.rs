use super::*;

#[test]
fn notebook_folder_icon_fades_into_chevron_on_hover_and_toggles_smoothly() {
    let (mut app, root) = note_app("minc-folder-hover-fade");
    let folder = root.join("Recipes");
    let mint = root.join("薄荷.md");
    app.open_path(&mint);
    paint(&mut app);

    let row = row_of(&app, "Recipes");
    let at = tree_row_center(&app, row);
    assert_eq!(app.panels.tree.fx.row_hover(&folder), 0.0);

    app.on_mouse_move(at.0, at.1);
    paint(&mut app);
    assert!(
        app.panels.tree.fx.row_hover(&folder) > 0.0,
        "hovering folder row fades the single icon toward chevron"
    );

    // Clicking the icon slot toggles expansion while keeping the open note active.
    let icon_x =
        crate::layout::tree_indent_x(app.layout.tree.x, app.tree_depth_offset(), 0.0) + 4.0;
    click(&mut app, (icon_x, at.1));
    paint(&mut app);
    assert!(app.editor.workspace.as_ref().unwrap().rows()[row].expanded);
    assert!(!app.library_shown());
    assert_eq!(app.editor.active().unwrap().path.as_ref(), Some(&mint));

    // Clicking away clears hot hover fade cleanly.
    app.on_mouse_move(
        app.layout.editor.x + app.layout.editor.w * 0.5,
        app.layout.editor.y + app.layout.editor.h * 0.5,
    );
    for _ in 0..4 {
        paint(&mut app);
    }

    std::fs::remove_dir_all(root.parent().unwrap()).unwrap();
}

#[test]
fn notebook_sidebar_drag_reorders_without_prompt_and_syncs_library() {
    let (mut app, root) = note_app("minc-sidebar-reorder");
    paint(&mut app);

    let recipes_row = row_of(&app, "Recipes");
    let mint_row = row_of(&app, "薄荷.md");
    let from = tree_row_center(&app, mint_row);
    let mut top = tree_row_center(&app, recipes_row);
    top.1 -= app.tree_row_height() * 0.35;

    app.on_mouse_move(from.0, from.1);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_move(top.0 + 4.0, top.1);
    assert!(app.tree_dragging().is_some());
    assert!(
        app.panels
            .tree
            .drag
            .as_ref()
            .is_some_and(|d| d.reorder.is_some()),
        "dragging in same dir in notebook mode should aim reorder slot"
    );

    app.on_mouse_up(MouseButton::Left);
    paint(&mut app);

    assert!(
        app.overlays.alert.is_none(),
        "same-dir reorder has no confirmation"
    );
    assert!(app.panels.sidebar.manual_sort);
    let saved = app
        .panels
        .sidebar
        .manual_orders
        .get(&root)
        .expect("manual order recorded for root");
    let pos_mint = saved.iter().position(|n| n == "薄荷.md").unwrap();
    let pos_recipes = saved.iter().position(|n| n == "Recipes").unwrap();
    assert!(
        pos_mint < pos_recipes,
        "薄荷.md should now precede Recipes: {saved:?}"
    );

    let mint_path = root.join("薄荷.md");
    let recipes_path = root.join("Recipes");
    let card_pos_mint = app
        .library
        .cards
        .iter()
        .position(|c| c.path == mint_path)
        .unwrap();
    let card_pos_recipes = app
        .library
        .cards
        .iter()
        .position(|c| c.path == recipes_path)
        .unwrap();
    assert!(card_pos_mint < card_pos_recipes);

    // Pressing Escape during a sidebar drag cancels without modifying order.
    let before_order = saved.clone();
    let config_row = row_of(&app, "config.txt");
    let c_from = tree_row_center(&app, config_row);
    app.on_mouse_move(c_from.0, c_from.1);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_move(c_from.0 + 12.0, c_from.1 - 32.0);
    assert!(app.tree_dragging().is_some());
    app.on_key_press(
        &crate::app::input::keyboard::KeyPress {
            state: winit::event::ElementState::Pressed,
            logical_key: winit::keyboard::Key::Named(winit::keyboard::NamedKey::Escape),
            physical_key: winit::keyboard::PhysicalKey::Code(winit::keyboard::KeyCode::Escape),
            location: winit::keyboard::KeyLocation::Standard,
            text: None,
            repeat: false,
        },
        "",
        None,
    );
    assert!(app.tree_dragging().is_none());
    assert_eq!(
        app.panels.sidebar.manual_orders.get(&root),
        Some(&before_order)
    );

    std::fs::remove_dir_all(root.parent().unwrap()).unwrap();
}
