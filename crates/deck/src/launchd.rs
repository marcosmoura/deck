//! Starting the daemon as a job of the user's `launchd` session (macOS), so quitting the
//! terminal app it was started from does not stop it. `launchctl` is run as a command; the
//! property list and the parsing of `launchctl list` are pure and tested on every platform.

use std::fs::{self, DirBuilder};
use std::io::{self, Write};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use crate::platform;

/// Every label of a daemon's job starts with this.
pub const LABEL_PREFIX: &str = "io.github.marcosmoura.deck.daemon.";
/// Hidden: with a non-empty value the client spawns the daemon itself (tests).
const NO_LAUNCHD_VAR: &str = "DECK_TEST_NO_LAUNCHD";
/// Hidden: the program to run instead of `/bin/launchctl` (tests).
const LAUNCHCTL_VAR: &str = "DECK_TEST_LAUNCHCTL";
const LAUNCHCTL: &str = "/bin/launchctl";
/// A job that shows no PID this long after it was submitted never ran, or already ended.
const NEVER_RAN: Duration = Duration::from_secs(1);
/// The environment of the app the client runs in, not the daemon's.
const LEFT_OUT: [&str; 2] = ["XPC_SERVICE_NAME", "XPC_FLAGS"];

/// Whether this client starts the daemon through `launchd`: on macOS, unless the tests say not.
pub fn enabled() -> bool {
    cfg!(target_os = "macos") && std::env::var_os(NO_LAUNCHD_VAR).is_none_or(|v| v.is_empty())
}

/// The 32-bit FNV-1a hash of the socket path's bytes, as 8 lowercase hex digits: one daemon
/// per socket, so one family of labels per socket.
pub fn socket_hash(socket: &Path) -> String {
    let hash = socket
        .as_os_str()
        .as_bytes()
        .iter()
        .fold(0x811c_9dc5_u32, |h, b| {
            (h ^ u32::from(*b)).wrapping_mul(0x0100_0193)
        });
    format!("{hash:08x}")
}

/// The label of attempt `attempt` of client `pid` for the socket of hash `hash`.
pub fn label(hash: &str, pid: u32, attempt: u32) -> String {
    format!("{LABEL_PREFIX}{hash}.{pid}.{attempt}")
}

/// The line the daemon logs once it holds its lock: how it was started.
pub fn start_line(parent: u32, service: Option<&str>) -> String {
    if parent != 1 {
        return "started by deck".into();
    }
    match service.filter(|s| s.starts_with(LABEL_PREFIX)) {
        Some(label) => format!("started by launchd as {label}"),
        None => "started by launchd".into(),
    }
}

/// The open-file limits of a process; `None` is infinite.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FileLimits {
    pub soft: Option<u64>,
    pub hard: Option<u64>,
}

/// What the daemon's job takes from the client.
#[derive(Debug, Clone)]
pub struct JobContext {
    /// The `deck` executable.
    pub program: String,
    pub env: Vec<(String, String)>,
    pub umask: u32,
    pub files: FileLimits,
}

/// The variables the daemon's paths come from. The job runs in `/`, so a relative one would
/// name another place than the client's.
const PATH_VARS: [&str; 6] = [
    "DECK_HOME",
    "XDG_RUNTIME_DIR",
    "XDG_STATE_HOME",
    "XDG_CONFIG_HOME",
    "TMPDIR",
    "HOME",
];

impl JobContext {
    /// This process's; `None` when the executable's path is not UTF-8 (a property list cannot
    /// name it) or a variable of [`PATH_VARS`] is a relative path.
    pub fn current(program: &Path) -> Option<Self> {
        let program = program.to_str()?.to_string();
        let env: Vec<(String, String)> = std::env::vars_os()
            .filter_map(|(k, v)| Some((k.into_string().ok()?, v.into_string().ok()?)))
            .collect();
        if !paths_absolute(&env) {
            return None;
        }
        let (soft, hard) = platform::open_file_limits().unwrap_or((None, None));
        Some(Self {
            program,
            env,
            umask: platform::umask(),
            files: FileLimits { soft, hard },
        })
    }
}

