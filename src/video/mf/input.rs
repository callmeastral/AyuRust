//! Read-only COM stream over a private decoder cursor. The network task
//! knows nothing about COM, and the UI never holds this stream's lock.
use crate::stream::Cursor;
use std::{
    ffi::c_void,
    io::{Seek, SeekFrom},
    sync::{Mutex, MutexGuard},
};
use windows::{
    Win32::{
        Foundation::{
            E_NOTIMPL, S_FALSE, S_OK, STG_E_ACCESSDENIED, STG_E_INVALIDFUNCTION,
            STG_E_INVALIDPOINTER, STG_E_READFAULT,
        },
        System::Com::*,
    },
    core::{HRESULT, Ref, Result, implement},
};

#[implement(IStream)]
struct Ranges {
    file: Mutex<Cursor>,
    size: u64,
}
pub(super) fn open(cursor: Cursor) -> IStream {
    Ranges {
        size: cursor.len(),
        file: Mutex::new(cursor),
    }
    .into()
}
impl Ranges_Impl {
    fn cursor(&self) -> MutexGuard<'_, Cursor> {
        self.file.lock().unwrap_or_else(|e| e.into_inner())
    }
}
fn write_count(output: *mut u32, value: u32) {
    if !output.is_null() {
        // SAFETY: the ISequentialStream caller supplies a writable ULONG or null.
        unsafe { output.write_unaligned(value) }
    }
}
impl ISequentialStream_Impl for Ranges_Impl {
    fn Read(&self, pv: *mut c_void, cb: u32, pcbread: *mut u32) -> HRESULT {
        write_count(pcbread, 0);
        if cb == 0 {
            return S_OK;
        }
        if pv.is_null() {
            return STG_E_INVALIDPOINTER;
        }
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let mut cursor = self.cursor();
            let mut copied = 0usize;
            while copied < cb as usize {
                let result = cursor.copy_piece(cb as usize - copied, |source| {
                    // SAFETY: the caller guarantees cb writable bytes. The
                    // source is a separate immutable allocation in our cache.
                    unsafe {
                        std::ptr::copy_nonoverlapping(
                            source.as_ptr(),
                            pv.cast::<u8>().add(copied),
                            source.len(),
                        )
                    }
                });
                match result {
                    Ok(0) => return S_FALSE,
                    Ok(n) => copied += n,
                    Err(_) => return STG_E_READFAULT,
                }
                write_count(pcbread, copied as u32);
            }
            S_OK
        }))
        .unwrap_or(STG_E_READFAULT)
    }
    fn Write(&self, _: *const c_void, _: u32, written: *mut u32) -> HRESULT {
        write_count(written, 0);
        STG_E_ACCESSDENIED
    }
}
impl IStream_Impl for Ranges_Impl {
    fn Seek(&self, by: i64, origin: STREAM_SEEK, new: *mut u64) -> Result<()> {
        let to = match origin {
            STREAM_SEEK_SET if by >= 0 => SeekFrom::Start(by as u64),
            STREAM_SEEK_CUR => SeekFrom::Current(by),
            STREAM_SEEK_END => SeekFrom::End(by),
            _ => return Err(STG_E_INVALIDFUNCTION.into()),
        };
        let pos = self
            .cursor()
            .seek(to)
            .map_err(|_| windows::core::Error::from_hresult(STG_E_INVALIDFUNCTION))?;
        if !new.is_null() {
            // SAFETY: plibNewPosition is either null or a writable ULARGE_INTEGER.
            unsafe { new.write_unaligned(pos) }
        }
        Ok(())
    }
    fn Stat(&self, out: *mut STATSTG, _: &STATFLAG) -> Result<()> {
        if out.is_null() {
            return Err(STG_E_INVALIDPOINTER.into());
        }
        let data = STATSTG {
            r#type: STGTY_STREAM.0 as u32,
            cbSize: self.size,
            grfMode: STGM_READ,
            ..Default::default()
        };
        // SAFETY: caller provided storage for one STATSTG. No path is exposed.
        unsafe { out.write(data) }
        Ok(())
    }
    fn Clone(&self) -> Result<IStream> {
        Ok(open(self.cursor().clone()))
    }
    fn SetSize(&self, _: u64) -> Result<()> {
        Err(STG_E_ACCESSDENIED.into())
    }
    fn CopyTo(&self, _: Ref<IStream>, _: u64, _: *mut u64, _: *mut u64) -> Result<()> {
        Err(E_NOTIMPL.into())
    }
    fn Commit(&self, _: &STGC) -> Result<()> {
        Ok(())
    }
    fn Revert(&self) -> Result<()> {
        Err(STG_E_INVALIDFUNCTION.into())
    }
    fn LockRegion(&self, _: u64, _: u64, _: &LOCKTYPE) -> Result<()> {
        Err(STG_E_INVALIDFUNCTION.into())
    }
    fn UnlockRegion(&self, _: u64, _: u64, _: u32) -> Result<()> {
        Err(STG_E_INVALIDFUNCTION.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn streaming_reader_com_short_read_at_eof_clone_and_stat() {
        let (session, _feed) = crate::stream::fixture(b"sample bytes");
        let stream = open(session.cursor());
        let mut n = 0;
        let mut pos = 0;
        let mut buf = [0u8; 8];
        // SAFETY: outputs are aligned and sized for the requested values.
        unsafe {
            let mut info = STATSTG::default();
            stream.Stat(&mut info, STATFLAG_NONAME).unwrap();
            assert_eq!(info.cbSize, 12);
            stream.Seek(-5, STREAM_SEEK_END, Some(&mut pos)).unwrap();
            assert_eq!(pos, 7);
            let other = stream.Clone().unwrap();
            assert_eq!(
                stream.Read(buf.as_mut_ptr().cast(), 8, Some(&mut n)),
                S_FALSE
            );
            assert_eq!(n, 5);
            assert_eq!(&buf[..5], b"bytes");
            assert_eq!(other.Read(buf.as_mut_ptr().cast(), 3, Some(&mut n)), S_OK);
            assert_eq!(n, 3);
            assert!(other.Seek(-900, STREAM_SEEK_CUR, None).is_err());
            assert_eq!(
                stream.Read(std::ptr::null_mut(), 1, None),
                STG_E_INVALIDPOINTER
            );
        }
    }
}
