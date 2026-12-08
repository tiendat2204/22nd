use std::fs::File;
use std::io::ErrorKind;
#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::time::Duration;

use twenty2nd_proto::build_id::build_id;
use twenty2nd_proto::frame::{
    decode_payload, encode_frame, read_frame, write_frame, FrameError, MAX_FRAME,
};
use twenty2nd_proto::msg::*;
use twenty2nd_proto::paths::Paths;
use twenty2nd_proto::{ResumeId, ResumeRef, ScreenUpdate};
use twenty2nd_term::{palette, Cell, CommandSpec, Exit, Match, Size};

fn tmp() -> tempfile::TempDir {
    // macOS keeps `/tmp` (short paths); Windows has no `/tmp`, so its temp dir.
    let root = if cfg!(windows) {
        std::env::temp_dir()
    } else {
        PathBuf::from("/tmp")
    };
    tempfile::Builder::new()
        .prefix("22nd-proto-")
        .tempdir_in(root)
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
        scrolled: 300,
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
        ClientMsg::ScrollTo {
            session: 1,
            line: -3,
            history: u32::MAX,
        },
        ClientMsg::Park {
            req: 5,
            session: 1,
            ttl_secs: 30,
        },
        ClientMsg::Unpark { req: 6, session: 1 },
        ClientMsg::JumpPrompt {
            session: 1,
            dir: -1,
        },
        ClientMsg::HookReport {
            token: HookToken::from_bytes([0xa5; 16]),
            report: HookReportBody::new("state=working:app=claude").unwrap(),
        },
        ClientMsg::ListParked {
            req: 7,
            tag: "/w".into(),
        },
        ClientMsg::ListTagged {
            req: 7,
            tag: "/w".into(),
        },
    ]
}

fn report() -> SessionReport {
    SessionReport {
        program: Some(ProgramView {
            state: ProgramState::Blocked,
            kind: Some(BlockKind::Permission),
            progress: Some(40),
            app: Some("x".into()),
            title: None,
            msg: Some("y".into()),
        }),
        cwd: Some("/".into()),
    }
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
        DaemonMsg::Report {
            session: 9,
            report: report(),
        },
        DaemonMsg::Report {
            session: 9,
            report: SessionReport::default(),
        },
        DaemonMsg::Notice {
            session: 9,
            notice: TermNotice {
                title: Some("Dự án".into()),
                body: "done".into(),
            },
        },
        DaemonMsg::Parked { req: 5, session: 9 },
        DaemonMsg::Unparked { req: 6, session: 9 },
        DaemonMsg::Ports {
            session: 9,
            ports: vec![80, 5173, u16::MAX],
        },
        DaemonMsg::Ports {
            session: 9,
            ports: Vec::new(),
        },
        DaemonMsg::Resume {
            session: 9,
            resume: Some(ResumeRef {
                agent: AgentKind::Claude,
                id: ResumeId::parse(RESUME_ID).unwrap(),
            }),
        },
        DaemonMsg::Resume {
            session: 9,
            resume: None,
        },
        DaemonMsg::ParkedList {
            req: 7,
            ids: vec![1, 9],
        },
        DaemonMsg::TaggedList {
            req: 7,
            ids: vec![1, 9],
        },
        DaemonMsg::TaggedList {
            req: 8,
            ids: Vec::new(),
        },
    ]
}

const RESUME_ID: &str = "3f2a9c1e-7b4d-4e8a-9c0f-1a2b3c4d5e6f";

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