/// Whether every non-empty variable of [`PATH_VARS`] in `env` is an absolute path.
fn paths_absolute(env: &[(String, String)]) -> bool {
    env.iter()
        .filter(|(k, v)| PATH_VARS.contains(&k.as_str()) && !v.is_empty())
        .all(|(_, v)| Path::new(v).is_absolute())
}

/// Whether XML 1.0 can carry `text`: no control characters but tab, newline and carriage
/// return, and no non-characters.
fn xml_safe(text: &str) -> bool {
    !text.chars().any(|c| {
        (c < ' ' && !matches!(c, '\t' | '\n' | '\r')) || matches!(c, '\u{fffe}' | '\u{ffff}')
    })
}

fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            // A parser turns a raw carriage return into a newline.
            '\r' => out.push_str("&#13;"),
            c => out.push(c),
        }
    }
    out
}

/// The job's property list.
pub fn plist(label: &str, job: &JobContext) -> String {
    let string = |s: &str| format!("<string>{}</string>", escape(s));
    let key = |k: &str| format!("\t<key>{k}</key>\n");
    let mut out = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \
         \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
         <plist version=\"1.0\">\n<dict>\n",
    );
    out.push_str(&key("Label"));
    out.push_str(&format!("\t{}\n", string(label)));
    out.push_str(&key("ProgramArguments"));
    out.push_str(&format!(
        "\t<array>\n\t\t{}\n\t\t{}\n\t</array>\n",
        string(&job.program),
        string("daemon")
    ));
    out.push_str(&key("EnvironmentVariables"));
    out.push_str("\t<dict>\n");
    for (name, value) in &job.env {
        if LEFT_OUT.contains(&name.as_str()) || !xml_safe(name) || !xml_safe(value) {
            continue;
        }
        out.push_str(&format!(
            "\t\t<key>{}</key>\n\t\t{}\n",
            escape(name),
            string(value)
        ));
    }
    out.push_str("\t</dict>\n");
    // Not the client's directory: macOS refuses a job's `chdir` into a protected folder
    // (`~/Documents`, say), and the job never runs. The daemon reads nothing relative to it.
    out.push_str(&key("WorkingDirectory"));
    out.push_str(&format!("\t{}\n", string("/")));
    out.push_str(&key("Umask"));
    out.push_str(&format!("\t<integer>{}</integer>\n", job.umask));
    let limits = [
        ("SoftResourceLimits", job.files.soft),
        ("HardResourceLimits", job.files.hard),
    ];
    for (name, limit) in limits {
        if let Some(n) = limit {
            out.push_str(&key(name));
            out.push_str(&format!(
                "\t<dict>\n\t\t<key>NumberOfFiles</key>\n\t\t<integer>{n}</integer>\n\t</dict>\n"
            ));
        }
    }
    out.push_str(&key("RunAtLoad"));
    out.push_str("\t<true/>\n");
    out.push_str(&key("KeepAlive"));
    out.push_str("\t<false/>\n");
    out.push_str(&key("ProcessType"));
    out.push_str(&format!("\t{}\n", string("Interactive")));
    out.push_str(&key("AbandonProcessGroup"));
    out.push_str("\t<true/>\n");
    for name in ["StandardInPath", "StandardOutPath", "StandardErrorPath"] {
        out.push_str(&key(name));
        out.push_str(&format!("\t{}\n", string("/dev/null")));
    }
    out.push_str("</dict>\n</plist>\n");
    out
}

/// The jobs of `launchctl list`'s output: `(PID, label)`, the header skipped.
fn jobs(list: &str) -> impl Iterator<Item = (Option<i32>, &str)> {
    list.lines().skip(1).filter_map(|line| {
        let mut fields = line.split_whitespace();
        let pid = fields.next()?;
        let label = fields.nth(1)?;
        Some((pid.parse().ok(), label))
    })
}

/// The labels of `launchctl list`'s output to remove: the daemon jobs of socket hash `hash`
/// that show no PID and whose client is `own_pid` or not `alive`.
pub fn labels_to_clear(
    list: &str,
    hash: &str,
    own_pid: u32,
    alive: &dyn Fn(i32) -> bool,
) -> Vec<String> {
    let family = format!("{LABEL_PREFIX}{hash}.");
    jobs(list)
        .filter(|(pid, _)| pid.is_none())
        .filter_map(|(_, label)| {
            let client = label.strip_prefix(&family)?.split('.').next()?;
            let client: u32 = client.parse().ok()?;
            let dead = i32::try_from(client).is_ok_and(|c| !alive(c));
            (client == own_pid || dead).then(|| label.to_string())
        })
        .collect()
}

