use std::cell::Cell;

use raw_window_handle::RawWindowHandle;
use rune::WindowHandle;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetSystemMetrics, ICON_BIG, ICON_SMALL, IMAGE_ICON, LR_SHARED, LoadImageW, SM_CXICON,
    SM_CYICON, SendMessageW, WM_SETICON,
};

#[derive(Default)]
pub(crate) struct WindowIcons {
    window: Option<WindowHandle>,
    dark: Cell<bool>,
    applied_dark: Cell<Option<bool>>,
}

impl WindowIcons {
    pub(crate) fn attach(&mut self, window: WindowHandle) {
        self.window = Some(window);
        self.applied_dark.set(None);
    }

    pub(crate) fn set_dark(&self, dark: bool) {
        self.dark.set(dark);
    }

    pub(crate) fn sync(&self) {
        let dark = self.dark.get();
        if self.applied_dark.get() != Some(dark)
            && let Some(window) = &self.window
            && set_resource_icon(window, ICON_SMALL, if dark { 3 } else { 2 }, 0, 0)
        {
            self.applied_dark.set(Some(dark));
        }
    }
}

pub(crate) fn set_taskbar_icon(window: &WindowHandle) {
    let (width, height) = unsafe { (GetSystemMetrics(SM_CXICON), GetSystemMetrics(SM_CYICON)) };
    set_resource_icon(window, ICON_BIG, 1, width, height);
}

fn set_resource_icon(window: &WindowHandle, target: u32, id: u16, width: i32, height: i32) -> bool {
    window
        .with_raw_handle(|window| {
            let RawWindowHandle::Win32(handle) = window.as_raw() else {
                return false;
            };
            unsafe {
                let icon = LoadImageW(
                    GetModuleHandleW(std::ptr::null()),
                    id as _,
                    IMAGE_ICON,
                    width,
                    height,
                    LR_SHARED,
                );
                if icon != 0 {
                    SendMessageW(handle.hwnd.get(), WM_SETICON, target as usize, icon);
                }
                icon != 0
            }
        })
        .unwrap_or(false)
}
