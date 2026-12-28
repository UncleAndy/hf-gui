//! Запуск дочернего процесса `hf` с захватом stdout/stderr и таймаутом.

use std::io::Read;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

/// Результат завершённого процесса.
#[derive(Debug, Clone)]
pub struct CapturedOutput {
    pub code: i32,
    pub stdout: String,
    pub stderr: String,
}

#[derive(Debug)]
pub enum RunnerError {
    /// Документ не смог быть запущен (бинарь отсутствует и т.п.).
    Spawn(std::io::Error),
    /// Процесс не ответил за время таймаута — убит.
    Timeout(Duration),
    /// Процесс завершён по внешнему сигналу отмены.
    Cancelled,
    /// Процесс завершился с ненулевым кодом возврата.
    Exit(i32),
    /// Код возврата отсутствует (убит внешним сигналом).
    ExitUnknown,
}

impl std::fmt::Display for RunnerError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RunnerError::Spawn(e) => write!(f, "не удалось запустить процесс: {}", e),
            RunnerError::Timeout(d) => write!(f, "таймаут ({:?})", d),
            RunnerError::Cancelled => write!(f, "отменено"),
            RunnerError::Exit(code) => write!(f, "процесс завершился с кодом {}", code),
            RunnerError::ExitUnknown => write!(f, "процесс завершён без кода возврата"),
        }
    }
}

impl std::error::Error for RunnerError {}

/// Запуск с единичным повтором при ETXTBSY: в тестах скрипт-«hf» пишется и
/// сразу запускается — ядро может временно вернуть "Text file busy".
fn spawn_retry(cmd: &mut Command) -> std::io::Result<Child> {
    for attempt in 0..20 {
        match cmd.spawn() {
            Ok(child) => return Ok(child),
            Err(e) if e.raw_os_error() == Some(26) && attempt < 19 => {
                std::thread::sleep(Duration::from_millis(10));
            }
            Err(e) => return Err(e),
        }
    }
    unreachable!()
}

/// Запустить команду и дождаться её завершения (с таймаутом).
///
/// Все аргументы передаются через `arg`/`args`, никакого `shell=True`.
/// Возвращает stdout/stderr и код возврата.
pub fn capture(mut cmd: Command, timeout: Duration) -> Result<CapturedOutput, RunnerError> {
    cmd.stdout(Stdio::piped()).stderr(Stdio::piped());

    let mut child = spawn_retry(&mut cmd).map_err(RunnerError::Spawn)?;

    let mut stdout = child.stdout.take().unwrap();
    let mut stderr = child.stderr.take().unwrap();

    let stdout_handle = std::thread::spawn(move || {
        let mut s = String::new();
        let _ = stdout.read_to_string(&mut s);
        s
    });
    let stderr_handle = std::thread::spawn(move || {
        let mut s = String::new();
        let _ = stderr.read_to_string(&mut s);
        s
    });

    let start = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait().map_err(RunnerError::Spawn)? {
            break status;
        }
        if start.elapsed() > timeout {
            let _ = child.kill();
            let _ = child.wait();
            return Err(RunnerError::Timeout(timeout));
        }
        std::thread::sleep(Duration::from_millis(20));
    };

    let out = stdout_handle.join().unwrap_or_default();
    let err = stderr_handle.join().unwrap_or_default();

    let code = status.code().ok_or(RunnerError::ExitUnknown)?;
    Ok(CapturedOutput {
        code,
        stdout: out,
        stderr: err,
    })
}

/// Запустить команду и дождаться завершения, ожидая успешного кода.
pub fn capture_ok(cmd: Command, timeout: Duration) -> Result<CapturedOutput, RunnerError> {
    let out = capture(cmd, timeout)?;
    if out.code != 0 {
        return Err(RunnerError::Exit(out.code));
    }
    Ok(out)
}

/// Запустить процесс и стримить строки stderr — для загрузок.
pub struct SpawnedProcess {
    child: Option<Child>,
    pub stderr_rx: std::sync::mpsc::Receiver<String>,
}

impl SpawnedProcess {
    pub fn new(mut cmd: Command) -> Result<Self, RunnerError> {
        cmd.stdout(Stdio::piped()).stderr(Stdio::piped());
        let mut child = spawn_retry(&mut cmd).map_err(RunnerError::Spawn)?;
        let stderr = child.stderr.take().unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            use std::io::BufRead;
            let reader = std::io::BufReader::new(stderr);
            for line in reader.lines() {
                if tx.send(line.unwrap_or_default()).is_err() {
                    break;
                }
            }
        });
        Ok(Self {
            child: Some(child),
            stderr_rx: rx,
        })
    }

    /// Вызовите, когда процесс должен быть остановлен.
    pub fn kill(&mut self) {
        if let Some(child) = self.child.as_mut() {
            let _ = child.kill();
            let _ = child.wait();
        }
        self.child = None;
    }

    /// Проверить завершение; если завершён — вернуть код выхода и stdout.
    pub fn try_wait(&mut self) -> Option<(i32, String)> {
        let child = self.child.as_mut()?;
        match child.try_wait() {
            Ok(Some(status)) => {
                let mut stdout = String::new();
                if let Some(mut out) = child.stdout.take() {
                    let _ = out.read_to_string(&mut stdout);
                }
                let code = status.code().unwrap_or(-1);
                self.child = None;
                Some((code, stdout))
            }
            Ok(None) => None,
            Err(_) => None,
        }
    }
}

