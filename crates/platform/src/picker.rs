use std::path::PathBuf;

/// Opens a native Windows file picker for importing one or more `.rdp` files on a background STA thread
/// so the caller's UI message loop never deadlocks or re-enters `App` borrow.
pub fn spawn_pick_rdp_files(_owner_hwnd: isize) -> std::sync::mpsc::Receiver<Vec<PathBuf>> {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        // Use owner=0 on background thread to avoid cross-thread modal SendMessage into GPUI's App borrow.
        let res = pick_rdp_files_to_import(0);
        let _ = tx.send(res);
    });
    rx
}

/// Opens a native Windows Save As dialog on a background STA thread.
pub fn spawn_pick_rdp_save(
    _owner_hwnd: isize,
    default_name: String,
) -> std::sync::mpsc::Receiver<Option<PathBuf>> {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let res = pick_rdp_save_path(0, &default_name);
        let _ = tx.send(res);
    });
    rx
}

/// Opens a native Windows file picker for importing one or more `.rdp` files.
pub fn pick_rdp_files_to_import(owner_hwnd: isize) -> Vec<PathBuf> {
    #[cfg(windows)]
    {
        win_impl::pick_open(owner_hwnd)
    }
    #[cfg(not(windows))]
    {
        let _ = owner_hwnd;
        Vec::new()
    }
}

/// Opens a native Windows Save As dialog for exporting a `.rdp` file.
pub fn pick_rdp_save_path(owner_hwnd: isize, default_name: &str) -> Option<PathBuf> {
    #[cfg(windows)]
    {
        win_impl::pick_save(owner_hwnd, default_name)
    }
    #[cfg(not(windows))]
    {
        let _ = (owner_hwnd, default_name);
        None
    }
}

#[cfg(windows)]
mod win_impl {
    use std::ffi::c_void;
    use std::path::PathBuf;
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::Controls::Dialogs::{
        GetOpenFileNameW, GetSaveFileNameW, OFN_ALLOWMULTISELECT, OFN_EXPLORER, OFN_FILEMUSTEXIST,
        OFN_OVERWRITEPROMPT, OPENFILENAMEW,
    };
    use windows::core::{PCWSTR, PWSTR};

    pub fn pick_open(owner_hwnd: isize) -> Vec<PathBuf> {
        let mut buf = vec![0u16; 8192];
        let filter: Vec<u16> = "RDP 连接文件 (*.rdp)\0*.rdp\0所有文件 (*.*)\0*.*\0\0"
            .encode_utf16()
            .collect();
        let title: Vec<u16> = "选择要导入的 .rdp 文件\0".encode_utf16().collect();

        let mut ofn = OPENFILENAMEW {
            lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
            hwndOwner: HWND(owner_hwnd as *mut c_void),
            lpstrFilter: PCWSTR(filter.as_ptr()),
            lpstrFile: PWSTR(buf.as_mut_ptr()),
            nMaxFile: buf.len() as u32,
            lpstrTitle: PCWSTR(title.as_ptr()),
            Flags: OFN_EXPLORER | OFN_ALLOWMULTISELECT | OFN_FILEMUSTEXIST,
            ..Default::default()
        };

        let ok = unsafe { GetOpenFileNameW(&mut ofn).as_bool() };
        if !ok {
            return Vec::new();
        }

        let parts: Vec<String> = buf
            .split(|&c| c == 0)
            .take_while(|s| !s.is_empty())
            .map(String::from_utf16_lossy)
            .collect();

        match parts.len() {
            0 => Vec::new(),
            1 => vec![PathBuf::from(&parts[0])],
            _ => {
                let dir = PathBuf::from(&parts[0]);
                parts[1..].iter().map(|f| dir.join(f)).collect()
            }
        }
    }

    pub fn pick_save(owner_hwnd: isize, default_name: &str) -> Option<PathBuf> {
        let mut buf = vec![0u16; 1024];
        let clean: String = default_name
            .chars()
            .map(|c| if "\\/:*?\"<>|".contains(c) { '_' } else { c })
            .collect();
        let init = format!("{clean}.rdp");
        for (i, u) in init.encode_utf16().take(buf.len() - 1).enumerate() {
            buf[i] = u;
        }
        let filter: Vec<u16> = "RDP 连接文件 (*.rdp)\0*.rdp\0\0".encode_utf16().collect();
        let def_ext: Vec<u16> = "rdp\0".encode_utf16().collect();
        let title: Vec<u16> = "导出 .rdp 连接文件\0".encode_utf16().collect();

        let mut ofn = OPENFILENAMEW {
            lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
            hwndOwner: HWND(owner_hwnd as *mut c_void),
            lpstrFilter: PCWSTR(filter.as_ptr()),
            lpstrFile: PWSTR(buf.as_mut_ptr()),
            nMaxFile: buf.len() as u32,
            lpstrDefExt: PCWSTR(def_ext.as_ptr()),
            lpstrTitle: PCWSTR(title.as_ptr()),
            Flags: OFN_EXPLORER | OFN_OVERWRITEPROMPT,
            ..Default::default()
        };

        if unsafe { GetSaveFileNameW(&mut ofn).as_bool() } {
            let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
            Some(PathBuf::from(String::from_utf16_lossy(&buf[..end])))
        } else {
            None
        }
    }
}
