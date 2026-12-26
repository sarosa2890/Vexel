#![windows_subsystem = "windows"]
mod addons;
mod direct;
mod downloads;
mod extensions;
mod native;
mod performance;
mod popup;
mod tor;
mod update;
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::{collections::HashMap, fs, path::PathBuf, thread};
use tao::{
    dpi::LogicalSize,
    event::{Event, WindowEvent},
    event_loop::{ControlFlow, EventLoopBuilder},
    window::{Window, WindowBuilder},
};
use url::Url;
use wry::{
    NewWindowResponse, Rect, WebContext, WebView, WebViewBuilder, WebViewBuilderExtWindows,
    WebViewExtWindows,
};
fn bounds(w: &Window) -> Rect {
    let s = w.inner_size().to_logical::<f64>(w.scale_factor());
    Rect {
        position: wry::dpi::LogicalPosition::new(0., 104.).into(),
        size: wry::dpi::LogicalSize::new(s.width, (s.height - 104.).max(1.)).into(),
    }
}
const TOR_ARGS: &str = r#"--proxy-server=socks5://127.0.0.1:9050 --proxy-bypass-list=<-loopback> --host-resolver-rules="MAP * ~NOTFOUND, EXCLUDE 127.0.0.1" --disable-quic --disable-background-networking --disable-dns-prefetch --force-webrtc-ip-handling-policy=disable_non_proxied_udp --disable-features=PreconnectToSearch,NetworkPrediction"#;

fn onion(u: &Url) -> bool {
    u.host_str()
        .is_some_and(|host| host.trim_end_matches('.').ends_with(".onion"))
}
fn allowed(url: &str, protected: bool) -> bool {
    Url::parse(url)
        .is_ok_and(|u| matches!(u.scheme(), "http" | "https") && (protected || !onion(&u)))
}
fn can_browse(protected: bool, ready: bool) -> bool {
    !protected || ready
}

fn profiles(home: &std::path::Path, revision: u128) -> [WebContext; 2] {
    let session = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    [
        WebContext::new(Some(home.join(format!("direct-{revision}")))),
        WebContext::new(Some(home.join(format!("tor-session-{session}")))),
    ]
}
fn destination(q: &str, mode: &str) -> Result<String> {
    let q = q.trim();
    ensure!(!q.is_empty(), "Введите запрос");
    let enc: String = url::form_urlencoded::byte_serialize(q.as_bytes()).collect();
    let base = match mode {
        "ChatGPT" => "https://chatgpt.com/?q=",
        "Perplexity" => "https://www.perplexity.ai/search?q=",
        "Claude" => "https://claude.ai/new?q=",
        "Google AI" => "https://www.google.com/search?udm=50&q=",
        _ => {
            if !q.contains(char::is_whitespace)
                && (q.contains("://")
                    || q.split('/').next().unwrap_or("").contains('.')
                    || q.starts_with("localhost"))
            {
                let u = Url::parse(&if q.contains("://") {
                    q.into()
                } else if Url::parse(&format!("http://{q}")).is_ok_and(|u| onion(&u)) {
                    format!("http://{q}")
                } else {
                    format!("https://{q}")
                })?;
                ensure!(
                    matches!(u.scheme(), "http" | "https") && u.has_host(),
                    "Только HTTP(S)"
                );
                // The bare home page redirects to www. Avoid an extra TLS
                // handshake through the exit. Never rewrite links or queries.
                if u.as_str() == "https://youtube.com/" {
                    return Ok("https://www.youtube.com/".into());
                }
                return Ok(u.into());
            }
            match mode {
                "Google" => "https://www.google.com/search?q=",
                "Brave Search" => "https://search.brave.com/search?q=",
                "Startpage" => "https://www.startpage.com/sp/search?query=",
                _ => "https://duckduckgo.com/?q=",
            }
        }
    };
    Ok(format!("{base}{enc}"))
}
fn main() {
    // Check that the signed payload starts and matches its manifest before committing.
    if std::env::args_os()
        .nth(1)
        .is_some_and(|s| s == "--vexel-probe")
    {
        let valid = std::env::args_os()
            .nth(2)
            .is_some_and(|s| s == update::VERSION);
        std::process::exit(if valid { 0 } else { 1 })
    }
    let apply = std::env::args_os()
        .nth(1)
        .is_some_and(|s| s == "--vexel-apply");
    if let Err(e) = if apply { update::apply() } else { run() } {
        rfd::MessageDialog::new()
            .set_title("Vexel")
            .set_description(format!("{e:#}"))
            .show();
    }
}
fn shell_message(source: &str, body: &str) -> Option<Value> {
    if !matches!(
        source,
        "http://vexel.localhost/index.html" | "vexel://localhost/index.html"
    ) || body.len() > 256 * 1024
    {
        return None;
    }
    let v: Value = serde_json::from_str(body).ok()?;
    let cmd = v["cmd"].as_str()?;
    let allowed = matches!(
        cmd,
        "init"
            | "new"
            | "select"
            | "close"
            | "switch"
            | "save"
            | "overlay"
            | "go"
            | "back"
            | "forward"
            | "reload"
            | "folder"
            | "crx"
            | "store"
            | "store_link"
            | "lite"
            | "manager"
            | "popup"
            | "dismiss_popup"
            | "toggle"
            | "delete"
            | "tor_access"
            | "downloads"
            | "download_action"
            | "nap"
            | "discard"
            | "wake"
            | "tasks"
            | "update_check"
            | "update_install"
            | "update_auto"
            | "power"
    );
    (allowed || cfg!(feature = "smoke")).then_some(v)
}

