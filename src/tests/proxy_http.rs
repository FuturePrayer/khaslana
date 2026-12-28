use super::*;
use crate::language::Language;
use crate::proxy::{CustomProxySettings, NetworkProxyMode};

fn settings() -> NetworkProxySettings {
    NetworkProxySettings {
        mode: NetworkProxyMode::Custom,
        custom: CustomProxySettings {
            http_proxy: "http://plain.test:3128".into(),
            https_proxy: "http://secure.test:8080".into(),
            ..Default::default()
        },
        exclusions: "*.internal.test,10.0.0.0/8".into(),
    }
}

// 用内存响应替代发送，既检查真正使用的 Agent 配置，又不访问 DNS、代理或下载站。
fn response(status: u16, location: Option<&str>) -> HttpResponse {
    let mut response = Response::builder().status(status);
    if let Some(location) = location { response = response.header(LOCATION, location); }
    response.body(ureq::Body::builder().data(Vec::new())).unwrap()
}

fn policy_error(result: HttpResult) -> GitError {
    match result.unwrap_err() {
        RequestError::Policy(error) => error,
        RequestError::Transport(error) => panic!("unexpected transport error: {error}"),
    }
}

#[test]
fn downloads_resolve_relative_urls_and_reselect_the_route_for_every_hop() {
    let mut seen = Vec::new();
    let timeout = Duration::from_secs(120);
    let result = download_with(&settings(), "http://origin.test/files/start", timeout, |agent, url| {
        let config = agent.config();
        assert_eq!(config.max_redirects(), 0);
        assert_eq!(config.timeouts().connect, Some(Duration::from_secs(30)));
        assert_eq!(config.timeouts().recv_response, Some(timeout));
        assert_eq!(config.timeouts().recv_body, Some(timeout));
        assert!(config.timeouts().global.is_none());
        seen.push((url.to_string(), config.proxy().map(|proxy| proxy.host().to_owned())));
        Ok(match seen.len() {
            1 => response(301, Some("../latest")),
            2 => response(302, Some("https://mirror.internal.test/archive")),
            3 => response(303, Some("//cdn.test/release?sig=opaque#fragment")),
            4 => response(307, Some("https://10.0.0.1/package")),
            5 => response(308, Some("https://registry.npmjs.org/package.tgz")),
            _ => response(200, None),
        })
    }).unwrap();
    assert_eq!(result.status(), 200);
    assert_eq!(seen, vec![
        ("http://origin.test/files/start".into(), Some("plain.test".into())),
        ("http://origin.test/latest".into(), Some("plain.test".into())),
        ("https://mirror.internal.test/archive".into(), None),
        ("https://cdn.test/release?sig=opaque".into(), Some("secure.test".into())),
        ("https://10.0.0.1/package".into(), None),
        ("https://registry.npmjs.org/package.tgz".into(), Some("secure.test".into())),
    ]);
}

#[test]
fn ureq_loopback_download_switches_routes_but_credentials_never_cross_origins() {
    use std::io::{BufRead, BufReader, ErrorKind, Read, Write};
    use std::net::{Ipv4Addr, TcpListener, TcpStream};
    use std::time::Instant;

    const TIMEOUT: Duration = Duration::from_secs(5);
    fn accept(listener: &TcpListener) -> TcpStream {
        let deadline = Instant::now() + TIMEOUT;
        loop {
            match listener.accept() {
                Ok((stream, _)) => {
                    stream.set_nonblocking(false).unwrap();
                    stream.set_read_timeout(Some(TIMEOUT)).unwrap();
                    stream.set_write_timeout(Some(TIMEOUT)).unwrap();
                    return stream;
                }
                Err(error) if error.kind() == ErrorKind::WouldBlock && Instant::now() < deadline => {
                    std::thread::sleep(Duration::from_millis(5));
                }
                Err(error) => panic!("回环监听超时或失败：{error}"),
            }
        }
    }
    fn headers(stream: &TcpStream) -> Vec<String> {
        let mut result = Vec::new();
        for line in BufReader::new(stream).take(16 * 1024).lines() {
            let line = line.unwrap();
            if line.is_empty() { return result; }
            result.push(line);
        }
        panic!("回环请求头不完整或超限");
    }

    let origin = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let proxy = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    origin.set_nonblocking(true).unwrap();
    proxy.set_nonblocking(true).unwrap();
    let direct = origin.local_addr().unwrap();
    // 第二个数字回环地址只用于 CONNECT 目标，代理在隧道内直接合成响应，不拨号或转发。
    let proxied = format!("127.0.0.2:{}", direct.port());
    let settings = NetworkProxySettings {
        mode: NetworkProxyMode::Custom,
        custom: CustomProxySettings {
            http_proxy: format!("http://{}", proxy.local_addr().unwrap()), ..Default::default()
        },
        exclusions: "127.0.0.1".into(),
    };
    std::thread::scope(|scope| {
        let server = scope.spawn(|| {
            for (path, location) in [
                ("/start", Some(format!("http://{proxied}/mirror"))),
                ("/mirror", Some(format!("http://{direct}/file"))),
                ("/file", None),
                ("/account", Some(format!("http://{proxied}/blocked"))),
            ] {
                let mut socket = if path == "/mirror" {
                    let mut socket = accept(&proxy);
                    assert_eq!(headers(&socket)[0], format!("CONNECT {proxied} HTTP/1.1"));
                    socket.write_all(b"HTTP/1.1 200 Connection Established\r\n\r\n").unwrap();
                    socket
                } else {
                    accept(&origin)
                };
                let request = headers(&socket);
                assert_eq!(request[0], format!("GET {path} HTTP/1.1"));
                assert_eq!(request.iter().any(|line| line.eq_ignore_ascii_case("Authorization: Bearer fixture")),
                    path == "/account");
                if let Some(location) = location {
                    write!(socket, "HTTP/1.1 302 Found\r\nLocation: {location}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").unwrap();
                } else {
                    socket.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok").unwrap();
                }
            }
        });
        let mut response = download(&settings, &format!("http://{direct}/start"), TIMEOUT).unwrap();
        assert_eq!(response.body_mut().read_to_string().unwrap(), "ok");
        let error = policy_error(authenticated_request(&format!("http://{direct}/account"), Method::GET, |url| {
            let agent = builder_for_target(&settings, url)?.timeout_global(Some(TIMEOUT)).build().new_agent();
            Ok(agent.get(url).header("Authorization", "Bearer fixture").call()?)
        }));
        assert!(error.is_message(messages::HTTP_BLOCKED_REDIRECT.key));
        server.join().unwrap();
        for listener in [&origin, &proxy] {
            assert!(matches!(listener.accept(), Err(error) if error.kind() == ErrorKind::WouldBlock));
        }
    });
}

