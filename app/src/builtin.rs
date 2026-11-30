//! Brightness of the computer's own screen (a laptop's built-in panel).

/// Current brightness from 0.0 to 1.0, or `None` when there is no built-in
/// display to ask: a desktop, or a laptop running with its lid closed.
pub fn brightness() -> Option<f32> {
    imp::brightness().filter(|b| (0.0..=1.0).contains(b))
}

#[cfg(target_os = "macos")]
mod imp {
    use std::ffi::{c_char, c_int, c_void};
    use std::sync::OnceLock;

    type DisplayId = u32;
    type GetBrightness = unsafe extern "C" fn(DisplayId, *mut f32) -> c_int;

    #[link(name = "CoreGraphics", kind = "framework")]
    extern "C" {
        fn CGGetOnlineDisplayList(max: u32, displays: *mut DisplayId, count: *mut u32) -> i32;
        fn CGDisplayIsBuiltin(display: DisplayId) -> u32;
    }

    /// Apple has no public call for this. `DisplayServices` is a private
    /// framework, so look the function up at run time and carry on without
    /// it if a future macOS takes it away.
    fn get_brightness() -> Option<GetBrightness> {
        static FUNCTION: OnceLock<Option<GetBrightness>> = OnceLock::new();
        *FUNCTION.get_or_init(|| {
            const PATH: &[u8] =
                b"/System/Library/PrivateFrameworks/DisplayServices.framework/DisplayServices\0";
            const NAME: &[u8] = b"DisplayServicesGetBrightness\0";
            // SAFETY: both strings are NUL-terminated. The symbol, when
            // present, has had this signature since macOS 10.12.4.
            unsafe {
                let library = libc::dlopen(PATH.as_ptr() as *const c_char, libc::RTLD_LAZY);
                if library.is_null() {
                    return None;
                }
                let symbol = libc::dlsym(library, NAME.as_ptr() as *const c_char);
                (!symbol.is_null())
                    .then(|| std::mem::transmute::<*mut c_void, GetBrightness>(symbol))
            }
        })
    }

    fn builtin_display() -> Option<DisplayId> {
        let mut ids = [0 as DisplayId; 16];
        let mut count = 0u32;
        // SAFETY: `ids` has room for the 16 entries we say it does.
        let status = unsafe { CGGetOnlineDisplayList(16, ids.as_mut_ptr(), &mut count) };
        if status != 0 {
            return None;
        }
        ids[..count.min(16) as usize]
            .iter()
            .copied()
            // SAFETY: plain query on an ID the system just gave us.
            .find(|&id| unsafe { CGDisplayIsBuiltin(id) } != 0)
    }

    pub fn brightness() -> Option<f32> {
        let get = get_brightness()?;
        let display = builtin_display()?;
        let mut value = 0.0f32;
        // SAFETY: `value` outlives the call.
        (unsafe { get(display, &mut value) } == 0).then_some(value)
    }
}

#[cfg(target_os = "linux")]
mod imp {
    use std::fs;
    use std::path::Path;

    fn number(path: &Path) -> Option<f32> {
        fs::read_to_string(path).ok()?.trim().parse().ok()
    }

    pub fn brightness() -> Option<f32> {
        let mut panels: Vec<_> = fs::read_dir("/sys/class/backlight")
            .ok()?
            .flatten()
            .map(|entry| entry.path())
            .collect();
        panels.sort();
        panels.iter().find_map(|panel| {
            let max = number(&panel.join("max_brightness"))?;
            let now = number(&panel.join("brightness"))?;
            (max > 0.0).then(|| now / max)
        })
    }
}

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
mod imp {
    pub fn brightness() -> Option<f32> {
        None
    }
}

/// Monitor brightness (0 to `max`) that matches a built-in brightness of
/// `builtin`, shifted by `offset` percentage points.
pub fn matching_level(builtin: f32, offset: i32, max: u16) -> u16 {
    let percent = ((builtin * 100.0).round() as i32 + offset).clamp(0, 100);
    ((percent as f32 / 100.0) * f32::from(max)).round() as u16
}

#[cfg(test)]
mod tests {
    use super::matching_level;

    /// Needs a real laptop: `cargo test -p opendm-app -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn reads_the_built_in_display() {
        let level = super::brightness().expect("no built-in display found");
        println!("built-in brightness: {level}");
    }

    #[test]
    fn matching_level_scales_shifts_and_clamps() {
        assert_eq!(matching_level(0.5, 0, 100), 50);
        assert_eq!(matching_level(0.5, 20, 100), 70);
        assert_eq!(matching_level(0.9, 20, 100), 100);
        assert_eq!(matching_level(0.1, -30, 100), 0);
        assert_eq!(matching_level(0.5, 0, 255), 128);
    }
}
