use std::cell::Cell;
use std::io;
use std::rc::Rc;

pub struct Asked(pub Rc<Cell<bool>>);

impl io::Read for Asked {
    fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
        self.0.set(true);
        Err(io::Error::other("asked"))
    }
}

pub struct Breaking(pub usize);

impl io::Read for Breaking {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let bytes = b"The beet";
        if self.0 == bytes.len() {
            return Err(io::Error::from_raw_os_error(32));
        }
        let count = buffer.len().min(bytes.len() - self.0);
        buffer[..count].copy_from_slice(&bytes[self.0..self.0 + count]);
        self.0 += count;
        Ok(count)
    }
}
