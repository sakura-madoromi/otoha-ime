//! 本机专用的命名管道。仅允许同一用户、会话与程序映像，禁止远端与模拟。
//! 许可证：GPL-3.0-or-later
use super::{
    preferences,
    worker::{Pool, Reply, Request, Session},
};
use anyhow::{Context, Result, ensure};
use serde::{Serialize, de::DeserializeOwned};
use sha2::{Digest, Sha256};
use std::{
    fs::{File, OpenOptions},
    io::{self, Read, Write},
    os::windows::{
        fs::OpenOptionsExt,
        io::{AsRawHandle, FromRawHandle},
        process::CommandExt,
    },
    process::{Command, Stdio},
    ptr::null_mut,
    sync::Arc,
    thread,
    time::Duration,
};
use windows_sys::Win32::{
    Foundation::*,
    Security::{Authorization::*, *},
    Storage::FileSystem::*,
    System::{Pipes::*, RemoteDesktop::ProcessIdToSessionId, Threading::*},
};
use zeroize::Zeroizing;

const LIMIT: usize = 2 * 1024 * 1024;
fn put(file: &mut File, v: &impl Serialize) -> Result<()> {
    let data = Zeroizing::new(serde_json::to_vec(v)?);
    ensure!(data.len() <= LIMIT, "消息过长");
    file.write_all(&(data.len() as u32).to_le_bytes())?;
    file.write_all(&data)?;
    Ok(())
}
fn get<T: DeserializeOwned>(file: &mut File) -> Result<T> {
    let mut len = [0u8; 4];
    file.read_exact(&mut len)?;
    let n = u32::from_le_bytes(len) as usize;
    ensure!(n <= LIMIT, "消息过长");
    let mut buf = Zeroizing::new(vec![0; n]);
    file.read_exact(&mut buf)?;
    Ok(serde_json::from_slice(&buf)?)
}
pub fn call(file: &mut File, req: &Request) -> Result<Reply> {
    put(file, req)?;
    get(file)
}
fn session(pid: u32) -> Result<u32> {
    let mut value = 0;
    ensure!(
        unsafe { ProcessIdToSessionId(pid, &mut value) } != 0,
        "无法识别会话"
    );
    Ok(value)
}
fn name() -> Result<String> {
    let exe = std::env::current_exe()?;
    let home = preferences::home().context("缺少本地数据目录")?;
    let key = format!(
        "v1:{exe:?}:{home:?}:{:?}:{}",
        exe.metadata()?.modified()?,
        session(std::process::id())?
    );
    Ok(format!(
        r"\\.\pipe\Otoha.TSF.{:x}",
        Sha256::digest(key.as_bytes())
    ))
}

