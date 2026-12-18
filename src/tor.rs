use anyhow::{Result, bail, ensure};
use serde_json::{Value, json};
use std::{
    fs,
    io::{BufRead, BufReader, Write},
    net::{SocketAddr, TcpStream},
    os::windows::process::CommandExt,
    path::Path,
    process::{Child, Command, Stdio},
    time::Duration,
};

// Do not conflict with the user's running browser during integration tests.
const SOCKS: u16 = if cfg!(feature = "smoke") { 19056 } else { 9050 };
const CONTROL: u16 = if cfg!(feature = "smoke") { 19057 } else { 9051 };
pub fn browser_args(template: &str) -> String {
    template.replace(":9050", &format!(":{SOCKS}"))
}
pub fn proxy() -> String {
    format!("socks5h://127.0.0.1:{SOCKS}")
}
#[derive(Default)]
struct Tor(Option<Child>);
impl Drop for Tor {
    fn drop(&mut self) {
        self.stop()
    }
}
fn lines(input: &str) -> Result<(Vec<String>, Vec<String>)> {
    ensure!(input.len() < 65536, "Список слишком длинный");
    let mut bridges = vec![];
    let mut plugins = vec![];
    for (i, line) in input.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let line = line.strip_prefix("Bridge ").unwrap_or(line);
        let mut parts = line.split_ascii_whitespace();
        let first = parts.next().unwrap_or("");
        let address = match first {
            "obfs4" | "snowflake" | "meek-azure" | "webtunnel" => {
                let plugin = "lyrebird";
                let first = if first == "meek-azure" {
                    "meek_lite"
                } else {
                    first
                };
                let exe = binary(plugin);
                let rule = if exe.contains(' ') {
                    format!("ClientTransportPlugin {first} exec ./lyrebird.exe")
                } else {
                    format!("ClientTransportPlugin {first} exec {exe}")
                };
                if !plugins.contains(&rule) {
                    plugins.push(rule)
                }
                parts.next().unwrap_or("")
            }
            _ => first,
        };
        ensure!(
            address.parse::<SocketAddr>().is_ok_and(|a| a.port() != 0)
                && line
                    .bytes()
                    .all(|b| (32..127).contains(&b) && !b"#\\\"".contains(&b))
                && parts.all(|s| s.contains('=')
                    || (s.len() == 40 && s.bytes().all(|b| b.is_ascii_hexdigit()))),
            "Строка {} — проверьте транспорт, IP:порт и параметры",
            i + 1
        );
        let line = line.replacen("meek-azure ", "meek_lite ", 1);
        bridges.push(format!("Bridge {line}"));
    }
    Ok((bridges, plugins))
}
fn binary(name: &str) -> String {
    let exe = std::env::current_exe().unwrap();
    let dir = exe.parent().unwrap();
    // Packaged builds must never embed or fall back to the build machine's paths.
    let root = if cfg!(any(debug_assertions, feature = "smoke")) && !dir.join("bin").is_dir() {
        Path::new(env!("CARGO_MANIFEST_DIR"))
    } else {
        dir
    };
    root.join(format!("bin/{name}.exe"))
        .to_string_lossy()
        .replace('\\', "/")
}
pub fn presets() -> Value {
    serde_json::from_str(include_str!("../bin/presets.json")).unwrap()
}
pub fn config() -> Value {
    fs::read("bridges.json")
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or(json!({"enabled":false,"list":""}))
}
impl Tor {
    fn stop(&mut self) {
        if let Some(mut c) = self.0.take() {
            let _ = c.kill();
            let _ = c.wait();
        }
    }
    fn apply(&mut self, v: &Value, start: bool) -> Result<()> {
        let on = v["enabled"] == true;
        let (b, p) = lines(v["list"].as_str().unwrap_or_default())?;
        ensure!(!on || !b.is_empty(), "Добавьте мост");
        let mut rc = format!(
            "DataDirectory tor-data\nSocksPort 127.0.0.1:{SOCKS}\nControlPort 127.0.0.1:{CONTROL}\nCookieAuthentication 1\nCookieAuthFile control.cookie\nUseBridges {}\n",
            on as u8
        );
        let dir = binary("tor").trim_end_matches("tor.exe").to_string();
        rc.push_str(&format!(
            r#"GeoIPFile "{dir}geoip"
GeoIPv6File "{dir}geoip6"
"#
        ));
        if on {
            for s in p.iter().chain(&b) {
                rc.push_str(&format!("{s}\n"))
            }
        }
        let exe = binary("tor");
        if on && rc.contains("exec ./lyrebird.exe") {
            let from = binary("lyrebird");
            let name = "lyrebird.exe";
            if !Path::new(name).exists() || std::fs::read(name)? != std::fs::read(&from)? {
                std::fs::copy(from, name)?;
            }
        }
        if Path::new(&exe).exists() {
            fs::write("candidate", &rc)?;
            let result = Command::new(&exe)
                .args(["--verify-config", "-f", "candidate"])
                .creation_flags(0x08000000)
                .output()?;
            let _ = fs::remove_file("candidate");
            ensure!(result.status.success(), "Tor отклонил конфигурацию")
        }
        fs::write("bridges.json", serde_json::to_vec_pretty(v)?)?;
        fs::write("torrc", rc)?;
        if !start {
            return Ok(());
        }
        self.stop();
        ensure!(Path::new(&exe).exists(), "Нет bin/tor.exe");
        self.0 = Some(
            Command::new(exe)
                .args([
                    "-f",
                    "torrc",
                    "--__OwningControllerProcess",
                    &std::process::id().to_string(),
                ])
                .creation_flags(0x08000000)
                .stdout(Stdio::from(fs::File::create("tor.log")?))
                .spawn()?,
        );
        Ok(())
    }
    pub fn running(&mut self) -> bool {
        self.0
            .as_mut()
            .is_some_and(|c| matches!(c.try_wait(), Ok(None)))
    }
}
fn command(r: &mut BufReader<TcpStream>, cmd: &str) -> Result<String> {
    write!(r.get_mut(), "{cmd}\r\n")?;
    let mut data = String::new();
    let mut multiline = false;
    loop {
        let mut line = String::new();
        ensure!(r.read_line(&mut line)? > 0, "Нет ответа Tor");
        if multiline {
            multiline = line.trim_end() != ".";
        } else if line.starts_with("250 ") {
            data.push_str(&line);
            return Ok(data);
        } else if line.starts_with("250+") {
            multiline = true;
        } else if !line.starts_with("250-") {
            bail!("Ошибка ControlPort")
        }
        data.push_str(&line);
    }
}
pub fn status(new: bool) -> Result<Value> {
    let s = TcpStream::connect_timeout(
        &SocketAddr::from(([127, 0, 0, 1], CONTROL)),
        Duration::from_millis(450),
    )?;
    s.set_read_timeout(Some(Duration::from_secs(2)))?;
    let mut r = BufReader::new(s);
    command(
        &mut r,
        &format!("AUTHENTICATE {}", hex::encode(fs::read("control.cookie")?)),
    )?;
    if new {
        command(&mut r, "SIGNAL NEWNYM")?;
    }
    let info = command(
        &mut r,
        "GETINFO status/bootstrap-phase circuit-status stream-status",
    )?;
    let progress = info
        .split("PROGRESS=")
        .nth(1)
        .and_then(|s| s.split_whitespace().next()?.parse::<u8>().ok())
        .unwrap_or_default();
    let ready = progress == 100;
    let mut country = "—".to_string();
    let stream = info.lines().rev().find_map(|line| {
        let mut fields = line.split_whitespace();
        if fields.nth(1)? == "SUCCEEDED" {
            fields.next()
        } else {
            None
        }
    });
    if let Some(id) = stream
        && let Some(path) = info
            .lines()
            .find(|l| l.starts_with(&format!("{id} BUILT ")))
            .and_then(|l| l.split_whitespace().nth(2))
        && let Some(fp) = path
            .rsplit(',')
            .next()
            .and_then(|x| x.strip_prefix('$'))
            .and_then(|s| s.get(..40))
        && fp.bytes().all(|b| b.is_ascii_hexdigit())
    {
        let ns = command(&mut r, &format!("GETINFO ns/id/{fp}")).unwrap_or_default();
        if let Some(ip) = ns
            .lines()
            .find(|l| l.starts_with("r "))
            .and_then(|l| l.split_whitespace().nth(6))
            && ip.parse::<std::net::IpAddr>().is_ok()
        {
            let geo = command(&mut r, &format!("GETINFO ip-to-country/{ip}")).unwrap_or_default();
            if let Some(code) = geo
                .lines()
                .next()
                .and_then(|l| l.split_once('='))
                .map(|x| x.1)
            {
                country = code.to_uppercase()
            }
        }
    }
    Ok(
        json!({"progress":progress,"ready":ready,"country":country,"bridge":config()["enabled"],"new":new}),
    )
}
#[test]
fn bridge_formats() {
    for t in ["", "snowflake ", "webtunnel ", "meek-azure ", "obfs4 "] {
        assert!(lines(&format!("{t}192.0.2.1:443")).is_ok())
    }
    assert!(lines("obfs4 localhost:0\nSocksPort 80").is_err());
}

