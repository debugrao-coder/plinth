//! HTML 预览与 Plinth 生命周期的连接。

use plinth_core::Lines;
use plinth_editor::{PreviewKind, PreviewMode};
use plinth_i18n::t;
use plinth_render::Rect;

use crate::app::{App, NoticeKind};
use crate::macos::html_preview::{HtmlPage, HtmlPageKey};

impl App {
    /// 把当前 HTML 标签同步到原生 WebView。
    ///
    /// Source 不创建网页；Split 让原文继续在左侧编辑，右侧显示网页；Preview 覆盖整个
    /// 编辑区。网页不能盖住 Plinth 的弹出菜单、表单或警告，也不能在切走后继续接收输入。
    pub(crate) fn sync_html_preview(&mut self) {
        // 只看预览的网页盖满编辑区：悬停滑出的侧栏已被压住，立刻收回去，别在顶栏里留一截深色块。
        if self.html_preview_full() {
            self.hide_sidebar_hover_now();
        }
        let window = self.window.handle.clone();
        let visible = window.is_some()
            && !self.unseen()
            && self.popup().is_none()
            && !self.overlays.picker.open
            && self.overlays.alert.is_none()
            && self.overlays.form_dialog.is_none();

        let page = self.editor.active().and_then(|doc| {
            if doc.preview_kind() != Some(PreviewKind::Html) {
                return None;
            }
            let mode = doc.preview_mode();
            if mode == PreviewMode::Source {
                return None;
            }
            let area = if mode == PreviewMode::Split {
                self.layout.split
            } else {
                self.layout.editor
            };
            let key = HtmlPageKey {
                doc: doc.id,
                revision: doc.revision,
                path: doc.path.clone(),
            };
            let html = (visible && self.preview.html.needs_content(&key))
                .then(|| doc.text().substring(0, usize::MAX));
            let root = doc
                .path
                .as_deref()
                .and_then(std::path::Path::parent)
                .map(std::path::Path::to_path_buf);
            Some((area, HtmlPage { key, root, html }))
        });

        let Some((area, page)) = page else {
            // 预览关掉或换成别的标签：顶栏随之回到主题配色。
            self.html_chrome_bg = None;
            self.preview
                .html
                .sync(window.as_ref(), Rect::default(), false, None, None);
            return;
        };
        let proxy = self.link.proxy.clone();
        if let Some(error) =
            self.preview
                .html
                .sync(window.as_ref(), area, visible, Some(page), proxy)
        {
            self.notify(NoticeKind::Error, t!("preview-html-failed", error = error));
        }
    }
}
