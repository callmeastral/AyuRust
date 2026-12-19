//! Synchronous Media Foundation H.264 transforms, only on the dedicated
//! video workers. No containers, temporary files or device enumeration here.
//! https://learn.microsoft.com/windows/win32/medfound/basic-mft-processing-model
use super::*;
#[cfg(test)]
use crate::video::round::SIDE;
use crate::video::round::{self, FPS};
use std::mem::ManuallyDrop;
use windows::Win32::System::{
    Com::{CLSCTX_INPROC_SERVER, CoCreateInstance},
    Variant::VARIANT,
};
use zeroize::Zeroizing;

const MAX_ACCESS_UNIT: usize = 768 * 1024;
const MAX_OUTPUT: u32 = 16 * 1024 * 1024;
const BITRATE: u32 = 940_000;

struct Codec {
    mft: IMFTransform,
    _runtime: Runtime,
}
enum Output {
    NeedsInput,
    Changed,
    Ready(IMFSample),
}
impl Codec {
    fn new(class: &GUID) -> Result<Self> {
        let runtime = Runtime::start()?;
        // SAFETY: instantiate only the in-process Windows H.264 transforms
        // on this COM-initialized thread. All interfaces stay on this thread.
        let mft: IMFTransform = unsafe { CoCreateInstance(class, None, CLSCTX_INPROC_SERVER) }?;
        let codec = Self {
            mft,
            _runtime: runtime,
        };
        codec.option(&CODECAPI_AVLowLatencyMode, true);
        // The system decoder may decline the ICodecAPI setting. Apply its
        // transform attribute as well to avoid queueing many frames.
        // SAFETY: synchronous scalar property of the current transform.
        unsafe {
            if let Ok(attrs) = codec.mft.GetAttributes() {
                let _ = attrs.SetUINT32(&MF_LOW_LATENCY, 1);
            }
        }
        Ok(codec)
    }
    fn option(&self, key: &GUID, value: impl Into<VARIANT>) -> bool {
        // SAFETY: each property is passed a VT_BOOL or VT_UI4 value. SetValue
        // consumes neither the borrowed GUID nor the temporary VARIANT.
        unsafe {
            self.mft
                .cast::<ICodecAPI>()
                .is_ok_and(|api| api.SetValue(key, &value.into()).is_ok())
        }
    }
    fn begin(&self) -> Result<()> {
        // SAFETY: synchronous transform has completed input/output negotiation.
        unsafe {
            self.mft
                .ProcessMessage(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0)?;
            self.mft
                .ProcessMessage(MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0)?;
        }
        Ok(())
    }
    fn input(&self, sample: &IMFSample) -> Result<()> {
        // SAFETY: stream 0 is the sole input. ProcessInput retains its own
        // reference if the transform needs to keep the supplied sample.
        unsafe {
            self.mft.ProcessInput(0, sample, 0)?;
        }
        Ok(())
    }
    fn next(&self) -> Result<Output> {
        // SAFETY: the output sample follows the transform's allocation contract.
        // Both returned COM pointers are reclaimed on success and failure
        // before propagating errors or asking the caller to renegotiate.
        unsafe {
            let info = self.mft.GetOutputStreamInfo(0)?;
            let sample = if info.dwFlags
                & (MFT_OUTPUT_STREAM_PROVIDES_SAMPLES.0 | MFT_OUTPUT_STREAM_CAN_PROVIDE_SAMPLES.0)
                    as u32
                != 0
            {
                None
            } else {
                ensure!(
                    (1..=MAX_OUTPUT).contains(&info.cbSize) && info.cbAlignment <= 4096,
                    "Неверный размер видеобуфера"
                );
                let sample = MFCreateSample()?;
                let buffer = MFCreateAlignedMemoryBuffer(
                    info.cbSize,
                    info.cbAlignment.max(1).next_power_of_two() - 1,
                )?;
                sample.AddBuffer(&buffer)?;
                Some(sample)
            };
            let mut result = [MFT_OUTPUT_DATA_BUFFER {
                dwStreamID: 0,
                pSample: ManuallyDrop::new(sample),
                dwStatus: 0,
                pEvents: ManuallyDrop::new(None),
            }];
            let mut status = 0;
            let hr = self.mft.ProcessOutput(0, &mut result, &mut status);
            let out = ManuallyDrop::take(&mut result[0].pSample);
            let _events = ManuallyDrop::take(&mut result[0].pEvents);
            match hr {
                Err(e) if e.code() == MF_E_TRANSFORM_NEED_MORE_INPUT => Ok(Output::NeedsInput),
                Err(e) if e.code() == MF_E_TRANSFORM_STREAM_CHANGE => Ok(Output::Changed),
                Err(e) => Err(e.into()),
                Ok(()) => Ok(Output::Ready(out.context("Пустой видеокадр")?)),
            }
        }
    }
}
impl Drop for Codec {
    fn drop(&mut self) {
        // SAFETY: stop the stream before releasing the final transform reference.
        unsafe {
            let _ = self.mft.ProcessMessage(MFT_MESSAGE_COMMAND_FLUSH, 0);
            let _ = self.mft.ProcessMessage(MFT_MESSAGE_NOTIFY_END_STREAMING, 0);
        }
    }
}
fn bytes<T>(sample: &IMFSample, limit: usize, f: impl FnOnce(&[u8]) -> Result<T>) -> Result<T> {
    // SAFETY: validate both lengths, bind the slice's lifetime to the lock
    // guard and only return an owned result.
    unsafe {
        let data = sample.ConvertToContiguousBuffer()?;
        let (mut ptr, mut cap, mut len) = (std::ptr::null_mut(), 0, 0);
        data.Lock(&mut ptr, Some(&mut cap), Some(&mut len))?;
        let _guard = RawLock(&data);
        ensure!(
            !ptr.is_null() && len > 0 && len <= cap && len as usize <= limit,
            "Неверный размер видеокадра"
        );
        f(std::slice::from_raw_parts(ptr, len as usize))
    }
}