impl Drop for SpawnedProcess {
    fn drop(&mut self) {
        // ensure no orphan; kill is idempotent
        self.kill();
    }
}

/// Конструировать `Command` к `hf` с общими env-переменными.
pub fn base_hf_cmd(hf_bin: &PathBuf) -> Command {
    let mut cmd = Command::new(hf_bin);
    cmd.env("HF_HUB_DISABLE_UPDATE_CHECK", "1");
    cmd
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn sh_binary() -> PathBuf {
        // /bin/sh отсутствует в некоторых песочницах — bash есть.
        let candidates = [
            "/run/current-system/sw/bin/bash",
            "/nix/store/9g53s4a9kv7k5xbfjhyaxjymgw62di6r-bash-interactive-5.3p9/bin/bash",
        ];
        for c in candidates {
            if Path::new(c).exists() {
                return PathBuf::from(c);
            }
        }
        // fallback: "bash" via PATH
        PathBuf::from("bash")
    }

    fn run_sh(script: &str) -> Result<CapturedOutput, RunnerError> {
        let mut cmd = Command::new(sh_binary());
        cmd.arg("-c").arg(script);
        capture(cmd, Duration::from_secs(10))
    }

    #[test]
    fn capture_captures_stdout_and_exit_code() {
        let out = run_sh("echo hello-stdout && echo hello-stderr >&2 && exit 0").unwrap();
        assert_eq!(out.code, 0);
        assert!(out.stdout.contains("hello-stdout"));
        assert!(out.stderr.contains("hello-stderr"));
    }

    #[test]
    fn capture_records_nonzero_exit_code() {
        let out = run_sh("exit 3").unwrap();
        assert_eq!(out.code, 3);
    }

    #[test]
    fn capture_fails_on_spawn_error() {
        let mut cmd = Command::new("/nonexistent/hf-binary");
        cmd.arg("--help");
        let err = capture(cmd, Duration::from_secs(5)).unwrap_err();
        assert!(matches!(err, RunnerError::Spawn(_)));
    }

    #[test]
    fn capture_times_out_and_kills() {
        let mut cmd = Command::new(sh_binary());
        cmd.arg("-c").arg("sleep 5");
        let err = capture(cmd, Duration::from_millis(300)).unwrap_err();
        assert!(matches!(err, RunnerError::Timeout(_)));
    }

    #[test]
    fn spawned_process_streams_and_try_wait() {
        let mut cmd = Command::new(sh_binary());
        cmd.arg("-c").arg("echo line1-stderr && echo line2-stderr >&2 && echo done-stdout && exit 5");
        let mut proc = SpawnedProcess::new(cmd).unwrap();
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            if let Ok(line) = proc.stderr_rx.try_recv() {
                if !line.trim().is_empty() {
                    // line1 and line2 should arrive
                }
            }
            if let Some((code, out)) = proc.try_wait() {
                assert_eq!(code, 5);
                assert!(out.contains("done-stdout"));
                return;
            }
            assert!(Instant::now() < deadline, "process never exited");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    #[test]
    fn base_hf_cmd_sets_env_and_program() {
        let bin = PathBuf::from("/bin/hf");
        let cmd = base_hf_cmd(&bin);
        assert_eq!(cmd.get_program(), "/bin/hf");
        assert_eq!(
            cmd.get_envs().any(|(k, v)| k == "HF_HUB_DISABLE_UPDATE_CHECK" && v == Some(std::ffi::OsStr::new("1"))),
            true
        );
    }
}

/// Запустить команду, отменяемую извне. Используется поиском: новый
/// запрос отменяет предыдущий in-flight вызов.
pub fn capture_cancellable(
    mut cmd: Command,
    cancel: std::sync::Arc<std::sync::atomic::AtomicBool>,
    timeout: Duration,
) -> Result<CapturedOutput, RunnerError> {
    use std::sync::atomic::Ordering;
    cmd.stdout(Stdio::piped()).stderr(Stdio::piped());

    let mut child = spawn_retry(&mut cmd).map_err(RunnerError::Spawn)?;

    let mut stdout = child.stdout.take().unwrap();
    let mut stderr = child.stderr.take().unwrap();

    let stdout_handle = std::thread::spawn(move || {
        let mut s = String::new();
        let _ = stdout.read_to_string(&mut s);
        s
    });
    let stderr_handle = std::thread::spawn(move || {
        let mut s = String::new();
        let _ = stderr.read_to_string(&mut s);
        s
    });

    let start = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait().map_err(RunnerError::Spawn)? {
            break status;
        }
        if cancel.load(Ordering::SeqCst) {
            let _ = child.kill();
            let _ = child.wait();
            return Err(RunnerError::Cancelled);
        }
        if start.elapsed() > timeout {
            let _ = child.kill();
            let _ = child.wait();
            return Err(RunnerError::Timeout(timeout));
        }
        std::thread::sleep(Duration::from_millis(30));
    };

    let out = stdout_handle.join().unwrap_or_default();
    let err = stderr_handle.join().unwrap_or_default();
    let code = status.code().unwrap_or(-1);
    Ok(CapturedOutput { code, stdout: out, stderr: err })
}