#[test]
fn shell_boundary() {
    let source = "http://vexel.localhost/index.html";
    let msg = r#"{"cmd":"manager"}"#;
    assert!(shell_message(source, msg).is_some());
    assert!(shell_message("https://example.org/index.html", msg).is_none());
    assert!(shell_message("http://vexel.localhost.invalid/index.html", msg).is_none());
    if !cfg!(feature = "smoke") {
        assert!(shell_message(source, r#"{"cmd":"state"}"#).is_none());
    }
}

fn run() -> Result<()> {
    #[cfg(not(feature = "smoke"))]
    let home = {
        let exe = std::env::current_exe()?;
        let root = exe.parent().context("Нет каталога приложения")?;
        if root.join("portable.flag").is_file() {
            root.join("Data")
        } else {
            PathBuf::from(std::env::var_os("LOCALAPPDATA").context("LOCALAPPDATA")?).join("Vexel")
        }
    };
    #[cfg(feature = "smoke")]
    let home = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("target")
        .join(format!("test-profile-{}", std::process::id()));
    fs::create_dir_all(&home)?;
    std::env::set_current_dir(&home)?;
    #[cfg(feature = "smoke")]
    {
        test_origin()?;
        let transport = match std::env::var("VEXEL_TEST_BRIDGE").as_deref() {
            Ok("snowflake") => "snowflake",
            _ => "obfs4",
        };
        fs::write(
            "bridges.json",
            serde_json::to_string(&json!({"enabled":true,"list":tor::presets()[transport]}))?,
        )?;
        thread::spawn(|| {
            thread::sleep(std::time::Duration::from_secs(190));
            std::process::exit(2)
        });
    }
    let lock = std::os::windows::fs::OpenOptionsExt::share_mode(
        fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(false),
        0,
    )
    .open("instance")
    .context("Vexel уже открыт")?;
    let el = EventLoopBuilder::<Value>::with_user_event().build();
    let window = WindowBuilder::new()
        .with_visible(!cfg!(feature = "smoke") || cfg!(feature = "addon-test"))
        .with_title(if cfg!(feature = "addon-test") {
            "Vexel — проверка расширений"
        } else {
            "Vexel"
        })
        .with_inner_size(LogicalSize::new(1280, 820))
        .with_min_inner_size(LogicalSize::new(930, 600))
        .build(&el)?;
    let tx = el.create_proxy();
    let ipc = tx.clone();
    let mut ctx = WebContext::new(Some(home.join("shell")));
    let ui = WebViewBuilder::new_with_web_context(&mut ctx)
        .with_custom_protocol("vexel".into(), |_, request| {
            let (mime, bytes): (&str, &'static [u8]) = match request.uri().path() {
                #[cfg(all(feature = "addon-test", not(feature = "library-test")))]
                "/app.js" => (
                    "text/javascript",
                    concat!(
                        include_str!("../ui/app.js"),
                        "\n",
                        include_str!("../tests/addons.js")
                    )
                    .as_bytes(),
                ),
                #[cfg(feature = "library-test")]
                "/app.js" => (
                    "text/javascript",
                    concat!(
                        include_str!("../ui/app.js"),
                        "\n",
                        include_str!("../tests/library.js")
                    )
                    .as_bytes(),
                ),
                #[cfg(all(
                    feature = "smoke",
                    not(any(
                        feature = "addon-test",
                        feature = "library-test",
                        feature = "perf-test"
                    ))
                ))]
                "/app.js" => (
                    "text/javascript",
                    concat!(
                        include_str!("../ui/app.js"),
                        "\n",
                        include_str!("../tests/smoke.js")
                    )
                    .as_bytes(),
                ),
                #[cfg(all(
                    feature = "perf-test",
                    not(any(feature = "addon-test", feature = "library-test"))
                ))]
                "/app.js" => (
                    "text/javascript",
                    concat!(
                        include_str!("../ui/app.js"),
                        "\n",
                        include_str!("../tests/perf.js")
                    )
                    .as_bytes(),
                ),
                #[cfg(not(feature = "smoke"))]
                "/app.js" => ("text/javascript", include_bytes!("../ui/app.js")),
                "/index.html" => (
                    "text/html; charset=utf-8",
                    include_bytes!("../ui/index.html"),
                ),
                "/assets/providers/duckduckgo.png" => (
                    "image/png",
                    include_bytes!("../ui/assets/providers/duckduckgo.png"),
                ),
                "/assets/providers/google.png" => (
                    "image/png",
                    include_bytes!("../ui/assets/providers/google.png"),
                ),
                "/assets/providers/brave.svg" => (
                    "image/svg+xml",
                    include_bytes!("../ui/assets/providers/brave.svg"),
                ),
                "/assets/providers/startpage.ico" => (
                    "image/x-icon",
                    include_bytes!("../ui/assets/providers/startpage.ico"),
                ),
                "/assets/providers/gemini.svg" => (
                    "image/svg+xml",
                    include_bytes!("../ui/assets/providers/gemini.svg"),
                ),
                "/assets/providers/openai.svg" => (
                    "image/svg+xml",
                    include_bytes!("../ui/assets/providers/openai.svg"),
                ),
                "/assets/providers/perplexity.svg" => (
                    "image/svg+xml",
                    include_bytes!("../ui/assets/providers/perplexity.svg"),
                ),
                "/assets/providers/claude.svg" => (
                    "image/svg+xml",
                    include_bytes!("../ui/assets/providers/claude.svg"),
                ),
                "/assets/lobe-icons-LICENSE.txt" => (
                    "text/plain",
                    include_bytes!("../ui/assets/lobe-icons-LICENSE.txt"),
                ),
                "/logo.svg" => ("image/svg+xml", include_bytes!("../ui/logo.svg")),
                "/appearance.css" => ("text/css", include_bytes!("../ui/appearance.css")),
                "/appearance.js" => ("text/javascript", include_bytes!("../ui/appearance.js")),
                "/scenery.js" => ("text/javascript", include_bytes!("../ui/scenery.js")),
                "/assets/manrope-latin-wght-normal.woff2" => (
                    "font/woff2",
                    include_bytes!("../ui/assets/manrope-latin-wght-normal.woff2"),
                ),
                "/assets/manrope-cyrillic-wght-normal.woff2" => (
                    "font/woff2",
                    include_bytes!("../ui/assets/manrope-cyrillic-wght-normal.woff2"),
                ),
                "/updates.js" => ("text/javascript", include_bytes!("../ui/updates.js")),
                "/performance.js" => ("text/javascript", include_bytes!("../ui/performance.js")),
                "/library.js" => ("text/javascript", include_bytes!("../ui/library.js")),
                "/style.css" => ("text/css", include_bytes!("../ui/style.css")),
                "/assets/jetbrains-mono-cyrillic-400-normal.woff2" => (
                    "font/woff2",
                    include_bytes!("../ui/assets/jetbrains-mono-cyrillic-400-normal.woff2"),
                ),
                "/assets/jetbrains-mono-latin-400-normal.woff2" => (
                    "font/woff2",
                    include_bytes!("../ui/assets/jetbrains-mono-latin-400-normal.woff2"),
                ),
                "/assets/lucide.min.js" => (
                    "text/javascript",
                    include_bytes!("../ui/assets/lucide.min.js"),
                ),
                "/assets/rajdhani-latin-600-normal.woff2" => (
                    "font/woff2",
                    include_bytes!("../ui/assets/rajdhani-latin-600-normal.woff2"),
                ),

                _ => {
                    return wry::http::Response::builder()
                        .status(404)
                        .body(std::borrow::Cow::Borrowed(&[] as &[u8]))
                        .unwrap();
                }
            };
            wry::http::Response::builder()
                .header("Content-Type", mime)
                .header("Cache-Control", "no-store")
                .body(std::borrow::Cow::Borrowed(bytes))
                .unwrap()
        })
        .with_url("vexel://localhost/index.html")
        .with_navigation_handler(|url| {
            url == "http://vexel.localhost/index.html" || url == "vexel://localhost/index.html"
        })
        .with_new_window_req_handler(|_, _| NewWindowResponse::Deny)
        .with_ipc_handler(move |req| {
            if let Some(v) = shell_message(&req.uri().to_string(), req.body()) {
                let _ = ipc.send_event(v);
            }
        })
        .build(&window)?;
    native::shortcuts(&ui, tx.clone())?;
    let downloads = std::rc::Rc::new(std::cell::RefCell::new(downloads::Downloads::default()));
    let ui = std::rc::Rc::new(ui);
    let focus = ui.clone();
    let send = move |v: Value| {
        let _ = ui.evaluate_script(&format!("window.receive?.({v})"));
    };
    let direct = direct::Direct::start()?;
    let mut retries = HashMap::<u64, (String, Option<u64>)>::new();
    let mut switch_epoch = 0u64;
    let (control, rx) = std::sync::mpsc::channel();
    let events = tx.clone();
    let mut worker = Some(thread::spawn(move || {
        tor::worker(rx, move |msg| {
            let _ = events.send_event(msg);
        })
    }));
    let mut epoch = 0u64;
    let mut protected = false;
    let mut pages: HashMap<(bool, u64), WebView> = HashMap::new();
    let mut popup: Option<popup::Popup> = None;
    let mut serial = 0u64;
    let mut visible = None;
    let mut blank_pages = std::collections::HashSet::new();
    let mut capture = std::collections::HashSet::new();
    let mut sleeping = std::collections::HashSet::new();
    let mut pending = HashMap::<u64, u64>::new();
    let mut active = 1;
    let mut overlay = false;
    let mut ready = false;
    let mut busy = false;
    let mut checking = false;
    let mut staged = false;
    let mut auto_update = false;
    let mut exiting = false;
    let revision = fs::read_to_string("profile-version")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or_default();
    let mut contexts = profiles(&home, revision);
    let mut sessions: HashMap<bool, addons::Session> = HashMap::new();
    let handler = move |event: Event<Value>,
                        _: &tao::event_loop::EventLoopWindowTarget<Value>,
                        flow: &mut ControlFlow| {
        let _guard = &lock;
        if exiting {
            *flow = ControlFlow::Exit;
            return;
        }
        *flow = ControlFlow::Wait;
        match event {
            Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            } => {
                if staged
                    && auto_update
                    && !busy
                    && !downloads.borrow().active()
                    && !cfg!(feature = "smoke")
                {
                    let _ = update::schedule(false);
                }
                exiting = true;
                pages.clear();
                let _ = control.send(tor::Request::Quit);
                if let Some(t) = worker.take() {
                    let _ = t.join();
                }
                *flow = ControlFlow::Exit
            }
            Event::WindowEvent {
                event: WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. },
                ..
            } => {
                if let Some(panel) = popup.as_mut() {
                    let _ = panel.layout(&window, &Value::Null);
                }
                if let Some(p) = visible.and_then(|key| pages.get(&key)) {
                    let _ = p.set_bounds(bounds(&window));
                }
            }
            Event::UserEvent(v) => {
                #[cfg(feature = "smoke")]
                {
                    use std::io::Write;
                    let mut log = fs::OpenOptions::new()
                        .create(true)
                        .append(true)
                        .open("smoke.log")
                        .unwrap();
                    writeln!(&mut log, "{v}").unwrap();
                    if v["cmd"] == "done" {
                        pages.clear();
                        let _ = control.send(tor::Request::Quit);
                        worker.take().unwrap().join().unwrap();
                        std::process::exit(if v["ok"] == true { 0 } else { 1 });
                    }
                }
                let previous_popup = popup.as_ref().map(|p| p.seq);
                let result = (|| -> Result<()> {
                    let cmd = v["cmd"].as_str().unwrap_or("");
                    let id = v["id"].as_u64().unwrap_or(active);
                    let arg = v["arg"].as_str().unwrap_or("");
                    if matches!(
                        cmd,
                        "select"
                            | "go"
                            | "switch"
                            | "toggle"
                            | "delete"
                            | "close"
                            | "back"
                            | "forward"
                            | "reload"
                            | "tor_access"
                            | "dismiss_popup"
                            | "manager"
                            | "save"
                    ) || (cmd == "overlay" && v["arg"] == true)
                        || (cmd == "page_dismiss" && id == active && v["protected"] == protected)
                    {
                        popup.take();
                    }
                    if cmd == "installed" {
                        send(json!({"installing":false}));
                        busy = false;
                    }
                    if matches!(
                        cmd,
                        "popup" | "go" | "manager" | "installed" | "toggle" | "delete"
                    ) && can_browse(protected, ready)
                        && let std::collections::hash_map::Entry::Vacant(slot) =
                            sessions.entry(protected)
                    {
                        let args = if protected {
                            tor::browser_args(TOR_ARGS)
                        } else {
                            direct.args()
                        };
                        let session = addons::Session::create(
                            &window,
                            &mut contexts[protected as usize],
                            args,
                            protected,
                        )
                        .context("Расширения")?;
                        if session
                            .items
                            .as_array()
                            .unwrap()
                            .iter()
                            .any(|r| r["error"].is_string())
                        {
                            send(
                                json!({"error":"Не все расширения загрузились. Откройте менеджер."}),
                            );
                        }
                        slot.insert(session);
                    }
                    if matches!(cmd, "select" | "go" | "switch" | "wake") {
                        let mode = if cmd == "switch" {
                            v["arg"] == true
                        } else {
                            protected
                        };
                        if (sleeping.contains(&id) || pending.contains_key(&id) || cmd == "wake")
                            && pages.contains_key(&(mode, id))
                            && (cmd != "wake" || v["tor"] == mode)
                        {
                            pending.remove(&id);
                            if sleeping.contains(&id) {
                                native::resume(&pages[&(mode, id)])?;
                                sleeping.remove(&id);
                            }
                            send(json!({"napState":id,"asleep":false}));
                        }
                    }
                    match cmd {
                        "power" => send(json!({"battery":performance::on_battery()})),
                        "tasks" => performance::sample(&pages, protected, tx.clone()),
                        "metrics" => {
                            if v["tor"] == protected {
                                send(json!({"metrics":v}))
                            }
                        }
                        "capture" => {
                            if pages.keys().any(|key| key.1 == id) {
                                capture.insert(id);
                            }
                        }
                        "discard" => {
                            ensure!(
                                v["tor"] == protected
                                    && id != active
                                    && sleeping.contains(&id)
                                    && !downloads.borrow().busy(id),
                                "Выгрузка доступна только для спящей вкладки"
                            );
                            pages.remove(&(protected, id));
                            pending.remove(&id);
                            sleeping.remove(&id);
                            retries.remove(&id);
                            capture.remove(&id);
                            send(json!({"discarded":id}));
                        }
                        "nap" | "nap_checked" => {
                            let token = v["token"].as_u64().unwrap_or_default();
                            if cmd == "nap_checked" && pending.get(&id) != Some(&token) {
                                return Ok(());
                            }
                            let Some(page) = pages.get(&(protected, id)) else {
                                return Ok(());
                            };
                            if v["tor"] != protected || active == id || sleeping.contains(&id) {
                                return Ok(());
                            }
                            let reason = if capture.contains(&id) {
                                "Камера или микрофон"
                            } else if downloads.borrow().busy(id) {
                                "Загрузка файла"
                            } else if performance::audio(page) {
                                "Воспроизводится звук"
                            } else if cmd == "nap_checked" && v["safe"] != true {
                                "Медиа или звонок"
                            } else {
                                ""
                            };
                            if !reason.is_empty() {
                                pending.remove(&id);
                                send(json!({"napState":id,"asleep":false,"reason":reason}));
                            } else if cmd == "nap" {
                                pending.insert(id, token);
                                let notify = tx.clone();
                                let mode = protected;
                                page.evaluate_script_with_callback(include_str!("../ui/idle.js"),move|s|{
                                    let _=notify.send_event(json!({"cmd":"nap_checked","id":id,"tor":mode,"token":token,"safe":s=="true"}));
                                })?;
                            } else if performance::suspend(page, id, protected, token, tx.clone())
                                .is_err()
                            {
                                pending.remove(&id);
                                send(
                                    json!({"napState":id,"asleep":false,"reason":"Сон недоступен"}),
                                );
                            }
                        }
                        "nap_result" => {
                            let mode = v["tor"] == true;
                            if let Some(page) = pages.get(&(mode, id)) {
                                if pending.get(&id).copied() == v["token"].as_u64()
                                    && protected == mode
                                    && active != id
                                {
                                    pending.remove(&id);
                                    let ok = v["ok"] == true;
                                    if ok {
                                        sleeping.insert(id);
                                    }
                                    send(
                                        json!({"napState":id,"asleep":ok,"reason":if ok{""}else{"Вкладка занята"}}),
                                    );
                                } else if (mode || !protected)
                                    && !sleeping.contains(&id)
                                    && !pending.contains_key(&id)
                                {
                                    native::resume(page)?;
                                }
                            }
                        }
                        #[cfg(feature = "addon-test")]
                        "test_tor_access" => {
                            if let std::collections::hash_map::Entry::Vacant(slot) =
                                sessions.entry(true)
                            {
                                slot.insert(addons::Session::create(
                                    &window,
                                    &mut contexts[1],
                                    tor::browser_args(TOR_ARGS),
                                    true,
                                )?);
                            }
                            send(json!({"torEnabled":sessions[&true].test_enabled(arg)?}));
                        }
                        #[cfg(feature = "addon-test")]
                        "test_escape" => {
                            popup.as_ref().context("missing popup")?.view.evaluate_script(
                                "window.dispatchEvent(new KeyboardEvent('keydown',{key:'Escape'}))"
                            )?;
                        }
                        #[cfg(feature = "addon-test")]
                        "test_click_page" => {
                            native::test_click(
                                pages.get(&(protected, active)).context("missing page")?,
                            )?;
                        }
                        #[cfg(feature = "addon-test")]
                        "test_focus" => {
                            pages
                                .get(&(protected, active))
                                .context("missing page")?
                                .focus()?;
                        }
                        #[cfg(feature = "addon-test")]
                        "probe_popup" => {
                            let probe = tx.clone();
                            popup.as_ref().context("missing popup")?.view.evaluate_script_with_callback(
                                r#"({url:location.href, title:document.title, text:document.body?.innerText?.slice(0,200),controls:document.querySelectorAll('button,input,select').length, input:!!document.querySelector('#text-input'),active:globalThis.chrome?.tabs?.query?.toString()?.slice(0,30),width:document.body.offsetWidth,height:document.body.offsetHeight})"#,
                                move |s|{let _=probe.send_event(json!({"cmd":"popup_probe","data":s}));})?;
                        }
                        #[cfg(feature = "addon-test")]
                        "popup_probe" => send(json!({"probe":v["data"]})),
                        "popup" => {
                            ensure!(can_browse(protected, ready), "Дождитесь подключения TorNET");
                            let toggle_off = popup.take().is_some_and(|p| p.id == arg);
                            if toggle_off {
                                return Ok(());
                            }
                            serial += 1;
                            popup = Some(popup::Popup::open(
                                &window,
                                &sessions[&protected],
                                arg,
                                serial,
                                pages.get(&(protected, active)),
                                tx.clone(),
                            )?);
                        }
                        "popup_ready" => {
                            if let Some(panel) = popup.as_mut()
                                && v["seq"] == panel.seq
                                && window.is_visible()
                            {
                                let _ = panel.view.focus();
                            }
                        }
                        "popup_event" | "dismiss" | "popup_link" => {
                            if let Some(panel) = popup.as_mut()
                                && v["seq"] == panel.seq
                            {
                                if cmd == "popup_link" {
                                    send(json!({"openLink":v["url"]}));
                                    popup.take();
                                } else if cmd == "dismiss" || v["data"]["close"] == true {
                                    popup.take();
                                } else {
                                    panel.layout(&window, &v["data"])?
                                }
                            }
                        }
                        "offer" => {
                            if id == active
                                && let Some(p) = pages.get(&(protected, active))
                                && let Some(store) = extensions::store_id(&p.url()?)
                            {
                                send(json!({"offer":store}));
                            }
                        }
                        "manager" => {
                            if let Some(session) = sessions.get_mut(&protected) {
                                session.sync()?;
                                send(json!({"items":session.items}));
                            } else {
                                send(json!({"items":extensions::list()?}));
                            }
                        }
                        "update_auto" => auto_update = v["arg"] == true,
                        "update_check" => {
                            if checking || staged || cfg!(feature = "smoke") {
                                return Ok(());
                            }
                            if protected {
                                send(json!({"update":{"state":"paused"}}));
                                return Ok(());
                            }
                            checking = true;
                            send(json!({"update":{"state":"checking"}}));
                            let proxy = direct.proxy();
                            let out = tx.clone();
                            thread::spawn(move || {
                                let info = update::check(&proxy).unwrap_or_else(
                                    |e| json!({"state":"error","message":e.to_string()}),
                                );
                                let _ = out.send_event(json!({"cmd":"update_result","info":info}));
                            });
                        }
                        "update_result" => {
                            checking = false;
                            staged = v["info"]["state"] == "ready";
                            send(json!({"update":v["info"]}));
                        }
                        "update_install" => {
                            ensure!(
                                staged && !cfg!(feature = "smoke"),
                                "Нет готового обновления"
                            );
                            ensure!(
                                !protected && !busy && !downloads.borrow().active(),
                                "Выключите TorNET и завершите загрузки и установку расширений"
                            );
                            update::schedule(true)?;
                            exiting = true;
                            pages.clear();
                            let _ = control.send(tor::Request::Quit);
                            if let Some(t) = worker.take() {
                                let _ = t.join();
                            }
                            *flow = ControlFlow::Exit;
                            return Ok(());
                        }
                        "init" => send(
                            json!({"version":update::VERSION,"testing":cfg!(feature="smoke"),"portable":std::env::current_exe()?.with_file_name("portable.flag").is_file(),"presets":tor::presets(),"config":tor::config(),"items":extensions::list()?}),
                        ),
                        "switch" => {
                            let next_mode = v["arg"] == true;
                            if next_mode == protected {
                                return Ok(());
                            }
                            if let Err(e) = direct.pause(next_mode) {
                                send(
                                    json!({"switchRejected":true,"error":format!("Не удалось переключить сеть: {e}")}),
                                );
                                return Ok(());
                            }
                            epoch += 1;
                            switch_epoch = epoch;
                            retries.clear();
                            for (tab, _) in pending.drain() {
                                send(json!({"napState":tab,"asleep":false}));
                            }
                            protected = next_mode;
                            for (&(is_tor, tab), p) in &pages {
                                if is_tor || sleeping.contains(&tab) {
                                    continue;
                                }
                                if protected {
                                    if native::suspend(p, tab, switch_epoch, tx.clone()).is_err() {
                                        let _ = native::lifecycle(p, true);
                                    }
                                } else if native::resume(p).is_err() {
                                    send(json!({"error":"Не удалось возобновить одну из вкладок"}));
                                }
                            }
                            active = id;
                            ready = false;
                            overlay = false;
                            control.send(tor::Request::Switch(epoch, protected))?;
                        }
                        "suspended" => {
                            if let Some(p) = pages.get(&(false, id)) {
                                if !protected && !sleeping.contains(&id) {
                                    // The user may have toggled back before TrySuspend completed.
                                    let _ = native::resume(p);
                                } else if v["epoch"] == switch_epoch && v["ok"] != true {
                                    native::lifecycle(p, true)?;
                                }
                            }
                        }
                        "new" => {
                            ensure!(protected && ready, "TorNET не подключён");
                            control.send(tor::Request::Renew)?;
                        }
                        "state" => {
                            if v["epoch"].as_u64() != Some(epoch) {
                                return Ok(());
                            }
                            ready = protected && v["status"]["ready"] == true;
                            if protected && !ready {
                                popup.take();
                            }
                            send(v.clone())
                        }
                        "save" => {
                            epoch += 1;
                            ready = false;
                            control.send(tor::Request::Configure(epoch, v["config"].clone()))?;
                        }
                        "overlay" => overlay = v["arg"] == true,
                        "select" => active = id,
                        "close" => {
                            pages.remove(&(protected, id));
                            sleeping.remove(&id);
                            pending.remove(&id);
                            blank_pages.remove(&id);
                            capture.remove(&id);
                            retries.remove(&id);
                        }
                        "back" | "forward" | "reload" => {
                            retries.remove(&active);
                            ensure!(can_browse(protected, ready), "Дождитесь подключения TorNET");
                            if let Some(p) = pages.get(&(protected, active)) {
                                match cmd {
                                    "back" => p.go_back()?,
                                    "forward" => p.go_forward()?,
                                    _ => p.reload()?,
                                }
                            }
                        }
                        "go" => {
                            ensure!(can_browse(protected, ready), "Дождитесь подключения TorNET");
                            ensure!(
                                v["protected"] == protected,
                                "Режим изменился. Повторите запрос."
                            );
                            let session = &sessions[&protected];
                            let options = v["options"].as_str();
                            let url = if let Some(extension) = options {
                                session.target(extension, false)?
                            } else {
                                destination(arg, v["mode"].as_str().unwrap_or(""))?
                            };
                            ensure!(
                                options.is_some() || allowed(&url, protected),
                                "Для адресов .onion включите TorNET в верхней панели"
                            );
                            active = id;
                            overlay = false;
                            if protected {
                                retries.insert(id, (url.clone(), None));
                            }
                            blank_pages.remove(&id);
                            if let Some(p) = pages.get(&(protected, id)) {
                                p.load_url(&url)?
                            } else {
                                let nav = tx.clone();
                                let title = tx.clone();
                                let builder = WebViewBuilder::new_with_web_context(
                                    &mut contexts[protected as usize],
                                )
                                .with_bounds(bounds(&window))
                                .with_visible(false);
                                let trusted = options.map(|_| {
                                    Url::parse(&url).unwrap().host_str().unwrap().to_string()
                                });
                                let offers = tx.clone();
                                let page=builder.with_environment(session.view.environment())
                                    .with_initialization_script(include_str!("../ui/store.js"))
                                    .with_ipc_handler(move|req|{
                                        if req.body()=="vexel-dismiss-popup" {
                                            let _=offers.send_event(json!({"cmd":"page_dismiss","id":id,"protected":protected}));
                                        } else if req.body()=="vexel-store-offer" && req.uri().scheme_str()==Some("https")
                                            && req.uri().host()==Some("chromewebstore.google.com"){
                                            let _=offers.send_event(json!({"cmd":"offer","id":id}));
                                        }
                                    })
                                    .with_navigation_handler(move|s|allowed(&s,protected) || (trusted.is_some() && Url::parse(&s).is_ok_and(|u|u.scheme()=="chrome-extension" && u.host_str()==trusted.as_deref())))
                                    .with_new_window_req_handler(|_,_|NewWindowResponse::Deny)
                                    .with_on_page_load_handler(move|event,url|{
                                        let loading=matches!(event,wry::PageLoadEvent::Started);
                                        let _=nav.send_event(json!({"cmd":"page","id":id,"url":url,"loading":loading,"store":extensions::store_id(&url)}));
                                    })
                                    .with_document_title_changed_handler(move|s|{
                                        let _=title.send_event(json!({"cmd":"page","id":id,"title":s}));
                                    })
                                    .build_as_child(&window).context("Вкладка")?;
                                native::watch_address(&page, id, tx.clone())?;
                                performance::watch_capture(&page, id, tx.clone())?;
                                native::shortcuts(&page, tx.clone())?;
                                downloads::Downloads::attach(
                                    &downloads,
                                    &page,
                                    protected,
                                    id,
                                    tx.clone(),
                                )?;
                                if protected {
                                    native::watch(&page, id, tx.clone())?;
                                }
                                page.load_url(&url).context("Переход")?;
                                pages.insert((protected, id), page);
                            }
                            send(
                                json!({"cmd":"page","id":id,"loading":true,"url":url,"store":extensions::store_id(&url)}),
                            );
                        }
                        "starting" => {
                            if let Some((url, nav)) = retries.get_mut(&id) {
                                if *nav == v["nav"].as_u64() {
                                    return Ok(());
                                }
                                if nav.is_none() && v["url"] == *url {
                                    *nav = v["nav"].as_u64();
                                } else {
                                    retries.remove(&id);
                                }
                            }
                        }
                        "finished" => {
                            if retries
                                .get(&id)
                                .is_some_and(|(_, key)| key.is_some() && *key == v["nav"].as_u64())
                            {
                                let (url, _) = retries.remove(&id).unwrap();
                                if protected
                                    && ready
                                    && v["retry"] == true
                                    && active == id
                                    && let Some(p) = pages.get(&(true, id))
                                {
                                    send(
                                        json!({"note":"Соединение прервано. Повторяю через Tor…"}),
                                    );
                                    p.load_url(&url)?;
                                }
                            }
                        }
                        "shortcut" => {
                            popup.take();
                            let _ = focus.focus();
                            send(json!({"shortcut":v["action"]}));
                        }
                        "downloads" | "download_changed" | "download_action" => {
                            if cmd == "download_action" {
                                ensure!(v["tor"] == protected, "Режим изменился");
                                if arg == "resume" {
                                    ensure!(can_browse(protected, ready), "Дождитесь подключения");
                                }
                                downloads::Downloads::action(
                                    &downloads,
                                    protected,
                                    v["key"].as_u64().context("Загрузка")?,
                                    arg,
                                )?;
                            }
                            if cmd != "download_changed" || v["tor"] == protected {
                                send(
                                    json!({"downloads":downloads.borrow().list(protected),"tor":protected,"started":v["started"]}),
                                );
                            }
                        }
                        "page" => {
                            if v["loading"] == true {
                                capture.remove(&id);
                            }
                            // A direct link to an attachment can leave a new WebView on about:blank.
                            if v["url"] == "about:blank" && v["loading"] == false {
                                if pages.keys().any(|key| key.1 == id) {
                                    blank_pages.insert(id);
                                }
                            } else if v["url"].is_string() {
                                blank_pages.remove(&id);
                            }
                            send(v.clone())
                        }
                        "folder" | "crx" | "store" | "lite" | "store_link" => {
                            ensure!(!busy, "Установка уже выполняется");
                            let mut expected = None;
                            let path = match cmd {
                                "store_link" => {
                                    ensure!(
                                        can_browse(protected, ready),
                                        "Дождитесь подключения TorNET"
                                    );
                                    expected = Some(extensions::store_input(arg)?);
                                    None
                                }
                                "lite" => {
                                    ensure!(
                                        can_browse(protected, ready),
                                        "Дождитесь подключения TorNET"
                                    );
                                    expected = Some("ddkjiahejlhfcafbddmgiahcphecmpfh".to_string());
                                    None
                                }
                                "folder" => rfd::FileDialog::new().pick_folder(),
                                "crx" => rfd::FileDialog::new()
                                    .add_filter("CRX3", &["crx"])
                                    .pick_file(),
                                _ => {
                                    ensure!(can_browse(protected, ready), "TorNET отключён");
                                    expected = Some(
                                        extensions::store_id(
                                            &pages
                                                .get(&(protected, active))
                                                .context("Вкладка")?
                                                .url()?,
                                        )
                                        .context("Откройте страницу расширения")?,
                                    );
                                    None
                                }
                            };
                            if path.is_none() && expected.is_none() {
                                return Ok(());
                            }
                            if let Some(store) = expected.as_ref() {
                                ensure!(
                                    !home.join("extensions").join(store).exists()
                                        && !home.join("disabled").join(store).exists(),
                                    "Уже установлено. Откройте меню расширений."
                                );
                            }
                            busy = true;
                            send(
                                json!({"note":"Загрузка и проверка расширения…","installing":true}),
                            );
                            let out = tx.clone();
                            let proxy = if protected {
                                tor::proxy()
                            } else {
                                direct.proxy()
                            };
                            thread::spawn(move || {
                                let error = extensions::install(path, expected, &proxy)
                                    .err()
                                    .map(|e| e.to_string());
                                let _ = out.send_event(json!({"cmd":"installed","error":error}));
                            });
                        }
                        "installed" | "toggle" | "delete" | "tor_access" => {
                            if cmd == "installed" {
                                busy = false;
                                if let Some(e) = v["error"].as_str() {
                                    anyhow::bail!("{e}")
                                }
                            } else {
                                ensure!(!busy, "Дождитесь установки");
                                if cmd == "delete" {
                                    for session in sessions.values() {
                                        session.uninstall(arg)?;
                                    }
                                }
                                if cmd == "tor_access" {
                                    extensions::set_tor_access(arg, v["allow"] == true)?;
                                } else {
                                    extensions::change(cmd, arg)?
                                }
                            }
                            for session in sessions.values_mut() {
                                session.sync()?;
                            }
                            let items = if let Some(session) = sessions.get(&protected) {
                                session.items.clone()
                            } else {
                                extensions::list()?
                            };
                            let failed = items
                                .as_array()
                                .unwrap()
                                .iter()
                                .any(|v| v["error"].is_string());
                            let note = if failed {
                                "Ошибка загрузки. Подробности в менеджере."
                            } else if !can_browse(protected, ready) {
                                "Изменения сохранены. Проверка после подключения."
                            } else {
                                "Изменения применены. Обновите открытые сайты."
                            };
                            send(json!({"items":items,"note":note,"added":cmd=="installed"}));
                        }
                        _ => {}
                    }
                    let key = (protected, active);
                    let next = (!overlay
                        && !blank_pages.contains(&active)
                        && can_browse(protected, ready)
                        && pages.contains_key(&key))
                    .then_some(key);
                    if next != visible {
                        if let Some(p) = visible.and_then(|k| pages.get(&k)) {
                            p.set_visible(false)?;
                        }
                        if let Some(p) = next.and_then(|k| pages.get(&k)) {
                            p.set_bounds(bounds(&window))?;
                            p.set_visible(true)?;
                        }
                        visible = next;
                    }
                    Ok(())
                })();
                if previous_popup != popup.as_ref().map(|p| p.seq) {
                    send(json!({"popup":popup.as_ref().map(|p| &p.id)}));
                }
                if let Err(e) = result {
                    send(json!({"error":format!("{e:#}")}))
                }
            }
            _ => {}
        }
    };
    el.run(handler)
}
#[test]
fn routing() {
    assert_eq!(
        destination("test.onion/a", "").unwrap(),
        "http://test.onion/a"
    );
    assert_eq!(
        destination("youtube.com", "").unwrap(),
        "https://www.youtube.com/"
    );
    assert_eq!(
        destination("youtube.com/watch?v=abc", "").unwrap(),
        "https://youtube.com/watch?v=abc"
    );
    assert!(destination("file:///C:/", "").is_err());
    assert!(destination("a & b", "").unwrap().contains("a+%26+b"));
    assert!(
        destination("example.org", "Claude")
            .unwrap()
            .contains("claude.ai")
    )
}

