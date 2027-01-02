use std::ffi::OsString;
use std::io::{self, Read, Write};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, Command, ExitStatus, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

pub const OUTPUT_LIMIT: usize = 4 * 1024 * 1024;
const TICK: Duration = Duration::from_millis(20);
const PIPE_GRACE: Duration = Duration::from_millis(500);
const FINISH_GRACE: Duration = Duration::from_secs(2);
const READER_GRACE: Duration = Duration::from_secs(2);
const REAP_LIMIT: Duration = Duration::from_secs(3);

#[derive(Clone, Debug)]
pub struct Request {
    pub program: PathBuf,
    pub args: Vec<OsString>,
    pub env: Vec<(OsString, OsString)>,
    pub env_remove: Vec<OsString>,
    pub timeout: Duration,
    pub cancel: Option<Arc<AtomicBool>>,
}

impl Request {
    pub fn new<I, S>(program: impl Into<PathBuf>, args: I, timeout: Duration) -> Request
    where
        I: IntoIterator<Item = S>,
        S: Into<OsString>,
    {
        Request {
            program: program.into(),
            args: args.into_iter().map(Into::into).collect(),
            env: Vec::new(),
            env_remove: Vec::new(),
            timeout,
            cancel: None,
        }
    }

    pub fn env(mut self, key: impl Into<OsString>, value: impl Into<OsString>) -> Request {
        self.env.push((key.into(), value.into()));
        self
    }

    pub fn env_remove(mut self, key: impl Into<OsString>) -> Request {
        self.env_remove.push(key.into());
        self
    }
}

#[derive(Clone, Debug, Default)]
pub struct Output {
    pub code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
    pub stdout_truncated: bool,
    pub stderr_truncated: bool,
    pub timed_out: bool,
    pub cancelled: bool,
}

impl Output {
    pub fn success(&self) -> bool {
        self.code == Some(0) && !self.timed_out && !self.cancelled
    }

    pub fn text(&self) -> String {
        format!("{}\n{}", self.stdout, self.stderr)
    }
}

pub enum Step {
    Continue,
    Send(Vec<String>),
    Finish,
}

pub fn run(request: &Request) -> io::Result<Output> {
    execute(request, None)
}

