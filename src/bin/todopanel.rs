#![cfg_attr(windows, windows_subsystem = "windows")]

use std::env;
use std::process::ExitCode;

use todo_cli_rs::core::cli_cmd::VERSION;
use todo_cli_rs::core::config::DockConfig;
use todo_cli_rs::core::dictation_core::{build_wav_16khz_mono, extract_transcript, DictationState};
use todo_cli_rs::core::panel_model::{Layout, PanelModel};
use todo_cli_rs::core::store::TodoStore;

fn run_self_test() -> Result<String, String> {
    let mut model = PanelModel::default();
    let vis = Layout::compute(360, 720, 96).visible_rows();
    model.add_task("alpha", vis);
    model.add_task("beta", vis);
    model.toggle_task(0, vis);
    if model.order != vec![1, 0] {
        return Err("display ordering failed".to_string());
    }
    model.delete_task(1, vis);
    if model.store.len() != 1 || model.selected != Some(0) {
        return Err("selection clamping after delete failed".to_string());
    }
    let cfg = DockConfig::parse(
        &DockConfig {
            docked: true,
            dock_width: 420,
        }
        .serialize(),
    );
    if !cfg.docked || cfg.dock_width != 420 {
        return Err("dock config roundtrip failed".to_string());
    }
    let wav = build_wav_16khz_mono(&[0u8; 32]);
    if &wav[0..4] != b"RIFF" || wav.len() != 76 {
        return Err("wav builder failed".to_string());
    }
    let transcript = extract_transcript(
        br#"{"results":{"channels":[{"alternatives":[{"transcript":"check smoke"}]}]}}"#,
    );
    if transcript.as_deref() != Some("check smoke") {
        return Err("deepgram transcript parser failed".to_string());
    }
    let state = DictationState::Idle.start(true).stop(20_000).finish(true);
    if state != DictationState::Idle {
        return Err("dictation state machine failed".to_string());
    }
    let store = TodoStore::parse("[ ] open\n[x] done\n");
    if store.active_count() != 1 {
        return Err("store active count failed".to_string());
    }
    Ok(format!("self-test ok version={VERSION} visible_rows={vis}"))
}

fn handle_cli_flags(args: &[String]) -> Option<ExitCode> {
    let first = args.first().map(String::as_str)?;
    match first {
        "--version" | "-V" => {
            println!("rusttodopanel {VERSION}");
            Some(ExitCode::SUCCESS)
        }
        "--help" | "-h" => {
            println!(
                "rusttodopanel {VERSION}\n\n\
                 Windows edge-reveal & docked todo panel.\n\n\
                 Flags:\n  --version     print version\n  --help        show help\n  \
                 --doctor      check runtime readiness\n  --self-test   run headless core self-test"
            );
            Some(ExitCode::SUCCESS)
        }
        "--doctor" => {
            let platform = if cfg!(windows) {
                "windows"
            } else {
                "non-windows"
            };
            let has_key = env::var("DEEPGRAM_API_KEY")
                .map(|v| !v.trim().is_empty())
                .unwrap_or(false);
            println!("ok version={VERSION} platform={platform} deepgram_env_key={has_key}");
            Some(ExitCode::SUCCESS)
        }
        "--self-test" => match run_self_test() {
            Ok(msg) => {
                println!("{msg}");
                Some(ExitCode::SUCCESS)
            }
            Err(err) => {
                eprintln!("rusttodopanel self-test failed: {err}");
                Some(ExitCode::from(1))
            }
        },
        _ => None,
    }
}

#[cfg(not(windows))]
fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    if let Some(code) = handle_cli_flags(&args) {
        return code;
    }
    eprintln!("rusttodopanel GUI runs on Windows. Use `rusttodo` on Linux, or pass --self-test.");
    ExitCode::from(1)
}

#[cfg(windows)]
fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    if let Some(code) = handle_cli_flags(&args) {
        return code;
    }
    win_gui::run();
    ExitCode::SUCCESS
}

#[cfg(windows)]
mod win_gui {
    use std::cell::RefCell;
    use std::env;
    use std::ffi::OsString;
    use std::fs;
    use std::os::windows::ffi::OsStringExt;
    use std::path::{Path, PathBuf};
    use std::ptr::{null, null_mut};
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Mutex;
    use std::time::SystemTime;

    use todo_cli_rs::core::config::DockConfig;
    use todo_cli_rs::core::dictation_core::{
        build_wav_16khz_mono, extract_transcript, ApiKey, DictationState, MAX_REC_BYTES,
        MIN_AUDIO_BYTES, SAMPLE_RATE,
    };
    use todo_cli_rs::core::panel_model::{
        Layout, Palette, PanelMode, PanelModel, DARK_PALETTE, LIGHT_PALETTE,
    };
    use todo_cli_rs::core::store::TodoStore;

