//! HTML 预览的原生 WKWebView。
//!
//! wry 把 winit 窗口里的 WKWebView 作为子视图嵌入。HTML 原文和相对资源通过
//! `plinth-preview` 自定义协议提供，不把未保存内容先写入临时文件。

use std::borrow::Cow;
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};

use plinth_render::Rect;
use wry::dpi::{LogicalPosition, LogicalSize};
use wry::http::{Request, Response, StatusCode, header};
use wry::{Rect as WebRect, WebView, WebViewBuilder};

const MAIN_FILE: &str = "index.html";
const MAX_ASSET_BYTES: u64 = 64 * 1024 * 1024;

/// 当前 WebView 加载的文档版本；路径也参与判断，避免同名未保存文档串页。
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct HtmlPageKey {
    pub(crate) doc: plinth_editor::DocumentId,
    pub(crate) revision: u64,
    pub(crate) path: Option<PathBuf>,
}

/// 一次需要加载的页面。只有版本变化时 `html` 才会带来一份新原文。
pub(crate) struct HtmlPage {
    pub(crate) key: HtmlPageKey,
    pub(crate) root: Option<PathBuf>,
    pub(crate) html: Option<String>,
}

struct PreviewDocument {
    id: u64,
    root: Option<PathBuf>,
    html: String,
}

#[derive(Default)]
struct PreviewDocuments {
    next_id: u64,
    current: Option<PreviewDocument>,
}

/// 主线程持有的原生网页视图；协议回调只共享当前页面的只读快照。
pub(crate) struct HtmlPreview {
    webview: Option<WebView>,
    documents: Arc<RwLock<PreviewDocuments>>,
    loaded: Option<HtmlPageKey>,
    failed: Option<HtmlPageKey>,
    visible: bool,
    bounds: Option<(f32, f32, f32, f32)>,
}

impl Default for HtmlPreview {
    fn default() -> Self {
        Self {
            webview: None,
            documents: Arc::new(RwLock::new(PreviewDocuments {
                next_id: 0,
                current: None,
            })),
            loaded: None,
            failed: None,
            visible: false,
            bounds: None,
        }
    }
}

impl HtmlPreview {
    /// 是否需要应用层提供这一版本的 HTML 原文；未变化的版本不重复分配字符串。
    pub(crate) fn needs_content(&self, key: &HtmlPageKey) -> bool {
        self.loaded.as_ref() != Some(key)
    }

    /// 同步原生视图的位置、可见性和页面版本。返回一次性错误，由应用层显示通知。
    pub(crate) fn sync(
        &mut self,
        window: Option<&Arc<winit::window::Window>>,
        area: Rect,
        visible: bool,
        page: Option<HtmlPage>,
    ) -> Option<String> {
        let Some(window) = window else {
            self.hide();
            return None;
        };
        let Some(page) = page else {
            self.clear();
            return None;
        };
        if !visible || area.w <= 0.0 || area.h <= 0.0 {
            self.hide();
            return None;
        }

        if self.webview.is_none() {
            if self.failed.as_ref() == Some(&page.key) {
                return None;
            }
            match Self::create(window, self.documents.clone(), area) {
                Ok(webview) => self.webview = Some(webview),
                Err(error) => {
                    self.loaded = Some(page.key.clone());
                    self.failed = Some(page.key);
                    return Some(error);
                }
            }
        }
        let webview = self.webview.as_ref().expect("webview created above");
        let bounds = (area.x, area.y, area.w, area.h);
        if self.bounds != Some(bounds) {
            if let Err(error) = webview.set_bounds(web_rect(area)) {
                return Some(format!("无法设置 HTML 预览区域：{error}"));
            }
            self.bounds = Some(bounds);
        }

        if self.needs_content(&page.key) {
            let Some(html) = page.html else {
                return Some("HTML 预览缺少当前文档内容".into());
            };
            let id = publish_document(&self.documents, page.root, html);
            self.loaded = Some(page.key.clone());
            self.failed = None;
            if let Err(error) = webview.load_url(&preview_url(id)) {
                self.hide();
                return Some(format!("无法加载 HTML 预览：{error}"));
            }
        }
        self.show();
        None
    }

