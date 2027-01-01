//! Recover the compositor after native transitions, even when no egui frame ran while minimized.
#[derive(Clone, Copy, Debug)]
enum Event {
    Minimized,
    Resized([u32; 2]),
    Activated(bool),
    DisplayChanged,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FrameAction {
    Suspended,
    Refresh,
    Stable,
}

#[derive(Default)]
struct SurfaceState {
    minimized: bool,
    active: bool,
    size: Option<[u32; 2]>,
    refresh: bool,
}

impl SurfaceState {
    fn observe(&mut self, event: Event) {
        match event {
            Event::Minimized | Event::Resized([0, _] | [_, 0]) => {
                self.minimized = true;
                self.refresh = true;
            }
            Event::Resized(size) => {
                self.refresh |= self.minimized || self.size != Some(size);
                self.minimized = false;
                self.size = Some(size);
            }
            Event::Activated(active) => {
                self.refresh |= active && !self.active;
                self.active = active;
            }
            Event::DisplayChanged => self.refresh = true,
        }
    }

    fn begin_frame(&mut self) -> FrameAction {
        if self.minimized {
            FrameAction::Suspended
        } else if std::mem::take(&mut self.refresh) {
            FrameAction::Refresh
        } else {
            FrameAction::Stable
        }
    }
}

#[cfg(windows)]
mod native {
    use super::{Event, FrameAction, SurfaceState};
    use eframe::egui;
    use std::cell::RefCell;
    use windows::Win32::{
        Foundation::{HWND, LPARAM, LRESULT, WPARAM},
        UI::{
            Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
            WindowsAndMessaging::{
                GetClientRect, IsIconic, SIZE_MINIMIZED, WA_INACTIVE, WM_ACTIVATE,
                WM_DISPLAYCHANGE, WM_DPICHANGED, WM_NCDESTROY, WM_SIZE,
            },
        },
    };

    struct CallbackState {
        surface: RefCell<SurfaceState>,
        ctx: egui::Context,
    }

    // The box keeps the callback address stable. Both window messages and egui run on the UI thread.
    pub(crate) struct WindowHook {
        hwnd: HWND,
        callback: Box<CallbackState>,
    }

    impl WindowHook {
        pub(crate) fn install(hwnd: HWND, ctx: &egui::Context) -> anyhow::Result<Self> {
            let callback = Box::new(CallbackState {
                surface: RefCell::new(SurfaceState::default()),
                ctx: ctx.clone(),
            });
            unsafe {
                SetWindowSubclass(
                    hwnd,
                    Some(window_proc),
                    1,
                    (&*callback as *const CallbackState) as usize,
                )
                .ok()?;
            }
            Ok(Self { hwnd, callback })
        }

        pub(crate) fn begin_frame(&self) -> FrameAction {
            let mut surface = self.callback.surface.borrow_mut();
            // A restore can race a queued zero-size message. Reconcile with the real window
            // before deciding to suspend painting, instead of trusting the last message alone.
            let mut rect = windows::Win32::Foundation::RECT::default();
            unsafe {
                if IsIconic(self.hwnd).as_bool() {
                    surface.observe(Event::Minimized);
                } else if GetClientRect(self.hwnd, &mut rect).is_ok()
                    && rect.right > rect.left
                    && rect.bottom > rect.top
                {
                    surface.observe(Event::Resized([
                        (rect.right - rect.left) as u32,
                        (rect.bottom - rect.top) as u32,
                    ]));
                }
            }
            surface.begin_frame()
        }
    }

    impl Drop for WindowHook {
        fn drop(&mut self) {
            // Remove the callback before freeing its state, including on an early startup error.
            unsafe {
                let _ = RemoveWindowSubclass(self.hwnd, Some(window_proc), 1);
            }
        }
    }

