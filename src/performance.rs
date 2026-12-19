use anyhow::Result;
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use tao::event_loop::EventLoopProxy;
use webview2_com::{
    GetProcessExtendedInfosCompletedHandler, Microsoft::Web::WebView2::Win32::*,
    TrySuspendCompletedHandler,
};
use windows::core::{BOOL, Interface};
use windows_sys::Win32::{
    Foundation::*,
    System::{Diagnostics::ToolHelp::*, Power::*, ProcessStatus::*, Threading::*},
};
use wry::{WebView, WebViewExtWindows};
type Tx = EventLoopProxy<Value>;

pub fn audio(page: &WebView) -> bool {
    let mut playing = BOOL::default();
    let result = unsafe {
        page.controller()
            .CoreWebView2()
            .and_then(|v| v.cast::<ICoreWebView2_8>())
            .and_then(|v| v.IsDocumentPlayingAudio(&mut playing))
    };
    result.is_err() || playing.as_bool()
}

pub fn suspend(page: &WebView, id: u64, tor: bool, token: u64, tx: Tx) -> Result<()> {
    let handler = TrySuspendCompletedHandler::create(Box::new(move |result, ok| {
        let _ = tx.send_event(
            json!({"cmd":"nap_result","id":id,"tor":tor,"token":token,"ok":result.is_ok()&&ok}),
        );
        Ok(())
    }));
    unsafe {
        page.controller()
            .CoreWebView2()?
            .cast::<ICoreWebView2_3>()?
            .TrySuspend(&handler)?;
    }
    Ok(())
}

pub fn on_battery() -> bool {
    let mut power = SYSTEM_POWER_STATUS::default();
    unsafe {
        GetSystemPowerStatus(&mut power) != 0
            && (power.ACLineStatus == 0 || power.SystemStatusFlag == 1)
    }
}

// Query only while the panel is open. Frame identities belong to one WebView2 environment.
pub fn sample(pages: &HashMap<(bool, u64), WebView>, tor: bool, tx: Tx) {
    let mut frames = HashMap::new();
    let mut environment = None;
    for (&(mode, id), page) in pages {
        if mode != tor {
            continue;
        }
        environment.get_or_insert_with(|| page.environment());
        let mut frame = 0;
        unsafe {
            if page
                .controller()
                .CoreWebView2()
                .and_then(|v| v.cast::<ICoreWebView2_20>())
                .and_then(|v| v.FrameId(&mut frame))
                .is_ok()
            {
                frames.insert(frame, id);
            }
        }
    }
    if let Some(env) = environment.and_then(|e| e.cast::<ICoreWebView2Environment13>().ok()) {
        let callback = tx.clone();
        let handler = GetProcessExtendedInfosCompletedHandler::create(Box::new(move |_, infos| {
            let mut ids = HashMap::new();
            if let Some(infos) = infos {
                unsafe {
                    let mut count = 0;
                    let _ = infos.Count(&mut count);
                    for i in 0..count {
                        let Ok(info) = infos.GetValueAtIndex(i) else {
                            continue;
                        };
                        let mut pid = 0;
                        if info
                            .ProcessInfo()
                            .and_then(|p| p.ProcessId(&mut pid))
                            .is_err()
                        {
                            continue;
                        }
                        let Ok(it) = info.AssociatedFrameInfos().and_then(|c| c.GetIterator())
                        else {
                            continue;
                        };
                        let mut valid = BOOL::default();
                        let _ = it.HasCurrent(&mut valid);
                        while valid.as_bool() {
                            let mut frame = 0;
                            if it
                                .GetCurrent()
                                .and_then(|f| f.cast::<ICoreWebView2FrameInfo2>())
                                .and_then(|f| f.FrameId(&mut frame))
                                .is_ok()
                                && let Some(id) = frames.get(&frame)
                            {
                                ids.insert(*id, pid as u32);
                            }
                            if it.MoveNext(&mut valid).is_err() {
                                break;
                            }
                        }
                    }
                }
            }
            collect(callback.clone(), tor, ids);
            Ok(())
        }));
        if unsafe { env.GetProcessExtendedInfos(&handler) }.is_ok() {
            return;
        }
    }
    collect(tx, tor, HashMap::new());
}

fn collect(tx: Tx, tor: bool, ids: HashMap<u64, u32>) {
    std::thread::spawn(move || {
        let mut children = HashMap::<u32, Vec<u32>>::new();
        unsafe {
            let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
            if snapshot != INVALID_HANDLE_VALUE {
                let mut e = PROCESSENTRY32W {
                    dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
                    ..Default::default()
                };
                let mut ok = Process32FirstW(snapshot, &mut e);
                while ok != 0 {
                    children
                        .entry(e.th32ParentProcessID)
                        .or_default()
                        .push(e.th32ProcessID);
                    ok = Process32NextW(snapshot, &mut e);
                }
                CloseHandle(snapshot);
            }
        }
        let mut pending = vec![std::process::id()];
        let mut visited = HashSet::new();
        let mut processes = Vec::new();
        while let Some(pid) = pending.pop() {
            if !visited.insert(pid) {
                continue;
            }
            pending.extend(children.remove(&pid).unwrap_or_default());
            if let Some(row) = usage(pid) {
                processes.push(row)
            }
        }
        let _=tx.send_event(json!({"cmd":"metrics","tor":tor,"ids":ids,"processes":processes,"cores":std::thread::available_parallelism().map_or(1,usize::from)}));
    });
}
fn usage(pid: u32) -> Option<Value> {
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_VM_READ, 0, pid);
        if handle.is_null() {
            return None;
        }
        let mut mem = PROCESS_MEMORY_COUNTERS::default();
        let mut times = [FILETIME::default(); 4];
        let ok = GetProcessMemoryInfo(handle, &mut mem, std::mem::size_of_val(&mem) as u32) != 0
            && GetProcessTimes(
                handle,
                &mut times[0],
                &mut times[1],
                &mut times[2],
                &mut times[3],
            ) != 0;
        CloseHandle(handle);
        let ticks = |t: FILETIME| ((t.dwHighDateTime as u64) << 32) | t.dwLowDateTime as u64;
        ok.then(||json!({"pid":pid,"ram":mem.WorkingSetSize,"ms":(ticks(times[2])+ticks(times[3])) as f64/10000.0}))
    }
}

// Conservatively keep the document awake after a capture request, even if muted.
pub fn watch_capture(page: &WebView, id: u64, tx: Tx) -> Result<()> {
    let mut token = 0;
    unsafe {
        page.controller().CoreWebView2()?.add_PermissionRequested(
            &webview2_com::PermissionRequestedEventHandler::create(Box::new(move |_, args| {
                if let Some(args) = args {
                    let mut kind = COREWEBVIEW2_PERMISSION_KIND_UNKNOWN_PERMISSION;
                    args.PermissionKind(&mut kind)?;
                    if matches!(
                        kind,
                        COREWEBVIEW2_PERMISSION_KIND_CAMERA
                            | COREWEBVIEW2_PERMISSION_KIND_MICROPHONE
                    ) {
                        let _ = tx.send_event(json!({"cmd":"capture","id":id}));
                    }
                }
                Ok(())
            })),
            &mut token,
        )?;
    }
    Ok(())
}
