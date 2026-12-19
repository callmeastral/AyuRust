//! Windows Graphics Capture. The item can only come from the system picker.
//! All Direct3D context calls and mapping take place on this worker.
use super::{Sample, Scaler, Target, dimensions};
use anyhow::{Context, Result, ensure};
use eframe::egui::ColorImage;
use std::sync::{
    Arc,
    atomic::{
        AtomicBool,
        Ordering::{AcqRel, Acquire, Release},
    },
};
use windows::{
    Foundation::TypedEventHandler,
    Graphics::{
        Capture::{
            Direct3D11CaptureFrame, Direct3D11CaptureFramePool as Pool,
            GraphicsCaptureSession as Session,
        },
        DirectX::{Direct3D11::IDirect3DDevice, DirectXPixelFormat},
        SizeInt32,
    },
    Win32::{
        Foundation::HMODULE,
        Graphics::{
            Direct3D::D3D_DRIVER_TYPE_HARDWARE,
            Direct3D11::*,
            Dxgi::{Common::DXGI_FORMAT_B8G8R8A8_UNORM, IDXGIDevice},
        },
        System::WinRT::{
            Direct3D11::{CreateDirect3D11DeviceFromDXGIDevice, IDirect3DDxgiInterfaceAccess},
            RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize,
        },
    },
    core::Interface,
};
const FORMAT: DirectXPixelFormat = DirectXPixelFormat::B8G8R8A8UIntNormalized;
struct Apartment;
impl Drop for Apartment {
    fn drop(&mut self) {
        // SAFETY: one guard per successful RoInitialize on the capture thread.
        unsafe { RoUninitialize() }
    }
}
struct Frame(Direct3D11CaptureFrame);
impl Drop for Frame {
    fn drop(&mut self) {
        let _ = self.0.Close();
    }
}

