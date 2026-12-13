use crate::{
    avatar::{
        AvatarKey, DecodedAvatar, DecodedBackdrop, decode_circular_avatar, decode_profile_backdrop,
    },
    data::{LobbyInfo, Outcome, Player, lobby_info, mode, number, outcome, roster},
    lcu::{Credentials, DiscoveryError, Source, discover},
};
use reqwest::{Certificate, StatusCode, blocking::Client, redirect::Policy};
use serde_json::Value;
use std::{
    collections::{HashMap, HashSet},
    io::Read,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

const PHASE: &str = "/lol-gameflow/v1/gameflow-phase";
const SESSION: &str = "/lol-gameflow/v1/session";
const LOBBY: &str = "/lol-lobby/v2/lobby";
const ME: &str = "/lol-summoner/v1/current-summoner";
const PROFILE: &str = "/lol-summoner/v1/current-summoner/summoner-profile";
const EOG: &str = "/lol-end-of-game/v1/eog-stats-block";
const BACKDROP_MAX_WIDTH: u32 = 1280;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LcuConnectionState {
    Connected(Source),
    Waiting,
    ElevationRequired,
    Initializing,
}

#[derive(Clone, PartialEq, Eq)]
pub struct LcuLobbyMember {
    pub player: Player,
    pub leader: bool,
    pub side: Option<u16>,
    pub role_label: String,
}

#[derive(Clone, PartialEq, Eq)]
pub struct LcuSnapshot {
    pub connection: LcuConnectionState,
    pub status_hint: String,
    pub phase_raw: String,
    pub phase_label: String,
    pub mode_label: String,
    pub queue_id: u64,
    pub lobby_count: usize,
    pub lobby_members: Vec<LcuLobbyMember>,
    pub me_name: Option<String>,
    pub me_profile_icon_id: Option<u64>,
    pub active_game_id: Option<u64>,
}

impl Default for LcuSnapshot {
    fn default() -> Self {
        Self {
            connection: LcuConnectionState::Waiting,
            status_hint: "等待国服 LOL 客户端启动".into(),
            phase_raw: "None".into(),
            phase_label: "等待客户端".into(),
            mode_label: "未进入大厅".into(),
            queue_id: 0,
            lobby_count: 0,
            lobby_members: Vec::new(),
            me_name: None,
            me_profile_icon_id: None,
            active_game_id: None,
        }
    }
}

#[derive(Clone)]
pub enum LcuEvent {
    Snapshot(LcuSnapshot),
    AvatarLoaded {
        key: AvatarKey,
        avatar: DecodedAvatar,
    },
    ProfileBackdropLoaded {
        skin_id: u64,
        backdrop: DecodedBackdrop,
    },
    MatchOutcome {
        game_id: u64,
        mode_label: String,
        party: Vec<Player>,
        outcome: Outcome,
    },
}

pub fn phase_display(phase: &str) -> &'static str {
    match phase {
        "None" => "大厅外 / 空闲",
        "Lobby" => "组队大厅",
        "Matchmaking" => "匹配队列中",
        "ReadyCheck" => "等待确认对局",
        "ChampSelect" => "选人阶段",
        "GameStart" => "准备进入游戏",
        "InProgress" => "游戏中",
        "Reconnect" => "重新连接中",
        "WaitingForStats" => "等待赛后统计",
        "PreEndOfGame" => "结算准备中",
        "EndOfGame" => "赛后结算",
        "TerminatedInError" => "对局异常中断",
        _ => "连接中",
    }
}

fn friendly_discovery_hint(err: &DiscoveryError) -> (LcuConnectionState, String) {
    match err {
        DiscoveryError::ClientNotRunning => (
            LcuConnectionState::Waiting,
            "等待 WeGame 启动 LOL 客户端".into(),
        ),
        DiscoveryError::ElevationRequired { .. } => (
            LcuConnectionState::ElevationRequired,
            "LOL 客户端以管理员运行，请右键以管理员身份启动本工具".into(),
        ),
        DiscoveryError::CredentialsUnavailable { .. } => (
            LcuConnectionState::Initializing,
            "检测到 LOL 客户端正在初始化，等待就绪".into(),
        ),
    }
}

fn parse_side_from_role(role: &str) -> Option<u16> {
    if role.starts_with("蓝方") {
        Some(100)
    } else if role.starts_with("红方") {
        Some(200)
    } else {
        None
    }
}

fn clean_mode_label(info: &LobbyInfo) -> String {
    let base = info
        .mode_label
        .split(" (")
        .next()
        .unwrap_or(&info.mode_label);
    if base.starts_with("自定义") {
        "自定义房间".into()
    } else {
        base.to_owned()
    }
}

