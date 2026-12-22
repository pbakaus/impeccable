//! Handle-pinned confined file reader shared by design rounds and `artifact.asset`.
//!
//! Opens every file step-by-step beneath a pinned directory handle (`openat` with `O_NOFOLLOW` on
//! Unix, `NtOpenFile` with `FILE_OPEN_REPARSE_POINT` on Windows), refusing symlinks, junctions,
//! pipes, and path traversal at every component, and reads bytes strictly from that opened handle.

use std::ffi::OsStr;
use std::fs::{File, Metadata, OpenOptions};
use std::io::Read;
use std::path::{Component, Path, PathBuf};
use std::time::SystemTime;

/// Errors produced when opening a confined directory or file.
#[derive(Debug)]
pub(crate) enum OpenError {
    /// No entry exists at this path (or an intermediate component is not a directory).
    NotFound,
    /// A symlink or redirecting reparse point (junction) was encountered at this path or a parent.
    Symlink,
    /// The target exists but is not a plain regular file (e.g., a folder, FIFO, socket, or device).
    NotRegularFile,
    /// An intermediate component is not a directory.
    NotDirectory,
    /// Underlying OS error while opening or inspecting a handle.
    Io(std::io::Error),
}

/// Real OS-level file identity derived from an already-open handle.
#[cfg(unix)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct FileId {
    dev: u64,
    ino: u64,
}

/// Real OS-level file identity derived from an already-open handle.
#[cfg(windows)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct FileId {
    volume: u64,
    id: [u8; 16],
}

#[cfg(not(any(unix, windows)))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct FileId;

/// Clean relative path (no leading root, no `..`, no Windows prefix, no embedded separators/NUL).
/// Returns `None` when the path is empty or escapes.
pub(crate) fn clean_relative(p: &Path) -> Option<PathBuf> {
    if p.is_absolute() {
        return None;
    }
    let mut out = PathBuf::new();
    for c in p.components() {
        match c {
            Component::Normal(part) => {
                if !is_safe_component(part) {
                    return None;
                }
                out.push(part);
            }
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => return None,
        }
    }
    (!out.as_os_str().is_empty()).then_some(out)
}

/// Clean relative directory path (may be empty for `.` / `""`). Returns `None` on any escape.
pub(crate) fn clean_relative_dir(p: &Path) -> Option<PathBuf> {
    if p.is_absolute() {
        return None;
    }
    let mut out = PathBuf::new();
    for c in p.components() {
        match c {
            Component::Normal(part) => {
                if !is_safe_component(part) {
                    return None;
                }
                out.push(part);
            }
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => return None,
        }
    }
    Some(out)
}

fn is_safe_component(part: &OsStr) -> bool {
    if part.is_empty() || part == "." || part == ".." {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        !part.as_bytes().iter().any(|&b| b == 0 || b == b'/' || b == b'\\')
    }
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        !part.encode_wide().any(|u| u == 0 || u == b'/' as u16 || u == b'\\' as u16)
    }
    #[cfg(not(any(unix, windows)))]
    {
        part.to_str().is_some_and(|s| !s.contains('\0') && !s.contains('/') && !s.contains('\\'))
    }
}

/// A pinned directory handle that confines every subsequent directory/file open beneath it.
pub(crate) struct ConfinedDir {
    dir: File,
    root_path: PathBuf,
}

/// An already-open regular file verified through a [`ConfinedDir`] chain.
pub(crate) struct OpenedFile {
    file: File,
    meta: Metadata,
}

impl OpenedFile {
    pub(crate) fn len(&self) -> u64 {
        self.meta.len()
    }

    pub(crate) fn modified(&self) -> Option<SystemTime> {
        self.meta.modified().ok()
    }

    pub(crate) fn file_id(&self) -> Option<FileId> {
        handle_file_id(&self.file, &self.meta)
    }