struct Mapping<'a>(&'a ID3D11DeviceContext, &'a ID3D11Texture2D);
impl Drop for Mapping<'_> {
    fn drop(&mut self) {
        // SAFETY: created only after a successful Map of this resource.
        unsafe { self.0.Unmap(self.1, 0) }
    }
}
struct Staging {
    read: ID3D11Texture2D,
    scale: Scaler,
}
struct Device {
    adapter: IDirect3DDevice,
    device: ID3D11Device,
    ctx: ID3D11DeviceContext,
    staging: Option<Staging>,
}
impl Device {
    fn open() -> Result<Self> {
        let mut card = None;
        let mut ctx = None;
        // SAFETY: both output pointers refer to live Options. The hardware
        // device exports the DXGI interface required by the capture pool.
        unsafe {
            D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_HARDWARE,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                None,
                D3D11_SDK_VERSION,
                Some(&mut card),
                None,
                Some(&mut ctx),
            )?;
            let device = card.context("Недоступно устройство Direct3D")?;
            let dxgi: IDXGIDevice = device.cast()?;
            let adapter = CreateDirect3D11DeviceFromDXGIDevice(&dxgi)?.cast()?;
            Ok(Self {
                adapter,
                device,
                ctx: ctx.context("Нет контекста Direct3D")?,
                staging: None,
            })
        }
    }
    fn copy(&mut self, frame: &Frame, size: SizeInt32) -> Result<ColorImage> {
        let access: IDirect3DDxgiInterfaceAccess = frame.0.Surface()?.cast()?;
        let mut desc = D3D11_TEXTURE2D_DESC::default();
        // SAFETY: the live frame owns a D3D11 surface from our device.
        let source: ID3D11Texture2D = unsafe { access.GetInterface()? };
        unsafe {
            source.GetDesc(&mut desc);
        }
        let w = size.Width as usize;
        let h = size.Height as usize;
        ensure!(
            desc.Width as usize == w
                && desc.Height as usize == h
                && desc.ArraySize == 1
                && desc.MipLevels == 1
                && desc.SampleDesc.Count == 1
                && desc.Format == DXGI_FORMAT_B8G8R8A8_UNORM,
            "Некорректная поверхность"
        );
        if self.staging.is_none() {
            let scale = Scaler::new(w, h)?;
            let mut texture = None;
            desc.BindFlags = 0;
            desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
            desc.MiscFlags = 0;
            desc.Usage = D3D11_USAGE_STAGING;
            // SAFETY: descriptor preserves the format and dimensions. No
            // initialization data are read before CopyResource.
            unsafe {
                self.device
                    .CreateTexture2D(&desc, None, Some(&mut texture))?;
            }
            self.staging = Some(Staging {
                read: texture.context("Нет буфера Direct3D")?,
                scale,
            });
        }
        let staging = self.staging.as_ref().unwrap();
        ensure!(staging.scale.size == [w, h], "Размер кадра изменился");
        let mut map = D3D11_MAPPED_SUBRESOURCE::default();
        // SAFETY: matching non-multisampled textures, same device and format.
        unsafe {
            self.ctx.CopyResource(&staging.read, &source);
            self.ctx
                .Map(&staging.read, 0, D3D11_MAP_READ, 0, Some(&mut map))?;
        }
        let _lock = Mapping(&self.ctx, &staging.read);
        let stride = map.RowPitch as usize;
        ensure!(
            !map.pData.is_null() && (w * 4..=131072).contains(&stride),
            "Неверный шаг пикселей"
        );
        staging.scale.read(|y| {
            assert!(y < h);
            // SAFETY: D3D guarantees h rows of RowPitch bytes. We only read
            // the w defined pixels per row from the mapped visible content.
            // The closure cannot retain a slice after the Mapping is dropped.
            unsafe { std::slice::from_raw_parts(map.pData.cast::<u8>().add(stride * y), w * 4) }
        })
    }
}
pub(crate) struct Stream {
    item: Target,
    pool: Pool,
    session: Session,
    size: SizeInt32,
    device: Device,
    ended: Arc<AtomicBool>,
    ready: Arc<AtomicBool>,
    closed_token: Option<i64>,
    frame_token: Option<i64>,
    _runtime: Apartment,
}
impl Stream {
    pub fn open(item: Target) -> Result<Self> {
        // SAFETY: a dedicated capture thread, balanced after COM fields drop.
        unsafe {
            RoInitialize(RO_INIT_MULTITHREADED)?;
        }
        let runtime = Apartment;
        let size = item.0.Size()?;
        dimensions(size.Width as usize, size.Height as usize)?;
        let device = Device::open()?;
        let pool = Pool::CreateFreeThreaded(&device.adapter, FORMAT, 2, size)?;
        let session = pool.CreateCaptureSession(&item.0)?;
        let mut this = Self {
            item,
            pool,
            session,
            size,
            device,
            ended: Default::default(),
            ready: Default::default(),
            closed_token: None,
            frame_token: None,
            _runtime: runtime,
        };
        let ended = this.ended.clone();
        this.closed_token = Some(this.item.0.Closed(&TypedEventHandler::new(move |_, _| {
            ended.store(true, Release);
            Ok(())
        }))?);
        let ready = this.ready.clone();
        this.frame_token = Some(
            this.pool
                .FrameArrived(&TypedEventHandler::new(move |_, _| {
                    ready.store(true, Release);
                    Ok(())
                }))?,
        );
        // Keep the system border and access checks enabled.
        this.session.StartCapture()?;
        Ok(this)
    }
    pub fn next(&mut self) -> Result<Sample> {
        ensure!(!self.ended.load(Acquire), "Окно закрыто");
        if !self.ready.swap(false, AcqRel) {
            return Ok(Sample::Idle);
        }
        let Ok(first) = self.pool.TryGetNextFrame() else {
            return Ok(Sample::Idle);
        };
        let mut frame = Frame(first);
        if let Ok(latest) = self.pool.TryGetNextFrame() {
            frame = Frame(latest);
        }
        let current = frame.0.ContentSize()?;
        if current != self.size {
            drop(frame);
            dimensions(current.Width as usize, current.Height as usize)?;
            self.device.staging = None;
            self.pool
                .Recreate(&self.device.adapter, FORMAT, 2, current)?;
            self.size = current;
            return Ok(Sample::Resize);
        }
        let image = self.device.copy(&frame, current)?;
        ensure!(!self.ended.load(Acquire), "Окно закрыто");
        Ok(Sample::Fresh(image))
    }
}
impl Drop for Stream {
    fn drop(&mut self) {
        let _ = self.session.Close();
        if let Some(token) = self.frame_token.take() {
            let _ = self.pool.RemoveFrameArrived(token);
        }
        if let Some(token) = self.closed_token.take() {
            let _ = self.item.0.RemoveClosed(token);
        }
        let _ = self.pool.Close();
    }
}