    unsafe extern "system" fn window_proc(
        hwnd: HWND,
        message: u32,
        wparam: WPARAM,
        lparam: LPARAM,
        _id: usize,
        data: usize,
    ) -> LRESULT {
        let event = match message {
            WM_SIZE if wparam.0 == SIZE_MINIMIZED as usize => Some(Event::Minimized),
            WM_SIZE => Some(Event::Resized([
                (lparam.0 as u32) & 0xffff,
                ((lparam.0 as u32) >> 16) & 0xffff,
            ])),
            WM_ACTIVATE => Some(Event::Activated(wparam.0 & 0xffff != WA_INACTIVE as usize)),
            WM_DISPLAYCHANGE | WM_DPICHANGED => Some(Event::DisplayChanged),
            _ => None,
        };
        if let Some(event) = event {
            // Valid until WindowHook::drop; never hold a borrow across native calls or repaint.
            let callback = &*(data as *const CallbackState);
            callback.surface.borrow_mut().observe(event);
            callback.ctx.request_repaint();
        }
        if message == WM_NCDESTROY {
            let _ = RemoveWindowSubclass(hwnd, Some(window_proc), 1);
        }
        // Keep winit's handling of sizing, DPI, focus and destruction intact.
        DefSubclassProc(hwnd, message, wparam, lparam)
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use windows::{
            core::w,
            Win32::{
                Foundation::RECT,
                UI::{
                    HiDpi::{
                        SetThreadDpiAwarenessContext, DPI_AWARENESS_CONTEXT,
                        DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
                    },
                    WindowsAndMessaging::{
                        CreateWindowExW, DestroyWindow, SendMessageW, SIZE_RESTORED,
                        WINDOW_EX_STYLE, WINDOW_STYLE,
                    },
                },
            },
        };

        struct ThreadDpiContext(DPI_AWARENESS_CONTEXT);
        impl Drop for ThreadDpiContext {
            fn drop(&mut self) {
                // Restore this test thread's prior context even when an assertion fails.
                let _ = unsafe { SetThreadDpiAwarenessContext(self.0) };
            }
        }

        #[test]
        fn native_window_messages_drive_recovery_and_hook_survives_window_destruction() {
            // WM_DPICHANGED is meaningful only for a per-monitor-aware window. Isolate the
            // test from the process DPI defaults used concurrently by the native render test.
            let previous = unsafe {
                SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2)
            };
            assert!(!previous.0.is_null(), "set per-monitor test DPI context");
            let _dpi = ThreadDpiContext(previous);
            // An invisible native test window exercises the real subclass, without user input.
            let hwnd = unsafe {
                CreateWindowExW(
                    WINDOW_EX_STYLE::default(),
                    w!("STATIC"),
                    w!("Nexus surface test"),
                    WINDOW_STYLE::default(),
                    0,
                    0,
                    1080,
                    760,
                    None,
                    None,
                    None,
                    None,
                )
                .unwrap()
            };
            let hook = WindowHook::install(hwnd, &egui::Context::default()).unwrap();
            unsafe {
                SendMessageW(hwnd, WM_SIZE, WPARAM(SIZE_MINIMIZED as usize), LPARAM(0));
            }
            assert_eq!(
                hook.callback.surface.borrow_mut().begin_frame(),
                FrameAction::Suspended
            );
            // A stale minimize message must not keep an actually restored window black.
            assert_eq!(hook.begin_frame(), FrameAction::Refresh);
            let size = LPARAM((1080 | (760 << 16)) as isize);
            unsafe {
                SendMessageW(hwnd, WM_SIZE, WPARAM(SIZE_RESTORED as usize), size);
            }
            assert_eq!(hook.begin_frame(), FrameAction::Refresh);
            for _ in 0..10 {
                unsafe {
                    SendMessageW(hwnd, WM_SIZE, WPARAM(SIZE_MINIMIZED as usize), LPARAM(0));
                }
                assert_eq!(
                    hook.callback.surface.borrow_mut().begin_frame(),
                    FrameAction::Suspended
                );
                unsafe {
                    SendMessageW(hwnd, WM_SIZE, WPARAM(SIZE_RESTORED as usize), size);
                }
                assert_eq!(hook.begin_frame(), FrameAction::Refresh);
                assert_eq!(hook.begin_frame(), FrameAction::Stable);
                unsafe {
                    SendMessageW(hwnd, WM_ACTIVATE, WPARAM(0), LPARAM(0));
                }
                unsafe {
                    SendMessageW(hwnd, WM_ACTIVATE, WPARAM(1), LPARAM(0));
                }
                assert_eq!(hook.begin_frame(), FrameAction::Refresh);
                // Windows expects both axes to contain a nonzero DPI and lParam to
                // point to a live suggested window rectangle. A null/zero fixture
                // is not a valid WM_DPICHANGED notification.
                let suggested = RECT {
                    left: 0,
                    top: 0,
                    right: 1080,
                    bottom: 760,
                };
                unsafe {
                    SendMessageW(
                        hwnd,
                        WM_DPICHANGED,
                        WPARAM(144 | (144 << 16)),
                        LPARAM((&suggested as *const RECT) as isize),
                    );
                }
                assert_eq!(hook.begin_frame(), FrameAction::Refresh, "DPI change");
            }
            unsafe {
                DestroyWindow(hwnd).unwrap();
            }
            drop(hook);
        }
    }
}

