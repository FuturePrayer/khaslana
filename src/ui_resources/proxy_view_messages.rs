//! 本视图独立的语义消息资源；用户数据仅通过具名参数传入。
use khaslana::ui_i18n::UiMessage;

pub const THE_TEST_WILL_CONNECT_TO_THE_CURRENT_REMOTE_REMOTE: UiMessage = UiMessage::new("views.proxy_view.the_test_will_connect_to_the_current_remote_remote", "测试将连接当前远端：{remote}", "The test will connect to the current remote: {remote}");
pub const OPEN_A_REPOSITORY_WITH_A_REMOTE_BEFORE_TESTING_THE_PROXY: UiMessage = UiMessage::new("views.proxy_view.open_a_repository_with_a_remote_before_testing_the_proxy", "测试代理需要先打开带远端的仓库", "Open a repository with a remote before testing the proxy");
pub const PROXY_MODE: UiMessage = UiMessage::new("views.proxy_view.proxy_mode", "代理模式", "Proxy mode");
pub const MODE: UiMessage = UiMessage::new("views.proxy_view.mode", "模式", "Mode");
pub const NO_PROXY: UiMessage = UiMessage::new("views.proxy_view.no_proxy", "不使用代理", "No proxy");
pub const USE_SYSTEM_PROXY: UiMessage = UiMessage::new("views.proxy_view.use_system_proxy", "使用系统代理", "Use system proxy");
pub const CUSTOM_PROXY: UiMessage = UiMessage::new("views.proxy_view.custom_proxy", "自定义代理", "Custom proxy");
pub const CUSTOM_ADDRESSES: UiMessage = UiMessage::new("views.proxy_view.custom_addresses", "自定义地址", "Custom addresses");
pub const FOR_NOW_INCLUDE_PROXY_AUTHENTICATION_IN_THE_URL_FOR_EXAMPLE: UiMessage = UiMessage::new("views.proxy_view.for_now_include_proxy_authentication_in_the_url_for_example", "需要认证时，请在代理 URL 中填写用户名和密码。它们会随地址保存在本机配置中。", "For proxy authentication, include the username and password in the URL. Both are saved with the address in local settings.");
pub const HTTP_PROXY: UiMessage = UiMessage::new("views.proxy_view.http_proxy", "HTTP 代理", "HTTP proxy");
pub const HTTPS_PROXY: UiMessage = UiMessage::new("views.proxy_view.https_proxy", "HTTPS 代理", "HTTPS proxy");
pub const SOCKS5_PROXY: UiMessage = UiMessage::new("views.proxy_view.socks5_proxy", "SOCKS5 代理", "SOCKS5 proxy");
pub const EXCLUSIONS: UiMessage = UiMessage::new("views.proxy_view.exclusions", "不使用代理的地址", "Proxy exclusions");
pub const EXCLUSIONS_HELP: UiMessage = UiMessage::new("views.proxy_view.exclusions_help", "用换行或逗号分隔 IP、CIDR 网段和域名。*.example.com 只匹配子域。网段仅匹配直接输入的 IP。", "Separate IP addresses, CIDR ranges and domains with commas or new lines. *.example.com matches subdomains only. Ranges match literal IP addresses only.");
pub const RECOMMENDED: UiMessage = UiMessage::new("views.proxy_view.recommended", "添加推荐项", "Add recommended rules");
pub const CLEAR: UiMessage = UiMessage::new("views.proxy_view.clear", "清空", "Clear");
pub const CONNECTION_TEST: UiMessage = UiMessage::new("views.proxy_view.connection_test", "连接测试", "Connection test");
pub const TEST_THE_PROXY_CONNECTION_BEFORE_SAVING: UiMessage = UiMessage::new("views.proxy_view.test_the_proxy_connection_before_saving", "用当前表单测试本机 Git 远端。测试不会保存设置或断开设备。", "Test the local Git remote with this draft. Testing does not save settings or disconnect devices.");
pub const CURRENT_REMOTE: UiMessage = UiMessage::new("views.proxy_view.current_remote", "当前远端", "Current remote");
pub const TEST_PROXY: UiMessage = UiMessage::new("views.proxy_view.test_proxy", "测试代理", "Test proxy");
pub const SAVE: UiMessage = UiMessage::new("views.proxy_view.save", "保存", "Save");
pub const PROXY_SETTINGS_SAVED: UiMessage = UiMessage::new("views.proxy_view.proxy_settings_saved", "代理设置已保存", "Proxy settings saved");
pub const AN_OPERATION_IS_IN_PROGRESS_PLEASE_WAIT: UiMessage = UiMessage::new("views.proxy_view.an_operation_is_in_progress_please_wait", "当前操作进行中，请稍候", "An operation is in progress. Please wait.");
pub const GIT_NETWORK_OPERATIONS_CONNECT_DIRECTLY_IGNORING_GIT_CONFIGURATION_AND_ENVIRONMENT: UiMessage = UiMessage::new("views.proxy_view.git_network_operations_connect_directly_ignoring_git_configuration_and_environment", "Git 网络操作将显式直连，不使用 Git 配置或环境变量代理。", "Git network operations connect directly, ignoring Git configuration and environment proxies.");
pub const USE_LIBGIT2_AUTOMATIC_PROXY_SELECTION_GIT_PROXY_CONFIGURATION_FIRST_THEN: UiMessage = UiMessage::new("views.proxy_view.use_libgit2_automatic_proxy_selection_git_proxy_configuration_first_then", "本机 Git 自动代理优先读取 Git 配置，其次读取环境变量。应用请求使用代理环境变量。设备登录优先选择 Git 配置或环境变量中的 SOCKS5。", "Local Git checks Git configuration first, then proxy environment variables. App requests use the environment. Device sign-in prefers SOCKS5 from Git configuration or the environment.");
pub const SELECT_A_CUSTOM_PROXY_BY_REMOTE_PROTOCOL_HTTP_HTTPS_REMOTES: UiMessage = UiMessage::new("views.proxy_view.select_a_custom_proxy_by_remote_protocol_http_https_remotes", "设备 SSH 支持 SOCKS5 和 SOCKS5H。应用的 HTTP 请求可使用 SOCKS5。本机 Git 的 HTTP(S) 请求请配置 HTTP 代理，Git SSH 仅支持直连。", "Device SSH supports SOCKS5 and SOCKS5H. App requests can use SOCKS5. For local Git, configure an HTTP proxy for HTTP(S). Git SSH requires a direct connection.");

