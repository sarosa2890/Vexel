use super::*;
use ring::signature::{Ed25519KeyPair, KeyPair};

#[test]
fn signed_versions() {
    for s in [
        "1.0",
        "1.2.3.4",
        "../1.0.0",
        "1.0.0-beta",
        "01.0.0",
        "V1.0.0",
        "1.2.-1",
    ] {
        assert!(version(s).is_err())
    }
    assert!(version("1.10.0").unwrap() > version("1.9.9").unwrap());
    let pair = Ed25519KeyPair::from_seed_unchecked(&[23; 32]).unwrap();
    let key = pair.public_key().as_ref();
    let hash = "a".repeat(64);
    let sig = pair.sign(format!("Vexel-win64-v1|1.0.0|{hash}|{hash}").as_bytes());
    let mut info = json!({"version":"1.0.0","zip":hash,"setup":hash,"signature":hex::encode(sig)});
    assert!(verify(&info, "0.9.0", key).is_ok());
    assert!(verify(&info, "1.0.0", key).is_err());
    assert!(verify(&info, "1.1.0", key).is_err());
    assert!(verify(&info, "0.9.0", &public_key().unwrap()).is_err());
    info["zip"] = json!("0".repeat(64));
    assert!(verify(&info, "0.9.0", key).is_err());
}
#[test]
fn failed_launch_rolls_back() -> Result<()> {
    let root = std::env::temp_dir().join(format!(
        "vexel-rollback-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_nanos()
    ));
    let run = root.join("staging");
    for f in FILES {
        fs::create_dir_all(root.join(f).parent().unwrap())?;
        fs::create_dir_all(run.join(f).parent().unwrap())?;
        fs::write(run.join(f), b"new")?;
        if *f != "README.txt" {
            fs::write(root.join(f), b"previous")?
        }
    }
    fs::write(root.join("portable.flag"), b"")?;
    fs::create_dir(root.join("Data"))?;
    fs::write(root.join("Data/bridges.json"), b"settings")?;
    assert!(replace(&root, &run, || anyhow::bail!("launch failed")).is_err());
    assert!(!root.join("README.txt").exists());
    for f in &FILES[1..] {
        assert_eq!(fs::read(root.join(f))?, b"previous")
    }
    assert!(root.join("portable.flag").exists());
    assert_eq!(fs::read(root.join("Data/bridges.json"))?, b"settings");
    fs::remove_dir_all(root)?;
    Ok(())
}
#[test]
#[ignore = "uses the GitHub release API"]
fn github_check() -> Result<()> {
    let proxy = crate::direct::Direct::start()?;
    let reply = check(&proxy.proxy())?;
    assert!(matches!(reply["state"].as_str(), Some("current" | "ready")));
    Ok(())
}
#[test]
#[ignore = "requires local signed packages and two fresh 0.9 fixtures"]
fn signed_upgrade() -> Result<()> {
    let base = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let dir = base.join("dist");
    let meta = serde_json::from_slice(&fs::read(dir.join("update.json"))?)?;
    let mut bytes = fs::read(dir.join(format!("Vexel-{VERSION}-Portable-x64.zip")))?;
    assert_eq!(validate(&meta, &bytes, "0.9.0")?, VERSION);
    bytes[7] ^= 1;
    assert!(validate(&meta, &bytes, "0.9.0").is_err());
    bytes[7] ^= 1;
    for variant in ["portable", "setup"] {
        let root = base.join("target/upgrade10").join(variant);
        ensure!(root.join("fixture.test").is_file());
        let portable = variant == "portable";
        ensure!(root.join("portable.flag").is_file() == portable);
        let run = prepare(&root, &bytes)?;
        replace(&root, &run, || Ok(()))?;
        for f in FILES {
            assert_eq!(
                digest::digest(&digest::SHA256, &fs::read(root.join(f))?).as_ref(),
                digest::digest(
                    &digest::SHA256,
                    &fs::read(base.join("target/package/app").join(f))?
                )
                .as_ref()
            )
        }
        ensure!(root.join("portable.flag").is_file() == portable);
        fs::remove_dir_all(run)?;
    }
    Ok(())
}
