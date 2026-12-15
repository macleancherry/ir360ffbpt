//! The live iRacing memory map and data-valid event.

use windows::Win32::Foundation::{CloseHandle, HANDLE, WAIT_OBJECT_0};
use windows::Win32::System::Memory::{
    FILE_MAP_READ, MEMORY_BASIC_INFORMATION, MEMORY_MAPPED_VIEW_ADDRESS, MapViewOfFile,
    OpenFileMappingW, UnmapViewOfFile, VirtualQuery,
};
use windows::Win32::System::Threading::{
    OpenEventW, SYNCHRONIZATION_SYNCHRONIZE, WaitForSingleObject,
};
use windows::core::HSTRING;

use crate::mem::Mem;
use crate::{DATA_VALID_EVENT_NAME, MEM_MAP_NAME};

/// A read-only view of iRacing's telemetry map plus its data-valid event.
/// Fails to open while iRacing is not running; callers retry.
pub struct Connection {
    map: HANDLE,
    view: MEMORY_MAPPED_VIEW_ADDRESS,
    len: usize,
    event: HANDLE,
}

// SAFETY: the handles and the read-only view are process-wide and usable from
// any thread; Connection only reads through them.
unsafe impl Send for Connection {}

impl Connection {
    pub fn open() -> windows::core::Result<Connection> {
        // SAFETY: the name is a valid wide string for the duration of the call.
        let map =
            unsafe { OpenFileMappingW(FILE_MAP_READ.0, false, &HSTRING::from(MEM_MAP_NAME)) }?;
        // SAFETY: `map` is a valid mapping handle; 0 bytes maps the whole object.
        let view = unsafe { MapViewOfFile(map, FILE_MAP_READ, 0, 0, 0) };
        if view.Value.is_null() {
            let err = windows::core::Error::from_thread();
            // SAFETY: `map` was opened above and is not used again.
            let _ = unsafe { CloseHandle(map) };
            return Err(err);
        }
        let mut info = MEMORY_BASIC_INFORMATION::default();
        // SAFETY: `view` is a live mapped address; `info` is a valid out struct.
        let got = unsafe { VirtualQuery(Some(view.Value), &mut info, size_of_val(&info)) };
        let len = if got == 0 { 0 } else { info.RegionSize };
        // SAFETY: the name is a valid wide string for the duration of the call.
        let event = match unsafe {
            OpenEventW(
                SYNCHRONIZATION_SYNCHRONIZE,
                false,
                &HSTRING::from(DATA_VALID_EVENT_NAME),
            )
        } {
            Ok(e) => e,
            Err(err) => {
                // SAFETY: both were opened above and are not used again.
                unsafe {
                    let _ = UnmapViewOfFile(view);
                    let _ = CloseHandle(map);
                }
                return Err(err);
            }
        };
        Ok(Connection {
            map,
            view,
            len,
            event,
        })
    }

    /// Wait up to `timeout_ms` for iRacing to signal new data.
    pub fn wait(&self, timeout_ms: u32) -> bool {
        // SAFETY: `event` is a valid event handle owned by self.
        unsafe { WaitForSingleObject(self.event, timeout_ms) == WAIT_OBJECT_0 }
    }
}

impl Mem for Connection {
    fn len(&self) -> usize {
        self.len
    }

    fn read(&self, offset: usize, buf: &mut [u8]) -> bool {
        let Some(end) = offset.checked_add(buf.len()) else {
            return false;
        };
        if end > self.len {
            return false;
        }
        let base = self.view.Value as *const u8;
        for (k, b) in buf.iter_mut().enumerate() {
            // SAFETY: offset + k < len, which VirtualQuery reported as mapped.
            // Volatile because iRacing writes this memory concurrently; torn
            // data is caught by the caller's tick re-read.
            *b = unsafe { base.add(offset + k).read_volatile() };
        }
        true
    }
}

impl Drop for Connection {
    fn drop(&mut self) {
        // SAFETY: each resource was acquired in open() and is released once.
        unsafe {
            let _ = UnmapViewOfFile(self.view);
            let _ = CloseHandle(self.map);
            let _ = CloseHandle(self.event);
        }
    }
}