pub fn detect_lockfile_paths(dir: Option<PathBuf>) -> Vec<PathBuf> {
    if let Some(dir) = dir {
        return vec![dir.join("lockfile")];
    }
    let mut list = vec![];
    for drive in 'C'..='Z' {
        for folder in [
            r"WeGameApps\英雄联盟",
            r"WeGameApps\鑻遍泟鑱旂洘",
            r"英雄联盟",
            r"腾讯游戏\英雄联盟",
        ] {
            let path = PathBuf::from(format!(r"{drive}:\{folder}\LeagueClient"));
            if path.join("LeagueClient.exe").is_file() {
                list.push(path.join("lockfile"));
            }
        }
    }
    list
}

fn build_client() -> Client {
    let ca = Certificate::from_pem(include_bytes!("../certs/riotgames.pem")).expect("证书格式无效");
    Client::builder()
        .tls_built_in_root_certs(false)
        .add_root_certificate(ca)
        .https_only(true)
        .redirect(Policy::none())
        .no_proxy()
        .timeout(Duration::from_secs(3))
        .build()
        .expect("初始化本机 HTTPS 失败")
}

fn get_json(creds: &Credentials, client: &Client, path: &str) -> Result<Value, String> {
    let response = client
        .get(format!("https://127.0.0.1:{}{}", creds.port, path))
        .basic_auth("riot", Some(creds.auth_token()))
        .send()
        .map_err(|e| {
            if e.is_timeout() {
                "请求超时"
            } else {
                "无法连接本机客户端或证书校验失败"
            }
            .to_owned()
        })?;
    if !response.status().is_success() {
        return Err(format!("HTTP {}", response.status().as_u16()));
    }
    serde_json::from_reader(response.take(8 * 1024 * 1024)).map_err(|_| "响应格式不符".to_owned())
}

fn get_bytes(
    creds: &Credentials,
    client: &Client,
    path: &str,
    max_bytes: u64,
) -> Result<Vec<u8>, Option<StatusCode>> {
    let response = client
        .get(format!("https://127.0.0.1:{}{}", creds.port, path))
        .basic_auth("riot", Some(creds.auth_token()))
        .send()
        .map_err(|_| None)?;
    if !response.status().is_success() {
        return Err(Some(response.status()));
    }
    let mut buf = Vec::new();
    response
        .take(max_bytes)
        .read_to_end(&mut buf)
        .map_err(|_| None)?;
    Ok(buf)
}

pub fn normalize_lcu_asset_path(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.contains("://")
        || trimmed.contains("..")
        || trimmed.chars().any(|c| c.is_control() || c.is_whitespace())
    {
        return None;
    }
    if trimmed.starts_with('/') {
        Some(trimmed.to_owned())
    } else {
        Some(format!("/{trimmed}"))
    }
}

pub fn parse_profile_background_skin_id(v: &Value) -> Option<u64> {
    number(&v["backgroundSkinId"]).filter(|&id| id > 0)
}

pub fn parse_champion_skin_splash_path(
    v: &Value,
    skin_id: u64,
) -> Option<(String, Option<String>)> {
    let skins = v["skins"].as_array()?;
    let skin = skins
        .iter()
        .find(|s| number(&s["id"]) == Some(skin_id))
        .or_else(|| skins.first())?;
    let skin_name = skin["name"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.chars().filter(|c| !c.is_control()).take(48).collect());
    let path = skin["uncenteredSplashPath"]
        .as_str()
        .and_then(normalize_lcu_asset_path)
        .or_else(|| {
            skin["splashPath"]
                .as_str()
                .and_then(normalize_lcu_asset_path)
        })?;
    Some((path, skin_name))
}

fn fetch_profile_backdrop_bytes(
    creds: &Credentials,
    client: &Client,
    skin_id: u64,
) -> Option<(Vec<u8>, Option<String>)> {
    if skin_id == 0 {
        return None;
    }
    let champion_id = skin_id / 1000;
    let mut skin_name = None;

    if champion_id > 0 {
        let champ_json_path = format!("/lol-game-data/assets/v1/champions/{champion_id}.json");
        if let Ok(champ_val) = get_json(creds, client, &champ_json_path)
            && let Some((splash_path, parsed_name)) =
                parse_champion_skin_splash_path(&champ_val, skin_id)
        {
            skin_name = parsed_name;
            if let Ok(bytes) = get_bytes(creds, client, &splash_path, 8 * 1024 * 1024)
                && !bytes.is_empty()
            {
                return Some((bytes, skin_name));
            }
        }

        let fallback_path =
            format!("/lol-game-data/assets/v1/champion-splashes/{champion_id}/{skin_id}.jpg");
        if let Ok(bytes) = get_bytes(creds, client, &fallback_path, 8 * 1024 * 1024)
            && !bytes.is_empty()
        {
            return Some((bytes, skin_name));
        }
    }
    None
}