    /// Duplicate the underlying OS handle so the caller can keep the file's identity pinned
    /// (preventing OS inode/FileId reuse) for the duration of a multi-file round read.
    pub(crate) fn pin_handle(&self) -> Option<File> {
        self.file.try_clone().ok()
    }

    /// Read the file whole from this pinned handle, enforcing `1..=max` bytes and refusing size changes mid-read.
    pub(crate) fn read_bytes(mut self, named: &str, max: u64, cap: &str) -> Result<Vec<u8>, String> {
        let expected = self.meta.len();
        if expected == 0 || expected > max {
            return Err(format!("{named} is {expected} bytes; {cap}."));
        }
        let mut bytes = Vec::with_capacity(expected.min(1024 * 1024) as usize);
        Read::read_to_end(&mut Read::take(&mut self.file, max + 1), &mut bytes)
            .map_err(|e| format!("Couldn't read {named}: {e}."))?;
        if bytes.len() as u64 != expected {
            return Err(format!("{named} changed while it was read. Try again."));
        }
        Ok(bytes)
    }
}

impl ConfinedDir {
    /// Canonicalize a host root (such as `cwd`, which may sit under OS symlinks like `/var` on macOS)
    /// and pin its directory handle without following a symlink at the final component.
    pub(crate) fn open_root(root: &Path) -> Result<Self, OpenError> {
        let canonical = std::fs::canonicalize(root).map_err(|e| {
            if e.kind() == std::io::ErrorKind::NotFound {
                OpenError::NotFound
            } else {
                OpenError::Io(e)
            }
        })?;
        Self::open_exact(&canonical)
    }

    /// Pin an already-resolved directory path directly, refusing if the final component is a symlink/junction.
    pub(crate) fn open_exact(root: &Path) -> Result<Self, OpenError> {
        let mut options = OpenOptions::new();
        options.read(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_CLOEXEC);
        }
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            // FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT
            options.custom_flags(0x0200_0000 | 0x0020_0000);
        }
        let file = options.open(root).map_err(|e| map_root_open_error(root, e))?;
        check_plain_handle(&file, true)?;
        Ok(Self { dir: file, root_path: root.to_path_buf() })
    }

    /// The canonical path this handle was pinned at (for display and prefix stripping only).
    pub(crate) fn root_path(&self) -> &Path {
        &self.root_path
    }

    /// Open a descendant directory step-by-step beneath this pinned handle, refusing symlinks at every step.
    /// An empty `rel` opens a duplicate handle to this same directory.
    pub(crate) fn open_dir(&self, rel: &Path) -> Result<Self, OpenError> {
        let Some(clean) = clean_relative_dir(rel) else {
            return Err(OpenError::NotFound);
        };
        if clean.as_os_str().is_empty() {
            let dup = self.dir.try_clone().map_err(OpenError::Io)?;
            return Ok(Self { dir: dup, root_path: self.root_path.clone() });
        }
        let mut current = self.dir.try_clone().map_err(OpenError::Io)?;
        for part in clean.components() {
            let Component::Normal(name) = part else {
                return Err(OpenError::NotFound);
            };
            current = open_child(&current, name, true)?;
        }
        Ok(Self { dir: current, root_path: self.root_path.join(&clean) })
    }

    /// Open a regular file step-by-step beneath this pinned handle, refusing symlinks/junctions at every step
    /// and refusing directories, FIFOs, sockets, and devices at the leaf.
    pub(crate) fn open_file(&self, rel: &Path) -> Result<OpenedFile, OpenError> {
        let Some(clean) = clean_relative(rel) else {
            return Err(OpenError::NotFound);
        };
        let parts: Vec<&OsStr> = clean
            .components()
            .filter_map(|c| match c {
                Component::Normal(name) => Some(name),
                _ => None,
            })
            .collect();
        let Some((&leaf, parents)) = parts.split_last() else {
            return Err(OpenError::NotFound);
        };
        let mut current = if parents.is_empty() {
            None
        } else {
            let mut dir = self.dir.try_clone().map_err(OpenError::Io)?;
            for &parent in parents {
                dir = open_child(&dir, parent, true)?;
            }
            Some(dir)
        };
        let parent_ref = current.as_ref().unwrap_or(&self.dir);
        let file = open_child(parent_ref, leaf, false)?;
        let meta = file.metadata().map_err(OpenError::Io)?;
        drop(current.take());
        Ok(OpenedFile { file, meta })
    }

    /// Whether any filesystem entry (plain file, symlink, or directory) exists at clean relative `rel`
    /// beneath this pinned handle, without following symlinks.
    pub(crate) fn entry_exists(&self, rel: &Path) -> bool {
        !matches!(self.open_file(rel), Err(OpenError::NotFound | OpenError::NotDirectory))
    }
}

