use super::*;

#[derive(Debug)]
struct Spoke(&'static [&'static str]);

impl OwnerNamed for Spoke {
    fn named(&self, host: &str) -> bool {
        self.0.contains(&host)
    }
}

fn spoke(hosts: &'static [&'static str]) -> Option<Arc<dyn OwnerNamed>> {
    Some(Arc::new(Spoke(hosts)))
}

fn url(text: &str) -> Url {
    Url::parse(text).expect("a url")
}

#[test]
fn only_private_and_vpn_addresses_are_inside() {
    for address in [
        "10.0.0.1",
        "172.16.3.4",
        "192.168.0.1",
        "100.64.0.1",
        "fd12:3456::1",
        "::ffff:10.0.0.1",
    ] {
        assert!(inside(address.parse().expect("an address")), "{address}");
    }
    for address in [
        "127.0.0.1",
        "0.0.0.0",
        "169.254.169.254",
        "100.100.100.200",
        "192.0.0.192",
        "::1",
        "fe80::1",
        "fd00:ec2::254",
        "::ffff:127.0.0.1",
        "::ffff:169.254.169.254",
        "93.184.216.34",
    ] {
        assert!(!inside(address.parse().expect("an address")), "{address}");
    }
}

#[tokio::test]
async fn an_inside_site_opens_only_when_the_owner_named_it() {
    let named = spoke(&["10.1.2.3", "[fd12::1]"]);
    for open in ["http://10.1.2.3:8080/apps?x=1", "https://[fd12::1]/"] {
        assert_eq!(
            place(&url(open), named.as_ref()).await,
            Ok(Place::Intranet),
            "{open}"
        );
    }
    let refused = place(&url("http://192.168.0.1/admin"), named.as_ref())
        .await
        .expect_err("refused");
    assert!(
        refused.contains("192.168.0.1") && refused.contains("never gave this address"),
        "{refused}"
    );
    assert!(place(&url("http://10.1.2.3/"), None).await.is_err());
    assert_eq!(
        place(&url("https://93.184.216.34/"), None).await,
        Ok(Place::Internet)
    );
}

#[tokio::test]
async fn this_pc_and_metadata_addresses_stay_closed_even_when_named() {
    let named = spoke(&[
        "127.0.0.1",
        "localhost",
        "[::1]",
        "169.254.169.254",
        "100.100.100.200",
        "[fd00:ec2::254]",
    ]);
    for closed in [
        "http://127.0.0.1:9000/",
        "http://localhost:9000/",
        "http://[::1]/",
        "http://169.254.169.254/latest/meta-data/",
        "http://100.100.100.200/",
        "http://[fd00:ec2::254]/",
    ] {
        assert!(
            place(&url(closed), named.as_ref()).await.is_err(),
            "{closed}"
        );
        assert!(!led_inside(&url(closed)).await, "{closed}");
    }
    assert!(led_inside(&url("http://10.1.2.3/login")).await);
    assert!(!led_inside(&url("https://93.184.216.34/")).await);
}
