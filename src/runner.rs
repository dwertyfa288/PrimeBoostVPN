use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::Duration;

struct Args {
    core: PathBuf,
    config: PathBuf,
    stop: PathBuf,
    log: PathBuf,
    parent: u32,
}

fn parse_args() -> Option<Args> {
    let mut core = None;
    let mut config = None;
    let mut stop = None;
    let mut log = None;
    let mut parent = None;
    let mut args = std::env::args().skip(2);
    while let Some(flag) = args.next() {
        let value = args.next()?;
        match flag.as_str() {
            "--core" => core = Some(PathBuf::from(value)),
            "--config" => config = Some(PathBuf::from(value)),
            "--stop" => stop = Some(PathBuf::from(value)),
            "--log" => log = Some(PathBuf::from(value)),
            "--parent" => parent = value.parse().ok(),
            _ => return None,
        }
    }
    Some(Args {
        core: core?,
        config: config?,
        stop: stop?,
        log: log?,
        parent: parent?,
    })
}

fn append_log(path: &PathBuf, line: &str) {
    if let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
        let _ = writeln!(file, "{line}");
    }
}

pub const FLAG: &str = "--prime-runner";

pub fn run_if_requested() {
    if std::env::args().nth(1).as_deref() == Some(FLAG) {
        platform::detach_console();
        run();
        std::process::exit(0);
    }
    if std::env::args().nth(1).as_deref() == Some("--prime-session-guardian") {
        platform::detach_console();
        run_session_guardian();
        std::process::exit(0);
    }
}

fn run_session_guardian() {
    let args: Vec<String> = std::env::args().skip(2).collect();
    let Some(parent) = args.first().and_then(|value| value.parse::<u32>().ok()) else {
        return;
    };
    if let Some(directory) = args.windows(2).find(|pair| pair[0] == "--cwd").map(|pair| &pair[1]) {
        if let Err(error) = std::env::set_current_dir(directory) {
            eprintln!("PrimeBoost VPN guardian could not enter plugin directory: {error}");
            return;
        }
    }
    let ready = guardian_ready(parent);
    if std::fs::write(&ready, std::process::id().to_string()).is_err() {
        platform::delete_guardian(parent);
        return;
    }
    loop {
        if platform::wait_for_parent_exit(parent) {
            crate::system_proxy::disable_owned(parent);
            crate::core::cleanup_orphan_owned(parent);
            let _ = std::fs::remove_file(ready);
            platform::delete_guardian(parent);
            return;
        }
    }
}

fn guardian_ready(parent: u32) -> PathBuf {
    crate::paths::data_dir().join(format!("guardian-{parent}.ready"))
}

pub fn ensure_session_guardian() -> Result<(), String> {
    static START: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _start = START.lock().map_err(|error| error.to_string())?;
    let parent = std::process::id();
    let ready = guardian_ready(parent);
    let running = || {
        std::fs::read_to_string(&ready).ok()
            .and_then(|value| value.parse::<u32>().ok())
            .is_some_and(platform::process_alive)
    };
    if running() {
        return Ok(());
    }
    let _ = std::fs::remove_file(&ready);
    let executable = std::env::current_exe().map_err(|error| error.to_string())?;
    let directory = std::env::current_dir().map_err(|error| error.to_string())?;
    platform::spawn_guardian(executable, parent, directory).map_err(|error| error.to_string())?;
    let deadline = std::time::Instant::now() + Duration::from_secs(8);
    while std::time::Instant::now() < deadline {
        if running() {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    platform::delete_guardian(parent);
    Err("Процесс аварийного отключения VPN не запустился".into())
}

fn run() {
    let Some(args) = parse_args() else {
        std::process::exit(2);
    };
    let config = std::fs::read(&args.config);
    let _ = std::fs::remove_file(&args.config);
    let _ = std::fs::write(&args.log, b"");
    let Ok(config) = config else {
        append_log(&args.log, "runner: config is missing");
        std::process::exit(3);
    };

    platform::allow_through_firewall(&args.core);

    let mut command = Command::new(&args.core);
    command
        .args(["run", "-c", "stdin"])
        .current_dir(args.core.parent().unwrap_or(&args.core))
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    platform::hide_window(&mut command);

    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(error) => {
            append_log(&args.log, &format!("runner: failed to start core: {error}"));
            std::process::exit(4);
        }
    };
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(&config);
    }
    if let Some(stderr) = child.stderr.take() {
        let log = args.log.clone();
        std::thread::spawn(move || {
            for line in BufReader::new(stderr).lines().map_while(Result::ok) {
                append_log(&log, &line);
            }
        });
    }

    loop {
        std::thread::sleep(Duration::from_millis(250));
        if let Ok(Some(status)) = child.try_wait() {
            append_log(&args.log, &format!("core exited: {status}"));
            std::thread::sleep(Duration::from_millis(200));
            std::process::exit(5);
        }
        if args.stop.exists() || !platform::process_alive(args.parent) {
            break;
        }
    }

    let _ = child.kill();
    let _ = child.wait();
    let _ = std::fs::remove_file(&args.stop);
}