#[test]
fn authenticated_requests_block_cross_origin_before_replaying_headers_or_body() {
    for method in [Method::POST, Method::GET] {
        for location in ["//other.test/path?key=private", "https://api.test:444/path", "http://api.test/path"] {
            let mut sends = 0;
            let error = policy_error(authenticated_request("https://api.test/path", method.clone(), |_| {
                sends += 1;
                Ok(response(307, Some(location)))
            }));
            assert_eq!(sends, 1);
            assert!(error.is_message(messages::HTTP_BLOCKED_REDIRECT.key)
                || error.is_message(messages::HTTP_INVALID_REDIRECT.key));
            for language in [Language::ZhCn, Language::En] {
                assert!(!error.display_in(language).contains("private"));
            }
        }
    }
    let error = policy_error(authenticated_request("https://api.test/", Method::POST, |_| {
        Ok(response(303, Some("/get")))
    }));
    assert!(error.is_message(messages::HTTP_BLOCKED_REDIRECT.key));
    let mut sends = 0;
    authenticated_request("https://api.test/v1/", Method::POST, |url| {
        sends += 1;
        if sends == 1 { return Ok(response(308, Some("https://API.test:443/v2"))); }
        assert_eq!(url, "https://api.test/v2");
        Ok(response(200, None))
    }).unwrap();
    assert_eq!(sends, 2);
}

#[test]
fn malformed_or_unsafe_redirects_never_become_downloads() {
    let target = "https://nodejs.org/dist/node.zip";
    for (status, location) in [
        (302, None), (302, Some("")), (302, Some("//[bad")), (302, Some("https://a:b@cdn.test/path")),
        (302, Some("file:///local")), (302, Some("http://cdn.test/x")), (302, Some("/a\\b")),
        (302, Some("https:///cdn.test/x")), (302, Some("https:cdn.test/x")), (302, Some("///cdn.test/x")),
        (302, Some("//@cdn.test/x")), (302, Some("//cdn.test:/x")),
        (304, Some("/cache")), (305, Some("https://proxy.test/")),
    ] {
        let mut calls = 0;
        let error = policy_error(request(target, RedirectPolicy::Download, |_| {
            calls += 1;
            Ok(response(status, location))
        }));
        assert_eq!(calls, 1);
        assert!(error.is_message(messages::HTTP_INVALID_REDIRECT.key));
    }
    let error = policy_error(request(target, RedirectPolicy::Download, |_| {
        let mut redirect = response(302, Some("/first"));
        redirect.headers_mut().append(LOCATION, "/second".parse().unwrap());
        Ok(redirect)
    }));
    assert!(error.is_message(messages::HTTP_INVALID_REDIRECT.key));
    let mut calls = 0;
    let error = policy_error(request(target, RedirectPolicy::Download, |_| {
        calls += 1;
        Ok(response(302, Some("/loop")))
    }));
    assert!(error.is_message(messages::HTTP_REDIRECT_LIMIT.key));
    assert_eq!(calls, MAX_REDIRECTS + 1);
}

#[test]
fn invalid_configuration_and_proxy_failures_are_terminal_and_redacted() {
    let mut bad = settings();
    bad.custom.https_proxy = "http://user:secret@proxy.test:99999".into();
    let error = policy_error(download_with(&bad, "https://a.internal.test/", Duration::from_secs(15),
        |_, _| panic!("invalid proxy must stop even for an excluded host")));
    assert!(!error.to_string().contains("secret"));
    let error = policy_error(download_with(&settings(), "https://origin.test/", Duration::from_secs(15),
        |_, _| Err(ureq::Error::ConnectProxyFailed("user:secret@proxy.test".into()))));
    assert!(error.is_message(messages::HTTP_PROXY_FAILED.key));
    for language in [Language::ZhCn, Language::En] {
        assert!(!error.display_in(language).contains("secret"));
    }
    let result = download_with(&settings(), "https://origin.test/", Duration::from_secs(15),
        |_, _| Err(ureq::Error::StatusCode(404)));
    assert!(matches!(result, Err(RequestError::Transport(ureq::Error::StatusCode(404)))));
    assert!(agent_builder(None).unwrap().build().proxy().is_none());
    assert!(agent_builder(Some("not a proxy")).is_err());
}
