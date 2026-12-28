use super::{CONNECT, Deadline, DeviceRoute, POLL, Result, SshEndpoint, TIMEOUT, UiMessage, error};
use crate::remote_workspace::device_proxy::SocksProxy;
use std::{net::SocketAddr, time::Duration};
use tokio::{net::TcpStream, time::timeout};
use tokio_socks::{Error as SocksError, IntoTargetAddr, TargetAddr, tcp::Socks5Stream};

pub(super) const PROXY_CONNECT: UiMessage = UiMessage::new(
    "remote.ssh.proxy_connect",
    "无法连接 SOCKS5 代理，请检查代理地址、端口和网络。",
    "Could not connect to the SOCKS5 proxy. Check its address, port and network.",
);
pub(super) const PROXY_AUTH: UiMessage = UiMessage::new(
    "remote.ssh.proxy_auth",
    "SOCKS5 代理认证失败，请检查代理用户名和密码。",
    "SOCKS5 proxy authentication failed. Check the proxy username and password.",
);
pub(super) const PROXY_TUNNEL: UiMessage = UiMessage::new(
    "remote.ssh.proxy_tunnel",
    "SOCKS5 代理未能建立到 SSH 设备的连接，请检查代理协议、设备地址和访问权限。",
    "The SOCKS5 proxy could not reach the SSH device. Check the proxy protocol, device address and access permissions.",
);

const NETWORK_STEP: Duration = Duration::from_secs(5);

pub(super) fn open(
    endpoint: &SshEndpoint,
    route: &DeviceRoute,
    deadline: &Deadline<'_>,
) -> Result<std::net::TcpStream> {
    deadline.check()?;
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_io()
        .enable_time()
        .build()
        .map_err(|_| error(CONNECT))?;
    let result = runtime.block_on(async {
        // 每轮只短暂借用同一个 Future，绝不重发握手或在代理失败后改用直连。
        let mut pending = std::pin::pin!(async {
            let stream = match route.socks() {
                Some(proxy) => tunnel(proxy, endpoint).await?,
                None => connect(&endpoint.host, endpoint.port, CONNECT).await?,
            };
            // Tokio 交回的 std socket 保持非阻塞，继续由 libssh2 驱动。
            stream.into_std().map_err(|_| error(CONNECT))
        });
        loop {
            deadline.check()?;
            if let Ok(result) = timeout(POLL, pending.as_mut()).await {
                deadline.check()?;
                return result;
            }
        }
    });
    // lookup_host 的系统解析可能仍在阻塞池中。取消和超时不能等待该解析线程退出。
    runtime.shutdown_background();
    result
}

async fn addresses(
    host: &str,
    port: u16,
    failure: UiMessage,
) -> Result<impl Iterator<Item = SocketAddr>> {
    timeout(NETWORK_STEP, tokio::net::lookup_host((host, port)))
        .await
        .map_err(|_| error(TIMEOUT))?
        .map_err(|_| error(failure))
}

async fn connect(host: &str, port: u16, failure: UiMessage) -> Result<TcpStream> {
    let mut last = failure;
    for addr in addresses(host, port, failure).await? {
        match timeout(NETWORK_STEP, TcpStream::connect(addr)).await {
            Ok(Ok(stream)) => return Ok(stream),
            Ok(Err(_)) => last = failure,
            Err(_) => last = TIMEOUT,
        }
    }
    Err(error(last))
}

async fn tunnel(proxy: &SocksProxy, endpoint: &SshEndpoint) -> Result<TcpStream> {
    let targets = if proxy.remote_dns {
        // 元组只识别 IP 字面量及检查域名长度。SOCKS5H 的设备名绝不交给本机 DNS。
        vec![
            (endpoint.host.as_str(), endpoint.port)
                .into_target_addr()
                .map_err(|_| error(super::ssh_host_trust::INVALID_ENDPOINT))?,
        ]
    } else {
        addresses(&endpoint.host, endpoint.port, CONNECT)
            .await?
            .map(TargetAddr::Ip)
            .collect()
    };
    for target in targets {
        // tokio-socks 0.5.3 的字符串代理地址会同步解析；先异步建连再交给它协商。
        let socket = connect(&proxy.host, proxy.port, PROXY_CONNECT).await?;
        let result = match &proxy.credentials {
            Some((user, password)) => {
                Socks5Stream::connect_with_password_and_socket(socket, target, user, password).await
            }
            None => Socks5Stream::connect_with_socket(socket, target).await,
        };
        match result {
            Ok(stream) => return Ok(stream.into_inner()),
            Err(
                SocksError::AuthorizationRequired
                | SocksError::NoAcceptableAuthMethods
                | SocksError::InvalidAuthValues(_)
                | SocksError::PasswordAuthFailure(_),
            ) => return Err(error(PROXY_AUTH)),
            // 本机 DNS 的某个地址不可达时，其他地址也只能通过同一个代理尝试。
            Err(
                SocksError::NetworkUnreachable
                | SocksError::HostUnreachable
                | SocksError::AddressTypeNotSupported
                | SocksError::ConnectionRefused,
            ) => continue,
            Err(_) => return Err(error(PROXY_TUNNEL)),
        }
    }
    Err(error(PROXY_TUNNEL))
}
