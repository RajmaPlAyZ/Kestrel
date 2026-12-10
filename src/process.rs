//! Bounded helper processes. A Windows job owns the complete helper process tree.
use std::{
    io::{self, Read, Write},
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    process::{Child, Command, Output, Stdio},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};
use windows_sys::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
    SetInformationJobObject,
};

pub(crate) const HELPER_TIMEOUT: Duration = Duration::from_secs(30);
pub(crate) const INSTALL_TIMEOUT: Duration = Duration::from_secs(600);
pub(crate) const OUTPUT_LIMIT: usize = 8 * 1024 * 1024;

pub(crate) trait CommandOutput {
    fn bounded_output(&mut self, timeout: Duration) -> io::Result<Output>;
}

pub(crate) fn spawn_owned(command: &mut Command) -> io::Result<(Child, OwnedHandle)> {
    use std::os::windows::process::CommandExt;
    use windows_sys::Win32::{
        Foundation::INVALID_HANDLE_VALUE,
        System::{
            Diagnostics::ToolHelp::{
                CreateToolhelp32Snapshot, TH32CS_SNAPTHREAD, THREADENTRY32, Thread32First,
                Thread32Next,
            },
            Threading::{
                CREATE_NO_WINDOW, CREATE_SUSPENDED, OpenThread, ResumeThread, THREAD_SUSPEND_RESUME,
            },
        },
    };
    let job = job()?;
    // Assign the job before any child code runs, so descendants cannot escape it.
    let mut child = command
        .creation_flags(CREATE_SUSPENDED | CREATE_NO_WINDOW)
        .spawn()?;
    let initialize = || -> io::Result<()> {
        if unsafe { AssignProcessToJobObject(job.as_raw_handle(), child.as_raw_handle()) } == 0 {
            return Err(io::Error::last_os_error());
        }
        let raw = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0) };
        if raw == INVALID_HANDLE_VALUE {
            return Err(io::Error::last_os_error());
        }
        let snapshot = unsafe { OwnedHandle::from_raw_handle(raw) };
        let mut entry = THREADENTRY32 {
            dwSize: std::mem::size_of::<THREADENTRY32>() as u32,
            ..Default::default()
        };
        let mut found = unsafe { Thread32First(snapshot.as_raw_handle(), &mut entry) };
        while found != 0 {
            if entry.th32OwnerProcessID == child.id() {
                let raw = unsafe { OpenThread(THREAD_SUSPEND_RESUME, 0, entry.th32ThreadID) };
                if raw.is_null() {
                    return Err(io::Error::last_os_error());
                }
                let thread = unsafe { OwnedHandle::from_raw_handle(raw) };
                if unsafe { ResumeThread(thread.as_raw_handle()) } == u32::MAX {
                    return Err(io::Error::last_os_error());
                }
                return Ok(());
            }
            found = unsafe { Thread32Next(snapshot.as_raw_handle(), &mut entry) };
        }
        Err(io::Error::other("Could not resume the supervised helper"))
    };
    if let Err(error) = initialize() {
        let _ = child.kill();
        let _ = child.wait();
        return Err(error);
    }
    Ok((child, job))
}

impl CommandOutput for Command {
    fn bounded_output(&mut self, timeout: Duration) -> io::Result<Output> {
        run(self, timeout, OUTPUT_LIMIT, None)
    }
}

fn job() -> io::Result<OwnedHandle> {
    // SAFETY: null optional security/name pointers, and a correctly sized descriptor.
    let raw = unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) };
    if raw.is_null() {
        return Err(io::Error::last_os_error());
    }
    let job = unsafe { OwnedHandle::from_raw_handle(raw) };
    let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
    limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
    if unsafe {
        SetInformationJobObject(
            raw,
            JobObjectExtendedLimitInformation,
            &limits as *const _ as *const _,
            std::mem::size_of_val(&limits) as u32,
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    Ok(job)
}

fn capture(mut pipe: impl Read, limit: usize, exceeded: Arc<AtomicBool>) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    let mut buffer = [0; 8192];
    loop {
        let count = pipe.read(&mut buffer)?;
        if count == 0 {
            return Ok(bytes);
        }
        if count > limit.saturating_sub(bytes.len()) {
            exceeded.store(true, Ordering::Release);
            // Keep draining until the owner kills the process tree.
        } else if !exceeded.load(Ordering::Acquire) {
            bytes.extend_from_slice(&buffer[..count]);
        }
    }
}

pub(crate) fn run(
    command: &mut Command,
    timeout: Duration,
    limit: usize,
    input: Option<&[u8]>,
) -> io::Result<Output> {
    command
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .stdin(if input.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        });
    let (mut child, job) = spawn_owned(command)?;
    let exceeded = Arc::new(AtomicBool::new(false));
    let stdout = child.stdout.take().expect("piped stdout");
    let stderr = child.stderr.take().expect("piped stderr");
    let out_flag = exceeded.clone();
    let err_flag = exceeded.clone();
    let out = thread::spawn(move || capture(stdout, limit, out_flag));
    let err = thread::spawn(move || capture(stderr, limit, err_flag));
    let writer = input.map(|bytes| {
        let mut stdin = child.stdin.take().expect("piped stdin");
        let bytes = bytes.to_vec();
        thread::spawn(move || stdin.write_all(&bytes))
    });
    let deadline = Instant::now() + timeout;
    let result = loop {
        if exceeded.load(Ordering::Acquire) {
            break Err(io::Error::other("Helper output exceeded the safety limit."));
        }
        match child.try_wait() {
            Ok(Some(status)) => break Ok(status),
            Err(error) => break Err(error),
            _ => {}
        }
        if Instant::now() >= deadline {
            break Err(io::Error::new(
                io::ErrorKind::TimedOut,
                "Helper timed out. Retry the operation.",
            ));
        }
        thread::sleep(Duration::from_millis(10));
    };
    // Also close descendant-held pipes when the direct child has already exited.
    drop(job);
    let _ = child.wait();
    let stdout = out
        .join()
        .map_err(|_| io::Error::other("Output reader failed"))??;
    let stderr = err
        .join()
        .map_err(|_| io::Error::other("Error reader failed"))??;
    let input_result = writer.map(|writer| {
        writer
            .join()
            .unwrap_or_else(|_| Err(io::Error::other("Input writer failed")))
    });
    let status = result?;
    if exceeded.load(Ordering::Acquire) {
        return Err(io::Error::other("Helper output exceeded the safety limit."));
    }
    if status.success()
        && let Some(result) = input_result
    {
        result?;
    }
    Ok(Output {
        status,
        stdout,
        stderr,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::windows::process::CommandExt;
    fn shell(script: &str) -> Command {
        let mut command = Command::new(crate::pty::shell());
        command.creation_flags(crate::pty::NO_WINDOW).args([
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            script,
        ]);
        command
    }
    #[test]
    fn helpers_enforce_deadlines_and_output_limits() {
        let error = run(
            &mut shell("Start-Sleep -Seconds 60"),
            Duration::from_millis(150),
            1024,
            None,
        )
        .unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::TimedOut);
        assert!(
            run(
                &mut shell("[Console]::Write('x' * 4096)"),
                Duration::from_secs(15),
                128,
                None
            )
            .is_err()
        );
        let result = run(
            &mut shell("[Console]::Write([Console]::In.ReadToEnd())"),
            Duration::from_secs(15),
            128,
            Some(b"hello"),
        )
        .unwrap();
        assert_eq!(result.stdout, b"hello");
    }
}