    use windows_sys::core::GUID;
    use windows_sys::Win32::Foundation::{
        GetLastError, ERROR_ALREADY_EXISTS, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM,
    };
    use windows_sys::Win32::Graphics::Gdi::{
        BeginPaint, BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, CreateFontW, CreatePen,
        CreateSolidBrush, DeleteDC, DeleteObject, DrawTextW, EndPaint, FillRect, GetStockObject,
        IntersectClipRect, InvalidateRect, LineTo, MoveToEx, RestoreDC, RoundRect, SaveDC,
        SelectObject, SetBkColor, SetBkMode, SetTextColor, UpdateWindow, CLEARTYPE_QUALITY,
        DEFAULT_CHARSET, DEFAULT_PITCH, DT_CENTER, DT_END_ELLIPSIS, DT_LEFT, DT_NOPREFIX,
        DT_SINGLELINE, DT_VCENTER, FW_MEDIUM, FW_NORMAL, FW_SEMIBOLD, HBRUSH, HDC, HFONT, HPEN,
        NULL_BRUSH, NULL_PEN, PAINTSTRUCT, PS_SOLID, SRCCOPY, TRANSPARENT,
    };
    use windows_sys::Win32::Media::Audio::{
        waveInAddBuffer, waveInClose, waveInOpen, waveInPrepareHeader, waveInReset, waveInStart,
        waveInStop, waveInUnprepareHeader, CALLBACK_FUNCTION, HWAVEIN, WAVEFORMATEX, WAVEHDR,
        WAVE_MAPPER,
    };
    use windows_sys::Win32::Networking::WinHttp::{
        WinHttpCloseHandle, WinHttpConnect, WinHttpOpen, WinHttpOpenRequest, WinHttpReadData,
        WinHttpReceiveResponse, WinHttpSendRequest, WinHttpSetTimeouts,
        WINHTTP_ACCESS_TYPE_DEFAULT_PROXY, WINHTTP_FLAG_SECURE,
    };
    use windows_sys::Win32::System::Com::CoTaskMemFree;
    use windows_sys::Win32::System::LibraryLoader::{GetModuleFileNameW, GetModuleHandleW};
    use windows_sys::Win32::System::Power::{
        RegisterPowerSettingNotification, UnregisterPowerSettingNotification, HPOWERNOTIFY,
        POWERBROADCAST_SETTING,
    };
    use windows_sys::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};
    use windows_sys::Win32::System::Threading::{
        AttachThreadInput, CreateMutexW, GetCurrentThreadId,
    };
    use windows_sys::Win32::UI::Controls::{EM_SETMARGINS, EM_SETSEL};
    use windows_sys::Win32::UI::HiDpi::GetDpiForSystem;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        GetFocus, GetKeyState, RegisterHotKey, ReleaseCapture, SetCapture, SetFocus,
        TrackMouseEvent, UnregisterHotKey, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT,
        TME_LEAVE, TRACKMOUSEEVENT, VK_CONTROL, VK_DELETE, VK_DOWN, VK_ESCAPE, VK_MENU, VK_NEXT,
        VK_PRIOR, VK_RETURN, VK_SHIFT, VK_SPACE, VK_UP,
    };
    use windows_sys::Win32::UI::Shell::{
        FOLDERID_Desktop, FOLDERID_RoamingAppData, SHAppBarMessage, SHGetKnownFolderPath,
        Shell_NotifyIconW, ABE_RIGHT, ABM_NEW, ABM_QUERYPOS, ABM_REMOVE, ABM_SETPOS,
        ABN_POSCHANGED, APPBARDATA, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE,
        NOTIFYICONDATAW,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        AppendMenuW, BringWindowToTop, CallWindowProcW, CreateIconFromResourceEx, CreatePopupMenu,
        CreateWindowExW, DefWindowProcW, DestroyIcon, DestroyMenu, DestroyWindow, DispatchMessageW,
        FindWindowW, GetClientRect, GetCursorPos, GetForegroundWindow, GetMessageW,
        GetSystemMetrics, GetWindowTextW, GetWindowThreadProcessId, KillTimer, LoadCursorW,
        LoadIconW, MoveWindow, PostMessageW, PostQuitMessage, RegisterClassExW, SendMessageW,
        SetCoalescableTimer, SetCursor, SetForegroundWindow, SetProcessDPIAware, SetTimer,
        SetWindowLongPtrW, SetWindowPos, SetWindowTextW, ShowWindow, SystemParametersInfoW,
        TrackPopupMenu, TranslateMessage, CS_HREDRAW, CS_VREDRAW, ES_AUTOHSCROLL, GWLP_WNDPROC,
        HICON, HMENU, HWND_TOPMOST, IDC_ARROW, IDC_HAND, IDC_SIZEWE, IDI_APPLICATION,
        LR_DEFAULTCOLOR, MF_CHECKED, MF_STRING, MSG, PBT_POWERSETTINGCHANGE, SM_CXSCREEN,
        SM_CYSCREEN, SPI_GETWORKAREA, SWP_NOACTIVATE, SWP_NOZORDER, SW_HIDE, SW_SHOW,
        SW_SHOWNOACTIVATE, TPM_RIGHTBUTTON, WA_INACTIVE, WM_ACTIVATE, WM_APP, WM_CHAR, WM_COMMAND,
        WM_CREATE, WM_CTLCOLOREDIT, WM_DESTROY, WM_ERASEBKGND, WM_HOTKEY, WM_KEYDOWN, WM_KILLFOCUS,
        WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_NULL,
        WM_PAINT, WM_POWERBROADCAST, WM_RBUTTONUP, WM_SETCURSOR, WM_SETTINGCHANGE, WM_SIZE,
        WM_THEMECHANGED, WM_TIMER, WNDCLASSEXW, WNDPROC, WS_CHILD, WS_CLIPCHILDREN,
        WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP, WS_VISIBLE,
    };

    const GUID_CONSOLE_DISPLAY_STATE: GUID = GUID {
        data1: 0x6FE6_9556,
        data2: 0x704A,
        data3: 0x47A0,
        data4: [0x8F, 0x24, 0xC2, 0x8D, 0x93, 0x6F, 0xDA, 0x47],
    };

    const WIM_DATA: u32 = 0x03C0;
    const WM_MOUSELEAVE: u32 = 0x02A3;
    const EC_LEFTMARGIN: u32 = 1;
    const EC_RIGHTMARGIN: u32 = 2;

    const HOTKEY_OPEN: i32 = 1;
    const HOTKEY_DICT: i32 = 2;
    const HOTKEY_DOCK: i32 = 3;
    const ID_TRAY_OPEN: usize = 201;
    const ID_TRAY_QUIT: usize = 202;
    const ID_TRAY_DOCK: usize = 203;
    const WM_TRAY: u32 = WM_APP + 1;
    const WM_DICT_DONE: u32 = WM_APP + 2;
    const WM_SHOW: u32 = WM_APP + 3;
    const WM_APPBAR: u32 = WM_APP + 4;
    const TIMER_POLL: usize = 1;
    const ANIM_MS: u32 = 40;
    const UNPINNED_MS: u32 = 150;
    const IDLE_RELOAD_MS: u32 = 2000;
    const RT_ICON_VERSION: u32 = 0x0003_0000;
    const ICON_BYTES: &[u8] = include_bytes!("../icon.ico");

    const NBUF: usize = 8;
    const BUF_BYTES: usize = 16_384;

    struct DictationRuntime {
        state: DictationState,
        api_key: Option<ApiKey>,
        transcript: Option<String>,
        target_hwnd: usize,
        pcm: Vec<u8>,
        hwi: usize,
        hdrs: Vec<WAVEHDR>,
        abufs: Vec<Vec<u8>>,
    }

    // SAFETY: DictationRuntime is always guarded by DICT_RT Mutex and its Win32 WAVEHDR
    // pointers only reference buffers owned by `abufs` while recording is active.
    unsafe impl Send for DictationRuntime {}

    impl DictationRuntime {
        fn new() -> Self {
            Self {
                state: DictationState::Idle,
                api_key: None,
                transcript: None,
                target_hwnd: 0,
                pcm: Vec::new(),
                hwi: 0,
                hdrs: Vec::new(),
                abufs: Vec::new(),
            }
        }
    }

    static RECORDING_FLAG: AtomicBool = AtomicBool::new(false);
    static DICT_RT: Mutex<Option<DictationRuntime>> = Mutex::new(None);

    fn with_dict<F, R>(f: F) -> R
    where
        F: FnOnce(&mut DictationRuntime) -> R,
    {
        let mut guard = DICT_RT.lock().unwrap_or_else(|e| e.into_inner());
        let rt = guard.get_or_insert_with(DictationRuntime::new);
        f(rt)
    }

    fn to_wide(s: &str) -> Vec<u16> {
        let mut out: Vec<u16> = s.encode_utf16().collect();
        out.push(0);
        out
    }

    fn load_deepgram_key() -> Option<ApiKey> {
        if let Ok(raw) = env::var("DEEPGRAM_API_KEY") {
            if let Some(k) = ApiKey::parse(&raw) {
                return Some(k);
            }
        }
        unsafe {
            let mut buf = [0u16; 260];
            let n = GetModuleFileNameW(null_mut(), buf.as_mut_ptr(), buf.len() as u32) as usize;
            if n > 0 {
                let exe = PathBuf::from(OsString::from_wide(&buf[..n]));
                if let Some(dir) = exe.parent() {
                    if let Ok(raw) = fs::read_to_string(dir.join("deepgram.key")) {
                        return ApiKey::parse(&raw);
                    }
                }
            }
        }
        None
    }

    unsafe extern "system" fn wave_in_proc(
        h: HWAVEIN,
        msg: u32,
        _inst: usize,
        p1: usize,
        _p2: usize,
    ) {
        if msg != WIM_DATA || !RECORDING_FLAG.load(Ordering::Acquire) {
            return;
        }
        let hdr = p1 as *mut WAVEHDR;
        if hdr.is_null() {
            return;
        }
        let recorded = (*hdr).dwBytesRecorded as usize;
        if recorded > 0 && !(*hdr).lpData.is_null() {
            let slice = std::slice::from_raw_parts((*hdr).lpData as *const u8, recorded);
            with_dict(|rt| {
                let remain = MAX_REC_BYTES.saturating_sub(rt.pcm.len());
                let take = remain.min(slice.len());
                rt.pcm.extend_from_slice(&slice[..take]);
            });
        }
        if RECORDING_FLAG.load(Ordering::Acquire) {
            waveInAddBuffer(h, hdr, std::mem::size_of::<WAVEHDR>() as u32);
        }
    }

    fn dict_init_key(hwnd: HWND) {
        let key = load_deepgram_key();
        with_dict(|rt| {
            rt.target_hwnd = hwnd as usize;
            rt.api_key = key;
            if rt.api_key.is_none() {
                rt.state = DictationState::NoKey;
            } else {
                rt.state = DictationState::Idle;
            }
        });
    }

    fn dict_state() -> DictationState {
        with_dict(|rt| rt.state)
    }

    fn dict_take_transcript() -> Option<String> {
        with_dict(|rt| rt.transcript.take())
    }

    fn dict_toggle() {
        if RECORDING_FLAG.load(Ordering::Acquire) {
            dict_stop_and_transcribe();
        } else {
            dict_start();
        }
    }

    fn dict_start() {
        let key_opt = with_dict(|rt| {
            if rt.api_key.is_none() {
                rt.api_key = load_deepgram_key();
            }
            if rt.api_key.is_none() {
                rt.state = DictationState::NoKey;
            }
            rt.api_key.clone()
        });
        if key_opt.is_none() {
            return;
        }
        unsafe {
            let fmt = WAVEFORMATEX {
                wFormatTag: 1,
                nChannels: 1,
                nSamplesPerSec: SAMPLE_RATE,
                nAvgBytesPerSec: SAMPLE_RATE * 2,
                nBlockAlign: 2,
                wBitsPerSample: 16,
                cbSize: 0,
            };
            let mut hwi: HWAVEIN = null_mut();
            let rc = waveInOpen(
                &mut hwi,
                WAVE_MAPPER,
                &fmt,
                wave_in_proc as *const () as usize,
                0,
                CALLBACK_FUNCTION,
            );
            if rc != 0 || hwi.is_null() {
                with_dict(|rt| rt.state = DictationState::Failed);
                return;
            }
            RECORDING_FLAG.store(true, Ordering::Release);
            with_dict(|rt| {
                rt.pcm.clear();
                rt.hwi = hwi as usize;
                rt.abufs = (0..NBUF).map(|_| vec![0u8; BUF_BYTES]).collect();
                rt.hdrs = (0..NBUF).map(|_| std::mem::zeroed::<WAVEHDR>()).collect();
                for i in 0..NBUF {
                    rt.hdrs[i].lpData = rt.abufs[i].as_mut_ptr().cast();
                    rt.hdrs[i].dwBufferLength = BUF_BYTES as u32;
                    waveInPrepareHeader(
                        hwi,
                        &mut rt.hdrs[i],
                        std::mem::size_of::<WAVEHDR>() as u32,
                    );
                    waveInAddBuffer(hwi, &mut rt.hdrs[i], std::mem::size_of::<WAVEHDR>() as u32);
                }
                waveInStart(hwi);
                rt.state = DictationState::Recording;
            });
        }
    }

    fn dict_stop_and_transcribe() {
        RECORDING_FLAG.store(false, Ordering::Release);
        let job = with_dict(|rt| {
            let hwi = rt.hwi as HWAVEIN;
            if !hwi.is_null() {
                unsafe {
                    waveInStop(hwi);
                    waveInReset(hwi);
                    for hdr in &mut rt.hdrs {
                        waveInUnprepareHeader(hwi, hdr, std::mem::size_of::<WAVEHDR>() as u32);
                    }
                    waveInClose(hwi);
                }
                rt.hwi = 0;
            }
            rt.hdrs.clear();
            rt.abufs.clear();
            if rt.pcm.len() < MIN_AUDIO_BYTES {
                rt.pcm.clear();
                rt.state = DictationState::Idle;
                return None;
            }
            rt.state = DictationState::Transcribing;
            let pcm = std::mem::take(&mut rt.pcm);
            let key = rt.api_key.clone()?;
            let hwnd = rt.target_hwnd;
            Some((pcm, key, hwnd))
        });

        let Some((pcm, key, hwnd)) = job else {
            return;
        };
        std::thread::spawn(move || {
            let wav = build_wav_16khz_mono(&pcm);
            let transcript = post_deepgram(&wav, &key);
            with_dict(|rt| {
                if let Some(text) = transcript {
                    rt.transcript = Some(text);
                    rt.state = DictationState::Idle;
                } else {
                    rt.state = DictationState::Failed;
                }
            });
            if hwnd != 0 {
                unsafe {
                    PostMessageW(hwnd as HWND, WM_DICT_DONE, 0, 0);
                }
            }
        });
    }

    fn post_deepgram(wav: &[u8], key: &ApiKey) -> Option<String> {
        unsafe {
            let agent = to_wide("rusttodopanel/0.2");
            let server = to_wide("api.deepgram.com");
            let verb = to_wide("POST");
            let object =
                to_wide("/v1/listen?model=nova-2&smart_format=true&punctuate=true&language=en");
            let session = WinHttpOpen(
                agent.as_ptr(),
                WINHTTP_ACCESS_TYPE_DEFAULT_PROXY,
                null(),
                null(),
                0,
            );
            if session.is_null() {
                return None;
            }
            WinHttpSetTimeouts(session, 5000, 5000, 8000, 20000);
            let conn = WinHttpConnect(session, server.as_ptr(), 443, 0);
            if conn.is_null() {
                WinHttpCloseHandle(session);
                return None;
            }
            let req = WinHttpOpenRequest(
                conn,
                verb.as_ptr(),
                object.as_ptr(),
                null(),
                null(),
                null(),
                WINHTTP_FLAG_SECURE,
            );
            if req.is_null() {
                WinHttpCloseHandle(conn);
                WinHttpCloseHandle(session);
                return None;
            }
            let headers = to_wide(&format!(
                "Authorization: Token {}\r\nContent-Type: audio/wav\r\n",
                key.as_str()
            ));
            let sent = WinHttpSendRequest(
                req,
                headers.as_ptr(),
                u32::MAX,
                wav.as_ptr().cast(),
                wav.len() as u32,
                wav.len() as u32,
                0,
            );
            let mut resp = Vec::new();
            if sent != 0 && WinHttpReceiveResponse(req, null_mut()) != 0 {
                let mut chunk = [0u8; 4096];
                loop {
                    let mut got = 0u32;
                    if WinHttpReadData(req, chunk.as_mut_ptr().cast(), chunk.len() as u32, &mut got)
                        == 0
                        || got == 0
                    {
                        break;
                    }
                    resp.extend_from_slice(&chunk[..got as usize]);
                    if resp.len() >= 128 * 1024 {
                        break;
                    }
                }
            }
            WinHttpCloseHandle(req);
            WinHttpCloseHandle(conn);
            WinHttpCloseHandle(session);
            extract_transcript(&resp)
        }
    }

    struct ThemeGdi {
        pal: Palette,
        br_bg: HBRUSH,
        br_surface: HBRUSH,
        br_input: HBRUSH,
        br_hover: HBRUSH,
        br_sel: HBRUSH,
        br_accent: HBRUSH,
        br_accent_hi: HBRUSH,
        pen_border: HPEN,
        pen_accent: HPEN,
        pen_danger: HPEN,
    }

    impl ThemeGdi {
        unsafe fn create(pal: Palette, dpi: i32) -> Self {
            let px = |v: i32| ((v * dpi + 48) / 96).max(1);
            Self {
                pal,
                br_bg: CreateSolidBrush(pal.bg),
                br_surface: CreateSolidBrush(pal.surface),
                br_input: CreateSolidBrush(pal.input),
                br_hover: CreateSolidBrush(pal.hover),
                br_sel: CreateSolidBrush(pal.sel),
                br_accent: CreateSolidBrush(pal.accent),
                br_accent_hi: CreateSolidBrush(pal.accent_hi),
                pen_border: CreatePen(PS_SOLID, px(1), pal.border),
                pen_accent: CreatePen(PS_SOLID, px(1), pal.accent),
                pen_danger: CreatePen(PS_SOLID, px(1), pal.danger),
            }
        }

        unsafe fn destroy(&self) {
            DeleteObject(self.br_bg);
            DeleteObject(self.br_surface);
            DeleteObject(self.br_input);
            DeleteObject(self.br_hover);
            DeleteObject(self.br_sel);
            DeleteObject(self.br_accent);
            DeleteObject(self.br_accent_hi);
            DeleteObject(self.pen_border);
            DeleteObject(self.pen_accent);
            DeleteObject(self.pen_danger);
        }
    }

    struct GuiState {
        hwnd: HWND,
        hinst: HINSTANCE,
        h_input: HWND,
        h_row_edit: HWND,
        old_input_proc: WNDPROC,
        old_row_edit_proc: WNDPROC,
        font_title: HFONT,
        font_body: HFONT,
        font_done: HFONT,
        font_caption: HFONT,
        font_button: HFONT,
        theme: Option<ThemeGdi>,
        light: bool,
        dpi: i32,
        area_top: i32,
        area_bottom: i32,
        area_right: i32,
        panel_w: i32,
        panel_h: i32,
        panel_y: i32,
        x: i32,
        x_expanded: i32,
        x_collapsed: i32,
        zone_top: i32,
        zone_bottom: i32,
        expanded: bool,
        pinned: bool,
        prev_fg: HWND,
        docked: bool,
        dock_width: i32,
        hover_dock: bool,
        hover_add: bool,
        hover_clear: bool,
        hover_resize: bool,
        hover_row: Option<usize>,
        resizing: bool,
        drag_scroll: bool,
        drag_y: i32,
        drag_scroll0: usize,
        h_icon: HICON,
        nid: NOTIFYICONDATAW,
        todo_path: PathBuf,
        config_path: PathBuf,
        last_mtime: Option<SystemTime>,
        tick_count: u32,
        display_off: bool,
        active_timer_ms: u32,
        model: PanelModel,
    }

    thread_local! {
        static GUI: RefCell<Option<GuiState>> = const { RefCell::new(None) };
    }

    fn with_gui<F, R>(f: F) -> Option<R>
    where
        F: FnOnce(&mut GuiState) -> R,
    {
        GUI.with(|cell| {
            let mut borrow = cell.try_borrow_mut().ok()?;
            Some(f(borrow.as_mut()?))
        })
    }

    fn px(dpi: i32, v: i32) -> i32 {
        (v * dpi + 48) / 96
    }

    fn make_rect(left: i32, top: i32, right: i32, bottom: i32) -> RECT {
        RECT {
            left,
            top,
            right,
            bottom,
        }
    }

    fn in_rect(pt: POINT, rc: RECT) -> bool {
        pt.x >= rc.left && pt.x < rc.right && pt.y >= rc.top && pt.y < rc.bottom
    }

    fn point_from_lparam(lp: LPARAM) -> POINT {
        let u = lp as usize;
        POINT {
            x: (u & 0xFFFF) as u16 as i16 as i32,
            y: ((u >> 16) & 0xFFFF) as u16 as i16 as i32,
        }
    }

    fn resolve_known_folder(folder_id: &windows_sys::core::GUID) -> Option<PathBuf> {
        unsafe {
            let mut raw: *mut u16 = null_mut();
            if SHGetKnownFolderPath(folder_id, 0, null_mut(), &mut raw) == 0 && !raw.is_null() {
                let mut len = 0usize;
                while *raw.add(len) != 0 {
                    len += 1;
                }
                let path = PathBuf::from(OsString::from_wide(std::slice::from_raw_parts(raw, len)));
                CoTaskMemFree(raw.cast());
                return Some(path);
            }
        }
        None
    }

    fn resolve_todo_path() -> PathBuf {
        if let Ok(custom) = env::var("TODO_CLI_FILE") {
            let trimmed = custom.trim();
            if !trimmed.is_empty() {
                return PathBuf::from(trimmed);
            }
        }
        if let Some(desktop) = resolve_known_folder(&FOLDERID_Desktop) {
            return desktop.join("todo.txt");
        }
        PathBuf::from("todo.txt")
    }

    fn resolve_config_path() -> PathBuf {
        if let Some(appdata) = resolve_known_folder(&FOLDERID_RoamingAppData) {
            return appdata.join("zigtodo").join("config.txt");
        }
        PathBuf::from("zigtodo-config.txt")
    }

    fn is_light_theme() -> bool {
        unsafe {
            let subkey =
                to_wide("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize");
            let value = to_wide("AppsUseLightTheme");
            let mut data: u32 = 0;
            let mut size = std::mem::size_of::<u32>() as u32;
            let rc = RegGetValueW(
                HKEY_CURRENT_USER,
                subkey.as_ptr(),
                value.as_ptr(),
                RRF_RT_REG_DWORD,
                null_mut(),
                (&mut data as *mut u32).cast(),
                &mut size,
            );
            rc == 0 && data != 0
        }
    }

    fn file_mtime(path: &Path) -> Option<SystemTime> {
        fs::metadata(path).ok()?.modified().ok()
    }

    impl GuiState {
        fn layout(&self) -> Layout {
            Layout::compute(self.panel_w, self.panel_h, self.dpi)
        }

        fn visible_rows(&self) -> usize {
            self.layout().visible_rows()
        }

        fn row_rect(&self, l: Layout, di: usize) -> RECT {
            let stride = l.row_h + l.row_gap;
            let y = l.list_y + (di as i32 - self.model.scroll as i32) * stride;
            make_rect(l.pad, y, l.list_right, y + l.row_h)
        }

        fn hit_display_row(&self, pt: POINT, l: Layout) -> Option<usize> {
            if pt.y < l.list_y || pt.y >= l.list_bottom || pt.x < l.pad || pt.x > l.list_right {
                return None;
            }
            let stride = (l.row_h + l.row_gap).max(1);
            let rel = pt.y - l.list_y;
            if rel % stride >= l.row_h {
                return None;
            }
            let di = self.model.scroll + (rel / stride) as usize;
            if di < self.model.order.len() {
                Some(di)
            } else {
                None
            }
        }

        fn invalidate(&self) {
            if !self.hwnd.is_null() {
                unsafe {
                    InvalidateRect(self.hwnd, null(), 0);
                }
            }
        }

        fn refresh_theme(&mut self) {
            let light = is_light_theme();
            if self.theme.is_some() && light == self.light {
                return;
            }
            unsafe {
                if let Some(old) = self.theme.take() {
                    old.destroy();
                }
                let pal = if light { LIGHT_PALETTE } else { DARK_PALETTE };
                self.theme = Some(ThemeGdi::create(pal, self.dpi));
            }
            self.light = light;
            self.invalidate();
        }

        fn save_tasks(&mut self) {
            let _ = self.model.store.save_atomic(&self.todo_path);
            self.last_mtime = file_mtime(&self.todo_path);
        }

        fn reload_tasks_if_changed(&mut self, force: bool) {
            if matches!(self.model.mode, PanelMode::Editing(_)) {
                return;
            }
            let mtime = file_mtime(&self.todo_path);
            if !force && mtime == self.last_mtime {
                return;
            }
            if let Ok(store) = TodoStore::load_from_path(&self.todo_path) {
                let vis = self.visible_rows();
                self.model.replace_store(store, vis);
                self.last_mtime = mtime;
                self.invalidate();
            }
        }

        fn save_config(&self) {
            let cfg = DockConfig {
                docked: self.docked,
                dock_width: self.dock_width,
            };
            let _ = cfg.save(&self.config_path);
        }

        fn position_input(&self) {
            if self.h_input.is_null() {
                return;
            }
            let l = self.layout();
            let x = l.pad + px(self.dpi, 12);
            let y = l.input_y + px(self.dpi, 9);
            let w = (l.add_x - px(self.dpi, 10)) - x;
            let h = l.input_h - px(self.dpi, 18);
            unsafe {
                MoveWindow(self.h_input, x, y, w, h, 1);
            }
        }

        fn steal_focus(&mut self) {
            unsafe {
                let fg = GetForegroundWindow();
                if fg != self.hwnd {
                    self.prev_fg = fg;
                }
                let fg_thread = GetWindowThreadProcessId(fg, null_mut());
                let our_thread = GetCurrentThreadId();
                if fg_thread != 0 && fg_thread != our_thread {
                    AttachThreadInput(fg_thread, our_thread, 1);
                    BringWindowToTop(self.hwnd);
                    SetForegroundWindow(self.hwnd);
                    SetFocus(self.h_input);
                    AttachThreadInput(fg_thread, our_thread, 0);
                } else {
                    SetForegroundWindow(self.hwnd);
                    SetFocus(self.h_input);
                }
            }
        }

        fn desired_timer_ms(&self) -> u32 {
            if self.display_off {
                return 0;
            }
            let target = if self.docked || self.expanded {
                self.x_expanded
            } else {
                self.x_collapsed
            };
            if !self.docked && self.x != target {
                ANIM_MS
            } else if !self.docked && !self.expanded {
                0
            } else if !self.docked && self.expanded && !self.pinned {
                UNPINNED_MS
            } else {
                IDLE_RELOAD_MS
            }
        }

        fn sync_timer(&mut self) {
            if self.hwnd.is_null() {
                return;
            }
            let want = self.desired_timer_ms();
            if want == self.active_timer_ms {
                return;
            }
            unsafe {
                if self.active_timer_ms != 0 {
                    KillTimer(self.hwnd, TIMER_POLL);
                }
                if want == ANIM_MS {
                    SetTimer(self.hwnd, TIMER_POLL, want, None);
                } else if want > 0 {
                    let tol = if want >= IDLE_RELOAD_MS { 500 } else { 50 };
                    SetCoalescableTimer(self.hwnd, TIMER_POLL, want, None, tol);
                }
            }
            self.active_timer_ms = want;
        }

        fn expand_and_focus(&mut self) {
            self.reload_tasks_if_changed(false);
            self.expanded = true;
            self.pinned = true;
            self.steal_focus();
            self.invalidate();
            self.sync_timer();
        }

        fn collapse(&mut self, restore: bool) {
            if matches!(self.model.mode, PanelMode::Editing(_)) {
                self.end_edit(false);
            }
            self.model.mode = PanelMode::Normal;
            if self.docked {
                self.invalidate();
                self.sync_timer();
                return;
            }
            self.expanded = false;
            self.pinned = false;
            unsafe {
                if restore && !self.prev_fg.is_null() && self.prev_fg != self.hwnd {
                    SetForegroundWindow(self.prev_fg);
                } else {
                    SetFocus(null_mut());
                }
            }
            self.prev_fg = null_mut();
            self.invalidate();
            self.sync_timer();
        }

        fn toggle_panel(&mut self) {
            if self.docked {
                self.steal_focus();
                return;
            }
            if self.expanded {
                self.collapse(true);
            } else {
                self.expand_and_focus();
            }
        }

        fn position_docked(&mut self) {
            unsafe {
                let sw = GetSystemMetrics(SM_CXSCREEN);
                let sh = GetSystemMetrics(SM_CYSCREEN);
                let mut abd: APPBARDATA = std::mem::zeroed();
                abd.cbSize = std::mem::size_of::<APPBARDATA>() as u32;
                abd.hWnd = self.hwnd;
                abd.uCallbackMessage = WM_APPBAR;
                abd.uEdge = ABE_RIGHT;
                abd.rc = make_rect(0, 0, sw, sh);
                SHAppBarMessage(ABM_QUERYPOS, &mut abd);
                let width = if self.dock_width > 0 {
                    self.dock_width
                } else {
                    px(self.dpi, 360)
                };
                self.dock_width = width;
                abd.rc.left = abd.rc.right - width;
                SHAppBarMessage(ABM_SETPOS, &mut abd);

                let h = abd.rc.bottom - abd.rc.top;
                self.panel_w = width;
                self.panel_h = h;
                self.panel_y = abd.rc.top;
                self.x = abd.rc.left;
                self.x_expanded = abd.rc.left;
                MoveWindow(self.hwnd, abd.rc.left, abd.rc.top, width, h, 1);
            }
            self.position_input();
            self.invalidate();
        }

        fn enter_dock_mode(&mut self) {
            unsafe {
                let mut abd: APPBARDATA = std::mem::zeroed();
                abd.cbSize = std::mem::size_of::<APPBARDATA>() as u32;
                abd.hWnd = self.hwnd;
                abd.uCallbackMessage = WM_APPBAR;
                abd.uEdge = ABE_RIGHT;
                SHAppBarMessage(ABM_NEW, &mut abd);
            }
            self.docked = true;
            if self.dock_width == 0 {
                self.dock_width = px(self.dpi, 360);
            }
            self.expanded = true;
            self.pinned = true;
            self.position_docked();
            self.save_config();
            self.sync_timer();
        }

        fn exit_dock_mode(&mut self) {
            if !self.docked {
                return;
            }
            unsafe {
                let mut abd: APPBARDATA = std::mem::zeroed();
                abd.cbSize = std::mem::size_of::<APPBARDATA>() as u32;
                abd.hWnd = self.hwnd;
                SHAppBarMessage(ABM_REMOVE, &mut abd);
            }
            self.docked = false;
            self.panel_w = px(self.dpi, 360);
            self.panel_y = self.area_top + px(self.dpi, 10);
            self.panel_h = (self.area_bottom - self.area_top) - px(self.dpi, 20);
            self.x_collapsed = self.area_right - px(self.dpi, 6);
            self.x_expanded = self.area_right - self.panel_w;
            self.expanded = false;
            self.pinned = false;
            self.set_panel_x(self.x_collapsed);
            self.position_input();
            self.sync_timer();
            self.save_config();
        }

        fn toggle_dock(&mut self) {
            if self.docked {
                self.exit_dock_mode();
            } else {
                self.enter_dock_mode();
            }
            self.invalidate();
        }

        fn set_panel_x(&mut self, x: i32) {
            self.x = x;
            unsafe {
                SetWindowPos(
                    self.hwnd,
                    HWND_TOPMOST,
                    x,
                    self.panel_y,
                    self.panel_w,
                    self.panel_h,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                );
            }
        }

        fn add_from_input(&mut self) {
            let text = read_window_text(self.h_input);
            let trimmed = text.trim();
            if trimmed.is_empty() {
                return;
            }
            unsafe {
                let empty = to_wide("");
                SetWindowTextW(self.h_input, empty.as_ptr());
            }
            let vis = self.visible_rows();
            if self.model.add_task(trimmed, vis) {
                self.save_tasks();
                self.invalidate();
            }
            unsafe {
                SetFocus(self.h_input);
            }
        }

        fn start_edit(&mut self) {
            let Some(idx) = self.model.start_edit() else {
                return;
            };
            let Some(di) = self.model.display_pos_of(idx) else {
                self.model.cancel_edit();
                return;
            };
            let l = self.layout();
            let mut rc = self.row_rect(l, di);
            rc.left += px(self.dpi, 38);
            rc.right -= px(self.dpi, 8);
            rc.top += px(self.dpi, 3);
            rc.bottom -= px(self.dpi, 3);
            let current = to_wide(&self.model.store.tasks()[idx].text);
            unsafe {
                MoveWindow(
                    self.h_row_edit,
                    rc.left,
                    rc.top,
                    rc.right - rc.left,
                    rc.bottom - rc.top,
                    1,
                );
                SetWindowTextW(self.h_row_edit, current.as_ptr());
                ShowWindow(self.h_row_edit, SW_SHOW);
                SetFocus(self.h_row_edit);
                SendMessageW(self.h_row_edit, EM_SETSEL, 0, -1);
            }
            self.invalidate();
        }

        fn end_edit(&mut self, commit: bool) {
            if !matches!(self.model.mode, PanelMode::Editing(_)) {
                return;
            }
            if commit {
                let text = read_window_text(self.h_row_edit);
                let vis = self.visible_rows();
                if self.model.commit_edit(&text, vis) {
                    self.save_tasks();
                }
            } else {
                self.model.cancel_edit();
            }
            unsafe {
                ShowWindow(self.h_row_edit, SW_HIDE);
                SetFocus(self.hwnd);
            }
            self.invalidate();
        }
    }

    fn read_window_text(hwnd: HWND) -> String {
        unsafe {
            let mut buf = [0u16; 1024];
            let n = GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32);
            if n <= 0 {
                return String::new();
            }
            String::from_utf16_lossy(&buf[..n as usize])
        }
    }

    fn ctrl_down() -> bool {
        unsafe { GetKeyState(VK_CONTROL as i32) < 0 }
    }

    unsafe fn fill_rounded(hdc: HDC, rc: RECT, radius: i32, brush: HBRUSH) {
        let ob = SelectObject(hdc, brush);
        let op = SelectObject(hdc, GetStockObject(NULL_PEN));
        RoundRect(
            hdc,
            rc.left,
            rc.top,
            rc.right,
            rc.bottom,
            radius * 2,
            radius * 2,
        );
        SelectObject(hdc, op);
        SelectObject(hdc, ob);
    }

    unsafe fn stroke_rounded(hdc: HDC, rc: RECT, radius: i32, pen: HPEN) {
        let ob = SelectObject(hdc, GetStockObject(NULL_BRUSH));
        let op = SelectObject(hdc, pen);
        RoundRect(
            hdc,
            rc.left,
            rc.top,
            rc.right,
            rc.bottom,
            radius * 2,
            radius * 2,
        );
        SelectObject(hdc, op);
        SelectObject(hdc, ob);
    }

    unsafe fn draw_text(hdc: HDC, text: &str, rc: RECT, flags: u32, color: u32, font: HFONT) {
        let wide = to_wide(text);
        let mut r = rc;
        let of = SelectObject(hdc, font);
        SetTextColor(hdc, color);
        SetBkMode(hdc, TRANSPARENT as i32);
        DrawTextW(hdc, wide.as_ptr(), (wide.len() - 1) as i32, &mut r, flags);
        SelectObject(hdc, of);
    }

    unsafe fn draw_scene(st: &GuiState, hdc: HDC, full: RECT) {
        let Some(th) = st.theme.as_ref() else {
            return;
        };
        let l = st.layout();
        let dpi = st.dpi;
        FillRect(hdc, &full, th.br_bg);

        draw_text(
            hdc,
            "RUSTTODO",
            make_rect(l.pad, l.header_y, st.panel_w, l.header_y + l.header_h),
            DT_LEFT | DT_VCENTER | DT_SINGLELINE,
            th.pal.text,
            st.font_title,
        );
        let active_label = format!("{} left", st.model.store.active_count());
        draw_text(
            hdc,
            &active_label,
            make_rect(
                l.pad + px(dpi, 110),
                l.header_y,
                st.panel_w,
                l.header_y + l.header_h,
            ),
            DT_LEFT | DT_VCENTER | DT_SINGLELINE,
            th.pal.faint,
            st.font_caption,
        );

        let crc = make_rect(
            l.clear_x,
            l.clear_y,
            l.clear_x + l.clear_w,
            l.clear_y + l.clear_h,
        );
        if st.hover_clear {
            fill_rounded(hdc, crc, px(dpi, 6), th.br_hover);
        }
        draw_text(
            hdc,
            "Clear",
            crc,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE,
            if st.hover_clear {
                th.pal.danger
            } else {
                th.pal.muted
            },
            st.font_caption,
        );

        let drc = make_rect(
            l.dock_x,
            l.clear_y,
            l.dock_x + l.dock_w,
            l.clear_y + l.dock_h,
        );
        if st.hover_dock {
            fill_rounded(hdc, drc, px(dpi, 6), th.br_hover);
        }
        draw_text(
            hdc,
            if st.docked { "Undock" } else { "Dock" },
            drc,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE,
            if st.docked {
                th.pal.accent
            } else {
                th.pal.muted
            },
            st.font_caption,
        );

        let container = make_rect(
            l.pad,
            l.input_y,
            l.add_x - px(dpi, 10),
            l.input_y + l.input_h,
        );
        fill_rounded(hdc, container, px(dpi, 10), th.br_input);
        let pen = if GetFocus() == st.h_input {
            th.pen_accent
        } else {
            th.pen_border
        };
        stroke_rounded(hdc, container, px(dpi, 10), pen);

        let add_rc = make_rect(l.add_x, l.input_y, l.add_x + l.add_w, l.input_y + l.input_h);
        fill_rounded(
            hdc,
            add_rc,
            px(dpi, 10),
            if st.hover_add {
                th.br_accent_hi
            } else {
                th.br_accent
            },
        );
        draw_text(
            hdc,
            "Add",
            add_rc,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE,
            th.pal.on_accent,
            st.font_button,
        );

        let saved = SaveDC(hdc);
        IntersectClipRect(hdc, 0, l.list_y, st.panel_w, l.list_bottom);
        let vis = l.visible_rows();
        let tasks = st.model.store.tasks();
        for slot in 0..vis {
            let di = st.model.scroll + slot;
            let Some(&ti) = st.model.order.get(di) else {
                break;
            };
            let rc = st.row_rect(l, di);
            if rc.bottom > l.list_bottom {
                break;
            }
            let t = &tasks[ti];
            let selected = st.model.selected == Some(ti);
            let hovered = st.hover_row == Some(ti);
            let editing_row = matches!(st.model.mode, PanelMode::Editing(ei) if ei == ti);

            let bg = if editing_row {
                th.br_input
            } else if selected {
                th.br_sel
            } else if hovered {
                th.br_hover
            } else {
                th.br_surface
            };
            fill_rounded(hdc, rc, px(dpi, 9), bg);

            if selected && !editing_row {
                let bar = make_rect(
                    rc.left,
                    rc.top + px(dpi, 7),
                    rc.left + px(dpi, 3),
                    rc.bottom - px(dpi, 7),
                );
                fill_rounded(hdc, bar, px(dpi, 2), th.br_accent);
            }

            let cb_top = rc.top + (l.row_h - px(dpi, 18)) / 2;
            let cb = make_rect(
                rc.left + px(dpi, 13),
                cb_top,
                rc.left + px(dpi, 13) + px(dpi, 18),
                cb_top + px(dpi, 18),
            );
            if t.done {
                fill_rounded(hdc, cb, px(dpi, 5), th.br_accent);
                let check_pen = CreatePen(PS_SOLID, px(dpi, 2).max(2), th.pal.on_accent);
                let op = SelectObject(hdc, check_pen);
                MoveToEx(hdc, cb.left + px(dpi, 4), cb.top + px(dpi, 9), null_mut());
                LineTo(hdc, cb.left + px(dpi, 7), cb.top + px(dpi, 12));
                LineTo(hdc, cb.left + px(dpi, 14), cb.top + px(dpi, 5));
                SelectObject(hdc, op);
                DeleteObject(check_pen);
            } else {
                fill_rounded(hdc, cb, px(dpi, 5), th.br_bg);
                stroke_rounded(
                    hdc,
                    cb,
                    px(dpi, 5),
                    if hovered || selected {
                        th.pen_accent
                    } else {
                        th.pen_border
                    },
                );
            }

            if !editing_row {
                let tr = make_rect(
                    cb.right + px(dpi, 12),
                    rc.top,
                    rc.right - px(dpi, 10),
                    rc.bottom,
                );
                draw_text(
                    hdc,
                    &t.text,
                    tr,
                    DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX,
                    if t.done { th.pal.faint } else { th.pal.text },
                    if t.done { st.font_done } else { st.font_body },
                );
            }
        }

        if tasks.is_empty() {
            draw_text(
                hdc,
                "Nothing here. Add a task or press Ctrl+Alt+D.",
                make_rect(l.pad, l.list_y, l.list_right, l.list_y + px(dpi, 60)),
                DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
                th.pal.faint,
                st.font_caption,
            );
        }

        if tasks.len() > vis {
            let track = make_rect(
                st.panel_w - l.pad - px(dpi, 4),
                l.list_y,
                st.panel_w - l.pad,
                l.list_bottom,
            );
            fill_rounded(hdc, track, px(dpi, 2), th.br_surface);
            let track_h = track.bottom - track.top;
            let thumb_h = px(dpi, 28).max((track_h * vis as i32) / tasks.len() as i32);
            let max_scroll = (tasks.len() - vis) as i32;
            let off = if max_scroll == 0 {
                0
            } else {
                ((track_h - thumb_h) * st.model.scroll as i32) / max_scroll
            };
            let thumb = make_rect(
                track.left,
                track.top + off,
                track.right,
                track.top + off + thumb_h,
            );
            fill_rounded(hdc, thumb, px(dpi, 2), th.br_hover);
        }
        RestoreDC(hdc, saved);

        let (hint, color) = match dict_state() {
            DictationState::Recording => ("Listening... press again to stop", th.pal.danger),
            DictationState::Transcribing => ("Transcribing...", th.pal.faint),
            DictationState::NoKey => ("Dictation: set DEEPGRAM_API_KEY", th.pal.faint),
            DictationState::Failed => ("Dictation failed", th.pal.danger),
            DictationState::Idle => (
                "j/k move   ctrl+enter edit   ctrl+e done   del remove",
                th.pal.faint,
            ),
        };
        draw_text(
            hdc,
            hint,
            make_rect(
                l.pad,
                l.footer_y,
                st.panel_w - l.pad,
                l.footer_y + px(dpi, 20),
            ),
            DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
            color,
            st.font_caption,
        );

        if matches!(st.model.mode, PanelMode::ConfirmPurge) {
            let cw = st.panel_w - l.pad * 4;
            let mid = st.panel_h / 2;
            let card = make_rect(
                l.pad * 2,
                mid - px(dpi, 52),
                l.pad * 2 + cw,
                mid + px(dpi, 52),
            );
            fill_rounded(hdc, card, px(dpi, 12), th.br_surface);
            stroke_rounded(hdc, card, px(dpi, 12), th.pen_danger);
            draw_text(
                hdc,
                "Clear tasks?",
                make_rect(
                    card.left + px(dpi, 8),
                    card.top + px(dpi, 14),
                    card.right - px(dpi, 8),
                    card.top + px(dpi, 40),
                ),
                DT_CENTER | DT_VCENTER | DT_SINGLELINE,
                th.pal.text,
                st.font_title,
            );
            draw_text(
                hdc,
                "y = clear all     d = clear checked",
                make_rect(
                    card.left + px(dpi, 8),
                    card.top + px(dpi, 42),
                    card.right - px(dpi, 8),
                    card.top + px(dpi, 64),
                ),
                DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
                th.pal.text,
                st.font_caption,
            );
            draw_text(
                hdc,
                "esc = cancel",
                make_rect(
                    card.left + px(dpi, 8),
                    card.top + px(dpi, 66),
                    card.right - px(dpi, 8),
                    card.bottom - px(dpi, 12),
                ),
                DT_CENTER | DT_VCENTER | DT_SINGLELINE,
                th.pal.muted,
                st.font_caption,
            );
        }
    }

    fn on_key(st: &mut GuiState, wp: WPARAM) {
        st.pinned = true;
        let vis = st.visible_rows();
        if matches!(st.model.mode, PanelMode::ConfirmPurge) {
            if wp == b'Y' as usize || wp == b'y' as usize {
                st.model.purge_all(vis);
                st.save_tasks();
                st.invalidate();
            } else if wp == b'D' as usize || wp == b'd' as usize {
                st.model.purge_done(vis);
                st.save_tasks();
                st.invalidate();
            } else if wp == VK_ESCAPE as usize || wp == b'N' as usize || wp == b'n' as usize {
                st.model.mode = PanelMode::Normal;
                st.invalidate();
            }
            return;
        }
        match wp {
            x if x == b'J' as usize || x == VK_DOWN as usize => {
                st.model.move_selection(1, vis);
                st.invalidate();
            }
            x if x == b'K' as usize || x == VK_UP as usize => {
                st.model.move_selection(-1, vis);
                st.invalidate();
            }
            x if x == VK_NEXT as usize => {
                st.model.move_selection(vis as isize, vis);
                st.invalidate();
            }
            x if x == VK_PRIOR as usize => {
                st.model.move_selection(-(vis as isize), vis);
                st.invalidate();
            }
            x if x == VK_ESCAPE as usize => st.collapse(true),
            x if x == VK_DELETE as usize => {
                if ctrl_down() {
                    st.model.request_purge();
                    st.invalidate();
                } else if st.model.delete_selected(vis) {
                    st.save_tasks();
                    st.invalidate();
                }
            }
            x if x == VK_SPACE as usize => {
                if st.model.toggle_selected(vis) {
                    st.save_tasks();
                    st.invalidate();
                }
            }
            x if x == VK_RETURN as usize => {
                if ctrl_down() {
                    st.start_edit();
                } else if st.model.toggle_selected(vis) {
                    st.save_tasks();
                    st.invalidate();
                }
            }
            x if x == b'E' as usize && ctrl_down() => {
                if st.model.toggle_selected(vis) {
                    st.save_tasks();
                    st.invalidate();
                }
            }
            x if x == b'D' as usize && ctrl_down() => {
                st.expanded = true;
                st.pinned = true;
                dict_toggle();
                st.invalidate();
            }
            _ => {}
        }
    }

    unsafe extern "system" fn edit_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
        let Some((is_row, old_proc)) = with_gui(|st| {
            let is_row = hwnd == st.h_row_edit;
            let old = if is_row {
                st.old_row_edit_proc
            } else {
                st.old_input_proc
            };
            (is_row, old)
        }) else {
            return DefWindowProcW(hwnd, msg, wp, lp);
        };
        match msg {
            WM_LBUTTONDOWN => {
                with_gui(|st| st.pinned = true);
            }
            WM_KEYDOWN => {
                let mut handled = false;
                with_gui(|st| {
                    if wp != VK_SHIFT as usize
                        && wp != VK_CONTROL as usize
                        && wp != VK_MENU as usize
                    {
                        st.pinned = true;
                    }
                    if !is_row {
                        if matches!(st.model.mode, PanelMode::ConfirmPurge) {
                            on_key(st, wp);
                            handled = true;
                            return;
                        }
                        if ctrl_down() && (wp == VK_DELETE as usize || wp == b'E' as usize) {
                            on_key(st, wp);
                            handled = true;
                            return;
                        }
                    }
                    if wp == VK_RETURN as usize || wp == VK_ESCAPE as usize {
                        if is_row {
                            st.end_edit(wp == VK_RETURN as usize);
                        } else if wp == VK_RETURN as usize {
                            st.add_from_input();
                        } else {
                            st.collapse(true);
                        }
                        handled = true;
                        return;
                    }
                    if !is_row && wp == VK_DOWN as usize {
                        SetFocus(st.hwnd);
                        let vis = st.visible_rows();
                        st.model.move_selection(1, vis);
                        st.invalidate();
                        handled = true;
                    }
                });
                if handled {
                    return 0;
                }
            }
            WM_CHAR if wp == b'\r' as usize || wp == b'\n' as usize => return 0,
            WM_KILLFOCUS => {
                let mut handled = false;
                with_gui(|st| {
                    if is_row && matches!(st.model.mode, PanelMode::Editing(_)) {
                        st.end_edit(true);
                        handled = true;
                    }
                });
                if handled {
                    return 0;
                }
            }
            _ => {}
        }
        CallWindowProcW(old_proc, hwnd, msg, wp, lp)
    }

    unsafe fn load_embedded_icon() -> HICON {
        if ICON_BYTES.len() >= 22 {
            let count = u16::from_le_bytes([ICON_BYTES[4], ICON_BYTES[5]]);
            if count > 0 {
                let size = u32::from_le_bytes([
                    ICON_BYTES[14],
                    ICON_BYTES[15],
                    ICON_BYTES[16],
                    ICON_BYTES[17],
                ]);
                let offset = u32::from_le_bytes([
                    ICON_BYTES[18],
                    ICON_BYTES[19],
                    ICON_BYTES[20],
                    ICON_BYTES[21],
                ]) as usize;
                if let Some(end) = offset.checked_add(size as usize) {
                    if end <= ICON_BYTES.len() {
                        let h = CreateIconFromResourceEx(
                            ICON_BYTES[offset..end].as_ptr(),
                            size,
                            1,
                            RT_ICON_VERSION,
                            0,
                            0,
                            LR_DEFAULTCOLOR,
                        );
                        if !h.is_null() {
                            return h;
                        }
                    }
                }
            }
        }
        LoadIconW(null_mut(), IDI_APPLICATION)
    }

    unsafe extern "system" fn wnd_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
        match msg {
            WM_CREATE => {
                with_gui(|st| {
                    st.hwnd = hwnd;
                    let edit_cls = to_wide("EDIT");
                    st.h_input = CreateWindowExW(
                        0,
                        edit_cls.as_ptr(),
                        null(),
                        WS_CHILD | WS_VISIBLE | ES_AUTOHSCROLL as u32,
                        0,
                        0,
                        10,
                        10,
                        hwnd,
                        1001usize as HMENU,
                        st.hinst,
                        null(),
                    );
                    st.h_row_edit = CreateWindowExW(
                        0,
                        edit_cls.as_ptr(),
                        null(),
                        WS_CHILD | ES_AUTOHSCROLL as u32,
                        0,
                        0,
                        10,
                        10,
                        hwnd,
                        1002usize as HMENU,
                        st.hinst,
                        null(),
                    );
                    let ep = edit_proc as *const () as usize as isize;
                    let oi = SetWindowLongPtrW(st.h_input, GWLP_WNDPROC, ep);
                    st.old_input_proc = std::mem::transmute::<isize, WNDPROC>(oi);
                    let orr = SetWindowLongPtrW(st.h_row_edit, GWLP_WNDPROC, ep);
                    st.old_row_edit_proc = std::mem::transmute::<isize, WNDPROC>(orr);
                    let margin = px(st.dpi, 6) as isize;
                    SendMessageW(
                        st.h_input,
                        EM_SETMARGINS,
                        (EC_LEFTMARGIN | EC_RIGHTMARGIN) as usize,
                        margin,
                    );
                    SendMessageW(
                        st.h_row_edit,
                        EM_SETMARGINS,
                        (EC_LEFTMARGIN | EC_RIGHTMARGIN) as usize,
                        margin,
                    );
                    st.position_input();
                    SetFocus(st.h_input);
                });
                0
            }
            WM_SIZE => {
                with_gui(|st| st.position_input());
                0
            }
            WM_SETTINGCHANGE | WM_THEMECHANGED => {
                with_gui(|st| st.refresh_theme());
                0
            }
            WM_ACTIVATE => {
                if (wp & 0xFFFF) == WA_INACTIVE as usize {
                    with_gui(|st| {
                        if st.expanded && !st.docked {
                            st.prev_fg = null_mut();
                            st.collapse(false);
                        }
                    });
                }
                0
            }
            WM_PAINT => {
                let mut ps: PAINTSTRUCT = std::mem::zeroed();
                let hdc = BeginPaint(hwnd, &mut ps);
                let mut rc = RECT {
                    left: 0,
                    top: 0,
                    right: 0,
                    bottom: 0,
                };
                GetClientRect(hwnd, &mut rc);
                let mem = CreateCompatibleDC(hdc);
                let bmp = CreateCompatibleBitmap(hdc, rc.right, rc.bottom);
                let old = SelectObject(mem, bmp);
                with_gui(|st| draw_scene(st, mem, make_rect(0, 0, rc.right, rc.bottom)));
                BitBlt(hdc, 0, 0, rc.right, rc.bottom, mem, 0, 0, SRCCOPY);
                SelectObject(mem, old);
                DeleteObject(bmp);
                DeleteDC(mem);
                EndPaint(hwnd, &ps);
                0
            }
            WM_ERASEBKGND => 1,
            WM_MOUSEMOVE => {
                let pt = point_from_lparam(lp);
                with_gui(|st| {
                    if !st.docked && !st.expanded && !st.drag_scroll {
                        let screen_y = st.panel_y + pt.y;
                        if screen_y >= st.zone_top && screen_y < st.zone_bottom {
                            st.reload_tasks_if_changed(false);
                            st.expanded = true;
                            st.pinned = false;
                            st.steal_focus();
                            st.invalidate();
                            st.sync_timer();
                        }
                        return;
                    }
                    if st.resizing {
                        let mut cur = POINT { x: 0, y: 0 };
                        GetCursorPos(&mut cur);
                        let sw = GetSystemMetrics(SM_CXSCREEN);
                        let nw = (sw - cur.x).clamp(px(st.dpi, 220), px(st.dpi, 680));
                        if nw != st.dock_width {
                            st.dock_width = nw;
                            st.position_docked();
                        }
                        return;
                    }
                    let l = st.layout();
                    let confirm = matches!(st.model.mode, PanelMode::ConfirmPurge);
                    let ha = in_rect(
                        pt,
                        make_rect(l.add_x, l.input_y, l.add_x + l.add_w, l.input_y + l.input_h),
                    );
                    let hc = !confirm
                        && in_rect(
                            pt,
                            make_rect(
                                l.clear_x,
                                l.clear_y,
                                l.clear_x + l.clear_w,
                                l.clear_y + l.clear_h,
                            ),
                        );
                    let hd = !confirm
                        && in_rect(
                            pt,
                            make_rect(
                                l.dock_x,
                                l.clear_y,
                                l.dock_x + l.dock_w,
                                l.clear_y + l.dock_h,
                            ),
                        );
                    let hrz = st.docked && pt.x <= px(st.dpi, 6);
                    let hr = st
                        .hit_display_row(pt, l)
                        .and_then(|di| st.model.order.get(di).copied());
                    let mut changed = ha != st.hover_add
                        || hc != st.hover_clear
                        || hd != st.hover_dock
                        || hrz != st.hover_resize
                        || hr != st.hover_row;
                    st.hover_add = ha;
                    st.hover_clear = hc;
                    st.hover_dock = hd;
                    st.hover_resize = hrz;
                    st.hover_row = hr;
                    if st.drag_scroll {
                        let track_h = l.list_bottom - l.list_y;
                        let vis = l.visible_rows() as i32;
                        let content = st.model.store.len().max(1) as i32;
                        let thumb_h = px(st.dpi, 28).max((track_h * vis) / content);
                        let span = (track_h - thumb_h).max(1);
                        let max_scroll = (content - vis).max(0);
                        let dy = pt.y - st.drag_y;
                        let target = (st.drag_scroll0 as i32 + (dy * max_scroll) / span)
                            .clamp(0, max_scroll);
                        st.model.scroll = target as usize;
                        changed = true;
                    }
                    if changed {
                        st.invalidate();
                    }
                    let mut tme = TRACKMOUSEEVENT {
                        cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_LEAVE,
                        hwndTrack: st.hwnd,
                        dwHoverTime: 0,
                    };
                    TrackMouseEvent(&mut tme);
                });
                0
            }
            WM_MOUSELEAVE => {
                with_gui(|st| {
                    st.hover_add = false;
                    st.hover_clear = false;
                    st.hover_dock = false;
                    st.hover_resize = false;
                    st.hover_row = None;
                    st.invalidate();
                });
                0
            }
            WM_LBUTTONDOWN => {
                let pt = point_from_lparam(lp);
                with_gui(|st| {
                    st.pinned = true;
                    st.sync_timer();
                    SetFocus(st.hwnd);
                    if matches!(st.model.mode, PanelMode::ConfirmPurge) {
                        st.model.mode = PanelMode::Normal;
                        st.invalidate();
                        return;
                    }
                    if st.docked && pt.x <= px(st.dpi, 6) {
                        st.resizing = true;
                        SetCapture(st.hwnd);
                        return;
                    }
                    let l = st.layout();
                    let vis = l.visible_rows();
                    let content = st.model.store.len();
                    if content > vis
                        && pt.x >= st.panel_w - l.pad - px(st.dpi, 8)
                        && pt.y >= l.list_y
                        && pt.y < l.list_bottom
                    {
                        let track_h = l.list_bottom - l.list_y;
                        let thumb_h = px(st.dpi, 28).max((track_h * vis as i32) / content as i32);
                        let max_scroll = (content - vis) as i32;
                        let off = if max_scroll == 0 {
                            0
                        } else {
                            ((track_h - thumb_h) * st.model.scroll as i32) / max_scroll
                        };
                        if pt.y >= l.list_y + off && pt.y < l.list_y + off + thumb_h {
                            st.drag_scroll = true;
                            st.drag_y = pt.y;
                            st.drag_scroll0 = st.model.scroll;
                            SetCapture(st.hwnd);
                        }
                        return;
                    }
                    if let Some(di) = st.hit_display_row(pt, l) {
                        if let Some(&ti) = st.model.order.get(di) {
                            st.model.selected = Some(ti);
                            let rc = st.row_rect(l, di);
                            let cb_left = rc.left + px(st.dpi, 13);
                            let cb_right = cb_left + px(st.dpi, 18);
                            if pt.x >= cb_left - px(st.dpi, 4) && pt.x <= cb_right + px(st.dpi, 4) {
                                if st.model.toggle_task(ti, vis) {
                                    st.save_tasks();
                                }
                            } else {
                                SetFocus(st.hwnd);
                            }
                            st.invalidate();
                        }
                    }
                });
                0
            }
            WM_LBUTTONUP => {
                let pt = point_from_lparam(lp);
                with_gui(|st| {
                    if st.resizing {
                        st.resizing = false;
                        ReleaseCapture();
                        st.save_config();
                        return;
                    }
                    if st.drag_scroll {
                        st.drag_scroll = false;
                        ReleaseCapture();
                        return;
                    }
                    let l = st.layout();
                    if in_rect(
                        pt,
                        make_rect(l.add_x, l.input_y, l.add_x + l.add_w, l.input_y + l.input_h),
                    ) {
                        st.add_from_input();
                    } else if in_rect(
                        pt,
                        make_rect(
                            l.dock_x,
                            l.clear_y,
                            l.dock_x + l.dock_w,
                            l.clear_y + l.dock_h,
                        ),
                    ) {
                        st.toggle_dock();
                    } else if in_rect(
                        pt,
                        make_rect(
                            l.clear_x,
                            l.clear_y,
                            l.clear_x + l.clear_w,
                            l.clear_y + l.clear_h,
                        ),
                    ) {
                        st.model.request_purge();
                        st.invalidate();
                    }
                });
                0
            }
            WM_LBUTTONDBLCLK => {
                let pt = point_from_lparam(lp);
                with_gui(|st| {
                    let l = st.layout();
                    let vis = l.visible_rows();
                    if let Some(di) = st.hit_display_row(pt, l) {
                        if let Some(&ti) = st.model.order.get(di) {
                            if st.model.toggle_task(ti, vis) {
                                st.save_tasks();
                                st.invalidate();
                            }
                        }
                    }
                });
                0
            }
            WM_MOUSEWHEEL => {
                let delta = ((wp >> 16) & 0xFFFF) as u16 as i16;
                with_gui(|st| {
                    let vis = st.visible_rows();
                    st.model.scroll_by(if delta > 0 { -3 } else { 3 }, vis);
                    st.invalidate();
                });
                0
            }
            WM_KEYDOWN => {
                with_gui(|st| on_key(st, wp));
                0
            }
            WM_CTLCOLOREDIT => with_gui(|st| {
                let Some(th) = st.theme.as_ref() else {
                    return 0;
                };
                let hdc = wp as HDC;
                SetTextColor(hdc, th.pal.text);
                SetBkColor(hdc, th.pal.input);
                th.br_input as isize
            })
            .unwrap_or(0),
            WM_HOTKEY => {
                with_gui(|st| match wp as i32 {
                    HOTKEY_OPEN => st.toggle_panel(),
                    HOTKEY_DICT => {
                        st.expanded = true;
                        st.pinned = true;
                        dict_toggle();
                        st.invalidate();
                        st.sync_timer();
                    }
                    HOTKEY_DOCK => st.toggle_dock(),
                    _ => {}
                });
                0
            }
            WM_APPBAR => {
                if (wp & 0xFFFF) == ABN_POSCHANGED as usize {
                    with_gui(|st| {
                        if st.docked {
                            st.position_docked();
                        }
                    });
                }
                0
            }
            WM_SHOW => {
                with_gui(|st| st.expand_and_focus());
                0
            }
            WM_DICT_DONE => {
                if let Some(text) = dict_take_transcript() {
                    with_gui(|st| {
                        let vis = st.visible_rows();
                        if st.model.add_task(&text, vis) {
                            st.save_tasks();
                        }
                        st.invalidate();
                    });
                } else {
                    with_gui(|st| st.invalidate());
                }
                0
            }
            WM_TRAY => {
                let ev = (lp & 0xFFFF) as u32;
                if ev == WM_LBUTTONUP || ev == WM_LBUTTONDBLCLK {
                    with_gui(|st| st.toggle_panel());
                } else if ev == WM_RBUTTONUP {
                    if let Some((menu_hwnd, docked)) = with_gui(|st| (st.hwnd, st.docked)) {
                        let m = CreatePopupMenu();
                        if !m.is_null() {
                            let open_w = to_wide("Open RustTodo");
                            let dock_w = to_wide("Dock to Right Edge");
                            let quit_w = to_wide("Quit");
                            AppendMenuW(m, MF_STRING, ID_TRAY_OPEN, open_w.as_ptr());
                            let dock_flags = MF_STRING | if docked { MF_CHECKED } else { 0 };
                            AppendMenuW(m, dock_flags, ID_TRAY_DOCK, dock_w.as_ptr());
                            AppendMenuW(m, MF_STRING, ID_TRAY_QUIT, quit_w.as_ptr());
                            let mut pt = POINT { x: 0, y: 0 };
                            GetCursorPos(&mut pt);
                            SetForegroundWindow(menu_hwnd);
                            TrackPopupMenu(m, TPM_RIGHTBUTTON, pt.x, pt.y, 0, menu_hwnd, null());
                            PostMessageW(menu_hwnd, WM_NULL, 0, 0);
                            DestroyMenu(m);
                        }
                    }
                }
                0
            }
            WM_COMMAND => {
                match wp & 0xFFFF {
                    ID_TRAY_OPEN => {
                        with_gui(|st| st.expand_and_focus());
                    }
                    ID_TRAY_DOCK => {
                        with_gui(|st| st.toggle_dock());
                    }
                    ID_TRAY_QUIT => {
                        DestroyWindow(hwnd);
                    }
                    _ => {}
                }
                0
            }
            WM_POWERBROADCAST if wp as u32 == PBT_POWERSETTINGCHANGE && lp != 0 => {
                let setting = &*(lp as *const POWERBROADCAST_SETTING);
                if setting.PowerSetting.data1 == GUID_CONSOLE_DISPLAY_STATE.data1 {
                    let off = setting.Data[0] == 0;
                    with_gui(|st| {
                        if st.display_off != off {
                            st.display_off = off;
                            st.sync_timer();
                        }
                    });
                }
                1
            }
            WM_TIMER => {
                with_gui(|st| {
                    st.tick_count = st.tick_count.wrapping_add(1);
                    let should_reload = st.active_timer_ms >= IDLE_RELOAD_MS
                        || (st.active_timer_ms == UNPINNED_MS && st.tick_count % 8 == 0)
                        || (st.active_timer_ms == ANIM_MS && st.tick_count % 25 == 0);
                    if should_reload {
                        st.reload_tasks_if_changed(false);
                    }
                    if st.docked {
                        st.sync_timer();
                        return;
                    }
                    let mut pt = POINT { x: 0, y: 0 };
                    if GetCursorPos(&mut pt) != 0
                        && st.expanded
                        && !st.pinned
                        && pt.x < st.x_expanded - px(st.dpi, 8)
                    {
                        st.collapse(true);
                    }
                    let target = if st.expanded {
                        st.x_expanded
                    } else {
                        st.x_collapsed
                    };
                    if st.x != target {
                        let diff = target - st.x;
                        let mut step = diff / 2;
                        let min_step = px(st.dpi, 12);
                        if step >= 0 && step < min_step {
                            step = min_step;
                        }
                        if step <= 0 && step > -min_step {
                            step = -min_step;
                        }
                        if step.abs() > diff.abs() {
                            step = diff;
                        }
                        st.set_panel_x(st.x + step);
                    }
                    st.sync_timer();
                });
                0
            }
            WM_SETCURSOR => {
                let cursor_id = with_gui(|st| {
                    if st.hover_resize {
                        Some(IDC_SIZEWE)
                    } else if st.hover_add
                        || st.hover_clear
                        || st.hover_dock
                        || st.hover_row.is_some()
                    {
                        Some(IDC_HAND)
                    } else {
                        None
                    }
                })
                .flatten();
                if let Some(cid) = cursor_id {
                    SetCursor(LoadCursorW(null_mut(), cid));
                    return 1;
                }
                DefWindowProcW(hwnd, msg, wp, lp)
            }
            WM_DESTROY => {
                with_gui(|st| {
                    if matches!(st.model.mode, PanelMode::Editing(_)) {
                        st.end_edit(false);
                    }
                    if st.docked {
                        let mut abd: APPBARDATA = std::mem::zeroed();
                        abd.cbSize = std::mem::size_of::<APPBARDATA>() as u32;
                        abd.hWnd = hwnd;
                        SHAppBarMessage(ABM_REMOVE, &mut abd);
                        st.docked = false;
                    }
                    KillTimer(hwnd, TIMER_POLL);
                    UnregisterHotKey(hwnd, HOTKEY_OPEN);
                    UnregisterHotKey(hwnd, HOTKEY_DICT);
                    UnregisterHotKey(hwnd, HOTKEY_DOCK);
                    Shell_NotifyIconW(NIM_DELETE, &st.nid);
                    if !st.h_icon.is_null() {
                        DestroyIcon(st.h_icon);
                    }
                    DeleteObject(st.font_title);
                    DeleteObject(st.font_body);
                    DeleteObject(st.font_done);
                    DeleteObject(st.font_caption);
                    DeleteObject(st.font_button);
                    if let Some(th) = st.theme.take() {
                        th.destroy();
                    }
                });
                PostQuitMessage(0);
                0
            }
            _ => DefWindowProcW(hwnd, msg, wp, lp),
        }
    }

    pub fn run() {
        unsafe {
            let mutex_name = to_wide("rusttodo_singleton_mutex_v1");
            let cls_name = to_wide("RustTodoPanel");
            let _mutex = CreateMutexW(null(), 1, mutex_name.as_ptr());
            if GetLastError() == ERROR_ALREADY_EXISTS {
                let existing = FindWindowW(cls_name.as_ptr(), null());
                if !existing.is_null() {
                    PostMessageW(existing, WM_SHOW, 0, 0);
                }
                return;
            }

            SetProcessDPIAware();
            let hinst = GetModuleHandleW(null());
            let dpi = (GetDpiForSystem() as i32).max(96);
            let mut work = RECT {
                left: 0,
                top: 0,
                right: 1920,
                bottom: 1080,
            };
            SystemParametersInfoW(SPI_GETWORKAREA, 0, (&mut work as *mut RECT).cast(), 0);
            let area_h = work.bottom - work.top;
            let zone_top = work.top + area_h / 2 - area_h / 8;
            let zone_bottom = work.top + area_h / 2 + area_h / 8;
            let panel_w = px(dpi, 360);
            let panel_y = work.top + px(dpi, 10);
            let panel_h = (work.bottom - work.top) - px(dpi, 20);
            let x_expanded = work.right - panel_w;
            let x_collapsed = work.right - px(dpi, 6);

            let face = to_wide("Segoe UI");
            let mk_font = |size: i32, weight: i32, strike: u32| -> HFONT {
                CreateFontW(
                    -px(dpi, size),
                    0,
                    0,
                    0,
                    weight,
                    0,
                    0,
                    strike,
                    DEFAULT_CHARSET as u32,
                    0,
                    0,
                    CLEARTYPE_QUALITY as u32,
                    DEFAULT_PITCH as u32,
                    face.as_ptr(),
                )
            };

            let todo_path = resolve_todo_path();
            let config_path = resolve_config_path();
            let cfg = DockConfig::load(&config_path);
            let h_icon = load_embedded_icon();

            let state = GuiState {
                hwnd: null_mut(),
                hinst,
                h_input: null_mut(),
                h_row_edit: null_mut(),
                old_input_proc: None,
                old_row_edit_proc: None,
                font_title: mk_font(17, FW_SEMIBOLD as i32, 0),
                font_body: mk_font(15, FW_NORMAL as i32, 0),
                font_done: mk_font(15, FW_NORMAL as i32, 1),
                font_caption: mk_font(12, FW_NORMAL as i32, 0),
                font_button: mk_font(14, FW_MEDIUM as i32, 0),
                theme: None,
                light: false,
                dpi,
                area_top: work.top,
                area_bottom: work.bottom,
                area_right: work.right,
                panel_w,
                panel_h,
                panel_y,
                x: x_collapsed,
                x_expanded,
                x_collapsed,
                zone_top,
                zone_bottom,
                expanded: false,
                pinned: false,
                prev_fg: null_mut(),
                docked: cfg.docked,
                dock_width: cfg.dock_width,
                hover_dock: false,
                hover_add: false,
                hover_clear: false,
                hover_resize: false,
                hover_row: None,
                resizing: false,
                drag_scroll: false,
                drag_y: 0,
                drag_scroll0: 0,
                h_icon,
                nid: std::mem::zeroed(),
                todo_path,
                config_path,
                last_mtime: None,
                tick_count: 0,
                display_off: false,
                active_timer_ms: 0,
                model: PanelModel::default(),
            };

            GUI.with(|cell| {
                *cell.borrow_mut() = Some(state);
            });
            with_gui(|st| st.refresh_theme());

            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                style: CS_HREDRAW | CS_VREDRAW,
                lpfnWndProc: Some(wnd_proc),
                cbClsExtra: 0,
                cbWndExtra: 0,
                hInstance: hinst,
                hIcon: h_icon,
                hCursor: LoadCursorW(null_mut(), IDC_ARROW),
                hbrBackground: null_mut(),
                lpszMenuName: null(),
                lpszClassName: cls_name.as_ptr(),
                hIconSm: h_icon,
            };
            if RegisterClassExW(&wc) == 0 {
                return;
            }

            let title = to_wide("RustTodo Panel");
            let hwnd = CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
                cls_name.as_ptr(),
                title.as_ptr(),
                WS_POPUP | WS_CLIPCHILDREN,
                x_collapsed,
                panel_y,
                panel_w,
                panel_h,
                null_mut(),
                null_mut(),
                hinst,
                null(),
            );
            if hwnd.is_null() {
                return;
            }

            dict_init_key(hwnd);
            ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            UpdateWindow(hwnd);
            let p_disp: HPOWERNOTIFY =
                RegisterPowerSettingNotification(hwnd, &GUID_CONSOLE_DISPLAY_STATE, 0);

            let open_combos = [
                (MOD_CONTROL | MOD_ALT | MOD_NOREPEAT, b' ' as u32),
                (MOD_CONTROL | MOD_ALT | MOD_NOREPEAT, b'Z' as u32),
                (MOD_CONTROL | MOD_ALT | MOD_NOREPEAT, b'Q' as u32),
                (MOD_CONTROL | MOD_ALT | MOD_NOREPEAT, b'J' as u32),
                (MOD_CONTROL | MOD_SHIFT | MOD_NOREPEAT, b' ' as u32),
            ];
            for (mods, vk) in open_combos {
                if RegisterHotKey(hwnd, HOTKEY_OPEN, mods, vk) != 0 {
                    break;
                }
            }
            let dict_combos = [
                (MOD_CONTROL | MOD_ALT | MOD_NOREPEAT, b'D' as u32),
                (MOD_CONTROL | MOD_ALT | MOD_NOREPEAT, b'M' as u32),
                (MOD_CONTROL | MOD_ALT | MOD_NOREPEAT, b'V' as u32),
                (MOD_CONTROL | MOD_SHIFT | MOD_NOREPEAT, b'D' as u32),
            ];
            for (mods, vk) in dict_combos {
                if RegisterHotKey(hwnd, HOTKEY_DICT, mods, vk) != 0 {
                    break;
                }
            }
            let dock_combos = [
                (
                    MOD_CONTROL | MOD_ALT | MOD_SHIFT | MOD_NOREPEAT,
                    b' ' as u32,
                ),
                (
                    MOD_CONTROL | MOD_ALT | MOD_SHIFT | MOD_NOREPEAT,
                    b'K' as u32,
                ),
                (
                    MOD_CONTROL | MOD_ALT | MOD_SHIFT | MOD_NOREPEAT,
                    b'Z' as u32,
                ),
                (
                    MOD_CONTROL | MOD_ALT | MOD_SHIFT | MOD_NOREPEAT,
                    b'J' as u32,
                ),
            ];
            for (mods, vk) in dock_combos {
                if RegisterHotKey(hwnd, HOTKEY_DOCK, mods, vk) != 0 {
                    break;
                }
            }

            with_gui(|st| {
                st.nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
                st.nid.hWnd = hwnd;
                st.nid.uID = 1;
                st.nid.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
                st.nid.uCallbackMessage = WM_TRAY;
                st.nid.hIcon = st.h_icon;
                let tip = to_wide("RustTodo Panel - click to open");
                let copy_len = tip.len().min(st.nid.szTip.len() - 1);
                st.nid.szTip[..copy_len].copy_from_slice(&tip[..copy_len]);
                Shell_NotifyIconW(NIM_ADD, &st.nid);
                if st.docked {
                    st.enter_dock_mode();
                }
                st.reload_tasks_if_changed(true);
                st.sync_timer();
            });

            let mut msg: MSG = std::mem::zeroed();
            while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            if p_disp != 0 {
                UnregisterPowerSettingNotification(p_disp);
            }
        }
    }
}
