//! In-place update of the portable Windows executable. No shell or elevation.
use super::MAX_BYTES;
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read, Seek, SeekFrom},
    os::windows::{ffi::OsStrExt, fs::OpenOptionsExt},
    path::{Path, PathBuf},
    process::Command,
};
use windows_sys::Win32::Storage::FileSystem::{MoveFileW, FILE_SHARE_READ};

const INVALID: &str = "更新文件无效或已被修改，请重新下载。";
const UNWRITABLE: &str = "无法写入程序目录，请检查剩余空间和写入权限。";
const RESTORE: &str =
    "未能自动恢复。请从程序目录下以 FramePeek-backup- 开头的文件夹找回 previous.exe。";

pub(super) async fn install(
    app: &tauri::AppHandle,
    path: &Path,
    expected: [u8; 32],
) -> Result<&'static str, &'static str> {
    let source = path.to_owned();
    tauri::async_runtime::spawn_blocking(move || {
        let current = std::env::current_exe().map_err(|_| "找不到当前程序。")?;
        replace(&current, &source, expected, |exe| {
            Command::new(exe).spawn().map(|_| ())
        })?;
        let _ = fs::remove_file(source);
        Ok::<_, &'static str>(())
    })
    .await
    .map_err(|_| "安装更新时发生错误。")??;
    app.exit(0);
    Ok("restarting")
}

