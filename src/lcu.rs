use std::{
    fmt,
    path::{Path, PathBuf},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Lockfile,
    ProcessCmdline,
}

impl Source {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Lockfile => "lockfile",
            Self::ProcessCmdline => "process-cmdline",
        }
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct Credentials {
    pub port: u16,
    password: String,
    pub source: Source,
}

impl Credentials {
    pub fn auth_token(&self) -> &str {
        &self.password
    }
}

impl fmt::Debug for Credentials {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Credentials")
            .field("port", &self.port)
            .field("source", &self.source)
            .field("password", &"<redacted>")
            .finish()
    }
}

impl Drop for Credentials {
    fn drop(&mut self) {
        // SAFETY: zeroing valid initialized UTF-8 bytes with 0x00 keeps valid UTF-8
        // and prevents auth tokens from lingering in freed heap memory.
        unsafe {
            for b in self.password.as_bytes_mut() {
                std::ptr::write_volatile(b, 0);
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LockfileState {
    Valid(Credentials),
    Empty,
    MissingOrInvalid,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CmdlineQuery {
    ProcessNotFound,
    Found {
        ux_count: usize,
        command_lines: Vec<String>,
        access_denied: bool,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DiscoveryError {
    ClientNotRunning,
    ElevationRequired {
        lockfile_empty: bool,
        ux_process_count: usize,
    },
    CredentialsUnavailable {
        lockfile_empty: bool,
        ux_process_running: bool,
    },
}

impl DiscoveryError {
    pub fn user_message(&self) -> String {
        match self {
            Self::ClientNotRunning => "等待 WeGame 启动 LOL 并登录。".into(),
            Self::ElevationRequired {
                lockfile_empty: true,
                ux_process_count,
            } => format!(
                "检测到 LeagueClientUx.exe 正在运行（{ux_process_count} 个进程）且 lockfile 为 0 字节，当前非管理员权限无法读取启动命令行。\n\
                 检测到 LOL 客户端以管理员权限运行（常见于 WeGame 启动），请右键以管理员身份运行或双击 dist\\管理员实测LCU.cmd 进行验证。"
            ),
            Self::ElevationRequired {
                lockfile_empty: false,
                ux_process_count,
            } => format!(
                "检测到 LeagueClientUx.exe 正在运行（{ux_process_count} 个进程），当前非管理员权限无法读取启动命令行。\n\
                 检测到 LOL 客户端以管理员权限运行（常见于 WeGame 启动），请右键以管理员身份运行或双击 dist\\管理员实测LCU.cmd 进行验证。"
            ),
            Self::CredentialsUnavailable {
                ux_process_running: true,
                ..
            } => "已检测到 LeagueClientUx.exe，但暂未读取到有效的本地端口或认证参数（客户端可能仍在初始化）。"
                .into(),
            Self::CredentialsUnavailable {
                lockfile_empty: true,
                ux_process_running: false,
            } => "LOL 正在启动，lockfile 为 0 字节且尚未检测到 LeagueClientUx.exe，等待客户端就绪。"
                .into(),
            Self::CredentialsUnavailable {
                lockfile_empty: false,
                ux_process_running: false,
            } => "本机会话文件不存在、不可读或格式不匹配，且尚未检测到 LeagueClientUx.exe。请核对安装目录或等待客户端就绪。"
                .into(),
        }
    }
}

pub fn parse_lockfile(content: &str) -> Option<Credentials> {
    let fields: Vec<_> = content.trim().split(':').collect();
    let ["LeagueClient", pid, port, pwd, "https"] = fields.as_slice() else {
        return None;
    };
    if pid.parse::<u32>().ok()? == 0 || !is_valid_token(pwd) {
        return None;
    }
    let port = parse_port(port)?;
    Some(Credentials {
        port,
        password: (*pwd).to_owned(),
        source: Source::Lockfile,
    })
}

pub fn parse_command_line(cmdline: &str) -> Option<Credentials> {
    let mut port = None;
    let mut token = None;
    for arg in split_windows_args(cmdline) {
        if let Some(raw_port) = arg.strip_prefix("--app-port=") {
            port = Some(parse_port(raw_port)?);
        } else if let Some(raw_token) = arg.strip_prefix("--remoting-auth-token=") {
            if !is_valid_token(raw_token) {
                return None;
            }
            token = Some(raw_token.to_owned());
        }
    }
    Some(Credentials {
        port: port?,
        password: token?,
        source: Source::ProcessCmdline,
    })
}

fn parse_port(s: &str) -> Option<u16> {
    if s.is_empty() || !s.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    s.parse::<u16>().ok().filter(|&p| p > 0)
}

fn is_valid_token(s: &str) -> bool {
    !s.is_empty() && !s.chars().any(|c| c.is_control() || c.is_whitespace())
}

fn split_windows_args(cmdline: &str) -> Vec<String> {
    let mut args = Vec::new();
    let mut chars = cmdline.chars().peekable();
    while let Some(&c) = chars.peek() {
        if c.is_whitespace() {
            chars.next();
            continue;
        }
        let mut arg = String::new();
        let mut in_quotes = false;
        while let Some(ch) = chars.next() {
            match ch {
                '\\' => {
                    let mut slashes = 1usize;
                    while matches!(chars.peek(), Some('\\')) {
                        chars.next();
                        slashes += 1;
                    }
                    if matches!(chars.peek(), Some('"')) {
                        for _ in 0..(slashes / 2) {
                            arg.push('\\');
                        }
                        if slashes % 2 == 1 {
                            chars.next();
                            arg.push('"');
                        }
                    } else {
                        for _ in 0..slashes {
                            arg.push('\\');
                        }
                    }
                }
                '"' => in_quotes = !in_quotes,
                w if w.is_whitespace() && !in_quotes => break,
                other => arg.push(other),
            }
        }
        args.push(arg);
    }
    args
}

pub fn read_lockfiles<P: AsRef<Path>>(paths: &[P]) -> LockfileState {
    let mut saw_empty = false;
    for path in paths {
        let path = path.as_ref();
        if let Ok(content) = std::fs::read_to_string(path) {
            if let Some(creds) = parse_lockfile(&content) {
                return LockfileState::Valid(creds);
            }
            if content.is_empty() {
                saw_empty = true;
            }
        } else if path.metadata().is_ok_and(|m| m.len() == 0) {
            saw_empty = true;
        }
    }
    if saw_empty {
        LockfileState::Empty
    } else {
        LockfileState::MissingOrInvalid
    }
}

pub fn discover_with<FLock, FCmd, FElev, FClient>(
    lockfile_reader: FLock,
    cmdline_reader: FCmd,
    is_elevated: FElev,
    client_running: FClient,
) -> Result<Credentials, DiscoveryError>
where
    FLock: FnOnce() -> LockfileState,
    FCmd: FnOnce() -> CmdlineQuery,
    FElev: FnOnce() -> bool,
    FClient: FnOnce() -> bool,
{
    let lockfile_empty = match lockfile_reader() {
        LockfileState::Valid(creds) => return Ok(creds),
        LockfileState::Empty => true,
        LockfileState::MissingOrInvalid => false,
    };

    match cmdline_reader() {
        CmdlineQuery::Found {
            ux_count,
            command_lines,
            access_denied,
        } => {
            if let Some(creds) = command_lines.iter().find_map(|cmd| parse_command_line(cmd)) {
                return Ok(creds);
            }
            let all_empty = command_lines.iter().all(|s| s.trim().is_empty());
            if (access_denied || all_empty) && !is_elevated() {
                return Err(DiscoveryError::ElevationRequired {
                    lockfile_empty,
                    ux_process_count: ux_count.max(1),
                });
            }
            Err(DiscoveryError::CredentialsUnavailable {
                lockfile_empty,
                ux_process_running: ux_count > 0,
            })
        }
        CmdlineQuery::ProcessNotFound => {
            if client_running() {
                Err(DiscoveryError::CredentialsUnavailable {
                    lockfile_empty,
                    ux_process_running: false,
                })
            } else {
                Err(DiscoveryError::ClientNotRunning)
            }
        }
    }
}

pub fn discover(paths: &[PathBuf]) -> Result<Credentials, DiscoveryError> {
    discover_with(
        || read_lockfiles(paths),
        platform::query_ux_command_lines,
        platform::is_current_process_elevated,
        platform::is_league_client_running,
    )
}

#[cfg(windows)]
mod platform {
    use super::{CmdlineQuery, parse_command_line};
    use std::{
        ffi::c_void,
        mem::{align_of, size_of, zeroed},
        os::windows::process::CommandExt,
        path::PathBuf,
        process::Command,
    };

    type Handle = isize;
    type Bool = i32;
    type Dword = u32;
    type NtStatus = i32;

    const INVALID_HANDLE_VALUE: Handle = -1;
    const TH32CS_SNAPPROCESS: Dword = 0x0000_0002;
    const PROCESS_QUERY_LIMITED_INFORMATION: Dword = 0x1000;
    const TOKEN_QUERY: Dword = 0x0008;
    const TOKEN_ELEVATION_CLASS: Dword = 20;
    const PROCESS_COMMAND_LINE_INFORMATION: u32 = 60;
    const ERROR_ACCESS_DENIED: Dword = 5;
    const STATUS_SUCCESS: NtStatus = 0;
    const STATUS_BUFFER_OVERFLOW: NtStatus = 0x8000_0005_u32 as i32;
    const STATUS_INFO_LENGTH_MISMATCH: NtStatus = 0xC000_0004_u32 as i32;
    const STATUS_BUFFER_TOO_SMALL: NtStatus = 0xC000_0023_u32 as i32;
    const STATUS_ACCESS_DENIED: NtStatus = 0xC000_0022_u32 as i32;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    const MAX_CMDLINE_BYTES: usize = 256 * 1024;

    #[repr(C)]
    struct ProcessEntry32W {
        dw_size: Dword,
        cnt_usage: Dword,
        th32_process_id: Dword,
        th32_default_heap_id: usize,
        th32_module_id: Dword,
        cnt_threads: Dword,
        th32_parent_process_id: Dword,
        pc_pri_class_base: i32,
        dw_flags: Dword,
        sz_exe_file: [u16; 260],
    }

    #[repr(C)]
    struct UnicodeString {
        length: u16,
        maximum_length: u16,
        buffer: *const u16,
    }

    #[repr(C)]
    struct TokenElevation {
        token_is_elevated: Dword,
    }

    type NtQueryInformationProcessFn = unsafe extern "system" fn(
        process_handle: Handle,
        process_information_class: u32,
        process_information: *mut c_void,
        process_information_length: u32,
        return_length: *mut u32,
    ) -> NtStatus;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn CreateToolhelp32Snapshot(flags: Dword, process_id: Dword) -> Handle;
        fn Process32FirstW(snapshot: Handle, entry: *mut ProcessEntry32W) -> Bool;
        fn Process32NextW(snapshot: Handle, entry: *mut ProcessEntry32W) -> Bool;
        fn OpenProcess(desired_access: Dword, inherit_handle: Bool, process_id: Dword) -> Handle;
        fn CloseHandle(handle: Handle) -> Bool;
        fn GetLastError() -> Dword;
        fn GetCurrentProcess() -> Handle;
        fn GetModuleHandleW(module_name: *const u16) -> Handle;
        fn GetProcAddress(module: Handle, proc_name: *const i8) -> *const c_void;
    }

    #[link(name = "advapi32")]
    unsafe extern "system" {
        fn OpenProcessToken(
            process_handle: Handle,
            desired_access: Dword,
            token_handle: *mut Handle,
        ) -> Bool;
        fn GetTokenInformation(
            token_handle: Handle,
            token_information_class: Dword,
            token_information: *mut c_void,
            token_information_length: Dword,
            return_length: *mut Dword,
        ) -> Bool;
    }

    struct OwnedHandle(Handle);

    impl OwnedHandle {
        fn new(raw: Handle) -> Option<Self> {
            (raw != 0 && raw != INVALID_HANDLE_VALUE).then_some(Self(raw))
        }
    }

    impl Drop for OwnedHandle {
        fn drop(&mut self) {
            unsafe {
                CloseHandle(self.0);
            }
        }
    }

    enum NativeCmdline {
        Ok(String),
        AccessDenied,
        Unavailable,
    }

    fn find_process_ids(target_exe: &str) -> Vec<u32> {
        let mut pids = Vec::new();
        let Some(snapshot) =
            OwnedHandle::new(unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) })
        else {
            return pids;
        };
        let mut entry: ProcessEntry32W = unsafe { zeroed() };
        entry.dw_size = size_of::<ProcessEntry32W>() as Dword;
        if unsafe { Process32FirstW(snapshot.0, &mut entry) } == 0 {
            return pids;
        }
        loop {
            let end = entry
                .sz_exe_file
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(entry.sz_exe_file.len());
            let name = String::from_utf16_lossy(&entry.sz_exe_file[..end]);
            if name.eq_ignore_ascii_case(target_exe) && entry.th32_process_id != 0 {
                pids.push(entry.th32_process_id);
            }
            if unsafe { Process32NextW(snapshot.0, &mut entry) } == 0 {
                break;
            }
        }
        pids
    }

    fn load_nt_query_information_process() -> Option<NtQueryInformationProcessFn> {
        let module_name: Vec<u16> = "ntdll.dll\0".encode_utf16().collect();
        let module = unsafe { GetModuleHandleW(module_name.as_ptr()) };
        if module == 0 {
            return None;
        }
        let proc = unsafe { GetProcAddress(module, c"NtQueryInformationProcess".as_ptr()) };
        if proc.is_null() {
            return None;
        }
        // SAFETY: GetProcAddress returned the address of ntdll!NtQueryInformationProcess,
        // whose ABI matches NtQueryInformationProcessFn.
        Some(unsafe { std::mem::transmute::<*const c_void, NtQueryInformationProcessFn>(proc) })
    }

    /// Queries the command line via kernel `ProcessCommandLineInformation` (class 60)
    /// using only `PROCESS_QUERY_LIMITED_INFORMATION` — never reads target process memory.
    fn query_cmdline_native(pid: u32) -> NativeCmdline {
        let Some(nt_query) = load_nt_query_information_process() else {
            return NativeCmdline::Unavailable;
        };
        let raw_handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
        let Some(handle) = OwnedHandle::new(raw_handle) else {
            return if unsafe { GetLastError() } == ERROR_ACCESS_DENIED {
                NativeCmdline::AccessDenied
            } else {
                NativeCmdline::Unavailable
            };
        };

        let mut buf: Vec<usize> = vec![0; 512];
        for _ in 0..2 {
            let byte_len = buf.len() * size_of::<usize>();
            let mut ret_len: u32 = 0;
            let status = unsafe {
                nt_query(
                    handle.0,
                    PROCESS_COMMAND_LINE_INFORMATION,
                    buf.as_mut_ptr().cast(),
                    byte_len as u32,
                    &mut ret_len,
                )
            };
            if status == STATUS_SUCCESS {
                if byte_len < size_of::<UnicodeString>() {
                    return NativeCmdline::Unavailable;
                }
                let us = unsafe { &*buf.as_ptr().cast::<UnicodeString>() };
                if us.length == 0 || us.buffer.is_null() {
                    return NativeCmdline::Ok(String::new());
                }
                let base = buf.as_ptr() as usize;
                let end = base + byte_len;
                let ptr = us.buffer as usize;
                let len_bytes = usize::from(us.length);
                if ptr < base
                    || ptr.checked_add(len_bytes).is_none_or(|e| e > end)
                    || !ptr.is_multiple_of(align_of::<u16>())
                    || !len_bytes.is_multiple_of(2)
                {
                    return NativeCmdline::Unavailable;
                }
                let wide = unsafe { std::slice::from_raw_parts(us.buffer, len_bytes / 2) };
                return NativeCmdline::Ok(String::from_utf16_lossy(wide));
            }
            if matches!(
                status,
                STATUS_INFO_LENGTH_MISMATCH | STATUS_BUFFER_TOO_SMALL | STATUS_BUFFER_OVERFLOW
            ) {
                let needed = ret_len as usize;
                if needed == 0 || needed > MAX_CMDLINE_BYTES {
                    return NativeCmdline::Unavailable;
                }
                buf.resize(needed.div_ceil(size_of::<usize>()) + 16, 0);
                continue;
            }
            if status == STATUS_ACCESS_DENIED {
                return NativeCmdline::AccessDenied;
            }
            return NativeCmdline::Unavailable;
        }
        NativeCmdline::Unavailable
    }

    fn query_cmdline_cim() -> Vec<String> {
        let ps = std::env::var_os("SystemRoot")
            .map(|r| PathBuf::from(r).join(r"System32\WindowsPowerShell\v1.0\powershell.exe"))
            .filter(|p| p.is_file())
            .unwrap_or_else(|| PathBuf::from("powershell.exe"));
        let script = "[Console]::OutputEncoding=[Text.Encoding]::UTF8; \
                      Get-CimInstance -ClassName Win32_Process -Filter \"Name='LeagueClientUx.exe'\" \
                      | ForEach-Object { if ($_.CommandLine) { $_.CommandLine } }";
        let Ok(out) = Command::new(ps)
            .args(["-NoProfile", "-NonInteractive", "-Command", script])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
        else {
            return Vec::new();
        };
        if !out.status.success() {
            return Vec::new();
        }
        String::from_utf8_lossy(&out.stdout)
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .map(str::to_owned)
            .collect()
    }

    pub fn is_current_process_elevated() -> bool {
        let mut raw_token: Handle = 0;
        let ok = unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut raw_token) };
        if ok == 0 {
            return false;
        }
        let Some(token) = OwnedHandle::new(raw_token) else {
            return false;
        };
        let mut elevation = TokenElevation {
            token_is_elevated: 0,
        };
        let mut ret_len: Dword = 0;
        let ok = unsafe {
            GetTokenInformation(
                token.0,
                TOKEN_ELEVATION_CLASS,
                (&mut elevation as *mut TokenElevation).cast(),
                size_of::<TokenElevation>() as Dword,
                &mut ret_len,
            )
        };
        ok != 0 && elevation.token_is_elevated != 0
    }

    pub fn is_league_client_running() -> bool {
        !find_process_ids("LeagueClient.exe").is_empty()
    }

    pub fn query_ux_command_lines() -> CmdlineQuery {
        let pids = find_process_ids("LeagueClientUx.exe");
        if pids.is_empty() {
            return CmdlineQuery::ProcessNotFound;
        }
        let mut command_lines = Vec::new();
        let mut access_denied = false;
        for pid in &pids {
            match query_cmdline_native(*pid) {
                NativeCmdline::Ok(cmd) => {
                    if !cmd.trim().is_empty() {
                        command_lines.push(cmd);
                    }
                }
                NativeCmdline::AccessDenied => access_denied = true,
                NativeCmdline::Unavailable => {}
            }
        }
        let has_valid = command_lines
            .iter()
            .any(|cmd| parse_command_line(cmd).is_some());
        if !has_valid && (!access_denied || is_current_process_elevated()) {
            command_lines.extend(query_cmdline_cim());
        }
        CmdlineQuery::Found {
            ux_count: pids.len(),
            command_lines,
            access_denied,
        }
    }
}

#[cfg(not(windows))]
mod platform {
    use super::CmdlineQuery;

    pub fn is_current_process_elevated() -> bool {
        false
    }

    pub fn is_league_client_running() -> bool {
        false
    }

    pub fn query_ux_command_lines() -> CmdlineQuery {
        CmdlineQuery::ProcessNotFound
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lockfile_parsing() {
        for input in [
            "",
            "X:12:80:test:https",
            "LeagueClient:0:3000:test:https",
            "LeagueClient:12:0:test:https",
            "LeagueClient:12:65536:test:https",
            "LeagueClient:12:3000:test:http",
            "LeagueClient:12:3000::https",
            "LeagueClient:12:3000:bad token:https",
        ] {
            assert!(
                parse_lockfile(input).is_none(),
                "expected None for {input:?}"
            );
        }
        let creds = parse_lockfile("LeagueClient:12:3000:secret_tok:https\n").unwrap();
        assert_eq!(creds.port, 3000);
        assert_eq!(creds.auth_token(), "secret_tok");
        assert_eq!(creds.source, Source::Lockfile);
        assert!(!format!("{creds:?}").contains("secret_tok"));
    }

    #[test]
    fn cmdline_parsing_valid_variants() {
        let realistic = r#""E:\WeGameApps\英雄联盟\LeagueClient\LeagueClientUx.exe" "--riotclient-auth-token=riot_tok" "--riotclient-app-port=11111" "--region=TENCENT" "--remoting-auth-token=AbCd_1234-xyz" "--app-port=54321" "--install-directory=E:\WeGameApps\英雄联盟\LeagueClient" "--no-proxy-server""#;
        let creds = parse_command_line(realistic).unwrap();
        assert_eq!(creds.port, 54321);
        assert_eq!(creds.auth_token(), "AbCd_1234-xyz");
        assert_eq!(creds.source, Source::ProcessCmdline);
        assert!(!format!("{creds:?}").contains("AbCd_1234-xyz"));

        let reversed = "--app-port=8443 --locale=zh_CN --remoting-auth-token=tok_rev_99";
        let creds = parse_command_line(reversed).unwrap();
        assert_eq!(creds.port, 8443);
        assert_eq!(creds.auth_token(), "tok_rev_99");

        let quoted_values = r#""C:\Program Files\Riot Games\LeagueClientUx.exe" --app-port="61234" --remoting-auth-token="val-quoted_1""#;
        let creds = parse_command_line(quoted_values).unwrap();
        assert_eq!(creds.port, 61234);
        assert_eq!(creds.auth_token(), "val-quoted_1");
    }

    #[test]
    fn cmdline_parsing_invalid_and_boundaries() {
        for input in [
            "",
            r#""E:\WeGameApps\英雄联盟\LeagueClient\LeagueClientUx.exe""#,
            "--riotclient-app-port=12345 --riotclient-auth-token=abc",
            "--app-port=54321",
            "--remoting-auth-token=abc123",
            "--app-port=0 --remoting-auth-token=abc123",
            "--app-port=65536 --remoting-auth-token=abc123",
            "--app-port=999999 --remoting-auth-token=abc123",
            "--app-port=abc --remoting-auth-token=abc123",
            "--app-port=+54321 --remoting-auth-token=abc123",
            "--app-port=-1 --remoting-auth-token=abc123",
            "--app-port= --remoting-auth-token=abc123",
            "--app-port=54321 --remoting-auth-token=",
            "--app-port=54321 \"--remoting-auth-token=has space\"",
            "--app-port=54321 \"--remoting-auth-token=bad\ttab\"",
        ] {
            assert!(
                parse_command_line(input).is_none(),
                "expected None for {input:?}"
            );
        }
    }

    #[test]
    fn discover_prefers_lockfile_over_cmdline() {
        let lock = parse_lockfile("LeagueClient:100:4000:lock_pwd:https").unwrap();
        let creds = discover_with(
            || LockfileState::Valid(lock),
            || panic!("cmdline fallback should not run when lockfile is valid"),
            || false,
            || true,
        )
        .unwrap();
        assert_eq!(creds.port, 4000);
        assert_eq!(creds.source, Source::Lockfile);
    }

    #[test]
    fn discover_falls_back_when_lockfile_is_zero_bytes() {
        let tmp = std::env::temp_dir().join(format!(
            "aram_probe_empty_lockfile_{}.tmp",
            std::process::id()
        ));
        std::fs::write(&tmp, b"").unwrap();
        let state = read_lockfiles(&[&tmp]);
        let _ = std::fs::remove_file(&tmp);
        assert_eq!(state, LockfileState::Empty);

        let creds = discover_with(
            || state,
            || CmdlineQuery::Found {
                ux_count: 1,
                command_lines: vec![
                    "\"LeagueClientUx.exe\" \"--app-port=52000\" \"--remoting-auth-token=fb_tok\""
                        .into(),
                ],
                access_denied: false,
            },
            || true,
            || true,
        )
        .unwrap();
        assert_eq!(creds.port, 52000);
        assert_eq!(creds.auth_token(), "fb_tok");
        assert_eq!(creds.source, Source::ProcessCmdline);
    }

    #[test]
    fn discover_reports_elevation_required_when_denied_or_empty() {
        let err = discover_with(
            || LockfileState::Empty,
            || CmdlineQuery::Found {
                ux_count: 1,
                command_lines: Vec::new(),
                access_denied: true,
            },
            || false,
            || true,
        )
        .unwrap_err();
        assert_eq!(
            err,
            DiscoveryError::ElevationRequired {
                lockfile_empty: true,
                ux_process_count: 1,
            }
        );
        let msg = err.user_message();
        assert!(msg.contains("管理员权限"));
        assert!(msg.contains(r"dist\管理员实测LCU.cmd"));

        let err_empty = discover_with(
            || LockfileState::Empty,
            || CmdlineQuery::Found {
                ux_count: 2,
                command_lines: vec![String::new()],
                access_denied: false,
            },
            || false,
            || true,
        )
        .unwrap_err();
        assert_eq!(
            err_empty,
            DiscoveryError::ElevationRequired {
                lockfile_empty: true,
                ux_process_count: 2,
            }
        );
    }

    #[test]
    fn discover_elevated_without_params_is_not_elevation_error() {
        let err = discover_with(
            || LockfileState::Empty,
            || CmdlineQuery::Found {
                ux_count: 1,
                command_lines: vec!["\"LeagueClientUx.exe\" --starting".into()],
                access_denied: false,
            },
            || true,
            || true,
        )
        .unwrap_err();
        assert_eq!(
            err,
            DiscoveryError::CredentialsUnavailable {
                lockfile_empty: true,
                ux_process_running: true,
            }
        );
    }

    #[test]
    fn discover_client_not_running() {
        let err = discover_with(
            || LockfileState::MissingOrInvalid,
            || CmdlineQuery::ProcessNotFound,
            || false,
            || false,
        )
        .unwrap_err();
        assert_eq!(err, DiscoveryError::ClientNotRunning);
    }
}