fn fetch_avatar_bytes(creds: &Credentials, client: &Client, key: AvatarKey) -> Option<Vec<u8>> {
    match key {
        AvatarKey::Summoner(id) if id > 0 => {
            let jpg_path = format!("/lol-game-data/assets/v1/profile-icons/{id}.jpg");
            match get_bytes(creds, client, &jpg_path, 2 * 1024 * 1024) {
                Ok(bytes) => Some(bytes),
                Err(Some(StatusCode::NOT_FOUND)) => {
                    let png_path = format!("/lol-game-data/assets/v1/profile-icons/{id}.png");
                    get_bytes(creds, client, &png_path, 2 * 1024 * 1024).ok()
                }
                Err(_) => None,
            }
        }
        AvatarKey::Champion(id) if id > 0 => {
            let png_path = format!("/lol-game-data/assets/v1/champion-icons/{id}.png");
            get_bytes(creds, client, &png_path, 2 * 1024 * 1024).ok()
        }
        _ => None,
    }
}

#[derive(Clone, Debug)]
pub struct LiveBackdropProbe {
    pub skin_id: u64,
    pub skin_name: Option<String>,
    pub raw_bytes: usize,
    pub source_width: u32,
    pub source_height: u32,
    pub decoded_width: u32,
    pub decoded_height: u32,
    pub fetch_ms: u128,
}

/// One-shot live probe to verify local LCU profile backgroundSkinId + splash art fetch & decode.
pub fn probe_profile_backdrop_once(dir: Option<PathBuf>) -> Result<LiveBackdropProbe, String> {
    let paths = detect_lockfile_paths(dir);
    let creds = discover(&paths).map_err(|e| e.user_message())?;
    let client = build_client();
    let t0 = Instant::now();
    let profile_val = get_json(&creds, &client, PROFILE)?;
    let skin_id = parse_profile_background_skin_id(&profile_val)
        .ok_or("当前召唤师未设置生涯皮肤背景 (backgroundSkinId=0)")?;
    let (bytes, skin_name) = fetch_profile_backdrop_bytes(&creds, &client, skin_id)
        .ok_or_else(|| format!("本地 LCU 拉取生涯原画 skinId={skin_id} 失败"))?;
    let raw_bytes = bytes.len();
    let decoded =
        decode_profile_backdrop(&bytes, BACKDROP_MAX_WIDTH, skin_name).ok_or("生涯原画解码失败")?;
    let fetch_ms = t0.elapsed().as_millis();
    Ok(LiveBackdropProbe {
        skin_id,
        skin_name: decoded.skin_name,
        raw_bytes,
        source_width: decoded.source_width,
        source_height: decoded.source_height,
        decoded_width: decoded.width,
        decoded_height: decoded.height,
        fetch_ms,
    })
}

#[derive(Clone, Debug)]
pub struct LiveAvatarProbe {
    pub profile_icon_id: u64,
    pub raw_bytes: usize,
    pub source_width: u32,
    pub source_height: u32,
    pub decoded_width: u32,
    pub decoded_height: u32,
    pub fetch_ms: u128,
}

/// One-shot live probe to verify local LCU profileIconId + binary JPG/PNG fetch & decode.
pub fn probe_current_avatar_once(dir: Option<PathBuf>) -> Result<LiveAvatarProbe, String> {
    let paths = detect_lockfile_paths(dir);
    let creds = discover(&paths).map_err(|e| e.user_message())?;
    let client = build_client();
    let me_val = get_json(&creds, &client, ME)?;
    let me = Player::read(&me_val).ok_or("未检测到已登录召唤师")?;
    let icon_id = me.profile_icon_id.ok_or("当前召唤师缺少 profileIconId")?;
    let t0 = Instant::now();
    let bytes = fetch_avatar_bytes(&creds, &client, AvatarKey::Summoner(icon_id))
        .ok_or_else(|| format!("本地 LCU 拉取头像 {icon_id} 失败"))?;
    let fetch_ms = t0.elapsed().as_millis();
    let raw_bytes = bytes.len();
    let decoded = decode_circular_avatar(&bytes, AvatarKey::Summoner(icon_id).target_dim())
        .ok_or("头像解码失败")?;
    Ok(LiveAvatarProbe {
        profile_icon_id: icon_id,
        raw_bytes,
        source_width: decoded.source_width,
        source_height: decoded.source_height,
        decoded_width: decoded.width,
        decoded_height: decoded.height,
        fetch_ms,
    })
}

