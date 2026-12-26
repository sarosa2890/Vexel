//! GitHub is transport only. Trust the embedded Ed25519 key and a fixed file list.
use anyhow::{Context, Result, ensure};
use ring::{digest, signature};
use serde_json::{Value, json};
use std::{
    fs,
    io::{Cursor, Read},
    os::windows::{fs::MetadataExt, process::CommandExt},
    path::{Path, PathBuf},
    process::Command,
    time::Duration,
};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
const WORK: &str = ".vexel-update";
const MAX: u64 = 128 * 1024 * 1024;
const REPO: &str = "https://github.com/sarosa2890/Vexel/releases/download";
const FILES: &[&str] = &[
    "README.txt",
    "bin/geoip",
    "bin/geoip6",
    "bin/lyrebird.exe",
    "bin/presets.json",
    "bin/tor.exe",
    "bin/docs/conjure.txt",
    "bin/docs/libevent.txt",
    "bin/docs/lyrebird.txt",
    "bin/docs/openssl.txt",
    "bin/docs/tor.txt",
    "bin/docs/zlib.txt",
    "licenses/jetbrains-mono-LICENSE.txt",
    "licenses/lucide-LICENSE.txt",
    "licenses/lucide-static-LICENSE.txt",
    "licenses/manrope-LICENSE.txt",
    "licenses/lobe-icons-LICENSE.txt",
    "licenses/rajdhani-LICENSE.txt",
    "Vexel.exe",
];