    fn create(
        window: &winit::window::Window,
        documents: Arc<RwLock<PreviewDocuments>>,
        area: Rect,
    ) -> Result<WebView, String> {
        let protocol_documents = documents.clone();
        WebViewBuilder::new()
            .with_bounds(web_rect(area))
            .with_visible(false)
            .with_url("about:blank")
            .with_custom_protocol("plinth-preview".into(), move |_id, request| {
                respond_to(&protocol_documents, &request)
            })
            .with_navigation_handler(|url| {
                url == "about:blank" || url.starts_with("plinth-preview:")
            })
            .build_as_child(window)
            .map_err(|error| format!("无法创建 HTML WebView：{error}"))
    }

    fn show(&mut self) {
        if !self.visible {
            if let Some(webview) = &self.webview {
                let _ = webview.set_visible(true);
            }
            self.visible = true;
        }
    }

    fn hide(&mut self) {
        if self.visible {
            if let Some(webview) = &self.webview {
                let _ = webview.set_visible(false);
                let _ = webview.focus_parent();
            }
            self.visible = false;
        }
    }

    fn clear(&mut self) {
        if self.webview.is_none() && self.loaded.is_none() {
            return;
        }
        self.loaded = None;
        self.failed = None;
        self.bounds = None;
        if let Ok(mut documents) = self.documents.write() {
            documents.current = None;
        }
        if let Some(webview) = &self.webview {
            let _ = webview.load_url("about:blank");
            let _ = webview.set_visible(false);
            let _ = webview.focus_parent();
        }
        self.visible = false;
    }
}

impl Drop for HtmlPreview {
    fn drop(&mut self) {
        self.clear();
    }
}

fn web_rect(area: Rect) -> WebRect {
    WebRect {
        position: LogicalPosition::new(area.x as f64, area.y as f64).into(),
        size: LogicalSize::new(area.w as f64, area.h as f64).into(),
    }
}

fn preview_url(id: u64) -> String {
    format!("plinth-preview://preview/{id}/{MAIN_FILE}")
}

fn publish_document(
    documents: &Arc<RwLock<PreviewDocuments>>,
    root: Option<PathBuf>,
    html: String,
) -> u64 {
    let mut documents = documents.write().unwrap_or_else(|error| error.into_inner());
    documents.next_id = documents.next_id.wrapping_add(1).max(1);
    let id = documents.next_id;
    let root = root.and_then(|path| path.canonicalize().ok());
    documents.current = Some(PreviewDocument { id, root, html });
    id
}

fn respond_to(
    documents: &Arc<RwLock<PreviewDocuments>>,
    request: &Request<Vec<u8>>,
) -> Response<Cow<'static, [u8]>> {
    let uri = request.uri();
    if uri.scheme_str() != Some("plinth-preview")
        || uri.authority().map(|authority| authority.as_str()) != Some("preview")
    {
        return response(StatusCode::FORBIDDEN, "text/plain", "forbidden");
    }
    let documents = documents.read().unwrap_or_else(|error| error.into_inner());
    let Some(document) = documents.current.as_ref() else {
        return response(StatusCode::NOT_FOUND, "text/plain", "no current page");
    };
    let Some(path) = uri.path().strip_prefix('/') else {
        return response(StatusCode::BAD_REQUEST, "text/plain", "invalid path");
    };
    let raw_parts: Vec<&str> = path.split('/').collect();
    let (explicit_id, relative_parts) =
        match raw_parts.first().and_then(|part| part.parse::<u64>().ok()) {
            Some(id) => (Some(id), &raw_parts[1..]),
            None => (None, raw_parts.as_slice()),
        };
    if explicit_id.is_some_and(|id| id != document.id) {
        return response(StatusCode::NOT_FOUND, "text/plain", "stale page");
    }
    let mut relative = PathBuf::new();
    for part in relative_parts {
        let Ok(decoded) = percent_encoding::percent_decode_str(part).decode_utf8() else {
            return response(StatusCode::BAD_REQUEST, "text/plain", "invalid encoding");
        };
        if decoded.is_empty()
            || decoded == "."
            || decoded == ".."
            || decoded.contains('/')
            || decoded.contains('\\')
            || decoded.contains('\0')
        {
            return response(
                StatusCode::BAD_REQUEST,
                "text/plain",
                "invalid path segment",
            );
        }
        relative.push(decoded.as_ref());
    }
    if relative == Path::new(MAIN_FILE) {
        return response(StatusCode::OK, "text/html; charset=utf-8", &document.html);
    }
    if relative.as_os_str().is_empty() {
        return response(StatusCode::NOT_FOUND, "text/plain", "missing file");
    }
    let Some(root) = &document.root else {
        return response(
            StatusCode::NOT_FOUND,
            "text/plain",
            "document has no directory",
        );
    };
    let Ok(file) = root.join(&relative).canonicalize() else {
        return response(StatusCode::NOT_FOUND, "text/plain", "file not found");
    };
    if !file.starts_with(root) || !file.is_file() {
        return response(
            StatusCode::FORBIDDEN,
            "text/plain",
            "outside document directory",
        );
    }
    let Ok(metadata) = std::fs::metadata(&file) else {
        return response(StatusCode::NOT_FOUND, "text/plain", "file not found");
    };
    if metadata.len() > MAX_ASSET_BYTES {
        return response(
            StatusCode::PAYLOAD_TOO_LARGE,
            "text/plain",
            "asset too large",
        );
    }
    let Ok(bytes) = std::fs::read(&file) else {
        return response(StatusCode::NOT_FOUND, "text/plain", "file not found");
    };
    if bytes.len() as u64 > MAX_ASSET_BYTES {
        return response(
            StatusCode::PAYLOAD_TOO_LARGE,
            "text/plain",
            "asset too large",
        );
    }
    let mime = mime_guess::from_path(&relative).first_or_octet_stream();
    let mut content_type = mime.essence_str().to_owned();
    if content_type.starts_with("text/") || content_type == "application/json" {
        content_type.push_str("; charset=utf-8");
    }
    response(StatusCode::OK, &content_type, bytes)
}