/// Whether a daemon job of socket hash `hash` shows a PID in `launchctl list`'s output.
fn family_running(list: &str, hash: &str) -> bool {
    let family = format!("{LABEL_PREFIX}{hash}.");
    jobs(list).any(|(pid, label)| pid.is_some() && label.starts_with(&family))
}

/// The PID in the output of `launchctl list <label>` (`"PID" = 123;`), if it shows one.
pub fn pid_in(info: &str) -> Option<i32> {
    info.lines().find_map(|line| {
        let rest = line.trim().strip_prefix("\"PID\"")?.trim_start();
        rest.strip_prefix('=')?
            .trim()
            .trim_end_matches(';')
            .trim()
            .parse()
            .ok()
    })
}

/// The `launchctl` to run: `/bin/launchctl`, or the tests' fake.
#[derive(Debug, Clone)]
pub struct Launchctl {
    program: PathBuf,
}

impl Launchctl {
    pub fn from_env() -> Self {
        let program = std::env::var_os(LAUNCHCTL_VAR)
            .filter(|v| !v.is_empty())
            .map_or_else(|| PathBuf::from(LAUNCHCTL), PathBuf::from);
        Self { program }
    }

    #[cfg(test)]
    fn at(program: &Path) -> Self {
        Self {
            program: program.to_path_buf(),
        }
    }

    /// Every run of `launchctl` goes through here; its output is captured.
    fn run(&self, args: &[&str]) -> io::Result<Output> {
        Command::new(&self.program)
            .args(args)
            .stdin(Stdio::null())
            .output()
    }

    /// The output of `launchctl list`, or empty when it fails.
    fn list(&self) -> String {
        match self.run(&["list"]) {
            Ok(out) if out.status.success() => String::from_utf8_lossy(&out.stdout).into_owned(),
            _ => String::new(),
        }
    }

    /// The PID of the job `label`; `None` when it shows none or is not there.
    fn pid_of(&self, label: &str) -> Option<i32> {
        let out = self.run(&["list", label]).ok()?;
        if !out.status.success() {
            return None;
        }
        pid_in(&String::from_utf8_lossy(&out.stdout))
    }

    fn remove(&self, label: &str) {
        let _ = self.run(&["remove", label]);
    }

    fn bootstrap(&self, plist: &Path) -> io::Result<()> {
        let domain = format!("gui/{}", platform::effective_uid());
        let path = plist
            .to_str()
            .ok_or_else(|| io::Error::other("the job's path is not UTF-8"))?;
        let out = self.run(&["bootstrap", &domain, path])?;
        if out.status.success() {
            Ok(())
        } else {
            Err(io::Error::other(format!(
                "launchctl bootstrap failed: {}",
                String::from_utf8_lossy(&out.stderr).trim()
            )))
        }
    }

    /// Removes the finished jobs of socket hash `hash` (decision 3 of the spec): no PID, and
    /// a client that is `own_pid` or gone. Errors are ignored.
    fn clear_finished(&self, hash: &str, own_pid: u32) {
        let alive = |pid: i32| platform::process_exists(pid);
        for label in labels_to_clear(&self.list(), hash, own_pid, &alive) {
            self.remove(&label);
        }
    }

    /// `kill-server`'s clean-up: every job of socket hash `hash` that shows no PID, once the
    /// job of the stopped daemon shows none (at most a second). Errors are ignored.
    pub fn clear_stopped(&self, hash: &str) {
        let deadline = Instant::now() + NEVER_RAN;
        let mut list = self.list();
        while family_running(&list, hash) && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(20));
            list = self.list();
        }
        for label in labels_to_clear(&list, hash, 0, &|_| false) {
            self.remove(&label);
        }
    }
}

/// How an attempt started the daemon, to tell when that daemon is gone.
#[derive(Debug)]
pub enum Started {
    /// Spawned by the client; the flag is set once it exited.
    Spawned(Arc<AtomicBool>),
    /// A `launchd` job.
    Job {
        label: String,
        submitted: Instant,
        seen_running: bool,
    },
}

