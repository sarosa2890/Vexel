use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::{cell::RefCell, collections::BTreeMap, path::PathBuf, rc::Rc};
use tao::event_loop::EventLoopProxy;
use webview2_com::{
    DownloadStartingEventHandler, Microsoft::Web::WebView2::Win32::*, StateChangedEventHandler,
};
use windows::core::{BOOL, Interface, PWSTR};
use wry::{WebView, WebViewExtWindows};

type Tx = EventLoopProxy<Value>;
#[derive(Default)]
pub struct Downloads {
    last: u64,
    owners: BTreeMap<u64, u64>,
    jobs: BTreeMap<u64, (bool, ICoreWebView2DownloadOperation)>,
}
fn path(op: &ICoreWebView2DownloadOperation) -> windows::core::Result<PathBuf> {
    let mut raw = PWSTR::null();
    unsafe {
        op.ResultFilePath(&mut raw)?;
    }
    Ok(webview2_com::take_pwstr(raw).into())
}
fn snapshot(id: u64, op: &ICoreWebView2DownloadOperation) -> Result<Value> {
    let mut state = COREWEBVIEW2_DOWNLOAD_STATE_IN_PROGRESS;
    let (mut bytes, mut total) = (0, -1);
    let mut resume = BOOL::default();
    let mut reason = COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON_NONE;
    unsafe {
        op.State(&mut state)?;
        op.BytesReceived(&mut bytes)?;
        op.TotalBytesToReceive(&mut total)?;
        if state == COREWEBVIEW2_DOWNLOAD_STATE_INTERRUPTED {
            op.CanResume(&mut resume)?;
            op.InterruptReason(&mut reason)?;
        }
    }
    let status = if state == COREWEBVIEW2_DOWNLOAD_STATE_COMPLETED {
        "done"
    } else if state == COREWEBVIEW2_DOWNLOAD_STATE_IN_PROGRESS {
        "running"
    } else if reason == COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON_USER_CANCELED {
        "cancelled"
    } else if resume.as_bool() {
        "paused"
    } else {
        "failed"
    };
    let file = path(op)?;
    let name = file.file_name().unwrap_or_default().to_string_lossy();
    Ok(json!({"key":id,"name":name,"bytes":bytes,"total":total,"status":status}))
}
impl Downloads {
    pub fn attach(
        shared: &Rc<RefCell<Self>>,
        page: &WebView,
        tor: bool,
        tab: u64,
        tx: Tx,
    ) -> Result<()> {
        let weak = Rc::downgrade(shared);
        let mut token = 0;
        unsafe {
            page.controller()
                .CoreWebView2()?
                .cast::<ICoreWebView2_4>()?
                .add_DownloadStarting(
                    &DownloadStartingEventHandler::create(Box::new(move |_, args| {
                        let (Some(shared), Some(args)) = (weak.upgrade(), args) else {
                            return Ok(());
                        };
                        let op = args.DownloadOperation()?;
                        #[cfg(feature = "library-test")]
                        {
                            let name = if shared.borrow().last == 0 {
                                "sample.txt"
                            } else {
                                "cancel.txt"
                            };
                            let dest = std::env::current_dir().unwrap().join(name);
                            args.SetResultFilePath(&windows::core::HSTRING::from(
                                dest.as_os_str(),
                            ))?;
                        }
                        args.SetHandled(true)?;
                        let changed = tx.clone();
                        let mut event = 0;
                        op.add_StateChanged(
                            &StateChangedEventHandler::create(Box::new(move |_, _| {
                                let _ =
                                    changed.send_event(json!({"cmd":"download_changed","tor":tor}));
                                Ok(())
                            })),
                            &mut event,
                        )?;
                        let mut store = shared.borrow_mut();
                        store.last += 1;
                        let key = store.last;
                        store.jobs.insert(key, (tor, op));
                        store.owners.insert(key, tab);
                        let _ = tx
                            .send_event(json!({"cmd":"download_changed","tor":tor,"started":true}));
                        Ok(())
                    })),
                    &mut token,
                )?;
        }
        Ok(())
    }
    pub fn active(&self) -> bool {
        self.jobs.iter().any(|(&id, (_, op))| {
            snapshot(id, op).map_or(true, |row| {
                row["status"] == "running" || row["status"] == "paused"
            })
        })
    }
    pub fn busy(&self, tab: u64) -> bool {
        self.owners.iter().any(|(key, id)| {
            *id == tab
                && self.jobs.get(key).is_some_and(|(_, op)| {
                    let mut state = COREWEBVIEW2_DOWNLOAD_STATE_IN_PROGRESS;
                    unsafe {
                        let _ = op.State(&mut state);
                    }
                    state == COREWEBVIEW2_DOWNLOAD_STATE_IN_PROGRESS
                })
        })
    }
    pub fn list(&self, tor: bool) -> Vec<Value> {
        self.jobs
            .iter()
            .rev()
            .filter(|(_, (mode, _))| *mode == tor)
            .filter_map(|(&k, (_, op))| snapshot(k, op).ok())
            .collect()
    }
    pub fn action(shared: &Rc<RefCell<Self>>, tor: bool, key: u64, action: &str) -> Result<()> {
        let (mode, op) = shared
            .borrow()
            .jobs
            .get(&key)
            .cloned()
            .context("Загрузка не найдена")?;
        ensure!(mode == tor, "Сменился режим");
        let row = snapshot(key, &op)?;
        match action {
            "pause" if row["status"] == "running" => unsafe { op.Pause()? },
            "resume" if row["status"] == "paused" => unsafe { op.Resume()? },
            "cancel" if row["status"] == "running" || row["status"] == "paused" => unsafe {
                op.Cancel()?
            },
            "forget" if row["status"] != "running" && row["status"] != "paused" => {
                shared.borrow_mut().jobs.remove(&key);
                shared.borrow_mut().owners.remove(&key);
            }
            "reveal" if row["status"] == "done" => {
                let file = path(&op)?;
                ensure!(
                    file.is_absolute() && file.is_file(),
                    "Файл перемещён или удалён"
                );
                let explorer = PathBuf::from(std::env::var_os("SystemRoot").context("Windows")?)
                    .join("explorer.exe");
                std::process::Command::new(explorer)
                    .arg("/select,")
                    .arg(file)
                    .spawn()?;
            }
            _ => anyhow::bail!("Состояние загрузки изменилось"),
        }
        Ok(())
    }
}
