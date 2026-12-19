//! Synchronize Vexel's enabled set with the actual WebView2 profile.
//! All COM objects stay on the window thread, including completion callbacks.
use crate::extensions;
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::{collections::HashMap, path::Path, sync::mpsc};
use tao::window::Window;
use webview2_com::{
    BrowserExtensionEnableCompletedHandler, BrowserExtensionRemoveCompletedHandler,
    Microsoft::Web::WebView2::Win32::*, ProfileAddBrowserExtensionCompletedHandler,
    ProfileGetBrowserExtensionsCompletedHandler, take_pwstr, wait_with_pump,
};
use windows::core::{BOOL, HSTRING, Interface, PWSTR};
use wry::{WebContext, WebView, WebViewBuilder, WebViewBuilderExtWindows, WebViewExtWindows};

type Extension = ICoreWebView2BrowserExtension;
fn identity(ext: &Extension) -> Result<String> {
    let mut name = PWSTR::null();
    unsafe {
        ext.Id(&mut name)?;
        Ok(take_pwstr(name))
    }
}
fn enabled(ext: &Extension) -> Result<bool> {
    let mut flag = BOOL::default();
    unsafe {
        ext.IsEnabled(&mut flag)?;
    }
    Ok(flag.as_bool())
}
fn enable(ext: &Extension, on: bool) -> Result<()> {
    if enabled(ext)? == on {
        return Ok(());
    }
    let (tx, rx) = mpsc::channel();
    unsafe {
        ext.Enable(
            on,
            &BrowserExtensionEnableCompletedHandler::create(Box::new(move |result| {
                let _ = tx.send(result);
                Ok(())
            })),
        )?
    }
    wait_with_pump(rx)??;
    ensure!(enabled(ext)? == on, "WebView2 не подтвердил переключение");
    Ok(())
}
fn remove(ext: &Extension) -> Result<()> {
    let (tx, rx) = mpsc::channel();
    unsafe {
        ext.Remove(&BrowserExtensionRemoveCompletedHandler::create(Box::new(
            move |result| {
                let _ = tx.send(result);
                Ok(())
            },
        )))?
    }
    wait_with_pump(rx)??;
    Ok(())
}
fn add(profile: &ICoreWebView2Profile7, path: &Path) -> Result<Extension> {
    let (tx, rx) = mpsc::channel();
    unsafe {
        profile.AddBrowserExtension(
            &HSTRING::from(path),
            &ProfileAddBrowserExtensionCompletedHandler::create(Box::new(move |result, ext| {
                let _ = tx.send(result.map(|()| ext));
                Ok(())
            })),
        )?;
    }
    wait_with_pump(rx)??.context("Расширение не зарегистрировано")
}
fn installed(profile: &ICoreWebView2Profile7) -> Result<HashMap<String, Extension>> {
    let (tx, rx) = mpsc::channel();
    unsafe {
        profile.GetBrowserExtensions(&ProfileGetBrowserExtensionsCompletedHandler::create(
            Box::new(move |result, list| {
                let _ = tx.send(result.map(|()| list));
                Ok(())
            }),
        ))?;
    }
    let list = wait_with_pump(rx)??.context("Нет списка расширений WebView2")?;
    let mut map = HashMap::new();
    let mut count = 0;
    unsafe {
        list.Count(&mut count)?;
        for i in 0..count {
            let ext = list.GetValueAtIndex(i)?;
            map.insert(identity(&ext)?, ext);
        }
    }
    Ok(map)
}
pub struct Session {
    pub view: WebView,
    profile: ICoreWebView2Profile7,
    ids: HashMap<String, String>,
    pub items: Value,
    protected: bool,
    mapping: std::path::PathBuf,
}
impl Session {
    pub fn create(
        window: &Window,
        ctx: &mut WebContext,
        args: String,
        protected: bool,
    ) -> Result<Self> {
        let view = WebViewBuilder::new_with_web_context(ctx)
            .with_additional_browser_args(args)
            .with_browser_extensions_enabled(true)
            .with_visible(false)
            .with_bounds(crate::bounds(window))
            .build_as_child(window)
            .context("Anchor")?;
        let profile = unsafe {
            view.controller()
                .CoreWebView2()?
                .cast::<ICoreWebView2_13>()?
                .Profile()?
                .cast::<ICoreWebView2Profile7>()?
        };
        let mapping = std::env::current_dir()?.join(if protected {
            "ids-tor.json"
        } else {
            "ids-direct.json"
        });
        let mut session = Self {
            view,
            profile,
            ids: std::fs::read(&mapping)
                .ok()
                .and_then(|b| serde_json::from_slice(&b).ok())
                .unwrap_or_default(),
            protected,
            mapping,
            items: json!([]),
        };
        session.sync().context("Sync")?;
        Ok(session)
    }
    pub fn sync(&mut self) -> Result<()> {
        let mut items = extensions::list()?;
        let mut found = installed(&self.profile).context("GetBrowserExtensions")?;
        let home = std::env::current_dir()?;
        let mut ids = HashMap::new();
        for row in items.as_array_mut().unwrap() {
            let id = row["id"].as_str().unwrap().to_string();
            let wanted = row["on"] == true && (!self.protected || row["torAllowed"] == true);
            let path = home.join("extensions").join(&id);
            let result = (|| -> Result<()> {
                let key = self.ids.get(&id).unwrap_or(&id);
                let ext = if let Some(ext) = found.remove(key) {
                    ext
                } else if !wanted {
                    return Ok(());
                } else {
                    // Pre-0.4 installs kept Chrome Store delivery metadata,
                    // rejected by the unpacked loader. Retain it outside the extension.
                    let metadata = path.join("_metadata");
                    if metadata.join("verified_contents.json").is_file() {
                        let backup = home.join("store-metadata");
                        std::fs::create_dir_all(&backup)?;
                        let stamp = std::time::SystemTime::now()
                            .duration_since(std::time::UNIX_EPOCH)?
                            .as_nanos();
                        std::fs::rename(metadata, backup.join(format!("{id}-{stamp}")))?;
                    }
                    add(&self.profile, &path)?
                };
                enable(&ext, wanted)?;
                let actual = identity(&ext)?;
                found.remove(&actual);
                if wanted {
                    row["loaded"] = json!(true);
                    row["popup"] = json!(extensions::entry(&id, true).is_ok());
                    row["settings"] = json!(extensions::entry(&id, false).is_ok());
                    ids.insert(id.clone(), actual.clone());
                } else {
                    ids.insert(id.clone(), actual);
                }
                Ok(())
            })();
            if let Err(e) = result {
                row["error"] = json!(format!("WebView2: {e:#}"));
            }
        }
        // WebView2 also reports built-in components. Never modify them.
        if self.ids != ids {
            std::fs::write(&self.mapping, serde_json::to_vec(&ids)?)?;
        }
        self.ids = ids;
        self.items = items;
        Ok(())
    }
    #[cfg(feature = "addon-test")]
    pub fn test_enabled(&self, id: &str) -> Result<bool> {
        let key = self.ids.get(id).map_or(id, String::as_str);
        installed(&self.profile)?
            .get(key)
            .map(enabled)
            .transpose()
            .map(Option::unwrap_or_default)
    }
    pub fn uninstall(&self, id: &str) -> Result<()> {
        if let Some(key) = self.ids.get(id)
            && let Some(ext) = installed(&self.profile)
                .context("GetBrowserExtensions")?
                .get(key)
        {
            remove(ext)?
        }
        Ok(())
    }
    pub fn target(&self, id: &str, popup: bool) -> Result<String> {
        let native = self.ids.get(id).context("Расширение не запущено")?;
        ensure!(
            self.items
                .as_array()
                .unwrap()
                .iter()
                .any(|v| v["id"] == id && v["loaded"] == true),
            "Расширение отключено"
        );
        Ok(format!(
            "chrome-extension://{native}/{}",
            extensions::entry(id, popup)?
        ))
    }
}
