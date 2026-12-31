use super::*;

const OWN: &str = "100.64.0.1";

fn visit(from: &str, to: &str) -> Visit {
    let at = |ip: &str, port| SocketAddr::new(ip.parse().expect("an address"), port);
    Visit {
        from: at(from, 50_000),
        to: at(to, 47_820),
        from_pc: false,
    }
}

fn device(id: &str, account: Option<u64>) -> Said {
    Said::Device(Device {
        id: id.to_owned(),
        account,
        system: String::from("linux"),
    })
}

fn network(address: SocketAddr) -> Said {
    match address.ip().to_string().as_str() {
        OWN => device("own", Some(1)),
        "100.64.0.2" => device("phone", Some(1)),
        "100.64.0.3" => device("friend", Some(2)),
        "100.64.0.4" => device("server", None),
        "100.64.0.5" => Said::Unclear,
        _ => Said::Nobody,
    }
}

#[test]
fn only_devices_of_the_same_account_are_the_owner() {
    let owner = |from: &str| owns(visit(from, OWN), network, |_| false);

    assert!(owner("100.64.0.2"));
    for other in ["100.64.0.3", "100.64.0.4", "100.64.0.5", "100.64.0.6"] {
        assert!(!owner(other), "{other}");
    }
}

#[test]
fn a_linux_pc_that_runs_dotori_is_not_taken_for_the_owner() {
    let on = |system: &'static str, from_pc| {
        let who = move |address: SocketAddr| match network(address) {
            Said::Device(device) => Said::Device(Device {
                system: system.to_owned(),
                ..device
            }),
            said => said,
        };
        let visit = Visit {
            from_pc,
            ..visit("100.64.0.2", OWN)
        };
        owns(visit, who, |_| false)
    };

    assert!(on("linux", false));
    assert!(!on("linux", true));
    assert!(on("macOS", true) && on("windows", true));
}

#[test]
fn a_pc_that_belongs_to_the_network_itself_has_no_owner_to_know() {
    let nobodys = |address: SocketAddr| match address.ip().to_string().as_str() {
        OWN => device("own", None),
        _ => device("server", None),
    };

    assert!(!owns(visit("100.64.0.2", OWN), nobodys, |_| true));
}

#[test]
fn a_device_on_the_local_network_is_never_the_owner_and_nothing_is_asked_about_it() {
    let asked = |_: SocketAddr| -> Said { panic!("asked about a stranger") };

    assert!(!owns(visit("192.168.0.7", "192.168.0.5"), asked, |_| true));
}

#[test]
fn this_pc_counts_only_when_the_same_user_opened_the_page() {
    for own in [OWN, "192.168.0.5"] {
        assert!(owns(visit(own, own), network, |_| true), "{own}");
        assert!(!owns(visit(own, own), network, |_| false), "{own}");
    }
    assert!(
        !owns(visit("127.0.0.1", "127.0.0.1"), network, |_| true),
        "a tunnel ends at the loopback address too"
    );
}

#[test]
fn one_passed_on_by_this_pc_for_another_device_is_that_device() {
    let passed_on = |address: SocketAddr| match address.port() {
        0 => device("own", Some(1)),
        _ => device("friend", Some(2)),
    };

    assert!(!owns(
        visit("192.168.0.5", "192.168.0.5"),
        passed_on,
        |_| true
    ));
}

#[test]
fn what_tailscale_prints_is_read() {
    let printed = r#"{"Node":{"ID":12,"StableID":"n1","Name":"phone.example.ts.net.","User":7,
        "Hostinfo":{"OS":"linux"}},
        "UserProfile":{"ID":7,"LoginName":"owner@example.com"},"CapMap":null}"#;
    assert_eq!(read(printed), device("n1", Some(7)));

    let tagged =
        r#"{"Node":{"StableID":"n2","User":7,"Tags":["tag:server"],"Hostinfo":{"OS":"linux"}}}"#;
    assert_eq!(read(tagged), device("n2", None));
    assert_eq!(read("{}"), Said::Unclear);
}

#[cfg(unix)]
#[test]
fn a_program_that_fails_is_told_from_one_that_is_not_there() {
    let running = |script: &str| {
        let mut asking = dotori_native::command("/bin/sh");
        asking.args(["-c", script]);
        answer(&mut asking)
    };

    assert_eq!(running("printf hi"), Answer::Said(String::from("hi")));
    assert_eq!(running("exit 1"), Answer::Refused);
    let mut missing = dotori_native::command("/nowhere/tailscale");
    assert_eq!(answer(&mut missing), Answer::NotThere);
}