// Only this worker owns the child. No ControlPort polling or timers in direct mode.
pub enum Request {
    Switch(u64, bool),
    Configure(u64, Value),
    Renew,
    Quit,
}
pub fn worker(rx: std::sync::mpsc::Receiver<Request>, notify: impl Fn(Value)) {
    use std::sync::mpsc::RecvTimeoutError;
    let mut process = Tor::default();
    let mut generation = 0;
    let mut enabled = false;
    let mut polling = false;
    loop {
        let request = if polling {
            rx.recv_timeout(Duration::from_secs(2))
        } else {
            rx.recv().map_err(|_| RecvTimeoutError::Disconnected)
        };
        let mut renew = false;
        let mut message = None;
        let mut failure = None;
        match request {
            Err(RecvTimeoutError::Disconnected) | Ok(Request::Quit) => break,
            Ok(Request::Switch(epoch, on)) => {
                generation = epoch;
                enabled = on;
                polling = on;
                if !on {
                    process.stop();
                    continue;
                }
                if let Err(e) = process.apply(&config(), true) {
                    failure = Some(e.to_string())
                }
            }
            Ok(Request::Configure(epoch, v)) => {
                generation = epoch;
                match process.apply(&v, enabled) {
                    Ok(()) => {
                        message = Some(if enabled {
                            "Настройки сохранены. Подключение…"
                        } else {
                            "Настройки мостов сохранены"
                        })
                    }
                    Err(e) => failure = Some(e.to_string()),
                }
            }
            Ok(Request::Renew) => renew = true,
            Err(RecvTimeoutError::Timeout) => {}
        }
        let mut state = json!({"ready":false});
        if enabled {
            if process.running() {
                polling = true;
                if let Ok(v) = status(renew) {
                    state = v
                }
            } else {
                state["offline"] = json!(true);
                polling = false;
                if failure.is_none() {
                    failure = Some("Tor остановлен. Проверьте настройки и порты 9050/9051.".into())
                }
            }
        }
        notify(
            json!({"cmd":"state","epoch":generation,"status":state,"error":failure,"note":message}),
        );
    }
}
