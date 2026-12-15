/// Read access to a telemetry memory image: the live map or a test fixture.
///
/// The live map is written by iRacing while we read, so every read is a
/// copy into a caller buffer; callers detect torn reads by re-reading the
/// buffer tick count.
pub trait Mem {
    fn len(&self) -> usize;

    fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Copy `buf.len()` bytes from `offset`. Returns false if out of range.
    fn read(&self, offset: usize, buf: &mut [u8]) -> bool;

    fn read_i32(&self, offset: usize) -> Option<i32> {
        let mut b = [0u8; 4];
        self.read(offset, &mut b).then(|| i32::from_le_bytes(b))
    }
}

impl Mem for [u8] {
    fn len(&self) -> usize {
        <[u8]>::len(self)
    }

    fn read(&self, offset: usize, buf: &mut [u8]) -> bool {
        match offset
            .checked_add(buf.len())
            .and_then(|end| self.get(offset..end))
        {
            Some(src) => {
                buf.copy_from_slice(src);
                true
            }
            None => false,
        }
    }
}

impl Mem for Vec<u8> {
    fn len(&self) -> usize {
        self.as_slice().len()
    }

    fn read(&self, offset: usize, buf: &mut [u8]) -> bool {
        self.as_slice().read(offset, buf)
    }
}
