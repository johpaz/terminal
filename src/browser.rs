use crate::panels::Rect;
use std::{cell::RefCell, ops::Deref, rc::Rc, time::Duration};
use webkit2gtk::{
    LoadEvent, SnapshotOptions, SnapshotRegion, URIResponseExt, WebResourceExt, WebViewExt,
};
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

/// Keeps the last console messages and errors, which WebKit has no way to ask for.
const CONSOLE: &str = r#"(() => {
  const log = [];
  Object.defineProperty(window, '__terminalGpuiConsole', {value: log});
  const show = v => {
    if (v instanceof Error) return v.name + ': ' + v.message + (v.stack ? '\n' + v.stack : '');
    if (typeof v !== 'object' || v === null) return String(v);
    try { return JSON.stringify(v) } catch { return String(v) }
  };
  const add = (kind, values) => {
    try {
      log.push(kind + ': ' + values.map(v => show(v).slice(0, 2000)).join(' '));
      if (log.length > 200) log.shift();
    } catch {}
  };
  for (const kind of ['log', 'info', 'warn', 'error']) {
    const native = console[kind];
    console[kind] = function (...values) { add(kind, values); return native.apply(this, values) };
  }
  addEventListener('error', e => {
    if (e.message) add('error', [e.message + ' (' + e.filename + ':' + e.lineno + ')']);
    else if (e.target) add('error', ['No cargó ' + (e.target.src || e.target.href || e.target.tagName)]);
  }, true);
  addEventListener('unhandledrejection', e => add('error', ['Promesa rechazada:', e.reason]));
})()"#;

thread_local! {
    // A context per page would leave one more WebKit network process behind each time.
    static CONTEXT: RefCell<WebContext> = RefCell::new(WebContext::new(None));
}

/// An open page. WebKit keeps the page's process alive after its view is
/// destroyed, so closing it has to end that process too.
pub struct Page {
    view: WebView,
    /// Requests of the current page that the server refused.
    failed: Rc<RefCell<Vec<String>>>,
}
impl Page {
    pub fn failed(&self) -> Vec<String> {
        self.failed.borrow().clone()
    }
}
impl Deref for Page {
    type Target = WebView;
    fn deref(&self) -> &WebView {
        &self.view
    }
}
impl Drop for Page {
    fn drop(&mut self) {
        self.view.webview().terminate_web_process();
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
    let view = CONTEXT.with_borrow_mut(|context| {
        WebViewBuilder::new_with_web_context(context)
            .with_url(url)
            .with_visible(false)
            .with_initialization_script(CONSOLE)
            .with_focused(false)
            .with_navigation_handler(|url| {
                url.starts_with("http://") || url.starts_with("https://")
            })
            .build_as_child(&parent)
    })?;
    let failed = Rc::new(RefCell::new(Vec::new()));
    let web = view.webview();
    let list = failed.clone();
    web.connect_load_changed(move |_, event| {
        if event == LoadEvent::Started {
            list.borrow_mut().clear();
        }
    });
    let list = failed.clone();
    web.connect_resource_load_started(move |_, resource, _| {
        let list = list.clone();
        resource.connect_finished(move |resource| {
            let status = resource.response().map_or(0, |r| r.status_code());
            let mut list = list.borrow_mut();
            if status >= 400 && list.len() < 50 {
                let url: String = resource
                    .uri()
                    .unwrap_or_default()
                    .chars()
                    .take(500)
                    .collect();
                list.push(format!("{status} {url}"));
            }
        });
    });
    Ok(Page { view, failed })
}
/// Whether the page is playing sound, such as music left in the background.
pub fn playing(web: &WebView) -> bool {
    web.webview().is_playing_audio()
}
pub fn loading(web: &WebView) -> bool {
    web.webview().is_loading()
}
/// Takes a picture of the page as PNG, small enough for an agent to look at.
pub fn capture(web: &WebView, full: bool, done: impl FnOnce(anyhow::Result<Vec<u8>>) + 'static) {
    let region = if full {
        SnapshotRegion::FullDocument
    } else {
        SnapshotRegion::Visible
    };
    web.webview().snapshot(
        region,
        SnapshotOptions::NONE,
        None::<&gtk::gio::Cancellable>,
        move |surface| done(surface.map_err(Into::into).and_then(|s| shrink(&s))),
    );
}
fn shrink(surface: &cairo::Surface) -> anyhow::Result<Vec<u8>> {
    let image = cairo::ImageSurface::try_from(surface.clone())
        .map_err(|_| anyhow::anyhow!("La captura no es una imagen"))?;
    let (width, height) = (f64::from(image.width()), f64::from(image.height()));
    anyhow::ensure!(width >= 1. && height >= 1., "La página no está a la vista");
    let scale = (1500. / width).min(6000. / height).min(1.);
    let small = cairo::ImageSurface::create(
        cairo::Format::Rgb24,
        (width * scale).ceil() as i32,
        (height * scale).ceil() as i32,
    )?;
    let context = cairo::Context::new(&small)?;
    context.set_source_rgb(1., 1., 1.);
    context.paint()?;
    // A surface from a high density screen is measured in logical pixels.
    let (dx, dy) = image.device_scale();
    context.scale(scale * dx, scale * dy);
    context.set_source_surface(&image, 0., 0.)?;
    context.paint()?;
    drop(context);
    let mut png = Vec::new();
    small.write_to_png(&mut png)?;
    Ok(png)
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
