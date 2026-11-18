use std::{
    fs::OpenOptions,
    io::{Read, Write},
    net::Shutdown,
    os::unix::{fs::OpenOptionsExt, net::UnixStream},
    path::Path,
};

use zygisk_api::api::{ZygiskApi, V4};

pub fn read(api: &mut ZygiskApi<'_, V4>) -> Result<Vec<u8>, String> {
    api.with_companion(read_response)
        .map_err(|err| format!("could not connect to CSC companion: {err:?}"))?
}

fn read_response(stream: &mut UnixStream) -> Result<Vec<u8>, String> {
    let mut status = [0];
    stream
        .read_exact(&mut status)
        .map_err(|err| format!("CSC companion status: {err}"))?;
    let mut response = Vec::new();
    stream
        .read_to_end(&mut response)
        .map_err(|err| format!("CSC companion payload: {err}"))?;
    match status[0] {
        0 => Ok(response),
        1 => Err(String::from_utf8_lossy(&response).into_owned()),
        _ => Err("invalid CSC companion response status".into()),
    }
}

pub fn serve(stream: &mut UnixStream) {
    let (status, response) = match read_factory() {
        Ok(data) => (0, data),
        Err(reason) => (1, reason.into_bytes()),
    };
    let _ = stream
        .write_all(&[status])
        .and_then(|()| stream.write_all(&response));
    let _ = stream.shutdown(Shutdown::Write);
}

fn read_factory() -> Result<Vec<u8>, String> {
    let mut value = [0u8; 92];
    let len = unsafe {
        libc::__system_property_get(c"mdc.system.path".as_ptr(), value.as_mut_ptr().cast())
    };
    let path = value
        .get(..len.max(0) as usize)
        .ok_or("invalid factory mdc.system.path")?;
    let directory = Path::new(std::str::from_utf8(path).map_err(|err| err.to_string())?);
    if !directory.is_absolute() {
        return Err("factory mdc.system.path is unavailable".into());
    }

    let path = directory.join("cscfeature.xml");
    let mut file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NONBLOCK)
        .open(&path)
        .map_err(|err| format!("could not open factory {}: {err}", path.display()))?;
    if !file.metadata().map_err(|err| err.to_string())?.is_file() {
        return Err("factory CSC is not a regular file".into());
    }
    let mut data = Vec::new();
    file.read_to_end(&mut data).map_err(|err| err.to_string())?;
    Ok(data)
}
