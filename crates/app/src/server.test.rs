use std::path::Path;

use super::service::unit;
use super::*;

#[test]
fn only_a_pc_nobody_set_up_joins_from_the_terminal() {
    for (server, first_run, standing) in [
        (false, FirstRun::Unbegun, Standing::New),
        (false, FirstRun::At(Step::Welcome), Standing::New),
        (true, FirstRun::Unbegun, Standing::New),
        (false, FirstRun::At(Step::Key), Standing::InUse),
        (false, FirstRun::Joined, Standing::InUse),
        (false, FirstRun::Done, Standing::InUse),
        (true, FirstRun::Joined, Standing::Joined),
        (true, FirstRun::Done, Standing::Joined),
    ] {
        assert_eq!(
            Standing::of(server, first_run),
            standing,
            "{server} {first_run:?}"
        );
    }
}

#[test]
fn the_service_starts_the_program_where_it_is_whatever_its_path_holds() {
    let plain = unit(Path::new("/usr/bin/dotori"), None).expect("a unit");
    assert!(
        plain.contains("ExecStart=\"/usr/bin/dotori\" serve\n"),
        "{plain}"
    );
    assert!(!plain.contains("Environment"), "{plain}");

    let odd = unit(
        Path::new("/opt/my \"apps\"/$1 100%/do\\tori"),
        Some(Path::new("/srv/50% $HOME")),
    )
    .expect("a unit");
    assert!(
        odd.contains("ExecStart=\"/opt/my \\\"apps\\\"/$1 100%%/do\\\\tori\" serve\n"),
        "{odd}"
    );
    assert!(
        odd.contains("Environment=\"DOTORI_HOME=/srv/50%% $HOME\"\n"),
        "{odd}"
    );

    assert!(unit(Path::new("/opt/a\nExecStartPre=/bin/x"), None).is_err());
}