struct ActiveMatch {
    id: u64,
    mode_label: String,
    party: Vec<Player>,
    started: Option<Instant>,
    tries: u8,
    next: Instant,
}

impl ActiveMatch {
    fn poll(&mut self, get: &impl Fn(&str) -> Result<Value, String>) -> (bool, Option<LcuEvent>) {
        let _start = *self.started.get_or_insert_with(Instant::now);
        if Instant::now() < self.next {
            return (false, None);
        }
        self.tries += 1;
        let history = format!("/lol-match-history/v1/games/{}", self.id);
        for url in [EOG, history.as_str()] {
            if url != EOG && self.tries < 3 {
                continue;
            }
            let Ok(v) = get(url) else {
                continue;
            };
            let Some(result) = outcome(&v, self.id, &self.party) else {
                continue;
            };
            return (
                true,
                Some(LcuEvent::MatchOutcome {
                    game_id: self.id,
                    mode_label: self.mode_label.clone(),
                    party: self.party.clone(),
                    outcome: result,
                }),
            );
        }
        if self.tries >= 16 {
            return (true, None);
        }
        self.next = Instant::now()
            + Duration::from_millis(match self.tries {
                1..=3 => 500,
                4..=8 => 1500,
                _ => 4000,
            });
        (false, None)
    }
}

struct WatcherState {
    me: Option<Player>,
    party: Vec<Player>,
    lobby_members: Vec<LcuLobbyMember>,
    summoner_cache: HashMap<String, (Option<String>, Option<u64>)>,
    mode_label: String,
    queue_id: u64,
    active: Option<ActiveMatch>,
    last_phase: String,
    last_game: u64,
}

impl Default for WatcherState {
    fn default() -> Self {
        Self {
            me: None,
            party: Vec::new(),
            lobby_members: Vec::new(),
            summoner_cache: HashMap::new(),
            mode_label: "未进入大厅".into(),
            queue_id: 0,
            active: None,
            last_phase: String::new(),
            last_game: 0,
        }
    }
}

fn is_safe_path_segment(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 128
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
}