pub fn run_interactive(
    request: &Request,
    initial: &[String],
    on_line: &mut dyn FnMut(&str) -> Step,
) -> io::Result<Output> {
    execute(request, Some((initial, on_line)))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Stream {
    Out,
    Err,
}

enum Msg {
    Data(Stream, Vec<u8>),
    Eof(Stream, bool),
}

type Interaction<'a> = (&'a [String], &'a mut dyn FnMut(&str) -> Step);

fn execute(request: &Request, mut interaction: Option<Interaction<'_>>) -> io::Result<Output> {
    let mut cmd = Command::new(&request.program);
    cmd.args(&request.args);
    for key in &request.env_remove {
        cmd.env_remove(key);
    }
    cmd.envs(request.env.iter().map(|(k, v)| (k, v)))
        .current_dir(std::env::temp_dir())
        .stdin(if interaction.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut tree = sys::Tree::spawn(&mut cmd)?;
    let (tx, rx) = mpsc::channel();
    let mut readers = Vec::new();
    if let Some(out) = tree.child.stdout.take() {
        readers.push(spawn_reader(Stream::Out, out, tx.clone())?);
    }
    if let Some(err) = tree.child.stderr.take() {
        readers.push(spawn_reader(Stream::Err, err, tx)?);
    }
    let mut stdin = tree.child.stdin.take();
    let mut session = Session {
        rx,
        open: readers.len(),
        out: Vec::new(),
        err: Vec::new(),
        result: Output::default(),
        line_start: 0,
        finished_at: None,
    };
    if let Some((initial, _)) = &interaction {
        send_lines(&mut stdin, initial);
    }

    let start = Instant::now();
    let mut status: Option<ExitStatus> = None;
    let mut exited_at: Option<Instant> = None;
    loop {
        session.receive(TICK, &mut interaction, &mut stdin);
        if status.is_none()
            && let Some(s) = tree.child.try_wait()?
        {
            status = Some(s);
            exited_at = Some(Instant::now());
        }
        if status.is_some() && session.open == 0 {
            break;
        }
        if request
            .cancel
            .as_ref()
            .is_some_and(|c| c.load(Ordering::Relaxed))
        {
            session.result.cancelled = true;
            break;
        }
        if start.elapsed() >= request.timeout {
            session.result.timed_out = true;
            break;
        }
        if exited_at.is_some_and(|t| t.elapsed() >= PIPE_GRACE) {
            break;
        }
        if session
            .finished_at
            .is_some_and(|t| t.elapsed() >= FINISH_GRACE)
        {
            break;
        }
    }
    drop(stdin);
    tree.terminate();
    let drain_until = Instant::now() + READER_GRACE;
    while session.open > 0 && Instant::now() < drain_until {
        session.receive(TICK, &mut None, &mut None);
    }
    if session.open == 0 {
        for reader in readers {
            let _ = reader.join();
        }
    }
    if status.is_none() {
        status = tree.reap(REAP_LIMIT);
    }
    let mut result = session.result;
    result.code = status.and_then(|s| s.code());
    result.stdout = String::from_utf8_lossy(&session.out).into_owned();
    result.stderr = String::from_utf8_lossy(&session.err).into_owned();
    Ok(result)
}

struct Session {
    rx: Receiver<Msg>,
    open: usize,
    out: Vec<u8>,
    err: Vec<u8>,
    result: Output,
    line_start: usize,
    finished_at: Option<Instant>,
}

impl Session {
    fn receive(
        &mut self,
        wait: Duration,
        interaction: &mut Option<Interaction<'_>>,
        stdin: &mut Option<ChildStdin>,
    ) {
        let msg = match self.rx.recv_timeout(wait) {
            Ok(msg) => msg,
            Err(RecvTimeoutError::Timeout) => return,
            Err(RecvTimeoutError::Disconnected) => {
                self.open = 0;
                return;
            }
        };
        match msg {
            Msg::Data(Stream::Out, bytes) => {
                self.out.extend_from_slice(&bytes);
                if let Some((_, on_line)) = interaction {
                    self.lines(&mut **on_line, stdin);
                }
            }
            Msg::Data(Stream::Err, bytes) => self.err.extend_from_slice(&bytes),
            Msg::Eof(stream, truncated) => {
                self.open = self.open.saturating_sub(1);
                match stream {
                    Stream::Out => self.result.stdout_truncated = truncated,
                    Stream::Err => self.result.stderr_truncated = truncated,
                }
            }
        }
    }

    fn lines(&mut self, on_line: &mut dyn FnMut(&str) -> Step, stdin: &mut Option<ChildStdin>) {
        while self.finished_at.is_none() {
            let Some(pos) = self.out[self.line_start..].iter().position(|&b| b == b'\n') else {
                return;
            };
            let end = self.line_start + pos;
            let line = String::from_utf8_lossy(&self.out[self.line_start..end]).into_owned();
            self.line_start = end + 1;
            match on_line(line.trim_end_matches('\r')) {
                Step::Continue => {}
                Step::Send(lines) => send_lines(stdin, &lines),
                Step::Finish => {
                    stdin.take();
                    self.finished_at = Some(Instant::now());
                }
            }
        }
    }
}

fn send_lines(stdin: &mut Option<ChildStdin>, lines: &[String]) {
    let Some(pipe) = stdin else {
        return;
    };
    let mut buf = String::new();
    for line in lines {
        buf.push_str(line);
        buf.push('\n');
    }
    if pipe
        .write_all(buf.as_bytes())
        .and_then(|_| pipe.flush())
        .is_err()
    {
        stdin.take();
    }
}

fn spawn_reader(
    stream: Stream,
    mut pipe: impl Read + Send + 'static,
    tx: Sender<Msg>,
) -> io::Result<JoinHandle<()>> {
    thread::Builder::new()
        .name("aiusage-pipe".into())
        .spawn(move || {
            let mut buf = vec![0u8; 64 * 1024];
            let mut kept = 0usize;
            let mut truncated = false;
            loop {
                match pipe.read(&mut buf) {
                    Ok(0) => break,
                    Ok(n) => {
                        let take = n.min(OUTPUT_LIMIT - kept);
                        if take < n {
                            truncated = true;
                        }
                        if take > 0 {
                            kept += take;
                            if tx.send(Msg::Data(stream, buf[..take].to_vec())).is_err() {
                                truncated = true;
                            }
                        }
                    }
                    Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                    Err(_) => break,
                }
            }
            let _ = tx.send(Msg::Eof(stream, truncated));
        })
}

trait Reap {
    fn reap(&mut self, limit: Duration) -> Option<ExitStatus>;
}

impl Reap for Child {
    fn reap(&mut self, limit: Duration) -> Option<ExitStatus> {
        let until = Instant::now() + limit;
        loop {
            match self.try_wait() {
                Ok(Some(s)) => return Some(s),
                Ok(None) if Instant::now() < until => thread::sleep(TICK),
                _ => return None,
            }
        }
    }
}

#[cfg(windows)]
mod sys {
    use super::Reap;
    use std::io;
    use std::os::windows::io::AsRawHandle;
    use std::os::windows::process::CommandExt;
    use std::process::{Child, Command, ExitStatus};
    use std::time::Duration;
    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, TH32CS_SNAPTHREAD, THREADENTRY32, Thread32First, Thread32Next,
    };
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
        JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
        SetInformationJobObject, TerminateJobObject,
    };
    use windows_sys::Win32::System::Threading::{
        CREATE_NO_WINDOW, CREATE_SUSPENDED, OpenThread, ResumeThread, THREAD_SUSPEND_RESUME,
    };

    struct Handle(HANDLE);

    impl Handle {
        fn new(raw: HANDLE) -> io::Result<Handle> {
            if raw.is_null() || raw == INVALID_HANDLE_VALUE {
                Err(io::Error::last_os_error())
            } else {
                Ok(Handle(raw))
            }
        }
    }

    impl Drop for Handle {
        fn drop(&mut self) {
            unsafe { CloseHandle(self.0) };
        }
    }

    pub struct Tree {
        pub child: Child,
        job: Handle,
    }

    impl Tree {
        pub fn spawn(cmd: &mut Command) -> io::Result<Tree> {
            let job = Handle::new(unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) })?;
            let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
            info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            let set = unsafe {
                SetInformationJobObject(
                    job.0,
                    JobObjectExtendedLimitInformation,
                    (&raw const info).cast(),
                    size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
                )
            };
            if set == 0 {
                return Err(io::Error::last_os_error());
            }
            cmd.creation_flags(CREATE_NO_WINDOW | CREATE_SUSPENDED);
            let mut child = cmd.spawn()?;
            let attached =
                if unsafe { AssignProcessToJobObject(job.0, child.as_raw_handle() as HANDLE) } == 0
                {
                    Err(io::Error::last_os_error())
                } else {
                    resume(child.id())
                };
            if let Err(e) = attached {
                let _ = child.kill();
                let _ = child.wait();
                return Err(e);
            }
            Ok(Tree { child, job })
        }

        pub fn terminate(&mut self) {
            unsafe { TerminateJobObject(self.job.0, 1) };
        }

        pub fn reap(&mut self, limit: Duration) -> Option<ExitStatus> {
            self.child.reap(limit)
        }
    }

    fn resume(pid: u32) -> io::Result<()> {
        let snapshot = Handle::new(unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0) })?;
        let mut entry = THREADENTRY32 {
            dwSize: size_of::<THREADENTRY32>() as u32,
            ..Default::default()
        };
        let mut more = unsafe { Thread32First(snapshot.0, &mut entry) } != 0;
        let mut resumed = 0;
        while more {
            if entry.th32OwnerProcessID == pid {
                let thread = Handle::new(unsafe {
                    OpenThread(THREAD_SUSPEND_RESUME, 0, entry.th32ThreadID)
                })?;
                if unsafe { ResumeThread(thread.0) } == u32::MAX {
                    return Err(io::Error::last_os_error());
                }
                resumed += 1;
            }
            more = unsafe { Thread32Next(snapshot.0, &mut entry) } != 0;
        }
        if resumed == 0 {
            return Err(io::Error::other("no thread to resume in the new process"));
        }
        Ok(())
    }
}

