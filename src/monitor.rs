use aram_probe::{
    data::{LobbyInfo, Outcome, Player, lobby_info, mode, number, outcome, roster},
    lcu::{Credentials, discover},
};
use reqwest::{Certificate, blocking::Client, redirect::Policy};
use serde_json::Value;
use std::{
    io::Read,
    path::PathBuf,
    thread::sleep,
    time::{Duration, Instant},
};

const PHASE: &str = "/lol-gameflow/v1/gameflow-phase";
const SESSION: &str = "/lol-gameflow/v1/session";
const LOBBY: &str = "/lol-lobby/v2/lobby";
const ME: &str = "/lol-summoner/v1/current-summoner";
const EOG: &str = "/lol-end-of-game/v1/eog-stats-block";

fn get_json_timed(
    creds: &Credentials,
    client: &Client,
    path: &str,
) -> Result<(Value, u128), String> {
    let started = Instant::now();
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
    let val = serde_json::from_reader(response.take(8 * 1024 * 1024))
        .map_err(|_| "响应格式不符".to_owned())?;
    Ok((val, started.elapsed().as_millis()))
}

fn paths(dir: Option<PathBuf>) -> Vec<PathBuf> {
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
                println!("检测到安装目录 {}", path.display());
                list.push(path.join("lockfile"));
            }
        }
    }
    list
}

fn format_lobby_header(info: &LobbyInfo) -> String {
    let map_desc = match (info.map_label, info.map_id) {
        (Some(name), Some(id)) => format!("{name}({id})"),
        (None, Some(id)) => format!("地图 {id}"),
        _ => "未知地图".to_owned(),
    };
    if info.spectators > 0 {
        format!(
            "大厅 {} · 队列 {} · 地图 {} · {} 人（观战 {} 人）",
            info.mode_label,
            info.queue_id,
            map_desc,
            info.members.len(),
            info.spectators
        )
    } else {
        format!(
            "大厅 {} · 队列 {} · 地图 {} · {} 人",
            info.mode_label,
            info.queue_id,
            map_desc,
            info.members.len()
        )
    }
}

struct Match {
    id: u64,
    party: Vec<Player>,
    started: Option<Instant>,
    tries: u8,
    next: Instant,
}
impl Match {
    fn poll(&mut self, get: &impl Fn(&str) -> Result<(Value, u128), String>) -> bool {
        let start = *self.started.get_or_insert_with(Instant::now);
        if Instant::now() < self.next {
            return false;
        }
        self.tries += 1;
        let history = format!("/lol-match-history/v1/games/{}", self.id);
        let mut errors = vec![];
        for (name, url) in [("结算", EOG), ("战绩", history.as_str())] {
            if url != EOG && self.tries < 3 {
                continue;
            }
            let (v, _) = match get(url) {
                Err(msg) => {
                    errors.push(format!("{name} {msg}"));
                    continue;
                }
                Ok(v) => v,
            };
            let Some(result) = outcome(&v, self.id, &self.party) else {
                errors.push(format!("{name} 对局编号、人员或伤害数据不完整"));
                continue;
            };
            println!(
                "对局 {} · 来源 {} · 检测到结束阶段至取数 {} ms",
                self.id,
                name,
                start.elapsed().as_millis()
            );
            match result {
                Outcome::Remake => {
                    println!("检测到无效对局或提前结束标志，请核对是否重开。本次跳过。")
                }
                Outcome::Scores(scores) => {
                    println!("已匹配 {} 人，以下为实际对英雄伤害。", scores.len());
                    for (p, d) in self.party.iter().zip(scores) {
                        println!(
                            "{}  {}  英雄 ID {}  伤害 {}",
                            if d.side == 100 { "蓝方" } else { "红方" },
                            p.label,
                            d.champion,
                            d.amount
                        );
                    }
                }
            }
            return true;
        }
        if matches!(self.tries, 1 | 3 | 8 | 16) {
            println!("第 {} 次读取 · {}", self.tries, errors.join("，"));
        }
        if self.tries >= 16 {
            println!("本局未读全，停止重试。");
            return true;
        }
        self.next = Instant::now()
            + Duration::from_millis(match self.tries {
                1..=3 => 500,
                4..=8 => 1500,
                _ => 4000,
            });
        false
    }
}

#[derive(Default)]
struct Watch {
    once: bool,
    me: Option<Player>,
    party: Vec<Player>,
    active: Option<Match>,
    last: String,
    last_game: u64,
    lobby_status: String,
}
impl Watch {
    fn new(once: bool) -> Self {
        Self {
            once,
            ..Self::default()
        }
    }

