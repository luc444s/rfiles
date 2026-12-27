//! Cross-backend wake channel used by workers to interrupt idle UI waits.

#[cfg(unix)]
mod imp {
    use std::io::{self, Read, Write};
    use std::os::fd::{AsRawFd, RawFd};
    use std::os::unix::net::UnixStream;

    pub type WakeHandle = RawFd;

    pub struct WakeReader(UnixStream);
    pub struct WakeWriter(UnixStream);
    impl Clone for WakeReader {
        fn clone(&self) -> Self {
            Self(self.0.try_clone().expect("clone wake reader"))
        }
    }
    impl Clone for WakeWriter {
        fn clone(&self) -> Self {
            Self(self.0.try_clone().expect("clone wake writer"))
        }
    }

    pub fn pair() -> io::Result<(WakeReader, WakeWriter)> {
        let (reader, writer) = UnixStream::pair()?;
        reader.set_nonblocking(true)?;
        Ok((WakeReader(reader), WakeWriter(writer)))
    }

    impl WakeReader {
        pub fn try_clone(&self) -> io::Result<Self> {
            Ok(Self(self.0.try_clone()?))
        }
        pub fn set_nonblocking(&self, nonblocking: bool) -> io::Result<()> {
            self.0.set_nonblocking(nonblocking)
        }
        pub fn wait_handle(&self) -> WakeHandle {
            self.0.as_raw_fd()
        }
    }
    impl WakeWriter {
        pub fn pair() -> io::Result<(WakeWriter, WakeReader)> {
            pair().map(|(reader, writer)| (writer, reader))
        }
        pub fn try_clone(&self) -> io::Result<Self> {
            Ok(Self(self.0.try_clone()?))
        }
        pub fn set_nonblocking(&self, nonblocking: bool) -> io::Result<()> {
            self.0.set_nonblocking(nonblocking)
        }
    }
    impl Read for WakeReader {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            self.0.read(buf)
        }
    }
    impl Write for WakeWriter {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            self.0.write(buf)
        }
        fn flush(&mut self) -> io::Result<()> {
            self.0.flush()
        }
    }
    impl Write for &WakeWriter {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            (&self.0).write(buf)
        }
        fn flush(&mut self) -> io::Result<()> {
            (&self.0).flush()
        }
    }
}

#[cfg(windows)]
mod imp {
    use std::ffi::c_void;
    use std::io::{self, Read, Write};
    use std::os::windows::io::RawHandle;
    use std::sync::Arc;

    pub type WakeHandle = RawHandle;

    #[repr(C)]
    struct Event(*mut c_void);
    unsafe impl Send for Event {}
    unsafe impl Sync for Event {}
    impl Drop for Event {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe {
                    CloseHandle(self.0);
                }
            }
        }
    }

    unsafe extern "system" {
        fn CreateEventW(
            attributes: *mut c_void,
            manual_reset: i32,
            initial_state: i32,
            name: *const u16,
        ) -> *mut c_void;
        fn SetEvent(event: *mut c_void) -> i32;
        fn ResetEvent(event: *mut c_void) -> i32;
        fn CloseHandle(handle: *mut c_void) -> i32;
    }

    #[derive(Clone)]
    pub struct WakeReader(Arc<Event>);
    #[derive(Clone)]
    pub struct WakeWriter(Arc<Event>);

    pub fn pair() -> io::Result<(WakeReader, WakeWriter)> {
        // Manual-reset event: any worker signals it, UI drains/reset it.
        let handle = unsafe { CreateEventW(std::ptr::null_mut(), 1, 0, std::ptr::null()) };
        if handle.is_null() {
            return Err(io::Error::last_os_error());
        }
        let event = Arc::new(Event(handle));
        Ok((WakeReader(event.clone()), WakeWriter(event)))
    }

    impl WakeReader {
        pub fn try_clone(&self) -> io::Result<Self> {
            Ok(Self(self.0.clone()))
        }
        pub fn set_nonblocking(&self, _nonblocking: bool) -> io::Result<()> {
            Ok(())
        }
        pub fn wait_handle(&self) -> WakeHandle {
            self.0.0
        }
    }
    impl WakeWriter {
        pub fn pair() -> io::Result<(WakeWriter, WakeReader)> {
            pair().map(|(reader, writer)| (writer, reader))
        }
        pub fn try_clone(&self) -> io::Result<Self> {
            Ok(Self(self.0.clone()))
        }
        pub fn set_nonblocking(&self, _nonblocking: bool) -> io::Result<()> {
            Ok(())
        }
    }
    impl Read for WakeReader {
        fn read(&mut self, _buf: &mut [u8]) -> io::Result<usize> {
            unsafe {
                ResetEvent(self.0.0);
            }
            // Returning 0 tells callers the channel has been drained.
            Ok(0)
        }
    }
    impl Write for WakeWriter {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            if !buf.is_empty() {
                unsafe {
                    SetEvent(self.0.0);
                }
            }
            Ok(buf.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }
    impl Write for &WakeWriter {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            if !buf.is_empty() {
                unsafe {
                    SetEvent(self.0.0);
                }
            }
            Ok(buf.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }
}

#[allow(unused_imports)]
pub use imp::{pair, WakeHandle, WakeReader, WakeWriter};
