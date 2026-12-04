//! Foreground process probe and agent classification. Owned by Track E.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use twenty2nd_proto::AgentKind;

/// Executable and arguments of a process. Never log or send this: argv may hold secrets.
#[derive(Clone, PartialEq, Eq)]
pub struct ProcInfo {
    pub pid: i32,
    pub exe: PathBuf,
    pub argv: Vec<String>,
}

impl std::fmt::Debug for ProcInfo {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Deliberately omits argv.
        f.debug_struct("ProcInfo")
            .field("pid", &self.pid)
            .field("exe", &self.exe)
            .finish_non_exhaustive()
    }
}

/// Reads path and argv of `pid` (`proc_pidpath` + `sysctl KERN_PROCARGS2`). `None` if the
/// process is gone or not readable.
#[cfg(target_os = "macos")]
pub fn process_info(pid: i32) -> Option<ProcInfo> {
    if pid <= 0 {
        return None;
    }
    let mut pathbuf = vec![0u8; 4 * 1024];
    // SAFETY: buffer is valid for its stated length.
    let n = unsafe { libc::proc_pidpath(pid, pathbuf.as_mut_ptr().cast(), pathbuf.len() as u32) };
    if n <= 0 {
        return None;
    }
    pathbuf.truncate(n as usize);
    let exe = PathBuf::from(String::from_utf8_lossy(&pathbuf).into_owned());

    let mut mib = [libc::CTL_KERN, libc::KERN_PROCARGS2, pid];
    let mut size: libc::size_t = 0;
    // SAFETY: size query with null buffer.
    let rc = unsafe {
        libc::sysctl(
            mib.as_mut_ptr(),
            3,
            std::ptr::null_mut(),
            &mut size,
            std::ptr::null_mut(),
            0,
        )
    };
    if rc != 0 || size == 0 {
        return None;
    }
    let mut buf = vec![0u8; size];
    // SAFETY: buf is valid for `size` bytes.
    let rc = unsafe {
        libc::sysctl(
            mib.as_mut_ptr(),
            3,
            buf.as_mut_ptr().cast(),
            &mut size,
            std::ptr::null_mut(),
            0,
        )
    };
    if rc != 0 {
        return None;
    }
    buf.truncate(size);
    let argv = parse_procargs2(&buf)?;
    Some(ProcInfo { pid, exe, argv })
}

#[cfg(not(target_os = "macos"))]
pub fn process_info(_pid: i32) -> Option<ProcInfo> {
    None
}

/// Layout: `i32 argc`, exec path, NUL padding, then `argc` NUL-terminated strings.
#[cfg(target_os = "macos")]
fn parse_procargs2(buf: &[u8]) -> Option<Vec<String>> {
    let argc = i32::from_ne_bytes(buf.get(..4)?.try_into().ok()?);
    if argc < 0 {
        return None;
    }
    let mut rest = &buf[4..];
    let end = rest.iter().position(|&b| b == 0)?;
    rest = &rest[end..];
    let skip = rest.iter().position(|&b| b != 0).unwrap_or(rest.len());
    rest = &rest[skip..];
    let mut argv = Vec::new();
    for _ in 0..argc {
        if rest.is_empty() {
            break;
        }
        let end = rest.iter().position(|&b| b == 0).unwrap_or(rest.len());
        argv.push(String::from_utf8_lossy(&rest[..end]).into_owned());
        rest = rest.get(end + 1..).unwrap_or(&[]);
    }
    Some(argv)
}

fn basename(s: &str) -> &str {
    Path::new(s)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or(s)
}

fn name_matches(candidate: &str, name: &str) -> bool {
    candidate == name
        || candidate
            .strip_prefix(name)
            .is_some_and(|r| r.starts_with('-') || r.starts_with('.'))
}

const INTERPRETERS: [&str; 7] = ["node", "bun", "deno", "sh", "bash", "zsh", "python3"];

/// Which agent (if any) the process is.
pub fn classify(info: &ProcInfo) -> Option<AgentKind> {
    let exe_base = info
        .exe
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or_default();
    let mut candidates: Vec<&str> = vec![exe_base];
    if let Some(a0) = info.argv.first() {
        candidates.push(basename(a0));
    }
    let mut script_path = None;
    if INTERPRETERS.contains(&exe_base) {
        if let Some(a1) = info.argv.get(1) {
            candidates.push(basename(a1));
            candidates.push(a1);
            script_path = Some(a1.as_str());
        }
    }
    let by_name = |name: &str| candidates.iter().any(|c| name_matches(c, name));
    let by_path = |frag: &str| script_path.is_some_and(|p| p.contains(frag));
    if by_name("claude") || by_path("/@anthropic-ai/claude-code/") {
        Some(AgentKind::Claude)
    } else if by_name("codex") || by_path("/@openai/codex/") {
        Some(AgentKind::Codex)
    } else {
        None
    }
}

/// Right after a pgid appears its leader may not have exec'd yet and still shows the
/// parent's image, so a non-agent result is re-read often for this long.
const SETTLE_WINDOW: Duration = Duration::from_secs(3);
const SETTLE_EVERY: Duration = Duration::from_millis(250);
/// Afterwards a non-agent pgid is still re-read this often: a shell can `exec claude`
/// and keep the same pid and pgid.
const SLOW_EVERY: Duration = Duration::from_secs(2);

#[derive(Debug, Clone, Copy)]
struct Cached {
    pgid: Option<i32>,
    kind: Option<AgentKind>,
    first: Instant,
    last: Instant,
}

type Lookup = Box<dyn FnMut(i32) -> Option<ProcInfo> + Send>;

