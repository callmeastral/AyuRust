use super::*;
use windows::{
    Graphics::Capture::{GraphicsCaptureItem, GraphicsCapturePicker, GraphicsCaptureSession},
    Win32::{
        Foundation::HWND,
        System::WinRT::{RO_INIT_SINGLETHREADED, RoInitialize, RoUninitialize},
        UI::Shell::IInitializeWithWindow,
    },
    core::Interface,
};
use windows_future::{AsyncStatus, IAsyncOperation};

struct Apartment;
impl Drop for Apartment {
    fn drop(&mut self) {
        // SAFETY: the picker and this guard live on the owning UI thread.
        unsafe { RoUninitialize() }
    }
}
pub(crate) struct Picker {
    pending: IAsyncOperation<GraphicsCaptureItem>,
    _dialog: GraphicsCapturePicker,
    _ui: Apartment,
}
pub(crate) struct Target(pub(super) GraphicsCaptureItem);
impl Target {
    pub fn label(&self) -> String {
        let value = self
            .0
            .DisplayName()
            .map(|s| s.to_string())
            .unwrap_or_default();
        let clean: String = value
            .chars()
            .filter(|ch| {
                !ch.is_control() && !matches!(*ch,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')
            })
            .take(160)
            .collect();
        if clean.trim().is_empty() {
            "Выбранный источник Windows".into()
        } else {
            clean
        }
    }
}
impl Picker {
    pub fn start(parent: isize) -> Result<Self> {
        ensure!(parent != 0, "Не удалось определить окно приложения");
        // SAFETY: called by the UI event handler on its STA thread.
        unsafe {
            RoInitialize(RO_INIT_SINGLETHREADED)?;
        }
        let ui = Apartment;
        ensure!(
            GraphicsCaptureSession::IsSupported()?,
            "Захват экрана недоступен"
        );
        let dialog = GraphicsCapturePicker::new()?;
        let window: IInitializeWithWindow = dialog.cast()?;
        // SAFETY: this HWND comes directly from our live eframe root viewport.
        unsafe {
            window.Initialize(HWND(parent as *mut _))?;
        }
        let pending = dialog.PickSingleItemAsync()?;
        Ok(Self {
            pending,
            _dialog: dialog,
            _ui: ui,
        })
    }
    pub fn poll(&self) -> Result<Option<Target>> {
        match self.pending.Status()? {
            AsyncStatus::Started => Ok(None),
            AsyncStatus::Completed => Ok(Some(Target(self.pending.GetResults()?))),
            _ => anyhow::bail!("Выбор экрана отменён"),
        }
    }
}
impl Drop for Picker {
    fn drop(&mut self) {
        if self.pending.Status() == Ok(AsyncStatus::Started) {
            let _ = self.pending.Cancel();
        }
        let _ = self.pending.Close();
    }
}
