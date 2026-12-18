use rdp_core::{ConnectionProfile, ResolutionPreset};
use std::path::Path;
use thiserror::Error;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RdpSessionState {
    Connecting,
    Connected,
    Disconnected,
    Failed,
}

#[derive(Debug, Error)]
pub enum EmbedError {
    #[error("Host is empty")]
    EmptyHost,
    #[error("Windows ActiveX host failed: {0}")]
    Win32(String),
}

/// Hosts a native Windows `MsRdpClient` ActiveX control inside a child `HWND` layered over GPUI.
#[cfg(windows)]
pub struct EmbeddedRdpSession {
    host_hwnd: windows::Win32::Foundation::HWND,
    disp: windows::Win32::System::Com::IDispatch,
    last_size: (i32, i32),
    visible: bool,
    state: RdpSessionState,
}

#[cfg(not(windows))]
pub struct EmbeddedRdpSession {
    state: RdpSessionState,
}

#[cfg(windows)]
mod com_disp {
    use std::mem::ManuallyDrop;
    use windows::Win32::Foundation::{VARIANT_BOOL, VARIANT_FALSE, VARIANT_TRUE};
    use windows::Win32::System::Com::{
        DISPATCH_METHOD, DISPATCH_PROPERTYGET, DISPATCH_PROPERTYPUT, DISPPARAMS, IDispatch,
    };
    use windows::Win32::System::Variant::{
        VARIANT, VARIANT_0, VARIANT_0_0, VARIANT_0_0_0, VT_BOOL, VT_BSTR, VT_DISPATCH, VT_I2,
        VT_I4, VariantClear,
    };
    use windows::core::{BSTR, GUID, PCWSTR};

    const LOCALE_USER_DEFAULT: u32 = 0x0400;
    const DISPID_PROPERTYPUT: i32 = -3;

    fn get_dispid(disp: &IDispatch, name: &str) -> Result<i32, String> {
        let wide: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
        let ptrs = [PCWSTR(wide.as_ptr())];
        let mut dispid = 0i32;
        unsafe {
            disp.GetIDsOfNames(&GUID::zeroed(), ptrs.as_ptr(), 1, LOCALE_USER_DEFAULT, &mut dispid)
                .map_err(|e| format!("GetIDsOfNames({name}): {e}"))?;
        }
        Ok(dispid)
    }

    fn var_bstr(s: &str) -> VARIANT {
        VARIANT {
            Anonymous: VARIANT_0 {
                Anonymous: ManuallyDrop::new(VARIANT_0_0 {
                    vt: VT_BSTR,
                    wReserved1: 0,
                    wReserved2: 0,
                    wReserved3: 0,
                    Anonymous: VARIANT_0_0_0 {
                        bstrVal: ManuallyDrop::new(BSTR::from(s)),
                    },
                }),
            },
        }
    }

    fn var_i4(v: i32) -> VARIANT {
        VARIANT {
            Anonymous: VARIANT_0 {
                Anonymous: ManuallyDrop::new(VARIANT_0_0 {
                    vt: VT_I4,
                    wReserved1: 0,
                    wReserved2: 0,
                    wReserved3: 0,
                    Anonymous: VARIANT_0_0_0 { lVal: v },
                }),
            },
        }
    }

    fn var_bool(v: bool) -> VARIANT {
        let vb: VARIANT_BOOL = if v { VARIANT_TRUE } else { VARIANT_FALSE };
        VARIANT {
            Anonymous: VARIANT_0 {
                Anonymous: ManuallyDrop::new(VARIANT_0_0 {
                    vt: VT_BOOL,
                    wReserved1: 0,
                    wReserved2: 0,
                    wReserved3: 0,
                    Anonymous: VARIANT_0_0_0 { boolVal: vb },
                }),
            },
        }
    }

    fn put_var(disp: &IDispatch, name: &str, mut arg: VARIANT) -> Result<(), String> {
        let dispid = get_dispid(disp, name)?;
        let mut named = DISPID_PROPERTYPUT;
        let params = DISPPARAMS {
            rgvarg: &mut arg,
            rgdispidNamedArgs: &mut named,
            cArgs: 1,
            cNamedArgs: 1,
        };
        let res = unsafe {
            disp.Invoke(
                dispid,
                &GUID::zeroed(),
                LOCALE_USER_DEFAULT,
                DISPATCH_PROPERTYPUT,
                &params,
                None,
                None,
                None,
            )
        };
        unsafe {
            let _ = VariantClear(&mut arg);
        }
        res.map_err(|e| format!("Invoke(PUT {name}): {e}"))
    }

