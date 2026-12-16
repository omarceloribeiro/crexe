use anyhow::{bail, Context, Result};
use std::{
    collections::BTreeMap,
    env,
    ffi::OsString,
    fs,
    io::{Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};

#[cfg(windows)]
const MSYS2_COMPILER: &str = r"C:\msys64\ucrt64\bin\g++.exe";

static CANCELLED: AtomicBool = AtomicBool::new(false);

pub(crate) fn cancelled() -> bool {
    CANCELLED.load(Ordering::SeqCst)
}

pub(crate) fn cancel() {
    CANCELLED.store(true, Ordering::SeqCst);
}

pub(crate) fn install_cancel_handler() -> Result<()> {
    ctrlc::set_handler(cancel)?;
    Ok(())
}

pub(crate) fn resolve_tool(name: &str) -> Result<PathBuf> {
    let path = Path::new(name);
    if path.is_absolute() {
        if !path.is_file() {
            bail!("Required executable not found: {name}");
        }
        return Ok(path.to_path_buf());
    }
    if name.contains(['/', '\\']) {
        bail!("Tool paths must be absolute or names resolved from PATH: {name}");
    }
    for directory in env::split_paths(&env::var_os("PATH").unwrap_or_default()) {
        if !directory.is_absolute() {
            continue;
        }
        for suffix in if cfg!(windows) {
            vec!["", ".exe", ".com", ".cmd", ".bat"]
        } else {
            vec![""]
        } {
            let candidate = directory.join(format!("{name}{suffix}"));
            if candidate.is_file() {
                return Ok(candidate);
            }
        }
    }
    // MSYS2 does not add UCRT64 to the system PATH. Only use its standard
    // compiler for the host profile, never a directory supplied by a recipe.
    #[cfg(windows)]
    if name == "g++" && env::var_os("PATH").is_some_and(|path| !path.is_empty()) {
        let compiler = PathBuf::from(MSYS2_COMPILER);
        if compiler.is_file() {
            return Ok(compiler);
        }
    }
    bail!("Required tool '{name}' was not found in PATH. Install/configure the toolchain for this profile.")
}

pub(crate) fn run(
    args: &[String],
    cwd: &Path,
    timeout: Option<Duration>,
    capture: bool,
    secret_names: &[String],
) -> Result<()> {
    execute(
        args,
        &[],
        cwd,
        timeout,
        capture,
        true,
        secret_names,
        None,
        None,
    )
    .map(|_| ())
}

/// Environment supplied by the engine, never by an archive's launch manifest.
pub(crate) fn run_with_env(
    args: &[String],
    cwd: &Path,
    timeout: Option<Duration>,
    capture: bool,
    secret_names: &[String],
    environment: &BTreeMap<String, OsString>,
) -> Result<()> {
    if environment.keys().any(|key| {
        !matches!(
            key.as_str(),
            "CREXE_APP_DIR"
                | "CREXE_DATA_DIR"
                | "CREXE_CONFIG_DIR"
                | "CREXE_STATE_DIR"
                | "CREXE_CACHE_DIR"
                | "CREXE_PACKAGE_ID"
                | "CREXE_BUNDLE_ID"
        )
    }) {
        bail!("Unsupported bundle environment variable");
    }
    execute(
        args,
        &[],
        cwd,
        timeout,
        capture,
        true,
        secret_names,
        None,
        Some(environment),
    )
    .map(|_| ())
}

pub(crate) fn launch_with_args(
    args: &[String],
    runtime_args: &[OsString],
    cwd: &Path,
    timeout: Option<Duration>,
    secret_names: &[String],
    ready: &mut dyn FnMut(),
) -> Result<()> {
    execute(
        args,
        runtime_args,
        cwd,
        timeout,
        false,
        true,
        secret_names,
        Some(ready),
        None,
    )
    .map(|_| ())
}

pub(crate) fn output(args: &[String], cwd: &Path, secret_names: &[String]) -> Result<String> {
    output_with_args(args, &[], cwd, secret_names)
}

pub(crate) fn output_with_args(
    args: &[String],
    runtime_args: &[OsString],
    cwd: &Path,
    secret_names: &[String],
) -> Result<String> {
    execute(
        args,
        runtime_args,
        cwd,
        Some(Duration::from_secs(15)),
        true,
        false,
        secret_names,
        None,
        None,
    )
}

#[allow(clippy::too_many_arguments)]
fn execute(
    args: &[String],
    runtime_args: &[OsString],
    cwd: &Path,
    timeout: Option<Duration>,
    capture: bool,
    print_output: bool,
    secret_names: &[String],
    mut ready: Option<&mut dyn FnMut()>,
    environment: Option<&BTreeMap<String, OsString>>,
) -> Result<String> {
    if args.is_empty() {
        bail!("Empty command");
    }
    if CANCELLED.load(Ordering::SeqCst) {
        bail!("Cancelled");
    }
    let joined = args.join(" ").to_ascii_lowercase();
    if joined.contains("windowssandbox")
        || joined.contains("containers-disposableclientvm")
        || args
            .iter()
            .any(|arg| arg.to_ascii_lowercase().ends_with(".wsb"))
    {
        bail!("Windows Sandbox is prohibited in this version");
    }
    let executable = resolve_tool(&args[0])?;
    let mut command = Command::new(&executable);
    // The MSYS2 compiler starts helpers (cc1plus, as, ld) which need UCRT64
    // DLLs. Scope this path to the known compiler process and its children.
    #[cfg(windows)]
    if executable == Path::new(MSYS2_COMPILER) {
        let mut path = executable.parent().unwrap().as_os_str().to_os_string();
        path.push(";");
        path.push(env::var_os("PATH").unwrap_or_default());
        command.env("PATH", path);
    }
    // Selected documents are opaque OS arguments, never templates or shell text.
    command.args(&args[1..]).args(runtime_args).current_dir(cwd);
    if let Some(environment) = environment {
        command.envs(environment);
    }
    if super::presentation::desktop() {
        // FreeConsole invalidates inherited Windows standard handles. Supply real
        // null handles before spawning the app; build capture replaces these below.
        command
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
    }
    #[cfg(windows)]
    if capture {
        use std::os::windows::process::CommandExt;
        command.creation_flags(windows_sys::Win32::System::Threading::CREATE_NO_WINDOW);
    }
    for (key, _) in env::vars_os() {
        let name = key.to_string_lossy().to_ascii_uppercase();
        if name == "OPENAI_API_KEY"
            || name == "CREXE_DEEPSEEK_API_KEY"
            || name == "DEEPSEEK_API_KEY"
            || name == "ANTHROPIC_API_KEY"
            || name == "AZURE_OPENAI_API_KEY"
            || secret_names
                .iter()
                .any(|secret| secret.eq_ignore_ascii_case(&name))
        {
            command.env_remove(key);
        }
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    let mut stdout = tempfile::tempfile()?;
    let mut stderr = tempfile::tempfile()?;
    if capture {
        command
            .stdout(Stdio::from(stdout.try_clone()?))
            .stderr(Stdio::from(stderr.try_clone()?));
    }
    let mut child = command
        .spawn()
        .with_context(|| format!("Failed to start {}", args[0]))?;
    #[cfg(windows)]
    let job = match windows::Job::assign(&child) {
        Ok(job) => job,
        Err(error) => {
            let _ = child.kill();
            let _ = child.wait();
            return Err(error);
        }
    };
    let start = Instant::now();
    #[cfg(windows)]
    let mut activation = super::presentation::activation(&executable, child.id(), ready.is_some());
    #[cfg(not(windows))]
    if let Some(callback) = ready.take() {
        callback();
    }
    let failure;
    loop {
        if let Some(status) = child.try_wait()? {
            // A failed startup must never offer default-app selection as if the
            // reader had opened. The caller handles errors and closes progress.
            if status.success() {
                if let Some(callback) = ready.take() {
                    callback();
                }
            }
            #[cfg(windows)]
            drop(job);
            #[cfg(unix)]
            kill_group(child.id());
            if capture
                && (stdout.metadata()?.len() > 2 * 1024 * 1024
                    || stderr.metadata()?.len() > 2 * 1024 * 1024)
            {
                bail!("Command output exceeded 2 MiB: {}", args[0]);
            }
            let captured = if capture && !print_output && status.success() {
                // Structured output (including a 64 KiB reader preview plus JSON
                // escaping) must remain complete. Diagnostics still use a tail.
                stdout.seek(SeekFrom::Start(0))?;
                let mut bytes = Vec::new();
                (&mut stdout)
                    .take(2 * 1024 * 1024 + 1)
                    .read_to_end(&mut bytes)?;
                if bytes.len() > 2 * 1024 * 1024 {
                    bail!("Command output exceeded 2 MiB: {}", args[0]);
                }
                String::from_utf8_lossy(&bytes).into_owned()
            } else if capture {
                tail(&mut stdout)?
            } else {
                String::new()
            };
            let diagnostics = if capture {
                format!("{}{}", tail(&mut stdout)?, tail(&mut stderr)?)
            } else {
                String::new()
            };
            if !status.success() {
                bail!("Command failed ({status}): {}\n{diagnostics}", args[0]);
            }
            if print_output && !diagnostics.trim().is_empty() {
                print!("{diagnostics}");
            }
            return Ok(captured);
        }
        if CANCELLED.load(Ordering::SeqCst) {
            failure = "Cancelled";
            break;
        }
        if timeout.is_some_and(|limit| start.elapsed() >= limit) {
            failure = "Command timed out";
            break;
        }
        #[cfg(windows)]
        if ready.is_some() && activation.poll(&|pid| job.contains(pid)) {
            if let Some(callback) = ready.take() {
                callback();
            }
        }
        if capture
            && (stdout.metadata()?.len() > 2 * 1024 * 1024
                || stderr.metadata()?.len() > 2 * 1024 * 1024)
        {
            failure = "Command output exceeded 2 MiB";
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    #[cfg(windows)]
    drop(job);
    #[cfg(unix)]
    kill_group(child.id());
    let _ = child.kill();
    let _ = child.wait();
    bail!(
        "{failure}: {}\n{}{}",
        args[0],
        tail(&mut stdout)?,
        tail(&mut stderr)?
    );
}

fn tail(file: &mut fs::File) -> Result<String> {
    let size = file.metadata()?.len();
    file.seek(SeekFrom::Start(size.saturating_sub(65536)))?;
    let mut bytes = Vec::new();
    file.take(65536).read_to_end(&mut bytes)?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

#[cfg(unix)]
fn kill_group(pid: u32) {
    // Only the process group created for this command.
    unsafe {
        libc::kill(-(pid as i32), libc::SIGKILL);
    }
}

#[cfg(windows)]
mod windows {
    use super::*;
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::{
        Foundation::{CloseHandle, HANDLE},
        System::JobObjects::{
            AssignProcessToJobObject, CreateJobObjectW, IsProcessInJob,
            JobObjectExtendedLimitInformation, SetInformationJobObject,
            JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
        },
        System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION},
    };

    pub(super) struct Job(HANDLE);
    impl Job {
        pub fn contains(&self, pid: u32) -> bool {
            unsafe {
                let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
                if process.is_null() {
                    return false;
                }
                let mut belongs = 0;
                let result = IsProcessInJob(process, self.0, &mut belongs);
                CloseHandle(process);
                result != 0 && belongs != 0
            }
        }
        pub fn assign(child: &std::process::Child) -> Result<Self> {
            unsafe {
                let job = Self(CreateJobObjectW(std::ptr::null(), std::ptr::null()));
                if job.0.is_null() {
                    return Err(std::io::Error::last_os_error().into());
                }
                let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
                limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
                if SetInformationJobObject(
                    job.0,
                    JobObjectExtendedLimitInformation,
                    &limits as *const _ as *const _,
                    std::mem::size_of_val(&limits) as u32,
                ) == 0
                    || AssignProcessToJobObject(job.0, child.as_raw_handle() as HANDLE) == 0
                {
                    return Err(std::io::Error::last_os_error())
                        .context("Cannot manage child process lifetime");
                }
                Ok(job)
            }
        }
    }
    impl Drop for Job {
        fn drop(&mut self) {
            unsafe {
                CloseHandle(self.0);
            }
        }
    }
}