// Unlike std::fs::rename on Windows, this never overwrites an existing file.
fn move_new(from: &Path, to: &Path) -> io::Result<()> {
    let wide = |p: &Path| p.as_os_str().encode_wide().chain([0]).collect::<Vec<_>>();
    let (from, to) = (wide(from), wide(to));
    // SAFETY: both buffers are NUL-terminated and live until MoveFileW returns.
    if unsafe { MoveFileW(from.as_ptr(), to.as_ptr()) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

fn workspace(parent: &Path) -> io::Result<PathBuf> {
    for n in 0..64 {
        let dir = parent.join(format!("FramePeek-backup-{}-{n}", std::process::id()));
        match fs::create_dir(&dir) {
            Ok(()) => return Ok(dir),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    Err(io::ErrorKind::AlreadyExists.into())
}

fn verify(file: &mut File, expected: &[u8; 32]) -> io::Result<()> {
    let mut dos = [0; 64];
    file.rewind()?;
    file.read_exact(&mut dos)?;
    let offset = u32::from_le_bytes(dos[60..64].try_into().unwrap());
    let mut pe = [0; 26];
    file.seek(SeekFrom::Start(offset.into()))?;
    file.read_exact(&mut pe)?;
    let flags = u16::from_le_bytes([pe[22], pe[23]]);
    if &dos[..2] != b"MZ"
        || offset < 64
        || &pe[..6] != b"PE\0\0\x64\x86" // AMD64
        || pe[24..] != [0x0b, 0x02] // PE32+
        || flags & 0x2002 != 0x0002 // executable, not a DLL
        || file.metadata()?.len() > MAX_BYTES
    {
        return Err(io::ErrorKind::InvalidData.into());
    }
    file.rewind()?;
    let mut hash = Sha256::new();
    let mut buf = [0u8; 65536];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hash.update(&buf[..n]);
    }
    if hash.finalize().as_slice() != expected {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(())
}

fn replace(
    current: &Path,
    source: &Path,
    expected: [u8; 32],
    launch: impl FnOnce(&Path) -> io::Result<()>,
) -> Result<(), &'static str> {
    if !current.is_absolute()
        || !current
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"))
        || !current.symlink_metadata().is_ok_and(|m| m.is_file())
        || !source.symlink_metadata().is_ok_and(|m| m.is_file())
    {
        return Err(INVALID);
    }
    // The cache may be on a different volume. Both moves stay on the
    // installed volume, leaving a recovery copy after a successful start.
    let mut input = File::open(source).map_err(|_| INVALID)?.take(MAX_BYTES + 1);
    let dir = workspace(current.parent().ok_or(UNWRITABLE)?).map_err(|_| UNWRITABLE)?;
    let next = dir.join("next.exe");
    let previous = dir.join("previous.exe");
    let mut staged = OpenOptions::new()
        .create_new(true)
        .write(true)
        .read(true)
        .open(&next)
        .map_err(|_| UNWRITABLE)?;
    let result = (|| {
        io::copy(&mut input, &mut staged).map_err(|_| UNWRITABLE)?;
        staged.sync_all().map_err(|_| UNWRITABLE)?;
        verify(&mut staged, &expected).map_err(|_| INVALID)?;
        drop(staged);

        move_new(current, &previous).map_err(|_| "无法替换当前程序，请检查目录权限及文件占用。")?;
        if move_new(&next, current).is_err() {
            move_new(&previous, current).map_err(|_| RESTORE)?;
            return Err("安装失败，已恢复旧版。");
        }
        // Hold a read-only share through process creation. Never execute the
        // cache path, nor a file substituted between staging and launch.
        let started = OpenOptions::new()
            .read(true)
            .share_mode(FILE_SHARE_READ)
            .open(current)
            .and_then(|mut exe| {
                verify(&mut exe, &expected)?;
                launch(current)
            });
        if started.is_err() {
            move_new(current, &next)
                .and_then(|_| move_new(&previous, current))
                .map_err(|_| RESTORE)?;
            return Err("新版启动失败，已恢复旧版。");
        }
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(next);
        let _ = fs::remove_dir(dir);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    // No test executes a program. Only the PE fields checked by verify are set.
    fn sample() -> Vec<u8> {
        let mut bytes = vec![0; 128];
        bytes[..2].copy_from_slice(b"MZ");
        bytes[60] = 64;
        bytes[64..70].copy_from_slice(b"PE\0\0\x64\x86");
        bytes[86] = 2;
        bytes[88..90].copy_from_slice(&[0x0b, 2]);
        bytes
    }

    fn with_files(test: impl FnOnce(&Path, &Path)) {
        let dir = workspace(&std::env::temp_dir()).unwrap();
        let exe = dir.join("帧览 test & app.exe");
        let source = dir.join("new.exe");
        fs::write(&exe, b"old").unwrap();
        fs::write(&source, sample()).unwrap();
        test(&exe, &source);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn launches_at_original_path_and_keeps_previous_copy() {
        with_files(|exe, source| {
            replace(exe, source, Sha256::digest(sample()).into(), |target| {
                assert_eq!(target, exe);
                assert_eq!(fs::read(target).unwrap(), sample());
                Ok(())
            })
            .unwrap();
            let backup = fs::read_dir(exe.parent().unwrap())
                .unwrap()
                .map(|item| item.unwrap().path())
                .find(|path| path.is_dir())
                .unwrap();
            assert_eq!(fs::read(backup.join("previous.exe")).unwrap(), b"old");
        });
    }

    #[test]
    fn launch_failure_restores_previous_copy() {
        with_files(|exe, source| {
            let result = replace(exe, source, Sha256::digest(sample()).into(), |_| {
                Err(io::ErrorKind::PermissionDenied.into())
            });
            assert!(result.is_err());
            assert_eq!(fs::read(exe).unwrap(), b"old");
            assert_eq!(fs::read_dir(exe.parent().unwrap()).unwrap().count(), 2);
        });
    }

    #[test]
    fn rejects_changed_file_wrong_architecture_and_dll() {
        with_files(|exe, source| {
            assert_eq!(replace(exe, source, [0; 32], |_| panic!()), Err(INVALID));
            for index in [0, 64, 68, 87, 89] {
                let mut bytes = sample();
                bytes[index] ^= 0x20;
                fs::write(source, &bytes).unwrap();
                assert_eq!(
                    replace(exe, source, Sha256::digest(bytes).into(), |_| panic!()),
                    Err(INVALID)
                );
            }
            assert_eq!(fs::read(exe).unwrap(), b"old");
        });
    }

    #[test]
    fn refuses_to_overwrite_an_existing_destination() {
        with_files(|exe, source| {
            assert!(move_new(source, exe).is_err());
            assert_eq!(fs::read(exe).unwrap(), b"old");
            assert_eq!(fs::read(source).unwrap(), sample());
        });
    }

    #[test]
    #[cfg(windows)]
    fn locked_executable_stays_in_place() {
        with_files(|exe, source| {
            let _lock = OpenOptions::new()
                .read(true)
                .share_mode(FILE_SHARE_READ)
                .open(exe)
                .unwrap();
            assert!(replace(exe, source, Sha256::digest(sample()).into(), |_| panic!()).is_err());
            assert_eq!(fs::read(exe).unwrap(), b"old");
            assert_eq!(fs::read_dir(exe.parent().unwrap()).unwrap().count(), 2);
        });
    }
}