impl Started {
    /// Whether the daemon of this attempt is gone: a spawned one exited; a job showed a PID
    /// and no longer does, or never showed one a second after it was submitted.
    pub fn gone(&mut self, launchctl: &Launchctl) -> bool {
        match self {
            Self::Spawned(exited) => exited.load(Ordering::Acquire),
            Self::Job {
                label,
                submitted,
                seen_running,
            } => {
                if launchctl.pid_of(label).is_some() {
                    *seen_running = true;
                    return false;
                }
                *seen_running || submitted.elapsed() >= NEVER_RAN
            }
        }
    }

    /// A job that `launchd` took and never showed a PID for.
    fn never_ran(&self) -> bool {
        matches!(
            self,
            Self::Job {
                seen_running: false,
                ..
            }
        )
    }
}

/// The attempts of one start-up of the daemon: how the last one started it, and whether the
/// next one goes through `launchd`. A job `launchd` accepted but never ran (it refused the
/// job's set-up) is not tried again: the next attempts spawn the daemon.
#[derive(Debug)]
pub struct Attempts {
    launchd: bool,
    last: Option<Started>,
}

impl Attempts {
    pub fn new(launchd: bool) -> Self {
        Self {
            launchd,
            last: None,
        }
    }

    /// Whether the next attempt goes through `launchd`.
    pub fn uses_launchd(&self) -> bool {
        self.launchd
    }

    /// Whether the daemon of the last attempt is gone (true before the first one).
    pub fn gone(&mut self, launchctl: &Launchctl) -> bool {
        let Some(last) = self.last.as_mut() else {
            return true;
        };
        let gone = last.gone(launchctl);
        if gone && last.never_ran() {
            self.launchd = false;
        }
        gone
    }

    pub fn started(&mut self, started: Started) {
        self.last = Some(started);
    }
}

/// One attempt at starting the daemon through `launchd`: clears finished jobs, submits a job
/// for `job`, and on any failure starts it with `fallback` instead.
pub fn start(
    launchctl: &Launchctl,
    runtime_dir: &Path,
    socket: &Path,
    attempt: u32,
    job: &JobContext,
    fallback: impl FnOnce() -> io::Result<Arc<AtomicBool>>,
) -> io::Result<Started> {
    let hash = socket_hash(socket);
    let pid = std::process::id();
    launchctl.clear_finished(&hash, pid);
    let label = label(&hash, pid, attempt);
    let plist_path = runtime_dir.join(format!("launchd-{pid}-{attempt}.plist"));
    match submit(launchctl, runtime_dir, &plist_path, &plist(&label, job)) {
        Ok(()) => Ok(Started::Job {
            label,
            submitted: Instant::now(),
            seen_running: false,
        }),
        Err(_) => fallback().map(Started::Spawned),
    }
}

