use std::ffi::{CString, c_char, c_void};
use std::ptr::NonNull;

unsafe extern "C" {
    fn roder_mic_start(path: *const c_char) -> *mut c_void;
    fn roder_mic_level(handle: *mut c_void) -> i32;
    fn roder_mic_stop(handle: *mut c_void);
}

#[derive(Debug)]
struct Handle(NonNull<c_void>);

// All access, including the permission callback, is serialized by @synchronized.
unsafe impl Send for Handle {}
unsafe impl Sync for Handle {}

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: start returns one retained reference owned by this handle.
        unsafe { roder_mic_stop(self.0.as_ptr()) }
    }
}

#[derive(Debug)]
pub(super) struct Microphone {
    handle: Handle,
    directory: tempfile::TempDir,
    pub(super) waveform: [u8; 64],
    sampled: std::time::Instant,
}

impl Microphone {
    pub(super) fn start() -> anyhow::Result<Self> {
        let directory = tempfile::tempdir()?;
        let path = CString::new(
            directory
                .path()
                .join("voice.wav")
                .as_os_str()
                .as_encoded_bytes(),
        )?;
        // SAFETY: the native code copies the path before returning.
        let handle = NonNull::new(unsafe { roder_mic_start(path.as_ptr()) })
            .ok_or_else(|| anyhow::anyhow!("Cannot open microphone"))?;
        Ok(Self {
            handle: Handle(handle),
            directory,
            waveform: [0; 64],
            sampled: std::time::Instant::now(),
        })
    }

    pub(super) fn sample(&mut self) -> anyhow::Result<()> {
        if self.sampled.elapsed().as_millis() >= 60 {
            let level = self.level()?;
            self.waveform.rotate_left(1);
            self.waveform[63] = level;
            self.sampled = std::time::Instant::now();
        }
        Ok(())
    }

    pub(super) fn level(&self) -> anyhow::Result<u8> {
        // SAFETY: the borrowed handle is retained through this call.
        match unsafe { roder_mic_level(self.handle.0.as_ptr()) } {
            -1 => anyhow::bail!(
                "Allow Roder Flash in System Settings > Privacy & Security > Microphone"
            ),
            n if n < 0 => anyhow::bail!("Cannot record. Check your Mac's sound input device."),
            level => Ok(level as u8),
        }
    }

    pub(super) fn finish(self) -> anyhow::Result<Vec<u8>> {
        anyhow::ensure!(
            self.level()? > 0,
            "Waiting for microphone access. Try again."
        );
        drop(self.handle);
        let bytes = std::fs::read(self.directory.path().join("voice.wav"))?;
        anyhow::ensure!(bytes.len() > 512, "Recording too short. Try again.");
        Ok(bytes)
    }
}
