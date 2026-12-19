use anyhow::{Context, Result, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use ring::{
    digest::{SHA256, digest},
    signature::*,
};
use serde_json::{Value, json};
use std::{
    fs,
    io::{Cursor, Read},
    path::{Path, PathBuf},
    time::Duration,
};
use url::Url;
const LIMIT: u64 = 128 << 20;
fn valid(id: &str) -> bool {
    id.len() == 32 && id.bytes().all(|b| matches!(b, b'a'..=b'p'))
}
pub fn store_id(page: &str) -> Option<String> {
    let u = Url::parse(page).ok()?;
    if u.scheme() != "https" || u.port().is_some() {
        return None;
    }
    let path = match u.host_str()? {
        "chromewebstore.google.com" => u.path().strip_prefix("/detail/")?,
        "chrome.google.com" => u.path().strip_prefix("/webstore/detail/")?,
        _ => return None,
    };
    path.split('/').find(|s| valid(s)).map(String::from)
}
pub fn store_input(value: &str) -> Result<String> {
    let s = value.trim();
    if valid(s) {
        return Ok(s.into());
    }
    store_id(s).context("Вставьте ссылку на расширение Chrome Web Store или его ID")
}
fn var(b: &mut &[u8]) -> Result<usize> {
    let mut n = 0;
    for shift in (0..35).step_by(7) {
        let c = b.read_byte()?;
        n |= ((c & 127) as usize) << shift;
        if c < 128 {
            return Ok(n);
        }
    }
    anyhow::bail!("protobuf")
}
trait Byte {
    fn read_byte(&mut self) -> Result<u8>;
}
impl Byte for &[u8] {
    fn read_byte(&mut self) -> Result<u8> {
        let mut a = [0];
        self.read_exact(&mut a)?;
        Ok(a[0])
    }
}
fn fields(mut b: &[u8]) -> Result<Vec<(usize, &[u8])>> {
    let mut v = vec![];
    while !b.is_empty() {
        let k = var(&mut b)?;
        ensure!(k % 8 == 2 && v.len() < 128, "CRX protobuf");
        let n = var(&mut b)?;
        v.push((k >> 3, b.split_off(..n).context("CRX length")?))
    }
    Ok(v)
}
fn der<'a>(b: &mut &'a [u8], tag: u8) -> Result<&'a [u8]> {
    ensure!(b.read_byte()? == tag, "DER");
    let mut n = b.read_byte()? as usize;
    if n >= 128 {
        let count = n - 128;
        ensure!((1..=4).contains(&count), "DER");
        n = 0;
        for _ in 0..count {
            n = n * 256 + b.read_byte()? as usize
        }
    }
    b.split_off(..n).context("DER length")
}
fn unpack(data: &[u8], dst: &Path, expected: Option<&str>) -> Result<String> {
    ensure!(
        data.len() > 12 && &data[..8] == b"Cr24\x03\0\0\0",
        "Нужен CRX3"
    );
    let n = u32::from_le_bytes(data[8..12].try_into()?) as usize;
    let (header, archive) = data[12..].split_at_checked(n).context("CRX header")?;
    let h = fields(header)?;
    let signed = h.iter().find(|x| x.0 == 10000).context("SignedData")?.1;
    let id = fields(signed)?
        .into_iter()
        .find(|x| x.0 == 1)
        .context("CRX id")?
        .1;
    let name: String = hex::encode(id)
        .bytes()
        .map(|b| (b'a' + (b as char).to_digit(16).unwrap() as u8) as char)
        .collect();
    ensure!(
        valid(&name) && expected.is_none_or(|x| x == name),
        "ID не совпадает"
    );
    let msg = [
        b"CRX3 SignedData\0".as_slice(),
        &(signed.len() as u32).to_le_bytes(),
        signed,
        archive,
    ]
    .concat();
    // Chromium components/crx_file/crx_verifier.cc, production publisher SPKI.
    const STORE_KEY: &str = "61f7f2a6bfcf74cd0bc1fe2497cc9b04254c658f79f2145392867ea8366367cf";
    let mut publisher = false;
    let mut legacy = false;
    let mut verified_key = None;
    for (k, proof) in h.into_iter().filter(|x| matches!(x.0, 2 | 3)) {
        let p = fields(proof)?;
        let mut key = p.iter().find(|x| x.0 == 1).context("key")?.1;
        let hash = digest(&SHA256, key);
        let google = k == 3 && hex::encode(hash) == STORE_KEY;
        if !google && &hash.as_ref()[..16] != id {
            continue;
        }
        let sig = p.iter().find(|x| x.0 == 2).context("signature")?.1;
        let public_key = key;
        let mut spki = der(&mut key, 48)?;
        der(&mut spki, 48)?;
        let raw = der(&mut spki, 3)?.strip_prefix(&[0]).context("SPKI")?;
        let old_rsa = k == 2 && sig.len() < 256;
        let alg: &dyn VerificationAlgorithm = if old_rsa {
            &RSA_PKCS1_1024_8192_SHA256_FOR_LEGACY_USE_ONLY
        } else if k == 2 {
            &RSA_PKCS1_2048_8192_SHA256
        } else {
            &ECDSA_P256_SHA256_ASN1
        };
        if UnparsedPublicKey::new(alg, raw).verify(&msg, sig).is_ok() {
            if google {
                publisher = true;
            } else {
                verified_key = Some(STANDARD.encode(public_key));
                legacy = old_rsa;
            }
        }
    }
    let verified_key = verified_key.context("Невалидная подпись CRX3")?;
    ensure!(
        (expected.is_none() && !legacy) || publisher,
        "Не подтверждена подпись Chrome Web Store"
    );
    let mut z = zip::ZipArchive::new(Cursor::new(archive))?;
    ensure!(z.len() < 15000, "Слишком много файлов");
    let mut left = LIMIT * 2;
    for i in 0..z.len() {
        let mut f = z.by_index(i)?;
        let rel = f.enclosed_name().context("ZIP path")?;
        ensure!(
            !f.is_symlink()
                && rel
                    .components()
                    .all(|c| matches!(c, std::path::Component::Normal(_)))
                && !rel.to_string_lossy().contains(':'),
            "ZIP path"
        );
        // Store-only signatures are already checked above. Chromium rejects
        // _metadata when installing an unpacked directory.
        if rel.starts_with("_metadata") {
            continue;
        }
        let out = dst.join(rel);
        if f.is_dir() {
            continue;
        }
        fs::create_dir_all(out.parent().context("ZIP")?)?;
        let size = std::io::copy(
            &mut (&mut f).take(left + 1),
            &mut fs::File::create_new(out)?,
        )?;
        left = left.checked_sub(size).context("ZIP limit")?;
    }
    let mut m = manifest(dst)?;
    // Preserve the actual store ID when loading from any portable path.
    m["key"] = json!(verified_key);
    fs::write(dst.join("manifest.json"), serde_json::to_vec_pretty(&m)?)?;
    Ok(name)
}
fn regular_entry(path: &Path) -> Result<fs::Metadata> {
    use std::os::windows::fs::MetadataExt;
    let meta = fs::symlink_metadata(path)?;
    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
    ensure!(
        meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0,
        "Ссылки и точки повторной обработки запрещены"
    );
    Ok(meta)
}
fn copy_dir(src: &Path, dst: &Path, left: &mut u64, count: &mut usize, depth: usize) -> Result<()> {
    ensure!(depth <= 48, "Слишком много вложенных папок");
    ensure!(!dst.starts_with(src), "Выберите папку расширения");
    fs::create_dir_all(dst)?;
    for item in fs::read_dir(src)? {
        let e = item?;
        let p = e.path();
        let d = dst.join(e.file_name());
        *count += 1;
        ensure!(*count <= 15000, "Слишком много файлов");
        let meta = regular_entry(&p)?;
        if e.file_name() == "_metadata" {
            continue;
        }
        if meta.is_dir() {
            copy_dir(&p, &d, left, count, depth + 1)?
        } else {
            *left = left.checked_sub(meta.len()).context("Limit")?;
            fs::copy(p, d)?;
        }
    }
    Ok(())
}
fn manifest(p: &Path) -> Result<Value> {
    let file = p.join("manifest.json");
    let meta = regular_entry(&file)?;
    ensure!(
        meta.is_file() && meta.len() <= 4 << 20,
        "Недопустимый manifest.json"
    );
    let v: Value = serde_json::from_slice(&fs::read(file)?)?;
    ensure!(
        v["manifest_version"] == 3 && v["name"].is_string() && v["version"].is_string(),
        "Нужен manifest.json версии 3"
    );
    Ok(v)
}

