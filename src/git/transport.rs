//! 传输层共用的对象格式校验及 libgit2 1.9.8 智能推送适配。
use std::ffi::{CString, c_char, c_int};

use git2::{Binding, ObjectFormat, PushOptions, Repository};

use super::{GitService, preflight_worktree_write, submodule};
use crate::proxy::{NetworkProxyMode, NetworkProxySettings};
use crate::types::{GitError, RemoteName, Result, domain_ui_resources as messages};
use crate::ui_i18n::{LocalizedMessage, UiMessage};

unsafe extern "C" {
    fn klado_http_proxy(
        out: *mut libgit2_sys::git_buf,
        remote: *mut libgit2_sys::git_remote,
        actual_url: *const c_char,
    ) -> c_int;

    // libgit2-sys 0.18.9 尚未声明 remote.h 中的仓库查询和扩展连接入口。
    fn git_remote_owner(remote: *const libgit2_sys::git_remote) -> *mut libgit2_sys::git_repository;
    fn git_remote_connect_ext(
        remote: *mut libgit2_sys::git_remote,
        direction: libgit2_sys::git_direction,
        options: *const libgit2_sys::git_remote_connect_options,
    ) -> c_int;

    fn klado_push(
        remote: *mut libgit2_sys::git_remote,
        refspec: *mut c_char,
        options: *mut libgit2_sys::git_push_options,
        protocol: c_int,
        uploaded: *mut c_int,
    ) -> c_int;
}

fn mismatch(local: ObjectFormat, remote: ObjectFormat) -> GitError {
    GitError::Localized(LocalizedMessage::new(
        messages::REMOTE_OBJECT_FORMAT_MISMATCH,
        &[("local", local.str()), ("remote", remote.str())],
    ))
}

pub(crate) fn check_source(repo: &Repository, url: &str) -> Result<()> {
    if let Some(format) = submodule::local_source(url)?
        && format != repo.object_format()
    {
        return Err(mismatch(repo.object_format(), format));
    }
    Ok(())
}

pub(crate) fn transfer_error(error: git2::Error) -> GitError {
    // 仅转换 1.9.8 的 git_remote__ensure_oid_type 诊断，保留证书和认证错误。
    for (local, remote) in [(ObjectFormat::Sha1, ObjectFormat::Sha256), (ObjectFormat::Sha256, ObjectFormat::Sha1)] {
        if error.message() == format!("the remote uses {} object ids, but the repository uses {}", remote.str(), local.str()) {
            return mismatch(local, remote);
        }
    }
    error.into()
}

pub(super) fn after_push(error: impl std::fmt::Display) -> GitError {
    GitError::Localized(LocalizedMessage::new(
        messages::PUSH_LOCAL_UPDATE_FAILED, &[("detail", &error.to_string())],
    ))
}

// 与 smart_push.c 的子传输选择保持一致。SHA-1 和本地传输无需修改协议包。
fn push_protocol(format: ObjectFormat, url: &str) -> Result<c_int> {
    if format == ObjectFormat::Sha1 { return Ok(0); }
    let scheme = url.split_once("://").map(|(scheme, _)| scheme).unwrap_or_default();
    if scheme.eq_ignore_ascii_case("git") { return Ok(1); }
    if scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https") { return Ok(2); }
    if crate::ssh_host_trust::SshEndpoint::from_url(url)?.is_some() { return Ok(3); }
    Ok(0)
}

