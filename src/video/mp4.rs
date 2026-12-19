//! Local movie attachments. Examine the layout with bounded, seek-only reads.
//! Leave the media payload on disk for the streaming Telegram uploader.
use super::*;
use std::{
    fs::File,
    io::{Read, Seek, SeekFrom},
    path::Path,
};

#[derive(Clone, Copy, Debug)]
pub(crate) struct Details {
    pub size: [u32; 2],
    pub duration_ms: u32,
    pub codec: &'static str,
    pub audio: bool,
    pub streamable: bool,
}
pub(crate) struct Local {
    pub file: File,
    pub length: u64,
    pub details: Details,
    pub poster: Option<ColorImage>,
}

// Read top-level ISO BMFF headers only. A front-loaded movie index makes it
// possible for another client to start playback before completing a download.
pub(super) fn layout(r: &mut (impl Read + Seek), len: u64) -> Result<bool> {
    let mut pos = 0;
    let mut movie = None;
    let mut media = None;
    for _ in 0..4096 {
        if pos == len {
            break;
        }
        r.seek(SeekFrom::Start(pos))?;
        let mut header = [0; 8];
        r.read_exact(&mut header)?;
        let (size, skip) = match u32::from_be_bytes(header[..4].try_into()?) {
            0 => (len - pos, 8),
            1 => {
                let mut long = [0; 8];
                r.read_exact(&mut long)?;
                (u64::from_be_bytes(long), 16)
            }
            n => (u64::from(n), 8),
        };
        ensure!(
            size >= skip && size <= len - pos,
            "Неверная длина блока MP4"
        );
        let key = &header[4..];
        ensure!(
            pos != 0 || (key == b"ftyp" && size >= skip + 8),
            "Файл не похож на MP4"
        );
        match key {
            b"moov" => {
                ensure!(
                    movie.is_none() && size > skip,
                    "Не удалось прочитать индекс MP4"
                );
                movie = Some(pos);
            }
            b"mdat" if size > skip => {
                media.get_or_insert(pos);
            }
            _ => (),
        }
        pos += size;
        if let (Some(moov), Some(mdat)) = (movie, media) {
            r.rewind()?;
            return Ok(moov < mdat);
        }
    }
    bail!("Файл MP4 не содержит видео или повреждён")
}

pub(crate) fn open(path: &Path) -> Result<Local> {
    let path = path.canonicalize()?;
    let mut opts = File::options();
    opts.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        // Retain one read handle from validation until the main upload is
        // complete. A writer cannot replace the content between these steps.
        opts.share_mode(1);
    }
    let mut file = opts.open(&path)?;
    let meta = file.metadata()?;
    let length = meta.len();
    ensure!(
        meta.is_file() && (1..=2_000_000_000).contains(&length),
        "Выберите видео размером до 2 ГБ"
    );
    let streamable = layout(&mut file, length)?;
    #[cfg(windows)]
    {
        let (details, poster) = super::mf::local_movie(&path, streamable)?;
        Ok(Local {
            file,
            length,
            details,
            poster,
        })
    }
    #[cfg(not(windows))]
    {
        let _ = streamable;
        bail!("Чтение MP4 доступно в Windows")
    }
}

pub(super) fn reduced(image: &ColorImage, rotation: u32) -> ColorImage {
    let (w, h) = (image.width(), image.height());
    let long = w.max(h);
    let scale = |v: usize| {
        if long <= 320 {
            v
        } else {
            ((v * 320 + long / 2) / long).max(1)
        }
    };
    let (sw, sh) = (scale(w), scale(h));
    let mut pixels = vec![Color32::BLACK; sw * sh];
    for y in 0..sh {
        for x in 0..sw {
            let index = match rotation {
                90 => x * sh + sh - 1 - y,
                180 => sw * sh - 1 - y * sw - x,
                270 => (sw - 1 - x) * sh + y,
                _ => y * sw + x,
            };
            // Four samples per output pixel soften high-frequency detail
            // without allocating another full-resolution frame.
            let mut rgb = [0u32; 3];
            for j in [1, 3] {
                for i in [1, 3] {
                    let p = image[(((x * 4 + i) * w) / (4 * sw), ((y * 4 + j) * h) / (4 * sh))];
                    rgb[0] += u32::from(p.r());
                    rgb[1] += u32::from(p.g());
                    rgb[2] += u32::from(p.b());
                }
            }
            let [r, g, b] = rgb.map(|v| ((v + 2) / 4) as u8);
            pixels[index] = Color32::from_rgb(r, g, b);
        }
    }
    let size = if matches!(rotation, 90 | 270) {
        [sh, sw]
    } else {
        [sw, sh]
    };
    ColorImage::new(size, pixels)
}

pub(crate) fn thumbnail(image: ColorImage) -> Result<Vec<u8>> {
    let (w, h) = (image.width(), image.height());
    ensure!(
        (1..=320).contains(&w) && (1..=320).contains(&h),
        "Неверный размер обложки"
    );
    let rgb: Vec<u8> = image
        .pixels()
        .iter()
        .flat_map(|p| [p.r(), p.g(), p.b()])
        .collect();
    let mut bytes = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut bytes, 81).encode(
        &rgb,
        w as u32,
        h as u32,
        image::ExtendedColorType::Rgb8,
    )?;
    ensure!(bytes.len() < 200_000, "Слишком большая миниатюра");
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn movie_index_can_precede_or_follow_media_and_extended_boxes_are_skipped() -> Result<()> {
        let index = b"\0\0\0\x09moovx";
        let video = b"\0\0\0\x0cmdatdata";
        let prefix = b"\0\0\0\x10ftypisom\0\0\0\0\0\0\0\x01free\0\0\0\0\0\0\0\x10";
        let check = |data: &[u8]| {
            let mut r = Cursor::new(data);
            let ret = layout(&mut r, data.len() as u64);
            if ret.is_ok() {
                assert_eq!(r.position(), 0);
            }
            ret
        };
        assert!(check(&[&prefix[..], index, video].concat())?);
        assert!(!check(&[&prefix[..], video, index].concat())?);
        assert!(check(&[&prefix[..], index, b"\0\0\0\0mdatx"].concat())?);
        for tail in [
            &b""[..],
            b"\0\0\0\x01mdat",
            b"\0\0\0\x01mdat\xff\xff\xff\xff\xff\xff\xff\xff",
            b"\0\0\0\x07mdat",
            b"\0\0\0\x0cmdatxx",
        ] {
            assert!(check(&[&prefix[..], index, tail].concat()).is_err());
        }
        assert!(check(&[&index[..], video].concat()).is_err());
        Ok(())
    }
    #[test]
    fn small_preview_rotation_and_jpeg_have_correct_dimensions() -> Result<()> {
        let img = ColorImage::new([3, 1], vec![Color32::RED, Color32::GREEN, Color32::BLUE]);
        let v = reduced(&img, 90);
        assert_eq!((v.width(), v.height()), (1, 3));
        assert_eq!(v[(0, 0)], Color32::RED);
        assert_eq!(reduced(&img, 270)[(0, 0)], Color32::BLUE);
        assert_eq!(reduced(&img, 180)[(0, 0)], Color32::BLUE);
        let wide = ColorImage::new([640, 360], vec![Color32::WHITE; 640 * 360]);
        let out = image::load_from_memory(&thumbnail(reduced(&wide, 90))?)?;
        assert_eq!((out.width(), out.height()), (180, 320));
        Ok(())
    }
}