impl WatcherState {
    fn enrich_player(&mut self, player: &mut Player, get: &impl Fn(&str) -> Result<Value, String>) {
        if player.label != "未命名" && player.profile_icon_id.is_some() {
            return;
        }
        if let Some(me) = self.me.as_ref().filter(|me| me.matches(player)) {
            if player.label == "未命名" {
                player.label = me.label.clone();
            }
            if player.profile_icon_id.is_none() {
                player.profile_icon_id = me.profile_icon_id;
            }
            if player.label != "未命名" && player.profile_icon_id.is_some() {
                return;
            }
        }
        let cache_key = if let Some(puuid) = player.puuid() {
            format!("puuid:{puuid}")
        } else if let Some(id) = player.summoner_id() {
            format!("id:{id}")
        } else {
            return;
        };

        if let Some((cached_label, cached_icon)) = self.summoner_cache.get(&cache_key) {
            if player.label == "未命名"
                && let Some(lbl) = cached_label
            {
                player.label = lbl.clone();
            }
            if player.profile_icon_id.is_none() {
                player.profile_icon_id = *cached_icon;
            }
            return;
        }

        let fetched = player
            .puuid()
            .filter(|p| is_safe_path_segment(p))
            .and_then(|puuid| get(&format!("/lol-summoner/v2/summoners/puuid/{puuid}")).ok())
            .or_else(|| {
                player
                    .summoner_id()
                    .and_then(|id| get(&format!("/lol-summoner/v1/summoners/{id}")).ok())
            })
            .and_then(|v| Player::read(&v));

        if let Some(full) = fetched {
            let lbl = (full.label != "未命名").then_some(full.label);
            let icon = full.profile_icon_id;
            if player.label == "未命名"
                && let Some(l) = &lbl
            {
                player.label = l.clone();
            }
            if player.profile_icon_id.is_none() {
                player.profile_icon_id = icon;
            }
            if self.summoner_cache.len() >= 128 {
                self.summoner_cache.clear();
            }
            self.summoner_cache.insert(cache_key, (lbl, icon));
        } else {
            // Cache negative lookup briefly within session to prevent poll storms
            if self.summoner_cache.len() >= 128 {
                self.summoner_cache.clear();
            }
            self.summoner_cache.insert(cache_key, (None, None));
        }
    }
    fn update(
        &mut self,
        source: Source,
        get: impl Fn(&str) -> Result<Value, String>,
    ) -> Result<(u64, LcuSnapshot, Option<LcuEvent>), String> {
        let phase_val = get(PHASE)?;
        let phase = phase_val.as_str().ok_or("未知游戏阶段")?;
        let changed = phase != self.last_phase;
        if changed {
            self.last_phase = phase.to_owned();
        }

        if self.me.is_none() || (changed && matches!(phase, "Lobby" | "None")) {
            let me_val = get(ME)?;
            let me = Player::read(&me_val).ok_or("等待登录")?;
            if self.me.as_ref().is_none_or(|old| !me.matches(old)) {
                self.party.clear();
                self.lobby_members.clear();
                self.active = None;
                self.last_game = 0;
            }
            self.me = Some(me);
        }

        if matches!(phase, "Lobby" | "Matchmaking" | "ReadyCheck") {
            if let Ok(lobby_val) = get(LOBBY) {
                let mut next_party = roster(&lobby_val).filter(|members| {
                    self.me
                        .as_ref()
                        .is_some_and(|me| members.iter().any(|p| p.matches(me)))
                });
                if let Some(mut info) = lobby_info(&lobby_val) {
                    for m in &mut info.members {
                        self.enrich_player(&mut m.player, &get);
                    }
                    if let Some(party) = &mut next_party {
                        for p in party.iter_mut() {
                            if let Some(m) = info.members.iter().find(|m| m.player.matches(p)) {
                                if p.label == "未命名" {
                                    p.label = m.player.label.clone();
                                }
                                if p.profile_icon_id.is_none() {
                                    p.profile_icon_id = m.player.profile_icon_id;
                                }
                            }
                        }
                    }
                    self.queue_id = info.queue_id;
                    self.mode_label = clean_mode_label(&info);
                    self.lobby_members = info
                        .members
                        .into_iter()
                        .map(|m| LcuLobbyMember {
                            side: parse_side_from_role(&m.role),
                            player: m.player,
                            leader: m.leader,
                            role_label: m.role,
                        })
                        .collect();
                }
                if let Some(next_party) = next_party {
                    self.party = next_party;
                } else if phase == "Lobby" {
                    self.party.clear();
                }
            } else if phase == "Lobby" {
                self.party.clear();
                self.lobby_members.clear();
                self.mode_label = "未进入大厅".into();
                self.queue_id = 0;
            }
        }

        if phase == "None" {
            self.party.clear();
            self.lobby_members.clear();
            self.mode_label = "未进入大厅".into();
            self.queue_id = 0;
        }

        let live = matches!(phase, "InProgress" | "Reconnect");
        let ended = matches!(phase, "WaitingForStats" | "PreEndOfGame" | "EndOfGame");
        if (live || ended)
            && self.active.is_none()
            && (changed || self.last_game == 0)
            && let Ok(session) = get(SESSION)
        {
            let data = &session["gameData"];
            if let Some(id) = number(&data["gameId"]).filter(|id| *id > 0)
                && id != self.last_game
            {
                let queue = number(&data["queue"]["id"]).unwrap_or(0);
                let custom = data["isCustomGame"] == true || data["queue"]["isCustom"] == true;
                let m_label = if custom {
                    "自定义房间".to_owned()
                } else {
                    mode(queue, false).to_owned()
                };
                self.last_game = id;
                self.queue_id = queue;
                self.mode_label = m_label.clone();
                if custom || matches!(queue, 450 | 2400) {
                    let mut party = self.party.clone();
                    if party.is_empty()
                        && let Some(me) = self.me.clone()
                    {
                        party.push(me);
                    }
                    if !party.is_empty() {
                        self.active = Some(ActiveMatch {
                            id,
                            mode_label: m_label,
                            party,
                            started: None,
                            tries: 0,
                            next: Instant::now(),
                        });
                    }
                }
            }
        }

        let mut outcome_event = None;
        let mut override_wait = None;
        if let Some(game) = &mut self.active {
            if live && game.started.is_some() {
                game.started = None;
                game.tries = 0;
                game.next = Instant::now();
            }
            if phase == "TerminatedInError" || phase == "ChampSelect" {
                self.active = None;
            } else if !live
                && (ended
                    || matches!(phase, "Lobby" | "None" | "Matchmaking" | "ReadyCheck")
                    || game.started.is_some())
            {
                let (done, evt) = game.poll(&get);
                outcome_event = evt;
                if done {
                    self.active = None;
                } else {
                    override_wait = Some(500);
                }
            }
        }

        let snapshot = LcuSnapshot {
            connection: LcuConnectionState::Connected(source),
            status_hint: match source {
                Source::Lockfile => "已连接国服客户端".into(),
                Source::ProcessCmdline => "已连接国服客户端（免管理员通道）".into(),
            },
            phase_raw: phase.to_owned(),
            phase_label: phase_display(phase).to_owned(),
            mode_label: self.mode_label.clone(),
            queue_id: self.queue_id,
            lobby_count: self.lobby_members.len(),
            lobby_members: self.lobby_members.clone(),
            me_name: self.me.as_ref().map(|m| m.label.clone()),
            me_profile_icon_id: self.me.as_ref().and_then(|m| m.profile_icon_id),
            active_game_id: self.active.as_ref().map(|a| a.id),
        };

        let wait_ms = override_wait.unwrap_or(if live {
            2000
        } else if phase == "None" {
            3000
        } else {
            1000
        });
        Ok((wait_ms, snapshot, outcome_event))
    }
}