#[cfg(unix)]
fn map_root_open_error(root: &Path, err: std::io::Error) -> OpenError {
    match err.raw_os_error() {
        Some(libc::ENOENT) => OpenError::NotFound,
        Some(libc::ELOOP) => OpenError::Symlink,
        Some(libc::ENOTDIR) => {
            if std::fs::symlink_metadata(root).is_ok_and(|m| m.file_type().is_symlink()) {
                OpenError::Symlink
            } else {
                OpenError::NotDirectory
            }
        }
        _ => OpenError::Io(err),
    }
}

#[cfg(not(unix))]
fn map_root_open_error(_root: &Path, err: std::io::Error) -> OpenError {
    if err.kind() == std::io::ErrorKind::NotFound {
        OpenError::NotFound
    } else {
        OpenError::Io(err)
    }
}

#[cfg(unix)]
fn handle_file_id(_file: &File, meta: &Metadata) -> Option<FileId> {
    use std::os::unix::fs::MetadataExt;
    Some(FileId { dev: meta.dev(), ino: meta.ino() })
}

#[cfg(windows)]
fn handle_file_id(file: &File, _meta: &Metadata) -> Option<FileId> {
    use std::ffi::c_void;
    use std::os::windows::io::AsRawHandle;
    #[repr(C)]
    struct FileIdInfo {
        volume: u64,
        id: [u8; 16],
    }
    #[repr(C)]
    struct ByHandleFileInformation {
        file_attributes: u32,
        creation_time: [u32; 2],
        last_access_time: [u32; 2],
        last_write_time: [u32; 2],
        volume_serial_number: u32,
        file_size_high: u32,
        file_size_low: u32,
        number_of_links: u32,
        file_index_high: u32,
        file_index_low: u32,
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn GetFileInformationByHandleEx(
            handle: *mut c_void,
            class: i32,
            info: *mut c_void,
            size: u32,
        ) -> i32;
        fn GetFileInformationByHandle(
            handle: *mut c_void,
            info: *mut ByHandleFileInformation,
        ) -> i32;
    }
    let mut info = FileIdInfo { volume: 0, id: [0; 16] };
    // SAFETY: FileIdInfo (18) writes exactly this struct; `file` stays live across the call.
    let ok = unsafe {
        GetFileInformationByHandleEx(
            file.as_raw_handle(),
            18,
            (&mut info as *mut FileIdInfo).cast(),
            std::mem::size_of::<FileIdInfo>() as u32,
        )
    };
    if ok != 0 && info.id != [0; 16] {
        return Some(FileId { volume: info.volume, id: info.id });
    }
    let mut legacy = ByHandleFileInformation {
        file_attributes: 0,
        creation_time: [0; 2],
        last_access_time: [0; 2],
        last_write_time: [0; 2],
        volume_serial_number: 0,
        file_size_high: 0,
        file_size_low: 0,
        number_of_links: 0,
        file_index_high: 0,
        file_index_low: 0,
    };
    // SAFETY: `legacy` is writable storage of exact size; `file` stays live across the call.
    let ok = unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut legacy) };
    if ok != 0 {
        let mut id = [0u8; 16];
        id[..4].copy_from_slice(&legacy.file_index_high.to_le_bytes());
        id[4..8].copy_from_slice(&legacy.file_index_low.to_le_bytes());
        return Some(FileId { volume: u64::from(legacy.volume_serial_number), id });
    }
    None
}