#[test]
fn separate_modes() {
    assert!(can_browse(false, false));
    assert!(!can_browse(true, false));
    assert!(can_browse(true, true));
    for q in [
        "example.onion",
        "HTTP://EXAMPLE.ONION.:8080/path",
        "example.onion:80?q=a",
    ] {
        let url = destination(q, "").unwrap();
        assert!(!allowed(&url, false));
        assert!(allowed(&url, true));
    }
    assert!(allowed("https://example.com/", false));
    assert!(!allowed("file:///C:/", true));
}

#[cfg(feature = "smoke")]
fn test_origin() -> Result<()> {
    use std::{
        io::{Read, Write},
        net::TcpListener,
    };
    let origin = TcpListener::bind(("127.0.0.1", 19058))?;
    thread::spawn(move || {
        let mut documents = 0;
        let mut ticks = 0;
        for mut client in origin.incoming().flatten() {
            let mut buf = [0; 4096];
            let _ = client.set_read_timeout(Some(std::time::Duration::from_secs(1)));
            let Ok(size) = client.read(&mut buf) else {
                continue;
            };
            let path = String::from_utf8_lossy(&buf[..size]);
            if path.starts_with("GET /download-test") {
                let start = path
                    .lines()
                    .filter_map(|line| {
                        line.to_ascii_lowercase()
                            .strip_prefix("range: bytes=")?
                            .split('-')
                            .next()?
                            .parse::<usize>()
                            .ok()
                    })
                    .next()
                    .unwrap_or(0);
                thread::spawn(move || {
                    let len = 1024 * 1024;
                    if start >= len {
                        return;
                    }
                    let status = if start > 0 {
                        format!(
                            "206 Partial Content\r\nContent-Range: bytes {start}-{}/{len}",
                            len - 1
                        )
                    } else {
                        "200 OK".into()
                    };
                    let _ = write!(
                        client,
                        "HTTP/1.1 {status}\r\nAccept-Ranges: bytes\r\nETag: \"sample\"\r\nContent-Disposition: attachment; filename=sample.txt\r\nContent-Type: application/octet-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        len - start
                    );
                    for i in (start..len).step_by(16384) {
                        if client
                            .write_all(&[b'A'; 16384][..16384.min(len - i)])
                            .is_err()
                        {
                            break;
                        }
                        thread::sleep(std::time::Duration::from_millis(45));
                    }
                });
                continue;
            }
            let body = if path.starts_with("GET /media-test ") {
                r#"<video muted autoplay></video><canvas></canvas><script>window.onload=()=>{const c=document.querySelector('canvas');document.querySelector('video').srcObject=c.captureStream(1);c.getContext('2d').fillRect(0,0,20,20);document.title='media-ready'}</script>"#.to_string()
            } else if path.starts_with("GET /bench?") {
                r#"<body style="height:3000px"><input id="draft"><script>
                const marker=Math.random().toString(36).slice(2);
                draft.value=marker;scrollTo(0,200);
                let tick=0;
                function update(){
                  const start=performance.now();
                  while(performance.now()-start<5){}
                  document.title=marker+' '+(++tick)+' '+draft.value+'@'+scrollY;
                }
                update();setInterval(update,250)
                </script>"#
                    .to_string()
            } else if path.starts_with("GET /single-page ") {
                "<script>setTimeout(()=>history.pushState({},'', '/details/second'),150)</script>"
                    .to_string()
            } else if path.starts_with("GET /filter?") {
                r#"<script>
                Promise.all(['/control.js','/xpopup/xpopup.js'].map(u=>fetch(u).then(r=>r.ok?'ok':'http').catch(()=>'blocked')))
                    .then(results=>document.title=location.search+' '+results.join(' '));
                </script>"#.to_string()
            } else if path.starts_with("GET /alive ") {
                ticks += 1;
                ticks.to_string()
            } else if path.starts_with("GET /test ") {
                documents += 1;
                format!(
                    r#"<script>
                  let counter=0;
                  setInterval(async()=>{{
                    counter++;
                    try {{
                        const response=await fetch('/alive',{{cache:'no-store'}});
                        document.title='doc-{documents} '+counter+' '+await response.text()
                    }} catch(e){{document.title='paused '+counter}}
                  }},200)
                </script>"#
                )
            } else {
                String::new()
            };
            let _ = write!(
                client,
                "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
        }
    });
    Ok(())
}