fn identity(pid: u32) -> Result<(Vec<u16>, Vec<usize>)> {
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        ensure!(!process.is_null(), "进程不可用");
        let mut image = vec![0; 32768];
        let mut n = image.len() as u32;
        let mut token = null_mut();
        let ok = QueryFullProcessImageNameW(process, 0, image.as_mut_ptr(), &mut n) != 0
            && OpenProcessToken(process, TOKEN_QUERY, &mut token) != 0;
        CloseHandle(process);
        ensure!(ok, "无法核对进程身份");
        image.truncate(n as usize);
        let mut user = vec![0usize; 128];
        let ok = GetTokenInformation(
            token,
            TokenUser,
            user.as_mut_ptr().cast(),
            (user.len() * size_of::<usize>()) as u32,
            &mut n,
        );
        CloseHandle(token);
        ensure!(ok != 0, "无法核对用户");
        Ok((image, user))
    }
}
fn verify(file: &File, server: bool) -> Result<()> {
    let mut pid = 0;
    let raw = file.as_raw_handle();
    let ok = unsafe {
        if server {
            GetNamedPipeServerProcessId(raw, &mut pid)
        } else {
            GetNamedPipeClientProcessId(raw, &mut pid)
        }
    };
    let own = std::process::id();
    ensure!(ok != 0 && session(pid)? == session(own)?, "会话不匹配");
    let (a, u) = identity(pid)?;
    let (b, v) = identity(own)?;
    let sid = |data: &[usize]| unsafe { (*data.as_ptr().cast::<TOKEN_USER>()).User.Sid };
    ensure!(
        a == b && unsafe { EqualSid(sid(&u), sid(&v)) } != 0,
        "对端身份不匹配"
    );
    Ok(())
}
pub fn connect() -> Result<File> {
    let path = name()?;
    let mut launched = false;
    for _ in 0..100 {
        match OpenOptions::new()
            .read(true)
            .write(true)
            .security_qos_flags(SECURITY_IDENTIFICATION)
            .open(&path)
        {
            Ok(file) => {
                verify(&file, true)?;
                return Ok(file);
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                if !launched {
                    Command::new(std::env::current_exe()?)
                        .arg("--worker")
                        .creation_flags(CREATE_NO_WINDOW)
                        .stdin(Stdio::null())
                        .stdout(Stdio::null())
                        .stderr(Stdio::null())
                        .spawn()?;
                    launched = true;
                }
            }
            Err(e) if e.raw_os_error() == Some(ERROR_PIPE_BUSY as i32) => {}
            Err(e) => return Err(e.into()),
        }
        thread::sleep(Duration::from_millis(10));
    }
    anyhow::bail!("服务启动超时")
}
fn listener(name: &[u16], first: bool) -> Result<File> {
    let acl: Vec<u16> = "D:P(A;;GA;;;OW)\0".encode_utf16().collect();
    unsafe {
        let mut desc = null_mut();
        ensure!(
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                acl.as_ptr(),
                SDDL_REVISION_1,
                &mut desc,
                null_mut()
            ) != 0,
            "无法限制管道权限"
        );
        let attrs = SECURITY_ATTRIBUTES {
            nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: desc,
            bInheritHandle: 0,
        };
        let mode = PIPE_ACCESS_DUPLEX
            | if first {
                FILE_FLAG_FIRST_PIPE_INSTANCE
            } else {
                0
            };
        let h = CreateNamedPipeW(
            name.as_ptr(),
            mode,
            PIPE_REJECT_REMOTE_CLIENTS,
            PIPE_UNLIMITED_INSTANCES,
            65536,
            65536,
            0,
            &attrs,
        );
        let err = io::Error::last_os_error();
        LocalFree(desc);
        if h == INVALID_HANDLE_VALUE {
            return Err(err.into());
        }
        Ok(File::from_raw_handle(h))
    }
}
fn serve(mut file: File, pool: Arc<Pool>, id: u64) -> Result<()> {
    verify(&file, false)?;
    let mut session = Session::new(pool, id);
    while let Ok(req) = get(&mut file) {
        put(&mut file, &session.handle(req)?)?;
    }
    Ok(())
}
pub fn run() -> Result<()> {
    let path: Vec<_> = name()?.encode_utf16().chain([0]).collect();
    let mut next = listener(&path, true)?;
    let exe = std::env::current_exe()?;
    let stamp = exe.metadata()?.modified()?;
    let profile = preferences::home()
        .and_then(|p| p.parent().map(std::path::Path::to_owned))
        .context("缺少用户目录")?;
    let pool = Arc::new(Pool::default());
    let watch = pool.clone();
    thread::spawn(move || {
        loop {
            for _ in 0..50 {
                thread::sleep(Duration::from_millis(100));
                watch.invalidate_learning();
            }
            if !profile.is_dir() || exe.metadata().and_then(|m| m.modified()).ok() != Some(stamp) {
                std::process::exit(0)
            }
        }
    });
    for id in 1.. {
        let file = next;
        let connected = unsafe {
            ConnectNamedPipe(file.as_raw_handle(), null_mut()) != 0
                || GetLastError() == ERROR_PIPE_CONNECTED
        };
        next = listener(&path, false)?;
        if connected {
            let pool = pool.clone();
            thread::spawn(move || {
                let _ = serve(file, pool, id);
            });
        }
    }
    Ok(())
}