pub(crate) fn upload(
    remote: &git2::Remote<'_>,
    format: ObjectFormat,
    refspec: &str,
    options: &PushOptions<'_>,
) -> Result<()> {
    let invalid = || GitError::Localized(LocalizedMessage::new(messages::INVALID_PUSH_REQUEST, &[]));
    let (_, target) = refspec.split_once(':').ok_or_else(invalid)?;
    let protocol = push_protocol(format, remote.pushurl()?.unwrap_or(remote.url()?))?;
    let mut spec = CString::new(refspec).map_err(|_| invalid())?.into_bytes_with_nul();
    let mut uploaded = 0;
    // 回调、认证上下文、refspec 和远端句柄均覆盖这次同步调用的整个生命周期。
    let code = unsafe {
        klado_push(remote.raw(), spec.as_mut_ptr().cast(), &mut options.raw(), protocol, &mut uploaded)
    };
    if code >= 0 {
        if uploaded == 1 { return Ok(()); }
        return Err(GitError::Localized(LocalizedMessage::new(
            messages::PUSH_UNCONFIRMED, &[("reference", target)],
        )));
    }
    let error = git2::Error::last_error(code);
    if uploaded == 1 { return Err(after_push(error)); }
    let msg = error.message();
    if error.code() == git2::ErrorCode::NotFastForward
        || (uploaded == -1 && (msg.contains("non-fast-forward") || msg.contains("fetch first")))
    {
        return Err(GitError::Localized(LocalizedMessage::new(messages::NON_FAST_FORWARD_PUSH, &[])));
    }
    if uploaded == -1 {
        let name = target.strip_prefix("refs/heads/").or_else(|| target.strip_prefix("refs/tags/")).unwrap_or(target);
        return Err(GitError::Localized(LocalizedMessage::new(
            messages::REMOTE_REJECTED_PUSH_TO, &[("name", name), ("msg", msg)],
        )));
    }
    if msg == "Invalid Git receive-pack command packet" { return Err(invalid()); }
    Err(transfer_error(error))
}

pub(crate) const SYSTEM_PROXY_FAILED: UiMessage = UiMessage::new(
    "git.system_proxy_failed",
    "无法确定 Git 的系统代理，已停止连接。请检查 Git 代理设置和环境变量。",
    "Could not determine the Git system proxy. Connection stopped. Check Git proxy settings and environment variables.",
);

// 子模块的凭据上下文可能指向父仓库，代理配置必须从持有实际远端的仓库读取。
pub(crate) fn remote_config(remote: &git2::Remote<'_>) -> std::result::Result<git2::Config, git2::Error> {
    // owner 由 remote 借用，不释放。git_repository_config 返回的独立引用由 Config 回收。
    let owner = unsafe { git_remote_owner(remote.raw()) };
    if owner.is_null() {
        return git2::Config::open_default();
    }
    let mut config = std::ptr::null_mut();
    let code = unsafe { libgit2_sys::git_repository_config(&mut config, owner) };
    if code < 0 {
        return Err(git2::Error::last_error(code));
    }
    Ok(unsafe { git2::Config::from_raw(config) })
}

// 自动代理的空结果和显式排除要分开：前者报告直连，后者还要显示命中的规则。
pub(crate) enum GitRoute {
    Configured,
    System(git2::Buf),
}

impl GitRoute {
    pub(crate) fn check(
        settings: &NetworkProxySettings,
        remote: &git2::Remote<'_>,
        actual_url: &str,
    ) -> Result<Self> {
        crate::ssh_host_trust::ensure_supported_proxy_for_remote(settings, Some(actual_url), Some(remote))?;
        if settings.mode != NetworkProxyMode::System || settings.exclusion_for_target(actual_url)?.is_some() {
            return Ok(Self::Configured);
        }
        let proxy = git2::Buf::new();
        if actual_url.split_once("://").is_some_and(|(scheme, _)| {
            scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https")
        }) {
            let failed = || GitError::Localized(LocalizedMessage::new(SYSTEM_PROXY_FAILED, &[]));
            let url = CString::new(actual_url).map_err(|_| failed())?;
            // 远端句柄携带仓库和名称，推送则显式传入已重写的 pushurl。返回缓冲区
            // 可能包含认证信息，只做校验和脱敏描述，不透传原生配置错误或代理原文。
            let code = unsafe { klado_http_proxy(proxy.raw(), remote.raw(), url.as_ptr()) };
            if code != 0 { return Err(failed()); }
            if proxy.is_empty() {
                crate::proxy::ensure_git_http_direct()?;
            } else {
                crate::proxy::validate_git_http_proxy(proxy.as_str().map_err(|_| failed())?)?;
            }
        }
        Ok(Self::System(proxy))
    }

    pub(crate) fn probe_options(
        &self,
        settings: &NetworkProxySettings,
        actual_url: &str,
    ) -> Result<Option<git2::ProxyOptions<'static>>> {
        match self {
            Self::Configured => settings.proxy_options_for_remote(Some(actual_url)),
            Self::System(proxy) => {
                // 固定本次探测已核实的线路，避免读到另一份配置后仍报告旧结果。
                let mut options = git2::ProxyOptions::new();
                if !proxy.is_empty() { options.url(proxy.as_str()?); }
                Ok(Some(options))
            }
        }
    }

    pub(super) fn describe(&self, settings: &NetworkProxySettings, actual_url: &str) -> Result<String> {
        match self {
            Self::Configured => Ok(settings.describe_for_remote(Some(actual_url))),
            Self::System(proxy) => Ok(crate::proxy::describe_system_route(
                (!proxy.is_empty()).then_some(proxy.as_str()?),
            )),
        }
    }
}