#[cfg(windows)]
pub(crate) use native::WindowHook;

#[cfg(test)]
mod tests {
    use super::*;

    fn ready() -> SurfaceState {
        let mut state = SurfaceState::default();
        state.observe(Event::Resized([1080, 760]));
        state.observe(Event::Activated(true));
        assert_eq!(state.begin_frame(), FrameAction::Refresh);
        assert_eq!(state.begin_frame(), FrameAction::Stable);
        state
    }

    #[test]
    fn taskbar_restore_refreshes_even_without_a_minimized_frame() {
        let mut state = ready();
        state.observe(Event::Minimized);
        state.observe(Event::Activated(false));
        state.observe(Event::Resized([1080, 760]));
        state.observe(Event::Activated(true));
        assert_eq!(state.begin_frame(), FrameAction::Refresh);
        assert_eq!(state.begin_frame(), FrameAction::Stable);
    }

    #[test]
    fn minimized_and_zero_sized_windows_never_resume_layering() {
        let mut state = ready();
        for event in [
            Event::Minimized,
            Event::Resized([0, 760]),
            Event::Resized([1080, 0]),
        ] {
            state.observe(event);
            assert_eq!(state.begin_frame(), FrameAction::Suspended);
            assert_eq!(state.size, Some([1080, 760]));
        }
        state.observe(Event::Resized([1080, 760]));
        assert_eq!(state.begin_frame(), FrameAction::Refresh);
    }

    #[test]
    fn return_from_desktop_or_alt_tab_refreshes_the_same_size() {
        let mut state = ready();
        state.observe(Event::Activated(false));
        assert_eq!(state.begin_frame(), FrameAction::Stable);
        state.observe(Event::Activated(true));
        assert_eq!(state.begin_frame(), FrameAction::Refresh);
        state.observe(Event::Activated(true));
        assert_eq!(state.begin_frame(), FrameAction::Stable);
    }

    #[test]
    fn rapid_resize_uses_the_last_size_and_ignores_duplicate_messages() {
        let mut state = ready();
        for size in [[650, 520], [720, 640], [510, 54], [1080, 760]] {
            state.observe(Event::Resized(size));
        }
        assert_eq!(state.size, Some([1080, 760]));
        assert_eq!(state.begin_frame(), FrameAction::Refresh);
        state.observe(Event::Resized([1080, 760]));
        assert_eq!(state.begin_frame(), FrameAction::Stable);
    }

    #[test]
    fn monitor_or_dpi_change_refreshes_even_at_the_same_size() {
        let mut state = ready();
        state.observe(Event::DisplayChanged);
        assert_eq!(state.begin_frame(), FrameAction::Refresh);
        assert_eq!(state.begin_frame(), FrameAction::Stable);
    }

    #[test]
    fn repeated_minimize_resize_and_restore_cycles_do_not_leave_a_stale_surface() {
        let mut state = ready();
        for index in 0..100 {
            state.observe(Event::Minimized);
            assert_eq!(state.begin_frame(), FrameAction::Suspended);
            state.observe(Event::DisplayChanged);
            state.observe(Event::Activated(false));
            assert_eq!(state.begin_frame(), FrameAction::Suspended);
            state.observe(Event::Resized([720 + index, 640 + index]));
            state.observe(Event::Activated(true));
            assert_eq!(state.begin_frame(), FrameAction::Refresh);
            assert_eq!(state.begin_frame(), FrameAction::Stable);
        }
    }
}