fn version(s: &str) -> Result<[u16; 3]> {
    let mut parts = s.split('.');
    let mut v = [0; 3];
    for part in &mut v {
        let token = parts.next().context("Версия")?;
        *part = token.parse()?;
        ensure!(part.to_string() == token, "Некорректная версия");
    }
    ensure!(parts.next().is_none(), "Некорректная версия");
    Ok(v)
}
fn verify<'a>(meta: &'a Value, current: &str, key: &[u8]) -> Result<&'a str> {
    let v = meta["version"].as_str().context("Версия")?;
    ensure!(version(v)? > version(current)?, "Обновление устарело");
    let zip = meta["zip"].as_str().context("ZIP")?;
    let setup = meta["setup"].as_str().context("Setup")?;
    for hash in [zip, setup] {
        ensure!(hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit()));
    }
    let sig = hex::decode(meta["signature"].as_str().unwrap_or_default())?;
    signature::UnparsedPublicKey::new(&signature::ED25519, key)
        .verify(format!("Vexel-win64-v1|{v}|{zip}|{setup}").as_bytes(), &sig)
        .map_err(|_| anyhow::anyhow!("Подпись обновления недействительна"))?;
    Ok(v)
}
fn public_key() -> Result<Vec<u8>> {
    Ok(hex::decode(include_str!("../packaging/update.pub").trim())?)
}
fn validate(meta: &Value, bytes: &[u8], current: &str) -> Result<String> {
    let v = verify(meta, current, &public_key()?)?;
    ensure!(
        hex::encode(digest::digest(&digest::SHA256, bytes)) == meta["zip"],
        "Неверная контрольная сумма"
    );
    Ok(v.into())
}
fn fetch(client: &reqwest::blocking::Client, url: &str, max: u64) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    client
        .get(url)
        .send()?
        .error_for_status()?
        .take(max + 1)
        .read_to_end(&mut bytes)?;
    ensure!(bytes.len() as u64 <= max, "Слишком большой файл");
    Ok(bytes)
}
pub fn root() -> Result<PathBuf> {
    let exe = std::env::current_exe()?;
    ensure!(
        exe.file_name()
            .is_some_and(|s| s.eq_ignore_ascii_case("Vexel.exe")),
        "Обновление доступно в сборке Vexel.exe"
    );
    Ok(exe.parent().context("Каталог Vexel")?.into())
}
fn regular(p: &Path) -> Result<bool> {
    match fs::symlink_metadata(p) {
        Ok(m) => {
            ensure!(
                m.file_attributes() & 0x400 == 0,
                "Точка повторной обработки: {}",
                p.display()
            );
            Ok(true)
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e.into()),
    }
}
fn directory(p: &Path) -> Result<()> {
    if !regular(p)? {
        fs::create_dir(p)?
    }
    ensure!(p.is_dir(), "Нет каталога {}", p.display());
    Ok(())
}
fn limited(path: &Path, max: u64) -> Result<Vec<u8>> {
    ensure!(regular(path)? && path.is_file());
    let mut data = Vec::new();
    fs::File::open(path)?.take(max + 1).read_to_end(&mut data)?;
    ensure!(data.len() as u64 <= max);
    Ok(data)
}
fn store(dir: &Path, name: &str, data: &[u8]) -> Result<()> {
    use std::io::Write;
    let tmp = dir.join(format!("{name}.part"));
    regular(&tmp)?;
    if tmp.exists() {
        fs::remove_file(&tmp)?
    }
    let mut f = fs::File::create_new(&tmp)?;
    f.write_all(data)?;
    f.sync_all()?;
    drop(f);
    fs::rename(tmp, dir.join(name))?;
    Ok(())
}
pub fn check(proxy: &str) -> Result<Value> {
    if let Ok(dir) = root().map(|r| r.join(WORK))
        && regular(&dir)?
        && let Ok((v, _)) = read_package(&dir, VERSION)
    {
        return Ok(json!({"state":"ready","version":v}));
    }
    let client = reqwest::blocking::Client::builder()
        .https_only(true)
        .user_agent(concat!("Vexel/", env!("CARGO_PKG_VERSION")))
        .proxy(reqwest::Proxy::all(proxy)?)
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(150))
        .build()?;
    let latest: Value = serde_json::from_slice(&fetch(
        &client,
        "https://api.github.com/repos/sarosa2890/Vexel/releases/latest",
        1024 * 1024,
    )?)?;
    let v = latest["tag_name"]
        .as_str()
        .and_then(|s| s.strip_prefix('v'))
        .context("Нет версии GitHub")?;
    if version(v)? <= version(VERSION)? {
        return Ok(json!({"state":"current"}));
    }
    let dir = root()?.join(WORK);
    directory(&dir)?;
    let link = format!("{REPO}/v{v}");
    let data = fetch(&client, &format!("{link}/update.json"), 4096)?;
    let meta: Value = serde_json::from_slice(&data)?;
    ensure!(
        verify(&meta, VERSION, &public_key()?)? == v,
        "Неверная версия"
    );
    let archive = fetch(&client, &format!("{link}/Vexel-{v}-Portable-x64.zip"), MAX)?;
    validate(&meta, &archive, VERSION)?;
    store(&dir, "package.zip", &archive)?;
    store(&dir, "update.json", &data)?;
    Ok(json!({"state":"ready","version":v}))
}
fn read_package(dir: &Path, current: &str) -> Result<(String, Vec<u8>)> {
    let meta = serde_json::from_slice(&limited(&dir.join("update.json"), 4096)?)?;
    let bytes = limited(&dir.join("package.zip"), MAX)?;
    Ok((validate(&meta, &bytes, current)?, bytes))
}
fn prepare(root: &Path, bytes: &[u8]) -> Result<PathBuf> {
    let work = root.join(WORK);
    directory(&work)?;
    let run = work.join(format!(
        "txn-{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_nanos()
    ));
    fs::create_dir(&run)?;
    for base in [root, &run] {
        for sub in ["bin", "bin/docs", "licenses"] {
            directory(&base.join(sub))?
        }
    }
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes))?;
    let mut total = 0;
    for name in FILES {
        let dest = root.join(name);
        if regular(&dest)? {
            ensure!(dest.is_file())
        }
        let mut entry = zip.by_name(name)?;
        ensure!(entry.is_file() && entry.size() <= MAX);
        total += entry.size();
        ensure!(total <= MAX * 2);
        let mut out = fs::File::create_new(run.join(name))?;
        let size = entry.size();
        ensure!(std::io::copy(&mut (&mut entry).take(size + 1), &mut out)? == size);
        out.sync_all()?;
    }
    Ok(run)
}
fn restore(root: &Path, run: &Path) -> Result<()> {
    for name in FILES.iter().rev() {
        if run.join(name).exists() {
            continue;
        }
        let old = run.join(format!("{name}.bak"));
        let dest = root.join(name);
        if old.is_file() {
            fs::rename(old, dest)?
        } else if run.join(format!("{name}.new")).exists() && dest.is_file() {
            fs::remove_file(dest)?
        }
    }
    Ok(())
}
fn replace(root: &Path, run: &Path, launch: impl FnOnce() -> Result<()>) -> Result<()> {
    let attempt = (|| -> Result<()> {
        for name in FILES {
            let dest = root.join(name);
            if regular(&dest)? {
                let backup = run.join(format!("{name}.bak"));
                fs::copy(&dest, &backup)?;
            } else {
                fs::File::create_new(run.join(format!("{name}.new")))?;
            }
            fs::rename(run.join(name), dest)?;
        }
        launch()
    })();
    if let Err(e) = attempt {
        restore(root, run).with_context(|| {
            format!(
                "Сохранена резервная копия в {} после ошибки {e}",
                run.display()
            )
        })?;
        let _ = fs::remove_dir_all(run);
        return Err(e);
    }
    Ok(())
}
pub fn schedule(restart: bool) -> Result<()> {
    let root = root()?;
    let work = root.join(WORK);
    directory(&work)?;
    let helper = work.join("apply.exe");
    let bytes = fs::read(std::env::current_exe()?)?;
    store(&work, "apply.exe", &bytes)?;
    Command::new(helper)
        .current_dir(&work)
        .arg("--vexel-apply")
        .arg(std::process::id().to_string())
        .arg(if restart { "restart" } else { "close" })
        .spawn()?;
    Ok(())
}
fn wait_parent(pid: u32) -> Result<()> {
    use windows_sys::Win32::System::Threading::{OpenProcess, WaitForSingleObject};
    unsafe {
        let h = OpenProcess(0x00100000, 0, pid);
        if h.is_null() {
            let err = std::io::Error::last_os_error();
            if err.raw_os_error() == Some(87) {
                return Ok(());
            }
            return Err(err.into());
        }
        let status = WaitForSingleObject(h, 90000);
        windows_sys::Win32::Foundation::CloseHandle(h);
        ensure!(status == 0, "Закройте Vexel для обновления");
    }
    Ok(())
}
pub fn apply() -> Result<()> {
    let exe = std::env::current_exe()?;
    let work = exe.parent().context("Нет каталога обновления")?;
    ensure!(
        work.file_name().is_some_and(|n| n == WORK)
            && exe.file_name().is_some_and(|n| n == "apply.exe")
    );
    let root = work.parent().context("Нет Vexel")?;
    ensure!(regular(work)?);
    let mut args = std::env::args_os().skip(2);
    let pid = args.next().context("PID")?.to_string_lossy().parse()?;
    let restart = args.next().is_some_and(|a| a == "restart");
    wait_parent(pid)?;
    let app = root.join("Vexel.exe");
    ensure!(fs::read(&app)? == fs::read(&exe)?, "Версия уже изменилась");
    let (v, bytes) = read_package(work, VERSION)?;
    let run = prepare(root, &bytes)?;
    replace(root, &run, || {
        let status = Command::new(&app)
            .current_dir(root)
            .args(["--vexel-probe", &v])
            .status()?;
        ensure!(
            status.success(),
            "Проверка запуска новой версии не пройдена"
        );
        if restart {
            let mut child = Command::new(&app).current_dir(root).spawn()?;
            std::thread::sleep(Duration::from_secs(2));
            ensure!(
                child.try_wait()?.is_none(),
                "Новая версия завершилась при запуске"
            );
        }
        Ok(())
    })?;
    if !root.join("portable.flag").exists()
        && root.join("Uninstall.exe").exists()
        && std::env::var_os("LOCALAPPDATA")
            .is_some_and(|base| PathBuf::from(base).join("Programs/Vexel") == root)
    {
        let reg = PathBuf::from(std::env::var_os("SystemRoot").context("Windows")?)
            .join("System32/reg.exe");
        let _ = Command::new(reg)
            .creation_flags(0x08000000)
            .args([
                "add",
                r"HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\Vexel",
                "/v",
                "DisplayVersion",
                "/t",
                "REG_SZ",
                "/d",
                &v,
                "/f",
                "/reg:64",
            ])
            .status();
    }
    for name in ["package.zip", "update.json"] {
        let _ = fs::remove_file(work.join(name));
    }
    let _ = fs::remove_dir_all(run);
    Ok(())
}

#[cfg(test)]
#[path = "update_tests.rs"]
mod tests;
