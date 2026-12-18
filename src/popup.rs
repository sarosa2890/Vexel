use crate::{addons::Session, extensions};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use tao::{event_loop::EventLoopProxy, window::Window};
use url::Url;
use webview2_com::WindowCloseRequestedEventHandler;
use wry::{
    NewWindowResponse, Rect, WebView, WebViewBuilder, WebViewBuilderExtWindows, WebViewExtWindows,
};

type Tx = EventLoopProxy<Value>;
pub struct Popup {
    pub seq: u64,
    pub id: String,
    pub view: WebView,
    width: f64,
    height: f64,
}
fn bounds(window: &Window, w: f64, h: f64) -> Rect {
    let size = window.inner_size().to_logical::<f64>(window.scale_factor());
    let width = w.min(size.width - 32.).max(1.);
    let height = h.min(size.height - 120.).max(1.);
    Rect {
        position: wry::dpi::LogicalPosition::new((size.width - width - 16.).max(0.), 104.).into(),
        size: wry::dpi::LogicalSize::new(width, height).into(),
    }
}
impl Popup {
    pub fn open(
        window: &Window,
        session: &Session,
        id: &str,
        seq: u64,
        page: Option<&WebView>,
        tx: Tx,
    ) -> Result<Self> {
        let target = session.target(id, true)?;
        let url = Url::parse(&target)?;
        let host = url.host_str().context("Нет адреса расширения")?.to_owned();
        ensure!(
            url.scheme() == "chrome-extension",
            "Недопустимый адрес расширения"
        );
        let active = page
            .and_then(|p| p.url().ok())
            .filter(|s| extensions::grants_tab(id) && crate::allowed(s, true))
            .map(|s| json!({"url":s,"active":true,"id":-1}));
        let script =
            include_str!("../ui/popup.js").replace("__VEXEL_ACTIVE__", &json!(active).to_string());
        let resize = tx.clone();
        let origin = host.clone();
        let links = tx.clone();
        let loaded = tx.clone();
        let view = WebViewBuilder::new()
            .with_on_page_load_handler(move |ev, url| {
                if matches!(ev, wry::PageLoadEvent::Finished)
                    && url.starts_with("chrome-extension://")
                {
                    let _ = loaded.send_event(json!({"cmd":"popup_ready","seq":seq}));
                }
            })
            .with_environment(session.view.environment())
            .with_bounds(bounds(window, 360., 420.))
            .with_initialization_script(&script)
            .with_ipc_handler(move |req| {
                if req.uri().scheme_str() != Some("chrome-extension")
                    || req.uri().host() != Some(&origin)
                {
                    return;
                }
                if let Ok(msg) = serde_json::from_str::<Value>(req.body()) {
                    let _ = resize.send_event(json!({"cmd":"popup_event","seq":seq,"data":msg}));
                }
            })
            .with_navigation_handler(move |s| {
                Url::parse(&s)
                    .is_ok_and(|u| u.scheme() == "chrome-extension" && u.host_str() == Some(&host))
            })
            .with_new_window_req_handler(move |s, _| {
                if crate::allowed(&s, true) {
                    let _ = links.send_event(json!({"cmd":"popup_link","seq":seq,"url":s}));
                }
                NewWindowResponse::Deny
            })
            .build_as_child(window)?;
        let mut token = 0;
        unsafe {
            let ctl = view.controller();
            // WebView2 can lose focus during popup creation. Only explicit
            // dismissal (including the extension's window.close) closes it.
            ctl.CoreWebView2()?.add_WindowCloseRequested(
                &WindowCloseRequestedEventHandler::create(Box::new(move |_, _| {
                    let _ = tx.send_event(json!({"cmd":"dismiss","seq":seq}));
                    Ok(())
                })),
                &mut token,
            )?;
        }
        view.load_url(&target)?;

        Ok(Self {
            id: id.to_owned(),
            seq,
            view,
            width: 360.,
            height: 420.,
        })
    }
    pub fn layout(&mut self, window: &Window, msg: &Value) -> Result<()> {
        let old_size = (self.width, self.height);
        if let Some(width) = msg["width"].as_f64() {
            self.width = width.clamp(280., 740.)
        }
        if let Some(height) = msg["height"].as_f64()
            && height > 10.
        {
            self.height = height.clamp(120., 680.)
        }
        // Null requests a relayout after the host window changes size.
        if !msg.is_null() && old_size == (self.width, self.height) {
            return Ok(());
        }
        self.view
            .set_bounds(bounds(window, self.width, self.height))?;
        Ok(())
    }
}
