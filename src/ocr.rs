use anyhow::Result;

#[cfg(not(windows))]
pub fn recognize(_rect: [i32; 4]) -> Result<Vec<String>> {
    anyhow::bail!(
        "OCR natif disponible sous Windows 10/11 uniquement. Utilise la recherche manuelle ici."
    )
}

#[cfg(windows)]
pub fn recognize(rect: [i32; 4]) -> Result<Vec<String>> {
    use anyhow::{ensure, Context};
    use windows::{
        Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap},
        Media::Ocr::OcrEngine,
        Storage::Streams::DataWriter,
        Win32::{
            Foundation::{HANDLE, HWND},
            Graphics::Gdi::*,
            System::WinRT::{RoInitialize, RoUninitialize, RO_INIT_MULTITHREADED},
        },
    };
    let width = rect[2] as i64 - rect[0] as i64;
    let height = rect[3] as i64 - rect[1] as i64;
    ensure!(
        (1..=2000).contains(&width) && (1..=600).contains(&height),
        "Zone OCR invalide (2000 × 600 maximum)"
    );
    // Ce thread est dédié à l’appel OCR ; tous les handles sont libérés avant son retour.
    unsafe {
        RoInitialize(RO_INIT_MULTITHREADED)?;
        struct Runtime;
        impl Drop for Runtime {
            fn drop(&mut self) {
                unsafe { RoUninitialize() }
            }
        }
        let _runtime = Runtime;
        let screen = GetDC(HWND::default());
        ensure!(!screen.is_invalid(), "Capture écran indisponible");
        struct Screen(HDC);
        impl Drop for Screen {
            fn drop(&mut self) {
                unsafe {
                    ReleaseDC(HWND::default(), self.0);
                }
            }
        }
        let _screen = Screen(screen);
        let memory = CreateCompatibleDC(screen);
        ensure!(!memory.is_invalid(), "Capture écran indisponible");
        struct Memory(HDC);
        impl Drop for Memory {
            fn drop(&mut self) {
                unsafe {
                    let _ = DeleteDC(self.0);
                }
            }
        }
        let _memory = Memory(memory);
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width as i32,
                biHeight: -(height as i32),
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits = std::ptr::null_mut();
        let bitmap = CreateDIBSection(
            screen,
            &info,
            DIB_RGB_COLORS,
            &mut bits,
            HANDLE::default(),
            0,
        )?;
        struct Bitmap(HBITMAP);
        impl Drop for Bitmap {
            fn drop(&mut self) {
                unsafe {
                    let _ = DeleteObject(self.0);
                }
            }
        }
        let _bitmap = Bitmap(bitmap);
        ensure!(!bits.is_null(), "Capture vide");
        let old = SelectObject(memory, bitmap);
        ensure!(!old.is_invalid(), "Capture écran indisponible");
        struct Selection(HDC, HGDIOBJ);
        impl Drop for Selection {
            fn drop(&mut self) {
                unsafe {
                    SelectObject(self.0, self.1);
                }
            }
        }
        let _selection = Selection(memory, old);
        BitBlt(
            memory,
            0,
            0,
            width as i32,
            height as i32,
            screen,
            rect[0],
            rect[1],
            SRCCOPY | CAPTUREBLT,
        )?;
        GdiFlush().ok().context("Capture écran incomplète")?;
        let mut pixels =
            std::slice::from_raw_parts(bits as *const u8, (width * height * 4) as usize).to_vec();
        for pixel in pixels.as_chunks_mut::<4>().0 {
            pixel[3] = 255;
        }
        let writer = DataWriter::new()?;
        writer.WriteBytes(&pixels)?;
        let buffer = writer.DetachBuffer()?;
        let software = SoftwareBitmap::CreateCopyFromBuffer(
            &buffer,
            BitmapPixelFormat::Bgra8,
            width as i32,
            height as i32,
        )?;
        let engine=OcrEngine::TryCreateFromUserProfileLanguages().context("Aucune langue OCR Windows disponible ; installe une langue de reconnaissance dans Windows")?;
        let result = engine.RecognizeAsync(&software)?.get()?;
        let lines = result.Lines()?;
        let mut output = vec![];
        for i in 0..lines.Size()? {
            let text = lines.GetAt(i)?.Text()?.to_string();
            if !text.trim().is_empty() {
                output.push(text);
            }
        }
        Ok(output)
    }
}

