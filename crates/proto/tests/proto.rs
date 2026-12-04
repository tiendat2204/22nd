use std::fs::File;
use std::io::ErrorKind;
#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Duration;

use twenty2nd_proto::build_id::build_id;
use twenty2nd_proto::frame::{
    decode_payload, encode_frame, read_frame, write_frame, FrameError, MAX_FRAME,
};
use twenty2nd_proto::msg::*;
use twenty2nd_proto::paths::Paths;
use twenty2nd_proto::ScreenUpdate;
use twenty2nd_term::{palette, Cell, CommandSpec, Exit, Match, Size};

/// Serializes tests that read or write process environment variables.
static ENV: Mutex<()> = Mutex::new(());

fn tmp() -> tempfile::TempDir {
    tempfile::Builder::new()
        .prefix("22nd-proto-")
        .tempdir_in("/tmp")
        .expect("tempdir")
}

fn cell(ch: char) -> Cell {
    Cell {
        ch,
        zerowidth: vec!['\u{301}'],
        fg: palette::DEFAULT_FG,
        bg: palette::DEFAULT_BG,
        bold: true,
        italic: false,
        underline: false,
        inverse: false,
        dim: true,
        hidden: false,
        wide: false,
        wide_spacer: false,
    }
}

fn size() -> Size {
    Size { cols: 80, rows: 24 }
}

fn info() -> SessionInfo {
    SessionInfo {
        id: 7,
        tag: "/w/Dự án".into(),
        title: Some("claude".into()),
        size: size(),
        exit: Some(Exit { code: None }),
        status: AgentStatus {
            agent: Some(AgentKind::Codex),
            state: AgentState::Waiting,
            attention: true,
        },
    }
}

fn update() -> ScreenUpdate {
    ScreenUpdate {
        size: size(),
        cursor: (3, 4),
        cursor_visible: true,
        app_cursor: true,
        alt_screen: false,
        bracketed_paste: true,
        display_offset: 12,
        full: false,
        rows: vec![(5, vec![cell('a'), cell('b')])],
        wrapped: (0..24).map(|r| r == 5).collect(),
    }
}

fn client_msgs() -> Vec<ClientMsg> {
    let mut command = CommandSpec::login_shell();
    command.cwd = Some("/tmp/x y".into());
    command.env = vec![("A".into(), "1".into())];
    vec![
        ClientMsg::Hello {
            protocol: PROTOCOL_VERSION,
            build: "0.1.0-1-2".into(),
        },
        ClientMsg::Takeover {
            handoff_version: HANDOFF_VERSION,
            build: "b".into(),
        },
        ClientMsg::Spawn {
            req: 1,
            spec: SpawnSpec {
                command,
                tag: "/w".into(),
            },
            size: size(),
        },
        ClientMsg::List { req: 2 },
        ClientMsg::Attach { session: 1 },
        ClientMsg::Detach { session: 1 },
        ClientMsg::Input {
            session: 1,
            bytes: vec![0, 1, 255],
        },
        ClientMsg::Resize {
            session: 1,
            size: size(),
        },
        ClientMsg::Scroll {
            session: 1,
            lines: -3,
        },
        ClientMsg::Kill { session: 1 },
        ClientMsg::KillReq { req: 4, session: 1 },
    ]
}

fn daemon_msgs() -> Vec<DaemonMsg> {
    vec![
        DaemonMsg::Welcome {
            protocol: PROTOCOL_VERSION,
            build: "b".into(),
            pid: 42,
        },
        DaemonMsg::Spawned { req: 1, session: 9 },
        DaemonMsg::Sessions {
            req: 2,
            sessions: vec![info(), info()],
        },
        DaemonMsg::Screen {
            session: 9,
            update: update(),
        },
        DaemonMsg::Info { info: info() },
        DaemonMsg::Removed { session: 9 },
        DaemonMsg::Epoch {
            epoch: u64::MAX - 7,
        },
        DaemonMsg::Killed { req: 4, session: 9 },
        DaemonMsg::Error {
            req: None,
            message: "protocol mismatch".into(),
        },
        DaemonMsg::Error {
            req: Some(3),
            message: "no such session".into(),
        },
    ]
}