/// F6 fix 1: a frame whose payload does not decode (a variant appended after this build) is a
/// `Decode` error read whole: the next frame still reads. `read_payload` hands back the bytes.
#[test]
fn undecodable_frame_leaves_the_stream_framed() {
    let unknown: &[u8] = &[200, 1, 7, 7, 7];
    let mut buf = encode_frame(&DaemonMsg::Removed { session: 3 }).unwrap();
    buf.extend((unknown.len() as u32).to_le_bytes());
    buf.extend(unknown);
    buf.extend(encode_frame(&DaemonMsg::Removed { session: 4 }).unwrap());
    buf.extend(encode_frame(&DaemonMsg::Removed { session: 5 }).unwrap());
    let mut r = buf.as_slice();
    let first: DaemonMsg = read_frame(&mut r, MAX_FRAME).unwrap();
    assert_eq!(first, DaemonMsg::Removed { session: 3 });
    assert!(matches!(
        read_frame::<DaemonMsg>(&mut r, MAX_FRAME),
        Err(FrameError::Decode(_))
    ));
    let next: DaemonMsg = read_frame(&mut r, MAX_FRAME).unwrap();
    assert_eq!(next, DaemonMsg::Removed { session: 4 });
    let raw = twenty2nd_proto::frame::read_payload(&mut r, MAX_FRAME).unwrap();
    assert_eq!(
        decode_payload::<DaemonMsg>(&raw).unwrap(),
        DaemonMsg::Removed { session: 5 }
    );
    assert!(matches!(
        twenty2nd_proto::frame::read_payload(&mut r, MAX_FRAME),
        Err(FrameError::Closed)
    ));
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
fn paths_join_under_root() {
    let p = Paths {
        root: PathBuf::from("/tmp/x"),
    };
    assert_eq!(p.socket(), PathBuf::from("/tmp/x/daemon.sock"));
    assert_eq!(p.lock(), PathBuf::from("/tmp/x/daemon.lock"));
    assert_eq!(p.daemon_log(), PathBuf::from("/tmp/x/daemon.log"));
    assert_eq!(p.repos(), PathBuf::from("/tmp/x/repos.json"));
    assert_eq!(p.layout(), PathBuf::from("/tmp/x/layout.json"));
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
    assert_eq!(PROTOCOL_VERSION, 7);
    // Appended in 7: ClientMsg variants 14–17, DaemonMsg variants 11–15.
    assert_eq!(
        payload(&ClientMsg::Park {
            req: 2,
            session: 300,
            ttl_secs: 300
        }),
        vec![14, 2, 0xac, 0x02, 0xac, 0x02]
    );
    assert_eq!(
        payload(&ClientMsg::Unpark {
            req: 2,
            session: 300
        }),
        vec![15, 2, 0xac, 0x02]
    );
    assert_eq!(
        payload(&ClientMsg::JumpPrompt {
            session: 300,
            dir: -1
        }),
        vec![16, 0xac, 0x02, 0xff]
    );
    // ClientMsg variant 17: 16 raw token bytes (no length), then a postcard string.
    let mut token = [0u8; 16];
    for (i, b) in token.iter_mut().enumerate() {
        *b = i as u8;
    }
    let mut want = vec![17];
    want.extend(0u8..16);
    want.extend([3, b'x', b'=', b'y']);
    assert_eq!(
        payload(&ClientMsg::HookReport {
            token: HookToken::from_bytes(token),
            report: HookReportBody::new("x=y").unwrap(),
        }),
        want
    );
    assert_eq!(
        payload(&DaemonMsg::Report {
            session: 300,
            report: report()
        }),
        vec![11, 0xac, 0x02, 1, 3, 1, 0, 1, 40, 1, 1, b'x', 0, 1, 1, b'y', 1, 1, b'/']
    );
    assert_eq!(
        payload(&DaemonMsg::Report {
            session: 300,
            report: SessionReport::default()
        }),
        vec![11, 0xac, 0x02, 0, 0]
    );
    assert_eq!(
        payload(&DaemonMsg::Notice {
            session: 300,
            notice: TermNotice {
                title: Some("t".into()),
                body: "b".into()
            }
        }),
        vec![12, 0xac, 0x02, 1, 1, b't', 1, b'b']
    );
    assert_eq!(
        payload(&DaemonMsg::Parked {
            req: 2,
            session: 300
        }),
        vec![13, 2, 0xac, 0x02]
    );
    assert_eq!(
        payload(&DaemonMsg::Unparked {
            req: 2,
            session: 300
        }),
        vec![14, 2, 0xac, 0x02]
    );
    // Appended in 7 by F6 (ports chip): DaemonMsg variant 15, ports as postcard varints.
    assert_eq!(
        payload(&DaemonMsg::Ports {
            session: 300,
            ports: vec![80, 5173]
        }),
        vec![15, 0xac, 0x02, 2, 80, 0xb5, 0x28]
    );
    assert_eq!(
        payload(&DaemonMsg::Ports {
            session: 300,
            ports: Vec::new()
        }),
        vec![15, 0xac, 0x02, 0]
    );
    // Appended in 7 (F1): DaemonMsg variant 16, an optional agent and a postcard string.
    let mut want = vec![16, 0xac, 0x02, 1, 1, 36];
    want.extend_from_slice(RESUME_ID.as_bytes());
    assert_eq!(
        payload(&DaemonMsg::Resume {
            session: 300,
            resume: Some(ResumeRef {
                agent: AgentKind::Codex,
                id: ResumeId::parse(RESUME_ID).unwrap(),
            }),
        }),
        want
    );
    assert_eq!(
        payload(&DaemonMsg::Resume {
            session: 300,
            resume: None
        }),
        vec![16, 0xac, 0x02, 0]
    );
    // Appended in 7, legacy (parked sessions only, dev builds of one day): ClientMsg variant
    // 18 (req, then the tag as a postcard string) and DaemonMsg variant 17 (req, then the ids
    // as varints). These bytes are what those builds sent and answered.
    assert_eq!(
        payload(&ClientMsg::ListParked {
            req: 7,
            tag: "/w".into(),
        }),
        vec![18, 7, 2, b'/', b'w']
    );
    assert_eq!(
        payload(&DaemonMsg::ParkedList {
            req: 7,
            ids: vec![1, 300],
        }),
        vec![17, 7, 2, 1, 0xac, 0x02]
    );
    // Appended in 7 (every session of a worktree being deleted), with new codes so no build
    // takes a parked-only answer for the full list: ClientMsg variant 19, DaemonMsg 18.
    assert_eq!(
        payload(&ClientMsg::ListTagged {
            req: 7,
            tag: "/w".into(),
        }),
        vec![19, 7, 2, b'/', b'w']
    );
    assert_eq!(
        payload(&DaemonMsg::TaggedList {
            req: 7,
            ids: vec![1, 300],
        }),
        vec![18, 7, 2, 1, 0xac, 0x02]
    );
    // Every state and kind keeps its index.
    for (i, state) in [
        ProgramState::Idle,
        ProgramState::Working,
        ProgramState::Done,
        ProgramState::Blocked,
        ProgramState::Error,
    ]
    .into_iter()
    .enumerate()
    {
        assert_eq!(payload(&state), vec![i as u8]);
    }
    for (i, kind) in [BlockKind::Permission, BlockKind::Question, BlockKind::Auth]
        .into_iter()
        .enumerate()
    {
        assert_eq!(payload(&kind), vec![i as u8]);
    }
    // 6: `ScreenUpdate::scrolled` appended (last field), `ScrollTo::history` appended.
    assert_eq!(
        payload(&DaemonMsg::Screen {
            session: 300,
            update: ScreenUpdate {
                size: Size { cols: 2, rows: 1 },
                cursor: (1, 0),
                cursor_visible: true,
                app_cursor: false,
                alt_screen: false,
                bracketed_paste: true,
                display_offset: 3,
                full: false,
                rows: Vec::new(),
                wrapped: vec![true],
                scrolled: 300,
            }
        }),
        vec![3, 0xac, 0x02, 2, 1, 1, 0, 1, 0, 0, 1, 3, 0, 0, 1, 1, 0xac, 0x02]
    );
    assert_eq!(
        payload(&ClientMsg::ScrollTo {
            session: 300,
            line: -1,
            history: 300
        }),
        vec![13, 0xac, 0x02, 1, 0xac, 0x02]
    );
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
    assert_eq!(HANDOFF_VERSION, 4);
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

/// Protocol 7 only appends: every older variant keeps its index, the new ones follow.
#[test]
fn new_variants_are_appended() {
    let index = |bytes: Vec<u8>| bytes[0];
    assert_eq!(
        index(payload(&ClientMsg::ScrollTo {
            session: 1,
            line: 0,
            history: 0
        })),
        13
    );
    assert_eq!(
        index(payload(&ClientMsg::Park {
            req: 1,
            session: 1,
            ttl_secs: 1
        })),
        14
    );
    assert_eq!(
        index(payload(&ClientMsg::Unpark { req: 1, session: 1 })),
        15
    );
    assert_eq!(
        index(payload(&ClientMsg::JumpPrompt { session: 1, dir: 1 })),
        16
    );
    assert_eq!(
        index(payload(&ClientMsg::HookReport {
            token: HookToken::from_bytes([0; 16]),
            report: HookReportBody::new("").unwrap(),
        })),
        17
    );
    assert_eq!(
        index(payload(&DaemonMsg::Matches {
            req: 1,
            session: 1,
            matches: Vec::new(),
            history: 0
        })),
        10
    );
    assert_eq!(
        index(payload(&DaemonMsg::Report {
            session: 1,
            report: SessionReport::default()
        })),
        11
    );
    assert_eq!(
        index(payload(&DaemonMsg::Notice {
            session: 1,
            notice: TermNotice {
                title: None,
                body: String::new()
            }
        })),
        12
    );
    assert_eq!(
        index(payload(&DaemonMsg::Parked { req: 1, session: 1 })),
        13
    );
    assert_eq!(
        index(payload(&DaemonMsg::Unparked { req: 1, session: 1 })),
        14
    );
    assert_eq!(
        index(payload(&DaemonMsg::Ports {
            session: 1,
            ports: Vec::new()
        })),
        15
    );
    assert_eq!(
        index(payload(&DaemonMsg::Resume {
            session: 1,
            resume: None
        })),
        16
    );
    assert_eq!(
        index(payload(&ClientMsg::ListParked {
            req: 1,
            tag: String::new()
        })),
        18
    );
    assert_eq!(
        index(payload(&ClientMsg::ListTagged {
            req: 1,
            tag: String::new()
        })),
        19
    );
    // The last known variant: `CLIENT_MSG_VARIANTS` follows it.
    assert_eq!(twenty2nd_proto::CLIENT_MSG_VARIANTS, 20);
    assert_eq!(
        index(payload(&DaemonMsg::ParkedList {
            req: 1,
            ids: Vec::new()
        })),
        17
    );
    assert_eq!(
        index(payload(&DaemonMsg::TaggedList {
            req: 1,
            ids: Vec::new()
        })),
        18
    );
}

/// A protocol-7 client meets an older daemon (or the reverse) only through `Hello` / `Welcome`
/// / `Error` and the takeover. Handoff 4 changed only the state bytes (the engine-tagged
/// envelope); a version 4 daemon still serves and takes 3.
#[test]
fn protocol_is_7_handoff_is_4() {
    assert_eq!(PROTOCOL_VERSION, 7);
    assert_eq!(HANDOFF_VERSION, 4);
}

#[test]
fn debug_redacts_report_text() {
    let mut r = report();
    if let Some(p) = r.program.as_mut() {
        p.msg = Some("secret".into());
        p.title = Some("secret".into());
    }
    let report = DaemonMsg::Report {
        session: 3,
        report: r,
    };
    let notice = DaemonMsg::Notice {
        session: 3,
        notice: TermNotice {
            title: Some("secret".into()),
            body: "secret".into(),
        },
    };
    for s in [
        format!("{report:?}"),
        format!("{report:#?}"),
        format!("{notice:?}"),
        format!("{notice:#?}"),
    ] {
        assert!(!s.contains("secret"), "{s}");
        assert!(s.contains("6 bytes"), "length missing: {s}");
    }
}

/// A `HookReport` whose report is over `MAX_HOOK_REPORT` bytes does not decode, even inside
/// a frame that is within `MAX_FRAME`; one at the cap does.
#[test]
fn oversized_hook_report_is_rejected() {
    use twenty2nd_proto::hook::MAX_HOOK_REPORT;
    let frame_with = |len: usize| {
        // Build the payload by hand: `HookReportBody::new` refuses an oversized body.
        let mut p = vec![17];
        p.extend([9u8; 16]);
        let mut n = len;
        while n >= 0x80 {
            p.push((n as u8) | 0x80);
            n >>= 7;
        }
        p.push(n as u8);
        p.extend(std::iter::repeat_n(b'a', len));
        p
    };
    let ok = decode_payload::<ClientMsg>(&frame_with(MAX_HOOK_REPORT)).expect("at the cap");
    match ok {
        ClientMsg::HookReport { report, .. } => assert_eq!(report.len(), MAX_HOOK_REPORT),
        other => panic!("{other:?}"),
    }
    assert!(matches!(
        decode_payload::<ClientMsg>(&frame_with(MAX_HOOK_REPORT + 1)),
        Err(FrameError::Decode(_))
    ));
    let big = frame_with(MAX_HOOK_REPORT + 1);
    let mut framed = (big.len() as u32).to_le_bytes().to_vec();
    framed.extend(big);
    assert!(matches!(
        read_frame::<ClientMsg>(&mut framed.as_slice(), MAX_FRAME),
        Err(FrameError::Decode(_))
    ));
}

#[test]
fn debug_redacts_hook_token() {
    let token = HookToken::from_hex("deadbeefdeadbeefdeadbeefdeadbeef").unwrap();
    let msg = ClientMsg::HookReport {
        token,
        report: HookReportBody::new("state=blocked:msg=c2VjcmV0").unwrap(),
    };
    for s in [format!("{msg:?}"), format!("{msg:#?}")] {
        assert!(!s.contains("dead"), "{s}");
        assert!(!s.contains("222"), "token bytes leaked: {s}"); // 0xde
        assert!(!s.contains("blocked"), "{s}");
        assert!(!s.contains("c2VjcmV0"), "{s}");
        assert!(s.contains("26 bytes"), "length missing: {s}");
        assert!(s.contains("HookReport"), "{s}");
    }
}

/// The req-first rule (module docs): every `ClientMsg` from index 18 on carries its `req` as
/// the varint right after the variant index, so an older daemon can answer it with
/// `Error { req }`. The match is exhaustive: a new variant does not compile until it is listed
/// here with its index and req, and the highest index + 1 must be `CLIENT_MSG_VARIANTS`.
#[test]
fn appended_client_msgs_carry_req_first() {
    use twenty2nd_proto::CLIENT_MSG_VARIANTS;
    // (index, req) by variant.
    let expected = |m: &ClientMsg| -> (u32, Option<u32>) {
        match m {
            ClientMsg::Hello { .. } => (0, None),
            ClientMsg::Takeover { .. } => (1, None),
            ClientMsg::Spawn { req, .. } => (2, Some(*req)),
            ClientMsg::List { req } => (3, Some(*req)),
            ClientMsg::Attach { .. } => (4, None),
            ClientMsg::Detach { .. } => (5, None),
            ClientMsg::Input { .. } => (6, None),
            ClientMsg::Resize { .. } => (7, None),
            ClientMsg::Scroll { .. } => (8, None),
            ClientMsg::Kill { .. } => (9, None),
            ClientMsg::KillReq { req, .. } => (10, Some(*req)),
            ClientMsg::Detail { req, .. } => (11, Some(*req)),
            ClientMsg::Search { req, .. } => (12, Some(*req)),
            ClientMsg::ScrollTo { .. } => (13, None),
            ClientMsg::Park { req, .. } => (14, Some(*req)),
            ClientMsg::Unpark { req, .. } => (15, Some(*req)),
            ClientMsg::JumpPrompt { .. } => (16, None),
            ClientMsg::HookReport { .. } => (17, None),
            ClientMsg::ListParked { req, .. } => (18, Some(*req)),
            ClientMsg::ListTagged { req, .. } => (19, Some(*req)),
        }
    };
    let mut msgs = client_msgs();
    msgs.push(ClientMsg::Detail {
        req: 300,
        session: 1,
    });
    msgs.push(ClientMsg::Search {
        req: 301,
        session: 1,
        query: "q".into(),
        case_sensitive: true,
    });
    msgs.push(ClientMsg::ListTagged {
        req: 70_000,
        tag: "/r/x".into(),
    });
    let mut seen = std::collections::BTreeSet::new();
    for m in &msgs {
        let (index, req) = expected(m);
        let bytes = payload(m);
        let (got_index, _) = postcard::take_from_bytes::<u32>(&bytes).unwrap();
        assert_eq!(got_index, index, "{m:?}");
        seen.insert(index);
        if index >= 18 {
            let req = req.unwrap_or_else(|| panic!("variant {index} has no req: {m:?}"));
            let ((_, second), _) = postcard::take_from_bytes::<(u32, u32)>(&bytes).unwrap();
            assert_eq!(second, req, "req is not first: {m:?}");
            assert_eq!(twenty2nd_proto::unknown_request_id(&bytes), None, "known");
        }
    }
    let highest = *seen.last().unwrap();
    assert_eq!(highest + 1, CLIENT_MSG_VARIANTS);
    assert_eq!(
        seen.len() as u32,
        CLIENT_MSG_VARIANTS,
        "every variant has a sample"
    );
}

/// A client frame this build cannot decode: a variant appended later (index 20 and up) gives
/// its leading `req`; a known variant with broken fields, or garbage, gives none.
#[test]
fn unknown_request_id_only_for_appended_variants() {
    use twenty2nd_proto::unknown_request_id;
    // Variant 20, req 42, then fields this build does not know.
    assert_eq!(unknown_request_id(&[20, 42, 1, 2, 3]), Some(42));
    // Variant 200 (varint 0xc8 0x01), req 300 (0xac 0x02).
    assert_eq!(unknown_request_id(&[0xc8, 0x01, 0xac, 0x02]), Some(300));
    // A known variant (List, 3) whose fields did not decode: no req to trust.
    assert_eq!(unknown_request_id(&[3, 0xff]), None);
    assert_eq!(unknown_request_id(&[18, 7]), None);
    assert_eq!(unknown_request_id(&[19, 7]), None);
    assert_eq!(unknown_request_id(&[]), None);
    assert_eq!(
        unknown_request_id(&[0xff, 0xff, 0xff, 0xff, 0xff, 0xff]),
        None
    );
    // Every variant this build has is known.
    let last = payload(&ClientMsg::ListTagged {
        req: 9,
        tag: "/w".into(),
    });
    assert_eq!(unknown_request_id(&last), None);
}
