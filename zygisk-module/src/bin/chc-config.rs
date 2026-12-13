// WebUI and boot helper use fixed paths only.
#[path = "../config.rs"]
#[allow(dead_code)]
mod config;
#[path = "../global/mod.rs"]
mod global;

use config::{Config, MAX_CONFIG};
use std::{
    env,
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    os::{fd::AsRawFd, unix::fs::OpenOptionsExt},
    path::Path,
};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const LIVE: &str = "config.yml";
const BACKUP: &str = "config.yml.bak";

fn read(path: &Path) -> Result<Vec<u8>> {
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)?;
    if !file.metadata()?.is_file() {
        return Err("配置路径异常".into());
    }
    let mut bytes = Vec::new();
    file.take(MAX_CONFIG as u64 + 1).read_to_end(&mut bytes)?;
    if bytes.len() > MAX_CONFIG {
        return Err("配置超过 128 KiB".into());
    }
    Ok(bytes)
}

fn replace(dir: &Path, name: &str, data: &[u8]) -> Result<()> {
    let temp = dir.join(format!(".webui-{}", std::process::id()));
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&temp)?;
    let result = (|| -> Result<()> {
        file.write_all(data)?;
        file.sync_all()?;
        fs::rename(&temp, dir.join(name))?;
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(temp);
    }
    result
}

fn save(dir: &Path, expected: &[u8], data: &[u8]) -> Result<()> {
    if data.len() > MAX_CONFIG {
        return Err("配置超过 128 KiB".into());
    }
    Config::parse(data)?;
    global::validate(data)?;
    let lock = File::open(dir)?;
    // Android's std::fs::File::lock returns Unsupported. Closing the directory
    // descriptor releases the flock even when save returns early.
    // SAFETY: lock owns the descriptor throughout the call.
    while unsafe { libc::flock(lock.as_raw_fd(), libc::LOCK_EX) } != 0 {
        let err = io::Error::last_os_error();
        if err.kind() != io::ErrorKind::Interrupted {
            return Err(err.into());
        }
    }
    let live = dir.join(LIVE);
    if read(&live)? != expected {
        return Err("配置已被外部修改，请重新加载".into());
    }
    if expected == data {
        return Ok(());
    }
    if Config::parse(expected).is_ok() && global::validate(expected).is_ok() {
        replace(dir, BACKUP, expected)?;
    }
    if read(&live)? != expected {
        return Err("配置已变动，请重新加载".into());
    }
    replace(dir, LIVE, data)?;
    lock.sync_all()?;
    Ok(())
}

fn main() -> Result<()> {
    let dir = Path::new("/data/adb/samsung-chc-feature");
    let mut args = env::args().skip(1);
    match args.next().as_deref() {
        Some("apply-global") => global::apply(dir)?,
        Some("read") => io::stdout().write_all(&read(&dir.join(LIVE))?)?,
        Some("backup") => io::stdout().write_all(&read(&dir.join(BACKUP))?)?,
        Some("save") => {
            let len: usize = args.next().ok_or("缺少长度")?.parse()?;
            let mut buf = Vec::new();
            io::stdin()
                .take((2 * MAX_CONFIG + 1) as u64)
                .read_to_end(&mut buf)?;
            if len != buf.len() {
                return Err("传输不完整".into());
            }
            let pos = buf.iter().position(|b| *b == 0).ok_or("无效数据")?;
            let (before, after) = (&buf[..pos], &buf[pos + 1..]);
            save(dir, before, after)?;
        }
        _ => return Err("无效操作".into()),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn validates_and_preserves_previous_config() -> Result<()> {
        use std::os::unix::fs::PermissionsExt;
        let dir = env::temp_dir().join(format!("chc-test-{}", std::process::id()));
        fs::create_dir(&dir)?;
        let old = b"spoof: {}";
        let new = b"spoof: {app: {enabled: false}}";
        fs::write(dir.join(LIVE), old)?;
        assert!(save(&dir, old, b"spoof: []").is_err());
        assert!(save(&dir, old, &vec![0; MAX_CONFIG + 1]).is_err());
        save(&dir, old, new)?;
        assert!(save(&dir, old, old).is_err());
        assert_eq!(read(&dir.join(LIVE))?, new);
        assert_eq!(read(&dir.join(BACKUP))?, old);
        assert_eq!(
            fs::metadata(dir.join(LIVE))?.permissions().mode() & 0o777,
            0o600
        );
        fs::remove_dir_all(dir)?;
        Ok(())
    }
}
