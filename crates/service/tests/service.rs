//! The service's refusals and its one allowed path through a plan, a token
//! and a run, in a pretend home inside a test folder. The peer identities
//! here are made up: reading a real one from the kernel is the transport's
//! work, listed in the project state as not testable without a signature.

use std::fs::{self, File};
use std::io::{Cursor, Read, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime};

use base::{
    Action, EnvMap, Evidence, Match, OsKind, Rule, Settings, host_os, places, user_environment,
};
use serde_json::{Value, json};
use service::{
    MAX_FRAME, MAX_REQUESTS, PeerIdentity, PeerRefusal, Policy, Service, Session, Signer,
    read_frame, serve, write_frame,
};

const TEAM: &str = "TEAMEXAMPLE";
const APP: &str = "com.example.app";

struct Home {
    root: PathBuf,
}

impl Home {
    fn create() -> Self {
        static TICK: AtomicU64 = AtomicU64::new(0);
        let base = std::env::var_os("CARGO_TARGET_TMPDIR")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        let root = base.join(format!(
            "arkwren-service-{}-{}",
            std::process::id(),
            TICK.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).expect("home");
        let root = fs::canonicalize(&root).expect("canonical");
        let text = root.to_str().expect("utf-8");
        Self {
            root: PathBuf::from(text.strip_prefix(r"\\?\").unwrap_or(text)),
        }
    }

    fn old_file(&self, relative: &str) -> PathBuf {
        let path = relative
            .split('/')
            .fold(self.root.clone(), |path, part| path.join(part));
        fs::create_dir_all(path.parent().expect("parent")).expect("folders");
        let mut file = File::create(&path).expect("create");
        file.write_all(b"old cache").expect("write");
        file.set_modified(SystemTime::now() - Duration::from_secs(10 * 86_400))
            .expect("mtime");
        path
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn rule(id: &str, root: &str) -> Rule {
    Rule {
        schema: None,
        schema_version: 1,
        id: id.to_string(),
        revision: 1,
        platform: match host_os() {
            OsKind::Macos => "darwin",
            OsKind::Linux => "linux",
            OsKind::Windows => "win32",
        }
        .to_string(),
        category: "system".to_string(),
        risk: "regenerable".to_string(),
        preselected: false,
        restorable: true,
        roots: vec![root.to_string()],
        match_kind: Match::Children { min_age_days: 1 },
        action: Action::Trash,
        evidence: Evidence {
            status: "candidate".to_string(),
            rationale: "Test rule, not verified.".to_string(),
            references: Vec::new(),
        },
        origin: "test".to_string(),
        origin_commit: None,
        requires_closed: Vec::new(),
    }
}

/// A service whose whole scope is one rule on a cache folder of the
/// pretend home, and the file that rule finds.
fn service(home: &Home) -> (Service, PathBuf) {
    let text = home.root.display().to_string();
    let mut raw = EnvMap::new();
    raw.set("HOME", text.clone());
    let (template, relative) = match host_os() {
        OsKind::Macos => (
            "${HOME}/Library/Caches/com.example.service",
            "Library/Caches/com.example.service",
        ),
        OsKind::Linux => {
            raw.set("XDG_CACHE_HOME", format!("{text}/.cache"));
            (
                "${XDG_CACHE_HOME}/com.example.service",
                ".cache/com.example.service",
            )
        }
        OsKind::Windows => {
            raw.set("LOCALAPPDATA", format!(r"{text}\AppData\Local"));
            raw.set("APPDATA", format!(r"{text}\AppData\Roaming"));
            (
                "${LOCALAPPDATA}/com.example.service",
                "AppData/Local/com.example.service",
            )
        }
    };
    let found = home.old_file(&format!("{relative}/old.bin"));
    let places = places(host_os(), &raw).expect("places");
    let settings = Settings {
        system_trash: false,
        ..Settings::default()
    };
    (
        Service {
            rules: vec![rule("test.service.cache", template)],
            env: user_environment(host_os(), &raw),
            home: text,
            places,
            settings,
            policy: Policy::Signed {
                team: TEAM.to_string(),
                identifiers: vec![APP.to_string()],
            },
            tasks: vec!["dns-flush".to_string()],
        },
        found,
    )
}

fn signed(team: &str, identifier: &str) -> PeerIdentity {
    PeerIdentity {
        uid: Some(501),
        remote: false,
        signer: Some(Signer {
            team: team.to_string(),
            identifier: identifier.to_string(),
        }),
        polkit_authorized: None,
    }
}

fn ask(session: &mut Session<'_>, id: u64, request: &Value) -> Value {
    let frame = serde_json::to_vec(&json!({"v": 1, "id": id, "request": request})).expect("json");
    serde_json::to_value(session.handle(&frame, SystemTime::now())).expect("reply")
}

fn reason(reply: &Value) -> &str {
    reply["response"]["reason"].as_str().unwrap_or("")
}

#[test]
fn a_client_that_is_not_the_signed_app_is_refused() {
    let home = Home::create();
    let (service, _) = service(&home);
    let mut unsigned = signed(TEAM, APP);
    unsigned.signer = None;
    let mut remote = signed(TEAM, APP);
    remote.remote = true;
    for (peer, refusal) in [
        (unsigned, PeerRefusal::Unsigned),
        (signed("OTHERTEAM", APP), PeerRefusal::WrongSigner),
        (signed(TEAM, "com.example.other"), PeerRefusal::WrongSigner),
        (remote, PeerRefusal::Remote),
    ] {
        assert_eq!(Session::open(&service, &peer).err(), Some(refusal));
    }
    assert!(Session::open(&service, &signed(TEAM, APP)).is_ok());

    let polkit = Policy::Polkit;
    let mut local = signed(TEAM, APP);
    local.polkit_authorized = Some(false);
    assert_eq!(polkit.check(&local), Err(PeerRefusal::NotAuthorized));
    local.polkit_authorized = None;
    assert_eq!(polkit.check(&local), Err(PeerRefusal::NotAuthorized));
    local.polkit_authorized = Some(true);
    assert_eq!(polkit.check(&local), Ok(()));
    local.uid = None;
    assert_eq!(polkit.check(&local), Err(PeerRefusal::NotAuthorized));
}

/// A stream that hands out prepared frames and keeps what is written.
struct Wire {
    input: Cursor<Vec<u8>>,
    output: Vec<u8>,
}

impl Read for Wire {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        self.input.read(buffer)
    }
}

impl Write for Wire {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.output.extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

fn replies(wire: &Wire) -> Vec<Value> {
    let mut output = Cursor::new(wire.output.clone());
    let mut found = Vec::new();
    while let Ok(frame) = read_frame(&mut output) {
        found.push(serde_json::from_slice(&frame).expect("reply json"));
    }
    found
}

#[test]
fn an_unauthorized_peer_gets_one_refusal_and_no_answer_to_its_requests() {
    let home = Home::create();
    let (service, found) = service(&home);
    let mut input = Vec::new();
    let hello =
        serde_json::to_vec(&json!({"v": 1, "id": 1, "request": {"type": "hello"}})).expect("json");
    write_frame(&mut input, &hello).expect("frame");
    let mut wire = Wire {
        input: Cursor::new(input),
        output: Vec::new(),
    };
    serve(
        &service,
        &signed("OTHERTEAM", APP),
        &mut wire,
        &SystemTime::now,
    )
    .expect("serve");
    let replies = replies(&wire);
    assert_eq!(replies.len(), 1);
    assert_eq!(reason(&replies[0]), "unauthorized");
    assert!(found.is_file());
}

#[test]
fn malformed_messages_are_refused_and_a_path_is_never_a_field() {
    let home = Home::create();
    let (service, found) = service(&home);
    let mut session = Session::open(&service, &signed(TEAM, APP)).expect("session");
    for frame in [
        &b"not json"[..],
        br#"{"v":1,"id":1}"#,
        br#"{"v":1,"id":1,"request":{"type":"delete","path":"/etc/hosts"}}"#,
        br#"{"v":1,"id":1,"request":{"type":"plan","rules":["test.service.cache"],"path":"/etc"}}"#,
        br#"{"v":1,"id":1,"request":{"type":"execute","plan":"p","token":"t","items":["a"],"simulate":false,"path":"/etc/hosts"}}"#,
        br#"{"v":1,"id":1,"request":{"type":"plan","rules":"all"}}"#,
        br#"{"v":1,"id":1,"request":{"type":"hello"},"extra":true}"#,
    ] {
        let reply = serde_json::to_value(session.handle(frame, SystemTime::now())).expect("reply");
        assert_eq!(reason(&reply), "malformed", "{}", String::from_utf8_lossy(frame));
    }
    let other_version =
        serde_json::to_vec(&json!({"v": 2, "id": 9, "request": {"type": "hello"}})).expect("json");
    let reply =
        serde_json::to_value(session.handle(&other_version, SystemTime::now())).expect("reply");
    assert_eq!(reason(&reply), "version");
    assert_eq!(reply["id"], 9);
    let empty = ask(&mut session, 2, &json!({"type": "plan", "rules": []}));
    assert_eq!(reason(&empty), "malformed");
    assert!(found.is_file());
}

#[test]
fn a_frame_over_the_limit_ends_the_connection_unread() {
    let home = Home::create();
    let (service, _) = service(&home);
    let mut input = u32::try_from(MAX_FRAME + 1)
        .expect("length")
        .to_be_bytes()
        .to_vec();
    input.extend(vec![b'x'; 16]);
    let mut wire = Wire {
        input: Cursor::new(input),
        output: Vec::new(),
    };
    serve(&service, &signed(TEAM, APP), &mut wire, &SystemTime::now).expect("serve");
    let replies = replies(&wire);
    assert_eq!(replies.len(), 1);
    assert_eq!(reason(&replies[0]), "too-large");
    assert_eq!(wire.input.position(), 4, "the oversized body is not read");
}

#[test]
fn a_rule_outside_the_services_scope_is_refused() {
    let home = Home::create();
    let (service, found) = service(&home);
    let mut session = Session::open(&service, &signed(TEAM, APP)).expect("session");
    for rules in [
        json!(["darwin.system.7"]),
        json!(["test.service.cache", "linux.system.3"]),
        json!(["/etc/hosts"]),
    ] {
        let reply = ask(&mut session, 1, &json!({"type": "plan", "rules": rules}));
        assert_eq!(reason(&reply), "out-of-scope", "{reply}");
    }
    let unknown = ask(
        &mut session,
        2,
        &json!({"type": "select", "plan": "nope", "items": ["a"]}),
    );
    assert_eq!(reason(&unknown), "unknown-plan");
    assert!(found.is_file());
}

fn planned(session: &mut Session<'_>) -> (String, String) {
    let reply = ask(
        session,
        1,
        &json!({"type": "plan", "rules": ["test.service.cache"]}),
    );
    assert_eq!(reply["response"]["type"], "planned", "{reply}");
    let items = reply["response"]["items"].as_array().expect("items");
    assert_eq!(items.len(), 1, "{reply}");
    (
        reply["response"]["plan"]
            .as_str()
            .expect("plan")
            .to_string(),
        items[0]["id"].as_str().expect("id").to_string(),
    )
}

#[test]
fn a_token_runs_its_selection_once_and_a_replay_is_refused() {
    let home = Home::create();
    let (service, found) = service(&home);
    let mut session = Session::open(&service, &signed(TEAM, APP)).expect("session");
    let (plan, item) = planned(&mut session);

    let forged = ask(
        &mut session,
        2,
        &json!({"type": "execute", "plan": plan, "token": "0000", "items": [item], "simulate": false}),
    );
    assert_eq!(reason(&forged), "token", "{forged}");
    let stranger = ask(
        &mut session,
        3,
        &json!({"type": "select", "plan": plan, "items": ["not-an-item"]}),
    );
    assert_eq!(reason(&stranger), "token");
    assert!(found.is_file(), "a refused run moves nothing");

    let token = ask(
        &mut session,
        4,
        &json!({"type": "select", "plan": plan, "items": [item]}),
    )["response"]["token"]
        .as_str()
        .expect("token")
        .to_string();
    let simulated = ask(
        &mut session,
        5,
        &json!({"type": "execute", "plan": plan, "token": token, "items": [item], "simulate": true}),
    );
    assert_eq!(simulated["response"]["simulated"], true, "{simulated}");
    assert!(found.is_file(), "a simulation moves nothing");

    let run = json!({"type": "execute", "plan": plan, "token": token, "items": [item], "simulate": false});
    let done = ask(&mut session, 6, &run);
    assert_eq!(done["response"]["type"], "done", "{done}");
    assert!(
        !found.exists(),
        "the selected file went to the tool's trash"
    );
    assert!(
        fs::read_dir(&service.places.folder_trash)
            .is_ok_and(|mut entries| entries.next().is_some())
    );

    let replay = ask(&mut session, 7, &run);
    assert_eq!(reason(&replay), "token", "{replay}");

    // Another connection never sees this connection's plans.
    let mut other = Session::open(&service, &signed(TEAM, APP)).expect("session");
    let foreign = ask(&mut other, 8, &run);
    assert_eq!(reason(&foreign), "unknown-plan");
}

#[test]
fn too_many_requests_in_a_short_time_are_refused() {
    let home = Home::create();
    let (service, _) = service(&home);
    let mut session = Session::open(&service, &signed(TEAM, APP)).expect("session");
    let start = SystemTime::now();
    let hello =
        serde_json::to_vec(&json!({"v": 1, "id": 1, "request": {"type": "hello"}})).expect("json");
    for _ in 0..MAX_REQUESTS {
        let reply = serde_json::to_value(session.handle(&hello, start)).expect("reply");
        assert_eq!(reply["response"]["type"], "welcome");
    }
    let reply = serde_json::to_value(session.handle(&hello, start)).expect("reply");
    assert_eq!(reason(&reply), "too-fast");
    let later = start + Duration::from_secs(11);
    let reply = serde_json::to_value(session.handle(&hello, later)).expect("reply");
    assert_eq!(
        reply["response"]["type"], "welcome",
        "the window has passed"
    );
    let report =
        serde_json::to_vec(&json!({"v": 1, "id": 2, "request": {"type": "report"}})).expect("json");
    let reply = serde_json::to_value(session.handle(&report, later)).expect("reply");
    assert_eq!(reply["response"]["at"], Value::Null);
}

/// A real local socket: the identity comes from the kernel and the system,
/// not from the test.
#[cfg(target_os = "macos")]
mod on_a_socket {
    use super::*;
    use service::{listen, peer_identity, serve_next};
    use std::os::unix::net::UnixStream;

    fn socket(name: &str) -> PathBuf {
        // A socket path is limited to about a hundred bytes.
        std::env::temp_dir().join(format!("ark-{name}-{}.sock", std::process::id()))
    }

    fn exchange(stream: &mut UnixStream, request: &Value) -> Value {
        let frame =
            serde_json::to_vec(&json!({"v": 1, "id": 1, "request": request})).expect("json");
        write_frame(stream, &frame).expect("send");
        serde_json::from_slice(&read_frame(stream).expect("reply")).expect("json")
    }

    #[test]
    fn a_client_not_signed_by_the_team_is_refused_by_the_system_check() {
        let home = Home::create();
        let (mut service, _) = service(&home);
        service.policy = Policy::Signed {
            team: service::APPLE_TEAM.to_string(),
            identifiers: vec![base::PRODUCT.identifier.to_string()],
        };
        let path = socket("signed");
        let listener = listen(&path, false).expect("listen");
        std::thread::scope(|scope| {
            let serving = scope.spawn(|| serve_next(&listener, &service));
            let mut client = UnixStream::connect(&path).expect("connect");
            let reply: Value =
                serde_json::from_slice(&read_frame(&mut client).expect("refusal")).expect("json");
            assert_eq!(reason(&reply), "unauthorized", "{reply}");
            serving.join().expect("thread").expect("serve");
        });
        let _ = fs::remove_file(&path);
    }

    #[test]
    fn the_kernel_names_the_user_and_this_test_program_has_no_team_signature() {
        let path = socket("identity");
        let listener = listen(&path, false).expect("listen");
        let policy = Policy::Signed {
            team: service::APPLE_TEAM.to_string(),
            identifiers: vec![base::PRODUCT.identifier.to_string()],
        };
        let _client = UnixStream::connect(&path).expect("connect");
        let (accepted, _) = listener.accept().expect("accept");
        let peer = peer_identity(&accepted, &policy);
        use std::os::unix::fs::MetadataExt;
        let me = fs::metadata(&path).expect("socket").uid();
        assert_eq!(peer.uid, Some(me));
        assert_eq!(peer.signer, None);
        assert!(!peer.remote);
        let _ = fs::remove_file(&path);
    }

    #[test]
    fn a_stale_socket_is_replaced_and_another_file_is_left() {
        let path = socket("stale");
        drop(listen(&path, false).expect("first"));
        assert!(
            listen(&path, false).is_ok(),
            "a socket left behind is replaced"
        );
        let _ = fs::remove_file(&path);
        fs::write(&path, b"not a socket").expect("file");
        assert!(listen(&path, false).is_err());
        assert_eq!(fs::read(&path).expect("kept"), b"not a socket");
        let _ = fs::remove_file(&path);
    }

    #[cfg(feature = "dev")]
    #[test]
    fn the_development_service_answers_its_own_user_and_only_simulates_here() {
        use std::os::unix::fs::MetadataExt;
        let home = Home::create();
        let (mut service, _) = service(&home);
        let path = socket("dev");
        let listener = listen(&path, false).expect("listen");
        service.policy = Policy::SameUser {
            uid: fs::metadata(&path).expect("socket").uid(),
        };
        std::thread::scope(|scope| {
            let serving = scope.spawn(|| serve_next(&listener, &service));
            let mut client = UnixStream::connect(&path).expect("connect");
            let welcome = exchange(&mut client, &json!({"type": "hello"}));
            assert_eq!(welcome["response"]["dev"], true, "{welcome}");
            let task = exchange(
                &mut client,
                &json!({"type": "task", "task": "dns-flush", "simulate": true}),
            );
            assert_eq!(
                task["response"]["output"], "/usr/bin/dscacheutil -flushcache",
                "{task}"
            );
            let other = exchange(
                &mut client,
                &json!({"type": "task", "task": "verify-disk", "simulate": true}),
            );
            assert_eq!(reason(&other), "out-of-scope");
            drop(client);
            serving.join().expect("thread").expect("serve");
        });
        let _ = fs::remove_file(&path);
    }

    #[cfg(not(feature = "dev"))]
    #[test]
    fn exchange_is_only_used_by_the_development_test() {
        let _: fn(&mut UnixStream, &Value) -> Value = exchange;
    }
}

#[test]
fn a_task_outside_the_closed_list_is_refused_and_a_listed_one_is_only_described() {
    let home = Home::create();
    let (service, _) = service(&home);
    let mut session = Session::open(&service, &signed(TEAM, APP)).expect("session");
    for task in ["verify-disk", "quicklook-cache", "/bin/rm", ""] {
        let reply = ask(
            &mut session,
            1,
            &json!({"type": "task", "task": task, "simulate": true}),
        );
        assert_eq!(reason(&reply), "out-of-scope", "{task}");
    }
    let reply = ask(
        &mut session,
        2,
        &json!({"type": "task", "task": "dns-flush", "simulate": true}),
    );
    if cfg!(target_os = "macos") {
        assert_eq!(
            reply["response"]["output"],
            "/usr/bin/dscacheutil -flushcache"
        );
    } else {
        assert_eq!(reason(&reply), "out-of-scope", "{reply}");
    }
    let with_arguments = serde_json::to_vec(&json!({"v": 1, "id": 3, "request":
        {"type": "task", "task": "dns-flush", "simulate": true, "args": ["-x"]}}))
    .expect("json");
    let reply =
        serde_json::to_value(session.handle(&with_arguments, SystemTime::now())).expect("reply");
    assert_eq!(reason(&reply), "malformed");
}

#[test]
fn the_scheduled_scan_saves_a_report_and_removes_nothing() {
    let home = Home::create();
    let (service, found) = service(&home);
    let mut command = std::process::Command::new(env!("CARGO_BIN_EXE_arkwren-service"));
    command.arg("scan").env_clear().env("HOME", &home.root);
    if cfg!(windows) {
        command
            .env("USERPROFILE", &home.root)
            .env("LOCALAPPDATA", home.root.join("AppData").join("Local"))
            .env("APPDATA", home.root.join("AppData").join("Roaming"));
    }
    let output = command.output().expect("run");
    assert!(output.status.success(), "{output:?}");
    let report = base::load_scheduled_report(&service.places)
        .expect("readable")
        .expect("saved");
    assert!(report.at <= SystemTime::now());
    assert!(found.is_file(), "a scheduled scan never acts");

    let unknown = std::process::Command::new(env!("CARGO_BIN_EXE_arkwren-service"))
        .arg("delete")
        .output()
        .expect("run");
    assert!(!unknown.status.success());
}

#[cfg(target_os = "macos")]
#[test]
fn desktop_maintenance_distinguishes_reports_from_previews() {
    use service::upkeep::{self, Error, Inspection, Report};
    let home = Home::create();
    let mut env = EnvMap::new();
    env.set("HOME", home.root.to_str().expect("home").to_owned());
    let places = places(host_os(), &env).expect("places");
    let prefs = home.old_file("Library/Preferences/broken.plist");
    let inspect = |id| upkeep::inspect(id, &home.root, &places);
    assert!(matches!(inspect("not-a-task"), Err(Error::Unavailable)));
    assert!(
        matches!(inspect("preferences-check"),Ok(Inspection::Report(Report::Lines(items))) if items==vec![prefs.display().to_string()])
    );
    assert_eq!(fs::read(&prefs).expect("untouched"), b"old cache");
    assert!(
        matches!(inspect("quicklook-cache"),Ok(Inspection::Review(p)) if p.task()=="quicklook-cache" && p.detail()==base::maintenance_command("quicklook-cache").expect("preview"))
    );
}