fn handoff_msgs() -> Vec<HandoffMsg> {
    vec![
        HandoffMsg::Begin {
            handoff_version: HANDOFF_VERSION,
            old_pid: 1,
            next_id: 10,
            count: 2,
            epoch: u64::MAX,
        },
        HandoffMsg::Session {
            info: info(),
            pid: 123,
            state: vec![9; 1000],
            leader_group_owned: true,
        },
        HandoffMsg::End,
        HandoffMsg::Adopted { ids: vec![1, 2] },
        HandoffMsg::Refused {
            reason: "handoff version 99".into(),
        },
    ]
}

fn round_trip<T>(msgs: Vec<T>)
where
    T: serde::Serialize + serde::de::DeserializeOwned + PartialEq + std::fmt::Debug,
{
    for msg in msgs {
        let mut buf = Vec::new();
        write_frame(&mut buf, &msg).expect("write");
        assert_eq!(buf, encode_frame(&msg).expect("encode"));
        let len = u32::from_le_bytes(buf[..4].try_into().unwrap()) as usize;
        assert_eq!(len, buf.len() - 4);
        assert_eq!(decode_payload::<T>(&buf[4..]).expect("decode"), msg);
        let back: T = read_frame(&mut buf.as_slice(), MAX_FRAME).expect("read");
        assert_eq!(back, msg);
    }
}

#[test]
fn frame_round_trip() {
    round_trip(client_msgs());
    round_trip(daemon_msgs());
    round_trip(handoff_msgs());
}

#[test]
fn two_frames_back_to_back() {
    let mut buf = Vec::new();
    write_frame(&mut buf, &ClientMsg::List { req: 1 }).unwrap();
    write_frame(&mut buf, &ClientMsg::Kill { session: 2 }).unwrap();
    let mut r = buf.as_slice();
    assert_eq!(
        read_frame::<ClientMsg>(&mut r, MAX_FRAME).unwrap(),
        ClientMsg::List { req: 1 }
    );
    assert_eq!(
        read_frame::<ClientMsg>(&mut r, MAX_FRAME).unwrap(),
        ClientMsg::Kill { session: 2 }
    );
    assert!(matches!(
        read_frame::<ClientMsg>(&mut r, MAX_FRAME),
        Err(FrameError::Closed)
    ));
}

#[test]
fn eof_at_boundary_is_closed() {
    let mut empty: &[u8] = &[];
    assert!(matches!(
        read_frame::<ClientMsg>(&mut empty, MAX_FRAME),
        Err(FrameError::Closed)
    ));
    let mut partial: &[u8] = &[1, 0];
    match read_frame::<ClientMsg>(&mut partial, MAX_FRAME) {
        Err(FrameError::Io(e)) => assert_eq!(e.kind(), ErrorKind::UnexpectedEof),
        other => panic!("expected Io(UnexpectedEof), got {other:?}"),
    }
}

#[test]
fn frame_too_large_is_error() {
    // Only the header: reading must fail before trying to allocate or read the payload.
    let header = (MAX_FRAME + 1).to_le_bytes();
    let mut r: &[u8] = &header;
    assert!(matches!(
        read_frame::<ClientMsg>(&mut r, MAX_FRAME),
        Err(FrameError::TooLarge(n)) if n == MAX_FRAME + 1
    ));
}

#[test]
fn paths_respect_env() {
    let _guard = ENV.lock().unwrap_or_else(|e| e.into_inner());
    let saved = std::env::var_os("TWENTY2ND_HOME");

    std::env::set_var("TWENTY2ND_HOME", "/tmp/x");
    let p = Paths::from_env().unwrap();
    assert_eq!(p.root, PathBuf::from("/tmp/x"));
    assert_eq!(p.socket(), PathBuf::from("/tmp/x/daemon.sock"));
    assert_eq!(p.lock(), PathBuf::from("/tmp/x/daemon.lock"));
    assert_eq!(p.daemon_log(), PathBuf::from("/tmp/x/daemon.log"));
    assert_eq!(p.repos(), PathBuf::from("/tmp/x/repos.json"));
    assert_eq!(p.layout(), PathBuf::from("/tmp/x/layout.json"));

    std::env::remove_var("TWENTY2ND_HOME");
    let p = Paths::from_env().unwrap();
    assert!(
        p.socket()
            .ends_with("Library/Application Support/22nd/daemon.sock"),
        "{:?}",
        p.socket()
    );

    if let Some(v) = saved {
        std::env::set_var("TWENTY2ND_HOME", v);
    }
}