fn display_name(path: &Path, m: &Value) -> String {
    let name = m["name"].as_str().unwrap_or_default();
    if let Some(key) = name
        .strip_prefix("__MSG_")
        .and_then(|v| v.strip_suffix("__"))
    {
        for locale in ["ru", "en"] {
            if let Ok(data) = fs::read(path.join("_locales").join(locale).join("messages.json"))
                && let Ok(v) = serde_json::from_slice::<Value>(&data)
                && let Some(s) = v[key]["message"].as_str()
            {
                return s.into();
            }
        }
        return m["short_name"].as_str().unwrap_or(key).into();
    }
    name.into()
}
fn icon(root: &Path, m: &Value) -> Option<String> {
    for icons in [&m["action"]["default_icon"], &m["icons"]] {
        let path = icons.as_str().or_else(|| {
            icons
                .as_object()?
                .iter()
                .filter_map(|(size, file)| {
                    Some((size.parse::<u32>().ok()?.abs_diff(40), file.as_str()?))
                })
                .min_by_key(|v| v.0)
                .map(|v| v.1)
        });
        if let Some(name) = path {
            let relative = name.trim_start_matches('/');
            if relative.contains([':', '\\']) || relative.split('/').any(|p| p == "..") {
                continue;
            }
            let file = root.join(relative);
            if file.is_file() && file.metadata().ok()?.len() <= 256 * 1024 {
                let bytes = fs::read(file).ok()?;
                let kind = if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
                    "png"
                } else if bytes.starts_with(&[255, 216, 255]) {
                    "jpeg"
                } else {
                    continue;
                };
                return Some(format!(
                    "data:image/{kind};base64,{}",
                    STANDARD.encode(bytes)
                ));
            }
        }
    }
    None
}
fn tor_flag(id: &str) -> PathBuf {
    Path::new("disabled").join(format!("{id}.tor-allowed"))
}
pub fn set_tor_access(id: &str, allow: bool) -> Result<()> {
    ensure!(
        valid(id) && Path::new("extensions").join(id).is_dir(),
        "Расширение не найдено"
    );
    if allow {
        fs::write(tor_flag(id), [])?;
    } else if tor_flag(id).exists() {
        fs::remove_file(tor_flag(id))?;
    }
    Ok(())
}
pub fn list() -> Result<Value> {
    let mut out = vec![];
    for dir in ["extensions", "disabled"] {
        fs::create_dir_all(dir)?;
        for entry in fs::read_dir(dir)? {
            let e = entry?;
            let id = e.file_name().to_string_lossy().into_owned();
            if !valid(&id) || !e.file_type()?.is_dir() {
                continue;
            }
            let on =
                dir == "extensions" && !Path::new("disabled").join(format!("{id}.off")).exists();
            match manifest(&e.path()){
                Ok(m)=>out.push(json!({"id":id,"torAllowed":tor_flag(&id).is_file(),"name":display_name(&e.path(),&m),"version":m["version"],"icon":icon(&e.path(),&m),"popup":m["action"]["default_popup"].is_string(),"settings":m["options_ui"]["page"].is_string()||m["options_page"].is_string(),"on":on})),
                Err(err)=>out.push(json!({"id":id,"name":id,"on":false,"error":err.to_string()}))
            }
        }
    }
    Ok(json!(out))
}
pub fn entry(id: &str, popup: bool) -> Result<String> {
    ensure!(valid(id), "ID");
    let path = Path::new("extensions").join(id);
    let m = manifest(&path)?;
    let raw = if popup {
        m["action"]["default_popup"]
            .as_str()
            .context("У расширения нет всплывающего меню")?
    } else {
        m["options_ui"]["page"]
            .as_str()
            .or_else(|| m["options_page"].as_str())
            .context("У расширения нет настроек")?
    };
    let relative = raw.trim_start_matches('/');
    let file = relative.split(['?', '#']).next().unwrap_or_default();
    ensure!(
        !file.contains([':', '\\', '%'])
            && file.split('/').all(|c| !matches!(c, "" | ".."))
            && path.join(file).is_file(),
        "Файл меню или настроек не найден"
    );
    Ok(relative.to_string())
}
pub fn grants_tab(id: &str) -> bool {
    valid(id)
        && manifest(&Path::new("extensions").join(id)).is_ok_and(|m| {
            m["permissions"]
                .as_array()
                .is_some_and(|p| p.iter().any(|s| s == "activeTab" || s == "tabs"))
        })
}
pub fn change(action: &str, id: &str) -> Result<()> {
    ensure!(valid(id), "ID");
    let path = Path::new("extensions").join(id);
    let old = Path::new("disabled").join(id);
    let off = Path::new("disabled").join(format!("{id}.off"));
    if action == "delete" {
        if tor_flag(id).exists() {
            fs::remove_file(tor_flag(id))?;
        }
        fs::remove_dir_all(if old.exists() { old } else { path })?;
        if off.exists() {
            fs::remove_file(off)?
        }
    } else if old.exists() {
        fs::rename(old, path)?
    } else if off.exists() {
        fs::remove_file(off)?
    } else {
        ensure!(path.is_dir(), "Расширение не найдено");
        fs::write(off, [])?;
    }
    Ok(())
}
pub fn install(src: Option<PathBuf>, expected: Option<String>, proxy: &str) -> Result<()> {
    let stage = std::env::current_dir()?.join("incoming");
    if stage.exists() {
        fs::remove_dir_all(&stage)?
    }
    fs::create_dir(&stage)?;
    let id = match src {
        Some(p) if p.is_dir() => {
            regular_entry(&p)?;
            manifest(&p)?;
            copy_dir(
                &p.canonicalize()?,
                &stage.canonicalize()?,
                &mut (LIMIT * 2),
                &mut 0,
                0,
            )?;
            digest(&SHA256, p.to_string_lossy().as_bytes())
                .as_ref()
                .iter()
                .map(|b| (b'a' + b % 16) as char)
                .collect()
        }
        other => {
            let mut data = vec![];
            if let Some(p) = other {
                fs::File::open(p)?.take(LIMIT + 1).read_to_end(&mut data)?;
            } else {
                let id = expected.as_deref().context("ID")?;
                let builder = reqwest::blocking::Client::builder();
                let client = builder
                    .proxy(reqwest::Proxy::all(proxy)?)
                    .https_only(true)
                    .timeout(Duration::from_secs(120))
                    .build()?;
                ensure!(valid(id), "Недопустимый ID");
                for version in ["159.0.0.0", "140.0.0.0"] {
                    let response=client.get(format!("https://clients2.google.com/service/update2/crx?response=redirect&prodversion={version}&acceptformat=crx3&x=id%3D{id}%26installsource%3Dondemand%26uc")).send()?;
                    if !response.status().is_success() || response.status().as_u16() == 204 {
                        continue;
                    }
                    data.clear();
                    response.take(LIMIT + 1).read_to_end(&mut data)?;
                    if data.starts_with(b"Cr24") {
                        break;
                    }
                }
                ensure!(
                    data.starts_with(b"Cr24"),
                    "Магазин не предоставил файл CRX3. Проверьте ссылку и доступность расширения."
                );
            }
            ensure!(data.len() as u64 <= LIMIT, "CRX > 128 MiB");
            unpack(&data, &stage, expected.as_deref())?
        }
    };
    manifest(&stage)?;
    ensure!(
        !Path::new("disabled").join(&id).exists() && !Path::new("extensions").join(&id).exists(),
        "Уже установлено"
    );
    if tor_flag(&id).exists() {
        fs::remove_file(tor_flag(&id))?;
    }
    fs::rename(stage, Path::new("extensions").join(id))?;
    Ok(())
}
#[test]
fn import_limits() -> Result<()> {
    let root = std::env::temp_dir().join(format!(
        "vexel-import-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_nanos()
    ));
    fs::create_dir(&root)?;
    let src = root.join("source");
    let dst = root.join("copy");
    fs::create_dir(&src)?;
    fs::write(src.join("item"), b"abcd")?;
    let limited = copy_dir(&src, &dst, &mut 3, &mut 0, 0);
    let full = copy_dir(&src, &dst, &mut 8, &mut 15000, 0);
    let nested = copy_dir(&src, &src.join("nested"), &mut 8, &mut 0, 0);
    let overflow = copy_dir(&src, &dst, &mut 8, &mut 0, 49);
    let untouched = !dst.join("item").exists();
    let normal = copy_dir(&src, &dst, &mut 4, &mut 0, 0);
    let copied = fs::read(dst.join("item"));
    fs::remove_dir_all(&root)?;
    assert!(limited.is_err() && full.is_err() && nested.is_err() && overflow.is_err());
    assert!(untouched);
    normal?;
    assert_eq!(copied?, b"abcd");
    Ok(())
}
#[test]
fn store() {
    let id = "a".repeat(32);
    assert!(
        store_id(&format!(
            "https://chromewebstore.google.com/detail/test/{id}?hl=en"
        ))
        .is_some()
    );
    assert!(store_id(&format!("https://example.org/detail/{id}")).is_none());
    assert_eq!(
        store_input(&format!(
            "https://chromewebstore.google.com/detail/{id}/reviews?hl=ru"
        ))
        .unwrap(),
        id
    );
    assert!(
        store_input(&format!(
            "https://chromewebstore.google.com.invalid/detail/name/{id}"
        ))
        .is_err()
    );
    assert!(store_input("https://chromewebstore.google.com/").is_err());
    assert!(unpack(b"fake", Path::new("."), None).is_err())
}
