use std::{
    fs::OpenOptions,
    io::{self, Read, Write},
    os::unix::{fs::OpenOptionsExt, net::UnixStream},
};

use zygisk_api::api::{ZygiskApi, V4};

use crate::config::Config;

const CONFIG_PATH: &str = "/data/adb/samsung-chc-feature/config.yml";
const MAX_CONFIG: usize = 128 * 1024;

pub fn read(api: &mut ZygiskApi<'_, V4>) -> Option<Config> {
    let data = api
        .with_companion(read_response)
        .map_err(|err| log::warn!("Could not connect to config companion: {err:?}"))
        .ok()?
        .map_err(|err| log::warn!("Could not read config from companion: {err}"))
        .ok()?;
    Config::parse(&data)
        .map_err(|err| log::warn!("Invalid config.yml: {err}"))
        .ok()
}

fn read_response(stream: &mut UnixStream) -> io::Result<Vec<u8>> {
    let mut header = [0; 4];
    stream.read_exact(&mut header)?;
    let len = u32::from_le_bytes(header) as usize;
    if len > MAX_CONFIG {
        return Err(io::Error::other("configuration unavailable or oversized"));
    }
    let mut data = vec![0; len];
    stream.read_exact(&mut data)?;
    Ok(data)
}

pub fn serve(stream: &mut UnixStream) {
    match read_file() {
        Ok(data) => {
            let len = (data.len() as u32).to_le_bytes();
            let _ = stream
                .write_all(&len)
                .and_then(|()| stream.write_all(&data));
        }
        Err(_) => {
            let _ = stream.write_all(&u32::MAX.to_le_bytes());
        }
    }
}

fn read_file() -> io::Result<Vec<u8>> {
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(CONFIG_PATH)?;
    let meta = file.metadata()?;
    if !meta.is_file() || meta.len() > MAX_CONFIG as u64 {
        return Err(io::Error::other("invalid config file"));
    }
    let mut data = Vec::new();
    file.take(MAX_CONFIG as u64 + 1).read_to_end(&mut data)?;
    if data.len() > MAX_CONFIG {
        return Err(io::Error::other("config file too large"));
    }
    Ok(data)
}
