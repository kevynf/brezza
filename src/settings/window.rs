use rune::{App, WindowPlacement};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Deserialize, Serialize)]
pub(crate) struct SavedWindow {
    pub position: Option<(i32, i32)>,
    pub content_size: (u32, u32),
    pub scale: f64,
    pub maximized: bool,
    pub full_screen: bool,
}

impl SavedWindow {
    pub(crate) fn observe(previous: Option<Self>, live: WindowPlacement) -> Option<Self> {
        if live.minimized {
            return previous;
        }
        let current = Self {
            position: Some(live.position),
            content_size: live.content_size,
            scale: live.scale,
            maximized: live.maximized,
            full_screen: live.full_screen,
        };
        let frame = if live.maximized || live.full_screen {
            live.restore
                .map(|(position, content_size)| Self {
                    position: Some(position),
                    content_size,
                    ..current
                })
                .filter(|frame| frame.valid())
                .or(previous)
                .unwrap_or(current)
        } else {
            current
        };
        let saved = Self {
            maximized: live.maximized,
            full_screen: live.full_screen,
            ..frame
        };
        saved.valid().then_some(saved).or(previous)
    }

    pub(crate) fn restore<S: 'static>(self, app: App<S>) -> App<S> {
        if !self.valid() {
            return app;
        }
        #[cfg(windows)]
        let (position, content_size) = fit_to_displays(self.position, self.content_size);
        #[cfg(not(windows))]
        let (position, content_size) = (self.position, self.content_size);
        let app = app.window_placement(WindowPlacement {
            position: position.unwrap_or_default(),
            content_size,
            scale: self.scale,
            maximized: self.maximized,
            full_screen: self.full_screen,
            ..WindowPlacement::default()
        });
        if position.is_none() {
            app.centered()
        } else {
            app
        }
    }

    fn valid(self) -> bool {
        let (width, height) = self.content_size;
        width > 0
            && height > 0
            && i32::try_from(width).is_ok()
            && i32::try_from(height).is_ok()
            && self.scale.is_finite()
            && self.scale > 0.0
    }
}

#[cfg(windows)]
fn fit_to_displays(
    position: Option<(i32, i32)>,
    content_size: (u32, u32),
) -> (Option<(i32, i32)>, (u32, u32)) {
    use std::mem::size_of;
    use windows_sys::Win32::Foundation::{POINT, RECT};
    use windows_sys::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MONITOR_DEFAULTTONULL, MONITOR_DEFAULTTOPRIMARY, MONITORINFO,
        MonitorFromPoint, MonitorFromRect,
    };
    use windows_sys::Win32::UI::HiDpi::{
        DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetThreadDpiAwarenessContext,
    };

    let monitor = unsafe {
        let previous = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let monitor = position.map_or(0, |(x, y)| {
            let rect = RECT {
                left: x,
                top: y,
                right: x.saturating_add(content_size.0 as i32),
                bottom: y.saturating_add(content_size.1 as i32),
            };
            MonitorFromRect(&rect, MONITOR_DEFAULTTONULL)
        });
        let target = if monitor == 0 {
            MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY)
        } else {
            monitor
        };
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..std::mem::zeroed()
        };
        let known = target != 0 && GetMonitorInfoW(target, &mut info) != 0;
        if previous != 0 {
            SetThreadDpiAwarenessContext(previous);
        }
        known.then_some((monitor != 0, info.rcWork))
    };
    let Some((attached, bounds)) = monitor else {
        return (position, content_size);
    };
    let work_width = (bounds.right - bounds.left).max(1) as u32;
    let work_height = (bounds.bottom - bounds.top).max(1) as u32;
    (
        position.filter(|_| attached),
        (
            content_size.0.min(work_width),
            content_size.1.min(work_height),
        ),
    )
}