#[cfg(test)]
const ALL_MESSAGES: &[UiMessage] = &[
    THE_TEST_WILL_CONNECT_TO_THE_CURRENT_REMOTE_REMOTE,
    OPEN_A_REPOSITORY_WITH_A_REMOTE_BEFORE_TESTING_THE_PROXY,
    PROXY_MODE,
    MODE,
    NO_PROXY,
    USE_SYSTEM_PROXY,
    CUSTOM_PROXY,
    CUSTOM_ADDRESSES,
    FOR_NOW_INCLUDE_PROXY_AUTHENTICATION_IN_THE_URL_FOR_EXAMPLE,
    HTTP_PROXY,
    HTTPS_PROXY,
    SOCKS5_PROXY,
    EXCLUSIONS,
    EXCLUSIONS_HELP,
    RECOMMENDED,
    CLEAR,
    CONNECTION_TEST,
    TEST_THE_PROXY_CONNECTION_BEFORE_SAVING,
    CURRENT_REMOTE,
    TEST_PROXY,
    SAVE,
    PROXY_SETTINGS_SAVED,
    AN_OPERATION_IS_IN_PROGRESS_PLEASE_WAIT,
    GIT_NETWORK_OPERATIONS_CONNECT_DIRECTLY_IGNORING_GIT_CONFIGURATION_AND_ENVIRONMENT,
    USE_LIBGIT2_AUTOMATIC_PROXY_SELECTION_GIT_PROXY_CONFIGURATION_FIRST_THEN,
    SELECT_A_CUSTOM_PROXY_BY_REMOTE_PROTOCOL_HTTP_HTTPS_REMOTES,
];

#[cfg(test)]
#[path = "../tests/view_resources.rs"]
mod tests;