enum BgCommand {
    Refresh,
    FetchAvatar(AvatarKey),
    Stop,
}

pub struct LcuHandle {
    stop: Arc<AtomicBool>,
    cmd_tx: mpsc::Sender<BgCommand>,
}

impl LcuHandle {
    pub fn request_refresh(&self) {
        let _ = self.cmd_tx.send(BgCommand::Refresh);
    }

    pub fn request_avatar(&self, key: AvatarKey) {
        let _ = self.cmd_tx.send(BgCommand::FetchAvatar(key));
    }

    pub fn stop(&self) {
        self.stop.store(true, Ordering::Relaxed);
        let _ = self.cmd_tx.send(BgCommand::Stop);
    }
}

impl Drop for LcuHandle {
    fn drop(&mut self) {
        self.stop();
    }
}

pub fn spawn_background_poller<F>(dir: Option<PathBuf>, mut on_event: F) -> LcuHandle
where
    F: FnMut(LcuEvent) + Send + 'static,
{
    let stop = Arc::new(AtomicBool::new(false));
    let stop_bg = Arc::clone(&stop);
    let (cmd_tx, cmd_rx) = mpsc::channel::<BgCommand>();

    std::thread::Builder::new()
        .name("lcu-poller".into())
        .spawn(move || {
            let paths = detect_lockfile_paths(dir);
            let client = build_client();
            let mut state = WatcherState::default();
            let mut creds: Option<Credentials> = None;
            let mut check_at = Instant::now();
            let mut last_sent: Option<LcuSnapshot> = None;
            let mut pending_avatars: Vec<AvatarKey> = Vec::new();
            let mut delivered_avatars: HashSet<AvatarKey> = HashSet::new();
            let mut failed_avatars: HashSet<AvatarKey> = HashSet::new();
            let mut last_backdrop_skin_id: Option<u64> = None;
            let mut failed_backdrop_skin_id: Option<u64> = None;
            let mut next_profile_check = Instant::now();

            let enqueue_avatar = |queue: &mut Vec<AvatarKey>,
                                  delivered: &HashSet<AvatarKey>,
                                  failed: &HashSet<AvatarKey>,
                                  key: AvatarKey| {
                if !delivered.contains(&key) && !failed.contains(&key) && !queue.contains(&key) {
                    queue.push(key);
                }
            };

            while !stop_bg.load(Ordering::Relaxed) {
                while let Ok(cmd) = cmd_rx.try_recv() {
                    match cmd {
                        BgCommand::Refresh => {
                            check_at = Instant::now();
                            next_profile_check = Instant::now();
                            failed_backdrop_skin_id = None;
                        }
                        BgCommand::FetchAvatar(key) => {
                            enqueue_avatar(
                                &mut pending_avatars,
                                &delivered_avatars,
                                &failed_avatars,
                                key,
                            );
                        }
                        BgCommand::Stop => return,
                    }
                }

                if creds.is_none() && Instant::now() >= check_at {
                    match discover(&paths) {
                        Ok(found) => {
                            state = WatcherState::default();
                            failed_avatars.clear();
                            failed_backdrop_skin_id = None;
                            next_profile_check = Instant::now();
                            creds = Some(found);
                        }
                        Err(err) => {
                            check_at = Instant::now() + Duration::from_secs(15);
                            let (conn, hint) = friendly_discovery_hint(&err);
                            let snap = LcuSnapshot {
                                connection: conn,
                                status_hint: hint,
                                phase_raw: "None".into(),
                                phase_label: match conn {
                                    LcuConnectionState::ElevationRequired => {
                                        "需要管理员权限".into()
                                    }
                                    LcuConnectionState::Initializing => "客户端启动中".into(),
                                    _ => "等待客户端".into(),
                                },
                                ..LcuSnapshot::default()
                            };
                            if last_sent.as_ref() != Some(&snap) {
                                last_sent = Some(snap.clone());
                                on_event(LcuEvent::Snapshot(snap));
                            }
                            if let Ok(cmd) = cmd_rx.recv_timeout(Duration::from_millis(3000)) {
                                match cmd {
                                    BgCommand::Refresh => {
                                        check_at = Instant::now();
                                        next_profile_check = Instant::now();
                                        failed_backdrop_skin_id = None;
                                    }
                                    BgCommand::FetchAvatar(key) => {
                                        enqueue_avatar(
                                            &mut pending_avatars,
                                            &delivered_avatars,
                                            &failed_avatars,
                                            key,
                                        );
                                    }
                                    BgCommand::Stop => return,
                                }
                            }
                            continue;
                        }
                    }
                }

                let wait_ms = if let Some(api) = &creds {
                    let result = state.update(api.source, |path| get_json(api, &client, path));
                    match result {
                        Ok((ms, snap, maybe_outcome)) => {
                            if let Some(icon_id) = snap.me_profile_icon_id {
                                enqueue_avatar(
                                    &mut pending_avatars,
                                    &delivered_avatars,
                                    &failed_avatars,
                                    AvatarKey::Summoner(icon_id),
                                );
                            }
                            for m in &snap.lobby_members {
                                if let Some(icon_id) = m.player.profile_icon_id {
                                    enqueue_avatar(
                                        &mut pending_avatars,
                                        &delivered_avatars,
                                        &failed_avatars,
                                        AvatarKey::Summoner(icon_id),
                                    );
                                }
                            }
                            if let Some(LcuEvent::MatchOutcome {
                                outcome: Outcome::Scores(ref damages),
                                ..
                            }) = maybe_outcome
                            {
                                for d in damages {
                                    if d.champion > 0 {
                                        enqueue_avatar(
                                            &mut pending_avatars,
                                            &delivered_avatars,
                                            &failed_avatars,
                                            AvatarKey::Champion(d.champion),
                                        );
                                    }
                                }
                            }

                            if last_sent.as_ref() != Some(&snap) {
                                last_sent = Some(snap.clone());
                                on_event(LcuEvent::Snapshot(snap));
                            }
                            if let Some(evt) = maybe_outcome {
                                on_event(evt);
                            }

                            // Drain pending local LCU avatar fetches (fast local 127.0.0.1 loopback)
                            let mut fetched_this_tick = 0usize;
                            while !pending_avatars.is_empty() && fetched_this_tick < 12 {
                                let key = pending_avatars.remove(0);
                                if delivered_avatars.contains(&key) || failed_avatars.contains(&key)
                                {
                                    continue;
                                }
                                if let Some(bytes) = fetch_avatar_bytes(api, &client, key)
                                    && let Some(avatar) =
                                        decode_circular_avatar(&bytes, key.target_dim())
                                {
                                    delivered_avatars.insert(key);
                                    on_event(LcuEvent::AvatarLoaded { key, avatar });
                                } else {
                                    failed_avatars.insert(key);
                                }
                                fetched_this_tick += 1;
                            }

                            // Periodically check current summoner profile backgroundSkinId (zero external network)
                            if Instant::now() >= next_profile_check {
                                next_profile_check = Instant::now() + Duration::from_secs(10);
                                if let Ok(profile_val) = get_json(api, &client, PROFILE)
                                    && let Some(skin_id) =
                                        parse_profile_background_skin_id(&profile_val)
                                    && last_backdrop_skin_id != Some(skin_id)
                                    && failed_backdrop_skin_id != Some(skin_id)
                                {
                                    if let Some((bytes, skin_name)) =
                                        fetch_profile_backdrop_bytes(api, &client, skin_id)
                                        && let Some(backdrop) = decode_profile_backdrop(
                                            &bytes,
                                            BACKDROP_MAX_WIDTH,
                                            skin_name,
                                        )
                                    {
                                        last_backdrop_skin_id = Some(skin_id);
                                        failed_backdrop_skin_id = None;
                                        on_event(LcuEvent::ProfileBackdropLoaded {
                                            skin_id,
                                            backdrop,
                                        });
                                    } else {
                                        failed_backdrop_skin_id = Some(skin_id);
                                    }
                                }
                            }

                            if !pending_avatars.is_empty() { 80 } else { ms }
                        }
                        Err(err) => {
                            if matches!(
                                err.as_str(),
                                "无法连接本机客户端或证书校验失败"
                                    | "请求超时"
                                    | "HTTP 401"
                                    | "HTTP 403"
                            ) {
                                match discover(&paths) {
                                    Ok(new_creds) if creds.as_ref() != Some(&new_creds) => {
                                        state = WatcherState::default();
                                        failed_avatars.clear();
                                        failed_backdrop_skin_id = None;
                                        next_profile_check = Instant::now();
                                        creds = Some(new_creds);
                                    }
                                    Ok(_) => {}
                                    Err(disc_err) => {
                                        creds = None;
                                        check_at = Instant::now() + Duration::from_secs(5);
                                        let (conn, hint) = friendly_discovery_hint(&disc_err);
                                        let snap = LcuSnapshot {
                                            connection: conn,
                                            status_hint: hint,
                                            phase_raw: "None".into(),
                                            phase_label: "等待客户端".into(),
                                            ..LcuSnapshot::default()
                                        };
                                        if last_sent.as_ref() != Some(&snap) {
                                            last_sent = Some(snap.clone());
                                            on_event(LcuEvent::Snapshot(snap));
                                        }
                                    }
                                }
                            }
                            3000
                        }
                    }
                } else {
                    3000
                };

                if let Ok(cmd) = cmd_rx.recv_timeout(Duration::from_millis(wait_ms)) {
                    match cmd {
                        BgCommand::Refresh => {
                            if creds.is_none() {
                                check_at = Instant::now();
                            }
                            next_profile_check = Instant::now();
                            failed_backdrop_skin_id = None;
                        }
                        BgCommand::FetchAvatar(key) => {
                            enqueue_avatar(
                                &mut pending_avatars,
                                &delivered_avatars,
                                &failed_avatars,
                                key,
                            );
                        }
                        BgCommand::Stop => return,
                    }
                }
            }
        })
        .expect("启动 LCU 后台监听线程失败");

    LcuHandle { stop, cmd_tx }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parses_profile_background_skin_id() {
        assert_eq!(
            parse_profile_background_skin_id(&json!({"backgroundSkinId": 103027})),
            Some(103027)
        );
        assert_eq!(
            parse_profile_background_skin_id(&json!({"backgroundSkinId": "222004"})),
            Some(222004)
        );
        assert_eq!(
            parse_profile_background_skin_id(&json!({"backgroundSkinId": 0})),
            None
        );
        assert_eq!(parse_profile_background_skin_id(&json!({})), None);
    }

    #[test]
    fn parses_champion_skin_splash_paths_with_fallbacks() {
        let champ = json!({
            "id": 103,
            "skins": [
                {
                    "id": 103000,
                    "name": "九尾妖狐",
                    "splashPath": "/lol-game-data/assets/v1/champion-splashes/103/103000.jpg",
                    "uncenteredSplashPath": "/lol-game-data/assets/v1/champion-splashes/uncentered/103/103000.jpg"
                },
                {
                    "id": 103027,
                    "name": "灵魂莲华 阿狸",
                    "splashPath": "lol-game-data/assets/v1/champion-splashes/103/103027.jpg",
                    "uncenteredSplashPath": "/lol-game-data/assets/v1/champion-splashes/uncentered/103/103027.jpg"
                },
                {
                    "id": 103028,
                    "name": "K/DA ALL OUT 阿狸",
                    "splashPath": "lol-game-data/assets/v1/champion-splashes/103/103028.jpg",
                    "uncenteredSplashPath": ""
                }
            ]
        });

        // Prefers uncenteredSplashPath for exact skin_id match
        let (path, name) = parse_champion_skin_splash_path(&champ, 103027).unwrap();
        assert_eq!(
            path,
            "/lol-game-data/assets/v1/champion-splashes/uncentered/103/103027.jpg"
        );
        assert_eq!(name.as_deref(), Some("灵魂莲华 阿狸"));

        // Falls back to splashPath and prepends leading '/'
        let (path2, name2) = parse_champion_skin_splash_path(&champ, 103028).unwrap();
        assert_eq!(
            path2,
            "/lol-game-data/assets/v1/champion-splashes/103/103028.jpg"
        );
        assert_eq!(name2.as_deref(), Some("K/DA ALL OUT 阿狸"));

        // Unknown skin id falls back to skins[0]
        let (path0, name0) = parse_champion_skin_splash_path(&champ, 103999).unwrap();
        assert_eq!(
            path0,
            "/lol-game-data/assets/v1/champion-splashes/uncentered/103/103000.jpg"
        );
        assert_eq!(name0.as_deref(), Some("九尾妖狐"));

        // Rejects external URLs or directory traversal
        assert!(normalize_lcu_asset_path("https://example.com/a.jpg").is_none());
        assert!(normalize_lcu_asset_path("/../etc/passwd").is_none());
        assert!(normalize_lcu_asset_path("   ").is_none());
    }
}
