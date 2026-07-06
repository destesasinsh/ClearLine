#[cfg(windows)]
mod platform {
    use std::mem::size_of;
    use std::ptr::null_mut;
    use std::sync::mpsc;
    use std::thread::{self, JoinHandle};

    use eframe::egui;
    use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::Shell::{
        Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW, LoadIconW,
        PostMessageW, RegisterClassW, TranslateMessage, CS_HREDRAW, CS_VREDRAW, CW_USEDEFAULT,
        GWLP_USERDATA, IDI_APPLICATION, MSG, WM_APP, WM_CLOSE, WM_CREATE, WM_DESTROY,
        WM_LBUTTONDBLCLK, WM_NCCREATE, WM_RBUTTONUP, WNDCLASSW, WS_OVERLAPPED,
    };

    const TRAY_ID: u32 = 1;
    const WM_CLEARLINE_TRAY: u32 = WM_APP + 77;

    pub struct TrayController {
        hwnd: isize,
        thread: Option<JoinHandle<()>>,
    }

    impl TrayController {
        pub fn install(ctx: egui::Context) -> Option<Self> {
            let (sender, receiver) = mpsc::sync_channel(1);
            let thread = thread::spawn(move || {
                let hwnd = unsafe { create_tray_window(ctx) };
                let _ = sender.send(hwnd as isize);
                if hwnd.is_null() {
                    return;
                }

                unsafe {
                    let mut message = MSG::default();
                    while GetMessageW(&mut message, null_mut(), 0, 0) > 0 {
                        TranslateMessage(&message);
                        DispatchMessageW(&message);
                    }
                }
            });

            let hwnd = receiver.recv().ok()?;
            if hwnd == 0 {
                let _ = thread.join();
                return None;
            }

            Some(Self {
                hwnd,
                thread: Some(thread),
            })
        }
    }

    impl Drop for TrayController {
        fn drop(&mut self) {
            unsafe {
                PostMessageW(self.hwnd as HWND, WM_CLOSE, 0, 0);
            }
            if let Some(thread) = self.thread.take() {
                let _ = thread.join();
            }
        }
    }

    unsafe fn create_tray_window(ctx: egui::Context) -> HWND {
        let class_name = to_wide("ClearLineTrayWindow");
        let instance = GetModuleHandleW(std::ptr::null());
        let class = WNDCLASSW {
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(window_proc),
            hInstance: instance,
            lpszClassName: class_name.as_ptr(),
            ..Default::default()
        };
        RegisterClassW(&class);

        let boxed = Box::new(TrayState { ctx });
        let hwnd = CreateWindowExW(
            0,
            class_name.as_ptr(),
            to_wide("ClearLine").as_ptr(),
            WS_OVERLAPPED,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            null_mut(),
            null_mut(),
            instance,
            Box::into_raw(boxed).cast(),
        );

        if hwnd.is_null() {
            return hwnd;
        }

        if !add_tray_icon(hwnd) {
            DestroyWindow(hwnd);
            return null_mut();
        }

        hwnd
    }

    struct TrayState {
        ctx: egui::Context,
    }

    unsafe extern "system" fn window_proc(
        hwnd: HWND,
        message: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        match message {
            WM_NCCREATE => {
                let createstruct =
                    lparam as *const windows_sys::Win32::UI::WindowsAndMessaging::CREATESTRUCTW;
                let state = (*createstruct).lpCreateParams as *mut TrayState;
                windows_sys::Win32::UI::WindowsAndMessaging::SetWindowLongPtrW(
                    hwnd,
                    GWLP_USERDATA,
                    state as isize,
                );
                DefWindowProcW(hwnd, message, wparam, lparam)
            }
            WM_CLEARLINE_TRAY => {
                if lparam as u32 == WM_LBUTTONDBLCLK || lparam as u32 == WM_RBUTTONUP {
                    if let Some(state) = tray_state(hwnd) {
                        state
                            .ctx
                            .send_viewport_cmd(egui::ViewportCommand::Visible(true));
                        state
                            .ctx
                            .send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                        state.ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                        state.ctx.request_repaint();
                    }
                }
                0
            }
            WM_CLOSE => {
                remove_tray_icon(hwnd);
                DestroyWindow(hwnd);
                0
            }
            WM_DESTROY => {
                let state = windows_sys::Win32::UI::WindowsAndMessaging::GetWindowLongPtrW(
                    hwnd,
                    GWLP_USERDATA,
                ) as *mut TrayState;
                if !state.is_null() {
                    drop(Box::from_raw(state));
                    windows_sys::Win32::UI::WindowsAndMessaging::SetWindowLongPtrW(
                        hwnd,
                        GWLP_USERDATA,
                        0,
                    );
                }
                windows_sys::Win32::UI::WindowsAndMessaging::PostQuitMessage(0);
                0
            }
            WM_CREATE => 0,
            _ => DefWindowProcW(hwnd, message, wparam, lparam),
        }
    }

    unsafe fn tray_state(hwnd: HWND) -> Option<&'static TrayState> {
        let state =
            windows_sys::Win32::UI::WindowsAndMessaging::GetWindowLongPtrW(hwnd, GWLP_USERDATA)
                as *const TrayState;
        state.as_ref()
    }

    unsafe fn add_tray_icon(hwnd: HWND) -> bool {
        let mut data = tray_icon_data(hwnd);
        data.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
        data.uCallbackMessage = WM_CLEARLINE_TRAY;
        data.hIcon = LoadIconW(null_mut(), IDI_APPLICATION);
        write_wide_fixed(&mut data.szTip, "ClearLine");
        Shell_NotifyIconW(NIM_ADD, &data) != 0
    }

    unsafe fn remove_tray_icon(hwnd: HWND) {
        let data = tray_icon_data(hwnd);
        Shell_NotifyIconW(NIM_DELETE, &data);
    }

    fn tray_icon_data(hwnd: HWND) -> NOTIFYICONDATAW {
        NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: hwnd,
            uID: TRAY_ID,
            ..Default::default()
        }
    }

    fn to_wide(value: &str) -> Vec<u16> {
        value.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn write_wide_fixed(buffer: &mut [u16], value: &str) {
        buffer.fill(0);
        let max_len = buffer.len().saturating_sub(1);
        for (slot, ch) in buffer.iter_mut().take(max_len).zip(value.encode_utf16()) {
            *slot = ch;
        }
    }
}

#[cfg(windows)]
pub use platform::TrayController;

#[cfg(not(windows))]
pub struct TrayController;

#[cfg(not(windows))]
impl TrayController {
    pub fn install(_ctx: eframe::egui::Context) -> Option<Self> {
        None
    }
}