    pub fn put_str(disp: &IDispatch, name: &str, value: &str) -> Result<(), String> {
        put_var(disp, name, var_bstr(value))
    }

    pub fn put_i32(disp: &IDispatch, name: &str, value: i32) -> Result<(), String> {
        put_var(disp, name, var_i4(value))
    }

    pub fn put_bool(disp: &IDispatch, name: &str, value: bool) -> Result<(), String> {
        put_var(disp, name, var_bool(value))
    }

    pub fn call_zero(disp: &IDispatch, name: &str) -> Result<(), String> {
        let dispid = get_dispid(disp, name)?;
        let params = DISPPARAMS::default();
        unsafe {
            disp.Invoke(
                dispid,
                &GUID::zeroed(),
                LOCALE_USER_DEFAULT,
                DISPATCH_METHOD,
                &params,
                None,
                None,
                None,
            )
            .map_err(|e| format!("Invoke({name}()): {e}"))
        }
    }

    pub fn get_i32(disp: &IDispatch, name: &str) -> Option<i32> {
        let dispid = get_dispid(disp, name).ok()?;
        let params = DISPPARAMS::default();
        let mut out = VARIANT::default();
        unsafe {
            disp.Invoke(
                dispid,
                &GUID::zeroed(),
                LOCALE_USER_DEFAULT,
                DISPATCH_PROPERTYGET,
                &params,
                Some(&mut out),
                None,
                None,
            )
            .ok()?;
            let inner = &out.Anonymous.Anonymous;
            let val = if inner.vt == VT_I4 {
                Some(inner.Anonymous.lVal)
            } else if inner.vt == VT_I2 {
                Some(inner.Anonymous.iVal as i32)
            } else {
                None
            };
            let _ = VariantClear(&mut out);
            val
        }
    }

    pub fn get_dispatch(disp: &IDispatch, name: &str) -> Option<IDispatch> {
        let dispid = get_dispid(disp, name).ok()?;
        let params = DISPPARAMS::default();
        let mut out = VARIANT::default();
        unsafe {
            disp.Invoke(
                dispid,
                &GUID::zeroed(),
                LOCALE_USER_DEFAULT,
                DISPATCH_PROPERTYGET,
                &params,
                Some(&mut out),
                None,
                None,
            )
            .ok()?;
            let inner = &out.Anonymous.Anonymous;
            let res = if inner.vt == VT_DISPATCH {
                (*inner.Anonymous.pdispVal).clone()
            } else {
                None
            };
            let _ = VariantClear(&mut out);
            res
        }
    }
}

#[cfg(windows)]
impl EmbeddedRdpSession {
    pub fn connect(
        parent_hwnd_raw: isize,
        data_dir: &Path,
        profile: &ConnectionProfile,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
    ) -> Result<Self, EmbedError> {
        use crate::credential::load_profile_secret;
        use std::ffi::c_void;
        use std::sync::OnceLock;
        use windows::Win32::Foundation::HWND;
        use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, IDispatch};
        use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
        use windows::Win32::UI::WindowsAndMessaging::{
            CreateWindowExW, DestroyWindow, WS_CHILD, WS_CLIPCHILDREN, WS_CLIPSIBLINGS,
            WS_VISIBLE,
        };
        use windows::core::{HRESULT, Interface, PCWSTR, s, w};

        if profile.host.trim().is_empty() {
            return Err(EmbedError::EmptyHost);
        }

        type AtlAxWinInitFn = unsafe extern "system" fn() -> i32;
        type AtlAxGetControlFn = unsafe extern "system" fn(HWND, *mut *mut c_void) -> HRESULT;

        struct AtlProcs {
            _init: AtlAxWinInitFn,
            get_control: AtlAxGetControlFn,
        }