#[test]
fn paths_without_home_is_an_error_not_a_system_path() {
    let _guard = ENV.lock().unwrap_or_else(|e| e.into_inner());
    let saved_t = std::env::var_os("TWENTY2ND_HOME");
    let saved_h = std::env::var_os("HOME");
    std::env::remove_var("TWENTY2ND_HOME");
    for unset in [true, false] {
        if unset {
            std::env::remove_var("HOME");
        } else {
            std::env::set_var("HOME", "");
        }
        assert!(Paths::from_env().is_err(), "HOME unset={unset}");
    }
    if let Some(v) = saved_t {
        std::env::set_var("TWENTY2ND_HOME", v);
    }
    if let Some(v) = saved_h {
        std::env::set_var("HOME", v);
    }
}

#[cfg(unix)]
#[test]
fn ensure_creates_private_dir() {
    let dir = tmp();
    let p = Paths {
        root: dir.path().join("nested").join("22nd"),
    };
    p.ensure().expect("ensure");
    let mode = std::fs::metadata(&p.root).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o700);
    // Idempotent, and tightens an existing looser dir.
    std::fs::set_permissions(&p.root, std::fs::Permissions::from_mode(0o755)).unwrap();
    p.ensure().expect("ensure again");
    let mode = std::fs::metadata(&p.root).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o700);
}

#[test]
fn build_id_changes_with_mtime() {
    let dir = tmp();
    let exe = dir.path().join("22nd-daemon");
    std::fs::write(&exe, b"binary").unwrap();
    let a = build_id(&exe).expect("id");
    assert!(a.contains(env!("CARGO_PKG_VERSION")), "{a}");

    let f = File::options().write(true).open(&exe).unwrap();
    let mtime = f.metadata().unwrap().modified().unwrap();
    f.set_modified(mtime + Duration::from_secs(60)).unwrap();
    drop(f);
    let b = build_id(&exe).expect("id");
    assert_ne!(a, b);
    assert!(build_id(&dir.path().join("missing")).is_err());
}

/// Postcard encodes enum variants by index and struct fields by position: these bytes must
/// never change without bumping `PROTOCOL_VERSION` / `HANDOFF_VERSION`.
#[test]
fn wire_layout_is_pinned() {
    assert_eq!(PROTOCOL_VERSION, 5);
    // Appended in 5: ClientMsg variants 12 and 13, DaemonMsg variant 10.
    assert_eq!(
        payload(&ClientMsg::Search {
            req: 2,
            session: 300,
            query: "x".into(),
            case_sensitive: true
        }),
        vec![12, 2, 0xac, 0x02, 1, b'x', 1]
    );
    assert_eq!(
        payload(&ClientMsg::ScrollTo {
            session: 300,
            line: -1
        }),
        vec![13, 0xac, 0x02, 1]
    );
    assert_eq!(
        payload(&DaemonMsg::Matches {
            req: 2,
            session: 300,
            matches: vec![Match {
                line: -1,
                col_start: 3,
                col_end: 5,
                end_line: 0
            }],
            history: 300
        }),
        vec![10, 2, 0xac, 0x02, 1, 1, 3, 5, 0, 0xac, 0x02]
    );
    // Appended in 4: ClientMsg variant 11, DaemonMsg variant 9.
    assert_eq!(
        payload(&ClientMsg::Detail {
            req: 2,
            session: 300
        }),
        vec![11, 2, 0xac, 0x02]
    );
    assert_eq!(
        payload(&DaemonMsg::Detail {
            req: 2,
            detail: Some(SessionDetail {
                fg_pid: 300,
                fg_name: "x".into(),
                fg_started_unix: 300
            })
        }),
        vec![9, 2, 1, 0xd8, 0x04, 1, b'x', 0xac, 0x02]
    );
    assert_eq!(
        payload(&DaemonMsg::Detail {
            req: 2,
            detail: None
        }),
        vec![9, 2, 0]
    );
    // Appended in 3: ClientMsg variant 10, DaemonMsg variant 8.
    assert_eq!(
        payload(&ClientMsg::KillReq {
            req: 2,
            session: 300
        }),
        vec![10, 2, 0xac, 0x02]
    );
    assert_eq!(
        payload(&DaemonMsg::Killed {
            req: 2,
            session: 300
        }),
        vec![8, 2, 0xac, 0x02]
    );
    assert_eq!(
        payload(&DaemonMsg::Epoch { epoch: 300 }),
        vec![7, 0xac, 0x02]
    );
    assert_eq!(
        payload(&ClientMsg::Hello {
            protocol: 1,
            build: "b".into()
        }),
        vec![0, 1, 1, b'b']
    );
    assert_eq!(
        payload(&ClientMsg::Takeover {
            handoff_version: 1,
            build: "b".into()
        }),
        vec![1, 1, 1, b'b']
    );
    assert_eq!(
        payload(&DaemonMsg::Welcome {
            protocol: 1,
            build: "b".into(),
            pid: 300
        }),
        vec![0, 1, 1, b'b', 0xac, 0x02]
    );
    assert_eq!(
        payload(&DaemonMsg::Error {
            req: None,
            message: "x".into()
        }),
        vec![6, 0, 1, b'x']
    );
    assert_eq!(
        payload(&DaemonMsg::Error {
            req: Some(2),
            message: "x".into()
        }),
        vec![6, 1, 2, 1, b'x']
    );
    assert_eq!(
        payload(&HandoffMsg::Refused { reason: "x".into() }),
        vec![4, 1, b'x']
    );
    assert_eq!(HANDOFF_VERSION, 3);
    assert_eq!(
        payload(&HandoffMsg::Begin {
            handoff_version: 3,
            old_pid: 300,
            next_id: 3,
            count: 1,
            epoch: 300,
        }),
        vec![0, 3, 0xac, 0x02, 3, 1, 0xac, 0x02]
    );
}