    fn update(
        &mut self,
        get: impl Fn(&str) -> Result<(Value, u128), String>,
    ) -> Result<u64, String> {
        let (phase_val, phase_ms) = get(PHASE)?;
        let phase = phase_val.as_str().ok_or("未知游戏阶段")?;
        let changed = phase != self.last;
        if changed || self.once {
            println!("阶段 {phase}（耗时 {phase_ms} ms）");
            self.last = phase.to_owned();
        }
        if self.me.is_none() || self.once || (changed && matches!(phase, "Lobby" | "None")) {
            let (me_val, me_ms) = get(ME)?;
            let me = Player::read(&me_val).ok_or("等待登录")?;
            if self.once || self.me.as_ref().is_none_or(|old| !me.matches(old)) {
                let puuid_desc = me.masked_puuid().unwrap_or_else(|| "无".to_owned());
                println!(
                    "当前玩家 已读取 · 昵称 {} · PUUID {}（耗时 {me_ms} ms）",
                    me.masked_label(),
                    puuid_desc
                );
                if self.me.as_ref().is_none_or(|old| !me.matches(old)) {
                    self.party.clear();
                    self.active = None;
                    self.last_game = 0;
                }
            }
            self.me = Some(me);
        }
        if matches!(phase, "Lobby" | "Matchmaking" | "ReadyCheck") || self.once {
            match get(LOBBY) {
                Ok((lobby_val, lobby_ms)) => {
                    let mut next = roster(&lobby_val).filter(|members| {
                        self.me
                            .as_ref()
                            .is_some_and(|me| members.iter().any(|p| p.matches(me)))
                    });
                    let mut info = lobby_info(&lobby_val);
                    if let Some(info) = &mut info {
                        for m in &mut info.members {
                            if m.player.label == "未命名" {
                                if let Some(me) =
                                    self.me.as_ref().filter(|me| me.matches(&m.player))
                                {
                                    m.player.label = me.label.clone();
                                } else if let Some(id) = m.player.summoner_id()
                                    && let Ok((v, _)) =
                                        get(&format!("/lol-summoner/v1/summoners/{id}"))
                                    && let Some(full) = Player::read(&v)
                                {
                                    m.player.label = full.label;
                                }
                            }
                        }
                        if let Some(party) = &mut next {
                            for p in party.iter_mut() {
                                if p.label == "未命名"
                                    && let Some(m) =
                                        info.members.iter().find(|m| m.player.matches(p))
                                {
                                    p.label = m.player.label.clone();
                                }
                            }
                        }
                        let status = format_lobby_header(info);
                        let roster_changed = next.as_ref().is_some_and(|n| *n != self.party);
                        if self.once || roster_changed || status != self.lobby_status {
                            println!("{status}（耗时 {lobby_ms} ms）");
                            for (i, m) in info.members.iter().enumerate() {
                                let name = if self.once {
                                    m.player.masked_label()
                                } else {
                                    m.player.label.clone()
                                };
                                println!("  {}. {} · {}", i + 1, name, m.role);
                            }
                            self.lobby_status = status;
                        }
                    }
                    if let Some(next) = next {
                        self.party = next;
                    } else if phase == "Lobby" {
                        self.party.clear();
                        if self.lobby_status != "等待名单" {
                            println!("等待完整大厅名单");
                            self.lobby_status = "等待名单".into();
                        }
                    }
                }
                Err(_) if self.once => {
                    println!(
                        "大厅 当前未进入组队房间（gameflow-phase={phase}）；进入组队或自定义房间后再次运行可读取房间与成员列表。"
                    );
                }
                Err(_) if phase == "Lobby" => {
                    self.party.clear();
                    if self.lobby_status != "等待名单" {
                        println!("等待完整大厅名单");
                        self.lobby_status = "等待名单".into();
                    }
                }
                Err(_) => {}
            }
        }
        if phase == "None" {
            self.party.clear();
        }
        let live = matches!(phase, "InProgress" | "Reconnect");
        let ended = matches!(phase, "WaitingForStats" | "PreEndOfGame" | "EndOfGame");
        if (live || ended)
            && self.active.is_none()
            && (changed || self.last_game == 0 || !self.lobby_status.is_empty())
        {
            let (session, session_ms) = get(SESSION)?;
            let data = &session["gameData"];
            let id = number(&data["gameId"])
                .filter(|id| *id > 0)
                .ok_or("等待对局编号")?;
            if id != self.last_game {
                let queue = number(&data["queue"]["id"]).unwrap_or(0);
                let custom = data["isCustomGame"] == true || data["queue"]["isCustom"] == true;
                self.last_game = id;
                self.lobby_status.clear();
                println!(
                    "对局 {id} · {} · 队列 {queue}（耗时 {session_ms} ms）",
                    mode(queue, custom)
                );
                if custom || matches!(queue, 450 | 2400) {
                    let mut party = self.party.clone();
                    if party.is_empty() {
                        println!("没有赛前名单，仅验证本人。");
                        party.push(self.me.clone().unwrap());
                    }
                    self.active = Some(Match {
                        id,
                        party,
                        started: None,
                        tries: 0,
                        next: Instant::now(),
                    });
                } else {
                    println!("跳过未识别或不支持的队列。");
                }
            }
        }
        if let Some(game) = &mut self.active {
            if live && game.started.is_some() {
                game.started = None;
                game.tries = 0;
                game.next = Instant::now();
            }
            if phase == "TerminatedInError" || phase == "ChampSelect" {
                println!("上一局未成功完成取数。");
                self.active = None;
            } else if !live
                && (ended
                    || matches!(phase, "Lobby" | "None" | "Matchmaking" | "ReadyCheck")
                    || game.started.is_some())
            {
                if game.poll(&get) {
                    self.active = None;
                } else {
                    return Ok(500);
                }
            }
        }
        Ok(if live {
            2000
        } else if phase == "None" {
            3000
        } else {
            1000
        })
    }
}

