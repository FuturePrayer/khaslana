//! 读取系统设置与逐次匹配设备主机分开。输入过程中只使用快照，不能读取 Git 或解析 DNS。
use crate::{
    GitError, Result,
    proxy::{NetworkProxyMode, NetworkProxySettings, parse_socks_proxy, validate_system_proxy},
    ui_i18n::{LocalizedMessage, UiMessage},
};
use percent_encoding::percent_decode_str;
use std::{env, fmt, sync::Arc};
use zeroize::Zeroizing;

const CONFIG: UiMessage = UiMessage::new(
    "remote.ssh.proxy_config",
    "无法读取设备代理配置，请检查代理地址、Git 配置和代理环境变量。",
    "Could not read the device proxy settings. Check the proxy URL, Git configuration and proxy environment variables.",
);

fn config_error() -> GitError {
    GitError::Localized(LocalizedMessage::new(CONFIG, &[]))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeviceRouteKind {
    Disabled,
    Excluded,
    Manual,
    Unsupported,
    Socks5,
    Socks5h,
}

#[derive(PartialEq, Eq)]
pub(super) struct SocksProxy {
    pub(super) host: String,
    pub(super) port: u16,
    pub(super) remote_dns: bool,
    pub(super) credentials: Option<(Zeroizing<String>, Zeroizing<String>)>,
}

#[derive(Clone, PartialEq, Eq)]
enum Route {
    Disabled,
    Excluded(String),
    Manual,
    Unsupported,
    Socks(Arc<SocksProxy>),
}

impl Route {
    fn socks(value: &str) -> Result<Self> {
        let url = parse_socks_proxy(value)?;
        let host = match url.host().ok_or_else(config_error)? {
            url::Host::Ipv6(ip) => ip.to_string(),
            other => other.to_string(),
        };
        let decode = |value: &str| {
            percent_decode_str(value)
                .decode_utf8()
                .map(|s| Zeroizing::new(s.into_owned()))
                .map_err(|_| config_error())
        };
        let credentials = match url.password() {
            Some(password) => Some((decode(url.username())?, decode(password)?)),
            None => None,
        };
        Ok(Self::Socks(Arc::new(SocksProxy {
            host,
            port: url.port().unwrap_or(1080),
            remote_dns: url.scheme() == "socks5h",
            credentials,
        })))
    }

    fn kind(&self) -> DeviceRouteKind {
        match self {
            Self::Disabled => DeviceRouteKind::Disabled,
            Self::Excluded(_) => DeviceRouteKind::Excluded,
            Self::Manual => DeviceRouteKind::Manual,
            Self::Unsupported => DeviceRouteKind::Unsupported,
            Self::Socks(proxy) if proxy.remote_dns => DeviceRouteKind::Socks5h,
            Self::Socks(_) => DeviceRouteKind::Socks5,
        }
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct DeviceProxy {
    rules: NetworkProxySettings,
    default: Route,
}

#[derive(Clone, PartialEq, Eq)]
pub struct DeviceRoute {
    host: String,
    use_proxy: bool,
    route: Route,
}

// 比较时包括已选代理的端点和认证信息；调试输出不包含 URL、主机、例外规则或凭据。
impl fmt::Debug for DeviceProxy {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DeviceProxy")
            .field("kind", &self.default.kind())
            .finish_non_exhaustive()
    }
}

impl fmt::Debug for DeviceRoute {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DeviceRoute")
            .field("kind", &self.kind())
            .finish_non_exhaustive()
    }
}

impl DeviceProxy {
    pub fn resolve(settings: &NetworkProxySettings) -> Result<Self> {
        settings.validate()?;
        let default = match settings.mode {
            NetworkProxyMode::Unavailable => return Err(config_error()),
            NetworkProxyMode::Disabled => Route::Disabled,
            NetworkProxyMode::System => system_proxy()?,
            NetworkProxyMode::Custom => {
                let custom = &settings.custom;
                if !custom.socks5_proxy.trim().is_empty() {
                    Route::socks(custom.socks5_proxy.trim())?
                } else if custom.http_proxy.trim().is_empty()
                    && custom.https_proxy.trim().is_empty()
                {
                    Route::Disabled
                } else {
                    Route::Unsupported
                }
            }
        };
        // 只保留匹配规则，避免在快照里再存一份含认证信息的原始 URL。
        let rules = NetworkProxySettings {
            mode: settings.mode,
            exclusions: settings.exclusions.clone(),
            ..Default::default()
        };
        Ok(Self { rules, default })
    }

    pub fn route(&self, host: &str, use_proxy: bool) -> Result<DeviceRoute> {
        let host = host.trim();
        let route = if self.default == Route::Disabled {
            Route::Disabled
        } else if let Some(rule) = self.rules.exclusion_for_host(host)? {
            Route::Excluded(rule)
        } else if self.default == Route::Unsupported {
            // 只配置 HTTP(S) 时，之前存过的设备开关不能代替本次直连授权。
            Route::Unsupported
        } else if !use_proxy {
            Route::Manual
        } else {
            self.default.clone()
        };
        Ok(DeviceRoute {
            host: host.to_ascii_lowercase(),
            use_proxy,
            route,
        })
    }
}

impl DeviceRoute {
    pub fn kind(&self) -> DeviceRouteKind {
        self.route.kind()
    }

    pub fn exclusion(&self) -> Option<&str> {
        match &self.route {
            Route::Excluded(rule) => Some(rule),
            _ => None,
        }
    }

    pub(super) fn matches(&self, host: &str, use_proxy: bool) -> bool {
        self.host.eq_ignore_ascii_case(host) && self.use_proxy == use_proxy
    }

    pub(super) fn socks(&self) -> Option<&SocksProxy> {
        match &self.route {
            Route::Socks(proxy) => Some(proxy),
            _ => None,
        }
    }
}

fn system_proxy() -> Result<Route> {
    let config = git2::Config::open_default().map_err(|_| config_error())?;
    let mut values = Vec::new();
    match config.get_string("http.proxy") {
        Ok(value) => values.push(Zeroizing::new(value)),
        Err(e) if e.code() == git2::ErrorCode::NotFound => {}
        Err(_) => return Err(config_error()),
    }
    for key in [
        "http_proxy",
        "HTTP_PROXY",
        "https_proxy",
        "HTTPS_PROXY",
        "all_proxy",
        "ALL_PROXY",
    ] {
        match env::var(key) {
            Ok(value) => values.push(Zeroizing::new(value)),
            Err(env::VarError::NotPresent) => {}
            Err(env::VarError::NotUnicode(_)) => return Err(config_error()),
        }
    }
    select_system_proxy(values.iter().map(|value| value.as_str()))
}

fn select_system_proxy<'a>(values: impl IntoIterator<Item = &'a str>) -> Result<Route> {
    let mut route = Route::Disabled;
    for value in values.into_iter().map(str::trim).filter(|s| !s.is_empty()) {
        // Git 和协议代理优先，但 HTTP(S) 不应挡住后面的 SOCKS。非法配置一律阻止连接。
        validate_system_proxy(value)?;
        if matches!(route, Route::Socks(_)) {
            continue;
        }
        let (scheme, _) = value.split_once("://").ok_or_else(config_error)?;
        route = if scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https") {
            Route::Unsupported
        } else {
            Route::socks(value)?
        };
    }
    Ok(route)
}

#[cfg(test)]
#[path = "../tests/remote_device_proxy.rs"]
mod tests;
