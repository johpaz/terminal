use crate::panels::Rect;
use std::{cell::RefCell, ops::Deref, time::Duration};
use webkit2gtk::WebViewExt;
use wry::raw_window_handle::{
    HandleError, HasWindowHandle, RawWindowHandle, WindowHandle, XlibWindowHandle,
};
use wry::{
    WebContext, WebView, WebViewBuilder, WebViewExtUnix,
    dpi::{PhysicalPosition, PhysicalSize},
};
use x11rb::{
    connection::Connection,
    protocol::xproto::{AtomEnum, ConnectionExt},
};

/// How long a hidden page stays loaded before its memory is freed.
pub const IDLE: Duration = Duration::from_secs(5 * 60);

thread_local! {
    // A context per page would leave one more WebKit network process behind each time.
    static CONTEXT: RefCell<WebContext> = RefCell::new(WebContext::new(None));
}

/// An open page. WebKit keeps the page's process alive after its view is
/// destroyed, so closing it has to end that process too.
pub struct Page(WebView);
impl Deref for Page {
    type Target = WebView;
    fn deref(&self) -> &WebView {
        &self.0
    }
}
impl Drop for Page {
    fn drop(&mut self) {
        self.0.webview().terminate_web_process();
    }
}

// GPUI 0.2.2 leaves X11Window::window_handle unimplemented. Resolve our
// own top-level window using its PID and the title set before the first render.
struct Parent(u32);
impl Parent {
    fn find(title: &str) -> anyhow::Result<Self> {
        let (conn, screen) = x11rb::connect(None)?;
        let root = conn.setup().roots[screen].root;
        let pid = conn.intern_atom(false, b"_NET_WM_PID")?.reply()?.atom;
        let mut next = vec![root];
        for _ in 0..3 {
            let mut children = Vec::new();
            for parent in next {
                let Ok(tree) = conn.query_tree(parent)?.reply() else {
                    continue;
                };
                for id in tree.children {
                    let Ok(prop) = conn
                        .get_property(false, id, pid, AtomEnum::CARDINAL, 0, 1)?
                        .reply()
                    else {
                        continue;
                    };
                    if prop.value32().and_then(|mut v| v.next()) == Some(std::process::id()) {
                        let name = conn
                            .get_property(false, id, AtomEnum::WM_NAME, AtomEnum::STRING, 0, 4096)?
                            .reply()?;
                        if name.value == title.as_bytes() {
                            return Ok(Self(id));
                        }
                    } else {
                        children.push(id)
                    }
                }
            }
            next = children;
        }
        anyhow::bail!("No se encontró la ventana del proyecto en XWayland")
    }
}
impl HasWindowHandle for Parent {
    fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
        let raw = RawWindowHandle::Xlib(XlibWindowHandle::new(self.0.into()));
        // The GPUI parent is alive during the synchronous child creation.
        Ok(unsafe { WindowHandle::borrow_raw(raw) })
    }
}
pub fn address(value: &str) -> anyhow::Result<String> {
    let mut value = value.trim().to_owned();
    if !value.contains("://") {
        value = format!("http://{value}")
    }
    let url = url::Url::parse(&value)?;
    anyhow::ensure!(
        matches!(url.scheme(), "http" | "https") && url.host().is_some(),
        "Usa una dirección HTTP o HTTPS"
    );
    Ok(url.into())
}
pub fn open(title: &str, url: &str) -> anyhow::Result<Page> {
    anyhow::ensure!(gtk::is_initialized_main_thread(), "GTK no está disponible");
    let url = address(url)?;
    let parent = Parent::find(title)?;
    CONTEXT.with_borrow_mut(|context| {
        Ok(Page(
            WebViewBuilder::new_with_web_context(context)
                .with_url(url)
                .with_visible(false)
                .with_focused(false)
                .with_navigation_handler(|url| {
                    url.starts_with("http://") || url.starts_with("https://")
                })
                .build_as_child(&parent)?,
        ))
    })
}
/// Whether the page is playing sound, such as music left in the background.
pub fn playing(web: &WebView) -> bool {
    web.webview().is_playing_audio()
}
pub fn position(web: &WebView, r: Rect, scale: f32) {
    let _ = web.set_bounds(wry::Rect {
        position: PhysicalPosition::new(
            (r.x * scale).round() as i32,
            ((r.y + 76.) * scale).round() as i32,
        )
        .into(),
        size: PhysicalSize::new((r.w * scale) as u32, ((r.h - 76.) * scale) as u32).into(),
    });
}
