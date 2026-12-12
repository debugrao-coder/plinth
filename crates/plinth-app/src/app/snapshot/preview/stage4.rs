//! Stage 4 端到端快照测试：
//! 1. 左侧块级手柄悬停、单击选中、Shift 范围扩选、Esc 退出、Backspace 原子删除与单步 Undo；
//! 2. 拖拽带嵌套子项的列表项跨列表重排，自动适配目标列表标记并带子项整体移动 + Undo；
//! 3. 拖拽顶层 Callout 块跨越段落原子重排 + Undo；
//! 4. 空白边距拉框多选多个块，支持整块 Markdown 复制、原子剪切与单步 Undo。

use winit::event::MouseButton;
use winit::keyboard::{Key, NamedKey};
use winit::window::CursorIcon;

use super::*;

fn hover_block_handle(app: &mut App, x: f32, y: f32) {
    app.on_mouse_move(x, y);
    if let Some(since) = app.preview.markdown.blocks.hover_since.as_mut() {
        *since =
            web_time::Instant::now() - crate::app::preview::markdown::block_ops::HANDLE_HOVER_DELAY;
    }
    let _ = app.block_handle_hover_tick(web_time::Instant::now());
    paint(app);
}

#[test]
fn block_handle_hover_click_shift_range_escape_delete_and_undo() {
    let source = "# Heading\n\nFirst paragraph\n\nSecond paragraph\n";
    let (mut app, dir) = live_doc("stage4-handle-select", source);
    settle(&mut app);

    let hits = app.preview.markdown.blocks.hits.clone();
    assert_eq!(hits.len(), 3);

    // 悬停第 2 个块的手柄出现抓取指针，单击选中该块。
    let h1 = hits[1].handle;
    let c1 = (h1.x + h1.w * 0.5, h1.y + h1.h * 0.5);
    hover_block_handle(&mut app, c1.0, c1.1);
    assert_eq!(app.pointer.cursor_icon, CursorIcon::Grab);
    super::click(&mut app, c1);
    paint(&mut app);
    assert_eq!(
        app.active_block_selection().unwrap().ranges,
        vec![hits[1].unit.range.clone()]
    );

    // Shift+单击第 3 个块手柄扩展块级范围选区。
    let h2 = hits[2].handle;
    let c2 = (h2.x + h2.w * 0.5, h2.y + h2.h * 0.5);
    hover_block_handle(&mut app, c2.0, c2.1);
    app.pointer.modifiers = winit::keyboard::ModifiersState::SHIFT;
    super::click(&mut app, c2);
    app.pointer.modifiers = winit::keyboard::ModifiersState::empty();
    paint(&mut app);
    assert_eq!(app.active_block_selection().unwrap().ranges.len(), 2);

    // Esc 退出块选区，文档内容无损。
    let esc = Key::Named(NamedKey::Escape);
    assert!(app.markdown_key(&esc, false));
    assert!(app.active_block_selection().is_none());
    assert_eq!(doc_text(&app), source);

    // 重新选中第 2 个块并按 Backspace 原子删除，单步 Undo 完全还原。
    hover_block_handle(&mut app, c1.0, c1.1);
    super::click(&mut app, c1);
    paint(&mut app);
    let bs = Key::Named(NamedKey::Backspace);
    assert!(app.markdown_key(&bs, false));
    settle(&mut app);
    assert_eq!(doc_text(&app), "# Heading\n\nSecond paragraph\n");

    app.run(plinth_editor::Command::Undo);
    settle(&mut app);
    assert_eq!(doc_text(&app), source);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn block_handle_drag_moves_list_item_with_child_into_asterisk_list() {
    let source = "- A list item\n  - nested child\n\n* target one\n* target two\n";
    let (mut app, dir) = live_doc("stage4-list-drag", source);
    settle(&mut app);

    let hits = app.preview.markdown.blocks.hits.clone();
    // hits[0] = `- A list item\n  - nested child`, hits[1] = `  - nested child`, hits[2] = `* target one`, hits[3] = `* target two`.
    let src_handle = hits[0].handle;
    let sx = src_handle.x + src_handle.w * 0.5;
    let sy = src_handle.y + src_handle.h * 0.5;
    let drop_y = hits[3].rect.bottom();

    hover_block_handle(&mut app, sx, sy);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_move(sx, sy + 12.0);
    app.on_mouse_move(sx, drop_y);
    paint(&mut app);
    assert_eq!(app.pointer.cursor_icon, CursorIcon::Grabbing);
    app.on_mouse_up(MouseButton::Left);
    settle(&mut app);

    assert_eq!(
        doc_text(&app),
        "* target one\n* target two\n* A list item\n  - nested child\n"
    );

    // 单步 Undo 完整回到原文档（含原始列表标记）。
    app.run(plinth_editor::Command::Undo);
    settle(&mut app);
    assert_eq!(doc_text(&app), source);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn block_handle_drag_reorders_callout_and_paragraph_atomically() {
    let source = "# Title\n\nMiddle paragraph\n\n> [!TIP]\n> Callout moves as one block.\n";
    let (mut app, dir) = live_doc("stage4-callout-drag", source);
    settle(&mut app);

    let hits = app.preview.markdown.blocks.hits.clone();
    assert_eq!(hits.len(), 3);
    let src_handle = hits[2].handle;
    let sx = src_handle.x + src_handle.w * 0.5;
    let sy = src_handle.y + src_handle.h * 0.5;
    let target_y = hits[0].rect.y;

    hover_block_handle(&mut app, sx, sy);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_move(sx, sy - 10.0);
    app.on_mouse_move(sx, target_y);
    paint(&mut app);
    app.on_mouse_up(MouseButton::Left);
    settle(&mut app);

    assert_eq!(
        doc_text(&app),
        "> [!TIP]\n> Callout moves as one block.\n\n# Title\n\nMiddle paragraph\n"
    );

    app.run(plinth_editor::Command::Undo);
    settle(&mut app);
    assert_eq!(doc_text(&app), source);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn margin_marquee_selects_multiple_blocks_for_copy_cut_and_undo() {
    let source = "Alpha\n\nBeta\n\nGamma\n";
    let (mut app, dir) = live_doc("stage4-margin-marquee", source);
    settle(&mut app);

    let hits = app.preview.markdown.blocks.hits.clone();
    assert_eq!(hits.len(), 3);
    let (body_left, body_right) = app.preview.markdown.blocks.body_x.unwrap();
    let area = app.preview.markdown.area;
    let margin_x = if body_left - area.x > 16.0 {
        area.x + 6.0
    } else {
        (body_right + 16.0).min(area.right() - 10.0)
    };
    let y0 = hits[0].rect.y + 2.0;
    let y1 = hits[1].rect.bottom() - 2.0;

    app.on_mouse_move(margin_x, y0);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_move(margin_x, y0 + 12.0);
    app.on_mouse_move(margin_x + 40.0, y1);
    paint(&mut app);
    app.on_mouse_up(MouseButton::Left);
    paint(&mut app);

    let sel = app
        .active_block_selection()
        .expect("marquee selected blocks");
    assert_eq!(sel.ranges.len(), 2);

    // 复制原始 Markdown。
    app.copy(false);
    assert_eq!(app.clipboard.text().as_deref(), Some("Alpha\n\nBeta"));

    // 剪切整段块选区并支持单步 Undo 还原。
    app.copy(true);
    settle(&mut app);
    assert_eq!(app.clipboard.text().as_deref(), Some("Alpha\n\nBeta"));
    assert_eq!(doc_text(&app), "Gamma\n");

    app.run(plinth_editor::Command::Undo);
    settle(&mut app);
    assert_eq!(doc_text(&app), source);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn m7_4_cross_list_quote_paragraph_selection_replace_and_single_undo() {
    let source = "1. Alpha\n2. Beta\n\n> Quoted line\n\n3. Gamma\n4. Delta\n";
    let (mut app, dir) = live_doc("m7-4-cross-structure", source);
    settle(&mut app);

    let from = source.find("Beta").unwrap();
    let to = source.find("Quoted line").unwrap() + "Quoted line".len();
    let (from_char, to_char) = {
        let doc = app.editor.active().unwrap();
        let rope = doc.text().rope().unwrap();
        (rope.byte_to_char(from), rope.byte_to_char(to))
    };
    app.editor.active_mut().unwrap().selection = plinth_core::Selection::new(from_char, to_char);
    paint(&mut app);

    app.copy(false);
    assert!(
        app.clipboard
            .text()
            .as_deref()
            .is_some_and(|s| s.contains("Beta"))
    );

    app.run(plinth_editor::Command::Backspace { word: false });
    settle(&mut app);
    let after_del = doc_text(&app);
    assert!(after_del.contains("1. Alpha"), "{after_del}");
    assert!(after_del.contains("2. Gamma"), "{after_del}");
    assert!(after_del.contains("3. Delta"), "{after_del}");
    assert!(!after_del.contains("Quoted line"), "{after_del}");

    app.run(plinth_editor::Command::Undo);
    settle(&mut app);
    assert_eq!(doc_text(&app), source);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn block_selection_does_not_reveal_list_marker_and_frontmatter_hides_caret() {
    use plinth_preview::markdown::properties::PROPERTY;

    let source = "---\ntitle: Demo\nreviewed: false\n---\n\n1. First item\n2. **Bold item**\n";
    let (mut app, dir) = live_doc("stage4-caret-and-list-reveal", source);
    settle(&mut app);

    // 1. 光标位于 Frontmatter 内部（字节 0）点击布尔开关时，不得在 `v 属性` 处残留竖线光标。
    app.focus = crate::app::Focus::Editor;
    app.editor.active_mut().unwrap().selection = plinth_core::Selection::point(0);
    app.ime.cursor = None;
    let bool_idx = app
        .hits
        .markdown_links
        .iter()
        .position(|(_, url)| url == &format!("{PROPERTY}1"))
        .unwrap();
    let r = app.hits.markdown_links[bool_idx].0;
    super::click(&mut app, (r.x + r.w * 0.5, r.y + r.h * 0.5));
    paint(&mut app);
    assert!(doc_text(&app).contains("reviewed: true"));
    assert!(
        app.ime.cursor.is_none(),
        "光标在 Frontmatter 内时不应对着属性表头绘制竖线光标: {:?}",
        app.ime.cursor
    );

    // 2. 通过左侧块句柄选中 `2. **Bold item**` 时，不得展开 `2. ` 或 `**` 原文造成 `2. 2.` 重复。
    let hits = app.preview.markdown.blocks.hits.clone();
    assert!(hits.len() >= 2);
    let second = &hits[1];
    let c = (
        second.handle.x + second.handle.w * 0.5,
        second.handle.y + second.handle.h * 0.5,
    );
    hover_block_handle(&mut app, c.0, c.1);
    super::click(&mut app, c);
    paint(&mut app);

    assert!(app.active_block_selection().is_some());
    assert!(app.ime.cursor.is_none());
    let rendered = app.preview.markdown.full_text().unwrap();
    assert!(
        !rendered.contains("2. 2.") && !rendered.contains("**Bold item**"),
        "选中有序列表块时不得展开原始语法或重复编号: {rendered:?}"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn block_drag_back_to_origin_and_escape_cancel_leave_doc_unchanged() {
    let source = "# 思考·健康\n\n- 关于健康的项\n\n## 思考·心理\n\n- 为什么总是关注他人反馈\n- 什么是安全感\n";
    let (mut app, dir) = live_doc("stage4-return-to-origin", source);
    settle(&mut app);

    let hits = app.preview.markdown.blocks.hits.clone();
    // hits[0]=# 思考·健康, hits[1]=- 关于..., hits[2]=## 思考·心理, hits[3]=- 为什么..., hits[4]=- 什么是...
    assert_eq!(hits.len(), 5);
    let heading = &hits[2];
    let sx = heading.handle.x + heading.handle.w * 0.5;
    let sy = heading.handle.y + heading.handle.h * 0.5;

    // 1. 开始拖拽 `## 思考·心理` 向下越过第二个列表 -> 出现有效落点线。
    hover_block_handle(&mut app, sx, sy);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_move(sx, hits[4].rect.bottom() + 4.0);
    paint(&mut app);
    assert!(
        app.preview
            .markdown
            .blocks
            .drag
            .as_ref()
            .and_then(|d| d.drop.as_ref())
            .is_some(),
        "拖过下方列表后应存在目标落点线"
    );

    // 2. 拖回 `## 思考·心理` 自身范围，或下方列表顶边缘（原位邻接边界）-> 落点线消失 (`None`)。
    app.on_mouse_move(sx, heading.rect.y + heading.rect.h * 0.5);
    paint(&mut app);
    assert!(
        app.preview
            .markdown
            .blocks
            .drag
            .as_ref()
            .and_then(|d| d.drop.as_ref())
            .is_none(),
        "回到原块中心必须清除落点线以允许原位撤销拖拽"
    );
    app.on_mouse_move(sx, hits[3].rect.y - 1.0);
    paint(&mut app);
    assert!(
        app.preview
            .markdown
            .blocks
            .drag
            .as_ref()
            .and_then(|d| d.drop.as_ref())
            .is_none(),
        "回到原块底边与紧邻列表顶部间隙应识别为无操作（不产生落点）"
    );

    // 松开鼠标后原文完全不变。
    app.on_mouse_up(MouseButton::Left);
    settle(&mut app);
    assert_eq!(doc_text(&app), source);

    // 3. 拖拽到有效目标中途按 Esc 取消：状态清空，松开鼠标后原文无损。
    let hits = app.preview.markdown.blocks.hits.clone();
    let heading = &hits[2];
    let sx = heading.handle.x + heading.handle.w * 0.5;
    let sy = heading.handle.y + heading.handle.h * 0.5;
    hover_block_handle(&mut app, sx, sy);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_move(sx, hits[4].rect.bottom() + 4.0);
    paint(&mut app);
    assert!(
        app.preview
            .markdown
            .blocks
            .drag
            .as_ref()
            .and_then(|d| d.drop.as_ref())
            .is_some()
    );
    assert!(app.cancel_block_drag());
    assert!(app.preview.markdown.blocks.drag.is_none());
    app.on_mouse_up(MouseButton::Left);
    settle(&mut app);
    assert_eq!(doc_text(&app), source);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn dragging_heading_near_list_never_converts_it_to_list_item() {
    let source = "# 思考·健康\n\n- 关于健康的项\n\n## 思考·心理\n\n- 为什么总是关注他人反馈\n- 什么是安全感\n";
    let (mut app, dir) = live_doc("stage4-heading-keeps-heading", source);
    settle(&mut app);

    let hits = app.preview.markdown.blocks.hits.clone();
    let heading = &hits[2];
    let sx = heading.handle.x + heading.handle.w * 0.5;
    let sy = heading.handle.y + heading.handle.h * 0.5;

    hover_block_handle(&mut app, sx, sy);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_move(sx, sy + 12.0);
    app.on_mouse_move(sx, hits[4].rect.bottom() + 6.0);
    paint(&mut app);
    app.on_mouse_up(MouseButton::Left);
    settle(&mut app);

    let after = doc_text(&app);
    assert!(
        !after.contains("- ## 思考·心理"),
        "标题不得被误转成列表项: {after:?}"
    );
    assert!(after.trim_end().ends_with("## 思考·心理"), "{after:?}");

    app.run(plinth_editor::Command::Undo);
    settle(&mut app);
    assert_eq!(doc_text(&app), source);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn multi_block_drag_back_to_origin_is_noop() {
    let source = "Alpha\n\nBeta\n\nGamma\n";
    let (mut app, dir) = live_doc("stage4-multi-noop", source);
    settle(&mut app);

    let hits = app.preview.markdown.blocks.hits.clone();
    assert_eq!(hits.len(), 3);
    // 框选/多选 Alpha 与 Beta。
    let c0 = (
        hits[0].handle.x + hits[0].handle.w * 0.5,
        hits[0].handle.y + hits[0].handle.h * 0.5,
    );
    let c1 = (
        hits[1].handle.x + hits[1].handle.w * 0.5,
        hits[1].handle.y + hits[1].handle.h * 0.5,
    );
    hover_block_handle(&mut app, c0.0, c0.1);
    super::click(&mut app, c0);
    app.pointer.modifiers = winit::keyboard::ModifiersState::SHIFT;
    hover_block_handle(&mut app, c1.0, c1.1);
    super::click(&mut app, c1);
    app.pointer.modifiers = winit::keyboard::ModifiersState::empty();
    paint(&mut app);
    assert_eq!(app.active_block_selection().unwrap().ranges.len(), 2);

    // 拖到 Gamma 下方后再拖回 Beta 本体范围：落点应清空，松手无损。
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_move(c1.0, hits[2].rect.bottom() + 6.0);
    paint(&mut app);
    assert!(
        app.preview
            .markdown
            .blocks
            .drag
            .as_ref()
            .and_then(|d| d.drop.as_ref())
            .is_some()
    );
    app.on_mouse_move(c1.0, hits[1].rect.y + hits[1].rect.h * 0.5);
    paint(&mut app);
    assert!(
        app.preview
            .markdown
            .blocks
            .drag
            .as_ref()
            .and_then(|d| d.drop.as_ref())
            .is_none(),
        "多块连拖回到所选块范围内应取消落点"
    );
    app.on_mouse_up(MouseButton::Left);
    settle(&mut app);
    assert_eq!(doc_text(&app), source);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn block_drag_opens_slot_shifts_siblings_and_glides_on_drop() {
    let source = "- First item\n- Second item with a longer paragraph\n- Third item\n";
    let (mut app, dir) = live_doc("stage4-spring-list-drag", source);
    app.config.ui_animations = Some(true);
    settle(&mut app);

    let hits = app.preview.markdown.blocks.hits.clone();
    assert_eq!(hits.len(), 3);
    let first = &hits[0];
    let second = &hits[1];
    let sx = first.handle.x + first.handle.w * 0.5;
    let sy = first.handle.y + first.handle.h * 0.5;

    hover_block_handle(&mut app, sx, sy);
    app.on_mouse_down(MouseButton::Left);
    // 向下跨过第二条列表项。
    app.on_mouse_move(sx, sy + 10.0);
    app.on_mouse_move(sx, second.rect.bottom() + 4.0);
    paint(&mut app);

    {
        let fx = &app.preview.markdown.blocks.fx;
        let drag = app.preview.markdown.blocks.drag.as_ref().unwrap();
        assert!(drag.dragging);
        assert!(drag.drop.is_some());
        assert!(fx.slot_rect().is_some(), "应打开等高占位槽");
        assert!(fx.card_rect.is_some(), "应绘制跟手悬浮卡片");
        let shift_second = fx
            .shifts
            .get(&second.unit.range)
            .expect("中间列表项应产生让位弹簧");
        assert!(
            shift_second.target < -5.0,
            "向下跨越时中间项目标偏移应为负值: {}",
            shift_second.target
        );
        let (hidden, _) = fx.unit_paint_state(Some(drag), &first.unit.range);
        assert!(hidden, "被拖拽项原位应隐藏");
    }

    // 松开后应立即启动松手接力滑行并完成文档移动（且不再重复触发整篇 slide）。
    app.on_mouse_up(MouseButton::Left);
    assert!(
        app.preview.markdown.blocks.fx.drop_glide.is_some(),
        "松手后应触发接力滑行"
    );
    paint(&mut app);
    settle(&mut app);
    assert_eq!(
        doc_text(&app),
        "- Second item with a longer paragraph\n- First item\n- Third item\n"
    );

    // 向上拖拽顶层块应使中间块产生正向让位偏移；Esc 取消则清空 fx。
    let top_src = "Alpha\n\nBeta\n\nGamma\n";
    let (mut app2, dir2) = live_doc("stage4-spring-top-up", top_src);
    app2.config.ui_animations = Some(true);
    settle(&mut app2);

    let hits2 = app2.preview.markdown.blocks.hits.clone();
    assert_eq!(hits2.len(), 3);
    let gamma = &hits2[2];
    let beta = &hits2[1];
    let alpha = &hits2[0];
    let gx = gamma.handle.x + gamma.handle.w * 0.5;
    let gy = gamma.handle.y + gamma.handle.h * 0.5;

    hover_block_handle(&mut app2, gx, gy);
    app2.on_mouse_down(MouseButton::Left);
    app2.on_mouse_move(gx, gy - 10.0);
    app2.on_mouse_move(gx, alpha.rect.y);
    paint(&mut app2);

    {
        let fx2 = &app2.preview.markdown.blocks.fx;
        let shift_beta = fx2.shifts.get(&beta.unit.range).expect("Beta 应向下让位");
        assert!(
            shift_beta.target > 5.0,
            "向上跨越时中间块目标偏移应为正值: {}",
            shift_beta.target
        );
    }

    assert!(app2.cancel_block_drag());
    assert!(app2.preview.markdown.blocks.fx.slot_rect().is_none());
    assert!(app2.preview.markdown.blocks.fx.shifts.is_empty());

    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&dir2);
}

#[test]
fn narrow_window_keeps_kagami_handle_visible_and_click_does_not_open_menu() {
    let (mut app, dir) = live_doc("narrow-kagami-handle", "# Title\n\nAlpha paragraph\n");
    app.frame.renderer = Some(Renderer::offscreen_with_glyphs(
        480.0,
        640.0,
        SCALE,
        app.palette.frame_bg,
        shared_default_glyphs(),
    ));
    app.relayout();
    app.clamp_scroll();
    paint(&mut app);

    let area = app.preview.markdown.area;
    let hits = &app.preview.markdown.blocks.hits;
    assert_eq!(hits.len(), 2);
    let alpha = hits[1].clone();
    assert!(
        alpha.handle.x >= area.x,
        "handle must remain inside narrow preview area: {:?} vs {:?}",
        alpha.handle,
        area
    );

    let hx = alpha.handle.x + alpha.handle.w / 2.0;
    let hy = alpha.handle.y + alpha.handle.h / 2.0;
    hover_block_handle(&mut app, hx, hy);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_up(MouseButton::Left);
    paint(&mut app);

    assert!(
        app.popup().is_none(),
        "clicking block handle should not open a conversion popup"
    );
    assert_eq!(
        app.active_block_selection().unwrap().ranges,
        vec![alpha.unit.range]
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn second_click_on_same_block_handle_toggles_selection_off() {
    let source = "# Title\n\nAlpha\n\nBeta\n";
    let (mut app, dir) = live_doc("stage4-handle-toggle-close", source);
    settle(&mut app);

    let hits = app.preview.markdown.blocks.hits.clone();
    assert_eq!(hits.len(), 3);
    let h1 = hits[1].handle;
    let c1 = (h1.x + h1.w * 0.5, h1.y + h1.h * 0.5);
    let h2 = hits[2].handle;
    let c2 = (h2.x + h2.w * 0.5, h2.y + h2.h * 0.5);

    // 首次点击选中第 1 块，且不弹出转换菜单。
    hover_block_handle(&mut app, c1.0, c1.1);
    super::click(&mut app, c1);
    paint(&mut app);
    assert!(app.popup().is_none());
    assert_eq!(
        app.active_block_selection().unwrap().ranges,
        vec![hits[1].unit.range.clone()]
    );

    // 二次点击同一手柄应取消选中。
    super::click(&mut app, c1);
    paint(&mut app);
    assert!(app.popup().is_none());
    assert!(
        app.active_block_selection().is_none(),
        "second click on same handle should clear block selection"
    );

    // 第三次点击同一手柄可重新选中。
    super::click(&mut app, c1);
    paint(&mut app);
    assert_eq!(
        app.active_block_selection().unwrap().ranges,
        vec![hits[1].unit.range.clone()]
    );

    // 直接点击另一个块的手柄，应切换选区到新块。
    hover_block_handle(&mut app, c2.0, c2.1);
    super::click(&mut app, c2);
    paint(&mut app);
    assert!(app.popup().is_none());
    assert_eq!(
        app.active_block_selection().unwrap().ranges,
        vec![hits[2].unit.range.clone()]
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn block_handle_reveals_only_on_drag_zone_hover_with_animation() {
    let source = "# Title\n\nLine 1  \nLine 2  \nLine 3\n";
    let (mut app, dir) = live_doc("stage4-handle-hover-reveal", source);
    app.config.ui_animations = Some(true);
    settle(&mut app);

    let hits = app.preview.markdown.blocks.hits.clone();
    assert_eq!(hits.len(), 2);
    let para = &hits[1];

    // 悬停正文内部：不显示左侧拖拽条，也不产生悬停伸展动画。
    app.on_mouse_move(para.rect.x + 20.0, para.rect.y + 8.0);
    paint(&mut app);
    assert!(!app.preview.markdown.blocks.hover_on_handle);
    assert_eq!(
        app.preview
            .markdown
            .blocks
            .fx
            .handle_reveal(&para.unit.range),
        0.0
    );

    // 悬停热区整体左移：紧挨正文左侧 4px 不触发手柄，热区左边缘明显延伸至视觉竖条左侧。
    assert!(
        para.handle.right() <= para.rect.x - 6.0,
        "handle hit zone must stay clear of text edge: {:?} vs {:?}",
        para.handle,
        para.rect
    );
    assert!(
        para.handle.x < para.bar_x - 4.0,
        "handle hit zone should extend left of visual bar: {:?} vs bar_x={}",
        para.handle,
        para.bar_x
    );
    app.on_mouse_move(para.rect.x - 4.0, para.rect.y + 8.0);
    paint(&mut app);
    assert!(!app.preview.markdown.blocks.hover_on_handle);

    // 刚移入左侧拖拽热区（未满悬停延迟）：记录 hover_on_handle，但尚未显示竖条或切换抓取光标；此时快速点击不应误选块。
    let hx = para.handle.x + 2.0;
    let hy = para.rect.bottom() - 4.0;
    app.on_mouse_move(hx, hy);
    paint(&mut app);
    assert!(app.preview.markdown.blocks.hover_on_handle);
    assert!(!app.preview.markdown.blocks.handle_hover_ready());
    assert_ne!(app.pointer.cursor_icon, CursorIcon::Grab);
    assert_eq!(
        app.preview
            .markdown
            .blocks
            .fx
            .handle_reveal(&para.unit.range),
        0.0
    );
    super::click(&mut app, (hx, hy));
    paint(&mut app);
    assert!(
        app.active_block_selection().is_none(),
        "quick click before hover delay should not select block"
    );

    // 悬停满延迟后：立刻激活句柄与抓取光标，并从 0 开始平滑向下伸展。
    hover_block_handle(&mut app, hx, hy);
    assert!(app.preview.markdown.blocks.handle_hover_ready());
    assert_eq!(app.pointer.cursor_icon, CursorIcon::Grab);
    let reveal = app
        .preview
        .markdown
        .blocks
        .fx
        .handle_reveal(&para.unit.range);
    assert!(
        0.0 < reveal && reveal < 1.0,
        "expected partial grow from zero, got: {reveal}"
    );
    assert!(app.preview.markdown.blocks.fx.animating());

    // 移回正文：保持动画态平滑收回。
    app.on_mouse_move(para.rect.x + 20.0, para.rect.y + 8.0);
    paint(&mut app);
    assert!(!app.preview.markdown.blocks.hover_on_handle);
    assert!(app.preview.markdown.blocks.fx.animating());

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn markdown_drag_and_margin_marquee_autoscroll_past_bottom_edge() {
    use std::fmt::Write as _;
    use std::time::Duration;

    let mut source = String::new();
    for i in 0..40 {
        let _ = writeln!(
            source,
            "Paragraph {i} with enough lines to overflow viewport.\n"
        );
    }

    // 1. Live text drag selection auto-scrolls when held below the bottom edge.
    let (mut app, dir) = live_doc("stage4-md-text-autoscroll", &source);
    settle(&mut app);
    let area = app.preview.markdown.area;
    let first = app.preview.markdown.blocks.hits[0].rect;
    app.on_mouse_move(first.x + 12.0, first.y + 8.0);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_move(first.x + 12.0, area.bottom() + 40.0);
    assert!(app.drag_autoscrolling());
    app.pointer.drag_scrolled_at = Some(web_time::Instant::now() - Duration::from_millis(50));
    app.continue_drag_scroll();
    assert!(
        app.preview.markdown.scroll() > 0.0,
        "markdown text drag should autoscroll when held below viewport"
    );
    app.on_mouse_up(MouseButton::Left);
    let _ = std::fs::remove_dir_all(&dir);

    // 2. Margin marquee keeps top blocks selected while auto-scrolling off-screen.
    let (mut app2, dir2) = live_doc("stage4-marquee-autoscroll", &source);
    settle(&mut app2);
    let area2 = app2.preview.markdown.area;
    let (body_left, body_right) = app2.preview.markdown.blocks.body_x.unwrap();
    let margin_x = if body_left - area2.x > 16.0 {
        area2.x + 6.0
    } else {
        (body_right + 16.0).min(area2.right() - 10.0)
    };
    let top_y = app2.preview.markdown.blocks.hits[0].rect.y + 2.0;

    app2.on_mouse_move(margin_x, top_y);
    app2.on_mouse_down(MouseButton::Left);
    app2.on_mouse_move(margin_x + 30.0, top_y + 14.0);
    app2.on_mouse_move(margin_x + 30.0, area2.bottom() + 40.0);
    paint(&mut app2);
    assert!(app2.drag_autoscrolling());

    for _ in 0..8 {
        app2.pointer.drag_scrolled_at = Some(web_time::Instant::now() - Duration::from_millis(50));
        app2.continue_drag_scroll();
        paint(&mut app2);
    }
    assert!(
        app2.preview.markdown.scroll() > 0.0,
        "margin marquee should autoscroll downward"
    );
    let sel = app2
        .active_block_selection()
        .expect("marquee should maintain block selection across scroll");
    assert_eq!(
        sel.ranges.first().map(|r| r.start),
        Some(0),
        "top block scrolled off-screen should remain selected: {:?}",
        sel.ranges
    );
    assert!(
        sel.ranges.len() > 8,
        "marquee should expand to newly scrolled blocks, got {} ranges",
        sel.ranges.len()
    );
    app2.on_mouse_up(MouseButton::Left);
    let _ = std::fs::remove_dir_all(&dir2);
}

#[test]
fn margin_marquee_keeps_multi_item_lists_selected_when_fully_enclosed() {
    let source = "Intro\n\n- Item A\n  - Child A\n- Item B\n- Item C\n\nOutro\n";
    let (mut app, dir) = live_doc("stage4-marquee-enclosed-list", source);
    settle(&mut app);

    let area = app.preview.markdown.area;
    let (body_left, body_right) = app.preview.markdown.blocks.body_x.unwrap();
    let margin_x = if body_left - area.x > 16.0 {
        area.x + 6.0
    } else {
        (body_right + 16.0).min(area.right() - 10.0)
    };
    let hits = app.preview.markdown.blocks.hits.clone();
    let top_y = hits.first().unwrap().rect.y + 2.0;
    let bottom_y = hits.last().unwrap().rect.bottom() + 10.0;

    app.on_mouse_move(margin_x, top_y);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_move(margin_x + 30.0, top_y + 12.0);
    app.on_mouse_move(margin_x + 30.0, bottom_y);
    paint(&mut app);

    let sel = app
        .active_block_selection()
        .expect("marquee should select all enclosed blocks");
    for hit in hits.iter().filter(|h| h.unit.list_depth == 0) {
        assert!(
            sel.contains(&hit.unit.range),
            "enclosed unit {:?} missing from selection {:?}",
            hit.unit.range,
            sel.ranges
        );
    }

    app.on_mouse_up(MouseButton::Left);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn vertical_spacing_and_selection_boxes_follow_uniform_rhythm() {
    let source = concat!(
        "Paragraph one.\n\n",
        "Paragraph two.\n\n",
        "- List item one\n",
        "- [x] Task item\n  > holding a quote.\n",
        "- [ ] Another task\n\n",
        "+ Plus list item\n\n",
        "> Top quote\n\n",
        "> [!TIP]\n> Callout body\n\n",
        "| Col | Val |\n| --- | --- |\n| a | b |\n\n",
        "```js\nlet x = 1;\n```\n\n",
        "## Section heading\n\n",
        "After heading.\n\n",
        "---\n\n",
        "After rule.\n",
    );
    let (mut app, dir) = live_doc("stage4-vertical-rhythm", source);
    settle(&mut app);

    let hits = &app.preview.markdown.blocks.hits;
    let find_hit = |needle: &str| {
        hits.iter()
            .find(|h| h.unit.list_depth == 0 && source[h.unit.range.clone()].contains(needle))
            .unwrap_or_else(|| panic!("missing block hit for {needle:?}"))
            .clone()
    };

    let p1 = find_hit("Paragraph one");
    let p2 = find_hit("Paragraph two");
    let li1 = find_hit("List item one");
    let task_quote = find_hit("holding a quote");
    let task2 = find_hit("Another task");
    let plus_li = find_hit("Plus list item");
    let quote = find_hit("Top quote");
    let heading = find_hit("Section heading");
    let code = find_hit("let x = 1");

    assert!(
        (p1.rect.h - li1.rect.h).abs() < 0.5,
        "single-line list item ({}) should match single-line paragraph height ({})",
        li1.rect.h,
        p1.rect.h
    );
    assert!(
        task_quote.rect.h > li1.rect.h + 10.0,
        "list item containing nested quote ({}) should expand past single-line item ({})",
        task_quote.rect.h,
        li1.rect.h
    );

    let gap =
        |a: &crate::app::preview::markdown::block_ops::BlockHit,
         b: &crate::app::preview::markdown::block_ops::BlockHit| b.rect.y - a.rect.bottom();

    for (name, g) in [
        ("para->para", gap(&p1, &p2)),
        ("para->list", gap(&p2, &li1)),
        ("list->separate_plus_list", gap(&task2, &plus_li)),
        ("list->quote", gap(&plus_li, &quote)),
    ] {
        assert!(
            g - 5.0 >= 1.5,
            "selection boxes overlap for {name}: gap={g}"
        );
    }
    for (name, g) in [
        ("list->list_with_quote", gap(&li1, &task_quote)),
        ("list_with_quote->task", gap(&task_quote, &task2)),
    ] {
        assert!(g > 0.0, "expected positive gap for {name}, got {g}");
    }

    let heading_top_gap = gap(&code, &heading);
    assert!(
        heading_top_gap >= 16.0 && heading_top_gap > gap(&p1, &p2) + 6.0,
        "heading should retain a distinct section break above it, got {heading_top_gap}"
    );

    let _ = std::fs::remove_dir_all(&dir);
}
