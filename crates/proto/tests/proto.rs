use std::fs::File;
use std::io::ErrorKind;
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
use twenty2nd_term::{palette, Cell, CommandSpec, Exit, Size};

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
        },
        HandoffMsg::Session {
            info: info(),
            pid: 123,
            state: vec![9; 1000],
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
    let p = Paths::from_env();
    assert_eq!(p.root, PathBuf::from("/tmp/x"));
    assert_eq!(p.socket(), PathBuf::from("/tmp/x/daemon.sock"));
    assert_eq!(p.lock(), PathBuf::from("/tmp/x/daemon.lock"));
    assert_eq!(p.daemon_log(), PathBuf::from("/tmp/x/daemon.log"));
    assert_eq!(p.repos(), PathBuf::from("/tmp/x/repos.json"));
    assert_eq!(p.layout(), PathBuf::from("/tmp/x/layout.json"));

    std::env::remove_var("TWENTY2ND_HOME");
    let p = Paths::from_env();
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