fn payload<T: serde::Serialize>(msg: &T) -> Vec<u8> {
    encode_frame(msg).unwrap()[4..].to_vec()
}

#[test]
fn trailing_bytes_rejected() {
    let mut payload = encode_frame(&ClientMsg::List { req: 1 }).unwrap()[4..].to_vec();
    payload.push(0);
    assert!(matches!(
        decode_payload::<ClientMsg>(&payload),
        Err(FrameError::Decode(_))
    ));
    let mut frame = (payload.len() as u32).to_le_bytes().to_vec();
    frame.extend_from_slice(&payload);
    assert!(matches!(
        read_frame::<ClientMsg>(&mut frame.as_slice(), MAX_FRAME),
        Err(FrameError::Decode(_))
    ));
}

#[test]
fn debug_never_shows_input_bytes() {
    let msg = ClientMsg::Input {
        session: 3,
        bytes: b"hunter2-secret".to_vec(),
    };
    let s = format!("{msg:?} {msg:#?}");
    assert!(!s.contains("hunter2"), "{s}");
    assert!(!s.contains("104"), "byte values leaked: {s}"); // 'h' as a number
    assert!(s.contains("14"), "length missing: {s}");
    assert!(s.contains("Input"), "{s}");
}

#[test]
fn debug_never_shows_env_values_or_args() {
    let command = CommandSpec {
        program: "/opt/bin/claude".into(),
        args: vec!["--api-key".into(), "sk-ARGSECRET".into()],
        cwd: None,
        env: vec![("ANTHROPIC_API_KEY".into(), "sk-ENVSECRET".into())],
        env_remove: vec!["CLAUDECODE".into()],
    };
    let spec = SpawnSpec {
        command: command.clone(),
        tag: "/w".into(),
    };
    let msg = ClientMsg::Spawn {
        req: 1,
        spec: spec.clone(),
        size: size(),
    };
    for s in [
        format!("{command:?}"),
        format!("{spec:?}"),
        format!("{msg:?}"),
        format!("{msg:#?}"),
    ] {
        assert!(!s.contains("SECRET"), "{s}");
        assert!(!s.contains("--api-key"), "{s}");
        assert!(!s.contains("/opt/bin"), "{s}");
        assert!(s.contains("claude"), "{s}");
        assert!(s.contains("ANTHROPIC_API_KEY"), "{s}");
    }
}
