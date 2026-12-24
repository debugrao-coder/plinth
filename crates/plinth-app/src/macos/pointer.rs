//! 原生网页视图成为第一响应者时的鼠标移动。
//!
//! `NSEvent` 把鼠标移动事件发给窗口的第一响应者。点在 `WKWebView` 里以后第一响应者变成
//! 网页内容，`winit` 的视图收不到 `mouseMoved:`，侧栏的悬停滑出就断了。这里装一个本地事件
//! 监视器：监听到这类移动时换算成窗口坐标交给对应的窗口，`winit` 自己收得到的不重复转交。

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::OnceLock;

use super::*;

thread_local! {
    /// 各窗口的编号（`NSWindow.windowNumber`）到事件代理的对应表。
    static WATCHERS: RefCell<HashMap<isize, crate::plinth::WindowProxy>> =
        RefCell::new(HashMap::new());
}

/// 记下窗口，并确保进程里已经装好鼠标移动监视器。
pub fn watch_pointer(window: &Window, proxy: Option<crate::plinth::WindowProxy>) {
    let Some(proxy) = proxy else {
        return;
    };
    let Some(ns_window) = ns_window(window) else {
        return;
    };
    // SAFETY: `ns_window` 是仍然存活的窗口，在主线程调用；`windowNumber` 是公开只读属性。
    let number: isize = unsafe { msg_send![ns_window, windowNumber] };
    WATCHERS.with(|watchers| {
        watchers.borrow_mut().insert(number, proxy);
    });

    static INSTALLED: OnceLock<()> = OnceLock::new();
    if INSTALLED.set(()).is_err() {
        return;
    }
    let handler = RcBlock::new(move |event: *mut AnyObject| -> *mut AnyObject {
        forward(event);
        event
    });
    // SAFETY: `NSEventMaskMouseMoved` 是 `1 << NSEventTypeMouseMoved`（`NSEventTypeMouseMoved` = 5）。
    // `addLocalMonitorForEventsMatchingMask:handler:` 返回一个监视器对象，由调用方持有；这里
    // 保留到进程结束，不解除安装。
    unsafe {
        let monitor: *mut AnyObject = msg_send![
            class!(NSEvent),
            addLocalMonitorForEventsMatchingMask: 1usize << 5,
            handler: &*handler
        ];
        if !monitor.is_null() {
            let _: *mut AnyObject = msg_send![monitor, retain];
        }
    }
}

/// 把一次鼠标移动换算成窗口坐标（`AppKit` 的点，原点在左上角）交给所属窗口。
fn forward(event: *mut AnyObject) {
    // SAFETY: 监视器只在主线程、有事件正在派发时调用；`event` 是 `NSEvent`。读取的 `window`、
    // `firstResponder`、`contentView`、`locationInWindow` 和 `bounds` 都是公开只读属性，取到
    // 的对象只在本次调用内借用，不转移所有权。
    unsafe {
        let Some(event) = event.as_ref() else {
            return;
        };
        let window: *mut AnyObject = msg_send![event, window];
        let Some(window) = window.as_ref() else {
            return;
        };
        let number: isize = msg_send![window, windowNumber];
        let proxy = WATCHERS.with(|watchers| watchers.borrow().get(&number).cloned());
        let Some(proxy) = proxy else {
            return;
        };
        // 内容视图本身是第一响应者时这次移动会送到 winit 的视图，不重复转交。
        let content: *mut AnyObject = msg_send![window, contentView];
        let responder: *mut AnyObject = msg_send![window, firstResponder];
        if content.is_null() || content == responder {
            return;
        }
        let point: CGPoint = msg_send![event, locationInWindow];
        let bounds: CGRect = msg_send![content, bounds];
        let (x, y) = (point.x as f32, (bounds.size.height - point.y) as f32);
        let _ = proxy.send_event(crate::app::UserEvent::PointerMoved { x, y });
    }
}