        static ATL: OnceLock<Result<AtlProcs, String>> = OnceLock::new();
        let atl = ATL
            .get_or_init(|| unsafe {
                let hmod = LoadLibraryW(w!("atl.dll"))
                    .map_err(|e| format!("LoadLibraryW(atl.dll): {e}"))?;
                let init_addr = GetProcAddress(hmod, s!("AtlAxWinInit"))
                    .ok_or_else(|| "AtlAxWinInit missing in atl.dll".to_owned())?;
                let get_addr = GetProcAddress(hmod, s!("AtlAxGetControl"))
                    .ok_or_else(|| "AtlAxGetControl missing in atl.dll".to_owned())?;
                let init: AtlAxWinInitFn = std::mem::transmute(init_addr);
                let get_control: AtlAxGetControlFn = std::mem::transmute(get_addr);
                let _ = init();
                Ok(AtlProcs {
                    _init: init,
                    get_control,
                })
            })
            .as_ref()
            .map_err(|e| EmbedError::Win32(e.clone()))?;

        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        }

        let parent = HWND(parent_hwnd_raw as *mut c_void);
        let w_px = width.max(320);
        let h_px = height.max(240);

        // Verified CLSIDs / ProgIDs registered in Windows mstscax.dll
        let clsid_candidates = [
            "{8B918B82-7985-4C24-89DF-C33AD2BBFBCD}", // MsTscAx.MsTscAx.10
            "{A3BC03A0-041D-42E3-AD22-882B7865C9C5}", // MsTscAx.MsTscAx.9
            "{54D38BF7-B1EF-4479-9674-1BD6EA465258}", // MsTscAx.MsTscAx.8
            "MsTscAx.MsTscAx",
        ];

        let mut created_hwnd = None;
        let mut rdp_disp: Option<IDispatch> = None;

        for clsid_str in clsid_candidates {
            let title_w: Vec<u16> = clsid_str.encode_utf16().chain(std::iter::once(0)).collect();
            let hwnd = unsafe {
                CreateWindowExW(
                    Default::default(),
                    w!("AtlAxWin"),
                    PCWSTR(title_w.as_ptr()),
                    WS_CHILD | WS_VISIBLE | WS_CLIPCHILDREN | WS_CLIPSIBLINGS,
                    x,
                    y,
                    w_px,
                    h_px,
                    Some(parent),
                    None,
                    None,
                    None,
                )
            };
            let Ok(hwnd) = hwnd else {
                continue;
            };

            let mut unk_raw: *mut c_void = std::ptr::null_mut();
            let hr = unsafe { (atl.get_control)(hwnd, &mut unk_raw) };
            if hr.is_err() || unk_raw.is_null() {
                unsafe {
                    let _ = DestroyWindow(hwnd);
                }
                continue;
            }
            let unk: windows::core::IUnknown = unsafe { windows::core::IUnknown::from_raw(unk_raw) };
            if let Ok(disp) = unk.cast::<IDispatch>() {
                created_hwnd = Some(hwnd);
                rdp_disp = Some(disp);
                break;
            }
            unsafe {
                let _ = DestroyWindow(hwnd);
            }
        }

        let (host_hwnd, disp) = match (created_hwnd, rdp_disp) {
            (Some(h), Some(d)) => (h, d),
            _ => {
                return Err(EmbedError::Win32(
                    "Unable to instantiate MsRdpClient ActiveX control".to_owned(),
                ));
            }
        };

        let password = if profile.has_saved_password {
            load_profile_secret(data_dir, &profile.id).ok().flatten()
        } else {
            None
        };

        com_disp::put_str(&disp, "Server", profile.host.trim()).map_err(EmbedError::Win32)?;
        if !profile.username.trim().is_empty() {
            let _ = com_disp::put_str(&disp, "UserName", profile.username.trim());
        }
        if !profile.domain.trim().is_empty() {
            let _ = com_disp::put_str(&disp, "Domain", profile.domain.trim());
        }

        let (desk_w, desk_h) = match profile.resolution {
            ResolutionPreset::FitWindow => (w_px, h_px),
            other => {
                let (rw, rh) = other.dimensions().unwrap_or((w_px as u32, h_px as u32));
                (rw as i32, rh as i32)
            }
        };
        let _ = com_disp::put_i32(&disp, "DesktopWidth", desk_w.max(640));
        let _ = com_disp::put_i32(&disp, "DesktopHeight", desk_h.max(480));
        let _ = com_disp::put_i32(&disp, "ColorDepth", profile.color_depth as i32);

        if let Some(adv) = com_disp::get_dispatch(&disp, "AdvancedSettings9")
            .or_else(|| com_disp::get_dispatch(&disp, "AdvancedSettings7"))
            .or_else(|| com_disp::get_dispatch(&disp, "AdvancedSettings2"))
        {
            let _ = com_disp::put_i32(&adv, "RDPPort", profile.port as i32);
            let _ = com_disp::put_bool(&adv, "EnableCredSspSupport", profile.enable_nla);
            let _ = com_disp::put_bool(&adv, "SmartSizing", profile.smart_sizing);
            let _ = com_disp::put_bool(&adv, "RedirectClipboard", profile.redirect_clipboard);
            let _ = com_disp::put_bool(&adv, "RedirectDrives", profile.redirect_drives);
            let _ = com_disp::put_i32(
                &adv,
                "AudioRedirectionMode",
                if profile.redirect_audio { 0 } else { 2 },
            );
            let _ = com_disp::put_i32(&adv, "AuthenticationLevel", 2);
            if let Some(pwd) = password
                && !pwd.is_empty()
            {
                let _ = com_disp::put_str(&adv, "ClearTextPassword", &pwd);
            }
        }

        com_disp::call_zero(&disp, "Connect").map_err(EmbedError::Win32)?;

        Ok(Self {
            host_hwnd,
            disp,
            last_size: (w_px, h_px),
            visible: true,
            state: RdpSessionState::Connecting,
        })
    }

    pub fn set_bounds(&mut self, x: i32, y: i32, width: i32, height: i32, show: bool) {
        use windows::Win32::UI::WindowsAndMessaging::{
            HWND_TOP, SW_HIDE, SW_SHOWNOACTIVATE, SWP_NOACTIVATE, SWP_NOZORDER, SetWindowPos,
            ShowWindow,
        };

        let w = width.max(1);
        let h = height.max(1);

        unsafe {
            if show {
                let _ = SetWindowPos(
                    self.host_hwnd,
                    Some(HWND_TOP),
                    x,
                    y,
                    w,
                    h,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                );
                if !self.visible {
                    let _ = ShowWindow(self.host_hwnd, SW_SHOWNOACTIVATE);
                    self.visible = true;
                }
            } else if self.visible {
                let _ = ShowWindow(self.host_hwnd, SW_HIDE);
                self.visible = false;
            }
        }
        self.last_size = (w, h);
    }

    pub fn poll_state(&mut self) -> RdpSessionState {
        let connected = com_disp::get_i32(&self.disp, "Connected").unwrap_or(0);
        self.state = match connected {
            1 => RdpSessionState::Connected,
            2 => RdpSessionState::Connecting,
            _ => RdpSessionState::Disconnected,
        };
        self.state
    }

    pub fn state(&self) -> RdpSessionState {
        self.state
    }

    pub fn disconnect(&mut self) {
        let _ = com_disp::call_zero(&self.disp, "Disconnect");
        self.state = RdpSessionState::Disconnected;
    }
}

#[cfg(windows)]
impl Drop for EmbeddedRdpSession {
    fn drop(&mut self) {
        use windows::Win32::UI::WindowsAndMessaging::DestroyWindow;
        let _ = com_disp::call_zero(&self.disp, "Disconnect");
        unsafe {
            let _ = DestroyWindow(self.host_hwnd);
        }
    }
}

#[cfg(not(windows))]
impl EmbeddedRdpSession {
    pub fn connect(
        _parent_hwnd_raw: isize,
        _data_dir: &Path,
        _profile: &ConnectionProfile,
        _x: i32,
        _y: i32,
        _width: i32,
        _height: i32,
    ) -> Result<Self, EmbedError> {
        Err(EmbedError::Win32("Windows only".to_owned()))
    }

    pub fn set_bounds(&mut self, _x: i32, _y: i32, _width: i32, _height: i32, _show: bool) {}
    pub fn poll_state(&mut self) -> RdpSessionState {
        self.state
    }
    pub fn state(&self) -> RdpSessionState {
        self.state
    }
    pub fn disconnect(&mut self) {}
}