#[cfg(not(any(unix, windows)))]
fn handle_file_id(_file: &File, _meta: &Metadata) -> Option<FileId> {
    None
}

fn check_plain_handle(file: &File, expected_dir: bool) -> Result<(), OpenError> {
    let meta = file.metadata().map_err(OpenError::Io)?;
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        let attributes = meta.file_attributes();
        if attributes & 0x400 != 0 {
            use std::ffi::c_void;
            use std::os::windows::io::AsRawHandle;
            #[repr(C)]
            struct AttributeTagInfo {
                attributes: u32,
                tag: u32,
            }
            #[link(name = "kernel32")]
            extern "system" {
                fn GetFileInformationByHandleEx(
                    handle: *mut c_void,
                    class: i32,
                    info: *mut c_void,
                    size: u32,
                ) -> i32;
            }
            let mut info = AttributeTagInfo { attributes: 0, tag: 0 };
            // SAFETY: FileAttributeTagInfo (9) writes exactly this struct; `file` stays live.
            let ok = unsafe {
                GetFileInformationByHandleEx(
                    file.as_raw_handle(),
                    9,
                    (&mut info as *mut AttributeTagInfo).cast(),
                    std::mem::size_of::<AttributeTagInfo>() as u32,
                )
            };
            if ok == 0 || redirecting_reparse(info.attributes, info.tag) {
                return Err(OpenError::Symlink);
            }
        }
    }
    if expected_dir {
        if meta.is_dir() { Ok(()) } else { Err(OpenError::NotDirectory) }
    } else if meta.is_file() {
        Ok(())
    } else {
        Err(OpenError::NotRegularFile)
    }
}

#[cfg(unix)]
fn open_child(dir: &File, name: &OsStr, expected_dir: bool) -> Result<File, OpenError> {
    use std::os::fd::{AsRawFd, FromRawFd};
    use std::os::unix::ffi::OsStrExt;
    let c_name = std::ffi::CString::new(name.as_bytes()).map_err(|_| OpenError::NotFound)?;
    let flags = libc::O_RDONLY
        | libc::O_CLOEXEC
        | libc::O_NOFOLLOW
        | libc::O_NONBLOCK
        | if expected_dir { libc::O_DIRECTORY } else { 0 };
    // SAFETY: `dir` is a live directory fd; `c_name` is NUL-terminated; no creation flags require a mode.
    let fd = unsafe { libc::openat(dir.as_raw_fd(), c_name.as_ptr(), flags) };
    if fd < 0 {
        let err = std::io::Error::last_os_error();
        return Err(match err.raw_os_error() {
            Some(libc::ENOENT) => OpenError::NotFound,
            Some(libc::ELOOP) => OpenError::Symlink,
            Some(libc::ENOTDIR) => {
                // On some Unix kernels, `openat(..., O_DIRECTORY | O_NOFOLLOW)` on a symlink to a non-directory
                // may report ENOTDIR rather than ELOOP; check the entry itself without following symlinks.
                let mut st: libc::stat = unsafe { std::mem::zeroed() };
                // SAFETY: `dir` is live; `c_name` is NUL-terminated; `st` is writable storage.
                let rc = unsafe {
                    libc::fstatat(dir.as_raw_fd(), c_name.as_ptr(), &mut st, libc::AT_SYMLINK_NOFOLLOW)
                };
                if rc == 0 && (st.st_mode & libc::S_IFMT) == libc::S_IFLNK {
                    OpenError::Symlink
                } else {
                    OpenError::NotDirectory
                }
            }
            _ => OpenError::Io(err),
        });
    }
    // SAFETY: `openat` returned a newly owned file descriptor.
    let file = unsafe { File::from_raw_fd(fd) };
    check_plain_handle(&file, expected_dir)?;
    Ok(file)
}

