//! Worker-owned Core Audio tap or legacy audio stream. No display images.
use std::ffi::c_void;
use std::ptr::NonNull;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

unsafe extern "C" {
    fn og_audio_open(exclude: bool, stop: *const c_void) -> *mut c_void;
    fn og_audio_rate(handle: *mut c_void) -> u32;
    fn og_audio_poll(
        handle: *mut c_void,
        out: *mut f32,
        capacity: usize,
        count: *mut usize,
        drops: *mut u64,
    ) -> i32;
    fn og_audio_drain(
        handle: *mut c_void,
        out: *mut f32,
        capacity: usize,
        count: *mut usize,
        drops: *mut u64,
    ) -> i32;
    fn og_audio_age_ns(handle: *mut c_void) -> u64;
    fn og_audio_close(handle: *mut c_void);
}

// The native gate owns a strong reference until the last queued callback exits.
#[unsafe(no_mangle)]
unsafe extern "C" fn og_audio_cancelled(stop: *const c_void) -> bool {
    // SAFETY: Only called by a live gate with the Arc passed to og_audio_open.
    unsafe { &*stop.cast::<AtomicBool>() }.load(Ordering::Acquire)
}

#[unsafe(no_mangle)]
unsafe extern "C" fn og_audio_release_token(stop: *const c_void) {
    // SAFETY: The gate's dealloc balances exactly one Arc::into_raw.
    drop(unsafe { Arc::from_raw(stop.cast::<AtomicBool>()) });
}

pub(crate) struct Stream {
    handle: NonNull<c_void>,
    buffer: Vec<f32>,
    pub(crate) rate: u32,
}

impl Stream {
    pub(crate) fn open(exclude: bool, stop: &Arc<AtomicBool>) -> Result<Self, &'static str> {
        if stop.load(Ordering::Acquire) {
            return Err("sck_stopped");
        }
        let token = Arc::into_raw(stop.clone()).cast::<c_void>();
        // SAFETY: The bridge takes the token and returns a retained worker-owned handle.
        let handle = NonNull::new(unsafe { og_audio_open(exclude, token) }).ok_or("sck_failed")?;
        let mut stream = Self {
            handle,
            buffer: vec![0.0; 48_000],
            rate: 0,
        };
        let start = Instant::now();
        while !stop.load(Ordering::Acquire) && start.elapsed() < Duration::from_secs(12) {
            if stream.poll(false, false)?.0 != 0 {
                // SAFETY: The worker owns the open stream. Its input rate is fixed at startup.
                stream.rate = unsafe { og_audio_rate(handle.as_ptr()) };
                if !(8_000..=192_000).contains(&stream.rate) {
                    return Err("sck_format");
                }
                return Ok(stream);
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        Err("sck_failed")
    }

    fn poll(&mut self, consume: bool, drain: bool) -> Result<(i32, usize, u64), &'static str> {
        let (mut count, mut drops) = (0, 0);
        // SAFETY: Poll copies at most capacity floats, never retains the Rust storage and
        // serializes access to the native queue. The handle stays live for the entire call.
        let data = if consume {
            self.buffer.as_mut_ptr()
        } else {
            std::ptr::null_mut()
        };
        let read = if drain { og_audio_drain } else { og_audio_poll };
        let result = unsafe {
            read(
                self.handle.as_ptr(),
                data,
                self.buffer.len(),
                &mut count,
                &mut drops,
            )
        };
        match result {
            -1 => Err("sck_permission"),
            -3 => Err("sck_format"),
            -4 => Err("tap_unavailable"),
            -5 => Err("tap_changed"),
            0 | 1 if count <= self.buffer.len() => Ok((result, count, drops)),
            _ => Err("sck_failed"),
        }
    }

    pub(crate) fn next(&mut self, drops: &AtomicU64, drain: bool) -> Result<Option<(Instant, Vec<f32>)>, &'static str> {
        let (_, count, total) = self.poll(true, drain)?;
        drops.store(total, Ordering::Relaxed);
        if count == 0 {
            if !drain { std::thread::sleep(Duration::from_millis(15)); }
            return Ok(None);
        }
        // SAFETY: The worker still owns the same handle used in poll above.
        let age = unsafe { og_audio_age_ns(self.handle.as_ptr()) };
        let now = Instant::now();
        let captured = now.checked_sub(Duration::from_nanos(age)).unwrap_or(now);
        Ok(Some((captured, self.buffer[..count].to_vec())))
    }
}
impl Drop for Stream {
    fn drop(&mut self) {
        // SAFETY: This is the only owner and no future poll can access this handle.
        unsafe {
            og_audio_close(self.handle.as_ptr());
        }
    }
}