/// Writes the property list (`0600`, in the private runtime directory), bootstraps it and
/// deletes it whatever happened.
fn submit(launchctl: &Launchctl, runtime_dir: &Path, path: &Path, text: &str) -> io::Result<()> {
    DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(runtime_dir)?;
    deck_daemon::check_runtime_dir(runtime_dir, platform::effective_uid())
        .map_err(io::Error::other)?;
    // Left by a dead client whose pid came back.
    match fs::remove_file(path) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
        _ => {}
    }
    let result = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)
        .and_then(|mut file| file.write_all(text.as_bytes()))
        .and_then(|()| launchctl.bootstrap(path));
    let _ = fs::remove_file(path);
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    fn context() -> JobContext {
        JobContext {
            program: "/opt/deck & co/deck".into(),
            env: vec![
                ("HOME".into(), "/Users/me".into()),
                ("QUOTES".into(), "a<b>\"c\"'d'".into()),
                (
                    "XPC_SERVICE_NAME".into(),
                    "application.com.mitchellh.ghostty".into(),
                ),
                ("XPC_FLAGS".into(), "0x0".into()),
                ("BELL".into(), "ring\u{7}".into()),
                ("LINES\u{1}".into(), "x".into()),
                ("MULTI".into(), "one\ntwo\r".into()),
            ],
            umask: 0o022,
            files: FileLimits {
                soft: Some(256),
                hard: None,
            },
        }
    }

    #[test]
    fn the_hash_is_stable_eight_hex_digits_per_socket() {
        let a = socket_hash(Path::new("/tmp/deck-501/deck.sock"));
        assert_eq!(a, socket_hash(Path::new("/tmp/deck-501/deck.sock")));
        assert_eq!(a.len(), 8);
        assert!(
            a.chars()
                .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
        );
        assert_ne!(a, socket_hash(Path::new("/tmp/dk1/run/deck.sock")));
        // The reference values of FNV-1a 32.
        assert_eq!(socket_hash(Path::new("")), "811c9dc5");
        assert_eq!(socket_hash(Path::new("a")), "e40c292c");
        assert_eq!(
            label("0a1b2c3d", 4242, 2),
            "io.github.marcosmoura.deck.daemon.0a1b2c3d.4242.2"
        );
    }

    #[test]
    fn the_property_list_has_the_keys_escaped_and_filtered() {
        let text = plist("io.github.marcosmoura.deck.daemon.0a1b2c3d.7.1", &context());
        for part in [
            "<key>Label</key>\n\t<string>io.github.marcosmoura.deck.daemon.0a1b2c3d.7.1</string>",
            "<array>\n\t\t<string>/opt/deck &amp; co/deck</string>\n\t\t<string>daemon</string>\n\t</array>",
            "<key>HOME</key>\n\t\t<string>/Users/me</string>",
            "<string>a&lt;b&gt;&quot;c&quot;&apos;d&apos;</string>",
            "<string>one\ntwo&#13;</string>",
            "<key>WorkingDirectory</key>\n\t<string>/</string>",
            "<key>Umask</key>\n\t<integer>18</integer>",
            "<key>SoftResourceLimits</key>\n\t<dict>\n\t\t<key>NumberOfFiles</key>\n\t\t<integer>256</integer>",
            "<key>RunAtLoad</key>\n\t<true/>",
            "<key>KeepAlive</key>\n\t<false/>",
            "<key>ProcessType</key>\n\t<string>Interactive</string>",
            "<key>AbandonProcessGroup</key>\n\t<true/>",
            "<key>StandardInPath</key>\n\t<string>/dev/null</string>",
            "<key>StandardOutPath</key>\n\t<string>/dev/null</string>",
            "<key>StandardErrorPath</key>\n\t<string>/dev/null</string>",
        ] {
            assert!(text.contains(part), "{part:?} is missing from:\n{text}");
        }
        for left_out in [
            "XPC_SERVICE_NAME",
            "XPC_FLAGS",
            "BELL",
            "LINES",
            "HardResourceLimits",
        ] {
            assert!(!text.contains(left_out), "{left_out} is in:\n{text}");
        }

        let mut finite = context();
        finite.files.hard = Some(10240);
        assert!(plist("l", &finite).contains(
            "<key>HardResourceLimits</key>\n\t<dict>\n\t\t<key>NumberOfFiles</key>\n\t\t<integer>10240</integer>"
        ));
    }

    const LIST: &str = "PID\tStatus\tLabel\n\
        -\t0\tio.github.marcosmoura.deck.daemon.0a1b2c3d.100.1\n\
        -\t0\tio.github.marcosmoura.deck.daemon.0a1b2c3d.200.1\n\
        -\t0\tio.github.marcosmoura.deck.daemon.0a1b2c3d.300.2\n\
        555\t0\tio.github.marcosmoura.deck.daemon.0a1b2c3d.400.1\n\
        -\t0\tio.github.marcosmoura.deck.daemon.ffffffff.100.1\n\
        -\t0\tcom.apple.something\n\
        -\t78\tio.github.marcosmoura.deck.daemon.0a1b2c3d.500.3\n";

    #[test]
    fn finished_jobs_of_dead_clients_and_of_this_one_are_cleared() {
        // 200 is alive, 100 and 500 are dead, 300 is this client, 400's job runs.
        let alive = |pid: i32| pid == 200 || pid == 300 || pid == 400;
        assert_eq!(
            labels_to_clear(LIST, "0a1b2c3d", 300, &alive),
            [
                "io.github.marcosmoura.deck.daemon.0a1b2c3d.100.1",
                "io.github.marcosmoura.deck.daemon.0a1b2c3d.300.2",
                "io.github.marcosmoura.deck.daemon.0a1b2c3d.500.3",
            ]
        );
        // `kill-server` clears every job of its socket that shows no PID.
        assert_eq!(labels_to_clear(LIST, "0a1b2c3d", 0, &|_| false).len(), 4);
        assert!(family_running(LIST, "0a1b2c3d"));
        assert!(!family_running(LIST, "ffffffff"));
        // The header alone is no job.
        assert!(labels_to_clear("PID\tStatus\tLabel\n", "0a1b2c3d", 1, &|_| false).is_empty());
    }

    #[test]
    fn the_pid_of_a_job_is_read_from_its_listing() {
        let running = "{\n\t\"LimitLoadToSessionType\" = \"Aqua\";\n\t\"Label\" = \"x\";\n\
                       \t\"OnDemand\" = true;\n\t\"LastExitStatus\" = 0;\n\t\"PID\" = 4321;\n};\n";
        assert_eq!(pid_in(running), Some(4321));
        let ended = "{\n\t\"Label\" = \"x\";\n\t\"LastExitStatus\" = 256;\n};\n";
        assert_eq!(pid_in(ended), None);
        assert_eq!(pid_in(""), None);
    }

    #[test]
    fn the_daemon_says_how_it_was_started() {
        let label = "io.github.marcosmoura.deck.daemon.0a1b2c3d.7.1";
        assert_eq!(
            start_line(1, Some(label)),
            format!("started by launchd as {label}")
        );
        assert_eq!(
            start_line(1, Some("application.com.mitchellh.ghostty")),
            "started by launchd"
        );
        assert_eq!(start_line(1, None), "started by launchd");
        assert_eq!(start_line(4242, Some(label)), "started by deck");
    }

    /// A fake `launchctl` in `dir` that appends its arguments to `args.log`, copies the
    /// property list it is given to `seen.plist`, and exits with `code`.
    fn fake_launchctl(dir: &Path, code: i32) -> PathBuf {
        let script = dir.join("launchctl");
        let log = dir.join("args.log");
        let seen = dir.join("seen.plist");
        let text = format!(
            "#!/bin/sh\n\
             echo \"$*\" >> '{}'\n\
             if [ \"$1\" = bootstrap ]; then cp \"$3\" '{}'; ls -l \"$3\" >> '{}'; fi\n\
             if [ \"$1\" = list ] && [ -z \"$2\" ]; then printf 'PID\\tStatus\\tLabel\\n'; fi\n\
             exit {code}\n",
            log.display(),
            seen.display(),
            log.display()
        );
        fs::write(&script, text).unwrap();
        fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
        script
    }

    fn runtime_dir(base: &Path) -> PathBuf {
        let dir = base.join("run");
        let _ = DirBuilder::new().mode(0o700).create(&dir);
        dir
    }

    fn plists(dir: &Path) -> Vec<PathBuf> {
        fs::read_dir(dir)
            .map(|entries| {
                entries
                    .flatten()
                    .map(|e| e.path())
                    .filter(|p| p.extension().is_some_and(|e| e == "plist"))
                    .collect()
            })
            .unwrap_or_default()
    }

    #[test]
    fn a_job_is_bootstrapped_and_its_property_list_removed() {
        let tmp = tempfile::tempdir().unwrap();
        let fake = Launchctl::at(&fake_launchctl(tmp.path(), 0));
        let run = runtime_dir(tmp.path());
        let socket = run.join("deck.sock");
        let started = start(&fake, &run, &socket, 3, &context(), || {
            Err(io::Error::other("the fallback must not run"))
        });
        let pid = std::process::id();
        let label = label(&socket_hash(&socket), pid, 3);
        assert!(
            matches!(&started, Ok(Started::Job { label: l, .. }) if *l == label),
            "{started:?}"
        );
        let log = fs::read_to_string(tmp.path().join("args.log")).unwrap_or_default();
        let plist_path = run.join(format!("launchd-{pid}-3.plist"));
        let uid = platform::effective_uid();
        assert!(log.starts_with("list\n"), "{log}");
        assert!(
            log.contains(&format!("bootstrap gui/{uid} {}\n", plist_path.display())),
            "{log}"
        );
        // Private while it existed, gone afterwards.
        assert!(log.contains("-rw-------"), "{log}");
        assert!(plists(&run).is_empty());
        let seen = fs::read_to_string(tmp.path().join("seen.plist")).unwrap_or_default();
        assert!(
            seen.contains(&format!("<string>{label}</string>")),
            "{seen}"
        );
    }

    #[test]
    fn a_failed_bootstrap_falls_back_to_spawning() {
        let tmp = tempfile::tempdir().unwrap();
        let fake = Launchctl::at(&fake_launchctl(tmp.path(), 1));
        let run = runtime_dir(tmp.path());
        let flag = Arc::new(AtomicBool::new(false));
        let given = Arc::clone(&flag);
        let started = start(&fake, &run, &run.join("deck.sock"), 1, &context(), || {
            Ok(given)
        });
        assert!(
            matches!(&started, Ok(Started::Spawned(f)) if Arc::ptr_eq(f, &flag)),
            "{started:?}"
        );
        assert!(plists(&run).is_empty());

        // A `launchctl` that cannot run at all.
        let missing = Launchctl::at(&tmp.path().join("no-such-launchctl"));
        let started = start(
            &missing,
            &run,
            &run.join("deck.sock"),
            2,
            &context(),
            || Ok(Arc::new(AtomicBool::new(true))),
        );
        assert!(matches!(started, Ok(Started::Spawned(_))), "{started:?}");
        assert!(plists(&run).is_empty());
    }

    #[test]
    fn a_job_that_never_shows_a_pid_is_gone_after_a_second() {
        let tmp = tempfile::tempdir().unwrap();
        let fake = Launchctl::at(&fake_launchctl(tmp.path(), 1));
        let mut fresh = Started::Job {
            label: "l".into(),
            submitted: Instant::now(),
            seen_running: false,
        };
        assert!(!fresh.gone(&fake));
        let mut old = Started::Job {
            label: "l".into(),
            submitted: Instant::now() - NEVER_RAN,
            seen_running: false,
        };
        assert!(old.gone(&fake));
        let mut ended = Started::Job {
            label: "l".into(),
            submitted: Instant::now(),
            seen_running: true,
        };
        assert!(ended.gone(&fake));
    }

    #[test]
    fn relative_path_variables_keep_the_daemon_off_launchd() {
        let env = |pairs: &[(&str, &str)]| -> Vec<(String, String)> {
            pairs
                .iter()
                .map(|(k, v)| ((*k).into(), (*v).into()))
                .collect()
        };
        assert!(paths_absolute(&env(&[
            ("HOME", "/Users/me"),
            ("DECK_HOME", "/tmp/dk"),
            ("XDG_STATE_HOME", ""),
            ("OTHER", "relative"),
        ])));
        for var in PATH_VARS {
            assert!(!paths_absolute(&env(&[(var, "dk/home")])), "{var}");
        }
    }

    /// A fake `launchctl` in `dir` for a running job: `list` shows the job `label` with PID 123
    /// while the file `running` exists in `dir` (`-` otherwise) and a finished job `other`;
    /// `list <label>` answers `"PID" = 123;` while `running` exists. Every call is appended to
    /// `args.log`.
    fn running_launchctl(dir: &Path, label: &str, other: &str) -> PathBuf {
        let script = dir.join("launchctl");
        let log = dir.join("args.log");
        let running = dir.join("running");
        let text = format!(
            "#!/bin/sh\n\
             echo \"$*\" >> '{log}'\n\
             if [ \"$1\" = list ] && [ -z \"$2\" ]; then\n\
               printf 'PID\\tStatus\\tLabel\\n'\n\
               if [ -e '{running}' ]; then pid=123; else pid=-; fi\n\
               printf '%s\\t0\\t%s\\n' \"$pid\" '{label}'\n\
               printf -- '-\\t0\\t%s\\n' '{other}'\n\
               exit 0\n\
             fi\n\
             if [ \"$1\" = list ]; then\n\
               printf '{{\\n\\t\"Label\" = \"%s\";\\n' \"$2\"\n\
               if [ -e '{running}' ]; then printf '\\t\"PID\" = 123;\\n'; fi\n\
               printf '}};\\n'\n\
               exit 0\n\
             fi\n\
             exit 0\n",
            log = log.display(),
            running = running.display(),
        );
        fs::write(&script, text).unwrap();
        fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
        script
    }

    #[test]
    fn a_job_is_gone_once_it_ran_and_its_pid_went_away() {
        let tmp = tempfile::tempdir().unwrap();
        let label = "io.github.marcosmoura.deck.daemon.0a1b2c3d.7.1";
        let fake = Launchctl::at(&running_launchctl(tmp.path(), label, "x"));
        let running = tmp.path().join("running");
        fs::write(&running, "").unwrap();
        let mut attempts = Attempts::new(true);
        assert!(attempts.gone(&fake), "nothing started yet");
        attempts.started(Started::Job {
            label: label.into(),
            // Older than a second: only a job that never ran would be gone already.
            submitted: Instant::now() - NEVER_RAN,
            seen_running: false,
        });
        assert!(!attempts.gone(&fake));
        assert!(!attempts.gone(&fake));
        fs::remove_file(&running).unwrap();
        assert!(attempts.gone(&fake));
        // It ran: the next attempt may use `launchd` again.
        assert!(attempts.uses_launchd());
        let log = fs::read_to_string(tmp.path().join("args.log")).unwrap();
        assert!(log.contains(&format!("list {label}\n")), "{log}");
    }

    #[test]
    fn a_job_launchd_never_ran_makes_the_next_attempt_spawn() {
        let tmp = tempfile::tempdir().unwrap();
        let label = "io.github.marcosmoura.deck.daemon.0a1b2c3d.7.1";
        // `running` never exists: the job never shows a PID.
        let fake = Launchctl::at(&running_launchctl(tmp.path(), label, "x"));
        let mut attempts = Attempts::new(true);
        attempts.started(Started::Job {
            label: label.into(),
            submitted: Instant::now(),
            seen_running: false,
        });
        assert!(!attempts.gone(&fake), "not yet a second");
        assert!(attempts.uses_launchd());
        attempts.started(Started::Job {
            label: label.into(),
            submitted: Instant::now() - NEVER_RAN,
            seen_running: false,
        });
        assert!(attempts.gone(&fake));
        assert!(!attempts.uses_launchd());

        // A spawned daemon that exited changes nothing.
        let mut spawned = Attempts::new(true);
        spawned.started(Started::Spawned(Arc::new(AtomicBool::new(true))));
        assert!(spawned.gone(&fake));
        assert!(spawned.uses_launchd());
    }

    #[test]
    fn kill_server_waits_for_the_job_to_stop_then_removes_the_finished_ones() {
        let tmp = tempfile::tempdir().unwrap();
        let hash = "0a1b2c3d";
        let job = label(hash, 7, 1);
        let older = label(hash, 8, 2);
        let fake = Launchctl::at(&running_launchctl(tmp.path(), &job, &older));
        let running = tmp.path().join("running");
        fs::write(&running, "").unwrap();
        let stopper = {
            let running = running.clone();
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(200));
                fs::remove_file(running).unwrap();
            })
        };
        let begun = Instant::now();
        fake.clear_stopped(hash);
        stopper.join().unwrap();
        assert!(begun.elapsed() >= Duration::from_millis(200));
        let log = fs::read_to_string(tmp.path().join("args.log")).unwrap();
        assert!(log.matches("list\n").count() >= 2, "{log}");
        assert!(log.contains(&format!("remove {job}\n")), "{log}");
        assert!(log.contains(&format!("remove {older}\n")), "{log}");

        // A job that keeps running is waited for a second at most, and is never removed.
        fs::write(tmp.path().join("args.log"), "").unwrap();
        fs::write(&running, "").unwrap();
        let begun = Instant::now();
        fake.clear_stopped(hash);
        assert!(begun.elapsed() >= NEVER_RAN);
        assert!(begun.elapsed() < NEVER_RAN * 3);
        let log = fs::read_to_string(tmp.path().join("args.log")).unwrap();
        assert!(!log.contains(&format!("remove {job}\n")), "{log}");
        assert!(log.contains(&format!("remove {older}\n")), "{log}");
    }
}
