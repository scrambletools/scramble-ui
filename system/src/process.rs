//! What a program is told, and tells, outside of its windows.

/// Calls `told` when the program is to end, as at logout or by Ctrl-C in its terminal, on Linux and a Mac. A second such signal ends it at once.
pub fn on_end(told: impl FnOnce() + Send + 'static) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use signal_hook::consts::{SIGHUP, SIGINT, SIGTERM};
        let mut signals = signal_hook::iterator::Signals::new([SIGTERM, SIGINT, SIGHUP])?;
        std::thread::Builder::new()
            .name("signals".into())
            .spawn(move || {
                let mut signals = signals.forever();
                if signals.next().is_some() {
                    told();
                }
                if let Some(signal) = signals.next() {
                    std::process::exit(128 + signal);
                }
            })?;
    }
    #[cfg(not(unix))]
    drop(told);
    Ok(())
}

/// Lets a Windows program without a console write to the terminal it was started from. Elsewhere it can already.
pub fn join_terminal() {
    #[cfg(windows)]
    #[allow(unsafe_code)]
    // SAFETY: it takes no pointer, and does nothing without such a terminal.
    unsafe {
        use windows_sys::Win32::System::Console::{ATTACH_PARENT_PROCESS, AttachConsole};
        AttachConsole(ATTACH_PARENT_PROCESS);
    }
}
