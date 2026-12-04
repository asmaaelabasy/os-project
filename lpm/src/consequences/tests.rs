// Unit tests for consequences.rs, using made-up /proc text.
use super::*;

#[test]
fn fdinfo_flags_show_write_access() {
    let write_only = "pos:\t0\nflags:\t0100001\nmnt_id:\t29\n";
    let read_only = "pos:\t0\nflags:\t0100000\nmnt_id:\t29\n";
    let read_write = "pos:\t0\nflags:\t02\n";
    assert!(is_writable(parse_flags(write_only).unwrap()));
    assert!(!is_writable(parse_flags(read_only).unwrap()));
    assert!(is_writable(parse_flags(read_write).unwrap()));
}

#[test]
fn only_real_files_count_as_written() {
    let files = vec![
        OpenFile {
            target: "/home/u/notes.txt".into(),
            writable: true,
        },
        OpenFile {
            target: "/home/u/notes.txt".into(),
            writable: true,
        }, // same file twice
        OpenFile {
            target: "/dev/pts/2".into(),
            writable: true,
        }, // the terminal
        OpenFile {
            target: "pipe:[555]".into(),
            writable: true,
        },
        OpenFile {
            target: "/etc/hosts".into(),
            writable: false,
        }, // read-only
    ];
    assert_eq!(written_paths(&files), vec!["/home/u/notes.txt".to_string()]);
}

#[test]
fn socket_inode_is_extracted() {
    assert_eq!(socket_inode("socket:[123456]"), Some(123456));
    assert_eq!(socket_inode("/home/u/x"), None);
}

#[test]
fn listening_ports_are_matched_by_inode() {
    let tcp = "  sl  local_address rem_address   st tx_queue rx_queue tr tm->when retrnsmt   uid  timeout inode\n\
               0: 00000000:1F90 00000000:0000 0A 00000000:00000000 00:00000000 00000000  1000        0 123456 1 0 100 0 0 10 0\n\
               1: 0100007F:0277 00000000:0000 0A 00000000:00000000 00:00000000 00000000     0        0 999999 1 0 100 0 0 10 0\n\
               2: 0100007F:9C40 0100007F:1F90 01 00000000:00000000 00:00000000 00000000  1000        0 123457 1 0 100 0 0 10 0\n";
    let mine: HashSet<u64> = [123456, 123457].into_iter().collect();
    // 123456 listens on 0x1F90 = 8080 → ours. 999999 listens but isn't ours. 123457 is ours but not LISTEN (01).
    assert_eq!(parse_listening(tcp, &mine, TCP_LISTEN), vec![8080]);
}

#[test]
fn udp_ports_are_the_unconnected_sockets() {
    let udp = "   sl  local_address rem_address   st tx_queue rx_queue tr tm->when retrnsmt   uid  timeout inode ref pointer drops\n\
               0: 00000000:0035 00000000:0000 07 00000000:00000000 00:00000000 00000000     0        0 222 2 0 0\n\
               1: 0100007F:A1B2 08080808:0035 01 00000000:00000000 00:00000000 00000000  1000        0 223 2 0 0\n\
               2: 00000000:0000 00000000:0000 07 00000000:00000000 00:00000000 00000000  1000        0 224 2 0 0\n";
    let mine: HashSet<u64> = [222, 223, 224].into_iter().collect();
    // 222 waits on 0x35 = 53 → reported. 223 is connected (01): a client. 224 has no port yet.
    assert_eq!(parse_listening(udp, &mine, UDP_UNCONNECTED), vec![53]);
    // The same table read as TCP finds nothing: the state must match.
    assert!(parse_listening(udp, &mine, TCP_LISTEN).is_empty());
}

#[test]
fn own_listening_port_is_found_in_own_namespace() {
    // A real socket of this test process, found through /proc/<pid>/fd and /proc/<pid>/net/tcp.
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let pid = std::process::id() as i32;
    let inodes: HashSet<u64> = open_files(pid)
        .unwrap()
        .iter()
        .filter_map(|f| socket_inode(&f.target))
        .collect();
    assert!(ports_of(pid, &inodes, ["tcp", "tcp6"], TCP_LISTEN).contains(&port));
}

#[test]
fn services_are_found_in_cgroup() {
    assert_eq!(
        service_of("0::/system.slice/cron.service\n"),
        Some(("cron.service".to_string(), false))
    );
    assert_eq!(
        service_of("0::/user.slice/user-1000.slice/user@1000.service/app.slice/lpm-demo.service\n"),
        Some(("lpm-demo.service".to_string(), true))
    );
    assert_eq!(
        service_of("0::/user.slice/user-1000.slice/user@1000.service/init.scope\n"),
        None
    );
    assert_eq!(service_of("0::/non-systemd\n"), None);
}

#[test]
fn service_warning_points_to_keys_not_commands() {
    let w = service_warning("lpm-demo.service", Some("always"), true);
    assert!(w.contains("restarts automatically"));
    assert!(w.contains("Press s"));
    assert!(!w.contains("systemctl")); // never asks the user to type a command

    let w = service_warning("cron.service", Some("no"), false);
    assert!(w.contains("needs administrator rights"));
    assert!(!w.contains("Press s"));
}

#[test]
fn long_paths_are_shortened() {
    let long = "/home/osasmaa/.vscode-server/data/logs/20261127T123954/remoteTelemetry.log";
    assert_eq!(short_path(long), "…/20261127T123954/remoteTelemetry.log");
    assert_eq!(short_path("/home/u/notes.txt"), "/home/u/notes.txt");
}
#[test]
fn user_services_under_root_name_the_owner() {
    assert!(manager_args(false, true, "osasmaa").is_empty()); // system service
    assert_eq!(manager_args(true, false, "osasmaa"), vec!["--user"]); // normal user: own manager
    assert_eq!(
        manager_args(true, true, "alice"),
        vec!["--user", "--machine=alice@"]
    );
}

// ---- assess() on this test process: a real port and a real file open for writing ----

#[test]
fn real_port_and_written_file_are_reported() {
    let _listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let path = std::env::temp_dir().join(format!("lpm-test-{}.log", std::process::id()));
    let _file = std::fs::File::create(&path).unwrap();
    let found = assess(std::process::id() as i32, "me");
    let _ = std::fs::remove_file(&path);
    assert!(found.warnings.iter().any(|w| w.contains("listening on port")), "{:?}", found.warnings);
    assert!(found.warnings.iter().any(|w| w.contains("open for writing")), "{:?}", found.warnings);
}

#[test]
fn unreadable_process_is_said_so() {
    if crate::actions::my_uid() == 0 {
        return; // root can read every process
    }
    let found = assess(1, "root");
    assert!(found.warnings.iter().any(|w| w.contains("Can't check")));
}

#[test]
fn stopping_a_missing_service_fails_cleanly() {
    let s = Service {
        unit: "lpm-no-such-unit-for-tests.service".into(),
        user: true,
        can_stop: true,
        owner: "me".into(),
    };
    // No such unit (or no systemctl at all): an error sentence, never a panic.
    assert!(stop_service(&s).is_err());
    let _ = restart_policy(&s); // runs `systemctl show`; the value depends on the system
}
