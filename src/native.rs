use anyhow::Result;
use serde_json::{Value, json};
use tao::event_loop::EventLoopProxy;
use webview2_com::{
    CallDevToolsProtocolMethodCompletedHandler, Microsoft::Web::WebView2::Win32::*,
    NavigationCompletedEventHandler, NavigationStartingEventHandler, TrySuspendCompletedHandler,
};
use windows::core::{BOOL, Interface, w};
use wry::{WebView, WebViewExtWindows};
type Tx = EventLoopProxy<Value>;

// WebView2 calls and callbacks run on Tao's window thread.
fn core(page: &WebView) -> Result<ICoreWebView2_3> {
    Ok(unsafe { page.controller().CoreWebView2()?.cast()? })
}
#[cfg(feature = "addon-test")]
pub fn test_click(page: &WebView) -> Result<()> {
    let view = core(page)?;
    let handler = CallDevToolsProtocolMethodCompletedHandler::create(Box::new(|_, _| Ok(())));
    for args in [
        w!(r#"{"type":"mousePressed","x":10,"y":10,"button":"left","clickCount":1}"#),
        w!(r#"{"type":"mouseReleased","x":10,"y":10,"button":"left","clickCount":1}"#),
    ] {
        unsafe { view.CallDevToolsProtocolMethod(w!("Input.dispatchMouseEvent"), args, &handler)? };
    }
    Ok(())
}
pub fn suspend(page: &WebView, id: u64, epoch: u64, tx: Tx) -> Result<()> {
    page.set_visible(false)?;
    let view = core(page)?;
    let handler = TrySuspendCompletedHandler::create(Box::new(move |result, ok| {
        let _ = tx
            .send_event(json!({"cmd":"suspended","epoch":epoch,"id":id,"ok":result.is_ok() && ok}));
        Ok(())
    }));
    unsafe { view.TrySuspend(&handler)? }
    Ok(())
}
pub fn lifecycle(page: &WebView, frozen: bool) -> Result<()> {
    let view = core(page)?;
    let handler = CallDevToolsProtocolMethodCompletedHandler::create(Box::new(|_, _| Ok(())));
    let args = if frozen {
        w!(r#"{"state":"frozen"}"#)
    } else {
        w!(r#"{"state":"active"}"#)
    };
    unsafe {
        view.CallDevToolsProtocolMethod(w!("Page.setWebLifecycleState"), args, &handler)?;
    }
    Ok(())
}
pub fn resume(page: &WebView) -> Result<()> {
    let view = core(page)?;
    unsafe {
        view.Resume()?;
    }
    lifecycle(page, false)
}
fn transient(status: COREWEBVIEW2_WEB_ERROR_STATUS) -> bool {
    matches!(
        status,
        COREWEBVIEW2_WEB_ERROR_STATUS_CANNOT_CONNECT
            | COREWEBVIEW2_WEB_ERROR_STATUS_CONNECTION_ABORTED
            | COREWEBVIEW2_WEB_ERROR_STATUS_CONNECTION_RESET
            | COREWEBVIEW2_WEB_ERROR_STATUS_DISCONNECTED
            | COREWEBVIEW2_WEB_ERROR_STATUS_SERVER_UNREACHABLE
            | COREWEBVIEW2_WEB_ERROR_STATUS_HOST_NAME_NOT_RESOLVED
            | COREWEBVIEW2_WEB_ERROR_STATUS_TIMEOUT
            | COREWEBVIEW2_WEB_ERROR_STATUS_UNEXPECTED_ERROR
            | COREWEBVIEW2_WEB_ERROR_STATUS_UNKNOWN
    )
}

// Attach before navigating. The event loop only retries navigation IDs associated
// with an explicit address-bar GET. Never replay a form submission or bypass TLS.
pub fn watch(page: &WebView, id: u64, tx: Tx) -> Result<()> {
    let view = core(page)?;
    let start = tx.clone();
    let mut token = 0;
    unsafe {
        view.add_NavigationStarting(
            &NavigationStartingEventHandler::create(Box::new(move |_, args| {
                if let Some(args) = args {
                    let mut nav = 0;
                    args.NavigationId(&mut nav)?;
                    let mut uri = windows::core::PWSTR::null();
                    args.Uri(&mut uri)?;
                    let url = webview2_com::take_pwstr(uri);
                    let _ = start.send_event(json!({"cmd":"starting","id":id,"nav":nav,"url":url}));
                }
                Ok(())
            })),
            &mut token,
        )?;
        view.add_NavigationCompleted(&NavigationCompletedEventHandler::create(Box::new(move|_,args|{
            if let Some(args)=args{
                let mut nav=0;args.NavigationId(&mut nav)?;
                let mut success=BOOL::default();args.IsSuccess(&mut success)?;
                let mut code=0;
                if let Ok(details)=args.cast::<ICoreWebView2NavigationCompletedEventArgs2>(){details.HttpStatusCode(&mut code)?;}
                let mut error=COREWEBVIEW2_WEB_ERROR_STATUS_UNKNOWN;
                args.WebErrorStatus(&mut error)?;
                let retry=!success.as_bool()&&code==0&&transient(error);
                let _=tx.send_event(json!({"cmd":"finished","id":id,"nav":nav,"retry":retry,"errorCode":error.0}));
            }
            Ok(())
        })), &mut token)?;
    }
    Ok(())
}

#[test]
fn no_replay_for_cancel_or_tls() {
    assert!(!transient(COREWEBVIEW2_WEB_ERROR_STATUS_OPERATION_CANCELED));
    assert!(!transient(
        COREWEBVIEW2_WEB_ERROR_STATUS_CERTIFICATE_IS_INVALID
    ));
    assert!(transient(COREWEBVIEW2_WEB_ERROR_STATUS_CONNECTION_RESET));
}

// SourceChanged also fires for pushState/replaceState, including Store card
// changes that never start a full page load.
pub fn watch_address(page: &WebView, id: u64, tx: Tx) -> Result<()> {
    let mut token = 0;
    unsafe {
        core(page)?.add_SourceChanged(&webview2_com::SourceChangedEventHandler::create(Box::new(move|view,_|{
            if let Some(view)=view{
                let mut raw=windows::core::PWSTR::null();
                view.Source(&mut raw)?;
                let url=webview2_com::take_pwstr(raw);
                if crate::allowed(&url,true)||url.starts_with("chrome-extension://"){
                    let _=tx.send_event(json!({"cmd":"page","id":id,"url":url,"store":crate::extensions::store_id(&url)}));
                }
            }
            Ok(())
        })),&mut token)?;
    }
    Ok(())
}

pub fn shortcuts(view: &WebView, tx: Tx) -> Result<()> {
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, VK_CONTROL, VK_MENU, VK_SHIFT};
    let mut token = 0;
    unsafe {
        view.controller().add_AcceleratorKeyPressed(
            &webview2_com::AcceleratorKeyPressedEventHandler::create(Box::new(move |_, args| {
                if let Some(args) = args {
                    let mut kind = COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN;
                    args.KeyEventKind(&mut kind)?;
                    if kind != COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN
                        || GetKeyState(VK_MENU.0 as i32) < 0
                    {
                        return Ok(());
                    }
                    let shift = GetKeyState(VK_SHIFT.0 as i32) < 0;
                    let mut key = 0;
                    args.VirtualKey(&mut key)?;
                    let ctrl = GetKeyState(VK_CONTROL.0 as i32) < 0;
                    if !ctrl && !(key == 27 && shift) {
                        return Ok(());
                    }
                    let action = match (key, shift) {
                        (27, true) if !ctrl => "tasks",
                        (72, false) => "history",
                        (74, false) => "downloads",
                        (68, false) => "star",
                        (79, true) => "bookmarks",
                        (84, false) => "new",
                        (84, true) => "restore",
                        (87, false) => "close",
                        (76, false) => "address",
                        (9, false) => "next",
                        (9, true) => "previous",
                        _ => return Ok(()),
                    };
                    args.SetHandled(true)?;
                    let _ = tx.send_event(json!({"cmd":"shortcut","action":action}));
                }
                Ok(())
            })),
            &mut token,
        )?;
    }
    Ok(())
}