/// Classifies the foreground process group leader. An agent result is kept while the pgid
/// is unchanged; a non-agent result is re-read periodically (see [`SETTLE_WINDOW`],
/// [`SLOW_EVERY`]).
pub struct AgentProbe {
    cached: Option<Cached>,
    lookup: Lookup,
}

impl std::fmt::Debug for AgentProbe {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AgentProbe")
            .field("cached", &self.cached)
            .finish_non_exhaustive()
    }
}

impl Default for AgentProbe {
    fn default() -> Self {
        Self::new()
    }
}

impl AgentProbe {
    pub fn new() -> Self {
        Self::with_lookup(Box::new(process_info))
    }

    pub(crate) fn with_lookup(lookup: Lookup) -> Self {
        Self {
            cached: None,
            lookup,
        }
    }

    pub fn probe(&mut self, fg_pgid: Option<i32>) -> Option<AgentKind> {
        self.probe_at(fg_pgid, Instant::now())
    }

    pub fn probe_at(&mut self, fg_pgid: Option<i32>, now: Instant) -> Option<AgentKind> {
        let mut first = now;
        if let Some(c) = self.cached {
            if c.pgid == fg_pgid {
                let age = now.saturating_duration_since(c.first);
                let every = if age < SETTLE_WINDOW {
                    SETTLE_EVERY
                } else {
                    SLOW_EVERY
                };
                if c.kind.is_some() || now.saturating_duration_since(c.last) < every {
                    return c.kind;
                }
                first = c.first;
            }
        }
        let kind = fg_pgid
            .and_then(&mut self.lookup)
            .and_then(|info| classify(&info));
        self.cached = Some(Cached {
            pgid: fg_pgid,
            kind,
            first,
            last: now,
        });
        kind
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};

    use super::*;

    fn info(exe: &str, argv: &[&str]) -> ProcInfo {
        ProcInfo {
            pid: 1,
            exe: exe.into(),
            argv: argv.iter().map(|s| s.to_string()).collect(),
        }
    }

    #[test]
    fn classify_table() {
        let cases = [
            (
                info("/Users/x/.local/bin/claude", &["claude"]),
                Some(AgentKind::Claude),
            ),
            (
                info(
                    "/usr/local/bin/node",
                    &[
                        "node",
                        "/usr/lib/node_modules/@anthropic-ai/claude-code/cli.js",
                    ],
                ),
                Some(AgentKind::Claude),
            ),
            (
                info("/opt/codex-aarch64-apple-darwin", &["codex"]),
                Some(AgentKind::Codex),
            ),
            (
                info(
                    "/usr/local/bin/node",
                    &["node", "/x/@openai/codex/bin/codex.js"],
                ),
                Some(AgentKind::Codex),
            ),
            (info("/bin/zsh", &["-zsh"]), None),
            (info("/usr/bin/vim", &["vim", "claude.md"]), None),
            (
                info("/bin/sh", &["/bin/sh", "/tmp/t/claude"]),
                Some(AgentKind::Claude),
            ),
            (
                info("/usr/bin/true", &["claude-code-helper"]),
                Some(AgentKind::Claude),
            ),
        ];
        for (i, want) in cases {
            assert_eq!(classify(&i), want, "{i:?}");
        }
    }

    type Image = Arc<Mutex<(&'static str, &'static str)>>;

    /// Probe whose "process" image (exe, argv0) can change, plus a lookup counter.
    fn fake(image: &Image) -> (AgentProbe, Arc<AtomicUsize>) {
        let count = Arc::new(AtomicUsize::new(0));
        let (img, c) = (image.clone(), count.clone());
        let probe = AgentProbe::with_lookup(Box::new(move |pid| {
            c.fetch_add(1, Ordering::SeqCst);
            let (exe, a0) = *img.lock().unwrap();
            Some(ProcInfo {
                pid,
                exe: exe.into(),
                argv: vec![a0.into()],
            })
        }));
        (probe, count)
    }

    #[test]
    fn probe_caches_by_pgid() {
        let image: Image = Arc::new(Mutex::new(("/bin/zsh", "-zsh")));
        let (mut p, n) = fake(&image);
        let t0 = Instant::now();
        assert_eq!(p.probe_at(Some(7), t0), None);
        assert_eq!(p.probe_at(Some(7), t0 + Duration::from_millis(100)), None);
        assert_eq!(n.load(Ordering::SeqCst), 1);
        p.probe_at(Some(8), t0 + Duration::from_millis(150));
        assert_eq!(n.load(Ordering::SeqCst), 2);
        // An agent result is cached for as long as the pgid stays.
        *image.lock().unwrap() = ("/bin/claude", "claude");
        assert_eq!(
            p.probe_at(Some(9), t0 + Duration::from_secs(1)),
            Some(AgentKind::Claude)
        );
        let before = n.load(Ordering::SeqCst);
        assert_eq!(
            p.probe_at(Some(9), t0 + Duration::from_secs(60)),
            Some(AgentKind::Claude)
        );
        assert_eq!(n.load(Ordering::SeqCst), before);
    }

    #[test]
    fn exec_into_agent_is_detected() {
        let image: Image = Arc::new(Mutex::new(("/bin/zsh", "-zsh")));
        let (mut p, _) = fake(&image);
        let t0 = Instant::now();
        assert_eq!(p.probe_at(Some(7), t0), None);
        // Long after the settle window the shell execs claude: same pid and pgid.
        *image.lock().unwrap() = ("/Users/x/.local/bin/claude", "claude");
        let t1 = t0 + Duration::from_secs(60);
        assert_eq!(p.probe_at(Some(7), t1), Some(AgentKind::Claude));
    }
}
