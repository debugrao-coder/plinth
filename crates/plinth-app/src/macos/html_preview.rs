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

/// 页面加载后量出自己的主背景色并上报给 Plinth，顶栏据此染色。
///
/// 取色顺序：`<meta name="theme-color">`（媒体查询匹配当前窗口的优先），再是 `body`、`html`
/// 的计算背景色，都没有时按白底。颜色经 1×1 画布换算成 `#rrggbb`，`oklch()`、`color(srgb …)`
/// 这类新写法也能落到 RGB。页面切主题、换滤镜或翻页改 `body`/`html` 的样式或类名时重新上报。
const CHROME_COLOR_SCRIPT: &str = r#"
(function () {
  if (window.__plinthChromeColor) return;
  window.__plinthChromeColor = true;
  function toHex(value) {
    try {
      var canvas = document.createElement('canvas');
      canvas.width = 1;
      canvas.height = 1;
      var g = canvas.getContext('2d', { willReadFrequently: true });
      if (!g) return null;
      g.fillStyle = 'rgba(0, 0, 0, 0)';
      g.fillStyle = value;
      if (g.fillStyle === 'rgba(0, 0, 0, 0)') return null;
      g.clearRect(0, 0, 1, 1);
      g.fillStyle = '#ffffff';
      g.fillRect(0, 0, 1, 1);
      g.fillStyle = value;
      g.fillRect(0, 0, 1, 1);
      var d = g.getImageData(0, 0, 1, 1).data;
      var h = function (v) { return v.toString(16).padStart(2, '0'); };
      return '#' + h(d[0]) + h(d[1]) + h(d[2]);
    } catch (e) {
      return null;
    }
  }
  function sample() {
    var candidates = [];
    var metas = document.querySelectorAll('meta[name="theme-color"]');
    for (var i = 0; i < metas.length; i++) {
      var media = metas[i].getAttribute('media');
      if (metas[i].content && (!media || window.matchMedia(media).matches)) {
        candidates.push(metas[i].content);
      }
    }
    if (document.body) candidates.push(getComputedStyle(document.body).backgroundColor);
    if (document.documentElement) candidates.push(getComputedStyle(document.documentElement).backgroundColor);
    candidates.push('#ffffff');
    for (var j = 0; j < candidates.length; j++) {
      var hex = toHex(candidates[j]);
      if (hex) {
        if (window.ipc) window.ipc.postMessage(hex);
        return;
      }
    }
  }
  var pending = false;
  function schedule() {
    if (pending) return;
    pending = true;
    setTimeout(function () { pending = false; sample(); }, 0);
  }
  window.addEventListener('load', sample);
  window.addEventListener('pageshow', schedule);
  document.addEventListener('DOMContentLoaded', function () {
    schedule();
    var options = { attributes: true, attributeFilter: ['style', 'class', 'data-theme'] };
    try {
      if (document.body) new MutationObserver(schedule).observe(document.body, options);
      new MutationObserver(schedule).observe(document.documentElement, options);
    } catch (e) {}
  });
})();
"#;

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
    /// 当前载入的页面编号，和 `plinth-preview://preview/<编号>/` 里的编号一致。
    current_id: Option<u64>,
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
            current_id: None,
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

    /// 当前载入的页面编号；页面上报颜色时只认这个编号，旧页面的迟来报告不算。
    pub(crate) fn current_id(&self) -> Option<u64> {
        self.current_id
    }

    /// 同步原生视图的位置、可见性和页面版本。返回一次性错误，由应用层显示通知。
    pub(crate) fn sync(
        &mut self,
        window: Option<&Arc<winit::window::Window>>,
        area: Rect,
        visible: bool,
        page: Option<HtmlPage>,
        proxy: Option<crate::plinth::WindowProxy>,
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
            match Self::create(window, self.documents.clone(), area, proxy) {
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
            self.current_id = Some(id);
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
        proxy: Option<crate::plinth::WindowProxy>,
    ) -> Result<WebView, String> {
        let protocol_documents = documents.clone();
        let sink = proxy;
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
            .with_initialization_script_for_main_only(CHROME_COLOR_SCRIPT, true)
            .with_ipc_handler(move |request| {
                let Some((page, color)) = parse_chrome_color(&request) else {
                    return;
                };
                if let Some(proxy) = &sink {
                    let _ = proxy.send_event(crate::app::UserEvent::HtmlChrome { page, color });
                }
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
        self.current_id = None;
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

/// 从页面发来的 IPC 请求取出页面编号和背景色：地址是页面的 `plinth-preview://preview/<编号>/…`，
/// 消息体是 `#rrggbb`。
fn parse_chrome_color(request: &Request<String>) -> Option<(u64, plinth_render::Color)> {
    let page: u64 = request
        .uri()
        .path()
        .trim_start_matches('/')
        .split('/')
        .next()?
        .parse()
        .ok()?;
    let hex = request.body().trim().strip_prefix('#')?;
    if hex.len() != 6 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    u32::from_str_radix(hex, 16)
        .ok()
        .map(|rgb| (page, plinth_render::Color::hex(rgb)))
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

    #[test]
    fn parses_chrome_color_reports() {
        let request = |uri: &str, body: &str| {
            Request::builder()
                .uri(uri)
                .body(body.to_string())
                .unwrap()
        };
        let (page, color) = parse_chrome_color(&request(
            "plinth-preview://preview/12/index.html",
            " #E8EFF8 ",
        ))
        .unwrap();
        assert_eq!(page, 12);
        assert_eq!(color, plinth_render::Color::hex(0xE8EFF8));
        assert!(
            parse_chrome_color(&request("plinth-preview://preview/12/index.html", "red")).is_none()
        );
        assert!(
            parse_chrome_color(&request("plinth-preview://preview/12/index.html", "#12345"))
                .is_none()
        );
        assert!(parse_chrome_color(&request("about:blank", "#ffffff")).is_none());
    }
}