pub struct HotkeyEvent {
    pub action: u32,
    pub was_minimized: bool,
}

pub struct Hotkeys {
    #[cfg(windows)]
    receiver: std::sync::mpsc::Receiver<HotkeyEvent>,
    #[cfg(windows)]
    thread_id: u32,
}
impl Hotkeys {
    pub fn new(
        wake_window: impl Fn() + Send + 'static,
        is_minimized: impl Fn() -> bool + Send + 'static,
    ) -> Self {
        #[cfg(windows)]
        {
            use windows::Win32::{
                System::Threading::GetCurrentThreadId,
                UI::{
                    Input::KeyboardAndMouse::{RegisterHotKey, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT},
                    WindowsAndMessaging::*,
                },
            };
            let (tx, receiver) = std::sync::mpsc::channel();
            let (id_tx, id_rx) = std::sync::mpsc::channel();
            std::thread::spawn(move || unsafe {
                // Créer la file de messages avant de publier l’identifiant du thread.
                let mut msg = MSG::default();
                let _ = PeekMessageW(&mut msg, None, 0, 0, PM_NOREMOVE);
                let _ = id_tx.send(GetCurrentThreadId());
                for (id, key) in [(1, b'F'), (2, b'O')] {
                    if RegisterHotKey(None, id, MOD_ALT | MOD_CONTROL | MOD_NOREPEAT, key as u32)
                        .is_err()
                    {
                        let _ = tx.send(HotkeyEvent {
                            action: 99,
                            was_minimized: false,
                        });
                    }
                }
                while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
                    if msg.message == WM_HOTKEY {
                        let event = HotkeyEvent {
                            action: msg.wParam.0 as u32,
                            was_minimized: is_minimized(),
                        };
                        if tx.send(event).is_ok() {
                            wake_window();
                        }
                    }
                }
                for id in [1, 2] {
                    let _ = windows::Win32::UI::Input::KeyboardAndMouse::UnregisterHotKey(None, id);
                }
            });
            Self {
                receiver,
                thread_id: id_rx.recv().unwrap_or(0),
            }
        }
        #[cfg(not(windows))]
        {
            let _ = (wake_window, is_minimized);
            Self {}
        }
    }
    #[cfg(test)]
    pub(crate) fn disabled() -> Self {
        Self {
            #[cfg(windows)]
            receiver: std::sync::mpsc::channel().1,
            #[cfg(windows)]
            thread_id: 0,
        }
    }

    #[cfg(all(test, windows))]
    pub(crate) fn test_channel() -> (Self, std::sync::mpsc::Sender<HotkeyEvent>) {
        let (sender, receiver) = std::sync::mpsc::channel();
        (
            Self {
                receiver,
                thread_id: 0,
            },
            sender,
        )
    }

    pub fn poll(&self) -> Vec<HotkeyEvent> {
        #[cfg(windows)]
        {
            self.receiver.try_iter().collect()
        }
        #[cfg(not(windows))]
        {
            vec![]
        }
    }
    pub fn available(&self) -> bool {
        cfg!(windows)
    }
}
#[cfg(windows)]
impl Drop for Hotkeys {
    fn drop(&mut self) {
        if self.thread_id == 0 {
            return;
        }
        unsafe {
            let _ = windows::Win32::UI::WindowsAndMessaging::PostThreadMessageW(
                self.thread_id,
                windows::Win32::UI::WindowsAndMessaging::WM_QUIT,
                windows::Win32::Foundation::WPARAM(0),
                windows::Win32::Foundation::LPARAM(0),
            );
        }
    }
}
