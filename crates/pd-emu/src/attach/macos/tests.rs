use super::*;

fn shell(script: &str) -> Command {
    let mut command = Command::new("/bin/sh");
    command.args(["-c", script]);
    command
}

fn await_exit(client: &mut Client) -> String {
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        if let Some(error) = client.poll() {
            return error;
        }
        assert!(Instant::now() < deadline, "client did not exit");
        thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn discovers_only_app_bundle_locations() {
    let paths: Vec<_> = client_candidates(Some("/Users/test user".into())).collect();
    assert_eq!(
        paths,
        [
            PathBuf::from("/Applications/usbip.app/Contents/MacOS/usbip-macos"),
            PathBuf::from("/Users/test user/Applications/usbip.app/Contents/MacOS/usbip-macos"),
        ]
    );
    assert_eq!(client_candidates(None).count(), 1);
}

#[test]
fn command_uses_loopback_actual_port_and_exported_busid() {
    let command = attach_command(
        "/Applications/usbip.app/Contents/MacOS/usbip-macos".into(),
        43210,
    );
    let args: Vec<_> = command.get_args().map(|a| a.to_str().unwrap()).collect();
    assert_eq!(
        args,
        [
            "-r",
            "127.0.0.1",
            "--tcp-port",
            "43210",
            "attach",
            "--busid",
            "1-1"
        ]
    );
}

#[test]
fn reports_failure_and_reaps_client() {
    let mut client = Client::default();
    client
        .start(shell("printf 'entitlement denied' >&2; exit 7"))
        .unwrap();
    let error = await_exit(&mut client);
    assert!(error.contains("7"), "{error}");
    assert!(error.contains("entitlement denied"), "{error}");
    assert!(client.child.is_none());
    assert!(client.poll().is_none());
}

#[test]
fn clean_exit_is_a_disconnect_not_an_attachment() {
    let mut client = Client::default();
    client.start(shell("exit 0")).unwrap();
    assert!(await_exit(&mut client).contains("exited"));
}

#[test]
fn replacing_and_stopping_clients_reaps_only_owned_processes() {
    let mut client = Client::default();
    client.start(shell("exec /bin/sleep 30")).unwrap();
    let first = client.child.as_ref().unwrap().id();
    assert!(client.poll().is_none());
    client.start(shell("exec /bin/sleep 30")).unwrap();
    assert_ne!(client.child.as_ref().unwrap().id(), first);
    assert_process_gone(first);
    let second = client.child.as_ref().unwrap().id();
    client.stop();
    assert_process_gone(second);
    assert!(client.child.is_none());
    client.stop();
}

#[test]
fn dropping_client_stops_process() {
    let mut client = Client::default();
    client.start(shell("exec /bin/sleep 30")).unwrap();
    let pid = client.child.as_ref().unwrap().id();
    drop(client);
    assert_process_gone(pid);
}

#[test]
fn spawn_failure_leaves_no_process() {
    let mut client = Client::default();
    assert!(
        client
            .start(Command::new("/nonexistent/usbip-macos"))
            .is_err()
    );
    assert!(client.child.is_none());
    assert!(client.poll().is_none());
}

fn assert_process_gone(pid: u32) {
    unsafe extern "C" {
        fn kill(pid: i32, signal: i32) -> i32;
    }
    // SAFETY: signal 0 only queries whether the PID exists.
    assert_eq!(unsafe { kill(pid as i32, 0) }, -1);
    assert_eq!(std::io::Error::last_os_error().raw_os_error(), Some(3));
}