#[cfg(unix)]
mod sys {
    use super::{Reap, TICK};
    use std::io;
    use std::os::unix::process::CommandExt;
    use std::process::{Child, Command, ExitStatus};
    use std::thread;
    use std::time::{Duration, Instant};

    const TERM_GRACE: Duration = Duration::from_secs(2);

    pub struct Tree {
        pub child: Child,
        pgid: libc::pid_t,
        status: Option<ExitStatus>,
    }

    impl Tree {
        pub fn spawn(cmd: &mut Command) -> io::Result<Tree> {
            cmd.process_group(0);
            let child = cmd.spawn()?;
            let pgid = child.id() as libc::pid_t;
            Ok(Tree {
                child,
                pgid,
                status: None,
            })
        }

        fn group_alive(&mut self) -> bool {
            if self.status.is_none() {
                self.status = self.child.try_wait().ok().flatten();
            }
            unsafe { libc::kill(-self.pgid, 0) == 0 }
        }

        pub fn terminate(&mut self) {
            if !self.group_alive() {
                return;
            }
            unsafe { libc::kill(-self.pgid, libc::SIGTERM) };
            let until = Instant::now() + TERM_GRACE;
            while Instant::now() < until {
                if !self.group_alive() {
                    return;
                }
                thread::sleep(TICK);
            }
            unsafe { libc::kill(-self.pgid, libc::SIGKILL) };
        }

        pub fn reap(&mut self, limit: Duration) -> Option<ExitStatus> {
            self.status.or_else(|| self.child.reap(limit))
        }
    }
}