pub fn run(dir: Option<PathBuf>, once: bool) {
    println!("大乱斗数据验证工具 · 本地只读 · Ctrl+C 退出");
    let paths = paths(dir);
    let ca = Certificate::from_pem(include_bytes!("../certs/riotgames.pem")).expect("证书格式无效");
    let client = Client::builder()
        .tls_built_in_root_certs(false)
        .add_root_certificate(ca)
        .https_only(true)
        .redirect(Policy::none())
        .no_proxy()
        .timeout(Duration::from_secs(3))
        .build()
        .expect("初始化本机 HTTPS 失败");
    let mut watch = Watch::new(once);
    let mut previous: Option<Credentials> = None;
    let mut status = String::new();
    let mut check_at = Instant::now();
    loop {
        if previous.is_none() && (Instant::now() >= check_at || status.is_empty()) {
            match discover(&paths) {
                Ok(creds) => {
                    println!(
                        "已连接本机 LCU · 来源 {} · 端口 127.0.0.1:{}",
                        creds.source.as_str(),
                        creds.port
                    );
                    watch = Watch::new(once);
                    previous = Some(creds);
                }
                Err(err) => {
                    check_at = Instant::now() + Duration::from_secs(15);
                    let msg = err.user_message();
                    if status != msg {
                        println!("{msg}");
                        status = msg;
                    }
                    if once {
                        break;
                    }
                    sleep(Duration::from_millis(3000));
                    continue;
                }
            }
        }
        let result = match &previous {
            Some(api) => watch.update(|path| get_json_timed(api, &client, path)),
            None => Err(status.clone()),
        };
        let wait = match result {
            Ok(ms) => {
                status.clear();
                ms
            }
            Err(e) => {
                if previous.is_some()
                    && matches!(
                        e.as_str(),
                        "无法连接本机客户端或证书校验失败" | "请求超时" | "HTTP 401" | "HTTP 403"
                    )
                {
                    match discover(&paths) {
                        Ok(creds) if previous.as_ref() != Some(&creds) => {
                            println!(
                                "已重新连接本机 LCU · 来源 {} · 端口 127.0.0.1:{}",
                                creds.source.as_str(),
                                creds.port
                            );
                            watch = Watch::new(once);
                            previous = Some(creds);
                        }
                        Ok(_) => {}
                        Err(_) => {
                            previous = None;
                            check_at = Instant::now();
                        }
                    }
                }
                if status != e {
                    println!("{e}");
                    status = e;
                }
                3000
            }
        };
        if once {
            break;
        }
        sleep(Duration::from_millis(wait));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn lobby_to_end_and_delayed_history() {
        let mut watch = Watch::new(false);
        let tick = |watch: &mut Watch, phase: &str| {
            watch
                .update(|path| {
                    Ok((
                        match path {
                            PHASE => json!(phase),
                            ME => json!({"summonerId":1}),
                            LOBBY if phase == "Lobby" => json!({
                                "gameConfig": {"queueId": 2400},
                                "members": [
                                    {"summonerId": 1, "gameName": "甲", "isLeader": true},
                                    {"summonerId": 2, "gameName": "乙"}
                                ]
                            }),
                            LOBBY => json!({"members": [{"summonerId": 1}]}),
                            SESSION => json!({"gameData": {"queue": {"id": 2400}, "gameId": 444}}),
                            EOG => json!({"gameId": 443, "invalid": true}),
                            "/lol-match-history/v1/games/444" => json!({
                                "gameId": 444,
                                "participantIdentities": [
                                    {"participantId": 1, "player": {"summonerId": 1}},
                                    {"participantId": 2, "player": {"summonerId": 2}}
                                ],
                                "participants": [
                                    {"participantId": 1, "teamId": 100, "stats": {"totalDamageDealtToChampions": 1}},
                                    {"participantId": 2, "teamId": 100, "stats": {"totalDamageDealtToChampions": 2}}
                                ]
                            }),
                            _ => panic!("unexpected endpoint {path}"),
                        },
                        5,
                    ))
                })
                .unwrap()
        };
        tick(&mut watch, "Lobby");
        tick(&mut watch, "InProgress");
        tick(&mut watch, "WaitingForStats");
        assert_eq!(watch.active.as_ref().unwrap().tries, 1);
        watch.active.as_mut().unwrap().next = Instant::now();
        tick(&mut watch, "Matchmaking");
        assert_eq!(watch.party.len(), 1);
        assert_eq!(watch.active.as_ref().unwrap().party.len(), 2);
        watch.active.as_mut().unwrap().next = Instant::now();
        tick(&mut watch, "Matchmaking");
        assert!(watch.active.is_none());
    }
}