#[cfg(windows)]
mod platform {
    use std::os::windows::process::CommandExt;
    use std::path::{Path, PathBuf};
    use std::process::{Command, Stdio};

    use windows_sys::Win32::Foundation::{CloseHandle, WAIT_TIMEOUT};
    use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject};

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    pub fn detach_console() {
        unsafe {
            windows_sys::Win32::System::Console::FreeConsole();
        }
    }

    fn task_name(parent: u32) -> String {
        format!("PrimeBoostVPN-Session-{parent}")
    }

    fn scheduled_task(args: &[&str]) -> std::io::Result<std::process::ExitStatus> {
        let mut command = Command::new(crate::paths::system32("schtasks.exe"));
        command
            .args(args)
            .creation_flags(CREATE_NO_WINDOW)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
    }

    pub fn spawn_guardian(executable: PathBuf, parent: u32, directory: PathBuf) -> std::io::Result<()> {
        // Astra can start the plugin with a filtered environment. Use the
        // account of this process, which is also the owner of the HKCU proxy.
        let output = Command::new(crate::paths::system32("whoami.exe"))
            .args(["/user", "/fo", "csv", "/nh"])
            .creation_flags(CREATE_NO_WINDOW)
            .stdin(Stdio::null())
            .output()?;
        let account = String::from_utf8_lossy(&output.stdout);
        let user = account.split('"').find(|field| {
            field.strip_prefix("S-1-").is_some_and(|tail| {
                !tail.is_empty() && tail.bytes().all(|byte| byte.is_ascii_digit() || byte == b'-')
            })
        }).filter(|_| output.status.success())
            .ok_or_else(|| std::io::Error::other("Не удалось прочитать SID пользователя Windows"))?;
        let task = task_name(parent);
        let escape = |value: &str| value.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
        let executable = escape(&executable.to_string_lossy());
        let directory = escape(&directory.to_string_lossy());
        // XML supplies the working directory separately and avoids the /TR path length limit.
        let xml = format!(r#"<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
          <Principals><Principal id="User"><UserId>{user}</UserId><LogonType>InteractiveToken</LogonType><RunLevel>LeastPrivilege</RunLevel></Principal></Principals>
          <Settings><DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries><StopIfGoingOnBatteries>false</StopIfGoingOnBatteries><ExecutionTimeLimit>PT0S</ExecutionTimeLimit></Settings>
          <Actions Context="User"><Exec><Command>{executable}</Command><Arguments>--prime-session-guardian {parent}</Arguments><WorkingDirectory>{directory}</WorkingDirectory></Exec></Actions>
        </Task>"#);
        let path = crate::paths::data_dir().join(format!("guardian-{parent}.xml"));
        std::fs::write(&path, xml)?;
        let registered = scheduled_task(&["/Create", "/TN", &task, "/XML", &path.to_string_lossy(), "/F"]);
        let _ = std::fs::remove_file(path);
        if !registered?.success() {
            return Err(std::io::Error::other("Планировщик Windows не зарегистрировал аварийное отключение VPN"));
        }
        let started = scheduled_task(&["/Run", "/TN", &task]).is_ok_and(|status| status.success());
        if !started {
            let _ = scheduled_task(&["/Delete", "/TN", &task, "/F"]);
            return Err(std::io::Error::other("Планировщик Windows не запустил аварийное отключение VPN"));
        }
        Ok(())
    }

    pub fn delete_guardian(parent: u32) {
        let task = task_name(parent);
        let _ = scheduled_task(&["/Delete", "/TN", &task, "/F"]);
    }

    pub fn wait_for_parent_exit(pid: u32) -> bool {
        unsafe {
            use windows_sys::Win32::Foundation::WAIT_TIMEOUT;
            let handle = OpenProcess(PROCESS_SYNCHRONIZE, 0, pid);
            if handle.is_null() {
                return true;
            }
            let result = WaitForSingleObject(handle, 300);
            CloseHandle(handle);
            result != WAIT_TIMEOUT
        }
    }

    pub fn hide_window(command: &mut Command) {
        command.creation_flags(CREATE_NO_WINDOW);
    }

    pub fn process_alive(pid: u32) -> bool {
        unsafe {
            let handle = OpenProcess(PROCESS_SYNCHRONIZE, 0, pid);
            if handle.is_null() {
                return false;
            }
            let alive = WaitForSingleObject(handle, 0) == WAIT_TIMEOUT;
            CloseHandle(handle);
            alive
        }
    }

    fn netsh(args: &[&str]) {
        let root = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
        let _ = Command::new(Path::new(&root).join("System32").join("netsh.exe"))
            .args(args)
            .creation_flags(CREATE_NO_WINDOW)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }

    pub fn allow_through_firewall(core: &Path) {
        let raw = core.to_string_lossy();
        let program = format!("program={}", raw.strip_prefix(r"\\?\").unwrap_or(&raw));
        netsh(&["advfirewall", "firewall", "delete", "rule", "name=all", &program]);
        for direction in ["in", "out"] {
            netsh(&[
                "advfirewall",
                "firewall",
                "add",
                "rule",
                "name=Prime VPN core",
                &format!("dir={direction}"),
                "action=allow",
                &program,
                "protocol=any",
                "enable=yes",
                "profile=any",
            ]);
        }
    }
}

#[cfg(not(windows))]
mod platform {
    use std::path::PathBuf;
    use std::path::Path;
    use std::process::{Command, Stdio};

    pub fn hide_window(_command: &mut Command) {}

    pub fn detach_console() {}

    pub fn spawn_guardian(executable: PathBuf, parent: u32, directory: PathBuf) -> std::io::Result<()> {
        use std::os::unix::process::CommandExt;
        let mut command = Command::new(executable);
        command
            .arg("--prime-session-guardian")
            .arg(parent.to_string())
            .arg("--cwd")
            .arg(directory)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        unsafe {
            command.pre_exec(|| {
                if libc::setsid() == -1 { return Err(std::io::Error::last_os_error()); }
                Ok(())
            });
        }
        command.spawn().map(|_| ())
    }

    pub fn delete_guardian(_parent: u32) {}

    pub fn wait_for_parent_exit(pid: u32) -> bool {
        std::thread::sleep(std::time::Duration::from_millis(300));
        !process_alive(pid)
    }

    pub fn process_alive(pid: u32) -> bool {
        Path::new(&format!("/proc/{pid}")).exists()
    }

    pub fn allow_through_firewall(_core: &Path) {}
}