// connect_auth 无法传 follow_redirects。1.9.8 的 HTTP 和 WinHTTP 后端都用
// REDIRECT_NONE 禁止换主机，防止沿用原主机的直连、代理或指定的测试凭据。
pub(crate) fn probe_same_host<T>(
    remote: git2::Remote<'_>,
    callbacks: git2::RemoteCallbacks<'_>,
    proxy: Option<git2::ProxyOptions<'_>>,
    inspect: impl FnOnce(&git2::Remote<'_>) -> Result<T>,
) -> Result<T> {
    let callbacks = Box::new(callbacks);
    let proxy = proxy.unwrap_or_default();
    let options = libgit2_sys::git_remote_connect_options {
        version: 1,
        callbacks: callbacks.raw(),
        proxy_opts: proxy.raw(),
        follow_redirects: libgit2_sys::GIT_REMOTE_REDIRECT_NONE,
        custom_headers: libgit2_sys::git_strarray { strings: std::ptr::null_mut(), count: 0 },
    };
    // 接管句柄并最后声明，确保成功、错误或展开时 Remote::drop 都先断开并释放传输，
    // 再释放回调 payload 和代理 URL。只借用这些选项，不对其调用 C 端的 dispose。
    let connection = remote;
    let code = unsafe {
        git_remote_connect_ext(connection.raw(), libgit2_sys::GIT_DIRECTION_FETCH, &options)
    };
    if code != 0 {
        return Err(git2::Error::last_error(code).into());
    }
    inspect(&connection)
}

impl GitService {
    pub(super) fn probe_fetch<T>(
        &self,
        remote: git2::Remote<'_>,
        parent: Option<&Repository>,
        inspect: impl FnOnce(&git2::Remote<'_>, &GitRoute) -> Result<T>,
    ) -> Result<T> {
        self.probe_fetch_with_scope(remote, parent, None, inspect)
    }

    pub(super) fn probe_fetch_with_scope<T>(
        &self,
        mut remote: git2::Remote<'_>,
        parent: Option<&Repository>,
        proxy_scope: Option<&git2::Remote<'_>>,
        inspect: impl FnOnce(&git2::Remote<'_>, &GitRoute) -> Result<T>,
    ) -> Result<T> {
        let actual = remote.url()?;
        let settings = &self.proxy_settings;
        let route = GitRoute::check(settings, proxy_scope.unwrap_or(&remote), actual)?;
        let proxy = route.probe_options(settings, actual)?;
        let callbacks = self.remote_callbacks_for_url(parent, actual);
        if settings.mode != NetworkProxyMode::Disabled && !settings.exclusions.trim().is_empty() {
            return probe_same_host(remote, callbacks, proxy, |remote| inspect(remote, &route));
        }
        // 没有排除规则时保留 libgit2 对 http.followRedirects 的默认处理。
        let mut connection = remote.connect_auth(git2::Direction::Fetch, Some(callbacks), proxy)?;
        inspect(connection.remote(), &route)
    }

    pub(crate) fn source_format(
        &self,
        remote: git2::Remote<'_>,
        parent: Option<&Repository>,
    ) -> Result<ObjectFormat> {
        if let Some(format) = submodule::local_source(remote.url()?)? {
            return Ok(format);
        }
        self.probe_fetch(remote, parent, |remote, _| Ok(remote.object_format()?))
    }

    pub(super) fn push_refspec(&self, repo: &Repository, name: &RemoteName, refspec: String) -> Result<()> {
        preflight_worktree_write(repo)?;
        let _context = self.set_remote_context(repo, name);
        let remote = repo.find_remote(&name.0)?;
        let url = remote.pushurl()?.unwrap_or(remote.url()?);
        check_source(repo, url)?;
        GitRoute::check(&self.proxy_settings, &remote, url)?;
        let mut options = PushOptions::new();
        self.proxy_settings.apply_to_push_options(&mut options, Some(url))?;
        options.remote_callbacks(self.remote_callbacks_for_url(Some(repo), url));
        upload(&remote, repo.object_format(), &refspec, &options)
    }
}