pub(crate) struct Encoder {
    codec: Codec,
    size: [usize; 2],
    index: usize,
    colors: Zeroizing<Vec<u8>>,
}
impl Encoder {
    pub fn new(size: [usize; 2]) -> Result<Self> {
        Self::configure(size, false)
    }
    pub fn share(size: [usize; 2]) -> Result<Self> {
        Self::configure(size, true)
    }
    fn configure(size: [usize; 2], screen: bool) -> Result<Self> {
        let [w, h] = size;
        let max_width = if screen { 1280 } else { 1024 };
        let max_height = if screen { 720 } else { 1024 };
        let limit = if screen { 1280 * 720 } else { 1024 * 576 };
        ensure!(
            (48..=max_width).contains(&w)
                && (48..=max_height).contains(&h)
                && w.is_multiple_of(16)
                && h.is_multiple_of(16)
                && w * h <= limit,
            "Неподдерживаемое разрешение"
        );
        let codec = Codec::new(&CLSID_MSH264EncoderMFT)?;
        codec.option(&CODECAPI_AVEncCommonRealTime, true);
        codec.option(&CODECAPI_AVEncMPVDefaultBPictureCount, 0u32);
        codec.option(&CODECAPI_AVEncMPVGOPSize, FPS as u32 * 2);
        codec.option(
            &CODECAPI_AVEncCommonRateControlMode,
            eAVEncCommonRateControlMode_CBR.0 as u32,
        );
        let out = writer::video_type(&MFVideoFormat_H264)?;
        let input = writer::video_type(&MFVideoFormat_NV12)?;
        // SAFETY: documented order for this encoder is OUTPUT then INPUT.
        // Resolution, frame duration and NV12 plane sizes agree with round::to_nv12.
        unsafe {
            let shape = ((w as u64) << 32) | h as u64;
            out.SetUINT64(&MF_MT_FRAME_SIZE, shape)?;
            input.SetUINT64(&MF_MT_FRAME_SIZE, shape)?;
            out.SetUINT32(&MF_MT_AVG_BITRATE, if screen { 2_800_000 } else { BITRATE })?;
            out.SetUINT32(&MF_MT_MPEG2_PROFILE, eAVEncH264VProfile_Base.0 as u32)?;
            codec.mft.SetOutputType(0, &out, 0)?;
            codec.mft.SetInputType(0, &input, 0)?;
        }
        codec.begin()?;
        Ok(Self {
            codec,
            size,
            index: 0,
            colors: Zeroizing::new(Vec::new()),
        })
    }
    pub fn frame(&mut self, image: &ColorImage, keyframe: bool) -> Result<Option<Vec<u8>>> {
        ensure!(
            image.resolution() == self.size,
            "Неверный размер кадра камеры"
        );
        round::to_nv12(image, &mut self.colors)?;
        let sample = writer::sample(&self.colors, self.index)?;
        if keyframe && self.index > 0 {
            self.codec.option(&CODECAPI_AVEncVideoForceKeyFrame, 1u32);
        }
        self.codec.input(&sample)?;
        self.index += 1;
        let mut result = None;
        for _ in 0..8 {
            match self.codec.next()? {
                Output::NeedsInput => return Ok(result),
                Output::Changed => bail!("Кодер изменил формат"),
                Output::Ready(data) => {
                    let frame = bytes(&data, MAX_ACCESS_UNIT, |raw| {
                        ensure!(
                            raw.starts_with(&[0, 0, 0, 1]) || raw.starts_with(&[0, 0, 1]),
                            "Неверный формат H.264"
                        );
                        Ok(raw.to_vec())
                    })?;
                    result = Some(frame)
                }
            }
        }
        bail!("Задержка видеокодера")
    }
}
#[derive(Clone, Copy)]
struct Planes {
    width: usize,
    height: usize,
    stride: usize,
}
impl Planes {
    fn from_type(ty: &IMFMediaType) -> Result<Self> {
        // SAFETY: attributes are scalar integers obtained from an NV12 output type.
        unsafe {
            let size = ty.GetUINT64(&MF_MT_FRAME_SIZE)?;
            let (width, height) = ((size >> 32) as usize, size as u32 as usize);
            let stride = ty
                .GetUINT32(&MF_MT_DEFAULT_STRIDE)
                .map(|i| i as usize)
                .unwrap_or(width);
            ensure!(
                (2..=4096).contains(&width)
                    && (2..=4096).contains(&height)
                    && width * height <= 4096 * 2160
                    && width.is_multiple_of(2)
                    && height.is_multiple_of(2)
                    && (width..=8192).contains(&stride),
                "Слишком большой видеокадр"
            );
            Ok(Self {
                width,
                height,
                stride,
            })
        }
    }
    fn convert(self, raw: &[u8]) -> Result<ColorImage> {
        let Self {
            width,
            height,
            stride,
        } = self;
        let plane = stride * height;
        ensure!(raw.len() >= plane + plane / 2, "Неполный кадр NV12");
        let (luma, chroma) = raw.split_at(plane);
        let edge = width.max(height);
        let w = width * edge.min(1024) / edge;
        let h = height * edge.min(1024) / edge;
        ensure!(w > 0 && h > 0, "Неподдерживаемый кадр");
        let mut pixels = Vec::with_capacity(w * h);
        let clamp = |v: i32| ((v + 128) >> 8).clamp(0, 255) as u8;
        for row in 0..h {
            let y = row * height / h;
            let l = &luma[y * stride..][..width];
            let uv = &chroma[y / 2 * stride..][..width];
            for col in 0..w {
                let x = col * width / w;
                let v = (l[x] as i32 - 16) * 298;
                let u = uv[x & !1] as i32 - 128;
                let r = uv[x | 1] as i32 - 128;
                pixels.push(Color32::from_rgb(
                    clamp(v + 409 * r),
                    clamp(v - 100 * u - 208 * r),
                    clamp(v + 516 * u),
                ));
            }
        }
        Ok(ColorImage::new([w, h], pixels))
    }
}
pub(crate) struct Decoder {
    codec: Codec,
    planes: Planes,
    index: usize,
}
impl Decoder {
    pub fn new() -> Result<Self> {
        let codec = Codec::new(&CLSID_MSH264DecoderMFT)?;
        codec.option(&CODECAPI_AVDecNumWorkerThreads, 1u32);
        // SAFETY: the decoder derives frame dimensions from the H.264 SPS.
        // Before it receives input it offers a placeholder type.
        unsafe {
            let ty = MFCreateMediaType()?;
            ty.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
            ty.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_H264)?;
            codec.mft.SetInputType(0, &ty, 0)?;
        }
        let planes = Self::negotiate(&codec)?;
        codec.option(&CODECAPI_AVLowLatencyMode, true);
        codec.begin()?;
        Ok(Self {
            codec,
            planes,
            index: 0,
        })
    }
    fn negotiate(codec: &Codec) -> Result<Planes> {
        // SAFETY: enumerate the decoder's sole output pin and select the
        // exact subtype our pixel converter handles, including after resize.
        unsafe {
            for n in 0..24 {
                let Ok(ty) = codec.mft.GetOutputAvailableType(0, n) else {
                    break;
                };
                if ty.GetGUID(&MF_MT_SUBTYPE)? != MFVideoFormat_NV12 {
                    continue;
                }
                let planes = Planes::from_type(&ty)?;
                codec.mft.SetOutputType(0, &ty, 0)?;
                return Ok(planes);
            }
        }
        bail!("Нет доступного формата NV12")
    }
    pub fn frame(&mut self, raw: &[u8]) -> Result<Option<ColorImage>> {
        ensure!(
            raw.len() <= MAX_ACCESS_UNIT
                && (raw.starts_with(&[0, 0, 0, 1]) || raw.starts_with(&[0, 0, 1])),
            "Неверный пакет H.264"
        );
        let sample = writer::sample(raw, self.index)?;
        self.index += 1;
        self.codec.input(&sample)?;
        let mut result = None;
        for _ in 0..8 {
            match self.codec.next()? {
                Output::NeedsInput => return Ok(result),
                Output::Changed => self.planes = Self::negotiate(&self.codec)?,
                Output::Ready(data) => {
                    result = Some(bytes(&data, MAX_OUTPUT as usize, |raw| {
                        self.planes.convert(raw)
                    })?)
                }
            }
        }
        bail!("Превышена очередь видеокадров")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn kinds(wire: &[u8]) -> Vec<u8> {
        wire.windows(4)
            .filter_map(|v| (v[..3] == [0, 0, 1]).then_some(v[3] & 31))
            .collect()
    }
    #[test]
    fn realtime_h264_encodes_and_decodes_in_memory_with_requested_idr() -> Result<()> {
        let mut enc = Encoder::new([SIDE, SIDE]).context("init encoder")?;
        let mut dec = Decoder::new().context("init decoder")?;
        let (mut emitted, mut shown, mut idr) = (0, 0, 0);
        for n in 0..24 {
            let img = ColorImage::new(
                [SIDE, SIDE],
                (0..SIDE * SIDE)
                    .map(|p| {
                        if (p % SIDE) < 140 + n * 6 {
                            Color32::from_rgb(200, 50, 90)
                        } else {
                            Color32::from_rgb(4, 170, 200)
                        }
                    })
                    .collect(),
            );
            if let Some(packet) = enc.frame(&img, n == 12).context("encode")? {
                let types = kinds(&packet);
                if types.contains(&5) {
                    println!(
                        "keyframe at {n} ({} bytes) NAL types {types:?}",
                        packet.len()
                    );
                    idr += 1;
                }
                emitted += 1;
                if let Some(picture) = dec.frame(&packet).context("decode")? {
                    assert_eq!(picture.resolution(), [SIDE, SIDE]);
                    assert!(picture[(40, 100)].r() > 170 && picture[(480, 140)].b() > 165);
                    shown += 1;
                }
            }
        }
        println!("24 source frames, {emitted} encoded, {shown} rendered, {idr} keyframes");
        assert!(emitted >= 22 && shown >= 20 && idr >= 2);
        Ok(())
    }
    #[test]
    fn nv12_respects_row_stride_and_rejects_partial_planes() -> Result<()> {
        let planes = Planes {
            width: 2,
            height: 2,
            stride: 4,
        };
        let data = [16, 235, 1, 1, 16, 235, 1, 1, 128, 128, 1, 1];
        assert!(planes.convert(&data[..9]).is_err());
        let img = planes.convert(&data)?;
        assert_eq!(img[(0, 1)], Color32::BLACK);
        assert_eq!(img[(1, 0)], Color32::WHITE);
        Ok(())
    }
}