#[cfg(windows)]
fn open_child(dir: &File, name: &OsStr, expected_dir: bool) -> Result<File, OpenError> {
    use std::ffi::c_void;
    use std::os::windows::ffi::OsStrExt;
    use std::os::windows::io::{AsRawHandle, FromRawHandle};
    #[repr(C)]
    struct UnicodeString {
        length: u16,
        maximum_length: u16,
        buffer: *mut u16,
    }
    #[repr(C)]
    struct ObjectAttributes {
        length: u32,
        root: *mut c_void,
        name: *mut UnicodeString,
        attributes: u32,
        security_descriptor: *mut c_void,
        security_quality_of_service: *mut c_void,
    }
    #[repr(C)]
    struct IoStatusBlock {
        status: usize,
        information: usize,
    }
    #[link(name = "ntdll")]
    extern "system" {
        fn NtOpenFile(
            handle: *mut *mut c_void,
            access: u32,
            attributes: *mut ObjectAttributes,
            status: *mut IoStatusBlock,
            share: u32,
            options: u32,
        ) -> i32;
    }
    let mut wide: Vec<u16> = name.encode_wide().collect();
    if wide.is_empty() || wide.iter().any(|&u| u == 0 || u == b'/' as u16 || u == b'\\' as u16) {
        return Err(OpenError::NotFound);
    }
    let length = u16::try_from(wide.len().saturating_mul(2)).map_err(|_| OpenError::NotFound)?;
    let mut unicode = UnicodeString {
        length,
        maximum_length: length,
        buffer: wide.as_mut_ptr(),
    };
    let mut attrs = ObjectAttributes {
        length: std::mem::size_of::<ObjectAttributes>() as u32,
        root: dir.as_raw_handle(),
        name: &mut unicode,
        attributes: 0x40, // OBJ_CASE_INSENSITIVE
        security_descriptor: std::ptr::null_mut(),
        security_quality_of_service: std::ptr::null_mut(),
    };
    let mut handle = std::ptr::null_mut();
    let mut status = IoStatusBlock { status: 0, information: 0 };
    // FILE_OPEN_REPARSE_POINT | FILE_SYNCHRONOUS_IO_NONALERT
    let options = 0x0020_0000 | 0x20;
    // SAFETY: all structures and UTF-16 storage stay live across this synchronous call; `dir` is live.
    let nt = unsafe { NtOpenFile(&mut handle, 0x0012_0089, &mut attrs, &mut status, 7, options) };
    if nt < 0 || handle.is_null() {
        const STATUS_OBJECT_NAME_NOT_FOUND: i32 = 0xC000_0034u32 as i32;
        const STATUS_OBJECT_PATH_NOT_FOUND: i32 = 0xC000_003Au32 as i32;
        const STATUS_NOT_A_DIRECTORY: i32 = 0xC000_0103u32 as i32;
        return Err(match nt {
            STATUS_OBJECT_NAME_NOT_FOUND | STATUS_OBJECT_PATH_NOT_FOUND => OpenError::NotFound,
            STATUS_NOT_A_DIRECTORY => OpenError::NotDirectory,
            _ => OpenError::Io(std::io::Error::other(format!("NtOpenFile failed (0x{:08x})", nt as u32))),
        });
    }
    // SAFETY: `NtOpenFile` succeeded and returned a newly owned Windows handle.
    let file = unsafe { File::from_raw_handle(handle) };
    check_plain_handle(&file, expected_dir)?;
    Ok(file)
}

#[cfg(not(any(unix, windows)))]
fn open_child(_dir: &File, _name: &OsStr, _expected_dir: bool) -> Result<File, OpenError> {
    Err(OpenError::Io(std::io::Error::new(
        std::io::ErrorKind::Unsupported,
        "confined directory opens require Unix or Windows",
    )))
}

