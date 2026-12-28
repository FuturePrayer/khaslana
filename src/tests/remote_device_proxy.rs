use super::*;
use crate::language::Language;

fn custom(socks: &str) -> NetworkProxySettings {
    let mut settings = NetworkProxySettings {
        mode: NetworkProxyMode::Custom,
        exclusions: String::new(),
        ..Default::default()
    };
    settings.custom.socks5_proxy = socks.to_owned();
    settings
}

#[test]
fn route_precedence_and_partial_hosts_do_not_require_dns() {
    let mut settings = custom("");
    settings.exclusions = "127.0.0.0/8".into();
    let route = |settings: &NetworkProxySettings, host: &str, enabled| {
        DeviceProxy::resolve(settings)
            .unwrap()
            .route(host, enabled)
            .unwrap()
    };
    assert_eq!(
        route(&settings, "127.0.0.1", false).kind(),
        DeviceRouteKind::Disabled
    );
    settings.custom.http_proxy = "http://127.0.0.1:8080".into();
    for enabled in [false, true] {
        let excluded = route(&settings, "127.0.0.1", enabled);
        assert_eq!(excluded.kind(), DeviceRouteKind::Excluded);
        assert_eq!(excluded.exclusion(), Some("127.0.0.0/8"));
        assert_eq!(
            route(&settings, "localhost", enabled).kind(),
            DeviceRouteKind::Unsupported
        );
    }
    settings.custom.socks5_proxy = "socks5h://[::1]".into();
    let snapshot = DeviceProxy::resolve(&settings).unwrap();
    for host in ["", "  ", "a", "[", "[2001:", "name.", "localhost"] {
        let active = snapshot.route(host, true).unwrap();
        assert_eq!(active.kind(), DeviceRouteKind::Socks5h);
        assert_eq!(active.exclusion(), None);
        assert_eq!(
            snapshot.route(host, false).unwrap().kind(),
            DeviceRouteKind::Manual
        );
    }
    let route = snapshot.route("127.0.0.1", false).unwrap();
    assert_eq!(route.kind(), DeviceRouteKind::Excluded);
    assert!(route.socks().is_none());
    let route = snapshot.route("localhost", true).unwrap();
    let proxy = route.socks().unwrap();
    assert_eq!((proxy.host.as_str(), proxy.port), ("::1", 1080));
    assert!(proxy.credentials.is_none());
    settings.mode = NetworkProxyMode::Disabled;
    settings.custom.socks5_proxy = "invalid".into();
    assert_eq!(
        DeviceProxy::resolve(&settings)
            .unwrap()
            .route("127.0.0.1", true)
            .unwrap()
            .kind(),
        DeviceRouteKind::Disabled
    );
    settings.mode = NetworkProxyMode::Unavailable;
    assert!(DeviceProxy::resolve(&settings).is_err());
}

#[test]
fn credentials_are_decoded_once_and_affect_equality_but_never_debug_output() {
    let resolve = |pass: &str| {
        DeviceProxy::resolve(&custom(&format!(
            "socks5://sensitive%40user:{pass}@sensitive-proxy.invalid:1986"
        )))
        .unwrap()
    };
    let snapshot = resolve("sensitive%3A%252F%2B%E5%AF%86");
    let other = resolve("another");
    let route = snapshot.route("sensitive-host.invalid", true).unwrap();
    assert_eq!(route.kind(), DeviceRouteKind::Socks5);
    assert_eq!(snapshot, snapshot.clone());
    assert_ne!(snapshot, other);
    assert_eq!(
        route,
        snapshot.route("SENSITIVE-HOST.invalid", true).unwrap()
    );
    assert_ne!(route, other.route("sensitive-host.invalid", true).unwrap());
    let (user, password) = route.socks().unwrap().credentials.as_ref().unwrap();
    assert!(user.as_str() == "sensitive@user");
    assert!(password.as_str() == "sensitive:%2F+密");
    let output = format!("{snapshot:?} {snapshot:#?} {route:?} {route:#?}");
    for private in ["sensitive", "1986", "://", "密"] {
        assert!(!output.contains(private));
    }
}

#[test]
fn system_sources_prefer_first_socks_and_validate_every_nonempty_value() {
    let http = "http://127.0.0.1:8080";
    let https = "https://127.0.0.1";
    let socks = "socks5://127.0.0.1:1081";
    let remote = "SOCKS5H://127.0.0.1:1082";
    for (values, expected) in [
        (vec!["", " "], DeviceRouteKind::Disabled),
        (vec![http, https], DeviceRouteKind::Unsupported),
        (vec![http, https, remote], DeviceRouteKind::Socks5h),
        (vec![socks, remote, https], DeviceRouteKind::Socks5),
        (vec![http, remote, socks], DeviceRouteKind::Socks5h),
    ] {
        assert_eq!(select_system_proxy(values).unwrap().kind(), expected);
    }
    for value in [
        "socks5://sensitive@127.0.0.1",
        "socks5h://user:sensitive%FF@127.0.0.1",
        "socks5://user:sensitive@127.0.0.1:0",
        "ftp://user:sensitive@127.0.0.1",
    ] {
        for failure in [
            DeviceProxy::resolve(&custom(value)).err().unwrap(),
            select_system_proxy([value, socks]).err().unwrap(),
            select_system_proxy([socks, value]).err().unwrap(),
        ] {
            assert!(failure.message_key().is_some());
            assert!(!format!("{failure:?}").contains("sensitive"));
            for language in [Language::ZhCn, Language::En] {
                assert!(!failure.display_in(language).contains("sensitive"));
            }
        }
    }
    crate::ui_i18n::validate(&[CONFIG]).unwrap();
    assert_eq!(config_error().display_in(Language::ZhCn), CONFIG.zh);
    assert_eq!(config_error().display_in(Language::En), CONFIG.en);
}