fn response(
    status: StatusCode,
    content_type: &str,
    body: impl AsRef<[u8]>,
) -> Response<Cow<'static, [u8]>> {
    Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, content_type)
        .header(header::CACHE_CONTROL, "no-cache")
        .header(header::REFERRER_POLICY, "no-referrer")
        .header("X-Content-Type-Options", "nosniff")
        .body(Cow::Owned(body.as_ref().to_vec()))
        .unwrap_or_else(|_| {
            Response::builder()
                .status(StatusCode::INTERNAL_SERVER_ERROR)
                .body(Cow::Borrowed(&b"preview response error"[..]))
                .expect("static response")
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn documents(html: &str, root: Option<PathBuf>) -> Arc<RwLock<PreviewDocuments>> {
        Arc::new(RwLock::new(PreviewDocuments {
            next_id: 7,
            current: Some(PreviewDocument {
                id: 7,
                root: root.and_then(|path| path.canonicalize().ok()),
                html: html.into(),
            }),
        }))
    }

    fn get(documents: &Arc<RwLock<PreviewDocuments>>, uri: &str) -> Response<Cow<'static, [u8]>> {
        let request = Request::builder().uri(uri).body(Vec::new()).unwrap();
        respond_to(documents, &request)
    }

    fn body(response: Response<Cow<'static, [u8]>>) -> String {
        String::from_utf8(response.into_body().into_owned()).unwrap()
    }

    #[test]
    fn serves_unsaved_html_from_memory() {
        let documents = documents("<main id='live'>未保存</main>", None);
        let response = get(&documents, "plinth-preview://preview/7/index.html");
        assert_eq!(response.status(), StatusCode::OK);
        assert!(body(response).contains("未保存"));
        assert_eq!(
            get(&documents, "plinth-preview://preview/8/index.html").status(),
            StatusCode::NOT_FOUND
        );
    }

    #[test]
    fn serves_relative_css_and_javascript() {
        let root = std::env::temp_dir().join(format!("plinth-html-preview-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("assets")).unwrap();
        std::fs::write(root.join("assets/site.css"), "main { color: red }").unwrap();
        std::fs::write(root.join("assets/site.js"), "window.previewReady = true").unwrap();
        let documents = documents(
            "<link rel='stylesheet' href='assets/site.css'>",
            Some(root.clone()),
        );
        let css = get(&documents, "plinth-preview://preview/7/assets/site.css");
        assert_eq!(css.status(), StatusCode::OK);
        assert!(body(css).contains("color: red"));
        let js = get(&documents, "plinth-preview://preview/7/assets/site.js");
        assert_eq!(js.status(), StatusCode::OK);
        assert!(body(js).contains("previewReady"));
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn rejects_traversal_and_missing_assets() {
        let documents = documents("<p>safe</p>", None);
        assert_eq!(
            get(&documents, "plinth-preview://preview/7/%2e%2e%2fsecret").status(),
            StatusCode::BAD_REQUEST
        );
        assert_eq!(
            get(&documents, "plinth-preview://preview/7/missing.css").status(),
            StatusCode::NOT_FOUND
        );
    }
}