#[cfg(any(windows, test))]
fn redirecting_reparse(attributes: u32, tag: u32) -> bool {
    // IsReparseTagNameSurrogate (bit 29): symlinks and directory junctions redirect names,
    // unlike content filters such as hydrated cloud or WOF files.
    attributes & 0x400 != 0 && tag & 0x2000_0000 != 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reparse_tag_check_refuses_symlinks_and_junctions_but_allows_content_filters() {
        assert!(!redirecting_reparse(0x400, 0x9000_001a)); // cloud filter
        assert!(!redirecting_reparse(0x400, 0x8000_0017)); // WOF compressed
        assert!(redirecting_reparse(0x400, 0xa000_000c));  // symlink
        assert!(redirecting_reparse(0x400, 0xa000_0003));  // junction / mount point
    }

    #[cfg(unix)]
    #[test]
    fn swapped_root_and_swapped_subfolder_cannot_escape_pinned_handle() {
        use std::os::unix::ffi::OsStrExt;
        use std::os::unix::fs::symlink;

        let base = std::env::temp_dir().join(format!("impeccable-confined-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(base.join("round/assets")).unwrap();
        std::fs::create_dir_all(base.join("outside")).unwrap();
        std::fs::write(base.join("round/assets/logo.png"), b"original-logo").unwrap();
        std::fs::write(base.join("outside/logo.png"), b"outside-secret").unwrap();

        let pinned = ConfinedDir::open_root(&base.join("round")).unwrap();

        // Swap the root directory at the pathname level after pinning: reads through `pinned`
        // stay anchored to the original directory inode and never follow the replacement symlink.
        std::fs::rename(base.join("round"), base.join("moved")).unwrap();
        symlink(base.join("outside"), base.join("round")).unwrap();
        let opened = pinned.open_file(Path::new("assets/logo.png")).unwrap();
        let id1 = opened.file_id().unwrap();
        assert_eq!(opened.read_bytes("assets/logo.png", 1024, "small").unwrap(), b"original-logo");
        // Opening a fresh handle at the now-symlinked `round` path is refused outright.
        assert!(matches!(ConfinedDir::open_exact(&base.join("round")), Err(OpenError::Symlink)));

        // Swapping an intermediate subfolder inside the pinned directory for a symlink is refused.
        std::fs::remove_dir_all(base.join("moved/assets")).unwrap();
        symlink(base.join("outside"), base.join("moved/assets")).unwrap();
        assert!(matches!(pinned.open_file(Path::new("assets/logo.png")), Err(OpenError::Symlink)));

        // A symlink to a file used as a parent directory is refused as a symlink, not NotFound.
        symlink(base.join("outside/logo.png"), base.join("moved/filelink")).unwrap();
        assert!(matches!(pinned.open_file(Path::new("filelink/x.png")), Err(OpenError::Symlink)));

        // A leaf symlink is refused.
        assert!(matches!(pinned.open_file(Path::new("filelink")), Err(OpenError::Symlink)));

        // A FIFO (named pipe) is refused immediately without blocking.
        let fifo = base.join("moved/pipe.png");
        let c_fifo = std::ffi::CString::new(fifo.as_os_str().as_bytes()).unwrap();
        // SAFETY: `c_fifo` is a valid NUL-terminated path.
        assert_eq!(unsafe { libc::mkfifo(c_fifo.as_ptr(), 0o600) }, 0);
        assert!(matches!(pinned.open_file(Path::new("pipe.png")), Err(OpenError::NotRegularFile)));

        // Same-file identity matches hardlinks beneath the pinned directory.
        std::fs::write(base.join("moved/a.png"), b"shared").unwrap();
        std::fs::hard_link(base.join("moved/a.png"), base.join("moved/b.png")).unwrap();
        let id_a = pinned.open_file(Path::new("a.png")).unwrap().file_id().unwrap();
        let id_b = pinned.open_file(Path::new("b.png")).unwrap().file_id().unwrap();
        assert_eq!(id_a, id_b);
        assert_ne!(id_a, id1);

        let _ = std::fs::remove_dir_all(&base);
    }
}
