use serde_json::Value;
use std::collections::HashSet;
pub fn number(v: &Value) -> Option<u64> {
    v.as_u64().or_else(|| v.as_str()?.parse().ok())
}

pub fn mask_text(s: &str) -> String {
    let chars: Vec<char> = s.chars().collect();
    match chars.len() {
        0 => "***".into(),
        1 => "*".into(),
        2 => format!("{}*", chars[0]),
        _ => format!("{}***{}", chars[0], chars[chars.len() - 1]),
    }
}

pub fn mask_puuid(s: &str) -> String {
    let chars: Vec<char> = s.chars().collect();
    if chars.len() >= 10 {
        let head: String = chars[..4].iter().collect();
        let tail: String = chars[chars.len() - 4..].iter().collect();
        format!("{head}...{tail}")
    } else {
        mask_text(s)
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct Player {
    puuid: Option<String>,
    id: Option<u64>,
    pub label: String,
    pub leader: bool,
    pub profile_icon_id: Option<u64>,
}
impl Player {
    pub fn read(v: &Value) -> Option<Self> {
        let puuid = v["puuid"]
            .as_str()
            .filter(|s| !s.trim_matches(['0', '-', ' ']).is_empty())
            .map(str::to_owned);
        let id = number(&v["summonerId"]).filter(|id| *id > 0);
        if id.is_none() && puuid.is_none() {
            return None;
        }
        let label = ["gameName", "riotIdGameName", "displayName", "summonerName"]
            .iter()
            .filter_map(|k| v[k].as_str())
            .find(|s| !s.is_empty())
            .unwrap_or("未命名")
            .chars()
            .filter(|c| !c.is_control())
            .take(48)
            .collect();
        let profile_icon_id = ["summonerIconId", "profileIconId"]
            .iter()
            .find_map(|k| number(&v[k]).filter(|&n| n > 0));
        Some(Self {
            puuid,
            id,
            label,
            leader: v["isLeader"] == true,
            profile_icon_id,
        })
    }
    pub fn matches(&self, other: &Self) -> bool {
        match (&self.puuid, &other.puuid) {
            (Some(a), Some(b)) => a == b,
            _ => self.id.is_some() && self.id == other.id,
        }
    }
    pub fn summoner_id(&self) -> Option<u64> {
        self.id
    }
    pub fn puuid(&self) -> Option<&str> {
        self.puuid.as_deref()
    }
    pub fn masked_label(&self) -> String {
        if self.label == "未命名" {
            self.label.clone()
        } else {
            mask_text(&self.label)
        }
    }
    pub fn masked_puuid(&self) -> Option<String> {
        self.puuid.as_deref().map(mask_puuid)
    }
}

pub fn roster(lobby: &Value) -> Option<Vec<Player>> {
    let config = &lobby["gameConfig"];
    let mut members = vec![];
    if let (Some(blue), Some(red)) = (
        config["customTeam100"].as_array(),
        config["customTeam200"].as_array(),
    ) && (!blue.is_empty() || !red.is_empty())
    {
        members.extend(blue.iter().chain(red));
    } else {
        members.extend(lobby["members"].as_array()?);
    }
    let mut players: Vec<Player> = vec![];
    for m in members {
        if m["isBot"] == true || m["isSpectator"] == true {
            continue;
        }
        let p = Player::read(m)?;
        if players.iter().any(|a| a.matches(&p)) {
            return None;
        }
        players.push(p);
    }
    (!players.is_empty() && players.len() <= 10).then_some(players)
}
pub fn mode(queue: u64, custom: bool) -> &'static str {
    if custom {
        return "自定义（请核对地图与模式）";
    }
    match queue {
        450 => "极地大乱斗",
        2400 => "海克斯大乱斗",
        420 => "单双排位",
        430 | 490 => "匹配模式",
        440 => "灵活排位",
        1700 => "斗魂竞技场",
        _ => "其他或未知",
    }
}

pub fn map_name(map_id: u64) -> &'static str {
    match map_id {
        11 => "召唤师峡谷",
        12 => "嚎哭深渊",
        21 => "极限闪击",
        30 => "斗魂竞技场",
        33 => "无尽狂潮",
        _ => "其他地图",
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct LobbyMemberView {
    pub player: Player,
    pub leader: bool,
    pub role: String,
}

#[derive(Clone, PartialEq, Eq)]
pub struct LobbyInfo {
    pub queue_id: u64,
    pub mode_label: String,
    pub map_id: Option<u64>,
    pub map_label: Option<&'static str>,
    pub members: Vec<LobbyMemberView>,
    pub spectators: usize,
}

fn position_label(raw: &str) -> Option<&'static str> {
    match raw {
        "TOP" => Some("上单"),
        "JUNGLE" => Some("打野"),
        "MIDDLE" => Some("中单"),
        "BOTTOM" => Some("下路"),
        "UTILITY" => Some("辅助"),
        "FILL" => Some("补位"),
        _ => None,
    }
}

fn format_member_role(
    member: &Value,
    extra: Option<&Value>,
    team_hint: Option<u16>,
    leader: bool,
) -> String {
    let mut parts = Vec::new();
    let team = team_hint.or_else(|| {
        number(&member["teamId"])
            .or_else(|| extra.and_then(|v| number(&v["teamId"])))
            .and_then(|t| u16::try_from(t).ok())
            .filter(|t| matches!(t, 100 | 200))
    });
    if let Some(side) = team {
        parts.push(if side == 100 { "蓝方" } else { "红方" }.to_owned());
    }
    parts.push(
        if leader {
            "房主 (isLeader)"
        } else {
            "成员"
        }
        .to_owned(),
    );
    let src = extra.unwrap_or(member);
    let pos1 = src["firstPositionPreference"]
        .as_str()
        .and_then(position_label);
    let pos2 = src["secondPositionPreference"]
        .as_str()
        .and_then(position_label);
    match (pos1, pos2) {
        (Some(a), Some(b)) if a != b => parts.push(format!("{a}/{b}")),
        (Some(a), _) => parts.push(a.to_owned()),
        (None, Some(b)) => parts.push(b.to_owned()),
        (None, None) => {}
    }
    parts.join(" · ")
}

pub fn lobby_info(lobby: &Value) -> Option<LobbyInfo> {
    let cfg = &lobby["gameConfig"];
    let queue_id = number(&cfg["queueId"]).unwrap_or(0);
    let is_custom = cfg["isCustom"] == true;
    let base_mode = mode(queue_id, is_custom);
    let mode_label = match cfg["gameMode"].as_str().filter(|s| !s.trim().is_empty()) {
        Some(raw) => format!("{base_mode} ({raw})"),
        None => base_mode.to_owned(),
    };
    let map_id = number(&cfg["mapId"]).filter(|&id| id > 0);
    let map_label = map_id.map(map_name);

    let lobby_members = lobby["members"].as_array();
    let mut raw_entries: Vec<(&Value, Option<u16>)> = Vec::new();
    if let (Some(blue), Some(red)) = (
        cfg["customTeam100"].as_array(),
        cfg["customTeam200"].as_array(),
    ) && (!blue.is_empty() || !red.is_empty())
    {
        raw_entries.extend(blue.iter().map(|m| (m, Some(100))));
        raw_entries.extend(red.iter().map(|m| (m, Some(200))));
    } else {
        let list = lobby_members?;
        raw_entries.extend(list.iter().map(|m| (m, None)));
    }

    let mut spectators = cfg["customSpectators"]
        .as_array()
        .map_or(0, std::vec::Vec::len);
    let mut members = Vec::new();
    for (entry, team_hint) in raw_entries {
        if entry["isBot"] == true {
            continue;
        }
        if entry["isSpectator"] == true {
            spectators += 1;
            continue;
        }
        let Some(mut player) = Player::read(entry) else {
            continue;
        };
        let extra = lobby_members.and_then(|list| {
            list.iter()
                .find(|m| Player::read(m).is_some_and(|p| p.matches(&player)))
        });
        if player.profile_icon_id.is_none()
            && let Some(ext) = extra
            && let Some(ext_player) = Player::read(ext)
        {
            player.profile_icon_id = ext_player.profile_icon_id;
        }
        let leader = player.leader || extra.is_some_and(|m| m["isLeader"] == true);
        let role = format_member_role(entry, extra, team_hint, leader);
        members.push(LobbyMemberView {
            player,
            leader,
            role,
        });
    }

    Some(LobbyInfo {
        queue_id,
        mode_label,
        map_id,
        map_label,
        members,
        spectators,
    })
}

#[derive(Clone, Debug, PartialEq)]
pub struct Damage {
    pub side: u16,
    pub amount: u32,
    pub champion: u64,
}
#[derive(Clone, Debug, PartialEq)]
pub enum Outcome {
    Remake,
    Scores(Vec<Damage>),
}

fn damage(v: &Value) -> Option<u32> {
    let stats = &v["stats"];
    [
        "TOTAL_DAMAGE_DEALT_TO_CHAMPIONS",
        "totalDamageDealtToChampions",
    ]
    .iter()
    .find_map(|key| number(&stats[key]))
    .and_then(|n| n.try_into().ok())
}

/// 只接受同一对局、每位预组队成员唯一匹配且伤害齐全的结果。返回顺序与大厅一致。
pub fn outcome(v: &Value, game: u64, party: &[Player]) -> Option<Outcome> {
    if game == 0 || number(&v["gameId"])? != game || party.is_empty() {
        return None;
    }
    if v["invalid"] == true || v["gameEndedInEarlySurrender"] == true {
        return Some(Outcome::Remake);
    }
    let mut rows = Vec::new();
    if let Some(teams) = v["teams"].as_array() {
        for t in teams {
            for p in t["players"].as_array().into_iter().flatten() {
                if let Some(who) = Player::read(p) {
                    rows.push((who, p, number(&t["teamId"])));
                }
            }
        }
    }
    if rows.is_empty() {
        let identities = v["participantIdentities"].as_array()?;
        for p in v["participants"].as_array()? {
            let key = number(&p["participantId"])?;
            let ident = identities
                .iter()
                .find(|i| number(&i["participantId"]) == Some(key))?;
            if let Some(who) = Player::read(&ident["player"]) {
                if p["stats"]["gameEndedInEarlySurrender"] == true {
                    return Some(Outcome::Remake);
                }
                rows.push((who, p, None));
            }
        }
    }
    let mut used = HashSet::new();
    let mut scores = vec![];
    for member in party {
        let mut hits = rows
            .iter()
            .enumerate()
            .filter(|(_, r)| member.matches(&r.0));
        let (i, (_, p, team)) = hits.next()?;
        if hits.next().is_some() || !used.insert(i) {
            return None;
        }
        let side = number(&p["teamId"]).or(*team)?.try_into().ok()?;
        if !matches!(side, 100 | 200) {
            return None;
        }
        scores.push(Damage {
            side,
            amount: damage(p)?,
            champion: number(&p["championId"]).unwrap_or(0),
        });
    }
    let blue = scores.iter().filter(|p| p.side == 100).count();
    match scores.len() {
        1..=5 if blue == 0 || blue == scores.len() => {}
        10 if blue == 5 => {}
        _ => return None,
    }
    Some(Outcome::Scores(scores))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn incomplete_and_stale() {
        let party=roster(&json!({"members":[{"summonerId":10,"isLeader":true},{"summonerId":"11"},{"isSpectator":true}]})).unwrap();
        assert_eq!(party.len(), 2);
        let mut v = json!({"gameId":"333","teams":[{"teamId":100,"players":[
            {"summonerId":11,"stats":{"TOTAL_DAMAGE_DEALT_TO_CHAMPIONS":42000}},
            {"summonerId":10,"stats":{"totalDamageDealt":333}}
        ]}]});
        assert!(outcome(&v, 333, &party).is_none());
        v["teams"][0]["players"][1]["stats"]["TOTAL_DAMAGE_DEALT_TO_CHAMPIONS"] = json!(0);
        assert!(outcome(&v, 334, &party).is_none());
        let Some(Outcome::Scores(s)) = outcome(&v, 333, &party) else {
            panic!()
        };
        assert_eq!((s[0].amount, s[1].amount), (0, 42000));
        v["gameEndedInEarlySurrender"] = json!(true);
        assert_eq!(outcome(&v, 333, &party), Some(Outcome::Remake));
    }
    #[test]
    fn history_by_identity() {
        let party = roster(&json!({"members":[{"puuid":"aaa"},{"puuid":"bbb"}]})).unwrap();
        let v = json!({"gameId":21,"participantIdentities":[{"participantId":3,"player":{"puuid":"bbb"}},{"participantId":5,"player":{"puuid":"aaa"}}],
          "participants":[{"participantId":3,"teamId":200,"stats":{"totalDamageDealtToChampions":99}},{"participantId":5,"teamId":200,"stats":{"totalDamageDealtToChampions":"88"}}]});
        let Some(Outcome::Scores(s)) = outcome(&v, 21, &party) else {
            panic!()
        };
        assert_eq!(s[0].amount, 88);
    }
    #[test]
    fn custom_ten() {
        let blue: Vec<_> = (1..6)
            .map(|n| json!({"summonerId":n,"stats":{"TOTAL_DAMAGE_DEALT_TO_CHAMPIONS":n}}))
            .collect();
        let red: Vec<_> = (6..11)
            .map(|n| json!({"summonerId":n,"stats":{"TOTAL_DAMAGE_DEALT_TO_CHAMPIONS":n}}))
            .collect();
        let party =
            roster(&json!({"gameConfig":{"customTeam100":blue,"customTeam200":red}})).unwrap();
        let v = json!({"gameId":1,"teams":[{"teamId":200,"players":red},{"teamId":100,"players":blue}]});
        let Some(Outcome::Scores(s)) = outcome(&v, 1, &party) else {
            panic!()
        };
        assert_eq!(s.len(), 10);
        assert_eq!((s[0].side, s[9].side), (100, 200));
    }
    #[test]
    fn masking_and_lobby_summary() {
        assert_eq!(mask_text(""), "***");
        assert_eq!(mask_text("A"), "*");
        assert_eq!(mask_text("阿星"), "阿*");
        assert_eq!(mask_text("召唤师小明"), "召***明");
        assert_eq!(
            mask_puuid("12345678-aaaa-bbbb-cccc-ddddeeee90ab"),
            "1234...90ab"
        );
        assert_eq!(map_name(12), "嚎哭深渊");

        let info = lobby_info(&json!({
            "gameConfig": {
                "queueId": 450,
                "mapId": 12,
                "gameMode": "ARAM",
                "isCustom": false
            },
            "members": [
                {"summonerId": 1, "gameName": "召唤师甲", "summonerIconId": 588, "isLeader": true, "firstPositionPreference": "FILL"},
                {"summonerId": 2, "gameName": "阿星", "profileIconId": 744, "isLeader": false},
                {"summonerId": 3, "gameName": "观战者", "isSpectator": true}
            ]
        }))
        .unwrap();
        assert_eq!(info.queue_id, 450);
        assert_eq!(info.map_label, Some("嚎哭深渊"));
        assert!(info.mode_label.contains("极地大乱斗"));
        assert!(info.mode_label.contains("ARAM"));
        assert_eq!(info.members.len(), 2);
        assert_eq!(info.spectators, 1);
        assert!(info.members[0].leader);
        assert_eq!(info.members[0].player.profile_icon_id, Some(588));
        assert_eq!(info.members[1].player.profile_icon_id, Some(744));
        assert!(info.members[0].role.contains("isLeader"));
        assert_eq!(info.members[0].player.masked_label(), "召***甲");
        assert!(!info.members[1].leader);
    }
    #[test]
    fn single_player_lobby_and_outcome() {
        let lobby = json!({
            "gameConfig": {
                "queueId": 2400,
                "mapId": 12,
                "gameMode": "ARAM",
                "isCustom": false
            },
            "members": [
                {"summonerId": 77, "puuid": "solo-puuid-1", "gameName": "单排玩家", "summonerIconId": 7314, "isLeader": true}
            ]
        });
        let party = roster(&lobby).unwrap();
        assert_eq!(party.len(), 1);
        assert_eq!(party[0].label, "单排玩家");
        assert_eq!(party[0].profile_icon_id, Some(7314));

        let info = lobby_info(&lobby).unwrap();
        assert_eq!(info.members.len(), 1);
        assert!(info.members[0].leader);

        let eog = json!({
            "gameId": 888,
            "teams": [{
                "teamId": 200,
                "players": [
                    {"puuid": "solo-puuid-1", "championId": 222, "stats": {"TOTAL_DAMAGE_DEALT_TO_CHAMPIONS": 54321}}
                ]
            }]
        });
        let Some(Outcome::Scores(scores)) = outcome(&eog, 888, &party) else {
            panic!()
        };
        assert_eq!(scores.len(), 1);
        assert_eq!(scores[0].side, 200);
        assert_eq!(scores[0].amount, 54321);
        assert_eq!(scores[0].champion, 222);
    }
}
